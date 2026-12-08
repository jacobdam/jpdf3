//! The bench and the extra fuzz time after the regress runs, and `nightly.json`
//! (specs/tooling/nightly.md items 12–15): the functions the nightly's `stale-summary`,
//! `bench`, `fuzz` and `summary` steps wrap, and each step's outcome (ADR 0013 task 2).

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use jpdf_bench::engine::{Outcome, Status};

use super::Job;
use crate::steps::Outcome as Step;
use crate::{bench, fuzz};

/// `--bench-minutes` range and default (spec item 1); 0 skips the bench.
pub const MAX_BENCH_MINUTES: u64 = 120;
pub const DEFAULT_BENCH_MINUTES: u64 = 20;
/// `--fuzz-seconds` range (the cap of `cargo xtask fuzz --seconds`) and default; 0 skips it.
pub const MAX_FUZZ_SECONDS: u64 = 3600;
pub const DEFAULT_FUZZ_SECONDS: u64 = 720;
/// The bench sample: the first verified regress files in blob order (spec item 12).
pub const BENCH_FILES: usize = 20;
/// Artifacts copied per fuzz target (spec item 13).
pub const MAX_ARTIFACTS: usize = 100;

/// How the bench ended (spec item 12).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BenchResult {
    pub status: &'static str,
    pub files: usize,
    pub exit: Option<i32>,
    pub signal: Option<i32>,
    pub ms: Option<u128>,
    /// `bench.json` was written by this night's bench.
    pub report: bool,
    pub error: Option<String>,
}

impl BenchResult {
    fn skipped() -> Self {
        BenchResult {
            status: "skipped",
            files: 0,
            exit: None,
            signal: None,
            ms: None,
            report: false,
            error: None,
        }
    }

    fn failed(files: usize, e: String) -> Self {
        BenchResult {
            status: "failed",
            files,
            error: Some(e),
            ..Self::skipped()
        }
    }

    /// A tool failure (spec item 10): anything but `ok`, `timeout` and `skipped`.
    pub fn tool_failure(&self) -> bool {
        self.status == "failed"
    }
}

/// One fuzz target's outcome: its name, whether it ran clean, the artifacts copied to `DIR`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TargetResult {
    pub name: String,
    pub ok: bool,
    pub artifacts: Vec<String>,
}

/// How the fuzz pass ended (spec item 13).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzResult {
    pub status: &'static str,
    pub seconds: u64,
    pub targets: Vec<TargetResult>,
    pub error: Option<String>,
}

impl FuzzResult {
    pub fn tool_failure(&self) -> bool {
        self.status == "failed"
    }
}

/// The first `n` verified files, in the jobs' (blob-id) order (spec item 12).
pub fn bench_inputs(jobs: &[Job], n: usize) -> Vec<&Path> {
    jobs.iter()
        .filter_map(|j| j.path.as_deref())
        .take(n)
        .collect()
}

/// The bench's status from how jpdf-bench ended (`None`: it could not start). Only exit 0 is
/// `ok`; a kill at the bench's time limit is `timeout`; anything else is `failed`.
pub fn bench_status(o: Option<&Outcome>) -> &'static str {
    match o.map(|o| o.status) {
        Some(Status::Ok) => "ok",
        Some(Status::Timeout) => "timeout",
        _ => "failed",
    }
}

/// Removes `path` if it is there; a missing file is fine.
fn remove_file(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("cannot remove {}: {e}", path.display()))
        }
        _ => Ok(()),
    }
}

/// Makes `dir` an empty directory.
fn fresh_dir(dir: &Path) -> Result<(), String> {
    match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            return Err(format!("cannot remove {}: {e}", dir.display()));
        }
        _ => {}
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))
}

/// Copies the bench sample into `dir` (emptied first) under the files' own names.
pub fn stage_bench_corpus(inputs: &[&Path], dir: &Path) -> Result<(), String> {
    fresh_dir(dir)?;
    for p in inputs {
        let name = p
            .file_name()
            .ok_or_else(|| format!("no file name in {}", p.display()))?;
        let to = dir.join(name);
        std::fs::copy(p, &to).map_err(|e| format!("cannot copy {}: {e}", p.display()))?;
    }
    Ok(())
}

/// jpdf-bench's arguments for the staged sample (spec item 12).
pub fn bench_argv(cli: &Path, report: &Path, corpus: &Path, files: usize) -> Vec<OsString> {
    let mut a = bench::bench_args(cli, report, &[]);
    a.extend([
        "--corpus".into(),
        corpus.into(),
        "--sample".into(),
        files.to_string().into(),
    ]);
    a
}

