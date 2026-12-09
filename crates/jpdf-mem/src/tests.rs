//! Unit tests with a fake gauge on a local meter (specs/core/memory-charging.md, Limits).

use super::*;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::AtomicBool;

/// `H`, not a multiple of the margin, so a check against `H` or the margin alone fails.
const H: usize = 209_715_207; // 200 MiB + 7
/// `S = H − 128 MiB`.
const S: usize = 75_497_479;

struct Fake {
    counted: AtomicUsize,
    cap: usize,
}

impl Fake {
    fn new(cap: usize) -> Self {
        Self {
            counted: AtomicUsize::new(0),
            cap,
        }
    }

    fn set(&self, counted: usize) {
        self.counted.store(counted, Ordering::SeqCst);
    }

    /// Leaves exactly `n` bytes below `S` (no reservations live).
    fn room(&self, n: usize) {
        self.set(S.checked_sub(n).expect("room below S"));
    }
}

impl Gauge for Fake {
    fn counted(&self) -> usize {
        self.counted.load(Ordering::SeqCst)
    }
    fn hard_cap(&self) -> usize {
        self.cap
    }
}

fn meter(g: &Fake) -> Meter<'_> {
    let m = Meter::new();
    m.install(g).expect("first install");
    m
}

fn refused(n: usize) -> Result<(), MemError> {
    Err(MemError::SoftCap { requested: n })
}

const BIG: usize = isize::MAX.unsigned_abs();

#[test]
fn soft_cap_is_hard_cap_minus_margin() {
    let g = Fake::new(H);
    assert_eq!(meter(&g).soft_cap(), Some(S));
    assert_eq!(Meter::new().soft_cap(), None);
}

#[test]
fn soft_cap_boundary_check_and_checkpoint() {
    let g = Fake::new(H);
    let m = meter(&g);
    g.room(100);
    assert_eq!(m.check(100), Ok(()));
    assert_eq!(m.check(101), refused(101));
    g.set(S);
    assert_eq!(m.checkpoint(), Ok(()));
    assert_eq!(m.check(1), refused(1));
    g.set(S.checked_add(1).expect("S + 1"));
    assert_eq!(m.checkpoint(), refused(0));
}

#[test]
fn hard_cap_below_margin() {
    let g = Fake::new(100);
    let m = meter(&g);
    assert_eq!(m.soft_cap(), Some(0));
    assert_eq!(m.check(0), Ok(()));
    assert_eq!(m.check(1), refused(1));
}

#[test]
fn sums_saturate() {
    let g = Fake::new(usize::MAX);
    let m = meter(&g);
    g.set(usize::MAX);
    assert_eq!(m.checkpoint(), refused(0));
    g.set(1);
    assert_eq!(m.check(usize::MAX), refused(usize::MAX));
    g.set(0);
    let r = m.admit(1).expect("1 byte fits");
    assert_eq!(m.check(usize::MAX), refused(usize::MAX));
    // The first addition: counted + reserved = usize::MAX + 1 must not wrap to 0.
    g.set(usize::MAX);
    assert_eq!(m.checkpoint(), refused(0));
    drop(r);
}

#[test]
fn soft_cap_boundary_admit() {
    let g = Fake::new(H);
    let m = meter(&g);
    g.room(100);
    assert_eq!(m.admit(101).map(|r| r.bytes()), refused(101).map(|()| 0));
    assert_eq!(m.reserved(), 0);
    let r = m.admit(100).expect("exactly S");
    assert_eq!((r.bytes(), m.reserved()), (100, 100));
    assert_eq!(m.checkpoint(), Ok(()));
    assert_eq!(m.check(1), refused(1));
}

#[test]
fn reservation_counts_until_dropped() {
    let g = Fake::new(H);
    let m = meter(&g);
    g.room(100);
    let r = m.admit(60).expect("60 of 100");
    assert_eq!(m.check(40), Ok(()));
    assert_eq!(m.check(41), refused(41));
    assert_eq!(m.admit(41).map(|r| r.bytes()), refused(41).map(|()| 0));
    let r2 = m.admit(40).expect("the last 40");
    assert_eq!(m.reserved(), 100);
    drop(r);
    assert_eq!(m.reserved(), 40);
    assert_eq!(m.check(60), Ok(()));
    assert_eq!(m.check(61), refused(61));
    drop(r2);
    assert_eq!(m.reserved(), 0);
    assert_eq!(m.check(100), Ok(()));
}

