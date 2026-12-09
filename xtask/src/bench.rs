//! `cargo xtask bench [--out DIR] [--corpus DIR] [--sample N] [--runs R] [--warmup W]
//! [--mutool PATH|none] [--pdfium PATH|none]`. Spec: specs/tooling/bench.md item 11.
//!
//! Builds `jpdf-cli` and `jpdf-bench` the way the judge builds `jpdf-cli`, then runs the bench
//! with the report at `DIR/bench.json`. jpdf-bench validates the forwarded values itself.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Flags passed through to jpdf-bench unchanged (each takes one value).
const FORWARDED: &[&str] = &[
    "--corpus", "--sample", "--runs", "--warmup", "--mutool", "--pdfium",
];

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub out: PathBuf,
    pub forwarded: Vec<String>,
}

/// Parses the arguments after `bench`.
pub fn parse(args: &[String]) -> Result<Options, String> {
    let mut out = PathBuf::from("target/xtask-out");
    let mut forwarded = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let value = iter.next().ok_or_else(|| format!("{arg} needs a value"))?;
        match arg.as_str() {
            "--out" => out = PathBuf::from(value),
            a if FORWARDED.contains(&a) => forwarded.extend([arg.clone(), value.clone()]),
            other => return Err(format!("unknown argument {other:?}")),
        }
    }
    Ok(Options { out, forwarded })
}

/// Builds and runs the bench. `Ok(code)` is jpdf-bench's exit code.
pub fn run(root: &Path, opts: &Options) -> Result<u8, String> {
    let release = build(root)?;
    let report = opts.out.join("bench.json");
    let status = Command::new(release.join("jpdf-bench"))
        .current_dir(root)
        .args(bench_args(
            &release.join("jpdf-cli"),
            &report,
            &opts.forwarded,
        ))
        .status()
        .map_err(|e| format!("cannot run jpdf-bench: {e}"))?;
    // A signal (no code) is a failure like any other non-zero exit.
    Ok(status
        .code()
        .and_then(|c| u8::try_from(c).ok())
        .unwrap_or(1))
}

/// jpdf-bench's arguments: `--cli CLI --out REPORT` then the forwarded flags.
pub fn bench_args(cli: &Path, report: &Path, forwarded: &[String]) -> Vec<OsString> {
    let mut a: Vec<OsString> = vec!["--cli".into(), cli.into(), "--out".into(), report.into()];
    a.extend(forwarded.iter().map(OsString::from));
    a
}

/// Builds `jpdf-cli` and `jpdf-bench` (release, locked); returns the release directory that
/// holds both.
pub fn build(root: &Path) -> Result<PathBuf, String> {
    release_build(root, &["jpdf-cli", "jpdf-bench"])
}

/// The cargo that runs xtask.
fn cargo() -> OsString {
    std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into())
}

/// Runs `cargo build --release --locked -p P…` from `root` and returns the release directory,
/// under the target directory `cargo metadata` reports: the one the build used, wherever
/// `CARGO_TARGET_DIR`, `CARGO_BUILD_TARGET_DIR` or a cargo config's `build.target-dir` put it
/// (AC.117, audit 0007). The one release build of `cargo xtask bench`, `nightly` and `limits`.
pub fn release_build(root: &Path, packages: &[&str]) -> Result<PathBuf, String> {
    let target = target_dir(metadata_command(&cargo(), root))?;
    let mut build = Command::new(cargo());
    build
        .current_dir(root)
        .args(["build", "--release", "--locked"]);
    for p in packages {
        build.args(["-p", p]);
    }
    let status = build
        .status()
        .map_err(|e| format!("cannot run cargo: {e}"))?;
    if !status.success() {
        return Err(format!("release build failed ({status})"));
    }
    Ok(target.join("release"))
}

/// `cargo metadata` for the workspace at `root`, without its dependencies.
fn metadata_command(cargo: &OsStr, root: &Path) -> Command {
    let mut c = Command::new(cargo);
    c.current_dir(root)
        .args(["metadata", "--format-version", "1", "--no-deps", "--locked"]);
    c
}

