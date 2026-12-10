//! `cargo xtask nightly [--out DIR] [--cache DIR] [--limit N] [--previous FILE] [--max-minutes M]
//! [--bench-minutes B] [--fuzz-seconds S] [--file-issues] [--all-regress]`: the regress tier through `jpdf-cli`
//! under the judge's limits, per-file results and a diff against the previous night (part 1),
//! the bench and extra fuzz time (part 2, `extra`), and issues for the night's findings
//! (part 3, `issues`). Spec: specs/tooling/nightly.md (ops/judge/CONTRACT.md §2).

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use jpdf_bench::engine::{self, Keep, Outcome, Status};
use jpdf_corpus::{Tier, fetch, manifest};
use jpdf_testgen::json::{self, Value};

use crate::limits::CaseResult;
use crate::steps::{self, Log, Outcome as Step};

/// Most `--limit` rows and most files in a previous results file (the corpus manifest's cap).
const MAX_ROWS: u64 = 200_000;
/// Most `--max-minutes`.
const MAX_MINUTES: u64 = 1440;
const DEFAULT_MINUTES: u64 = 120;
/// The judge's address-space limit, in KiB (`ulimit -v`): 2 GiB (ops/judge/lib/common.py).
pub(crate) const MEM_KIB: u64 = 2_097_152;
/// Checks that the shell can set the limit (spec item 6).
const MEM_PROBE: &str = "ulimit -v 2097152 && ulimit -v";
/// Sets the limit, then becomes `jpdf-cli` (`$0`) with its arguments (`$@`), never
/// interpolated. A failed `ulimit` exits 125: a crash, never a run without the limit.
pub(crate) const MEM_WRAPPER: &str = "ulimit -v 2097152 || exit 125; exec \"$0\" \"$@\"";
/// stderr bytes kept per run: the last ones (spec item 5).
const STDERR_CAP: u64 = 4096;
/// Largest previous results file read.
const MAX_PREVIOUS: u64 = 64 * 1024 * 1024;
/// The `schema` this build writes into `regress.json` and reads from a previous one (spec
/// items 8 and 9).
const RESULTS_SCHEMA: u64 = 1;

/// The five runs per file (spec item 4), in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Op {
    Info,
    Render1,
    Render2,
    Text1,
    Text2,
}

const OPS: [Op; 5] = [Op::Info, Op::Render1, Op::Render2, Op::Text1, Op::Text2];

impl Op {
    fn id(self) -> &'static str {
        match self {
            Op::Info => "info",
            Op::Render1 => "render1",
            Op::Render2 => "render2",
            Op::Text1 => "text1",
            Op::Text2 => "text2",
        }
    }

    fn from_id(s: &str) -> Option<Op> {
        OPS.into_iter().find(|o| o.id() == s)
    }

    /// CONTRACT §1: info 20 s, render 30 s, other commands 60 s.
    fn limit(self) -> Duration {
        Duration::from_secs(match self {
            Op::Info => 20,
            Op::Render1 | Op::Render2 => 30,
            Op::Text1 | Op::Text2 => 60,
        })
    }

    fn args(self, file: &Path, png: &Path) -> Vec<OsString> {
        let mut a: Vec<OsString> = Vec::new();
        let (cmd, page) = match self {
            Op::Info => ("info", None),
            Op::Render1 => ("render", Some("1")),
            Op::Render2 => ("render", Some("2")),
            Op::Text1 => ("text", Some("1")),
            Op::Text2 => ("text", Some("2")),
        };
        a.push(cmd.into());
        a.push(file.into());
        if let Some(p) = page {
            a.extend(["--page".into(), p.into()]);
        }
        if cmd == "render" {
            a.extend(["--dpi".into(), "72".into(), "--out".into(), png.into()]);
        }
        a
    }
}

/// Every status a run can have in a results file (spec items 5 and 7).
const STATUSES: [&str; 6] = [
    "ok",
    "error",
    "not_implemented",
    "timeout",
    "crash",
    "not_run",
];

#[derive(Debug, PartialEq, Eq)]
pub struct Options {
    pub out: PathBuf,
    pub cache: Option<PathBuf>,
    pub limit: Option<usize>,
    pub previous: Option<PathBuf>,
    pub max_minutes: u64,
    /// The bench's time limit in minutes; 0 skips it (spec item 12).
    pub bench_minutes: u64,
    /// The fuzz time per target in seconds; 0 skips it (spec item 13).
    pub fuzz_seconds: u64,
    /// `--file-issues`: the `issues` step files with `gh` (spec item 16); off by default.
    pub file_issues: bool,
    /// `--all-regress`: every row of the tier, not the nightly's fixed part (spec item 3).
    pub all_regress: bool,
}

/// A plain decimal number in `lo..=hi` (no sign, no leading `+`).
pub(crate) fn number(flag: &str, v: &str, lo: u64, hi: u64) -> Result<u64, String> {
    v.bytes()
        .all(|b| b.is_ascii_digit())
        .then(|| v.parse::<u64>().ok())
        .flatten()
        .filter(|n| (lo..=hi).contains(n))
        .ok_or_else(|| format!("bad {flag} {v:?} ({lo}-{hi})"))
}

