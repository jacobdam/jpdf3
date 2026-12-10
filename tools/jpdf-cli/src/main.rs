//! jpdf-cli — the headless interface the judge grades (ops/judge/CONTRACT.md §1).
//! Spec: specs/cli/jpdf-cli.md.
//!
//! Exit codes: 0 success, 2 clean typed error, 3 not implemented. Nothing else, ever.
#![forbid(unsafe_code)]
// Input-derived arithmetic is checked; overflow panics in every profile (#77).
#![deny(clippy::arithmetic_side_effects)]

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::fmt::{self, Write as _};
use std::fs::{self, Metadata};
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

use jpdf_engine::{Document, EngineError, Limits};

mod mem;
#[cfg(test)]
mod mem_tests;

const EXIT_ERROR: u8 = 2;
const EXIT_NOT_IMPLEMENTED: u8 = 3;

/// A command of CONTRACT §1: its required and optional `--flags` (each takes one value).
struct Command {
    name: &'static str,
    required: &'static [&'static str],
    optional: &'static [&'static str],
}

const COMMANDS: &[Command] = &[
    Command {
        name: "info",
        required: &[],
        optional: &["password"],
    },
    Command {
        name: "render",
        required: &["page", "dpi", "out"],
        optional: &["password"],
    },
    Command {
        name: "text",
        required: &["page"],
        optional: &["password"],
    },
    Command {
        name: "annotate",
        required: &["out", "page", "kind", "rect", "color", "save"],
        optional: &[],
    },
    Command {
        name: "rewrite",
        required: &["out", "mode"],
        optional: &[],
    },
    Command {
        name: "encrypt",
        required: &["out", "user-password", "owner-password"],
        optional: &[],
    },
    Command {
        name: "fill",
        required: &["out", "field", "value"],
        optional: &[],
    },
    Command {
        name: "redact",
        required: &["out", "page", "rect"],
        optional: &[],
    },
    Command {
        name: "sign",
        required: &["out", "p12", "p12-password", "field"],
        optional: &[],
    },
    Command {
        name: "verify-signatures",
        required: &[],
        optional: &[],
    },
];

const USAGE: &str = "usage: jpdf-cli <info|render|text|annotate|rewrite|encrypt|fill|redact|sign|verify-signatures> FILE [--flag VALUE]... (see ops/judge/CONTRACT.md)";

/// A failed run: exit code plus one line for stderr. A fixed text is borrowed, so the memory
/// failure (`mem::MEMORY`) needs no allocation; a text built from values is formatted through
/// the meter (`Failure::formatted`, `usage!`).
#[derive(Debug)]
struct Failure {
    code: u8,
    message: Cow<'static, str>,
}

impl Failure {
    /// A fixed text, exit 2.
    fn usage(message: &'static str) -> Self {
        Self {
            code: EXIT_ERROR,
            message: Cow::Borrowed(message),
        }
    }

    /// A text built from `args` through the meter (`mem::text`), with exit `code`. A refused
    /// charge while it is built is the memory failure instead (exit 2,
    /// specs/core/runtime-memory.md item 4).
    fn formatted(code: u8, args: fmt::Arguments<'_>) -> Self {
        match mem::text(args) {
            Ok(text) => Self {
                code,
                message: Cow::Owned(text),
            },
            Err(refused) => refused,
        }
    }
}

/// A usage failure (exit 2) whose text is formatted through the meter: `format!`'s syntax,
/// `Failure::formatted`'s charge.
macro_rules! usage {
    ($($arg:tt)*) => {
        $crate::Failure::formatted($crate::EXIT_ERROR, format_args!($($arg)*))
    };
}
pub(crate) use usage;

impl From<EngineError> for Failure {
    fn from(e: EngineError) -> Self {
        let code = match e {
            EngineError::Unsupported(_) => EXIT_NOT_IMPLEMENTED,
            // `Cancelled` can't happen: the CLI opens with no signal (specs/core/cancel.md).
            // Nor can `NeedData`: the CLI supplies the file whole (specs/core/supply-loop.md;
            // #1260 answers it by ranges).
            EngineError::Malformed { .. }
            | EngineError::LimitExceeded(_)
            | EngineError::Cancelled
            | EngineError::NeedData(_) => EXIT_ERROR,
        };
        Self::formatted(code, format_args!("{e}"))
    }
}

