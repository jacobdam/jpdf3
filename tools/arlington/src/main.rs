//! `jpdf-arlington check|generate|pdfs|vendor` (specs/tooling/arlington.md, "CLI").
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use jpdf_arlington::model::Version;
use jpdf_arlington::samples::{MAX_DEPTH, Options};
use jpdf_arlington::{Source, generate, load, pdf, vendor};

const USAGE: &str = "usage: jpdf-arlington check [--vendored DIR | --tsv DIR | --cache DIR]\n       \
     jpdf-arlington generate --out FILE [--vendored DIR | --tsv DIR | --cache DIR]\n       \
     jpdf-arlington pdfs --out DIR [--version V] [--depth N] [--vendored DIR | --tsv DIR | --cache DIR]\n       \
     jpdf-arlington vendor --out DIR [--cache DIR]";

/// Default cache for the pinned commit: `target/arlington` of the checkout this tool was
/// built from, whatever the current directory (spec item 6).
fn default_cache() -> PathBuf {
    repo_root().join("target/arlington")
}

/// Default vendored copy: [`vendor::DATA_DIR`] of the checkout this tool was built from.
fn default_vendored() -> PathBuf {
    repo_root().join(vendor::DATA_DIR)
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// A parsed command line: each command carries exactly the fields it needs, so `main`
/// never re-checks what `parse` guarantees.
#[derive(Debug, PartialEq)]
enum Args {
    Check(CliSource),
    Generate {
        source: CliSource,
        out: PathBuf,
    },
    Pdfs {
        source: CliSource,
        out: PathBuf,
        opts: Options,
    },
    Vendor {
        cache: PathBuf,
        out: PathBuf,
    },
}

#[derive(Debug, PartialEq)]
enum CliSource {
    Vendored(PathBuf),
    Cache(PathBuf),
    Tsv(PathBuf),
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut it = args.iter();
    let command = it.next().ok_or("missing command")?.clone();
    if !["check", "generate", "pdfs", "vendor"].contains(&command.as_str()) {
        return Err(format!("unknown command {command:?}"));
    }
    let vendor = command == "vendor";
    let pdfs = command == "pdfs";
    let (mut cache, mut tsv, mut vendored, mut out) = (None, None, None, None);
    let (mut version, mut depth) = (None, None);
    while let Some(flag) = it.next() {
        let slot = match flag.as_str() {
            "--cache" => &mut cache,
            "--tsv" if !vendor => &mut tsv,
            "--vendored" if !vendor => &mut vendored,
            "--out" if command != "check" => &mut out,
            "--version" if pdfs => &mut version,
            "--depth" if pdfs => &mut depth,
            _ => return Err(format!("unknown flag {flag:?}")),
        };
        let value = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        if slot.replace(value.clone()).is_some() {
            return Err(format!("{flag} given twice"));
        }
    }
    let (cache, tsv, vendored, out) = (
        cache.map(PathBuf::from),
        tsv.map(PathBuf::from),
        vendored.map(PathBuf::from),
        out.map(PathBuf::from),
    );
    if vendor {
        // `--tsv` and `--vendored` were refused above.
        let out = out.ok_or("vendor needs --out")?;
        return Ok(Args::Vendor {
            cache: cache.unwrap_or_else(default_cache),
            out,
        });
    }
    let source = match (cache, tsv, vendored) {
        (None, None, None) => CliSource::Vendored(default_vendored()),
        (Some(c), None, None) => CliSource::Cache(c),
        (None, Some(t), None) => CliSource::Tsv(t),
        (None, None, Some(v)) => CliSource::Vendored(v),
        _ => return Err("give one of --vendored, --tsv or --cache".into()),
    };
    match out {
        // `--out` was refused above for `check`.
        None if command == "check" => Ok(Args::Check(source)),
        None => Err(format!("{command} needs --out")),
        Some(out) if pdfs => Ok(Args::Pdfs {
            source,
            out,
            opts: pdf_options(version.as_deref(), depth.as_deref())?,
        }),
        Some(out) => Ok(Args::Generate { source, out }),
    }
}

/// `--version` (default 2.0) and `--depth` (default 3, at most [`MAX_DEPTH`]) of `pdfs`.
fn pdf_options(version: Option<&str>, depth: Option<&str>) -> Result<Options, String> {
    let version = match version {
        None => Version { major: 2, minor: 0 },
        Some(v) => {
            Version::parse(v).ok_or_else(|| format!("--version {v:?} is not a PDF version"))?
        }
    };
    let max_depth = match depth {
        None => 3,
        Some(d) => Some(d)
            .filter(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|d| d.parse::<usize>().ok())
            .filter(|n| *n <= MAX_DEPTH)
            .ok_or_else(|| format!("--depth {d:?} is not a whole number 0 to {MAX_DEPTH}"))?,
    };
    Ok(Options { version, max_depth })
}

fn main() -> ExitCode {
    let raw: Vec<String> = std::env::args().skip(1).collect();
    let args = match parse(&raw) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("jpdf-arlington: {e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    let (source, out, pdfs) = match args {
        Args::Vendor { cache, out } => return vendor_cmd(&cache, &out),
        Args::Check(source) => (source, None, None),
        Args::Generate { source, out } => (source, Some(out), None),
        Args::Pdfs { source, out, opts } => (source, None, Some((out, opts))),
    };
    let source = match source {
        CliSource::Vendored(v) => Source::Vendored(v),
        CliSource::Cache(c) => Source::Pinned(c),
        CliSource::Tsv(t) => Source::Dir(t),
    };
    let model = match load(&source) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("jpdf-arlington: {e}");
            return ExitCode::from(1);
        }
    };
    eprintln!(
        "jpdf-arlington: {}: {} objects, {} keys, checks pass",
        source.describe(),
        model.objects.len(),
        model.key_count()
    );
    if let Some((out, opts)) = pdfs {
        return match pdf::write_dir(&model, &opts, &out) {
            Ok(n) => {
                eprintln!(
                    "jpdf-arlington: wrote {} ({n} files at {}, depth {})",
                    out.display(),
                    opts.version,
                    opts.max_depth
                );
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("jpdf-arlington: {e}");
                ExitCode::from(1)
            }
        };
    }
    if let Some(out) = out {
        let text = generate::render(&model, &source.describe());
        if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty())
            && let Err(e) = std::fs::create_dir_all(parent)
        {
            eprintln!("jpdf-arlington: {}: {e}", parent.display());
            return ExitCode::from(1);
        }
        if let Err(e) = std::fs::write(&out, text) {
            eprintln!("jpdf-arlington: {}: {e}", out.display());
            return ExitCode::from(1);
        }
        eprintln!("jpdf-arlington: wrote {}", out.display());
    }
    ExitCode::SUCCESS
}

