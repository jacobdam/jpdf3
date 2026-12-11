//! jpdf-cli's charging path for its input-sized allocations: the argument list and the
//! failure messages go through these wrappers over `jpdf-mem`, and each chunk read takes its
//! checkpoint here; the chunks' copies are charged by the store's `supply` in jpdf-syntax (ADR
//! 0017 §2, task 5; docs/PRINCIPLES.md P8; specs/core/runtime-memory.md item 4). A refused charge, whatever its `MemError`
//! variant, is the failure `limit exceeded: memory`, exit 2.
//!
//! It also sets up the global allocator from the environment before anything else runs
//! (`JPDF_MEM_CAP_MIB`, `JPDF_MEM_REPORT`; ADR 0017 §1 and §4, task 7;
//! specs/core/allocator.md) and writes the memory report at exit.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io::{self, Write};

use jpdf_alloc::{CappedAlloc, HARD_CAP, MIB};
use jpdf_mem::{AlreadyInstalled, MemError, Meter};

use crate::{EXIT_ERROR, Failure, usage};

/// Lowers the allocator's cap, in MiB (never raises it).
pub(crate) const CAP_VAR: &str = "JPDF_MEM_CAP_MIB";
/// `1` writes the memory report to stderr at exit.
pub(crate) const REPORT_VAR: &str = "JPDF_MEM_REPORT";

/// The lowest `JPDF_MEM_CAP_MIB`: 129 MiB keeps the soft cap `S = H − 128 MiB` at 1 MiB or
/// more, so the 128 MiB between `S` and `H` (for what doesn't pass through `jpdf-mem`, such as
/// std's own copies of the arguments) is never cut short (ADR 0017 §2).
pub(crate) const MIN_CAP_MIB: usize = 129;

/// What the environment asks of the allocator, read before any argument is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Settings {
    /// The cap in bytes: `H`, or lower.
    pub(crate) cap: usize,
    /// Whether to write the memory report at exit.
    pub(crate) report: bool,
}

fn bad_cap() -> Failure {
    usage!("{CAP_VAR}: expected a whole number of MiB, at least {MIN_CAP_MIB}")
}

/// `JPDF_MEM_CAP_MIB`: unset is `H`; ASCII digits only (no sign, space or unit) naming at
/// least [`MIN_CAP_MIB`] MiB are that many MiB, and any value above `H`, however long, is `H`
/// (a front end lowers the cap, never raises it, ADR 0017 §1). Anything else is a usage error.
pub(crate) fn cap_bytes(value: Option<&OsStr>) -> Result<usize, Failure> {
    let Some(value) = value else {
        return Ok(HARD_CAP);
    };
    let digits = value.as_encoded_bytes();
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return Err(bad_cap());
    }
    // Each byte is an ASCII digit, so `d - b'0'` doesn't wrap; the sum saturates, and a
    // saturated value is above `H` anyway.
    let mib = digits.iter().fold(0usize, |n, d| {
        n.saturating_mul(10)
            .saturating_add(usize::from(d.wrapping_sub(b'0')))
    });
    if mib < MIN_CAP_MIB {
        return Err(bad_cap());
    }
    Ok(mib.saturating_mul(MIB).min(HARD_CAP))
}

/// `JPDF_MEM_REPORT`: unset is off, exactly `1` is on, anything else is a usage error.
pub(crate) fn report_on(value: Option<&OsStr>) -> Result<bool, Failure> {
    match value {
        None => Ok(false),
        Some(v) if v == "1" => Ok(true),
        Some(_) => Err(usage!("{REPORT_VAR}: expected 1")),
    }
}

/// Both variables, read through `cap` and `report` (`std::env::var_os` in `main`): the cap's
/// first, and the report's only once the cap's value is valid. Each value is dropped as soon as
/// it is parsed, so none is alive when [`install`] lowers the cap. std copies each value
/// (bounded by the OS's limits on the environment), counted by the allocator but outside
/// `jpdf-mem`, as it copies each argument (specs/core/allocator.md item 3).
pub(crate) fn settings(
    cap: impl FnOnce() -> Option<OsString>,
    report: impl FnOnce() -> Option<OsString>,
) -> Result<Settings, Failure> {
    let cap = cap_bytes(cap().as_deref())?;
    let report = report_on(report().as_deref())?;
    Ok(Settings { cap, report })
}

