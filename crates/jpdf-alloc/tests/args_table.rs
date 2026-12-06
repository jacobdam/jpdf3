//! The argument reader of `count.rs` (`args`, ADR 0032 invariant 1, P21), table-driven: every
//! argument of the set alone and combined, nextest's four argument lists exactly, filters with
//! and without `--exact`, what `--list` prints for each line (`Args::listing`), and arguments
//! outside the set, each refused with exactly the error naming it (of two, the first; a
//! `--format` value other than `terse` with exactly its own error). This binary keeps libtest and
//! the system allocator: it reads no counter. What `count.rs`'s `main` does with the result is
//! checked by that binary itself (its `self_check`). Spec: specs/core/allocator.md, Tests.
#![forbid(unsafe_code)]

mod args;

use std::ffi::OsString;

use args::{Args, parse};

const NAME: &str = "every_method_is_counted_exactly";

fn read(line: &str) -> Result<Args, String> {
    parse(line.split_whitespace().map(OsString::from))
}

/// Each line: the arguments, then `=>`, then `list` or `run` for the binary's action with the
/// test selected, or `none` when it selects nothing.
const TAKEN: &str = "
    => run
    --list => list
    --list --format terse => list
    --list --format=terse => list
    --list --format terse --ignored => none
    --exact every_method_is_counted_exactly --nocapture => run
    --exact every_method_is_counted_exactly --nocapture --ignored => none
    --nocapture => run
    --format terse => run
    --format=terse => run
    --format=terse counted => run
    --exact --format=terse counted => none
    --exact counted --format=terse => none
    --list other counted => list
    --list counted other => list
    --exact => run
    --ignored => none
    --ignored --list => none
    counted => run
    counted --list => list
    --exact counted => none
    counted --exact => none
    every_method_is_counted_exactly --exact => run
    other => none
    other counted => run
    other --exact counted every_method_is_counted_exactly => run
    --list --list --exact --exact counted_exactly => none
    --list --list counted_exactly counted_exactly => list
    --nocapture --nocapture --format terse --format=terse => run
    method --list --ignored => none
";

#[test]
fn every_taken_line_reads_as_its_action() {
    for line in TAKEN.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (given, want) = line
            .split_once("=>")
            .map_or(("", ""), |(g, w)| (g, w.trim()));
        let args = read(given);
        let listing = args.as_ref().map(|a| a.listing(NAME)).unwrap_or_default();
        let want_listing = if want == "list" {
            format!("{NAME}: test\n")
        } else {
            String::new()
        };
        if args.as_ref().is_ok_and(|a| a.list) {
            assert_eq!(listing, want_listing, "{given:?}: the listing");
        }
        let got = match &args {
            Ok(a) if !a.selects(NAME) => "none",
            Ok(a) if a.list => "list",
            Ok(_) => "run",
            Err(_) => "refused",
        };
        assert_eq!(got, want, "{given:?}: {args:?}");
    }
}

#[test]
fn nextest_lists_and_runs_read_exactly() {
    let name = || vec![NAME.to_string()];
    let cases = [
        (
            "--list --format terse",
            Args {
                list: true,
                ..Args::default()
            },
        ),
        (
            "--list --format terse --ignored",
            Args {
                list: true,
                ignored: true,
                ..Args::default()
            },
        ),
        (
            "--exact every_method_is_counted_exactly --nocapture",
            Args {
                exact: true,
                filters: name(),
                ..Args::default()
            },
        ),
        (
            "--exact every_method_is_counted_exactly --nocapture --ignored",
            Args {
                exact: true,
                ignored: true,
                filters: name(),
                ..Args::default()
            },
        ),
        ("", Args::default()),
        ("--format=terse", Args::default()),
        ("--format terse --nocapture", Args::default()),
    ];
    for (given, want) in cases {
        assert_eq!(read(given), Ok(want), "{given:?}");
    }
}

/// Arguments outside the set: each refused alone, before a taken one and after it, with exactly
/// the error that names it.
const REFUSED: &str = "-Z -Zunstable-options --format=json --format=pretty --test-threads=1 \
                       --test-threads --skip --include-ignored -- - --help -h -q --quiet \
                       --show-output --no-capture --color=never --list= --exact= --nocapture=x \
                       --format=terse= --format=Terse --LIST -list ---list";

#[test]
fn every_argument_outside_the_set_is_refused() {
    for arg in REFUSED.split_whitespace() {
        for line in [
            arg.to_string(),
            format!("--list {arg}"),
            format!("{arg} --list"),
        ] {
            match read(&line) {
                Err(error) => assert_eq!(
                    error,
                    format!("argument {arg} is not taken (ADR 0032)"),
                    "{line:?}"
                ),
                Ok(args) => panic!("{line:?} was taken: {args:?}"),
            }
        }
    }
    // Two refused arguments: the error names the first.
    for (line, first) in [
        ("--help --quiet", "--help"),
        ("-q -Z", "-q"),
        ("-- --help", "--"),
        ("--help --format json", "--help"),
    ] {
        assert_eq!(
            read(line),
            Err(format!("argument {first} is not taken (ADR 0032)"))
        );
    }
    for line in [
        "-Z unstable-options",
        "--format json",
        "--skip x",
        "--test-threads 1",
        "-- x",
    ] {
        assert!(read(line).is_err(), "{line:?}");
    }
}

#[test]
fn format_takes_only_terse() {
    for value in ["json", "pretty", "junit"] {
        let error = format!("--format {value}: only terse is taken");
        assert_eq!(read(&format!("--format {value}")), Err(error.clone()));
        // Before another refused argument, the `--format` value is the first and is named.
        assert_eq!(read(&format!("--format {value} --help")), Err(error));
    }
    for line in ["--format", "--list --format"] {
        assert_eq!(
            read(line),
            Err("--format needs the value terse".to_string()),
            "{line:?}"
        );
    }
    // `--format` takes the next argument as its value, so a taken one there is refused too.
    assert!(read("--format --list").is_err());
}

#[cfg(unix)]
#[test]
fn an_argument_that_is_not_utf8_is_refused() {
    use std::os::unix::ffi::OsStringExt;
    let bad = || OsString::from_vec(vec![0x66, 0xff]);
    assert!(parse([bad()]).is_err());
    assert!(parse([OsString::from("--list"), bad()]).is_err());
    assert!(parse([OsString::from("--format"), bad()]).is_err());
}
