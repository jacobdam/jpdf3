//! `CappedAlloc` refuses one byte past its cap and passes at it, for alloc, realloc and
//! alloc_zeroed, at the hard cap `H` itself and at a lowered cap; the cap only goes down; a
//! shrink passes under a cap lowered below the count; and its `jpdf_mem::Gauge` impl reports
//! the count and the cap (ADR 0017 Verification; audit 0008's mutants of `charge`'s `<=`,
//! `lower_cap` and `cap`, #516). Spec: specs/core/allocator.md, Tests.
//!
//! One test per binary, as in count.rs: the counts read here are exact only while nothing else
//! in the process allocates. The steps at the cap ask the system for up to `H` (1.5 GiB) of
//! address space, which is never written: `try_reserve_exact` leaves it untouched and
//! `vec![0; n]` gets it zeroed from `calloc`.
#![forbid(unsafe_code)]

use std::hint::black_box;
use std::process::Command;

use jpdf_alloc::{CappedAlloc, HARD_CAP, MIB};
use jpdf_mem::{Gauge, MemError, Meter, SOFT_CAP_MARGIN};

#[global_allocator]
static ALLOC: CappedAlloc = CappedAlloc::new(HARD_CAP);

/// Set in the child process that checks alloc_zeroed's refusal: std has no fallible zeroed
/// allocation on stable, so `vec![0; n]` past the cap aborts (`handle_alloc_error`), and only a
/// child process can show it.
const ZEROED_CHILD: &str = "JPDF_ALLOC_TEST_ZEROED_CHILD";

const TEST_NAME: &str = "the_cap_refuses_one_byte_past_it";