#[test]
fn reserved_total_is_exact() {
    let m = Meter::new();
    let r = m.admit(usize::MAX).expect("no gauge: any size fits");
    assert_eq!(m.admit(1).map(|r| r.bytes()), Err(MemError::Overflow));
    assert_eq!(m.reserved(), usize::MAX);
    drop(r);
    assert_eq!(m.reserved(), 0);
    let a = m.admit(5).expect("5");
    let b = m.admit(7).expect("7");
    assert_eq!(m.reserved(), 12);
    drop(b);
    drop(a);
    assert_eq!(m.reserved(), 0);
}

#[test]
fn concurrent_admits_never_pass_soft_cap() {
    let g = Fake::new(H);
    let m = meter(&g);
    g.room(50);
    // A start gate releases the 8 threads together, and 200 runs give a load-check-store admit
    // many chances to let a sixth one through. The gate opens after the spawn loop whatever it
    // returned, so a refused spawn fails the test instead of leaving started threads waiting.
    for run in 0..200 {
        let go = AtomicBool::new(false);
        let held: Vec<Reservation<'_>> = std::thread::scope(|s| {
            let hs: Vec<_> = (0..8)
                .map(|_| {
                    std::thread::Builder::new().spawn_scoped(s, || {
                        while !go.load(Ordering::SeqCst) {
                            std::thread::yield_now();
                        }
                        m.admit(10)
                    })
                })
                .collect();
            go.store(true, Ordering::SeqCst);
            hs.into_iter()
                .filter_map(|h| h.expect("spawn").join().expect("join").ok())
                .collect()
        });
        assert_eq!(held.len(), 5, "run {run}");
        assert_eq!(m.reserved(), 50, "run {run}");
        drop(held);
        assert_eq!(m.reserved(), 0, "run {run}");
    }
}

/// A gauge whose count grows by `bump` right after its first read, as if code outside this
/// crate allocated between an `admit`'s read and its reservation (spec item 3).
struct Stale {
    counted: AtomicUsize,
    bump: AtomicUsize,
}

impl Gauge for Stale {
    fn counted(&self) -> usize {
        let now = self.counted.load(Ordering::SeqCst);
        let bump = self.bump.swap(0, Ordering::SeqCst);
        self.counted
            .store(now.saturating_add(bump), Ordering::SeqCst);
        now
    }
    fn hard_cap(&self) -> usize {
        H
    }
}

#[test]
fn allocation_outside_the_path_passes_s_by_one_request() {
    // 10 bytes of room; a 10-byte allocation outside jpdf-mem lands after the admit's read.
    let g = Stale {
        counted: AtomicUsize::new(S.checked_sub(10).expect("room")),
        bump: AtomicUsize::new(10),
    };
    let m = Meter::new();
    m.install(&g).expect("install");
    let r = m.admit(10).expect("the read saw 10 bytes of room");
    // Now counted = S and reserved = 10: past S by exactly the admitted request, no more.
    assert_eq!(m.checkpoint(), refused(0));
    assert_eq!(g.counted.load(Ordering::SeqCst), S);
    assert_eq!(m.reserved(), 10);
    drop(r);
    assert_eq!(m.check(0), Ok(()));
    assert_eq!(m.check(1), refused(1));
}

/// Waits for `done` (bounded at 10 s); false on timeout, so a mutant that never sets it fails
/// a test instead of hanging it (S4.2, S5.1 of PR #551).
fn wait_for(done: impl Fn() -> bool) -> bool {
    let start = std::time::Instant::now();
    while !done() {
        if start.elapsed() >= std::time::Duration::from_secs(10) {
            return false;
        }
        std::thread::yield_now();
    }
    true
}

/// A gauge whose first read waits until a second admit on [`PAUSED_METER`] is either blocked
/// on the admission lock (the meter's `waited` count) or done (S2.1, S3.1 of PR #551; R6.2 of
/// its round 6, #637). Either way the second admit has gone as far as it can while the first
/// one reads, so the test needs no sleep.
struct Paused {
    counted: AtomicUsize,
    armed: AtomicBool,
    reading: AtomicBool,
    other_done: AtomicBool,
    timed_out: AtomicBool,
}