/// Lowers the allocator's cap and installs it as the process's gauge (`jpdf_mem::install`),
/// before any argument is read and before any other thread exists, so no charge is in flight
/// while the cap moves (#777).
pub(crate) fn install(alloc: &'static CappedAlloc, settings: Settings) -> Result<(), Failure> {
    alloc.lower_cap(settings.cap);
    jpdf_mem::install(alloc).map_err(already_installed)
}

/// A second gauge (`main` installs one, so only a bug reaches it): `AlreadyInstalled`'s text.
pub(crate) fn already_installed(e: AlreadyInstalled) -> Failure {
    Failure::formatted(EXIT_ERROR, format_args!("{e}"))
}

/// The memory report (`JPDF_MEM_REPORT=1`), one stderr line after everything else:
/// `jpdf-cli: memory: peak <P> bytes, cap <C> bytes`, where `P` is the allocator's counted
/// peak (the high-water mark of the bytes it charged) and `C` its cap, and on Linux
/// `, VmPeak <K> kB` from `/proc/self/status` (`, VmPeak unknown` when it can't be read).
/// Nothing here allocates, so the peak it prints is the run's.
pub(crate) fn write_report(out: &mut impl Write, alloc: &CappedAlloc) -> io::Result<()> {
    write_report_from(out, alloc, STATUS)
}

/// The kernel's status file of this process (Linux).
const STATUS: &str = "/proc/self/status";

/// [`write_report`] with the status file's path as an argument, so a test can name one that
/// can't be read.
fn write_report_from(out: &mut impl Write, alloc: &CappedAlloc, status: &str) -> io::Result<()> {
    write_report_line(out, alloc.peak(), alloc.cap(), os_peak(status))
}

/// The OS's peak for the report: `None` where it has none (not Linux), else `VmPeak` in kB or
/// `Some(None)` when it can't be read.
#[cfg(target_os = "linux")]
fn os_peak(status: &str) -> Option<Option<u64>> {
    Some(vm_peak_kb(status))
}

#[cfg(not(target_os = "linux"))]
fn os_peak(_status: &str) -> Option<Option<u64>> {
    None
}

fn write_report_line(
    out: &mut impl Write,
    peak: usize,
    cap: usize,
    vm_peak: Option<Option<u64>>,
) -> io::Result<()> {
    write!(out, "jpdf-cli: memory: peak {peak} bytes, cap {cap} bytes")?;
    match vm_peak {
        None => {}
        Some(Some(kb)) => write!(out, ", VmPeak {kb} kB")?,
        Some(None) => write!(out, ", VmPeak unknown")?,
    }
    writeln!(out)
}