/// Runs `cmd` (a [`metadata_command`]) and returns its `target_directory`.
fn target_dir(mut cmd: Command) -> Result<PathBuf, String> {
    // Cargo's own diagnostics (a lockfile `--locked` refuses, a bad config) reach the user.
    let out = cmd
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run cargo metadata: {e}"))?;
    if !out.status.success() {
        return Err(format!("cargo metadata failed ({})", out.status));
    }
    let text = String::from_utf8(out.stdout).map_err(|_| "cargo metadata: output is not UTF-8")?;
    parse_target_dir(&text)
}

/// `target_directory` of `cargo metadata` JSON: an absolute path, or an error.
fn parse_target_dir(text: &str) -> Result<PathBuf, String> {
    let v = jpdf_testgen::json::parse(text).map_err(|e| format!("cargo metadata: {e}"))?;
    v.get("target_directory")
        .and_then(jpdf_testgen::json::Value::as_str)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(|| "cargo metadata: no absolute target_directory".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Options, String> {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    #[test]
    fn defaults_and_forwarding() {
        assert_eq!(
            p(&[]).unwrap(),
            Options {
                out: PathBuf::from("target/xtask-out"),
                forwarded: vec![]
            }
        );
        let o = p(&[
            "--runs", "3", "--out", "d", "--corpus", "c", "--mutool", "none",
        ])
        .unwrap();
        assert_eq!(o.out, PathBuf::from("d"));
        assert_eq!(
            o.forwarded,
            ["--runs", "3", "--corpus", "c", "--mutool", "none"]
        );
    }

    #[test]
    fn rejects_unknown_and_missing_values() {
        assert!(p(&["--runs"]).is_err());
        assert!(p(&["--cli", "x"]).is_err());
        assert!(p(&["--work", "x"]).is_err());
        assert!(p(&["extra", "x"]).is_err());
    }

    /// AC.117 (audit 0007): the release directory is where cargo builds, however the target
    /// directory was moved. The real `cargo metadata` runs on this workspace, with the
    /// arguments `release_build` gives it.
    #[test]
    fn target_dir_follows_every_way_to_move_it() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let moved = root.join("target/scratch/moved-target");
        // An empty CARGO_HOME, so a user's own `build.target-dir` can't move the default.
        let home = root.join("target/scratch/empty-cargo-home");
        std::fs::create_dir_all(&home).unwrap();
        let run = |env: Option<(&str, &Path)>, config: Option<&Path>| {
            let mut c = metadata_command(&cargo(), root);
            c.env_remove("CARGO_TARGET_DIR")
                .env_remove("CARGO_BUILD_TARGET_DIR")
                .env("CARGO_HOME", &home);
            if let Some((k, v)) = env {
                c.env(k, v);
            }
            if let Some(dir) = config {
                c.arg("--config")
                    .arg(format!("build.target-dir={:?}", dir.display().to_string()));
            }
            target_dir(c)
        };
        assert_eq!(run(None, None), Ok(root.join("target")));
        assert_eq!(
            run(Some(("CARGO_TARGET_DIR", &moved)), None),
            Ok(moved.clone())
        );
        assert_eq!(
            run(Some(("CARGO_BUILD_TARGET_DIR", &moved)), None),
            Ok(moved.clone())
        );
        assert_eq!(run(None, Some(&moved)), Ok(moved.clone()));
        let mut bad = metadata_command(&cargo(), root);
        bad.arg("--no-such-flag");
        assert!(target_dir(bad).is_err_and(|e| e.starts_with("cargo metadata failed")));
    }

    #[test]
    fn parse_target_dir_wants_an_absolute_string() {
        assert_eq!(
            parse_target_dir(r#"{"packages": [], "target_directory": "/w/target"}"#),
            Ok(PathBuf::from("/w/target"))
        );
        for bad in [
            r#"{"target_directory": "target"}"#,
            r#"{"target_directory": ""}"#,
            r#"{"target_directory": 1}"#,
            r#"{"target_dir": "/w/target"}"#,
            r#"["/w/target"]"#,
            r#"{"target_directory": "/w/target""#,
        ] {
            assert!(parse_target_dir(bad).is_err(), "{bad}");
        }
    }
}