/// Builds `jpdf-cli` and `jpdf-bench`; returns their release directory ([`bench::build`]).
pub type Build<'a> = &'a mut dyn FnMut() -> Result<PathBuf, String>;
/// Runs a program with arguments under a time limit ([`super::exec`], with the memory wrapper).
pub type Exec<'a> = &'a mut dyn FnMut(&Path, &[OsString], Duration) -> Option<Outcome>;

/// Runs the bench on the staged sample under `minutes` (spec item 12).
pub fn run_bench(out: &Path, jobs: &[Job], minutes: u64, build: Build, exec: Exec) -> BenchResult {
    if minutes == 0 {
        return BenchResult::skipped();
    }
    let inputs = bench_inputs(jobs, BENCH_FILES);
    let files = inputs.len();
    let abs = |p: PathBuf| std::path::absolute(&p).map_err(|e| format!("{}: {e}", p.display()));
    let staged = (|| {
        let report = abs(out.join("bench.json"))?;
        let corpus = abs(out.join("bench-corpus"))?;
        // A report from an earlier night must never stand for this one.
        remove_file(&report)?;
        stage_bench_corpus(&inputs, &corpus)?;
        let release = abs(build()?)?;
        Ok::<_, String>((release, report, corpus))
    })();
    let (release, report, corpus) = match staged {
        Ok(s) => s,
        Err(e) => return BenchResult::failed(files, e),
    };
    let argv = bench_argv(&release.join("jpdf-cli"), &report, &corpus, files);
    let limit = Duration::from_secs(minutes.saturating_mul(60));
    let o = exec(&release.join("jpdf-bench"), &argv, limit);
    let status = bench_status(o.as_ref());
    if status != "ok"
        && let Some(o) = &o
        && !o.stderr.is_empty()
    {
        eprintln!(
            "xtask: nightly: bench stderr (last 4 KiB):\n{}",
            String::from_utf8_lossy(&o.stderr)
        );
    }
    BenchResult {
        status,
        files,
        exit: o.as_ref().and_then(|o| o.code),
        signal: o.as_ref().and_then(|o| o.signal),
        ms: o.as_ref().map(|o| o.took.as_millis()),
        report: status == "ok" && report.is_file(),
        error: match (&o, status) {
            (None, _) => Some(format!(
                "cannot start {}",
                release.join("jpdf-bench").display()
            )),
            (Some(o), "failed") => Some(format!("jpdf-bench ended with {:?}", o.status.id())),
            _ => None,
        },
    }
}

/// The regular files directly in `dir` (no symlinks), by name; an absent dir has none.
pub fn files_in(dir: &Path) -> BTreeSet<OsString> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return BTreeSet::new();
    };
    rd.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| e.file_name())
        .collect()
}

/// Copies the artifacts in `from` that are not in `before` into `to`, at most
/// [`MAX_ARTIFACTS`] by name order; returns their names relative to `DIR` (`fuzz/<target>/…`)
/// and, if a copy failed, the error (the copies made before it stay listed).
pub fn copy_new_artifacts(
    from: &Path,
    before: &BTreeSet<OsString>,
    to: &Path,
    target: &str,
) -> (Vec<String>, Option<String>) {
    let new: Vec<OsString> = files_in(from)
        .into_iter()
        .filter(|n| !before.contains(n))
        .collect();
    if new.len() > MAX_ARTIFACTS {
        eprintln!(
            "xtask: nightly: fuzz: {target}: {} new artifacts, copying the first {MAX_ARTIFACTS}",
            new.len()
        );
    }
    let mut names = Vec::new();
    for n in new.into_iter().take(MAX_ARTIFACTS) {
        if let Err(e) = std::fs::create_dir_all(to) {
            return (names, Some(format!("cannot create {}: {e}", to.display())));
        }
        let src = from.join(&n);
        if let Err(e) = std::fs::copy(&src, to.join(&n)) {
            return (names, Some(format!("cannot copy {}: {e}", src.display())));
        }
        names.push(format!("fuzz/{target}/{}", n.to_string_lossy()));
    }
    (names, None)
}

/// The fuzz pass's status (spec item 13): a tool error is `failed`, else any failed target
/// is `crash`, else `ok`.
pub fn fuzz_status(error: bool, any_failed: bool) -> &'static str {
    match (error, any_failed) {
        (true, _) => "failed",
        (false, true) => "crash",
        (false, false) => "ok",
    }
}

