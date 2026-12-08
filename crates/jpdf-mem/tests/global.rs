//! The global meter and its one-time install (specs/core/memory-charging.md, Tests). One test,
//! so the order holds under any runner: before the install, then after it.

use jpdf_mem::{AlreadyInstalled, Gauge, MemError};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fake {
    counted: AtomicUsize,
    cap: usize,
}

impl Gauge for Fake {
    fn counted(&self) -> usize {
        self.counted.load(Ordering::SeqCst)
    }
    fn hard_cap(&self) -> usize {
        self.cap
    }
}

/// `H` = 200 MiB + 7, so `S` = 72 MiB + 7.
static GAUGE: Fake = Fake {
    counted: AtomicUsize::new(0),
    cap: 209_715_207,
};
static OTHER: Fake = Fake {
    counted: AtomicUsize::new(0),
    cap: usize::MAX,
};
const S: usize = 75_497_479;

#[test]
fn global_meter_before_and_after_install() {
    // Before: every check passes, std still refuses.
    assert_eq!(jpdf_mem::global().soft_cap(), None);
    assert_eq!(jpdf_mem::check(usize::MAX), Ok(()));
    let big = isize::MAX.unsigned_abs();
    assert_eq!(
        jpdf_mem::try_with_capacity::<u16>(big).map(|_| ()),
        Err(MemError::Alloc)
    );

    assert_eq!(jpdf_mem::install(&GAUGE), Ok(()));
    assert_eq!(jpdf_mem::install(&OTHER), Err(AlreadyInstalled));
    assert_eq!(jpdf_mem::global().soft_cap(), Some(S));

    GAUGE.counted.store(S - 100, Ordering::SeqCst);
    assert_eq!(jpdf_mem::check(100), Ok(()));
    assert_eq!(
        jpdf_mem::check(101),
        Err(MemError::SoftCap { requested: 101 })
    );
    assert_eq!(jpdf_mem::try_filled(0u8, 100).map(|v| v.len()), Ok(100));
    assert_eq!(
        jpdf_mem::try_filled(0u8, 101).map(|v| v.len()),
        Err(MemError::SoftCap { requested: 101 })
    );

    let r = jpdf_mem::admit(60).expect("60 of 100");
    assert_eq!(jpdf_mem::global().reserved(), 60);
    assert_eq!(
        jpdf_mem::try_box([0u8; 41]).map(|_| ()),
        Err(MemError::SoftCap { requested: 41 })
    );
    assert_eq!(jpdf_mem::try_box([0u8; 40]).map(|b| b.len()), Ok(40));
    drop(r);
    assert_eq!(jpdf_mem::global().reserved(), 0);

    every_wrapper_acts_and_refuses();

    GAUGE.counted.store(S, Ordering::SeqCst);
    assert_eq!(jpdf_mem::checkpoint(), Ok(()));
    GAUGE.counted.store(S + 1, Ordering::SeqCst);
    assert_eq!(
        jpdf_mem::checkpoint(),
        Err(MemError::SoftCap { requested: 0 })
    );
}

