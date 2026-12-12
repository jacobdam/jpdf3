//! The memory charging path of jpdf-cos under a fake gauge (ADR 0017 task 5; #514;
//! specs/core/runtime-memory.md, Tests). Each test installs its own gauge in its thread's meter
//! (`crate::mem::meter`), so the soft-cap boundary is exact and no other test's reservation is
//! seen. jpdf-syntax charges the process's meter, which has no gauge here, so only jpdf-cos'
//! own charges read this one.

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};
use jpdf_syntax::{Limits, ObjRef, XrefDocument};

use crate::{CosError, flat_page_count};

const MEMORY: CosError = CosError::LimitExceeded("memory");

/// A soft cap of 2^30 bytes (it fits a 32-bit `usize`). `reads` counts the calls of `counted`, one per check (a helper's
/// admission, a checkpoint). At read `at` (0-based) the gauge counts all but `left` bytes of
/// the soft cap, so that check passes exactly when it asks for at most `left`; every other read
/// counts nothing. `left == REFUSED` at read `at` counts every byte of the address space, so
/// that check fails whatever it asks for (a checkpoint too).
struct Fake {
    reads: AtomicUsize,
    at: AtomicUsize,
    left: AtomicUsize,
}

const SOFT: usize = 1 << 30;

const REFUSED: usize = usize::MAX;

impl Gauge for Fake {
    fn counted(&self) -> usize {
        let n = self.reads.fetch_add(1, SeqCst);
        if n != self.at.load(SeqCst) {
            0
        } else if self.left.load(SeqCst) == REFUSED {
            usize::MAX
        } else {
            SOFT.saturating_sub(self.left.load(SeqCst))
        }
    }

    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN.saturating_add(SOFT)
    }
}

impl Fake {
    /// Read `at` has `left` bytes of room (`usize::MAX` reads: none limited), reads reset.
    fn limit(&self, at: usize, left: usize) {
        self.at.store(at, SeqCst);
        self.left.store(left, SeqCst);
        self.reads.store(0, SeqCst);
    }

    /// Read `at` is refused, reads reset.
    fn refuse(&self, at: usize) {
        self.limit(at, REFUSED);
    }

    /// Nothing limited, reads reset.
    fn unlimited(&self) {
        self.limit(usize::MAX, 0);
    }

    fn reads(&self) -> usize {
        self.reads.load(SeqCst)
    }
}

/// Installs a fresh fake gauge in this test thread's meter.
fn fake() -> &'static Fake {
    let gauge: &'static Fake = Box::leak(Box::new(Fake {
        reads: AtomicUsize::new(0),
        at: AtomicUsize::new(usize::MAX),
        left: AtomicUsize::new(0),
    }));
    crate::mem::meter()
        .install(gauge)
        .expect("one gauge per test thread");
    gauge
}

/// A file with objects 1.. (`bodies`) in one classic xref section, `/Root 1 0 R`.
fn file(bodies: &[&[u8]]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (num, body) in (1..).zip(bodies) {
        offsets.push(out.len());
        out.extend(format!("{num} 0 obj\n").as_bytes());
        out.extend(*body);
        out.extend(b"\nendobj\n");
    }
    let xref_at = out.len();
    let size = offsets.len().saturating_add(1);
    out.extend(format!("xref\n0 {size}\n0000000000 65535 f\r\n").as_bytes());
    for o in &offsets {
        out.extend(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    out.extend(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

/// A catalog, a page tree root and `n` page leaves (objects 3 to `n + 2`); with `indirect`,
/// the root's `/Kids` is a reference to the array (object `n + 3`).
fn pages(n: u32, indirect: bool) -> Vec<u8> {
    let kids: String = (3..n.saturating_add(3))
        .map(|i| format!("{i} 0 R "))
        .collect();
    let kids = format!("[{kids}]");
    let root = if indirect {
        format!("<< /Type /Pages /Kids {} 0 R >>", n.saturating_add(3))
    } else {
        format!("<< /Type /Pages /Kids {kids} >>")
    };
    let mut bodies: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        root.into_bytes(),
    ];
    bodies.extend((0..n).map(|_| b"<< /Type /Page >>".to_vec()));
    if indirect {
        bodies.push(kids.into_bytes());
    }
    let refs: Vec<&[u8]> = bodies.iter().map(Vec::as_slice).collect();
    file(&refs)
}

fn count(data: &[u8]) -> Result<usize, CosError> {
    let doc = XrefDocument::parse(data, &Limits::default(), Box::new(jpdf_syntax::NoDecoder))?;
    flat_page_count(&doc, &Limits::default())
}

/// The reads of a walk over `n` kids, in order: the kid list's admission, one checkpoint per
/// kid while it is built, the seen-set's admission, one checkpoint per kid in the walk. The
/// pushes and inserts fit the capacity reserved up front and read nothing.
fn walk_reads(n: usize) -> usize {
    n.saturating_mul(2).saturating_add(2)
}

/// The kid list (`n × 8` bytes, exact capacity) and the seen set (`buckets × 9` bytes, the
/// `jpdf-mem` estimate: buckets the next power of two of `2n`, at least 4) each need exactly
/// their bytes of room, and one byte less is the memory limit, for a direct and an indirect
/// `/Kids` array. For 3 kids: 24 and 72 bytes.
#[test]
fn the_walk_needs_its_two_charges_exactly() {
    assert_eq!(size_of::<ObjRef>(), 8);
    assert_eq!(size_of::<(ObjRef, ())>(), 8);
    let gauge = fake();
    for indirect in [false, true] {
        let data = pages(3, indirect);
        gauge.unlimited();
        assert_eq!(count(&data), Ok(3), "indirect {indirect}");
        assert_eq!(gauge.reads(), walk_reads(3), "indirect {indirect}");
        for (read, bytes) in [(0, 24), (4, 72)] {
            gauge.limit(read, bytes);
            assert_eq!(count(&data), Ok(3), "indirect {indirect}, read {read}");
            gauge.limit(read, bytes - 1);
            assert_eq!(
                count(&data),
                Err(MEMORY),
                "indirect {indirect}, read {read}"
            );
            assert_eq!(gauge.reads(), read + 1, "the refusal ends the walk");
        }
    }
}

/// Each read of a walk refused in turn, alone: the memory limit, ending at that read.
#[test]
fn a_refusal_at_any_read_of_the_walk_is_the_memory_limit() {
    let gauge = fake();
    for indirect in [false, true] {
        let data = pages(3, indirect);
        for k in 0..walk_reads(3) {
            gauge.refuse(k);
            assert_eq!(count(&data), Err(MEMORY), "indirect {indirect}, read {k}");
            assert_eq!(gauge.reads(), k + 1, "indirect {indirect}, read {k}");
        }
    }
}

/// Both loops over the kids checkpoint once per kid: 100 more kids give 200 more reads.
#[test]
fn the_walk_checkpoints_each_kid_twice() {
    let gauge = fake();
    let reads = |n: u32| {
        gauge.unlimited();
        assert_eq!(count(&pages(n, false)), Ok(n as usize));
        gauge.reads()
    };
    assert_eq!(reads(110) - reads(10), 200);
}

/// The charge count of a walk over 3 kids: the list's capacity, 3 pushes, the set's
/// reservation and 3 inserts (specs/core/runtime-memory.md item 2).
#[test]
fn every_allocation_site_is_a_charge() {
    let data = pages(3, true);
    let before = crate::mem::charges();
    assert_eq!(count(&data), Ok(3));
    assert_eq!(crate::mem::charges() - before, 8);
}