#[test]
fn the_cap_refuses_one_byte_past_it() {
    if std::env::var_os(ZEROED_CHILD).is_some() {
        // alloc_zeroed at `H` exactly passes, one byte past it is refused (an abort). stderr is
        // unbuffered, so the lines written between the reads allocate nothing.
        let room = HARD_CAP.checked_sub(ALLOC.used()).unwrap();
        let at: Vec<u8> = black_box(vec![0; room]);
        let at_cap = ALLOC.used();
        drop(black_box(at));
        eprintln!("at={at_cap}");
        let over = HARD_CAP
            .checked_sub(ALLOC.used())
            .unwrap()
            .checked_add(1)
            .unwrap();
        eprintln!("over={over}");
        let past: Vec<u8> = black_box(vec![0; over]);
        eprintln!("not refused: {}", past.len());
        return;
    }

    // alloc_zeroed, in a child process (before anything here lowers the cap).
    let child = Command::new(std::env::current_exe().unwrap())
        .args([TEST_NAME, "--exact", "--nocapture", "--test-threads=1"])
        .env(ZEROED_CHILD, "1")
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&child.stderr);
    let field = |name: &str| -> Option<usize> {
        err.lines()
            .find_map(|l| l.strip_prefix(name))
            .and_then(|v| v.parse().ok())
    };
    assert_eq!(field("at="), Some(HARD_CAP), "zeroed at the cap: {err}");
    let over = field("over=").unwrap();
    assert!(
        err.contains(&format!("memory allocation of {over} bytes failed")),
        "zeroed one byte past the cap must be refused: {err}"
    );
    assert!(!err.contains("not refused"), "{err}");
    assert!(!child.status.success());
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(child.status.signal(), Some(6), "SIGABRT: {err}");
    }

    // The cap and the gauge.
    assert_eq!(ALLOC.cap(), HARD_CAP);
    assert_eq!(Gauge::hard_cap(&ALLOC), HARD_CAP);
    assert_eq!(Gauge::counted(&ALLOC), ALLOC.used());
    let meter = Meter::new();
    assert_eq!(meter.install(&ALLOC), Ok(()));
    let soft = HARD_CAP.checked_sub(SOFT_CAP_MARGIN).unwrap();
    assert_eq!(meter.soft_cap(), Some(soft));
    // jpdf-mem's soft cap reads this gauge: a check reaching `S` exactly passes, one byte more
    // is refused.
    let room = soft.checked_sub(ALLOC.used()).unwrap();
    let at_soft = meter.check(room);
    let past_soft = meter.check(room.checked_add(1).unwrap());
    assert_eq!(at_soft, Ok(()));
    assert_eq!(
        past_soft,
        Err(MemError::SoftCap {
            requested: room.checked_add(1).unwrap()
        })
    );

    // alloc at `H`: one byte past is refused and charges nothing, exactly `H` passes, and then
    // even one more byte is refused.
    let mut v: Vec<u8> = Vec::new();
    let mut one: Vec<u8> = Vec::new();
    let before = ALLOC.used();
    let room = HARD_CAP.checked_sub(before).unwrap();
    let past = v.try_reserve_exact(room.checked_add(1).unwrap());
    let after_refusal = ALLOC.used();
    let at = v.try_reserve_exact(room);
    let (full, peak) = (ALLOC.used(), ALLOC.peak());
    let one_more = one.try_reserve_exact(1);
    drop(black_box(v));
    assert!(past.is_err(), "alloc one byte past H");
    assert_eq!(after_refusal, before, "a refusal charges nothing");
    assert_eq!(at, Ok(()), "alloc up to H");
    assert_eq!((full, peak), (HARD_CAP, HARD_CAP));
    assert!(one_more.is_err(), "one byte at a full cap");
    assert_eq!(ALLOC.used(), before);

    // realloc at `H`: growing a 16-byte block by `room + 1` is refused and leaves the block as
    // it was; growing it by `room` passes.
    let mut w: Vec<u8> = black_box(Vec::with_capacity(16));
    let before = ALLOC.used();
    let room = HARD_CAP.checked_sub(before).unwrap();
    let past = w.try_reserve_exact(room.checked_add(17).unwrap());
    let after_refusal = ALLOC.used();
    let kept = w.capacity();
    let at = w.try_reserve_exact(room.checked_add(16).unwrap());
    let full = ALLOC.used();
    drop(black_box(w));
    assert!(past.is_err(), "realloc one byte past H");
    assert_eq!((after_refusal, kept), (before, 16));
    assert_eq!(at, Ok(()), "realloc up to H");
    assert_eq!(full, HARD_CAP);

    // The cap never goes up.
    for higher in [HARD_CAP.checked_add(1).unwrap(), usize::MAX] {
        ALLOC.lower_cap(higher);
        assert_eq!(ALLOC.cap(), HARD_CAP);
    }

    // A cap lowered below the count: every new byte is refused, a shrink (which charges
    // nothing) still passes, and the room it frees is usable up to the new cap exactly. A
    // refused shrink would abort here (`shrink_to` has no fallible form).
    let mut big: Vec<u8> = black_box(Vec::with_capacity(MIB));
    let used = ALLOC.used();
    let lowered = used.checked_sub(1).unwrap();
    ALLOC.lower_cap(lowered);
    let cap = ALLOC.cap();
    let gauge_cap = Gauge::hard_cap(&ALLOC);
    let soft = meter.soft_cap();
    let refused = one.try_reserve_exact(1);
    let after_refusal = ALLOC.used();
    big.shrink_to(MIB / 2);
    let shrunk = ALLOC.used();
    let room = lowered.checked_sub(shrunk).unwrap();
    let mut last: Vec<u8> = Vec::new();
    let past = last.try_reserve_exact(room.checked_add(1).unwrap());
    let at = last.try_reserve_exact(room);
    let full = ALLOC.used();
    drop(black_box(last));
    ALLOC.lower_cap(HARD_CAP);
    assert_eq!((cap, gauge_cap), (lowered, lowered));
    assert_eq!(soft, Some(0), "S saturates at 0 under a cap below 128 MiB");
    assert!(refused.is_err(), "a byte over a lowered cap");
    assert_eq!(after_refusal, used);
    assert_eq!(big.capacity(), MIB / 2);
    assert_eq!(
        shrunk,
        used.checked_sub(MIB / 2).unwrap(),
        "a shrink passes"
    );
    assert!(past.is_err(), "one byte past a lowered cap");
    assert_eq!(at, Ok(()), "up to a lowered cap");
    assert_eq!(full, lowered);
    assert_eq!(ALLOC.cap(), lowered, "lowering never raises");
}