/// The first 16 KiB of the status file (`/proc/self/status`), read into a stack buffer, and
/// its `VmPeak`.
#[cfg(target_os = "linux")]
fn vm_peak_kb(status: &str) -> Option<u64> {
    use std::io::Read;
    let mut buf = [0u8; 16_384];
    let mut file = std::fs::File::open(status).ok()?;
    let mut len = 0usize;
    while let Some(free) = buf.get_mut(len..).filter(|b| !b.is_empty()) {
        match file.read(free) {
            Ok(0) => break,
            Ok(n) => len = len.checked_add(n)?,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    let filled = len == buf.len();
    vm_peak_field(complete_lines(buf.get(..len)?, filled))
}

/// The part of a read that holds whole lines: all of it when the read reached the file's end,
/// else (the buffer filled) up to and including its last newline, so a line the buffer's end
/// cuts is dropped instead of read short.
#[cfg(any(target_os = "linux", test))]
fn complete_lines(read: &[u8], filled: bool) -> &[u8] {
    if !filled {
        return read;
    }
    match read.iter().rposition(|&b| b == b'\n') {
        Some(i) => read.get(..=i).unwrap_or_default(),
        None => &[],
    }
}

/// The value of the `VmPeak:` line of a `/proc/<pid>/status` text, in kB: after the name,
/// spaces or tabs, decimal digits, then exactly ` kB` to the line's end. A line cut short (the
/// buffer's end), a missing line or any other shape is `None`.
#[cfg(any(target_os = "linux", test))]
fn vm_peak_field(status: &[u8]) -> Option<u64> {
    let rest = status
        .split(|&b| b == b'\n')
        .find_map(|line| line.strip_prefix(b"VmPeak:"))?;
    let start = rest.iter().position(|&b| b != b' ' && b != b'\t')?;
    let rest = rest.get(start..)?;
    let end = rest
        .iter()
        .position(|b| !b.is_ascii_digit())
        .unwrap_or(rest.len());
    let (digits, unit) = rest.split_at_checked(end)?;
    if digits.is_empty() || unit != b" kB" {
        return None;
    }
    digits.iter().try_fold(0u64, |n, d| {
        n.checked_mul(10)?
            .checked_add(u64::from(d.wrapping_sub(b'0')))
    })
}

/// The message of every refused charge (ADR 0017 §2): `jpdf-cli: limit exceeded: memory`.
pub(crate) const MEMORY: &str = "limit exceeded: memory";

fn refused(_: MemError) -> Failure {
    Failure::usage(MEMORY)
}

/// The process's meter (`jpdf_mem::global()`).
#[cfg(not(test))]
fn meter() -> &'static Meter<'static> {
    jpdf_mem::global()
}

/// Unit tests get one meter per test thread, so a fake gauge installed by one test (once per
/// meter) never sees another test's reservations (specs/core/runtime-memory.md, Tests). Every
/// charging wrapper is the same in both builds.
#[cfg(test)]
pub(crate) fn meter() -> &'static Meter<'static> {
    thread_local! {
        static METER: &'static Meter<'static> = Box::leak(Box::new(Meter::new()));
    }
    METER.with(|m| *m)
}

/// The memory checkpoint of every loop over input that allocates (P8).
pub(crate) fn checkpoint() -> Result<(), Failure> {
    meter().checkpoint().map_err(refused)
}

pub(crate) fn with_capacity<T>(n: usize) -> Result<Vec<T>, Failure> {
    meter().try_with_capacity(n).map_err(refused)
}

pub(crate) fn extend_from_slice<T: Copy>(v: &mut Vec<T>, s: &[T]) -> Result<(), Failure> {
    meter().try_extend_from_slice(v, s).map_err(refused)
}

pub(crate) fn collect<T, I: IntoIterator<Item = T>>(iter: I) -> Result<Vec<T>, Failure> {
    meter().try_collect(iter).map_err(refused)
}

/// A message's text, formatted through the meter (specs/core/runtime-memory.md item 4): a first
/// pass counts its bytes (keeping nothing; an OS error's `Display` builds its own text in each
/// pass, std's copy), one charge reserves exactly that many, and the
/// second pass writes the text into that buffer through `extend_from_slice`, so a second pass
/// that came out longer would grow the buffer through the meter too, never past it. A refused
/// charge is the memory failure, as is any other formatting error (none of the `Display` impls
/// used fails).
pub(crate) fn text(args: fmt::Arguments<'_>) -> Result<String, Failure> {
    let mut count = Count(0);
    fmt::write(&mut count, args).map_err(|_| refused(MemError::Overflow))?;
    let mut sink = Sink(with_capacity(count.0)?);
    fmt::write(&mut sink, args).map_err(|_| refused(MemError::Alloc))?;
    // Every byte came from a `&str` whole, so the bytes are UTF-8 and this can't fail.
    String::from_utf8(sink.0).map_err(|_| refused(MemError::Alloc))
}

/// Counts the bytes written through it; allocates nothing.
struct Count(usize);

impl fmt::Write for Count {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0 = self.0.checked_add(s.len()).ok_or(fmt::Error)?;
        Ok(())
    }
}

/// Appends each write's bytes through the meter.
struct Sink(Vec<u8>);

impl fmt::Write for Sink {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        extend_from_slice(&mut self.0, s.as_bytes()).map_err(|_| fmt::Error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mem_error_is_the_memory_failure() {
        for e in [
            MemError::SoftCap { requested: 7 },
            MemError::Alloc,
            MemError::Overflow,
        ] {
            let f = refused(e);
            assert_eq!((f.code, f.message.as_ref()), (2, MEMORY), "{e:?}");
        }
    }

    fn cap(value: &str) -> Result<usize, String> {
        cap_bytes(Some(OsStr::new(value))).map_err(|f| f.message.into_owned())
    }

    #[test]
    fn the_lowest_cap_leaves_s_at_one_mib() {
        assert_eq!(
            MIN_CAP_MIB.checked_mul(MIB),
            jpdf_mem::SOFT_CAP_MARGIN.checked_add(MIB)
        );
    }

    /// Exactly `H` is `H`, anything above it (however long) is clamped to `H`, the lowest value
    /// passes and one below it fails (ADR 0017 Verification).
    #[test]
    fn cap_values_are_clamped_to_h_and_floored() {
        let mib = |n: usize| n.checked_mul(MIB).unwrap();
        assert_eq!(cap_bytes(None).ok(), Some(HARD_CAP));
        let accepted = [
            ("1536", HARD_CAP),
            ("1537", HARD_CAP),
            ("2048", HARD_CAP),
            ("18446744073709551616", HARD_CAP),
            ("99999999999999999999999999999999999999", HARD_CAP),
            ("1535", mib(1535)),
            ("0001536", HARD_CAP),
            ("129", mib(129)),
            ("0129", mib(129)),
            ("130", mib(130)),
        ];
        for (value, want) in accepted {
            assert_eq!(cap(value), Ok(want), "{value:?}");
        }
        let message = "JPDF_MEM_CAP_MIB: expected a whole number of MiB, at least 129";
        let bad = "128 0 00 1 -1 +200 0x200 200M 200.5 1e3 1537x 1537.0 99999999999999999999999x";
        for value in bad.split(' ').chain([
            "",
            " 200",
            "200 ",
            "2 00",
            "200\n",
            "1537 ",
            "\u{661}\u{662}\u{669}",
        ]) {
            assert_eq!(cap(value), Err(message.to_owned()), "{value:?}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_cap_that_is_not_utf8_is_malformed() {
        use std::os::unix::ffi::OsStrExt;
        for value in [&b"200\xff"[..], b"\xff200", b"\xff"] {
            let got = cap_bytes(Some(OsStr::from_bytes(value))).map_err(|f| f.code);
            assert_eq!(got, Err(2), "{value:?}");
        }
    }

    #[test]
    fn report_is_on_only_for_1() {
        assert_eq!(report_on(None).ok(), Some(false));
        assert_eq!(report_on(Some(OsStr::new("1"))).ok(), Some(true));
        for value in ["", "0", "01", "1 ", " 1", "true", "yes", "2"] {
            let got =
                report_on(Some(OsStr::new(value))).map_err(|f| (f.code, f.message.into_owned()));
            assert_eq!(
                got,
                Err((2, "JPDF_MEM_REPORT: expected 1".to_owned())),
                "{value:?}"
            );
        }
    }

    /// The cap is read first, and the report variable only once the cap's value is valid.
    #[test]
    fn settings_read_the_cap_first() {
        let read = std::cell::Cell::new(false);
        let got = settings(
            || Some("x".into()),
            || {
                read.set(true);
                Some("x".into())
            },
        )
        .map_err(|f| f.message.into_owned());
        assert_eq!(got, Err(bad_cap().message.into_owned()));
        assert!(!read.get(), "the report variable read after a bad cap");
        let got = settings(|| Some("200".into()), || Some("1".into())).ok();
        assert_eq!(
            got,
            Some(Settings {
                cap: 200 * MIB,
                report: true
            })
        );
    }

    /// The report line: the counted peak and the cap, then the OS's peak in each of its three
    /// forms, each line exactly.
    #[test]
    fn report_line_format() {
        let line = |vm| {
            let mut out = Vec::new();
            write_report_line(&mut out, 5_000, 7, vm).unwrap();
            String::from_utf8(out).unwrap()
        };
        let base = "jpdf-cli: memory: peak 5000 bytes, cap 7 bytes";
        assert_eq!(line(None), format!("{base}\n"));
        assert_eq!(line(Some(Some(123))), format!("{base}, VmPeak 123 kB\n"));
        assert_eq!(line(Some(None)), format!("{base}, VmPeak unknown\n"));
        // `write_report`, the production path: the allocator's peak (0 for a fresh one) and
        // cap, then on Linux the kernel's own `VmPeak` (between two full reads of
        // /proc/self/status around it, the value only growing), else nothing.
        #[cfg(target_os = "linux")]
        let kernel = || vm_peak_field(&std::fs::read("/proc/self/status").unwrap()).unwrap();
        #[cfg(target_os = "linux")]
        let before = kernel();
        let mut out = Vec::new();
        write_report(&mut out, &CappedAlloc::new(7)).unwrap();
        let out = String::from_utf8(out).unwrap();
        let rest = out
            .strip_prefix("jpdf-cli: memory: peak 0 bytes, cap 7 bytes")
            .unwrap();
        #[cfg(target_os = "linux")]
        {
            let after = kernel();
            let kb: u64 = rest
                .strip_prefix(", VmPeak ")
                .and_then(|r| r.strip_suffix(" kB\n"))
                .and_then(|k| k.parse().ok())
                .unwrap();
            assert!(
                before <= kb && kb <= after,
                "{before} {kb} {after}: {out:?}"
            );
        }
        #[cfg(not(target_os = "linux"))]
        assert_eq!(rest, "\n");

        // An empty status path can't be opened: `VmPeak unknown` on Linux.
        let mut out = Vec::new();
        write_report_from(&mut out, &CappedAlloc::new(7), "").unwrap();
        let unknown = if cfg!(target_os = "linux") {
            ", VmPeak unknown"
        } else {
            ""
        };
        assert_eq!(
            String::from_utf8(out).unwrap(),
            format!("jpdf-cli: memory: peak 0 bytes, cap 7 bytes{unknown}\n")
        );
    }

    /// The reader returns the kernel's own `VmPeak`: between two full reads of the file (the
    /// value only grows), never a number made up from the counter.
    #[cfg(target_os = "linux")]
    #[test]
    fn vm_peak_is_the_kernels() {
        let read = || vm_peak_field(&std::fs::read("/proc/self/status").unwrap()).unwrap();
        let before = read();
        let got = vm_peak_kb(STATUS).unwrap();
        let after = read();
        assert!(before <= got && got <= after, "{before} {got} {after}");
    }

    /// A read that filled the buffer keeps whole lines only: a `VmPeak` line ending at the
    /// buffer's last byte with its newline is read, the same line with its newline past the
    /// buffer is dropped; at the file's end the last line counts without a newline.
    #[test]
    fn a_line_cut_by_the_buffer_is_dropped() {
        let whole = b"Name:\tx\nVmPeak:\t7 kB\n";
        assert_eq!(vm_peak_field(complete_lines(whole, true)), Some(7));
        let cut = b"Name:\tx\nVmPeak:\t7 kB";
        assert_eq!(vm_peak_field(complete_lines(cut, true)), None);
        let cut_extra = b"Name:\tx\nVmPeak:\t7 kB extra";
        assert_eq!(vm_peak_field(complete_lines(cut_extra, true)), None);
        assert_eq!(vm_peak_field(complete_lines(cut, false)), Some(7));
        assert_eq!(complete_lines(b"no newline", true), b"");
    }

    /// `VmPeak` from a status text: each shape the kernel prints passes; a cut, missing or
    /// misshapen line is `None`.
    #[test]
    fn vm_peak_field_shapes() {
        let ok = [
            ("Name:\tx\nVmPeak:\t  123456 kB\nVmSize:\t  1 kB\n", 123_456),
            ("VmPeak:\t0 kB\n", 0),
            ("VmPeak: 7 kB", 7),
            ("VmPeak:  18446744073709551615 kB\n", u64::MAX),
        ];
        for (text, want) in ok {
            assert_eq!(vm_peak_field(text.as_bytes()), Some(want), "{text:?}");
        }
        let bad = [
            "",
            "VmSize:\t1 kB\n",
            "Name: VmPeak: 1 kB\n",
            "VmPeak:\t123",
            "VmPeak:\t123 k",
            "VmPeak:\t kB\n",
            "VmPeak:\t\n",
            "VmPeak:\t12 MB\n",
            "VmPeak:\t12 kB extra\n",
            "VmPeak:\t-1 kB\n",
            "VmPeak:  18446744073709551616 kB\n",
        ];
        for text in bad {
            assert_eq!(vm_peak_field(text.as_bytes()), None, "{text:?}");
        }
    }
}