/// The fuzz pass for `seconds` per target: the tool install on CI, then
/// [`fuzz::run_report`] (in `run`; a fake in the tests).
pub type Pass<'a> = &'a mut dyn FnMut(u32) -> Result<fuzz::Report, String>;

/// The real [`Pass`]: on CI the missing tools are installed first, as `cargo xtask fuzz` does;
/// after the pass, each started target's corpus is replayed (spec item 13, [`replay`]).
pub fn real_pass(root: &Path, seconds: u32, mem: bool) -> Result<fuzz::Report, String> {
    if std::env::var_os("CI").is_some() {
        fuzz::install_missing_tools(root)?;
    }
    let report = fuzz::run_report(
        root,
        &fuzz::Options {
            seconds,
            target: None,
        },
    )?;
    let replayed = replay(root, &report.started, mem);
    Ok(merge_replay(report, replayed))
}

/// The replay's outcome: the targets whose replay failed, or the error that stopped it with
/// the targets that failed before it ([`fuzz::run_all`]'s shape).
pub type Replayed = Result<Vec<String>, (String, Vec<String>)>;

/// Where the replay's build goes, beside the fuzz pass's AddressSanitizer build in `fuzz/target/`,
/// so neither rebuilds over the other.
const REPLAY_DIR: &str = "target/fuzz-replay";

/// The arguments after `cargo` that build the targets for the replay (spec item 13): no
/// sanitizer, since AddressSanitizer reserves terabytes of shadow address space at start and
/// can't run under `ulimit -v` (ADR 0017 §4); debug assertions on, as in the fuzz pass.
pub fn replay_build_args(target_dir: &Path) -> Vec<OsString> {
    let mut args: Vec<OsString> = vec![fuzz::plus_nightly().into()];
    args.extend(
        [
            "fuzz",
            "build",
            "--sanitizer",
            "none",
            "--debug-assertions",
            "--target-dir",
        ]
        .map(OsString::from),
    );
    args.push(target_dir.into());
    args
}

/// The host triple from `rustc -vV`'s output (its `host: ` line), the directory cargo-fuzz
/// builds into under the target directory.
pub fn host_triple(version: &str) -> Option<&str> {
    version
        .lines()
        .find_map(|l| l.strip_prefix("host: "))
        .map(str::trim)
        .filter(|t| !t.is_empty())
}

/// libFuzzer's arguments for one target's replay: every file of `fuzz/corpus/<target>/` run
/// once (`-runs=0`) under the fuzz pass's limits, a failing input saved to
/// `fuzz/artifacts/<target>/`, where the fuzz step copies new artifacts from.
pub fn replay_args(root: &Path, target: &str) -> Vec<OsString> {
    let fuzz_dir = root.join("fuzz");
    let mut prefix = fuzz_dir.join("artifacts").join(target).into_os_string();
    prefix.push("/");
    let mut artifact = OsString::from("-artifact_prefix=");
    artifact.push(prefix);
    vec![
        "-runs=0".into(),
        format!("-rss_limit_mb={}", fuzz::RSS_LIMIT_MB).into(),
        format!("-timeout={}", fuzz::INPUT_TIMEOUT_SECONDS).into(),
        artifact,
        fuzz_dir.join("corpus").join(target).into(),
    ]
}

/// One target's replay command: `bin args`, through the nightly's memory wrapper when `mem`
/// (spec item 6), so the process runs under the judge's address-space limit.
pub fn replay_command(bin: &Path, args: Vec<OsString>, mem: bool) -> std::process::Command {
    let mut cmd = if mem {
        let mut c = std::process::Command::new("/bin/sh");
        c.arg("-c").arg(super::MEM_WRAPPER).arg(bin);
        c
    } else {
        std::process::Command::new(bin)
    };
    cmd.args(args).stdin(std::process::Stdio::null());
    cmd
}