/// Each free function's effect with room (the element pushed, the entry inserted, the capacity
/// grown) and its refusal with none, so a wrapper that returns `Ok` without calling its method
/// fails (the `cargo mutants` survivors of audit 0007 and #637). Runs on the installed gauge.
fn every_wrapper_acts_and_refuses() {
    let none = |requested| Err(MemError::SoftCap { requested });
    let room = || GAUGE.counted.store(S - 1000, Ordering::SeqCst);
    let full = || GAUGE.counted.store(S, Ordering::SeqCst);

    room();
    let mut v: Vec<u32> = Vec::new();
    assert_eq!(jpdf_mem::try_reserve(&mut v, 3), Ok(()));
    assert_eq!(v.capacity(), 4, "amortized: std's minimum of 4");
    assert_eq!(jpdf_mem::try_reserve_exact(&mut v, 5), Ok(()));
    assert_eq!(v.capacity(), 5, "exact");
    assert_eq!(jpdf_mem::try_push(&mut v, 7), Ok(()));
    assert_eq!(jpdf_mem::try_extend_from_slice(&mut v, &[8, 9]), Ok(()));
    assert_eq!(v, [7, 8, 9]);
    assert_eq!(
        jpdf_mem::try_with_capacity::<u8>(9).map(|w| w.capacity()),
        Ok(9)
    );
    assert_eq!(jpdf_mem::try_collect((1u8..=3).rev()), Ok(vec![3, 2, 1]));
    assert_eq!(jpdf_mem::try_arc(5u64).map(|a| *a), Ok(5));
    let mut t: BTreeMap<u8, u8> = BTreeMap::new();
    assert_eq!(jpdf_mem::try_btree_insert(&mut t, 1, 2), Ok(None));
    assert_eq!(jpdf_mem::try_btree_insert(&mut t, 1, 3), Ok(Some(2)));
    assert_eq!(t.get(&1), Some(&3));
    let mut h: HashMap<u8, u8> = HashMap::new();
    assert_eq!(jpdf_mem::try_hash_reserve(&mut h, 20), Ok(()));
    assert!(h.capacity() >= 20, "{}", h.capacity());
    assert_eq!(jpdf_mem::try_hash_insert(&mut h, 4, 5), Ok(None));
    assert_eq!(jpdf_mem::try_hash_insert(&mut h, 4, 6), Ok(Some(5)));
    assert_eq!(h.get(&4), Some(&6));
    // A helper, not a `#[test]`: clippy allows `expect` only in tests, so match on it.
    let r = jpdf_mem::admit(10);
    assert_eq!(r.as_ref().map(|r| r.bytes()), Ok(10));
    assert_eq!(jpdf_mem::global().reserved(), 10);
    drop(r);

    // No room: each request is refused, and nothing changes. `v` is full (3 of capacity 5
    // after the two reserves, 2 more fill it).
    full();
    assert_eq!(jpdf_mem::try_extend_from_slice(&mut v, &[1, 2]), Ok(()));
    assert_eq!(v.capacity(), 5);
    assert_eq!(jpdf_mem::try_reserve(&mut v, 1), none(20));
    assert_eq!(jpdf_mem::try_reserve_exact(&mut v, 1), none(4));
    assert_eq!(jpdf_mem::try_push(&mut v, 1), none(20));
    assert_eq!(jpdf_mem::try_extend_from_slice(&mut v, &[1]), none(20));
    assert_eq!((v.len(), v.capacity()), (5, 5));
    assert_eq!(jpdf_mem::try_with_capacity::<u8>(1).map(|_| ()), none(1));
    assert_eq!(jpdf_mem::try_collect([1u8]).map(|_| ()), none(1));
    assert_eq!(jpdf_mem::try_filled(1u8, 1).map(|_| ()), none(1));
    assert_eq!(jpdf_mem::try_box(1u8).map(|_| ()), none(1));
    // The exact requests on 64-bit (the unit tests pin their layouts): 16 bytes of counts plus
    // 1, padded to 8, for the Arc; a leaf of 8 + 2 + 2 + 11 + 11 = 34, padded to 40, then 12 × 8
    // edges, for the node.
    #[cfg(target_pointer_width = "64")]
    {
        assert_eq!(jpdf_mem::try_arc(1u8).map(|_| ()), none(24));
        assert_eq!(
            jpdf_mem::try_btree_insert(&mut t, 9, 9).map(|_| ()),
            none(136)
        );
    }
    assert_eq!(t.len(), 1);
    let mut e: HashMap<u8, u8> = HashMap::new();
    assert_eq!(jpdf_mem::try_hash_reserve(&mut e, 1), none(12));
    assert_eq!(
        jpdf_mem::try_hash_insert(&mut e, 1, 1).map(|_| ()),
        none(12)
    );
    assert!(e.is_empty() && e.capacity() == 0);
    assert_eq!(jpdf_mem::admit(1).map(|_| ()), none(1));
    assert_eq!(jpdf_mem::check(1), none(1));
    assert_eq!(jpdf_mem::global().reserved(), 0);
}