impl Gauge for Paused {
    fn counted(&self) -> usize {
        let now = self.counted.load(Ordering::SeqCst);
        if self.armed.swap(false, Ordering::SeqCst) {
            self.reading.store(true, Ordering::SeqCst);
            let other_waits_or_is_done = wait_for(|| {
                PAUSED_METER.waited.load(Ordering::SeqCst) > 0
                    || self.other_done.load(Ordering::SeqCst)
            });
            if !other_waits_or_is_done {
                self.timed_out.store(true, Ordering::SeqCst);
            }
        }
        now
    }
    fn hard_cap(&self) -> usize {
        H
    }
}

/// 10 bytes of room below `S`.
static PAUSED: Paused = Paused {
    counted: AtomicUsize::new(S - 10),
    armed: AtomicBool::new(true),
    reading: AtomicBool::new(false),
    other_done: AtomicBool::new(false),
    timed_out: AtomicBool::new(false),
};
/// The meter of `admits_never_pass_on_the_same_room` (static, so [`PAUSED`] can read it).
static PAUSED_METER: Meter<'static> = Meter::new();

#[test]
fn admits_never_pass_on_the_same_room() {
    // 10 bytes of room. A pauses inside its gauge read. With the lock, B waits for it and is
    // then refused on A's reservation. Without it, B admits 10, allocates them (the count grows
    // by 10) and releases its reservation, so the reserved total is back to 0 while B's bytes
    // stay counted, and A would pass on its stale read.
    let (g, m) = (&PAUSED, &PAUSED_METER);
    m.install(g).expect("install");
    let (a, b) = std::thread::scope(|s| {
        let a = s.spawn(|| m.admit(10));
        // A gauge that is never read (no gauge installed, a check that skips it) leaves A
        // done without pausing: the test fails here instead of waiting for it.
        let a_reads = wait_for(|| g.reading.load(Ordering::SeqCst));
        let b = std::thread::Builder::new().spawn_scoped(s, || {
            let done = m.admit(10).map(|r| {
                g.counted.fetch_add(10, Ordering::SeqCst);
                drop(r);
                10
            });
            g.other_done.store(true, Ordering::SeqCst);
            done
        });
        // A refused spawn releases A before the test fails, so the scope can end.
        if b.is_err() {
            g.other_done.store(true, Ordering::SeqCst);
        }
        let b = b.expect("spawn b");
        assert!(a_reads, "A read the gauge within 10 s");
        (a.join().expect("join a"), b.join().expect("join b"))
    });
    assert!(
        !g.timed_out.load(Ordering::SeqCst),
        "B waited or ended within 10 s"
    );
    assert_eq!(m.waited.load(Ordering::SeqCst), 1, "B waited for A's lock");
    // A's reservation is still held here, as its allocation would be.
    assert_eq!(
        a.as_ref().map(Reservation::bytes),
        Ok(10),
        "A read first and holds the lock"
    );
    assert_eq!(b, refused(10).map(|()| 0), "B sees A's reservation");
    drop(a);
    assert_eq!(m.reserved(), 0);
}

/// The meter of `helpers_hold_their_reservation_while_allocating`, and the reserved total its
/// key's comparison saw (the comparison runs inside the insert, after the check).
static DURING: Meter<'static> = Meter::new();
static SEEN: AtomicUsize = AtomicUsize::new(0);

#[derive(PartialEq, Eq)]
struct Spy(u8);

impl PartialOrd for Spy {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Spy {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        SEEN.fetch_max(DURING.reserved(), Ordering::SeqCst);
        self.0.cmp(&other.0)
    }
}

/// A helper holds its reservation while it allocates, so a concurrent admit sees it, and
/// releases it after.
#[cfg(target_pointer_width = "64")]
#[test]
fn helpers_hold_their_reservation_while_allocating() {
    let mut t = BTreeMap::new();
    assert_eq!(
        DURING.try_btree_insert(&mut t, Spy(1), ()).map(|_| ()),
        Ok(())
    );
    assert_eq!(
        DURING.try_btree_insert(&mut t, Spy(2), ()).map(|_| ()),
        Ok(())
    );
    // One internal node of (Spy, ()): a leaf of 8 + 2 + 2 + 11 × 1 + 0 = 23 bytes, padded to
    // 24, then 12 × 8 edges = 120 bytes.
    assert_eq!(SEEN.load(Ordering::SeqCst), 120);
    assert_eq!(DURING.reserved(), 0, "released once inserted");
}

