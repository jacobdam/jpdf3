//! `CappedAlloc` counts every `GlobalAlloc` method exactly, and its peak (ADR 0017 Verification;
//! audit 0008's mutants of `charge`, `release`, `used` and `peak`, #516). Spec:
//! specs/core/allocator.md, Tests.
//!
//! The allocator is this test binary's global allocator, so it counts every allocation of the
//! process, and every difference read below must be the test's own. libtest runs a test in a
//! thread of its own while its main thread goes on, and on macOS under load another thread
//! (most likely libtest's main one) moved the counter between two reads: 5 runs in 19 000 failed
//! with 32 to 48 runs at once, with and without `--test-threads=1`, the count 160 to 956 bytes
//! off (#883). So this binary has no libtest (`harness = false` in Cargo.toml): `main` runs the
//! steps on the process's only thread, after reading its arguments, and takes the part of
//! libtest's command line that Cargo and nextest use (`selected`).
#![forbid(unsafe_code)]

use std::hint::black_box;
use std::process::ExitCode;

use jpdf_alloc::{CappedAlloc, HARD_CAP};

#[global_allocator]
static ALLOC: CappedAlloc = CappedAlloc::new(HARD_CAP);

/// The one test's name, as `--list` prints it and filters match it.
const NAME: &str = "every_method_is_counted_exactly";

/// libtest's options that take their value in the next argument, which is no filter then.
const VALUE_OPTIONS: &str = "--format --test-threads --skip --color --logfile -Z";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let selected = selected(&args);
    if args.iter().any(|a| a == "--list") {
        if selected {
            println!("{NAME}: test");
        }
        return ExitCode::SUCCESS;
    }
    if !selected {
        println!("running 0 tests");
        return ExitCode::SUCCESS;
    }
    // Every read of the counter happens in `steps`; printing comes after it.
    match steps() {
        Ok(()) => {
            println!("test {NAME} ... ok");
            ExitCode::SUCCESS
        }
        Err(failure) => {
            eprintln!("test {NAME} ... FAILED: {failure}");
            ExitCode::FAILURE
        }
    }
}

/// Whether libtest would run (or list) the test with these arguments: not with `--ignored` (it
/// isn't ignored) unless `--include-ignored` is there too, not when a `--skip` value matches it,
/// and, when there are filters, only when one matches it. A filter or `--skip` value matches
/// when the name holds it, or equals it under `--exact`.
fn selected(args: &[String]) -> bool {
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let exact = has("--exact");
    let matches = |pattern: &str| {
        if exact {
            pattern == NAME
        } else {
            NAME.contains(pattern)
        }
    };
    let mut filters = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--skip" {
            if iter.next().is_some_and(|skip| matches(skip)) {
                return false;
            }
        } else if VALUE_OPTIONS.split(' ').any(|o| o == arg) {
            iter.next();
        } else if !arg.starts_with('-') {
            filters.push(arg.as_str());
        }
    }
    if has("--ignored") && !has("--include-ignored") {
        return false;
    }
    filters.is_empty() || filters.into_iter().any(matches)
}

/// Returns `Err` with the check's name and both values when they differ. The message is built
/// only on a failure, after the last read.
macro_rules! check_eq {
    ($left:expr, $right:expr, $what:expr) => {{
        let (left, right) = ($left, $right);
        if left != right {
            return Err(format!("{}: {left:?} != {right:?}", $what));
        }
    }};
}

fn add(a: usize, b: usize) -> Result<usize, String> {
    a.checked_add(b)
        .ok_or_else(|| format!("{a} + {b} overflows"))
}

fn sub(a: usize, b: usize) -> Result<usize, String> {
    a.checked_sub(b)
        .ok_or_else(|| format!("{a} - {b} underflows"))
}

/// Each step reads the counter, makes one allocator call through a safe std API, and reads it
/// again; nothing in between allocates (the sums are checked arithmetic, `black_box` keeps the
/// optimizer from removing an unused allocation). Every step that should set a new peak first
/// asks for the room between the count and the old peak plus a few bytes, so the peak's exact
/// value is pinned too, not only that it grew.
fn steps() -> Result<(), String> {
    let start = ALLOC.used();

    // alloc: a new peak, `room + 100` bytes above the count.
    let (u, p) = (ALLOC.used(), ALLOC.peak());
    let n = add(sub(p, u)?, 100)?;
    let a: Vec<u8> = black_box(Vec::with_capacity(n));
    let (u1, p1) = (ALLOC.used(), ALLOC.peak());
    check_eq!(u1, add(u, n)?, "alloc");
    check_eq!(p1, add(p, 100)?, "alloc's peak");
    check_eq!(p1, u1, "alloc's peak is the count");

    // dealloc: the count drops by exactly the block's size; the peak stays.
    drop(black_box(a));
    let (u2, p2) = (ALLOC.used(), ALLOC.peak());
    check_eq!(u2, u, "dealloc");
    check_eq!(p2, p1, "a dealloc keeps the peak");

    // alloc_zeroed (`vec![0; n]`): a new peak 200 bytes above the old one, from below it.
    let n = add(sub(p2, u2)?, 200)?;
    let z: Vec<u8> = black_box(vec![0; n]);
    let (u3, p3) = (ALLOC.used(), ALLOC.peak());
    check_eq!(u3, add(u2, n)?, "alloc_zeroed");
    check_eq!(p3, add(p2, 200)?, "alloc_zeroed's peak");

    // An allocation that stays under the peak leaves the peak alone.
    drop(black_box(z));
    let mut w: Vec<u8> = black_box(Vec::with_capacity(64));
    let (u4, p4) = (ALLOC.used(), ALLOC.peak());
    check_eq!(u4, add(u2, 64)?, "alloc under the peak");
    check_eq!(p4, p3, "an allocation under the peak keeps it");

    // realloc up (`try_reserve_exact` past the capacity of an empty `Vec`): the count grows by
    // the difference, to a new peak 300 bytes above the old one.
    let grow = add(sub(p4, u4)?, 300)?;
    let to = add(grow, 64)?;
    let grown = w.try_reserve_exact(to);
    let (u5, p5) = (ALLOC.used(), ALLOC.peak());
    check_eq!(grown, Ok(()), "realloc up passes");
    check_eq!(w.capacity(), to, "realloc up's capacity");
    check_eq!(u5, add(u4, grow)?, "realloc up");
    check_eq!(p5, add(p4, 300)?, "realloc's peak");

    // realloc down (`shrink_to`): the count drops by the difference; the peak stays.
    w.shrink_to(10);
    let (u6, p6) = (ALLOC.used(), ALLOC.peak());
    check_eq!(w.capacity(), 10, "realloc down's capacity");
    check_eq!(u6, sub(u4, 54)?, "realloc down");
    check_eq!(p6, p5, "a shrink keeps the peak");

    drop(black_box(w));
    check_eq!(ALLOC.used(), start, "every block was given back");
    let (peak, used) = (ALLOC.peak(), ALLOC.used());
    if peak < used {
        return Err(format!("the peak {peak} is below the count {used}"));
    }
    Ok(())
}
