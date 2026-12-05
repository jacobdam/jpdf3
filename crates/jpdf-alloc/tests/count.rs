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
//! libtest's command line that Cargo and nextest use (`parse`).
#![forbid(unsafe_code)]

use std::hint::black_box;
use std::process::ExitCode;

use jpdf_alloc::{CappedAlloc, HARD_CAP};

#[global_allocator]
static ALLOC: CappedAlloc = CappedAlloc::new(HARD_CAP);

/// The one test's name, as `--list` prints it and filters match it.
const NAME: &str = "every_method_is_counted_exactly";

/// libtest's options without a value that this binary accepts. Cargo and nextest pass
/// `--list`, `--ignored`, `--exact` and `--nocapture`; the others are accepted and change
/// nothing here (`--include-ignored` adds ignored tests, and there are none).
const FLAGS: &str = "--list --ignored --include-ignored --exact --nocapture --no-capture \
                     --show-output --quiet -q --test --bench";

/// libtest's options with a value, given as `--opt value` or `--opt=value` (`-Z value` or
/// `-Zvalue`). Only `--skip`'s value is read; the output is plain text whatever `--format` says.
const VALUE_OPTIONS: &str = "--format --test-threads --skip --color --logfile --shuffle-seed -Z";

/// The steps run once per floor, in this rising order: before each run but the first, a block of
/// the floor's size is allocated and freed, so that each of the run's blocks that sets a new peak
/// is at least that large (`steps`). Those sizes also depend on the process's history (its
/// arguments, for one), as they did under libtest (6 706 or about 10 650 bytes, by machine and
/// runner, #885 S2.2, R4.1), so `fixed_sizes` pins sizes that don't.
const PEAK_FLOORS: [usize; 3] = [0, 8_192, 65_536];