/// Replays each target's corpus with the binaries in `bins` (one per target, named after it),
/// all targets at once at most `jobs` at a time ([`fuzz::run_all`]), logs in `log_dir`.
/// Returns the targets whose replay failed (exit status not 0: an abort, a hang, the RSS
/// limit), or the error that stopped it with the failures before it. A missing binary is an
/// error before any run: through the wrapper, `exec` would fail as a failed target.
pub fn replay_with(
    root: &Path,
    targets: &[String],
    bins: &Path,
    mem: bool,
    log_dir: &Path,
) -> Replayed {
    if let Some(t) = targets.iter().find(|t| !bins.join(t).is_file()) {
        let bin = bins.join(t);
        return Err((format!("no replay binary {}", bin.display()), Vec::new()));
    }
    let runs = targets
        .iter()
        .map(|t| {
            let cmd = replay_command(&bins.join(t), replay_args(root, t), mem);
            (t.clone(), cmd)
        })
        .collect();
    let cores = std::thread::available_parallelism().map_or(1, usize::from);
    let jobs = fuzz::jobs(cores, targets.len());
    eprintln!(
        "xtask: nightly: fuzz: replaying {} corpora without a sanitizer{}",
        targets.len(),
        if mem { " under ulimit -v" } else { "" }
    );
    fuzz::run_all(runs, jobs, log_dir, &mut std::io::stderr(), &mut Vec::new())
}

/// The replay (spec item 13): builds the targets without a sanitizer into [`REPLAY_DIR`], then
/// [`replay_with`] their binaries; nothing to replay builds nothing.
pub fn replay(root: &Path, targets: &[String], mem: bool) -> Replayed {
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let none = |e: String| (e, Vec::new());
    let dir = root.join(REPLAY_DIR);
    let built = std::process::Command::new("cargo")
        .args(replay_build_args(&dir))
        .current_dir(root)
        .status()
        .map_err(|e| none(format!("cannot run cargo fuzz: {e}")))?;
    if !built.success() {
        return Err(none(
            "fuzz targets do not build without a sanitizer (a build failure, not a crash)".into(),
        ));
    }
    let version = std::process::Command::new("rustc")
        .args([fuzz::plus_nightly().as_str(), "-vV"])
        .output()
        .map_err(|e| none(format!("cannot run rustc: {e}")))?;
    let text = String::from_utf8_lossy(&version.stdout);
    let host = host_triple(&text)
        .filter(|_| version.status.success())
        .ok_or_else(|| none("no host triple in `rustc -vV`".into()))?;
    let bins = dir.join(host).join("release");
    let log_dir = root.join("target").join("fuzz-logs").join("replay");
    replay_with(root, targets, &bins, mem, &log_dir)
}

/// The fuzz pass's report with the replay's outcome (spec item 13): a target whose replay
/// failed is a failed target, in the report's target order; a replay error is the report's
/// error unless it has one.
pub fn merge_replay(mut report: fuzz::Report, replayed: Replayed) -> fuzz::Report {
    let (failed, error) = match replayed {
        Ok(f) => (f, None),
        Err((e, f)) => (f, Some(e)),
    };
    report.failed = report
        .targets
        .iter()
        .filter(|t| report.failed.contains(t) || failed.contains(t))
        .cloned()
        .collect();
    if let Some(e) = error {
        report.error.get_or_insert(format!("replay: {e}"));
    }
    report
}

/// Runs every fuzz target for `seconds` each and copies what they found (spec item 13).
pub fn run_fuzz(root: &Path, out: &Path, seconds: u64, pass: Pass) -> FuzzResult {
    let mut r = FuzzResult {
        status: "skipped",
        seconds,
        targets: Vec::new(),
        error: None,
    };
    if seconds == 0 {
        return r;
    }
    let artifacts = root.join("fuzz").join("artifacts");
    let dest = out.join("fuzz");
    // Every target directory's files before the pass, so only this night's are copied.
    let snapshot: Vec<(OsString, BTreeSet<OsString>)> = std::fs::read_dir(&artifacts)
        .map(|rd| {
            rd.flatten()
                .map(|e| (e.file_name(), files_in(&e.path())))
                .collect()
        })
        .unwrap_or_default();
    let pass = (|| {
        fresh_dir(&dest)?;
        // Checked before anything is installed (a tree without fuzz/ installs nothing).
        fuzz::require_project(root)?;
        let secs = u32::try_from(seconds).map_err(|_| format!("bad fuzz time {seconds}"))?;
        pass(secs)
    })();
    let report = match pass {
        Ok(rep) => rep,
        Err(e) => {
            r.status = "failed";
            r.error = Some(e);
            return r;
        }
    };
    let mut error = report.error.clone();
    // Only the targets that started: `run_all` can stop before the rest (spec item 13).
    for t in &report.started {
        let old = snapshot
            .iter()
            .find(|(n, _)| n.to_string_lossy() == t.as_str())
            .map(|(_, s)| s.clone())
            .unwrap_or_default();
        let (names, copy_error) = copy_new_artifacts(&artifacts.join(t), &old, &dest.join(t), t);
        if let Some(e) = copy_error {
            error.get_or_insert(e);
        }
        r.targets.push(TargetResult {
            name: t.clone(),
            ok: !report.failed.contains(t),
            artifacts: names,
        });
    }
    r.status = fuzz_status(error.is_some(), !report.failed.is_empty());
    r.error = error;
    r
}

