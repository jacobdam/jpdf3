//! `cargo xtask mem-lint` (specs/tooling/mem-lint.md, ADR 0017 §3, docs/PRINCIPLES.md P8):
//! clippy's `disallowed_methods`, forbidden, over the non-test code of every package under
//! `crates/` and of `tools/jpdf-cli`, except `jpdf-mem` and `jpdf-alloc`, with the std methods
//! that allocate a runtime-sized or growing buffer listed in [`CONF_DIR`]'s `clippy.toml`.

use crate::steps::Outcome;
use jpdf_testgen::json::{self, Value};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The gate's own clippy configuration directory, relative to the repo root (`CLIPPY_CONF_DIR`;
/// the workspace's root `clippy.toml` is not read).
pub const CONF_DIR: &str = "xtask/mem-lint";
/// The one lint the gate runs at `forbid`, so an `allow` or `expect` of it in the code is a
/// compile error (E0453) and fails the gate too (CONSTITUTION 5).
pub const LINT: &str = "clippy::disallowed_methods";
/// The packages under `crates/` the gate leaves out: the charging path itself and the
/// allocator (ADR 0017 §3).
pub const EXEMPT: [&str; 2] = ["jpdf-mem", "jpdf-alloc"];
/// The one gated package outside `crates/`, relative to the repo root.
pub const CLI_MANIFEST: &str = "tools/jpdf-cli/Cargo.toml";

/// What clippy reported (from cargo's `--message-format=json` lines).
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// The `disallowed_methods` hits.
    pub findings: Vec<Finding>,
    /// Every other error message's rendered text (E0453 for an `allow`, a compile error, a bad
    /// configuration), and each stdout line that isn't a JSON object.
    pub errors: Vec<String>,
}

/// One `disallowed_methods` hit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    /// The package the target belongs to (the package id's name part, as cargo printed it).
    pub package: String,
    /// The target's first kind: `lib` or `bin`.
    pub kind: String,
    /// The denied path, as the configuration spells it.
    pub method: String,
    /// The diagnostic as clippy rendered it (file, line, the call).
    pub rendered: String,
}

/// The arguments after `cargo` (specs/tooling/mem-lint.md, Behavior 2): one `-p` per package,
/// `--lib --bins` so no test or bench code is compiled and `jpdf-cli`'s binary is, `--no-deps`
/// so the exempt crates aren't linted through the crates that use them, `--keep-going` so every
/// package whose dependencies pass is linted in one run.
pub fn clippy_args(packages: &[String]) -> Vec<String> {
    let mut a: Vec<String> = [
        "clippy",
        "--locked",
        "--keep-going",
        "--message-format=json",
    ]
    .map(String::from)
    .into();
    for p in packages {
        a.push("-p".to_owned());
        a.push(p.clone());
    }
    a.extend(["--lib", "--bins", "--no-deps", "--", "-F", LINT].map(String::from));
    a
}

/// The packages the gate lints, sorted, from `cargo metadata --no-deps` JSON of the workspace at
/// `repo` (an absolute, canonical path): every package whose manifest is under `repo/crates/`,
/// but [`EXEMPT`], and the one at [`CLI_MANIFEST`], which must be there.
pub fn gated(metadata: &str, repo: &Path) -> Result<Vec<String>, String> {
    let v = json::parse(metadata).map_err(|e| format!("cargo metadata: {e}"))?;
    let packages = v
        .get("packages")
        .and_then(Value::as_array)
        .ok_or("cargo metadata: no packages")?;
    let crates = repo.join("crates");
    let cli = repo.join(CLI_MANIFEST);
    let mut names = Vec::new();
    let mut saw_cli = false;
    for p in packages {
        let (Some(name), Some(manifest)) = (
            p.get("name").and_then(Value::as_str),
            p.get("manifest_path").and_then(Value::as_str),
        ) else {
            return Err("cargo metadata: a package without name or manifest_path".to_owned());
        };
        let manifest = Path::new(manifest);
        if manifest == cli {
            saw_cli = true;
            names.push(name.to_owned());
        } else if manifest.starts_with(&crates) && !EXEMPT.contains(&name) {
            names.push(name.to_owned());
        }
    }
    if !saw_cli {
        return Err(format!("no package at {CLI_MANIFEST}"));
    }
    names.sort();
    Ok(names)
}

/// The denied paths of a `clippy.toml` in [`CONF_DIR`]'s form: each line of the
/// `disallowed-methods` array that is a quoted string, in order.
pub fn listed(conf: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in conf.lines().map(str::trim) {
        if line.starts_with("disallowed-methods") {
            inside = true;
        } else if inside && line.starts_with(']') {
            break;
        } else if inside
            && let Some(rest) = line.strip_prefix('"')
            && let Some((path, _)) = rest.split_once('"')
        {
            out.push(path.to_owned());
        }
    }
    out
}

/// Reads cargo's JSON lines (Behavior 3): a `compiler-message` with code [`LINT`] is a finding,
/// any other one of level `error` an error; a line that isn't a JSON object is an error too.
pub fn parse_messages(stdout: &str) -> Report {
    let mut r = Report::default();
    for line in stdout.lines().filter(|l| !l.trim().is_empty()) {
        let Ok(v) = json::parse(line) else {
            r.errors.push(format!("not cargo JSON: {line}"));
            continue;
        };
        if v.get("reason").and_then(Value::as_str) != Some("compiler-message") {
            continue;
        }
        let Some(msg) = v.get("message") else {
            r.errors
                .push(format!("compiler-message without message: {line}"));
            continue;
        };
        let text = |k: &str| msg.get(k).and_then(Value::as_str).unwrap_or_default();
        let rendered = match text("rendered") {
            "" => text("message"),
            r => r,
        }
        .to_owned();
        let code = msg
            .get("code")
            .and_then(|c| c.get("code"))
            .and_then(Value::as_str);
        if code == Some(LINT) {
            let method = text("message")
                .split_once('`')
                .and_then(|(_, rest)| rest.split_once('`'))
                .map(|(m, _)| m.to_owned())
                .unwrap_or_default();
            let package = v
                .get("package_id")
                .and_then(Value::as_str)
                .map(package_name)
                .unwrap_or_default();
            let kind = v
                .get("target")
                .and_then(|t| t.get("kind"))
                .and_then(Value::as_array)
                .and_then(|k| k.first())
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            r.findings.push(Finding {
                package,
                kind,
                method,
                rendered,
            });
        } else if text("level") == "error" {
            r.errors.push(rendered);
        }
    }
    r
}