#[test]
fn meter_debug_shows_the_gauge_and_the_reserved_total() {
    let g = Fake::new(H);
    let m = Meter::new();
    assert_eq!(
        format!("{m:?}"),
        "Meter { gauge_installed: false, reserved: 0 }"
    );
    m.install(&g).expect("install");
    let r = m.admit(7).expect("7");
    assert_eq!(
        format!("{m:?}"),
        "Meter { gauge_installed: true, reserved: 7 }"
    );
    drop(r);
}

#[test]
fn install_once() {
    let a = Fake::new(H);
    let b = Fake::new(usize::MAX);
    let m = Meter::new();
    assert_eq!(m.install(&a), Ok(()));
    assert_eq!(m.install(&b), Err(AlreadyInstalled));
    assert_eq!(m.soft_cap(), Some(S), "the first gauge stays");
}

#[test]
fn no_gauge_passes_every_check() {
    let m = Meter::new();
    assert_eq!(m.check(usize::MAX), Ok(()));
    assert_eq!(m.checkpoint(), Ok(()));
    assert_eq!(*m.try_box(3u8).expect("box"), 3);
    assert_eq!(*m.try_arc(4u8).expect("arc"), 4);
    let mut t = BTreeMap::new();
    assert_eq!(m.try_btree_insert(&mut t, 1u8, 2u8), Ok(None));
    assert_eq!(m.try_filled(7u8, 3), Ok(vec![7, 7, 7]));
}

/// Runs `op` with exactly `need` bytes of room (passes) and `need − 1` (refused with
/// `SoftCap { requested: need }`).
fn boundary<R: fmt::Debug>(g: &Fake, need: usize, mut op: impl FnMut() -> Result<R, MemError>) {
    g.room(need.checked_sub(1).expect("need ≥ 1"));
    assert_eq!(op().map(|_| ()), refused(need), "one byte short of {need}");
    g.room(need);
    assert!(op().is_ok(), "exactly {need}");
}

#[test]
fn soft_cap_boundary_try_with_capacity() {
    let g = Fake::new(H);
    let m = meter(&g);
    boundary(&g, 100, || m.try_with_capacity::<u32>(25));
    g.set(usize::MAX);
    assert_eq!(m.try_with_capacity::<u32>(0).map(|v| v.capacity()), Ok(0));
    assert_eq!(m.try_with_capacity::<()>(BIG).map(|v| v.len()), Ok(0));
}

#[test]
fn soft_cap_boundary_try_reserve() {
    let g = Fake::new(H);
    let m = meter(&g);
    let full = || {
        let mut v: Vec<u32> = Vec::with_capacity(10);
        v.extend(0..10);
        assert_eq!(v.capacity(), 10);
        v
    };
    // len 10 = capacity 10: one more doubles to 20, a growth of 10 × 4 bytes.
    g.room(39);
    let mut v = full();
    assert_eq!(m.try_reserve(&mut v, 1), refused(40));
    assert_eq!((v.len(), v.capacity()), (10, 10), "unchanged on refusal");
    g.room(40);
    assert_eq!(m.try_reserve(&mut v, 1), Ok(()));
    assert_eq!(v.capacity(), 20);
    // Past twice the capacity, the request itself sets the growth: 25 - 10 = 15 elements.
    let mut w = full();
    g.room(59);
    assert_eq!(m.try_reserve(&mut w, 15), refused(60));
    g.room(60);
    assert_eq!(m.try_reserve(&mut w, 15), Ok(()));
    assert_eq!(w.capacity(), 25);
    // Spare capacity: len 5, capacity 10, 6 more doubles to 20. The growth is counted from
    // the capacity (10 × 4 = 40 bytes), not from the length (15 × 4).
    let half = || {
        let mut v = full();
        v.truncate(5);
        v
    };
    let mut h = half();
    g.room(39);
    assert_eq!(m.try_reserve(&mut h, 6), refused(40));
    g.room(40);
    assert_eq!(m.try_reserve(&mut h, 6), Ok(()));
    assert_eq!((h.len(), h.capacity()), (5, 20));
    // No growth needed: nothing is checked, even past S.
    g.set(usize::MAX);
    assert_eq!(m.try_reserve(&mut v, 10), Ok(()));
    assert_eq!(m.try_reserve(&mut v, 0), Ok(()));
    assert_eq!(m.try_reserve(&mut v, usize::MAX), Err(MemError::Overflow));
}

