//! `CappedAlloc` counts every `GlobalAlloc` method exactly, and its peak (ADR 0017 Verification;
//! audit 0008's mutants of `charge`, `release`, `used` and `peak`, #516). Spec:
//! specs/core/allocator.md, Tests.
//!
//! The allocator is this test binary's global allocator, so it counts every allocation of the
//! process, and every difference read below must be the test's own. Under libtest another thread
//! (most likely libtest's main one) sometimes moved the counter between two reads: 5 runs in
//! 19 000 failed on macOS with 32 to 48 runs at once (#883). So this binary has no libtest
//! (`harness = false` in Cargo.toml, ADR 0032, P21): `main` reads its arguments first (`args`,
//! a closed set; anything else exits 101 before any check), then runs the checks on the
//! process's only thread, and only after the last read of the counter prints, and runs itself as
//! a child to check its own command line (`self_check`).
//!
//! Every allocator call between the first and the last read goes through `Meter::call`, which
//! reads the count and the peak right after the call and compares both exactly with the values
//! computed from the reads before it (ADR 0032 invariant 2).
#![forbid(unsafe_code)]

mod args;

use std::fmt::Arguments;
use std::hint::black_box;
use std::io::Write;
use std::process::{Command, ExitCode};

use jpdf_alloc::{CappedAlloc, HARD_CAP};

#[global_allocator]
static ALLOC: CappedAlloc = CappedAlloc::new(HARD_CAP);

/// The one test's name, as `--list` prints it and filters match it.
const NAME: &str = "every_method_is_counted_exactly";

/// The exit code for arguments outside the set (`args`), libtest's for arguments it can't read.
const BAD_ARGUMENTS: u8 = 101;

/// Set in the environment of `self_check`'s children, which then skip their own self-check, so a
/// `main` that ran the checks before reading its arguments can't spawn children without end.
const CHILD: &str = "JPDF_ALLOC_COUNT_CHILD";

/// The steps run once per floor, in this rising order: each run starts by allocating and freeing
/// a block of the floor's size, so that each of the run's blocks that sets a new peak is at least
/// that large (`steps`). Those sizes also depend on the process's history (its arguments, for
/// one), so `fixed_size` checks sizes that don't.
const PEAK_FLOORS: [usize; 3] = [0, 8_192, 65_536];