/// Parses the arguments after `nightly` (spec item 1).
pub fn parse(args: &[String]) -> Result<Options, String> {
    let (mut out, mut cache, mut limit, mut previous, mut minutes) = (None, None, None, None, None);
    let (mut bench, mut fuzz, mut file_issues, mut all) = (None, None, false, false);
    let mut it = args.iter();
    while let Some(flag) = it.next() {
        let switch = match flag.as_str() {
            "--file-issues" => Some(&mut file_issues),
            "--all-regress" => Some(&mut all),
            _ => None,
        };
        if let Some(on) = switch {
            if std::mem::replace(on, true) {
                return Err(format!("{flag} given twice"));
            }
            continue;
        }
        let v = it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        let twice = format!("{flag} given twice");
        let dup = match flag.as_str() {
            "--out" => out.replace(PathBuf::from(v)).is_some(),
            "--cache" => cache.replace(PathBuf::from(v)).is_some(),
            "--previous" => previous.replace(PathBuf::from(v)).is_some(),
            "--limit" => {
                let n = number(flag, v, 1, MAX_ROWS)?;
                let n = usize::try_from(n).map_err(|_| format!("bad {flag} {v:?}"))?;
                limit.replace(n).is_some()
            }
            "--max-minutes" => minutes.replace(number(flag, v, 1, MAX_MINUTES)?).is_some(),
            "--bench-minutes" => bench
                .replace(number(flag, v, 0, extra::MAX_BENCH_MINUTES)?)
                .is_some(),
            "--fuzz-seconds" => fuzz
                .replace(number(flag, v, 0, extra::MAX_FUZZ_SECONDS)?)
                .is_some(),
            other => return Err(format!("unknown argument {other:?}")),
        };
        if dup {
            return Err(twice);
        }
    }
    Ok(Options {
        out: out.unwrap_or_else(|| PathBuf::from("target/xtask-out")),
        cache,
        limit,
        previous,
        max_minutes: minutes.unwrap_or(DEFAULT_MINUTES),
        bench_minutes: bench.unwrap_or(extra::DEFAULT_BENCH_MINUTES),
        fuzz_seconds: fuzz.unwrap_or(extra::DEFAULT_FUZZ_SECONDS),
        file_issues,
        all_regress: all,
    })
}