#[test]
fn soft_cap_boundary_try_reserve_exact() {
    let g = Fake::new(H);
    let m = meter(&g);
    // len 10 = capacity 10: 3 more grow the capacity to exactly 13, 3 × 4 bytes (try_reserve
    // would double to 20).
    let mut v: Vec<u32> = Vec::with_capacity(10);
    v.extend(0..10);
    g.room(11);
    assert_eq!(m.try_reserve_exact(&mut v, 3), refused(12));
    assert_eq!((v.len(), v.capacity()), (10, 10), "unchanged on refusal");
    g.room(12);
    assert_eq!(m.try_reserve_exact(&mut v, 3), Ok(()));
    assert_eq!(v.capacity(), 13);
    // Spare capacity: len 5, capacity 13, 9 more need 14, a growth of 1 element (4 bytes).
    v.truncate(5);
    g.room(3);
    assert_eq!(m.try_reserve_exact(&mut v, 9), refused(4));
    g.room(4);
    assert_eq!(m.try_reserve_exact(&mut v, 9), Ok(()));
    assert_eq!((v.len(), v.capacity()), (5, 14));
    // No growth needed: nothing is checked, even past S.
    g.set(usize::MAX);
    assert_eq!(m.try_reserve_exact(&mut v, 9), Ok(()));
    assert_eq!(m.try_reserve_exact(&mut v, 0), Ok(()));
    assert_eq!(
        m.try_reserve_exact(&mut v, usize::MAX),
        Err(MemError::Overflow)
    );
}

#[test]
fn soft_cap_boundary_try_push() {
    let g = Fake::new(H);
    let m = meter(&g);
    // An empty Vec<u8> grows to std's minimum of 8.
    let mut v: Vec<u8> = Vec::new();
    boundary(&g, 8, || m.try_push(&mut v, 1).map(|()| v.len()));
    assert_eq!((v.as_slice(), v.capacity()), (&[1u8][..], 8));
    g.set(usize::MAX);
    for i in 2..=8 {
        assert_eq!(m.try_push(&mut v, i), Ok(()), "within capacity");
    }
    // Full at 8: doubling to 16 grows by 8 bytes.
    boundary(&g, 8, || {
        let mut w = v.clone();
        m.try_push(&mut w, 9).map(|()| w.capacity())
    });
    // A large element type starts at capacity 1.
    let mut big: Vec<[u8; 2000]> = Vec::new();
    boundary(&g, 2000, || {
        m.try_push(&mut big, [0; 2000]).map(|()| big.len())
    });
    assert_eq!(big.capacity(), 1);
}

#[test]
fn soft_cap_boundary_try_extend_from_slice() {
    let g = Fake::new(H);
    let m = meter(&g);
    // 3 u16 into an empty vector: max(3, 0, 4) = 4 elements, 8 bytes.
    let mut v: Vec<u16> = Vec::new();
    boundary(&g, 8, || {
        v.clear();
        m.try_extend_from_slice(&mut v, &[1, 2, 3])
    });
    assert_eq!((v.as_slice(), v.capacity()), (&[1u16, 2, 3][..], 4));
    let mut w: Vec<u16> = Vec::new();
    g.room(7);
    assert_eq!(m.try_extend_from_slice(&mut w, &[1, 2, 3]), refused(8));
    assert!(w.is_empty());
}

#[test]
fn soft_cap_boundary_try_filled() {
    let g = Fake::new(H);
    let m = meter(&g);
    boundary(&g, 40, || m.try_filled(9u64, 5));
    assert_eq!(m.try_filled(9u64, 5), Ok(vec![9; 5]));
    assert_eq!(m.try_filled(0u32, usize::MAX), Err(MemError::Overflow));
}

#[test]
fn soft_cap_boundary_try_collect() {
    let g = Fake::new(H);
    let m = meter(&g);
    // Exact size hint: one reservation of 3 × 4 bytes, no growth after it.
    boundary(&g, 12, || m.try_collect([1u32, 2, 3]));
    assert_eq!(m.try_collect([1u32, 2, 3]), Ok(vec![1, 2, 3]));
    // Lower bound 0: the first push grows to std's minimum of 4 (16 bytes).
    let odd = || (1u32..=5).filter(|x| x % 2 == 1);
    boundary(&g, 16, || m.try_collect(odd()));
    assert_eq!(m.try_collect(odd()), Ok(vec![1, 3, 5]));
    // A fifth element doubles 4 to 8.
    assert_eq!(
        m.try_collect((1u32..=5).filter(|_| true))
            .map(|v| v.capacity()),
        Ok(8)
    );
}

