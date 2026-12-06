//! The command line of a test binary without libtest (ADR 0032 invariant 1, P21). It takes only
//! what `cargo test` and `cargo nextest` pass on their own: filters (an argument that doesn't
//! start with `-`), `--list`, `--format terse` (or `--format=terse`), `--ignored`, `--exact` and
//! `--nocapture`, in any order and number. Every other argument is refused, and the binary exits
//! 101 before any check runs. A behavior of libtest outside this set is not a requirement.
//!
//! `count.rs` (`harness = false`) runs it; `args_table.rs` (libtest) checks it, table-driven.
//! Spec: specs/core/allocator.md, Tests.
#![forbid(unsafe_code)]

use std::ffi::OsString;

/// The arguments, read.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    /// `--list`: print each selected test as `<name>: test` and run nothing.
    pub list: bool,
    /// `--ignored`: select only ignored tests (a binary under ADR 0032 has none).
    pub ignored: bool,
    /// `--exact`: a filter matches a name only when equal to it.
    pub exact: bool,
    /// The filters, in order.
    pub filters: Vec<String>,
}

impl Args {
    /// Whether the test `name` is selected: never under `--ignored` (it isn't ignored), and,
    /// when there are filters, only if one of them matches it (holds it as a substring, or
    /// equals it under `--exact`).
    pub fn selects(&self, name: &str) -> bool {
        !self.ignored
            && (self.filters.is_empty()
                || self.filters.iter().any(|f| {
                    if self.exact {
                        f == name
                    } else {
                        name.contains(f.as_str())
                    }
                }))
    }

    /// What `--list` prints for the one test `name`: `<name>: test` and a newline when it is
    /// selected, else nothing (as nextest's listing of ignored tests expects: a test listed there
    /// too would be taken as ignored and skipped).
    pub fn listing(&self, name: &str) -> String {
        if self.selects(name) {
            format!("{name}: test\n")
        } else {
            String::new()
        }
    }
}

/// Reads the arguments (without the program's name). The error names the first argument outside
/// the set: another option, a `--format` with another value or none, `--`, `-`, `-Z`, `--help`,
/// or an argument that isn't UTF-8.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Args, String> {
    let mut read = Args::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        let arg = arg
            .into_string()
            .map_err(|arg| format!("argument {arg:?} is not UTF-8"))?;
        match arg.as_str() {
            "--list" => read.list = true,
            "--ignored" => read.ignored = true,
            "--exact" => read.exact = true,
            "--nocapture" | "--format=terse" => {}
            "--format" => match iter.next().map(OsString::into_string) {
                Some(Ok(value)) if value == "terse" => {}
                Some(Ok(value)) => return Err(format!("--format {value}: only terse is taken")),
                Some(Err(value)) => return Err(format!("--format {value:?}: not UTF-8")),
                None => return Err("--format needs the value terse".to_string()),
            },
            _ if !arg.starts_with('-') => read.filters.push(arg),
            _ => return Err(format!("argument {arg} is not taken (ADR 0032)")),
        }
    }
    Ok(read)
}