/// Parsed command line. `file` borrows the argument, so parsing copies nothing argv-sized
/// (specs/core/runtime-memory.md item 4).
#[derive(Debug)]
struct Invocation<'a> {
    command: &'static str,
    file: &'a Path,
}

/// Most flags (required plus optional) of one command: `parse_args` records the flags given in
/// a `u32` bit set, one bit per flag, instead of a growing list.
const MAX_FLAGS: usize = 32;

/// The bit of flag `i` (its position in `required` then `optional`); 0 past `MAX_FLAGS`, which
/// no command reaches (`every_command_fits_the_flag_bit_set`).
fn flag_bit(i: usize) -> u32 {
    if i >= MAX_FLAGS {
        return 0;
    }
    u32::try_from(i)
        .ok()
        .and_then(|i| 1u32.checked_shl(i))
        .unwrap_or(0)
}

/// The process's global allocator: it counts the heap bytes Rust allocates and refuses past
/// its cap `H` (ADR 0017 §1, P8; specs/core/allocator.md). `main` lowers the cap from
/// `JPDF_MEM_CAP_MIB` and installs it as `jpdf-mem`'s gauge before anything else.
#[global_allocator]
static ALLOC: jpdf_alloc::CappedAlloc = jpdf_alloc::CappedAlloc::new(jpdf_alloc::HARD_CAP);

fn main() -> ExitCode {
    let mut err = io::stderr();
    // Each value is dropped once parsed, before the cap moves.
    let settings = mem::settings(
        || std::env::var_os(mem::CAP_VAR),
        || std::env::var_os(mem::REPORT_VAR),
    );
    let code = match settings {
        Err(f) => finish(Err(f), &mut err),
        Ok(settings) => {
            // `start` charges the argument list to the process's meter
            // (specs/core/runtime-memory.md item 4); std copies each argument itself.
            let mut out = io::stdout().lock();
            let code = finish(
                mem::install(&ALLOC, settings)
                    .and_then(|()| start(std::env::args_os().skip(1), &mut out)),
                &mut err,
            );
            if settings.report {
                // Ignore stderr write errors, as `finish` does.
                let _ = mem::write_report(&mut err, &ALLOC);
            }
            code
        }
    };
    ExitCode::from(code)
}

/// The exit code of a run, after writing its failure line (if any) to `err`.
fn finish(result: Result<(), Failure>, err: &mut impl Write) -> u8 {
    match result {
        Ok(()) => 0,
        Err(f) => {
            // Ignore stderr write errors: there is nowhere left to report them.
            let _ = report(err, &f);
            f.code
        }
    }
}

/// Collects the arguments through the meter, then runs the command, writing its result to
/// `out` (stdout in `main`).
fn start(args: impl IntoIterator<Item = OsString>, out: &mut impl Write) -> Result<(), Failure> {
    mem::collect(args).and_then(|args| run(&args, out))
}

/// Writes a failure's one stderr line (specs/cli/jpdf-cli.md, Errors).
fn report(out: &mut impl Write, f: &Failure) -> io::Result<()> {
    writeln!(out, "jpdf-cli: {}", OneLine(&f.message))
}

/// A message shown on one line: every message quotes user text with `{:?}`, and this escapes
/// whatever `{:?}` would escape that is still left (an OS error text, a future message that
/// forgets the quoting): line breaks, other control characters, U+2028/U+2029 and format
/// characters such as U+202E, so a failure never prints a second line (#557). Quotes and
/// backslashes stay as they are, so text a `{:?}` site already quoted is not escaped twice.
struct OneLine<'a>(&'a str);