#[test]
fn soft_cap_boundary_try_box() {
    let g = Fake::new(H);
    let m = meter(&g);
    boundary(&g, 64, || m.try_box([5u8; 64]));
}

#[cfg(target_pointer_width = "64")]
#[test]
fn soft_cap_boundary_try_arc() {
    let g = Fake::new(H);
    let m = meter(&g);
    // The strong and weak counts, then 8 bytes of value.
    boundary(&g, 24, || m.try_arc(5u64));
    // 16 + 3 bytes, padded to the counts' alignment of 8: 24, not 19.
    boundary(&g, 24, || m.try_arc([5u8; 3]));
    // A 64-byte value aligned to 64 starts at offset 64, past the counts' 16 bytes: 128, not 80
    // (CX.10 of audit 0007).
    #[derive(Debug)]
    #[repr(align(64))]
    struct Wide([u8; 64]);
    boundary(&g, 128, || m.try_arc(Wide([5; 64])));
    g.room(128);
    assert_eq!(m.try_arc(Wide([6; 64])).map(|w| w.0[63]), Ok(6));
}

#[cfg(target_pointer_width = "64")]
#[test]
fn btree_node_estimate_counts_every_field() {
    // (u32, u64): a leaf of 8 + 2 + 2 + 11 × 4 + 11 × 8 = 144 bytes, then 12 × 8 edges: 240,
    // std's node size for these types (audit 0007 AC.2; 11 × 12 + 13 × 8 = 236 left out the
    // two u16 fields).
    assert_eq!(btree_node_bytes::<u32, u64>(), Ok(240));
    // (u8, u8): 8 + 2 + 2 + 11 + 11 = 34, padded to 40, then 96: 136.
    assert_eq!(btree_node_bytes::<u8, u8>(), Ok(136));
    // A 16-aligned key starts at 16, after the 12 bytes of the first three fields: 16 + 176 =
    // 192, then 96: 288.
    assert_eq!(btree_node_bytes::<u128, ()>(), Ok(288));
}

#[cfg(target_pointer_width = "64")]
#[test]
fn layouts_past_isize_are_overflow() {
    assert_eq!(arc_bytes::<[u8; 16]>(), Ok(32));
    // A layout's size, rounded up to its alignment, is at most `isize::MAX` (BIG = 2⁶³ − 1):
    // 8 + (BIG − 15) = 2⁶³ − 8 fits, 8 + (BIG − 14) rounds up to 2⁶³ and doesn't.
    let bytes = |n| Layout::from_size_align(n, 1).expect("a byte array's layout");
    assert_eq!(
        c_layout(&[Layout::new::<u64>(), bytes(BIG - 14)]),
        Err(MemError::Overflow)
    );
    assert_eq!(
        c_layout(&[Layout::new::<u64>(), bytes(BIG - 15)]).map(|l| l.size()),
        Ok(BIG - 7)
    );
}

#[cfg(target_pointer_width = "64")]
#[test]
fn soft_cap_boundary_try_btree_insert() {
    let g = Fake::new(H);
    let m = meter(&g);
    // One internal node, 240 bytes (`btree_node_estimate_counts_every_field`), checked on
    // every insert.
    let mut t: BTreeMap<u32, u64> = BTreeMap::new();
    boundary(&g, 240, || m.try_btree_insert(&mut t, 1, 2));
    assert_eq!(t.len(), 1);
    g.room(239);
    assert_eq!(m.try_btree_insert(&mut t, 2, 3).map(|_| ()), refused(240));
    assert_eq!(t.len(), 1, "unchanged on refusal");
}

#[test]
fn soft_cap_boundary_try_hash_insert() {
    let g = Fake::new(H);
    let m = meter(&g);
    // Empty map, one entry: buckets = max(4, next power of two of 2) = 4, 4 × (8 + 1) = 36.
    let mut map: HashMap<u32, u32> = HashMap::new();
    boundary(&g, 36, || {
        map.clear();
        m.try_hash_insert(&mut map, 1, 2)
    });
    assert_eq!(map.get(&1), Some(&2));
    let mut other: HashMap<u32, u32> = HashMap::new();
    g.room(35);
    assert_eq!(m.try_hash_insert(&mut other, 1, 2).map(|_| ()), refused(36));
    assert!(
        other.is_empty() && other.capacity() == 0,
        "unchanged on refusal"
    );
    // Within capacity: nothing is checked, even past S.
    let cap = map.capacity();
    assert!(cap >= 2, "{cap}");
    g.set(usize::MAX);
    assert_eq!(m.try_hash_insert(&mut map, 2, 3), Ok(None));
    assert_eq!(m.try_hash_insert(&mut map, 2, 4), Ok(Some(3)));
}