/// libtest's exit code for arguments it can't read.
const BAD_ARGUMENTS: u8 = 101;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (list, selected) = match parse(&args) {
        Ok(parsed) => parsed,
        Err(error) => {
            eprintln!("error: {error}");
            return ExitCode::from(BAD_ARGUMENTS);
        }
    };
    if list {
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
    let outcome = PEAK_FLOORS
        .into_iter()
        .try_for_each(|floor| steps(floor).map_err(|failure| format!("floor {floor}: {failure}")))
        .and_then(|()| fixed_sizes());
    match outcome {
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

/// Reads the arguments in one pass, as libtest's parser does: an option's value is the text after
/// its `=`, or else the next argument whatever it looks like (`--skip --ignored` skips the
/// pattern `--ignored`); every argument after `--`, and every other one not starting with `-`, is
/// a filter; any other argument starting with `-`, a value `check_value` refuses, and
/// `--ignored` with `--include-ignored` are errors, as in libtest (`--help` too, where libtest
/// prints its usage). Returns whether to list, and whether libtest would run (or list) the test:
/// not with `--ignored` (it isn't ignored), not when a `--skip` value matches it, and, when there
/// are filters, only when one matches it. A filter or `--skip` value matches when the name holds it,
/// or equals it under `--exact`.
fn parse(args: &[String]) -> Result<(bool, bool), String> {
    let mut flags = Vec::new();
    let (mut unstable, mut needs_unstable) = (false, None);
    let mut skips = Vec::new();
    let mut filters = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg == "--" {
            filters.extend(iter.by_ref().map(String::as_str));
        } else if arg == "-" || !arg.starts_with('-') {
            filters.push(arg.as_str());
        } else if FLAGS.split_whitespace().any(|f| f == arg) {
            flags.push(arg.as_str());
        } else {
            let (option, attached) = match arg.split_once('=') {
                Some((option, value)) if option.starts_with("--") => (option, Some(value)),
                _ if arg.starts_with("-Z") && arg.len() > 2 => ("-Z", arg.get(2..)),
                _ => (arg.as_str(), None),
            };
            if !VALUE_OPTIONS.split_whitespace().any(|o| o == option) {
                return Err(format!("unknown option {arg}"));
            }
            let value = match attached {
                Some(value) => value,
                None => iter
                    .next()
                    .ok_or_else(|| format!("{option} needs a value"))?,
            };
            check_value(option, value)?;
            unstable |= option == "-Z" && value == "unstable-options";
            if option == "--shuffle-seed"
                || (option == "--format" && ["json", "junit"].contains(&value))
            {
                needs_unstable = Some(arg.as_str());
            }
            if option == "--skip" {
                skips.push(value);
            }
        }
    }
    if let Some(arg) = needs_unstable.filter(|_| !unstable) {
        return Err(format!("{arg} needs -Z unstable-options"));
    }
    let has = |flag: &str| flags.contains(&flag);
    if has("--ignored") && has("--include-ignored") {
        return Err("--ignored and --include-ignored are mutually exclusive".to_string());
    }
    let exact = has("--exact");
    let matches = |pattern: &&str| {
        if exact {
            *pattern == NAME
        } else {
            NAME.contains(*pattern)
        }
    };
    let selected = !has("--ignored")
        && !skips.iter().any(matches)
        && (filters.is_empty() || filters.iter().any(matches));
    Ok((has("--list"), selected))
}

/// Refuses a value libtest refuses: a thread count that isn't a positive integer, a format other
/// than libtest's four, a color other than its three, a shuffle seed that isn't an integer
/// (`parse` refuses `json`, `junit` and a seed without `-Z unstable-options`, as stable libtest).
fn check_value(option: &str, value: &str) -> Result<(), String> {
    let ok = match option {
        "--test-threads" => value.parse::<usize>().is_ok_and(|n| n > 0),
        "--format" => ["pretty", "terse", "json", "junit"].contains(&value),
        "--color" => ["auto", "always", "never"].contains(&value),
        "--shuffle-seed" => value.parse::<u64>().is_ok(),
        _ => true,
    };
    if ok {
        Ok(())
    } else {
        Err(format!("{option}: bad value {value}"))
    }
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
fn steps(floor: usize) -> Result<(), String> {
    drop(black_box(Vec::<u8>::with_capacity(floor)));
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

/// The checks of `steps` for blocks of fixed sizes, which no history of the process moves: every
/// power of two from 16 bytes to 1 MiB, one byte less and one more, and the realloc down sizes
/// the reviewers saw under libtest (#885 S4.1, R4.1). Each call changes the count by exactly the
/// block's size or the difference, and the peak becomes exactly the larger of the old peak and
/// the new count.
fn fixed_sizes() -> Result<(), String> {
    for k in 4..=20 {
        let power = 1_usize.checked_shl(k).ok_or("2^k overflows")?;
        for size in [sub(power, 1)?, power, add(power, 1)?, 6_706, 10_645, 10_725] {
            fixed_size(size).map_err(|failure| format!("size {size}: {failure}"))?;
        }
    }
    Ok(())
}

fn fixed_size(size: usize) -> Result<(), String> {
    // realloc up from 10 bytes to `size`, then down to 10.
    let mut w: Vec<u8> = black_box(Vec::with_capacity(10));
    let (u, p) = (ALLOC.used(), ALLOC.peak());
    let grown = w.try_reserve_exact(size);
    let (u1, p1) = (ALLOC.used(), ALLOC.peak());
    w.shrink_to(10);
    let (u2, p2) = (ALLOC.used(), ALLOC.peak());
    check_eq!(grown, Ok(()), "realloc up passes");
    check_eq!(u1, add(u, sub(size, 10)?)?, "realloc up");
    check_eq!(p1, p.max(u1), "realloc up's peak");
    check_eq!(w.capacity(), 10, "realloc down's capacity");
    check_eq!(u2, u, "realloc down");
    check_eq!(p2, p1, "a shrink keeps the peak");
    drop(black_box(w));

    // alloc and alloc_zeroed of `size`, each then freed.
    let u = ALLOC.used();
    let a: Vec<u8> = black_box(Vec::with_capacity(size));
    let (u1, p1) = (ALLOC.used(), ALLOC.peak());
    drop(black_box(a));
    let u2 = ALLOC.used();
    let z: Vec<u8> = black_box(vec![0; size]);
    let (u3, p3) = (ALLOC.used(), ALLOC.peak());
    drop(black_box(z));
    check_eq!(u1, add(u, size)?, "alloc");
    check_eq!(p1, p2.max(u1), "alloc's peak");
    check_eq!(u2, u, "dealloc");
    check_eq!(u3, add(u, size)?, "alloc_zeroed");
    check_eq!(p3, p1.max(u3), "alloc_zeroed's peak");
    check_eq!(ALLOC.used(), u, "every block was given back");
    Ok(())
}