impl fmt::Display for OneLine<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for c in self.0.chars() {
            let escaped = c.escape_debug();
            if escaped.len() > 1 && !matches!(c, '"' | '\'' | '\\') {
                write!(f, "{escaped}")?;
            } else {
                f.write_char(c)?;
            }
        }
        Ok(())
    }
}

/// How a flag argument is named in a message: up to its first `=`, so a `--name=value` form
/// never shows the value, which may be a password (P12). Only the name is formatted, the way
/// `{:?}` shows it (`\xFF` for a byte that is not UTF-8 on Unix, `\u{d800}` for an unpaired
/// surrogate on Windows), straight into the message being built: nothing is copied first.
struct FlagShown<'a>(&'a OsStr);

impl fmt::Display for FlagShown<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut open = OpenQuote {
            out: f,
            held: false,
        };
        match write_name(self.0, &mut open) {
            None => write!(f, "{:?}", self.0),
            Some(name) => {
                name?;
                f.write_str("=…\"")
            }
        }
    }
}

/// Passes `{:?}` text through but its closing quote: a `"` at the end of a write is held back
/// and written only if more text follows, so the quote that ends the text is never written.
/// Inside `{:?}` text a `"` is escaped (`\"`), so only the closing one is dropped.
struct OpenQuote<'a, W: fmt::Write> {
    out: &'a mut W,
    held: bool,
}

impl<W: fmt::Write> fmt::Write for OpenQuote<'_, W> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        if self.held && !s.is_empty() {
            self.out.write_char('"')?;
            self.held = false;
        }
        match s.strip_suffix('"') {
            Some(head) => {
                self.out.write_str(head)?;
                self.held = true;
            }
            None => self.out.write_str(s)?,
        }
        Ok(())
    }
}

/// Writes `{:?}` of the part of an argument before its first `=` to `out`, or `None` without
/// one.
#[cfg(unix)]
fn write_name(arg: &OsStr, out: &mut impl fmt::Write) -> Option<fmt::Result> {
    use std::os::unix::ffi::OsStrExt;
    let bytes = arg.as_bytes();
    let name = bytes.get(..bytes.iter().position(|&b| b == b'=')?)?;
    Some(write!(out, "{:?}", OsStr::from_bytes(name)))
}

/// Writes `{:?}` of the part of an argument before its first `=` to `out`, or `None` without
/// one: [`write_wide`] over the UTF-16 units before it, so an unpaired surrogate keeps its
/// escape. Nothing is collected or copied, so the name needs no charge of its own and the
/// value is never read past the `=`.
#[cfg(windows)]
fn write_name(arg: &OsStr, out: &mut impl fmt::Write) -> Option<fmt::Result> {
    use std::os::windows::ffi::OsStrExt;
    let end = arg.encode_wide().position(|unit| unit == u16::from(b'='))?;
    Some(write_wide(arg.encode_wide().take(end), out))
}

/// Writes `{:?}` of the part of an argument before its first `=` to `out`, or `None` without
/// one (elsewhere an `OsStr` can't be rebuilt from a prefix): [`write_lossy`].
#[cfg(not(any(unix, windows)))]
fn write_name(arg: &OsStr, out: &mut impl fmt::Write) -> Option<fmt::Result> {
    let bytes = arg.as_encoded_bytes();
    let name = bytes.get(..bytes.iter().position(|&b| b == b'=')?)?;
    Some(write_lossy(name, out))
}

/// One character as a `str`'s `{:?}` shows it: `char::escape_debug`, but `'` unescaped.
#[cfg(any(not(unix), test))]
fn write_debug_char(c: char, out: &mut impl fmt::Write) -> fmt::Result {
    if c == '\'' {
        out.write_char(c)
    } else {
        write!(out, "{}", c.escape_debug())
    }
}