fn opt<T: std::fmt::Display>(s: &mut String, v: Option<T>) {
    super::json_opt(s, v);
}

fn text(s: &mut String, v: Option<&str>) {
    match v {
        Some(t) => jpdf_bench::json::string(s, t),
        None => s.push_str("null"),
    }
}

/// `DIR/nightly.json` (spec item 14).
pub fn nightly_json(b: &BenchResult, f: &FuzzResult, bench_minutes: u64) -> String {
    let mut s = String::from("{\"schema\":1,\"regress\":\"regress.json\",\"bench\":{");
    s.push_str(&format!(
        "\"status\":\"{}\",\"minutes\":{bench_minutes},\"files\":{},\"exit\":",
        b.status, b.files
    ));
    opt(&mut s, b.exit);
    s.push_str(",\"signal\":");
    opt(&mut s, b.signal);
    s.push_str(",\"ms\":");
    opt(&mut s, b.ms);
    s.push_str(",\"report\":");
    text(&mut s, b.report.then_some("bench.json"));
    s.push_str(",\"error\":");
    text(&mut s, b.error.as_deref());
    s.push_str(&format!(
        "}},\"fuzz\":{{\"status\":\"{}\",\"seconds_per_target\":{},\"targets\":[",
        f.status, f.seconds
    ));
    for (i, t) in f.targets.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"name\":");
        jpdf_bench::json::string(&mut s, &t.name);
        s.push_str(&format!(",\"ok\":{},\"artifacts\":[", t.ok));
        for (k, a) in t.artifacts.iter().enumerate() {
            if k > 0 {
                s.push(',');
            }
            jpdf_bench::json::string(&mut s, a);
        }
        s.push_str("]}");
    }
    s.push_str("],\"error\":");
    text(&mut s, f.error.as_deref());
    s.push_str("}}\n");
    s
}

/// The `stale-summary` step (spec item 14): removes an earlier `DIR/nightly.json`, so it can't
/// stand next to this night's regress results; a failed removal is a tool failure.
pub fn remove_summary(out: &Path) -> Step {
    remove_file(&out.join("nightly.json")).map_or_else(Step::Failed, |()| Step::Ok)
}

/// The bench's stderr line (spec "Errors"): `bench: <status> (<n> files)`.
pub fn bench_line(b: &BenchResult) -> String {
    format!("xtask: nightly: bench: {} ({} files)", b.status, b.files)
}

/// The `bench` step's outcome (spec items 10, 12): `failed` is a tool failure with its error;
/// `ok`, `timeout` and `skipped` are `Ok` (a timeout is recorded, not a failure).
pub fn bench_outcome(b: &BenchResult) -> Step {
    if b.tool_failure() {
        Step::Failed(format!("bench: {}", b.error.as_deref().unwrap_or("failed")))
    } else {
        Step::Ok
    }
}

/// The fuzz pass's stderr line (spec "Errors"):
/// `fuzz: <status> (<t> targets, <S> s each, <a> artifacts)`.
pub fn fuzz_line(f: &FuzzResult) -> String {
    let found: usize = f.targets.iter().map(|t| t.artifacts.len()).sum();
    format!(
        "xtask: nightly: fuzz: {} ({} targets, {} s each, {found} artifacts)",
        f.status,
        f.targets.len(),
        f.seconds
    )
}

/// The `fuzz` step's outcome (spec items 10, 13): `failed` is a tool failure with its error;
/// `crash` (what the engine did), `ok` and `skipped` are `Ok`.
pub fn fuzz_outcome(f: &FuzzResult) -> Step {
    if f.tool_failure() {
        Step::Failed(format!("fuzz: {}", f.error.as_deref().unwrap_or("failed")))
    } else {
        Step::Ok
    }
}

/// The `summary` step (spec item 14): this night's `DIR/nightly.json`, tmp and rename; a
/// failed write is a tool failure.
pub fn write_summary(out: &Path, b: &BenchResult, f: &FuzzResult, bench_minutes: u64) -> Step {
    super::write(
        &out.join("nightly.json"),
        &nightly_json(b, f, bench_minutes),
    )
    .map_or_else(Step::Failed, |()| Step::Ok)
}

#[cfg(test)]
mod tests;