/// The package name in a cargo package id: `path+file:///…/name#0.0.0` (the last path segment,
/// when the id's fragment holds only the version), `path+file:///…#name@0.0.0`, or the old
/// `name 0.0.0 (…)` form.
fn package_name(id: &str) -> String {
    if let Some((head, frag)) = id.rsplit_once('#') {
        if let Some((name, _)) = frag.split_once('@') {
            return name.to_owned();
        }
        return head.rsplit('/').next().unwrap_or_default().to_owned();
    }
    id.split(' ').next().unwrap_or_default().to_owned()
}

/// The gate's outcome (Errors): any finding or other error, or a failed cargo run, is `Failed`;
/// only a successful run with neither is `Ok`.
pub fn outcome(success: bool, r: &Report) -> Outcome {
    if !r.findings.is_empty() {
        Outcome::Failed(format!(
            "mem-lint: {} disallowed call(s); allocate through jpdf-mem (ADR 0017 §2)",
            r.findings.len()
        ))
    } else if !r.errors.is_empty() || !success {
        Outcome::Failed(format!(
            "mem-lint: cargo clippy failed ({} error(s))",
            r.errors.len()
        ))
    } else {
        Outcome::Ok
    }
}

/// The cargo that runs xtask.
fn cargo() -> OsString {
    std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into())
}

/// The clippy command for `packages` of the workspace at `dir`, with the configuration in
/// `conf_dir` (absolute).
pub fn clippy_command(dir: &Path, conf_dir: &Path, packages: &[String]) -> Command {
    let mut c = Command::new(cargo());
    c.current_dir(dir)
        .env("CLIPPY_CONF_DIR", conf_dir)
        .args(clippy_args(packages));
    c
}

/// Runs `cmd` (a [`clippy_command`]) and reads its JSON; cargo's own stderr reaches the user.
pub fn run_clippy(mut cmd: Command) -> Result<(bool, Report), String> {
    let out = cmd
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run cargo clippy: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    Ok((out.status.success(), parse_messages(&stdout)))
}

/// The configuration directory under `repo`, absolute, once its `clippy.toml` is a regular
/// file listing at least one path: without it clippy would run with nothing denied and pass.
fn conf_dir(repo: &Path) -> Result<PathBuf, String> {
    let dir = std::fs::canonicalize(repo.join(CONF_DIR)).map_err(|e| format!("{CONF_DIR}: {e}"))?;
    let file = dir.join("clippy.toml");
    let text = crate::bounded::read_regular(&file, 1 << 20)
        .map_err(|e| format!("{CONF_DIR}/clippy.toml: {e}"))?
        .ok_or_else(|| format!("{CONF_DIR}/clippy.toml: missing"))?;
    let text = String::from_utf8(text).map_err(|_| format!("{CONF_DIR}/clippy.toml: not UTF-8"))?;
    if listed(&text).is_empty() {
        return Err(format!(
            "{CONF_DIR}/clippy.toml: no disallowed-methods entry"
        ));
    }
    Ok(dir)
}

/// Runs the gate in `repo` and prints what it found (Behavior 4).
pub fn run(repo: &Path) -> Outcome {
    let o = match run_in(repo) {
        Ok((n, success, report)) => {
            for text in report
                .findings
                .iter()
                .map(|f| &f.rendered)
                .chain(&report.errors)
            {
                // Rendered diagnostics end with a newline; the other texts don't.
                if text.ends_with('\n') {
                    eprint!("{text}");
                } else {
                    eprintln!("{text}");
                }
            }
            let o = outcome(success, &report);
            if o == Outcome::Ok {
                eprintln!("xtask: mem-lint: ok ({n} packages)");
            }
            o
        }
        Err(e) => Outcome::Failed(format!("mem-lint: {e}")),
    };
    if let Outcome::Failed(why) = &o {
        eprintln!("xtask: {why}");
    }
    o
}

/// The packages, the clippy run's success and its report.
fn run_in(repo: &Path) -> Result<(usize, bool, Report), String> {
    let repo = std::fs::canonicalize(repo).map_err(|e| format!("{}: {e}", repo.display()))?;
    let conf = conf_dir(&repo)?;
    let meta = Command::new(cargo())
        .current_dir(&repo)
        .args(["metadata", "--format-version", "1", "--no-deps", "--locked"])
        .stderr(std::process::Stdio::inherit())
        .output()
        .map_err(|e| format!("cannot run cargo metadata: {e}"))?;
    if !meta.status.success() {
        return Err(format!("cargo metadata failed ({})", meta.status));
    }
    let text = String::from_utf8(meta.stdout).map_err(|_| "cargo metadata: not UTF-8")?;
    let packages = gated(&text, &repo)?;
    let (success, report) = run_clippy(clippy_command(&repo, &conf, &packages))?;
    Ok((packages.len(), success, report))
}

#[cfg(test)]
mod tests;