/// One manifest row: `path` is `None` when the cached file failed the blob check (missing).
#[derive(Debug, Clone)]
struct Job {
    blob: String,
    url: String,
    path: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Run {
    op: Op,
    status: &'static str,
    exit: Option<i32>,
    signal: Option<i32>,
    ms: Option<u128>,
    stderr: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct FileResult {
    blob: String,
    url: String,
    /// `None`: the file is missing (never run).
    runs: Option<Vec<Run>>,
}

/// A run's record from how it ended (`None`: it could not be started, a crash).
fn record(op: Op, o: Option<Outcome>) -> Run {
    let Some(o) = o else {
        return Run {
            op,
            status: Status::Crash.id(),
            exit: None,
            signal: None,
            ms: None,
            stderr: Some("cannot start jpdf-cli".into()),
        };
    };
    let keep = matches!(o.status, Status::Crash | Status::Timeout);
    Run {
        op,
        status: o.status.id(),
        exit: o.code,
        signal: o.signal,
        ms: Some(o.took.as_millis()),
        stderr: keep.then(|| String::from_utf8_lossy(&o.stderr).into_owned()),
    }
}

/// Runs every file's five ops in order (spec items 4–7). `elapsed` is the time since the
/// runs started; from the first check where it reaches `budget`, every run is `not_run`.
fn run_files(
    jobs: &[Job],
    png: &Path,
    budget: Duration,
    elapsed: &mut dyn FnMut() -> Duration,
    exec: &mut dyn FnMut(Op, &[OsString]) -> Option<Outcome>,
) -> (Vec<FileResult>, bool) {
    let mut over = false;
    let mut files = Vec::with_capacity(jobs.len());
    for j in jobs {
        let runs = j.path.as_ref().map(|path| {
            OPS.iter()
                .map(|&op| {
                    if !over && elapsed() >= budget {
                        over = true;
                    }
                    if over {
                        return Run {
                            op,
                            status: "not_run",
                            exit: None,
                            signal: None,
                            ms: None,
                            stderr: None,
                        };
                    }
                    if matches!(op, Op::Render1 | Op::Render2) {
                        let _ = std::fs::remove_file(png);
                    }
                    record(op, exec(op, &op.args(path, png)))
                })
                .collect()
        });
        files.push(FileResult {
            blob: j.blob.clone(),
            url: j.url.clone(),
            runs,
        });
    }
    (files, !over)
}

/// Whether `/bin/sh` can set the judge's address-space limit here (spec item 6).
pub(crate) fn memory_limit_applies() -> bool {
    Command::new("/bin/sh")
        .args(["-c", MEM_PROBE])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .is_ok_and(|o| o.status.success() && o.stdout == format!("{MEM_KIB}\n").as_bytes())
}

/// Runs `cli args` once under `limit`, through the memory wrapper when `mem` (spec item 6).
pub(crate) fn exec(cli: &Path, mem: bool, args: &[OsString], limit: Duration) -> Option<Outcome> {
    exec_env(cli, mem, args, &[], limit)
}

/// [`exec`] with changes to the environment `cli` inherits (`engine::run_child_env`); the
/// memory wrapper passes them on (`exec`).
pub(crate) fn exec_env(
    cli: &Path,
    mem: bool,
    args: &[OsString],
    env: &[(&str, Option<&str>)],
    limit: Duration,
) -> Option<Outcome> {
    if mem {
        let mut a: Vec<OsString> = vec!["-c".into(), MEM_WRAPPER.into(), cli.into()];
        a.extend_from_slice(args);
        engine::run_child_env(Path::new("/bin/sh"), &a, env, limit, STDERR_CAP, Keep::Tail)
    } else {
        engine::run_child_env(cli, args, env, limit, STDERR_CAP, Keep::Tail)
    }
}

fn json_opt<T: std::fmt::Display>(out: &mut String, v: Option<T>) {
    match v {
        Some(x) => out.push_str(&x.to_string()),
        None => out.push_str("null"),
    }
}

/// `regress.json` (spec item 8).
fn results_json(files: &[FileResult], mem: bool, max_minutes: u64, complete: bool) -> String {
    let mut counts: BTreeMap<&str, u64> = BTreeMap::new();
    let mut missing: u64 = 0;
    for f in files {
        match &f.runs {
            None => missing = missing.saturating_add(1),
            Some(runs) => {
                for r in runs {
                    let c = counts.entry(r.status).or_default();
                    *c = c.saturating_add(1);
                }
            }
        }
    }
    let mut s = format!(
        "{{\"schema\":{RESULTS_SCHEMA},\"tier\":\"regress\",\"rows\":{},",
        files.len()
    );
    s.push_str("\"memory_limit_kib\":");
    json_opt(&mut s, mem.then_some(MEM_KIB));
    s.push_str(&format!(
        ",\"max_minutes\":{max_minutes},\"complete\":{complete},\"counts\":{{"
    ));
    for st in STATUSES {
        s.push_str(&format!(
            "\"{st}\":{},",
            counts.get(st).copied().unwrap_or(0)
        ));
    }
    s.push_str(&format!("\"missing\":{missing}}},\"files\":["));
    for (i, f) in files.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str("{\"blob\":");
        jpdf_bench::json::string(&mut s, &f.blob);
        s.push_str(",\"url\":");
        jpdf_bench::json::string(&mut s, &f.url);
        s.push_str(&format!(",\"missing\":{},\"runs\":[", f.runs.is_none()));
        for (k, r) in f.runs.iter().flatten().enumerate() {
            if k > 0 {
                s.push(',');
            }
            s.push_str(&format!(
                "{{\"op\":\"{}\",\"status\":\"{}\",\"exit\":",
                r.op.id(),
                r.status
            ));
            json_opt(&mut s, r.exit);
            s.push_str(",\"signal\":");
            json_opt(&mut s, r.signal);
            s.push_str(",\"ms\":");
            json_opt(&mut s, r.ms);
            if let Some(e) = &r.stderr {
                s.push_str(",\"stderr\":");
                jpdf_bench::json::string(&mut s, e);
            }
            s.push('}');
        }
        s.push_str("]}");
    }
    s.push_str("]}\n");
    s
}

/// (blob, op) → (status, url), the shape both sides of the diff are compared in.
type Statuses = BTreeMap<(String, Op), (String, String)>;

fn current_statuses(files: &[FileResult]) -> Statuses {
    let mut m = Statuses::new();
    for f in files {
        for op in OPS {
            let st = match &f.runs {
                None => Some("missing"),
                Some(runs) => runs.iter().find(|r| r.op == op).map(|r| r.status),
            };
            if let Some(st) = st {
                m.insert((f.blob.clone(), op), (st.to_string(), f.url.clone()));
            }
        }
    }
    m
}

fn is_blob(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// What a valid previous `regress.json` holds (spec item 9).
#[derive(Debug, PartialEq, Eq)]
enum PreviousFile {
    /// This build's schema: the file's statuses.
    Current(Statuses),
    /// Another schema, an integer: nothing else in the file is read (no diff).
    OtherSchema(u64),
}

/// Checks a previous `regress.json` (spec item 9): a JSON object whose `schema` is an integer,
/// and for [`RESULTS_SCHEMA`] its files. `max_files` is [`MAX_ROWS`] outside tests.
fn parse_previous(text: &str, max_files: u64) -> Result<PreviousFile, String> {
    let v = json::parse(text)?;
    if !matches!(v, Value::Object(_)) {
        return Err("not a JSON object".into());
    }
    // Digits only: the reader gives a number's source text, and `u64::from_str` would also
    // take a leading `+`.
    let schema = match v.get("schema") {
        Some(Value::Number(n)) if n.bytes().all(|b| b.is_ascii_digit()) => n.parse::<u64>().ok(),
        _ => None,
    }
    .ok_or("schema is not an integer from 0 to 2^64 - 1")?;
    if schema != RESULTS_SCHEMA {
        return Ok(PreviousFile::OtherSchema(schema));
    }
    let files = v
        .get("files")
        .and_then(Value::as_array)
        .ok_or("no files array")?;
    if u64::try_from(files.len()).map_or(true, |n| n > max_files) {
        return Err(format!("more than {max_files} files"));
    }
    let mut m = Statuses::new();
    let mut blobs = std::collections::BTreeSet::new();
    for (i, f) in files.iter().enumerate() {
        let at = |what: &str| format!("files[{i}]: {what}");
        let blob = f
            .get("blob")
            .and_then(Value::as_str)
            .filter(|b| is_blob(b))
            .ok_or_else(|| at("bad blob"))?;
        if !blobs.insert(blob) {
            return Err(at("blob listed twice"));
        }
        let url = f
            .get("url")
            .and_then(Value::as_str)
            .ok_or_else(|| at("no url"))?;
        let missing = match f.get("missing") {
            Some(Value::Bool(b)) => *b,
            _ => return Err(at("missing is not a boolean")),
        };
        let runs = f
            .get("runs")
            .and_then(Value::as_array)
            .ok_or_else(|| at("no runs array"))?;
        if missing {
            if !runs.is_empty() {
                return Err(at("a missing file has runs"));
            }
            for op in OPS {
                m.insert((blob.to_string(), op), ("missing".into(), url.to_string()));
            }
            continue;
        }
        for r in runs {
            let op = r
                .get("op")
                .and_then(Value::as_str)
                .and_then(Op::from_id)
                .ok_or_else(|| at("unknown op"))?;
            let st = r
                .get("status")
                .and_then(Value::as_str)
                .filter(|s| STATUSES.contains(s))
                .ok_or_else(|| at("unknown status"))?;
            if m.insert((blob.to_string(), op), (st.to_string(), url.to_string()))
                .is_some()
            {
                return Err(at("op listed twice"));
            }
        }
    }
    Ok(PreviousFile::Current(m))
}

fn is_failure(st: &str) -> bool {
    st == "crash" || st == "timeout"
}

/// `regress-diff.json` for a previous file (spec item 9), and the stderr summary line.
fn diff_json(previous: &str, before: &Statuses, after: &Statuses) -> (String, String) {
    let keys: std::collections::BTreeSet<&(String, Op)> =
        before.keys().chain(after.keys()).collect();
    let (mut changes, mut new_failures, mut fixed) = (0u64, 0u64, 0u64);
    let mut s = String::from("{\"schema\":1,\"previous\":");
    jpdf_bench::json::string(&mut s, previous);
    s.push_str(",\"changes\":[");
    for key in keys {
        let (b, a) = (before.get(key), after.get(key));
        let bs = b.map_or("absent", |x| x.0.as_str());
        let as_ = a.map_or("absent", |x| x.0.as_str());
        if bs == as_ {
            continue;
        }
        if is_failure(as_) && !is_failure(bs) {
            new_failures = new_failures.saturating_add(1);
        }
        if is_failure(bs) && matches!(as_, "ok" | "error" | "not_implemented") {
            fixed = fixed.saturating_add(1);
        }
        if changes > 0 {
            s.push(',');
        }
        changes = changes.saturating_add(1);
        let url = a.or(b).map_or("", |x| x.1.as_str());
        s.push_str("{\"blob\":");
        jpdf_bench::json::string(&mut s, &key.0);
        s.push_str(",\"url\":");
        jpdf_bench::json::string(&mut s, url);
        s.push_str(&format!(
            ",\"op\":\"{}\",\"before\":\"{bs}\",\"after\":\"{as_}\"}}",
            key.1.id()
        ));
    }
    s.push_str(&format!(
        "],\"new_failures\":{new_failures},\"fixed\":{fixed}}}\n"
    ));
    let line = format!(
        "nightly: regress diff: {changes} changes, {new_failures} new crash/timeout, {fixed} fixed"
    );
    (s, line)
}

/// Reads a regular UTF-8 file of at most `cap` bytes ([`crate::bounded::read_regular`]);
/// `Ok(None)` when nothing is at `path`.
fn read_bounded(path: &Path, cap: u64) -> Result<Option<String>, String> {
    match crate::bounded::read_regular(path, cap)? {
        None => Ok(None),
        Some(buf) => String::from_utf8(buf)
            .map(Some)
            .map_err(|_| "not UTF-8".to_string()),
    }
}

/// The previous night, loaded and checked before any run (spec item 9), so an invalid file
/// fails at once and a `--previous` that is this night's own `regress.json` is read before
/// it is replaced.
#[derive(Debug, PartialEq, Eq)]
enum Previous {
    /// No diff: why.
    Nothing(String),
    /// The path as given, and its statuses.
    Loaded(String, Statuses),
}

fn load_previous(previous: Option<&Path>) -> Result<Previous, String> {
    let Some(p) = previous else {
        return Ok(Previous::Nothing("no --previous results given".into()));
    };
    let shown = p.display().to_string();
    let bad = |e: String| format!("previous results {shown}: {e}");
    match read_bounded(p, MAX_PREVIOUS).map_err(bad)? {
        None => Ok(Previous::Nothing(format!("no previous results at {shown}"))),
        Some(text) => match parse_previous(&text, MAX_ROWS).map_err(bad)? {
            PreviousFile::Current(before) => Ok(Previous::Loaded(shown, before)),
            // So a change of the format can't fail every night until the old file is
            // deleted by hand (#500).
            PreviousFile::OtherSchema(n) => Ok(Previous::Nothing(format!(
                "previous results {shown} have schema {n}, this build reads schema {RESULTS_SCHEMA}"
            ))),
        },
    }
}

/// The diff file's text and stderr line.
fn diff_for(previous: &Previous, files: &[FileResult]) -> (String, String) {
    match previous {
        Previous::Nothing(note) => {
            let mut s = String::from("{\"schema\":1,\"previous\":null,\"note\":");
            jpdf_bench::json::string(&mut s, note);
            s.push_str("}\n");
            (s, format!("nightly: {note}: no diff"))
        }
        Previous::Loaded(shown, before) => diff_json(shown, before, &current_statuses(files)),
    }
}

/// A run that never started ([`record`] of `None`; spec item 10: a tool failure, not a crash
/// of `jpdf-cli`).
fn never_started(r: &Run) -> bool {
    r.status == "crash" && r.exit.is_none() && r.signal.is_none() && r.ms.is_none()
}

/// Runs that never started.
fn unstarted(files: &[FileResult]) -> usize {
    files
        .iter()
        .flat_map(|f| f.runs.iter().flatten())
        .filter(|r| never_started(r))
        .count()
}

pub(crate) fn write(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, text)
        .and_then(|()| std::fs::rename(&tmp, path))
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// Builds `jpdf-cli` the judge's way; returns its path (spec item 2).
pub(crate) fn build_cli(root: &Path) -> Result<PathBuf, String> {
    Ok(crate::bench::release_build(root, &["jpdf-cli"])?.join("jpdf-cli"))
}

/// The corpus step's data for the fetch (spec item 3): the selected rows and the cache dir.
struct Corpus {
    entries: Vec<manifest::Entry>,
    dir: PathBuf,
}

/// What the regress runs produced (spec items 4–7).
struct Ran {
    files: Vec<FileResult>,
    complete: bool,
}

/// The nightly's steps (spec item 15), called only by [`drive`] (ADR 0013, P4). Each returns
/// its own [`Step`] outcome, plus the data a later step needs; none decides the order.
trait Steps {
    /// Item 9: the previous night, loaded and checked before anything else.
    fn previous(&mut self) -> Result<Previous, Step>;
    /// Item 2: the release build; the absolute path of `jpdf-cli`.
    fn build(&mut self) -> Result<PathBuf, Step>;
    /// Item 10: an executable `jpdf-cli` where the build put it.
    fn executable(&mut self, cli: &Path) -> Step;
    /// Item 6: whether runs get the memory wrapper.
    fn memory(&mut self) -> Result<bool, Step>;
    /// Item 4: the engine watchdog.
    fn watchdog(&mut self) -> Step;
    /// Item 11: the limits cases (`Finding` when one failed) and their results.
    fn limits(&mut self, cli: &Path, mem: bool) -> (Step, Vec<CaseResult>);
    /// Item 3: the cache and the manifest's selected rows.
    fn corpus(&mut self) -> Result<Corpus, Step>;
    /// Item 3: the fetch and its rows as jobs (`Infra` by the judge's rule, `Failed` for an
    /// integrity failure).
    fn fetch(&mut self, corpus: &Corpus) -> (Step, Vec<Job>);
    /// The work directory; the absolute path renders go to.
    fn workdir(&mut self) -> Result<PathBuf, Step>;
    /// Items 4–7: the regress runs (`Failed` when a run could not start).
    fn runs(&mut self, jobs: &[Job], png: &Path, cli: &Path, mem: bool) -> (Step, Ran);
    /// Item 8: `regress.json`.
    fn results(&mut self, ran: &Ran, mem: bool) -> Step;
    /// Item 9: `regress-diff.json`.
    fn diff(&mut self, previous: &Previous, ran: &Ran) -> Step;
    /// Item 14: an earlier `nightly.json` removed (before the bench).
    fn stale_summary(&mut self) -> Step;
    /// Item 12: the bench on the first verified files (`Failed` only for status `failed`).
    fn bench(&mut self, jobs: &[Job], mem: bool) -> (Step, extra::BenchResult);
    /// Item 13: the extra fuzz pass and the corpus replay, through the memory wrapper when
    /// `mem` (`Failed` only for status `failed`).
    fn fuzz(&mut self, mem: bool) -> (Step, extra::FuzzResult);
    /// Item 14: this night's `nightly.json` from the bench's and the fuzz pass's results.
    fn summary(&mut self, bench: &extra::BenchResult, fuzz: &extra::FuzzResult) -> Step;
    /// Item 16: issues for the night's findings; `files` is `None` when the night stopped
    /// before the regress runs, `extra` when it stopped before the fuzz pass ended.
    fn issues(
        &mut self,
        limits: &[CaseResult],
        previous: &Previous,
        files: Option<&[FileResult]>,
        extra: Option<&Extra>,
    ) -> Step;
}

/// The bench's and the fuzz pass's results, for `summary` and `issues` (spec items 14, 16).
struct Extra {
    bench: extra::BenchResult,
    fuzz: extra::FuzzResult,
}

/// What the steps produced that the `issues` step reads (spec item 16).
#[derive(Default)]
struct Night {
    previous: Option<Previous>,
    limits: Option<Vec<CaseResult>>,
    ran: Option<Ran>,
    extra: Option<Extra>,
}

/// The nightly's order (spec items 10, 11 and 15): which steps run, and what a failure stops.
/// Returns `log` with every step that ran, in order.
fn drive(s: &mut dyn Steps, mut log: Log) -> Log {
    let mut night = Night::default();
    let _ = sequence(s, &mut log, &mut night);
    // Item 16: last, after a stop too, once the limits part ran (the previous file was read
    // before it).
    if let (Some(previous), Some(limits)) = (&night.previous, &night.limits) {
        let files = night.ran.as_ref().map(|r| r.files.as_slice());
        log.push(
            "issues",
            s.issues(limits, previous, files, night.extra.as_ref()),
        );
    }
    log
}

/// [`drive`]'s body; `None` is a stop. What later steps (and `issues`) read goes into `night`.
fn sequence(s: &mut dyn Steps, log: &mut Log, night: &mut Night) -> Option<()> {
    let previous = &*night.previous.insert(log.take("previous", s.previous())?);
    let cli = log.take("build", s.build())?;
    log.proceed("executable", s.executable(&cli))
        .then_some(())?;
    let mem = log.take("memory", s.memory())?;
    log.proceed("watchdog", s.watchdog()).then_some(())?;
    // Item 11: before the fetch, so a night without network still runs them; whatever their
    // outcome, the regress part runs.
    let (limited, cases) = s.limits(&cli, mem);
    log.push("limits", limited);
    night.limits = Some(cases);
    let corpus = log.take("corpus", s.corpus())?;
    let (fetched, jobs) = s.fetch(&corpus);
    let infra = matches!(fetched, Step::Infra(_));
    log.push("fetch", fetched);
    // Item 10: no verified file stops the night before the runs; that is the fetch's 75 when
    // it was an infrastructure failure, else a tool failure of its own.
    if !jobs.iter().any(|j| j.path.is_some()) {
        if !infra {
            log.push(
                "files",
                Step::Failed(format!(
                    "no regress file to run ({} rows missing)",
                    jobs.len()
                )),
            );
        }
        return None;
    }
    let png = log.take("workdir", s.workdir())?;
    let (ran_outcome, ran) = s.runs(&jobs, &png, &cli, mem);
    log.push("runs", ran_outcome);
    let ran = &*night.ran.insert(ran);
    // Item 12: a failed `regress.json` write stops the night; a failed diff doesn't.
    log.proceed("results", s.results(ran, mem)).then_some(())?;
    log.push("diff", s.diff(previous, ran));
    // Items 12–14: none of these stops the night; the removal comes before the bench and the
    // write after the fuzz pass, each with its own outcome.
    log.push("stale-summary", s.stale_summary());
    let (benched, bench) = s.bench(&jobs, mem);
    log.push("bench", benched);
    let (fuzzed, fuzz) = s.fuzz(mem);
    log.push("fuzz", fuzzed);
    let extra = &*night.extra.insert(Extra { bench, fuzz });
    log.push("summary", s.summary(&extra.bench, &extra.fuzz));
    Some(())
}

/// The whole nightly (spec items 2–15): the real steps through [`drive`]; returns the exit
/// code, `steps::exit_code` of the log, after printing `JUDGE-INFRA-FAILURE` exactly when it is
/// 75 (item 10).
pub fn run(root: &Path, opts: &Options) -> u8 {
    let corpus_root = jpdf_corpus::repo_root();
    let real = &mut Real {
        root,
        corpus_root: &corpus_root,
        opts,
    };
    let log = drive(real, Log::printing("xtask: nightly: "));
    if let Some(line) = steps::infra_line(&log) {
        eprintln!("{line}");
    }
    steps::exit_code(&log)
}

/// The real steps: each maps the existing function's result to a [`Step`] (ADR 0013
/// invariant 4).
struct Real<'a> {
    root: &'a Path,
    /// The checkout whose regress manifest the corpus step reads as a repository input
    /// ([`jpdf_corpus::repo_root`], lexical; ADR 0044), a scratch tree in tests.
    corpus_root: &'a Path,
    opts: &'a Options,
}

impl Steps for Real<'_> {
    fn previous(&mut self) -> Result<Previous, Step> {
        load_previous(self.opts.previous.as_deref()).map_err(Step::Failed)
    }