#[test]
fn soft_cap_boundary_try_hash_reserve() {
    let g = Fake::new(H);
    let m = meter(&g);
    // 5 entries: buckets = next power of two of 10 = 16, 16 × (2 + 1) = 48 bytes.
    let mut map: HashMap<u8, u8> = HashMap::new();
    boundary(&g, 48, || m.try_hash_reserve(&mut map, 5));
    assert!(map.capacity() >= 5);
    // A full map counts its length too: len n = capacity n, one more: buckets = next power
    // of two of 2 × (n + 1), × 3 bytes (from `additional` alone it would be 4 × 3 = 12).
    // std's smallest capacity depends on the target (3 on aarch64, 7 on x86_64 for 2-byte
    // entries), so n is read from the map, not assumed.
    let full = || {
        let mut f: HashMap<u8, u8> = HashMap::new();
        f.insert(0, 0);
        let mut k = 1;
        while f.len() < f.capacity() {
            f.insert(k, k);
            k += 1;
        }
        f
    };
    let n = full().len();
    let need = (2 * (n + 1)).next_power_of_two() * 3;
    assert!(n >= 3 && need > 12, "n = {n}, need = {need}");
    let mut f = full();
    boundary(&g, need, || m.try_hash_reserve(&mut f, 1));
    let mut f = full();
    g.room(need - 1);
    assert_eq!(
        m.try_hash_insert(&mut f, 255, 255).map(|_| ()),
        refused(need)
    );
    assert_eq!(f.len(), n, "unchanged on refusal");
}

// std's refusal: with no gauge every check passes, so these reach `try_reserve*` and must come
// back as `Alloc`. A helper that checked and then allocated infallibly would panic here.
// `Vec<u16>` of `isize::MAX` elements is past `isize::MAX` bytes, which std refuses as a
// capacity overflow before calling the allocator.

#[test]
fn std_refusal_try_with_capacity() {
    let m = Meter::new();
    assert_eq!(
        m.try_with_capacity::<u16>(BIG).map(|_| ()),
        Err(MemError::Alloc)
    );
}

#[test]
fn std_refusal_try_reserve() {
    let m = Meter::new();
    let mut v: Vec<u16> = Vec::new();
    assert_eq!(m.try_reserve(&mut v, BIG), Err(MemError::Alloc));
    let mut w: Vec<u16> = vec![1, 2];
    assert_eq!(m.try_reserve(&mut w, BIG), Err(MemError::Alloc));
    assert_eq!(w, [1, 2]);
}

#[test]
fn std_refusal_try_filled() {
    let m = Meter::new();
    assert_eq!(m.try_filled(1u16, BIG).map(|_| ()), Err(MemError::Alloc));
}

#[test]
fn std_refusal_try_collect() {
    let m = Meter::new();
    // Claims `isize::MAX` items but yields 3: a `try_collect` that skipped the size-hint
    // reservation would return them instead of failing (and never allocate without bound).
    struct Liar(u16);
    impl Iterator for Liar {
        type Item = u16;
        fn next(&mut self) -> Option<u16> {
            self.0 = self.0.checked_sub(1)?;
            Some(self.0)
        }
        fn size_hint(&self) -> (usize, Option<usize>) {
            (BIG, None)
        }
    }
    assert_eq!(m.try_collect(Liar(3)).map(|_| ()), Err(MemError::Alloc));
}

#[test]
fn std_refusal_try_hash_reserve() {
    let m = Meter::new();
    let mut map: HashMap<u8, u8> = HashMap::new();
    assert_eq!(m.try_hash_reserve(&mut map, BIG), Err(MemError::Alloc));
}