/// `vendor --out DIR [--cache DIR]`.
fn vendor_cmd(cache: &Path, out: &Path) -> ExitCode {
    match vendor::vendor_pinned(cache, out) {
        Ok(n) => {
            eprintln!(
                "jpdf-arlington: wrote {} ({n} files, git ids match the pins)",
                out.display()
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("jpdf-arlington: {e}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(a: &[&str]) -> Result<Args, String> {
        parse(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn arguments() {
        assert_eq!(
            p(&["check"]),
            Ok(Args::Check(CliSource::Vendored(default_vendored())))
        );
        assert_eq!(
            p(&["check", "--cache", "c"]),
            Ok(Args::Check(CliSource::Cache("c".into())))
        );
        assert_eq!(
            p(&["check", "--vendored", "v"]),
            Ok(Args::Check(CliSource::Vendored("v".into())))
        );
        assert_eq!(
            p(&["check", "--tsv", "t"]),
            Ok(Args::Check(CliSource::Tsv("t".into())))
        );
        assert_eq!(
            p(&["vendor", "--out", "o"]),
            Ok(Args::Vendor {
                cache: default_cache(),
                out: "o".into()
            })
        );
        assert_eq!(
            p(&["vendor", "--cache", "c", "--out", "o"]),
            Ok(Args::Vendor {
                cache: "c".into(),
                out: "o".into()
            })
        );
        assert_eq!(
            p(&["generate", "--out", "x.rs", "--tsv", "d"]),
            Ok(Args::Generate {
                source: CliSource::Tsv("d".into()),
                out: "x.rs".into()
            })
        );
        assert_eq!(
            p(&["generate", "--out", "x.rs"]),
            Ok(Args::Generate {
                source: CliSource::Vendored(default_vendored()),
                out: "x.rs".into()
            })
        );
        assert_eq!(
            p(&["generate", "--cache", "c", "--out", "x.rs"]),
            Ok(Args::Generate {
                source: CliSource::Cache("c".into()),
                out: "x.rs".into()
            })
        );
        assert_eq!(
            p(&["generate", "--vendored", "v", "--out", "x.rs"]),
            Ok(Args::Generate {
                source: CliSource::Vendored("v".into()),
                out: "x.rs".into()
            })
        );
        assert_eq!(
            p(&["pdfs", "--out", "d"]),
            Ok(Args::Pdfs {
                source: CliSource::Vendored(default_vendored()),
                out: "d".into(),
                opts: Options {
                    version: Version { major: 2, minor: 0 },
                    max_depth: 3
                }
            })
        );
        assert_eq!(
            p(&[
                "pdfs",
                "--depth",
                "8",
                "--tsv",
                "t",
                "--version",
                "1.4",
                "--out",
                "d"
            ]),
            Ok(Args::Pdfs {
                source: CliSource::Tsv("t".into()),
                out: "d".into(),
                opts: Options {
                    version: Version { major: 1, minor: 4 },
                    max_depth: MAX_DEPTH
                }
            })
        );
        assert_eq!(
            p(&["pdfs", "--out", "d", "--depth", "0", "--cache", "c"]),
            Ok(Args::Pdfs {
                source: CliSource::Cache("c".into()),
                out: "d".into(),
                opts: Options {
                    version: Version { major: 2, minor: 0 },
                    max_depth: 0
                }
            })
        );
        assert_eq!(p(&["pdfs"]), Err("pdfs needs --out".into()));
        assert_eq!(
            p(&["pdfs", "--out", "d", "--depth", "9"]),
            Err("--depth \"9\" is not a whole number 0 to 8".into())
        );
        assert_eq!(
            p(&["pdfs", "--out", "d", "--version", "2.1"]),
            Err("--version \"2.1\" is not a PDF version".into())
        );
        assert_eq!(p(&["vendor"]), Err("vendor needs --out".into()));
        assert_eq!(p(&["generate"]), Err("generate needs --out".into()));
        for bad in [
            &[][..],
            &["fetch"],
            &["check", "--out", "x"],
            &["generate"],
            &["check", "--tsv"],
            &["check", "--tsv", "a", "--tsv", "b"],
            &["check", "--tsv", "a", "--cache", "b"],
            &["check", "--vendored", "a", "--tsv", "b"],
            &["check", "--vendored", "a", "--vendored", "b"],
            &["vendor"],
            &["vendor", "--out", "o", "--tsv", "d"],
            &["vendor", "--out", "o", "--vendored", "d"],
            &["check", "--bogus", "1"],
            &["pdfs", "--out", "d", "--depth", "-1"],
            &["pdfs", "--out", "d", "--depth", "x"],
            &["pdfs", "--out", "d", "--depth", "+3"],
            &["pdfs", "--out", "d", "--depth", ""],
            &["pdfs", "--out", "d", "--depth", "1", "--depth", "1"],
            &["pdfs", "--out", "d", "--version", "2.0", "--version", "2.0"],
            &["pdfs", "--out", "d", "--version"],
            &["check", "--depth", "1"],
            &["generate", "--out", "x", "--version", "2.0"],
            &["vendor", "--out", "o", "--depth", "1"],
        ] {
            assert!(p(bad).is_err(), "{bad:?}");
        }
    }
}