    fn build(&mut self) -> Result<PathBuf, Step> {
        build_cli(self.root)
            .and_then(|p| std::path::absolute(p).map_err(|e| e.to_string()))
            .map_err(Step::Failed)
    }

    fn executable(&mut self, cli: &Path) -> Step {
        if is_executable_file(cli) {
            Step::Ok
        } else {
            Step::Failed(format!(
                "no executable jpdf-cli at {} after the build",
                cli.display()
            ))
        }
    }

    fn memory(&mut self) -> Result<bool, Step> {
        memory_limit_allowed(memory_limit_applies(), cfg!(target_os = "linux"))
            .map_err(Step::Failed)
    }

    fn watchdog(&mut self) -> Step {
        engine::start_watchdog().map_or_else(Step::Failed, |()| Step::Ok)
    }

    fn limits(&mut self, cli: &Path, mem: bool) -> (Step, Vec<CaseResult>) {
        let mib = crate::limits::DEFAULT_MIB;
        match crate::limits::run_results(self.root, cli, mem, &self.opts.out, mib) {
            Ok(cases) if cases.iter().all(|c| c.status == "pass") => (Step::Ok, cases),
            Ok(cases) => (Step::Finding, cases),
            Err(e) => (Step::Failed(format!("limits: {e}")), Vec::new()),
        }
    }