/// Writes what `{:?}` of a Windows `OsString` of these UTF-16 units shows, without building
/// it: each character as [`write_debug_char`] writes it, and an unpaired surrogate as
/// `\u{d800}` (lowercase hex), as std's `{:?}` writes one.
#[cfg(any(windows, test))]
fn write_wide(units: impl Iterator<Item = u16>, out: &mut impl fmt::Write) -> fmt::Result {
    out.write_char('"')?;
    for c in char::decode_utf16(units) {
        match c {
            Ok(c) => write_debug_char(c, out)?,
            Err(e) => write!(out, "\\u{{{:x}}}", e.unpaired_surrogate())?,
        }
    }
    out.write_char('"')
}

/// Writes what `{:?}` of `String::from_utf8_lossy(bytes)` shows (each sequence that is not
/// UTF-8 as one U+FFFD) without making the lossy copy: each character as
/// [`write_debug_char`] writes it.
#[cfg(any(not(any(unix, windows)), test))]
fn write_lossy(bytes: &[u8], out: &mut impl fmt::Write) -> fmt::Result {
    out.write_char('"')?;
    for chunk in bytes.utf8_chunks() {
        for c in chunk.valid().chars() {
            write_debug_char(c, out)?;
        }
        if !chunk.invalid().is_empty() {
            out.write_char('\u{FFFD}')?;
        }
    }
    out.write_char('"')
}

fn run(args: &[OsString], out: &mut impl Write) -> Result<(), Failure> {
    let inv = parse_args(args)?;
    match inv.command {
        "info" => info(&inv, out),
        other => Err(Failure::formatted(
            EXIT_NOT_IMPLEMENTED,
            format_args!("not implemented: {other}"),
        )),
    }
}

fn parse_args(args: &[OsString]) -> Result<Invocation<'_>, Failure> {
    let (first, rest) = args.split_first().ok_or_else(|| Failure::usage(USAGE))?;
    let name = first.to_str().unwrap_or_default();
    let cmd = COMMANDS.iter().find(|c| c.name == name).ok_or_else(|| {
        // A `--name=value` given before the command is named like an unknown flag (P12).
        if first.as_encoded_bytes().starts_with(b"--") {
            usage!("unknown command {}; {USAGE}", FlagShown(first))
        } else {
            usage!("unknown command {first:?}; {USAGE}")
        }
    })?;

    let mut file: Option<&Path> = None;
    let mut seen: u32 = 0;
    let mut iter = rest.iter();
    while let Some(arg) = iter.next() {
        let looks_like_flag = arg.as_encoded_bytes().starts_with(b"--");
        if looks_like_flag && arg.to_str().is_none() {
            return Err(usage!("flag {} is not valid UTF-8", FlagShown(arg)));
        }
        let text = arg.to_str().unwrap_or_default();
        if let Some(flag) = text.strip_prefix("--").filter(|_| looks_like_flag) {
            let (i, known) = cmd
                .required
                .iter()
                .chain(cmd.optional)
                .enumerate()
                .find(|(_, f)| **f == flag)
                .ok_or_else(|| usage!("{}: unknown flag {}", cmd.name, FlagShown(arg)))?;
            if seen & flag_bit(i) != 0 {
                return Err(usage!("--{known} given twice"));
            }
            let value = iter
                .next()
                .ok_or_else(|| usage!("--{known} needs a value"))?;
            validate_flag(known, value)?;
            seen |= flag_bit(i);
        } else if file.is_some() {
            return Err(usage!("unexpected argument {arg:?}"));
        } else {
            file = Some(Path::new(arg));
        }
    }
    let file = file.ok_or_else(|| usage!("{}: missing FILE", cmd.name))?;
    if let Some((_, missing)) = cmd
        .required
        .iter()
        .enumerate()
        .find(|(i, _)| seen & flag_bit(*i) == 0)
    {
        return Err(usage!("{}: missing --{missing}", cmd.name));
    }
    Ok(Invocation {
        command: cmd.name,
        file,
    })
}