fn main() -> ExitCode {
    let args = match args::parse(std::env::args_os().skip(1)) {
        Ok(args) => args,
        Err(error) => {
            warn(format_args!("error: {error}"));
            return ExitCode::from(BAD_ARGUMENTS);
        }
    };
    if args.list {
        let listing = args.listing(NAME);
        if !listing.is_empty() && write!(std::io::stdout(), "{listing}").is_err() {
            return ExitCode::FAILURE;
        }
        return ExitCode::SUCCESS;
    }
    if !args.selects(NAME) {
        return ExitCode::SUCCESS;
    }
    // Every read of the counter happens in `checks`; printing and the children come after it.
    if let Err(failure) = checks() {
        warn(format_args!("test {NAME} ... FAILED: {failure}"));
        return ExitCode::FAILURE;
    }
    if std::env::var_os(CHILD).is_none()
        && let Err(failure) = self_check()
    {
        warn(format_args!(
            "test {NAME} ... FAILED: self-check: {failure}"
        ));
        return ExitCode::FAILURE;
    }
    if say(format_args!("test {NAME} ... ok")) {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Writes a line on stdout; false if it can't (a closed pipe), which the caller turns into a
/// failure instead of `println!`'s panic.
fn say(line: Arguments) -> bool {
    writeln!(std::io::stdout(), "{line}").is_ok()
}

/// Writes a line on stderr. If that fails there is nowhere left to report it, and the exit code
/// still says what happened.
fn warn(line: Arguments) {
    let _unreported = writeln!(std::io::stderr(), "{line}");
}

/// Runs every check. Its first line prints `running 1 test`, before the first read of the counter
/// (printing allocates), so any call of it shows on stdout: `self_check`'s `-Z` child, which must
/// print nothing there, then shows that `main` refused its arguments before calling it.
fn checks() -> Result<(), String> {
    if !say(format_args!("running 1 test")) {
        return Err("stdout can't be written".to_string());
    }
    let mut m = Meter::start();
    for floor in PEAK_FLOORS {
        steps(&mut m, floor).map_err(|failure| format!("floor {floor}: {failure}"))?;
    }
    // Every power of two from 16 bytes to 1 MiB, one byte less and one more, and the sizes the
    // reviewers saw `steps` use under libtest (6 706 or about 10 650 bytes; #885 S2.2, S4.1).
    for k in 4..=20 {
        let power = 1_usize.checked_shl(k).ok_or("2^k overflows")?;
        for size in [sub(power, 1)?, power, add(power, 1)?, 6_706, 10_645, 10_725] {
            fixed_size(&mut m, size).map_err(|failure| format!("size {size}: {failure}"))?;
        }
    }
    Ok(())
}

/// What one allocator call must do to the count.
#[derive(Debug, Clone, Copy)]
enum Change {
    Up(usize),
    Down(usize),
}
use Change::{Down, Up};

/// The count and the peak from the latest read.
#[derive(Debug)]
struct Meter {
    used: usize,
    peak: usize,
}

impl Meter {
    /// The first read.
    fn start() -> Self {
        Self {
            used: ALLOC.used(),
            peak: ALLOC.peak(),
        }
    }

    /// Makes exactly one allocator call (`call`), then reads the count and the peak and checks
    /// them exactly: the count must be the count read before plus `change`, the peak the larger
    /// of the peak read before and that count. Both expected values come only from the reads
    /// before the call. Nothing else here allocates, except a failure's message, and a failure
    /// ends the checks.
    fn call<T>(
        &mut self,
        step: &str,
        change: Change,
        call: impl FnOnce() -> T,
    ) -> Result<T, String> {
        let want_used = match change {
            Up(n) => add(self.used, n),
            Down(n) => sub(self.used, n),
        }
        .map_err(|failure| format!("{step}: {failure}"))?;
        let want_peak = self.peak.max(want_used);
        let out = call();
        let (used, peak) = (ALLOC.used(), ALLOC.peak());
        if used != want_used {
            return Err(format!(
                "{step} ({change:?}): the count is {used}, not {want_used}"
            ));
        }
        if peak != want_peak {
            return Err(format!(
                "{step} ({change:?}): the peak is {peak}, not {want_peak}"
            ));
        }
        (self.used, self.peak) = (used, peak);
        Ok(out)
    }
}

/// A check that reads no counter (a capacity, a call's result); its message is built only on a
/// failure.
fn check(ok: bool, what: &str) -> Result<(), String> {
    if ok {
        Ok(())
    } else {
        Err(format!("{what} failed"))
    }
}

fn add(a: usize, b: usize) -> Result<usize, String> {
    a.checked_add(b)
        .ok_or_else(|| format!("{a} + {b} overflows"))
}

fn sub(a: usize, b: usize) -> Result<usize, String> {
    a.checked_sub(b)
        .ok_or_else(|| format!("{a} - {b} underflows"))
}

/// Each method once, with the steps that set a new peak asking for the room between the count
/// and the peak plus a few bytes, so that the peak's exact value is pinned at a fresh peak, not
/// only kept (`black_box` keeps the optimizer from removing an unused allocation).
fn steps(m: &mut Meter, floor: usize) -> Result<(), String> {
    // Setup: raise the peak to at least the floor (no call at all for a floor of 0).
    let block = m.call("the floor's alloc", Up(floor), || {
        black_box(Vec::<u8>::with_capacity(floor))
    })?;
    m.call("the floor's dealloc", Down(floor), || {
        drop(black_box(block))
    })?;
    let start = m.used;

    // alloc: a new peak, 100 bytes above the old one.
    let n = add(sub(m.peak, m.used)?, 100)?;
    let a = m.call("alloc", Up(n), || black_box(Vec::<u8>::with_capacity(n)))?;
    // dealloc: the peak stays.
    m.call("dealloc", Down(n), || drop(black_box(a)))?;

    // alloc_zeroed (`vec![0; n]`): a new peak 200 bytes above the old one, from below it.
    let n = add(sub(m.peak, m.used)?, 200)?;
    let z = m.call("alloc_zeroed", Up(n), || black_box(vec![0_u8; n]))?;
    m.call("alloc_zeroed's dealloc", Down(n), || drop(black_box(z)))?;

    // An allocation at least 200 bytes under the peak leaves the peak alone.
    let mut w = m.call("alloc under the peak", Up(64), || {
        black_box(Vec::<u8>::with_capacity(64))
    })?;

    // realloc up (`try_reserve_exact` past the capacity of an empty `Vec`): a new peak 300 bytes
    // above the old one.
    let grow = add(sub(m.peak, m.used)?, 300)?;
    let to = add(grow, 64)?;
    let grown = m.call("realloc up", Up(grow), || w.try_reserve_exact(to))?;
    check(grown.is_ok() && w.capacity() == to, "realloc up's capacity")?;

    // realloc down (`shrink_to`): the peak stays.
    m.call("realloc down", Down(sub(to, 10)?), || w.shrink_to(10))?;
    check(w.capacity() == 10, "realloc down's capacity")?;

    m.call("realloc's dealloc", Down(10), || drop(black_box(w)))?;
    check(m.used == start, "every block was given back")
}

/// The methods for blocks of a fixed size, which no history of the process moves.
fn fixed_size(m: &mut Meter, size: usize) -> Result<(), String> {
    let start = m.used;

    // realloc up from 10 bytes to `size`, then down to 10.
    let mut w = m.call("alloc of 10", Up(10), || {
        black_box(Vec::<u8>::with_capacity(10))
    })?;
    let grown = m.call("realloc up", Up(sub(size, 10)?), || {
        w.try_reserve_exact(size)
    })?;
    check(
        grown.is_ok() && w.capacity() == size,
        "realloc up's capacity",
    )?;
    m.call("realloc down", Down(sub(size, 10)?), || w.shrink_to(10))?;
    check(w.capacity() == 10, "realloc down's capacity")?;
    m.call("dealloc of 10", Down(10), || drop(black_box(w)))?;

    // alloc and alloc_zeroed of `size`, each then freed.
    let a = m.call("alloc", Up(size), || {
        black_box(Vec::<u8>::with_capacity(size))
    })?;
    m.call("dealloc", Down(size), || drop(black_box(a)))?;
    let z = m.call("alloc_zeroed", Up(size), || black_box(vec![0_u8; size]))?;
    m.call("alloc_zeroed's dealloc", Down(size), || drop(black_box(z)))?;
    check(m.used == start, "every block was given back")
}

/// Runs this binary as a child five times, after the last read of the counter (ADR 0032
/// Verification): with `-Z unstable-options`, outside the set, it must exit 101 with nothing on
/// stdout (so `checks`, whose first line prints, never ran) and only the argument's error on
/// stderr; with `--list --format terse`, as nextest lists, it must print exactly `<name>: test`,
/// nothing on stderr, and exit 0, and with `--ignored` added, print nothing and exit 0; and with
/// `--list --format terse` again, and with `--exact <name>`, each with a stdout whose reader is
/// closed, it must exit 1 (a failed write, not a panic): the listing with nothing on stderr, the
/// run with its failure line there.
fn self_check() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("current_exe: {e}"))?;
    let run = |args: &[&str]| {
        Command::new(&exe)
            .args(args)
            .env(CHILD, "1")
            .output()
            .map_err(|e| format!("{args:?}: {e}"))
    };

    let refused = run(&["-Z", "unstable-options"])?;
    let stderr = String::from_utf8_lossy(&refused.stderr);
    if refused.status.code() != Some(i32::from(BAD_ARGUMENTS))
        || !refused.stdout.is_empty()
        || stderr.lines().count() != 1
        || !stderr.starts_with("error: argument -Z ")
    {
        return Err(format!(
            "-Z unstable-options: {}, stdout {:?}, stderr {stderr:?}",
            refused.status,
            String::from_utf8_lossy(&refused.stdout)
        ));
    }

    // nextest's two listings: the test, and no ignored test.
    let listing = format!("{NAME}: test\n");
    for (args, want) in [
        (&["--list", "--format", "terse"][..], listing.as_str()),
        (&["--list", "--format", "terse", "--ignored"][..], ""),
    ] {
        let listed = run(args)?;
        if !listed.status.success() || listed.stdout != want.as_bytes() || !listed.stderr.is_empty()
        {
            return Err(format!(
                "{args:?}: {}, stdout {:?}, stderr {:?}",
                listed.status,
                String::from_utf8_lossy(&listed.stdout),
                String::from_utf8_lossy(&listed.stderr)
            ));
        }
    }

    // A stdout whose reader is closed: the listing's write fails (exit 1, nothing on stderr),
    // and so does a run's first line (exit 1, the failure on stderr). This checks the exit status
    // and stderr only: that the first line comes before the first counter read is in `checks`.
    let failed_run = format!("test {NAME} ... FAILED: stdout can't be written\n");
    for (args, want_stderr) in [
        (&["--list", "--format", "terse"][..], ""),
        (&["--exact", NAME][..], failed_run.as_str()),
    ] {
        let (reader, writer) = std::io::pipe().map_err(|e| format!("pipe: {e}"))?;
        drop(reader);
        let closed = Command::new(&exe)
            .args(args)
            .env(CHILD, "1")
            .stdout(writer)
            .output()
            .map_err(|e| format!("{args:?}, stdout closed: {e}"))?;
        if closed.status.code() != Some(1) || closed.stderr != want_stderr.as_bytes() {
            return Err(format!(
                "{args:?}, stdout closed: {}, stderr {:?}",
                closed.status,
                String::from_utf8_lossy(&closed.stderr)
            ));
        }
    }
    Ok(())
}