    fn corpus(&mut self) -> Result<Corpus, Step> {
        let cache = jpdf_corpus::resolve_cache(
            self.opts.cache.clone(),
            std::env::var_os("JPDF_CORPUS_CACHE").map(PathBuf::from),
            std::env::var_os("HOME").map(PathBuf::from),
            self.corpus_root,
        )
        .map_err(|e| Step::Failed(e.to_string()))?;
        let m = Tier::Regress
            .load(self.corpus_root)
            .map_err(|e| Step::Failed(e.to_string()))?;
        let entries = night_rows(m.entries, self.opts.all_regress, self.opts.limit);
        let dir = jpdf_corpus::sub_dir(&cache, &Tier::Regress.name())
            .map_err(|e| Step::Failed(e.to_string()))?;
        Ok(Corpus { entries, dir })
    }

    fn fetch(&mut self, c: &Corpus) -> (Step, Vec<Job>) {
        let report = fetch::fetch(&c.entries, &c.dir, &fetch::Options::default());
        for line in report.integrity.iter().chain(&report.failed) {
            eprintln!("xtask: nightly: fetch: {line}");
        }
        eprintln!("xtask: nightly: fetch: {}", report.summary());
        let outcome = match report.exit_code() {
            0 => Step::Ok,
            75 => Step::Infra(format!(
                "{} regress files could not be fetched",
                report.failed.len()
            )),
            _ => Step::Failed(format!(
                "fetch: {} rows failed the integrity check",
                report.integrity.len()
            )),
        };
        (outcome, jobs_for(&c.entries, &c.dir))
    }