/// Syntactic checks for flag values (CONTRACT §1). Paths, passwords and names are free text.
/// A list (`rect`, `color`) is checked part by part as it is split: nothing is collected.
fn validate_flag(flag: &str, value: &OsStr) -> Result<(), Failure> {
    let bad = |why: &dyn fmt::Display| usage!("--{flag}: {why}");
    let text = || value.to_str().ok_or_else(|| bad(&"not valid UTF-8"));
    match flag {
        "page" => match text()?.parse::<u32>() {
            Ok(n) if n >= 1 => Ok(()),
            _ => Err(bad(&"expected a page number >= 1")),
        },
        "dpi" => match text()?.parse::<u32>() {
            Ok(n) if (1..=2400).contains(&n) => Ok(()),
            _ => Err(bad(&"expected an integer in 1..=2400")),
        },
        "rect" => {
            let finite = |p: &str| p.parse::<f64>().is_ok_and(f64::is_finite);
            if exactly(text()?, 4, finite) {
                Ok(())
            } else {
                Err(bad(&"expected x0,y0,x1,y1"))
            }
        }
        "color" => {
            if exactly(text()?, 3, |p| p.parse::<u8>().is_ok()) {
                Ok(())
            } else {
                Err(bad(&"expected R,G,B with each in 0..=255"))
            }
        }
        "kind" => expect_word(text()?, "highlight", bad),
        "save" => expect_word(text()?, "incremental", bad),
        "mode" => expect_word(text()?, "full", bad),
        _ => Ok(()),
    }
}

/// Whether `text` splits at `,` into exactly `n` parts, each of which passes `ok`: the parts
/// are taken one at a time, and a part past the `n`th fails it.
fn exactly(text: &str, n: usize, ok: impl Fn(&str) -> bool) -> bool {
    let mut parts = text.split(',');
    (0..n).all(|_| parts.next().is_some_and(&ok)) && parts.next().is_none()
}

fn expect_word(
    got: &str,
    want: &'static str,
    bad: impl Fn(&dyn fmt::Display) -> Failure,
) -> Result<(), Failure> {
    if got == want {
        Ok(())
    } else {
        Err(bad(&format_args!("only `{want}` is supported")))
    }
}

/// `info FILE [--password PW]` → `{"pages": N}` on `out`. The password is unused until
/// encryption lands.
fn info(inv: &Invocation, out: &mut impl Write) -> Result<(), Failure> {
    let limits = Limits::default();
    let bytes = read_limited(inv.file, limits.max_file_size)?;
    let doc = Document::open_vec(bytes, &limits)?;
    writeln!(out, "{{\"pages\": {}}}", doc.page_count())
        .map_err(|e| usage!("cannot write output: {e}"))
}

/// Accepts only a regular file of at most `max` bytes, judged from metadata alone, and
/// returns its length.
fn check_metadata(path: &Path, meta: &Metadata, max: usize) -> Result<usize, Failure> {
    if !meta.is_file() {
        return Err(usage!("cannot read {path:?}: not a regular file"));
    }
    match usize::try_from(meta.len()) {
        Ok(len) if len <= max => Ok(len),
        _ => Err(Failure::usage("limit exceeded: file size")),
    }
}

/// Reads at most `max` bytes. Non-regular files (FIFOs, devices, directories) and files larger
/// than `max` are rejected from `stat` before the file is opened, so nothing is read. The open
/// never waits for a FIFO writer where `jpdf_fsio::OPEN_FLAGS` is set; the opened file is
/// checked again (the path may have been swapped), and the
/// read stops after `max + 1` bytes in case the file grows while we read it.
fn read_limited(path: &Path, max: usize) -> Result<Vec<u8>, Failure> {
    let cannot = |e: io::Error| usage!("cannot read {path:?}: {e}");
    check_metadata(path, &fs::metadata(path).map_err(cannot)?, max)?;
    let file = jpdf_fsio::open_nonblocking(path).map_err(cannot)?;
    let expected = check_metadata(path, &file.metadata().map_err(cannot)?, max)?;
    read_capped(file, expected, max).map_err(|e| match e {
        Capped::Io(e) => cannot(e),
        Capped::Fail(f) => f,
    })
}

#[derive(Debug)]
enum Capped {
    Io(io::Error),
    Fail(Failure),
}

