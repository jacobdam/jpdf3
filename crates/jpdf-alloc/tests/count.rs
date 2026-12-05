//! `CappedAlloc` counts every `GlobalAlloc` method exactly, and its peak (ADR 0017 Verification;
//! audit 0008's mutants of `charge`, `release`, `used` and `peak`, #516). Spec:
//! specs/core/allocator.md, Tests.
//!
//! The allocator is this test binary's global allocator, so it counts every allocation of the
//! process. The binary holds one test on purpose: a second test here would run beside it under
//! `cargo test` and allocate between its reads. Another thread of the process (most likely
//! libtest's, which the test doesn't control) still can: on macOS with 32 to 48 runs at once, 5
//! runs in 19 000 failed one step, with and without `--test-threads=1`, the count 160 to 956
//! bytes off (#883). So the steps run up to `ATTEMPTS` times and the test passes on the first
//! attempt with every check right. Only another thread moves the counter between two reads of one
//! attempt, so a counting bug, which gives the same wrong count each time, fails every attempt.
#![forbid(unsafe_code)]

use std::hint::black_box;

use jpdf_alloc::{CappedAlloc, HARD_CAP};

#[global_allocator]
static ALLOC: CappedAlloc = CappedAlloc::new(HARD_CAP);

/// How many times the steps may run. With the attempts in place, 3 runs in 16 000 at the same
/// load needed a second attempt and none a third; the third is a margin.
const ATTEMPTS: usize = 3;

/// Returns `Err` with the check's name and both values when they differ. The message is built
/// only on a failure, after the attempt's last read.
macro_rules! check_eq {
    ($left:expr, $right:expr, $what:expr) => {{
        let (left, right) = ($left, $right);
        if left != right {
            return Err(format!("{}: {left:?} != {right:?}", $what));
        }
    }};
}

#[test]
fn every_method_is_counted_exactly() {
    let mut failures = Vec::new();
    for _ in 0..ATTEMPTS {
        match steps() {
            Ok(()) => return,
            Err(failure) => failures.push(failure),
        }
    }
    panic!("every attempt failed: {failures:?}");

    /// Each step reads the counter, makes one allocator call through a safe std API, and reads it
    /// again; nothing in between allocates (the sums are checked arithmetic, `black_box` keeps the
    /// optimizer from removing an unused allocation). Every step that should set a new peak first
    /// asks for the room between the count and the old peak plus a few bytes, so the peak's exact
    /// value is pinned too, not only that it grew.
    fn steps() -> Result<(), String> {
        let start = ALLOC.used();

        // alloc: a new peak, `room + 100` bytes above the count.
        let (u, p) = (ALLOC.used(), ALLOC.peak());
        let n = p.checked_sub(u).unwrap().checked_add(100).unwrap();
        let a: Vec<u8> = black_box(Vec::with_capacity(n));
        let (u1, p1) = (ALLOC.used(), ALLOC.peak());
        check_eq!(u1, u.checked_add(n).unwrap(), "alloc");
        check_eq!(p1, p.checked_add(100).unwrap(), "alloc's peak");
        check_eq!(p1, u1, "alloc's peak is the count");

        // dealloc: the count drops by exactly the block's size; the peak stays.
        drop(black_box(a));
        let (u2, p2) = (ALLOC.used(), ALLOC.peak());
        check_eq!(u2, u, "dealloc");
        check_eq!(p2, p1, "a dealloc keeps the peak");

        // alloc_zeroed (`vec![0; n]`): a new peak 200 bytes above the old one, from below it.
        let n = p2.checked_sub(u2).unwrap().checked_add(200).unwrap();
        let z: Vec<u8> = black_box(vec![0; n]);
        let (u3, p3) = (ALLOC.used(), ALLOC.peak());
        check_eq!(u3, u2.checked_add(n).unwrap(), "alloc_zeroed");
        check_eq!(p3, p2.checked_add(200).unwrap(), "alloc_zeroed's peak");

        // An allocation that stays under the peak leaves the peak alone.
        drop(black_box(z));
        let mut w: Vec<u8> = black_box(Vec::with_capacity(64));
        let (u4, p4) = (ALLOC.used(), ALLOC.peak());
        check_eq!(u4, u2.checked_add(64).unwrap(), "alloc under the peak");
        check_eq!(p4, p3, "an allocation under the peak keeps it");

        // realloc up (`try_reserve_exact` past the capacity of an empty `Vec`): the count grows by
        // the difference, to a new peak 300 bytes above the old one.
        let grow = p4.checked_sub(u4).unwrap().checked_add(300).unwrap();
        let to = grow.checked_add(64).unwrap();
        let grown = w.try_reserve_exact(to);
        let (u5, p5) = (ALLOC.used(), ALLOC.peak());
        assert_eq!(grown, Ok(()));
        assert_eq!(w.capacity(), to);
        check_eq!(u5, u4.checked_add(grow).unwrap(), "realloc up");
        check_eq!(p5, p4.checked_add(300).unwrap(), "realloc's peak");

        // realloc down (`shrink_to`): the count drops by the difference; the peak stays.
        w.shrink_to(10);
        let (u6, p6) = (ALLOC.used(), ALLOC.peak());
        assert_eq!(w.capacity(), 10);
        check_eq!(u6, u4.checked_sub(54).unwrap(), "realloc down");
        check_eq!(p6, p5, "a shrink keeps the peak");

        drop(black_box(w));
        check_eq!(ALLOC.used(), start, "every block was given back");
        let (peak, used) = (ALLOC.peak(), ALLOC.used());
        if peak < used {
            return Err(format!("the peak {peak} is below the count {used}"));
        }
        Ok(())
    }
}