    fn workdir(&mut self) -> Result<PathBuf, Step> {
        let work = self.opts.out.join("work");
        std::fs::create_dir_all(&work)
            .map_err(|e| format!("cannot write {}: {e}", work.display()))
            .and_then(|()| std::path::absolute(work.join("render.png")).map_err(|e| e.to_string()))
            .map_err(Step::Failed)
    }

    fn runs(&mut self, jobs: &[Job], png: &Path, cli: &Path, mem: bool) -> (Step, Ran) {
        let budget = Duration::from_secs(self.opts.max_minutes.saturating_mul(60));
        let start = Instant::now();
        let (files, complete) = run_files(
            jobs,
            png,
            budget,
            &mut || start.elapsed(),
            &mut |op, args| exec(cli, mem, args, op.limit()),
        );
        let n = unstarted(&files);
        let outcome = if n > 0 {
            Step::Failed(format!("{n} runs could not start {}", cli.display()))
        } else {
            Step::Ok
        };
        (outcome, Ran { files, complete })
    }

    fn results(&mut self, ran: &Ran, mem: bool) -> Step {
        let path = self.opts.out.join("regress.json");
        let text = results_json(&ran.files, mem, self.opts.max_minutes, ran.complete);
        if let Err(e) = write(&path, &text) {
            return Step::Failed(e);
        }
        eprintln!(
            "xtask: nightly: wrote {} ({} files{})",
            path.display(),
            ran.files.len(),
            if ran.complete {
                ""
            } else {
                ", time budget reached"
            }
        );
        Step::Ok
    }