/// Bytes read per `read` call by [`read_capped`], through a stack buffer.
const READ_CHUNK: usize = 65_536;

/// Reads `reader` to the end, but never more than `max + 1` bytes: a source longer than its
/// metadata said (a growing file) fails with the size limit instead of growing memory.
/// `expected` is the size from metadata, reserved exactly up front, so a file that keeps its
/// size never grows the buffer (doubling would otherwise reserve up to twice the file size,
/// which matters under the judge's 2 GiB address-space limit). Every byte goes through
/// `jpdf-mem`: the buffer is charged before it is allocated, each chunk is appended through
/// it, and each read is a checkpoint, so a refused charge is `limit exceeded: memory`
/// (specs/core/runtime-memory.md item 4).
fn read_capped(reader: impl Read, expected: usize, max: usize) -> Result<Vec<u8>, Capped> {
    let cap = u64::try_from(max).unwrap_or(u64::MAX).saturating_add(1);
    let mut bytes =
        mem::with_capacity(expected.min(max).saturating_add(1)).map_err(Capped::Fail)?;
    let mut reader = reader.take(cap);
    let mut chunk = [0u8; READ_CHUNK];
    loop {
        mem::checkpoint().map_err(Capped::Fail)?;
        let n = match reader.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(Capped::Io(e)),
        };
        // `Read` promises `n <= chunk.len()`; a reader that breaks it within the cap is an I/O
        // error here (past the cap, `Take`'s own assertion sees it first).
        let got = chunk.get(..n).ok_or_else(|| {
            Capped::Io(io::Error::new(
                io::ErrorKind::InvalidData,
                "read returned more bytes than asked for",
            ))
        })?;
        // Past `max` the size limit is the error, before any growth is charged for the bytes
        // past it (specs/core/runtime-memory.md item 4).
        if bytes.len().saturating_add(n) > max {
            return Err(Capped::Fail(Failure::usage("limit exceeded: file size")));
        }
        mem::extend_from_slice(&mut bytes, got).map_err(Capped::Fail)?;
    }
    // A backstop: the check in the loop already keeps `bytes` within `max`.
    if bytes.len() > max {
        return Err(Capped::Fail(Failure::usage("limit exceeded: file size")));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A failure (exit 2) with any text, as a formatted one would have.
    fn owned(message: &str) -> Failure {
        Failure {
            code: EXIT_ERROR,
            message: Cow::Owned(message.to_owned()),
        }
    }

    /// `report` writes exactly one line whatever the message holds (#557): line breaks and
    /// other control characters come out escaped, other text (non-ASCII included) unchanged.
    #[test]
    fn report_escapes_line_breaks_and_control_characters() {
        let cases = [
            ("plain é ✓", "plain é ✓"),
            ("a\nb", r"a\nb"),
            ("a\rb", r"a\rb"),
            ("a\tb\u{1b}[2Jc\0d", r"a\tb\u{1b}[2Jc\0d"),
            ("a\u{85}b\u{2028}c\u{2029}d", r"a\u{85}b\u{2028}c\u{2029}d"),
            ("a\u{202e}b\u{200b}c", r"a\u{202e}b\u{200b}c"),
            // Quotes and backslashes pass through (S2.4 of PR #737).
            ("it's \"x\" \\ y", "it's \"x\" \\ y"),
            // Text a `{:?}` site already escaped passes through as it is.
            (r#""x\ny""#, r#""x\ny""#),
        ];
        // Every C0 and C1 control character and DEL, each on its own (S1.4 of PR #737).
        let controls: Vec<(String, String)> = (0u32..=0x1f)
            .chain(0x7f..=0x9f)
            .filter_map(char::from_u32)
            .map(|c| (format!("a{c}b"), format!("a{}b", c.escape_debug())))
            .collect();
        assert_eq!(controls.len(), 65);
        for (message, shown) in controls.iter().map(|(m, s)| (m.as_str(), s.as_str())) {
            let mut out = Vec::new();
            report(&mut out, &owned(message)).unwrap();
            let out = String::from_utf8(out).unwrap();
            assert_eq!(out, format!("jpdf-cli: {shown}\n"), "{message:?}");
            assert!(out.trim_end_matches('\n').chars().all(|c| !c.is_control()));
        }
        for (message, shown) in cases {
            let mut out = Vec::new();
            report(&mut out, &owned(message)).unwrap();
            assert_eq!(
                String::from_utf8(out).unwrap(),
                format!("jpdf-cli: {shown}\n"),
                "{message:?}"
            );
        }
    }

    /// `write_lossy` (the flag name where an `OsStr` can't be rebuilt from a prefix) shows what
    /// `{:?}` of the lossy UTF-8 reading shows: quotes, backslashes, control characters, a
    /// combining mark first and alone, and bytes that are not UTF-8 at each position.
    #[test]
    fn write_lossy_is_debug_of_the_lossy_text() {
        let cases: [&[u8]; 12] = [
            b"",
            b"--name",
            b"it's \"x\" \\ y",
            b"a\nb\tc\0",
            b"\xff",
            b"--b\xffd",
            b"\xe2\x82",
            b"x\xe2\x82\xffy",
            "\u{301}a\u{301}".as_bytes(),
            "\u{202e}\u{85}é✓".as_bytes(),
            b"\x7f\x1b[2J",
            b"\xf0\x9f\x98\x80\xf0",
        ];
        for bytes in cases {
            let mut got = String::new();
            write_lossy(bytes, &mut got).unwrap();
            assert_eq!(
                got,
                format!("{:?}", String::from_utf8_lossy(bytes)),
                "{bytes:?}"
            );
        }
    }

    /// `write_wide` (the flag name on Windows) shows what `{:?}` of the text shows for valid
    /// UTF-16, the same cases as `write_lossy`'s, and an unpaired surrogate (high or low, alone,
    /// first, last, or between characters) as the `\u{d800}` form std writes, which
    /// `tests/cli.rs` pins on Windows (`"--bad\u{d800}=…"`).
    #[test]
    fn write_wide_is_debug_of_the_text() {
        let wide = |units: &[u16]| {
            let mut got = String::new();
            write_wide(units.iter().copied(), &mut got).unwrap();
            got
        };
        for text in [
            "",
            "--name",
            "it's \"x\" \\ y",
            "a\nb\tc\0",
            "\u{301}a\u{301}",
            "\u{202e}\u{85}é✓😀",
        ] {
            let units: Vec<u16> = text.encode_utf16().collect();
            assert_eq!(wide(&units), format!("{text:?}"), "{text:?}");
        }
        let b = u16::from(b'b');
        let cases: [(&[u16], &str); 5] = [
            (&[0xd800], r#""\u{d800}""#),
            (&[0xdc00, b], r#""\u{dc00}b""#),
            (&[b, 0xdbff], r#""b\u{dbff}""#),
            (&[b, 0xd800, b], r#""b\u{d800}b""#),
            (&[0xd83d, 0xde00, 0xde00], "\"😀\\u{de00}\""),
        ];
        for (units, want) in cases {
            assert_eq!(wide(units), want, "{units:x?}");
        }
    }

    /// S2.5 of PR #737: the not-a-regular-file message shows a path that is not UTF-8 with its
    /// bad byte escaped as `\xFF`, not replaced.
    #[cfg(unix)]
    #[test]
    fn not_a_regular_file_shows_a_bad_byte_escaped() {
        use std::os::unix::ffi::OsStrExt;
        let dir = fs::metadata(std::env::temp_dir()).unwrap();
        let path = Path::new(OsStr::from_bytes(b"d\xff\nir"));
        match check_metadata(path, &dir, 1) {
            Err(f) => assert_eq!(f.message, r#"cannot read "d\xFF\nir": not a regular file"#),
            Ok(n) => panic!("accepted a directory: {n}"),
        }
    }

    /// The size cap holds even when the source is longer than its metadata said (a growing
    /// file): exactly `max` bytes pass, `max + 1` and an endless source fail with the limit.
    #[test]
    fn read_stops_one_byte_past_the_limit() {
        let at = read_capped(&[7u8; 100][..], 0, 100);
        assert_eq!(at.map(|b| b.len()).ok(), Some(100));
        for over in [
            read_capped(&[7u8; 101][..], 0, 100),
            read_capped(io::repeat(0), 0, 100),
        ] {
            match over {
                Err(Capped::Fail(f)) => assert_eq!(f.message, "limit exceeded: file size"),
                other => panic!("expected the size limit, got {other:?}"),
            }
        }
    }

    /// Answers each `read` call with the next step: bytes (one step per call, each shorter
    /// than a chunk) or an error of that kind; then end of file.
    struct Script(std::collections::VecDeque<Result<&'static [u8], io::ErrorKind>>);

    impl Read for Script {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            match self.0.pop_front() {
                None => Ok(0),
                Some(Err(kind)) => Err(io::Error::from(kind)),
                Some(Ok(data)) => (&*data).read(buf),
            }
        }
    }

    /// An interrupted `read` is retried (#971), first or after bytes were read: every byte
    /// after it is read. Any other error kind ends the read as that I/O error, not retried.
    #[test]
    fn read_retries_an_interrupted_read_only() {
        use io::ErrorKind::{Interrupted, WouldBlock};
        let run = |steps: Vec<Result<&'static [u8], io::ErrorKind>>| {
            read_capped(Script(steps.into()), 3, 100)
        };
        let first = run(vec![Err(Interrupted), Ok(b"abc")]);
        assert_eq!(first.ok(), Some(b"abc".to_vec()));
        let later = run(vec![Ok(b"ab"), Err(Interrupted), Ok(b"c")]);
        assert_eq!(later.ok(), Some(b"abc".to_vec()));
        for steps in [
            vec![Err(WouldBlock), Ok(&b"abc"[..])],
            vec![Ok(b"ab"), Err(WouldBlock)],
        ] {
            match run(steps) {
                Err(Capped::Io(e)) => assert_eq!(e.kind(), WouldBlock),
                other => panic!("expected the I/O error, got {other:?}"),
            }
        }
    }

    /// The `stat` check refuses FIFOs before opening, but the path can be swapped between the
    /// two calls; the open itself must then not block, and the check on the opened file must
    /// refuse it (#77). Opening a FIFO with no writer blocks without `O_NONBLOCK`, so a wrong
    /// flag value hangs here and fails the timeout. Skipped where the flags are unknown, but
    /// a `None` where `jpdf_fsio::OPEN_FLAGS_KNOWN` holds fails it.
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn open_never_blocks_on_a_fifo() {
        // A plain open of a FIFO blocks by design where the flags are unknown.
        if jpdf_fsio::OPEN_FLAGS.is_none() {
            if jpdf_fsio::OPEN_FLAGS_KNOWN {
                panic!("OPEN_FLAGS is None on a target whose flags are known");
            }
            return;
        }
        use std::process::Command;
        use std::sync::mpsc;
        use std::time::Duration;
        let dir = std::env::temp_dir().join(format!("jpdf-cli-unit-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let fifo = dir.join("fifo");
        let _ = fs::remove_file(&fifo);
        assert!(
            Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        let (tx, rx) = mpsc::channel();
        let path = fifo.clone();
        std::thread::spawn(move || {
            let checked = jpdf_fsio::open_nonblocking(&path)
                .map(|f| f.metadata().map(|m| check_metadata(&path, &m, 1 << 20)));
            let _ = tx.send(match checked {
                Ok(Ok(Err(f))) => f.message.into_owned(),
                other => format!("unexpected: {other:?}"),
            });
        });
        let got = rx.recv_timeout(Duration::from_secs(10));
        // On a timeout the reader thread stays blocked in its open; it ends with the test
        // process (nothing can unblock it once the FIFO is removed below).
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(
            got,
            Ok(format!("cannot read {fifo:?}: not a regular file")),
            "open of a FIFO blocked, failed or was accepted"
        );
    }
}