#[test]
fn size_overflow_is_overflow() {
    let m = Meter::new();
    assert_eq!(
        m.try_with_capacity::<u32>(usize::MAX).map(|_| ()),
        Err(MemError::Overflow)
    );
    let mut v: Vec<u8> = vec![1];
    assert_eq!(m.try_reserve(&mut v, usize::MAX), Err(MemError::Overflow));
    let mut map: HashMap<u8, u8> = HashMap::new();
    map.insert(1, 1);
    assert_eq!(
        m.try_hash_reserve(&mut map, usize::MAX),
        Err(MemError::Overflow)
    );
}

#[test]
fn display() {
    let cases = [
        (
            MemError::SoftCap { requested: 7 },
            "memory: soft cap reached (7 bytes requested)",
        ),
        (MemError::Alloc, "memory: allocation refused"),
        (MemError::Overflow, "memory: size overflow"),
    ];
    for (e, text) in cases {
        assert_eq!(e.to_string(), text);
    }
    assert_eq!(
        AlreadyInstalled.to_string(),
        "memory gauge already installed"
    );
}

// Copies, not clones (specs/core/memory-charging.md item 5, #552).

thread_local! {
    /// `Probe::clone` calls on this thread.
    static CLONES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Returns the `Probe::clone` calls on this thread since the last call, and resets them.
fn clones() -> usize {
    CLONES.with(|c| c.replace(0))
}

/// Implemented for `u8` only, so `Probe<u8>` is `Copy` and `Probe<u16>` is not.
trait CopyOnly {}
impl CopyOnly for u8 {}

/// A `Copy` type (`Probe<u8>`) whose `Clone` is hand-written and counts its calls. The `Clone`
/// impl covers every `T: Copy`, more than the `Copy` impl does, so for `Probe<u16>` it is the
/// `Clone` of a type that is not `Copy`; clippy's `non_canonical_clone_impl`, which tests the
/// impl under its own bounds, doesn't apply, and no lint is allowed.
#[derive(Debug, PartialEq, Eq)]
struct Probe<T>(T);

impl<T: Copy + CopyOnly> Copy for Probe<T> {}

impl<T: Copy> Clone for Probe<T> {
    fn clone(&self) -> Self {
        CLONES.with(|c| c.set(c.get().saturating_add(1)));
        Probe(self.0)
    }
}

fn copy_of<T: Copy>(x: &T) -> T {
    *x
}

/// Calls `Clone` through a `T: Clone` bound, so clippy's `clone_on_copy` has no `Copy` type to
/// flag at the call.
fn clone_of<T: Clone>(x: &T) -> T {
    x.clone()
}

#[test]
fn probe_counts_its_clones() {
    clones();
    // The control: a call of the hand-written `Clone` is counted, also for the `Copy` instance
    // (through the generic `clone_of`).
    assert_eq!(Probe(5u16).clone(), Probe(5));
    assert_eq!(clone_of(&Probe(6u8)), Probe(6));
    assert_eq!(clones(), 2);
    // `Probe<u8>` is `Copy`, and a copy is not counted.
    assert_eq!(copy_of(&Probe(7u8)), Probe(7));
    assert_eq!(clones(), 0);
}

/// `n` ≥ 2: `resize(1, x)` moves `x` and calls `Clone` 0 times, so the mutant would pass.
#[test]
fn try_filled_never_calls_clone() {
    let g = Fake::new(H);
    let m = meter(&g);
    clones();
    let v = m.try_filled(Probe(7u8), 3).expect("room");
    assert_eq!(clones(), 0);
    // An array repeat copies; `vec![Probe(7); 3]` would clone twice.
    assert_eq!(v, [Probe(7); 3]);
    assert_eq!(clones(), 0);
}

#[test]
fn try_extend_from_slice_never_calls_clone() {
    let g = Fake::new(H);
    let m = meter(&g);
    // A destination made with no spare slot (it grows), and one with at least 3 (it doesn't).
    for spare in [0, 3] {
        clones();
        let mut v = Vec::with_capacity(1 + spare);
        v.push(Probe(0u8));
        let cap = v.capacity();
        assert_eq!(
            m.try_extend_from_slice(&mut v, &[Probe(1), Probe(2), Probe(3)]),
            Ok(())
        );
        assert_eq!(clones(), 0, "spare {spare}");
        assert_eq!(v, [Probe(0), Probe(1), Probe(2), Probe(3)]);
        assert_eq!(clones(), 0, "spare {spare}");
        if spare == 3 {
            assert_eq!(v.capacity(), cap, "no growth");
        }
    }
}