    fn diff(&mut self, previous: &Previous, ran: &Ran) -> Step {
        let (text, line) = diff_for(previous, &ran.files);
        eprintln!("{line}");
        let path = self.opts.out.join("regress-diff.json");
        let Err(e) = write(&path, &text) else {
            return Step::Ok;
        };
        // An earlier night's diff must not sit next to this night's results (spec item 10);
        // best effort: a failed removal is only logged.
        if let Err(r) = std::fs::remove_file(&path)
            && r.kind() != std::io::ErrorKind::NotFound
        {
            eprintln!("xtask: nightly: cannot remove {}: {r}", path.display());
        }
        Step::Failed(e)
    }

    fn stale_summary(&mut self) -> Step {
        extra::remove_summary(&self.opts.out)
    }

    fn bench(&mut self, jobs: &[Job], mem: bool) -> (Step, extra::BenchResult) {
        let root = self.root;
        let b = extra::run_bench(
            &self.opts.out,
            jobs,
            self.opts.bench_minutes,
            &mut || crate::bench::build(root),
            &mut |bin, args, limit| exec(bin, mem, args, limit),
        );
        eprintln!("{}", extra::bench_line(&b));
        (extra::bench_outcome(&b), b)
    }

    fn fuzz(&mut self, mem: bool) -> (Step, extra::FuzzResult) {
        let root = self.root;
        let f = extra::run_fuzz(root, &self.opts.out, self.opts.fuzz_seconds, &mut |secs| {
            extra::real_pass(root, secs, mem)
        });
        eprintln!("{}", extra::fuzz_line(&f));
        (extra::fuzz_outcome(&f), f)
    }

    fn summary(&mut self, bench: &extra::BenchResult, fuzz: &extra::FuzzResult) -> Step {
        extra::write_summary(&self.opts.out, bench, fuzz, self.opts.bench_minutes)
    }

    fn issues(
        &mut self,
        limits: &[CaseResult],
        previous: &Previous,
        files: Option<&[FileResult]>,
        extra: Option<&Extra>,
    ) -> Step {
        let found = issues::night_findings(
            limits,
            Some(previous),
            files,
            extra.map(|e| &e.bench),
            extra.map(|e| &e.fuzz),
        );
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let run_id = std::env::var("GITHUB_RUN_ID").ok();
        let night = issues::night_label(now, run_id.as_deref());
        issues::step(
            self.opts.file_issues,
            &mut issues::RealGh::new(),
            &found,
            &night,
        )
    }
}

/// The share of the archive rows a night takes: those whose blob id, read as a 160-bit
/// number, is divisible by this (ADR 0023 item 9; spec item 3).
const ARCHIVE_DIVISOR: u32 = 7;

/// Whether a row is in the nightly's fixed part (spec item 3): every git row, and an archive
/// row (ADR 0023) whose blob id is divisible by [`ARCHIVE_DIVISOR`], so every night takes the
/// same files and never downloads the whole sample. An archive row whose blob id is not 40
/// hex digits is never taken (the manifest's parser allows none).
fn in_night(e: &manifest::Entry) -> bool {
    if e.member.is_none() {
        return true;
    }
    // Horner's rule mod the divisor: no 160-bit arithmetic needed (r < 7, so r * 16 + 15 fits).
    e.blob.len() == 40
        && e.blob.chars().try_fold(0u32, |r, c| {
            r.checked_mul(16)?
                .checked_add(c.to_digit(16)?)?
                .checked_rem(ARCHIVE_DIVISOR)
        }) == Some(0)
}

/// The rows a night runs: the fixed part (or the whole tier with `--all-regress`), then
/// `--limit` over them in blob-id order.
fn night_rows(
    entries: Vec<manifest::Entry>,
    all: bool,
    limit: Option<usize>,
) -> Vec<manifest::Entry> {
    let rows = entries.into_iter().filter(|e| all || in_night(e)).collect();
    fetch::select(rows, limit)
}

/// The rows as jobs: a row whose cached file fails the blob check is missing (spec item 3).
fn jobs_for(entries: &[manifest::Entry], dir: &Path) -> Vec<Job> {
    entries
        .iter()
        .map(|e| {
            let p = dir.join(format!("{}.pdf", e.blob));
            Job {
                blob: e.blob.clone(),
                url: e.url.clone(),
                path: fetch::is_verified(&p, e).then_some(p),
            }
        })
        .collect()
}

/// Whether runs get the memory wrapper (spec item 6): the probe result, except that on
/// Linux a failed probe is a tool failure.
pub(crate) fn memory_limit_allowed(applies: bool, linux: bool) -> Result<bool, String> {
    if applies {
        return Ok(true);
    }
    if linux {
        return Err(format!(
            "ulimit -v {MEM_KIB} is not enforced here (the judge's Linux limit)"
        ));
    }
    eprintln!("xtask: nightly: the 2 GiB address-space limit is not applied on this OS");
    Ok(false)
}

/// A regular file that this process may execute (unix). Through the memory wrapper `/bin/sh`
/// always starts, so a `jpdf-cli` it can't exec would look like a crash (126) per run: it is
/// refused before the runs instead (spec item 10). The execute bit alone isn't enough: the
/// kernel checks only the caller's class (owner, else group, else other), so a runner-owned
/// file with mode 0o610 or 0o601 can't be exec'd (#323). The shell's `test -x` applies the same
/// permission rule for the effective ids (POSIX `test`; for root, any execute bit), with no new
/// crate. Some shells decide it from `stat` rather than the kernel, so ACLs or a `noexec` mount
/// may not be seen. A shell that can't start counts as "not executable", so the nightly stops
/// with a tool failure.
pub(crate) fn is_executable_file(p: &Path) -> bool {
    #[cfg(unix)]
    {
        std::fs::metadata(p).is_ok_and(|m| m.is_file())
            && std::process::Command::new("/bin/sh")
                .args(["-c", "test -x \"$0\""])
                .arg(p)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|st| st.success())
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

mod extra;
mod issues;

/// The body line of a nightly finding's issue; the scheduler's step 5 finds them by it (#638).
pub(crate) use issues::SIGNATURE;

#[cfg(test)]
mod tests;
