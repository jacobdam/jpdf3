//! `cargo xtask issue-lint`: every open issue carries exactly one `area:` label from
//! `ops/areas.toml` and one `origin:` label, and a follow-up names its parent (ADR 0011 §4;
//! specs/tooling/issue-lint.md). Read-only: it runs `git ls-files` and one `gh issue list`.
//!
//! GitHub text (bodies, label names) is data: it is only compared, and anything printed from it
//! goes through `{:?}`, so it can't forge a report line.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use jpdf_testgen::json::{self, Value};

/// `--limit` of the issue list; a list of exactly this many may be cut off (exit 2).
pub const LIST_LIMIT: usize = 1000;
/// Longest area name: a GitHub label holds 50 characters and `area:` takes 5.
pub const MAX_NAME: usize = 45;
/// The `origin:` values (ADR 0011 §4).
pub const ORIGINS: [&str; 6] = ["owner", "review", "audit", "qc", "discovery", "follow-up"];
/// Areas ADR 0011 §3 names; both must exist with `kind = "process"`.
const REQUIRED_PROCESS: [&str; 2] = ["process", "records"];
const AREAS_FILE: &str = "ops/areas.toml";
/// Largest value of a `[capacity]` key (ADR 0027): the window counts work records of the last
/// 7 days, about 40 a day at most, so 100 is far above any useful setting.
pub const MAX_CAPACITY: u32 = 100;
const FOLLOW_UP: &str = "Follow-up of: #";

/// The live issue list command (test `live_command_flags` pins it).
pub fn gh_args() -> Vec<String> {
    let limit = LIST_LIMIT.to_string();
    [
        "issue",
        "list",
        "--state",
        "open",
        "--limit",
        &limit,
        "--json",
        "number,labels,body,milestone",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect()
}

/// The page size of the open-milestone list; a full page is exit 2 (`current_milestone`).
const MILESTONE_PAGE: usize = 100;

/// The live open-milestone list (ADR 0027 task 5: the current milestone for `exit-path`).
pub fn milestone_args() -> Vec<String> {
    [
        "api",
        "repos/jacobdam/jpdf3/milestones?state=open&per_page=100",
    ]
    .iter()
    .map(|s| (*s).to_owned())
    .collect()
}

/// The milestone of process work (ADR 0012 §2) and the four labels exactly one of which each
/// of its open issues carries (ADR 0027 clause 4).
const OPS_MILESTONE: &str = "Ops";
const OPS_LABELS: [&str; 4] = ["ops-tier:1", "ops-tier:2", "ops-tier:3", "ops-security"];
const EXIT_PATH: &str = "exit-path";

/// The live tracked-file command: `-z` prints paths unquoted (no `core.quotePath`
/// C-quoting), NUL-separated (test `live_command_flags`).
pub fn git_args(root: &str) -> Vec<String> {
    ["-C", root, "ls-files", "-z"]
        .iter()
        .map(|s| (*s).to_owned())
        .collect()
}

/// `git ls-files -z` output as the one-path-per-line text `lint` reads. A path holding `\n` or
/// `\r` can't be written that way, so it is an error (exit 2), not a silent split.
pub fn tree_from_z(out: &str) -> Result<String, String> {
    let paths: Vec<&str> = out.split('\0').filter(|p| !p.is_empty()).collect();
    if let Some(bad) = paths.iter().find(|p| p.contains(['\n', '\r'])) {
        return Err(format!(
            "git ls-files: tracked path {bad:?} holds a line break"
        ));
    }
    Ok(paths.join("\n"))
}

pub struct Options {
    pub from: Option<PathBuf>,
}

pub fn parse(args: &[String]) -> Result<Options, String> {
    match args {
        [] => Ok(Options { from: None }),
        [flag, dir] if flag == "--from" => Ok(Options {
            from: Some(PathBuf::from(dir)),
        }),
        _ => Err("issue-lint takes only --from DIR".to_owned()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Area {
    pub name: String,
    pub kind: Kind,
    pub paths: Vec<String>,
    /// The `lessons` key (ADR 0028 clause 4): the `ops/lessons/<name>.md` files a pick of an
    /// issue in this area loads. `None` when the key is missing, which the lint reports.
    pub lessons: Option<Vec<String>>,
}

/// The lesson file a `lessons` name stands for (ADR 0028 clause 4).
pub fn lesson_file(name: &str) -> String {
    format!("ops/lessons/{name}.md")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Product,
    Process,
}

/// The `[capacity]` table (ADR 0027 clause 1): step 10 gives `ops` of every `product + ops`
/// picks to `Ops`, over the newest `window` work records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capacity {
    pub product: u32,
    pub ops: u32,
    pub window: u32,
}

/// The report: stdout text and whether any problem was found.
pub struct Report {
    pub text: String,
    pub problems: usize,
}

/// Lints the inputs: `Ok` with the report (exit 0 or 1), `Err` when it can't run (exit 2).
pub fn run(root: &Path, opts: &Options) -> Result<Report, String> {
    let (areas_text, tree, issues, milestones) = match &opts.from {
        Some(dir) => (
            read(&dir.join("areas.toml"))?,
            read(&dir.join("tree.txt"))?,
            read(&dir.join("issues.json"))?,
            read(&dir.join("milestones.json"))?,
        ),
        None => {
            let areas = read(&root.join(AREAS_FILE))?;
            let git = git_args(&root.to_string_lossy());
            let gitv: Vec<&str> = git.iter().map(String::as_str).collect();
            let tree = crate::macos::capture("git", &gitv, None)
                .map_err(|e| format!("git ls-files: {e}"))
                .and_then(|(out, _)| tree_from_z(&out))?;
            let args = gh_args();
            let argv: Vec<&str> = args.iter().map(String::as_str).collect();
            let issues = crate::macos::capture("gh", &argv, None)
                .map(|(out, _)| out)
                .map_err(|e| format!("gh issue list: {e}"))?;
            let margs = milestone_args();
            let margv: Vec<&str> = margs.iter().map(String::as_str).collect();
            let milestones = crate::macos::capture("gh", &margv, None)
                .map(|(out, _)| out)
                .map_err(|e| format!("gh api milestones: {e}"))?;
            (areas, tree, issues, milestones)
        }
    };
    lint(&areas_text, &tree, &issues, &milestones)
}

fn read(p: &Path) -> Result<String, String> {
    fs::read_to_string(p).map_err(|e| format!("read {}: {e}", p.display()))
}

/// The pure lint over the four input texts.
pub fn lint(
    areas_text: &str,
    tree: &str,
    issues: &str,
    milestones: &str,
) -> Result<Report, String> {
    let (areas, capacity) = parse_config(areas_text).map_err(|e| format!("{AREAS_FILE}: {e}"))?;
    let current = current_milestone(milestones)?;
    let files: BTreeSet<&str> = tree.lines().filter(|l| !l.is_empty()).collect();
    if files.is_empty() {
        return Err("the tracked-file list is empty: nothing to check paths against".to_owned());
    }
    let list = parse_issues(issues)?;
    if list.is_empty() {
        return Err("the open issue list is empty: nothing was checked".to_owned());
    }
    if list.len() >= LIST_LIMIT {
        return Err(format!(
            "gh returned {} issues, the --limit: the list may be cut off",
            list.len()
        ));
    }
    let names: BTreeSet<&str> = areas.iter().map(|a| a.name.as_str()).collect();
    let process: BTreeSet<String> = areas
        .iter()
        .filter(|a| a.kind == Kind::Process)
        .map(|a| format!("area:{}", a.name))
        .collect();
    let mut text = String::new();
    let mut problems = 0usize;
    let mut bad_issues = 0usize;
    for issue in &list {
        let mut found = issue_problems(issue, &names);
        found.extend(ops_problems(issue, &process, current.as_deref()));
        if !found.is_empty() {
            bad_issues = bad_issues.saturating_add(1);
        }
        for p in found {
            problems = problems.saturating_add(1);
            let _ = writeln!(text, "#{}: {p}", issue.number);
        }
    }
    if capacity.is_none() {
        problems = problems.saturating_add(1);
        let _ = writeln!(
            text,
            "{AREAS_FILE}: no [capacity] table (ADR 0027 clause 1; cargo xtask next-session needs it)"
        );
    }
    for a in &areas {
        match &a.lessons {
            None => {
                problems = problems.saturating_add(1);
                let _ = writeln!(
                    text,
                    "{AREAS_FILE}: area {} has no lessons key (ADR 0028 clause 4)",
                    a.name
                );
            }
            Some(names) => {
                for l in names {
                    let file = lesson_file(l);
                    if !files.contains(file.as_str()) {
                        problems = problems.saturating_add(1);
                        let _ = writeln!(
                            text,
                            "{AREAS_FILE}: lessons name {l} of area {} names no tracked file {file}",
                            a.name
                        );
                    }
                }
            }
        }
        for p in &a.paths {
            if !covers(p, &files) {
                problems = problems.saturating_add(1);
                let _ = writeln!(
                    text,
                    "{AREAS_FILE}: path {p} of area {} matches no tracked file",
                    a.name
                );
            }
        }
    }
    if problems == 0 {
        let _ = writeln!(text, "issue-lint: {} open issues, no problems", list.len());
    } else {
        let _ = writeln!(
            text,
            "issue-lint: {problems} problem(s) in {bad_issues} of {} open issues",
            list.len()
        );
    }
    Ok(Report { text, problems })
}

/// A listed path covers a tracked file: the file itself, or, for a directory path (ending in
/// `/`), any file under it.
fn covers(path: &str, files: &BTreeSet<&str>) -> bool {
    if path.ends_with('/') {
        files
            .range::<str, _>((std::ops::Bound::Included(path), std::ops::Bound::Unbounded))
            .next()
            .is_some_and(|f| f.starts_with(path))
    } else {
        files.contains(path)
    }
}

struct Issue {
    number: u64,
    labels: Vec<String>,
    body: String,
    /// The milestone's title, `None` without one.
    milestone: Option<String>,
}

fn parse_issues(text: &str) -> Result<Vec<Issue>, String> {
    let what = "gh issue list";
    let v = json::parse(text).map_err(|e| format!("{what}: {e}"))?;
    let items = v
        .as_array()
        .ok_or_else(|| format!("{what}: not a JSON list"))?;
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let number = match item.get("number") {
            Some(Value::Number(n)) => n
                .parse::<u64>()
                .map_err(|_| format!("{what}: bad issue number {n:?}"))?,
            _ => return Err(format!("{what}: an issue without a number")),
        };
        let labels = item
            .get("labels")
            .and_then(Value::as_array)
            .ok_or_else(|| format!("{what}: #{number} has no labels list"))?
            .iter()
            .map(|l| {
                l.get("name")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{what}: #{number} has a label without a name"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        let body = item
            .get("body")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{what}: #{number} has no body string"))?
            .to_owned();
        let milestone = match item.get("milestone") {
            Some(Value::Null) => None,
            Some(m) => Some(
                m.get("title")
                    .and_then(Value::as_str)
                    .ok_or_else(|| format!("{what}: #{number} has a milestone without a title"))?
                    .to_owned(),
            ),
            None => return Err(format!("{what}: #{number} has no milestone field")),
        };
        out.push(Issue {
            number,
            labels,
            body,
            milestone,
        });
    }
    out.sort_by_key(|i| i.number);
    Ok(out)
}

/// `prefix` matched without ASCII case at the start of `s`.
fn has_prefix(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len())
        .is_some_and(|h| h.eq_ignore_ascii_case(prefix))
}

/// The problems of one issue, in the spec's order.
fn issue_problems(issue: &Issue, areas: &BTreeSet<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut known_origin = Vec::new();
    for (prefix, what) in [("area:", "area"), ("origin:", "origin")] {
        let labels: Vec<&str> = issue
            .labels
            .iter()
            .map(String::as_str)
            .filter(|l| has_prefix(l, prefix))
            .collect();
        match labels.len() {
            0 => out.push(format!("no {prefix} label")),
            1 => {}
            k => out.push(format!("{k} {prefix} labels")),
        }
        for l in &labels {
            let value = l.strip_prefix(prefix);
            let known = match (what, value) {
                ("area", Some(v)) => areas.contains(v),
                ("origin", Some(v)) => ORIGINS.contains(&v),
                _ => false,
            };
            if !known {
                out.push(format!("unknown {what} label {l:?}"));
            } else if what == "origin" {
                known_origin.extend(value);
            }
        }
    }
    let mut parents = Vec::new();
    for line in issue.body.lines() {
        let line = line.trim_start();
        if !has_prefix(line, "follow-up of:") {
            continue;
        }
        match follow_up_parent(line) {
            Some(n) => parents.push(n),
            None => out.push(format!("malformed Follow-up of: line {line:?}")),
        }
    }
    let is_follow_up = known_origin.contains(&"follow-up");
    if is_follow_up && parents.is_empty() {
        out.push("origin:follow-up without a Follow-up of: #N line".to_owned());
    }
    if !parents.is_empty() && !is_follow_up && known_origin.len() == 1 {
        out.push("Follow-up of: line but origin is not follow-up".to_owned());
    }
    if parents.len() > 1 {
        out.push(format!("{} Follow-up of: lines", parents.len()));
    }
    if parents.contains(&issue.number) {
        out.push("Follow-up of: itself".to_owned());
    }
    out
}

/// The current milestone: the open milestone titled `M<digits>` with the smallest number,
/// read by `next_session::milestone_number` as `cargo xtask next-session` reads it, `None`
/// when there is none. A full page of `MILESTONE_PAGE` milestones is an error: the list may be
/// cut off, so the current milestone may be missing from it.
fn current_milestone(text: &str) -> Result<Option<String>, String> {
    let what = "gh api milestones";
    let v = json::parse(text).map_err(|e| format!("{what}: {e}"))?;
    let items = v
        .as_array()
        .ok_or_else(|| format!("{what}: not a JSON list"))?;
    if items.len() >= MILESTONE_PAGE {
        return Err(format!(
            "{what}: {} open milestones, a full page (per_page={MILESTONE_PAGE}); the list may be cut off",
            items.len()
        ));
    }
    let mut best: Option<(u64, String)> = None;
    for item in items {
        let title = item
            .get("title")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("{what}: a milestone without a title"))?;
        if let Some(n) = crate::next_session::milestone_number(title)
            && best.as_ref().is_none_or(|(b, _)| n < *b)
        {
            best = Some((n, title.to_owned()));
        }
    }
    Ok(best.map(|(_, t)| t))
}

/// ADR 0027's label rules for one issue (specs/tooling/issue-lint.md), in the spec's order.
/// Label names are matched exactly, as `cargo xtask next-session` matches them.
fn ops_problems(issue: &Issue, process: &BTreeSet<String>, current: Option<&str>) -> Vec<String> {
    let has = |l: &str| issue.labels.iter().any(|x| x == l);
    let count = |p: &str| issue.labels.iter().filter(|x| x.starts_with(p)).count();
    let mut out = Vec::new();
    if has("security") && has("ops-security") {
        out.push("both security and ops-security".to_owned());
    }
    let (sev, ops_sev) = (count("sev:"), count("ops-sev:"));
    if sev > 0 && ops_sev > 0 {
        out.push("both sev: and ops-sev: labels".to_owned());
    }
    if has("ops-security") && ops_sev != 1 {
        out.push(format!("ops-security with {ops_sev} ops-sev: labels"));
    }
    if !has("ops-security") && ops_sev > 0 {
        out.push("ops-sev: label without ops-security".to_owned());
    }
    if issue.milestone.as_deref() == Some(OPS_MILESTONE) {
        let k = OPS_LABELS.iter().filter(|l| has(l)).count();
        if k != 1 {
            out.push(format!(
                "in Ops with {k} of ops-tier:1, ops-tier:2, ops-tier:3, ops-security"
            ));
        }
    }
    if has(EXIT_PATH) {
        if current.is_none() || issue.milestone.as_deref() != current {
            out.push(match current {
                Some(c) => format!("exit-path outside the current milestone {c}"),
                None => "exit-path with no current milestone".to_owned(),
            });
        }
        if issue.labels.iter().any(|l| process.contains(l)) {
            out.push("exit-path on a process-area issue".to_owned());
        }
    }
    out
}

/// `N` of an exact `Follow-up of: #N` line (trailing whitespace allowed), else `None`.
pub(crate) fn follow_up_parent(line: &str) -> Option<u64> {
    let digits = line.strip_prefix(FOLLOW_UP)?.trim_end();
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) || digits.starts_with('0') {
        return None;
    }
    digits.parse().ok()
}

// ---------------------------------------------------------------------------------------------
// ops/areas.toml: a strict TOML subset (specs/tooling/issue-lint.md)

#[derive(Default)]
struct Partial {
    line: usize,
    name: Option<String>,
    kind: Option<String>,
    paths: Option<Vec<String>>,
    lessons: Option<Vec<String>>,
}

/// The areas of `ops/areas.toml` (its `[capacity]` table is checked and left out); the unit
/// tests' shorthand for `parse_config`.
#[cfg(test)]
pub fn parse_areas(text: &str) -> Result<Vec<Area>, String> {
    parse_config(text).map(|(areas, _)| areas)
}

/// The areas and the `[capacity]` table of `ops/areas.toml`; `None` when the file has no
/// `[capacity]` table (the scheduler then fails, ADR 0027).
pub fn parse_config(text: &str) -> Result<(Vec<Area>, Option<Capacity>), String> {
    let mut partials: Vec<Partial> = Vec::new();
    // `Some(line)` once a `[capacity]` header is seen; `in_capacity` while its keys follow.
    let mut capacity_at: Option<usize> = None;
    let mut in_capacity = false;
    let mut cap: [Option<u32>; 3] = [None; 3];
    let mut lines = (1usize..).zip(text.lines());
    while let Some((n, raw)) = lines.next() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == "[[area]]" {
            in_capacity = false;
            partials.push(Partial {
                line: n,
                ..Partial::default()
            });
            continue;
        }
        let err = |m: &str| format!("line {n}: {m}");
        if line == "[capacity]" {
            if capacity_at.replace(n).is_some() {
                return Err(err("[capacity] repeated"));
            }
            in_capacity = true;
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| err("expected [[area]], [capacity], a comment or key = value"))?;
        let (key, value) = (key.trim(), value.trim());
        if in_capacity {
            let slot = match key {
                "product" => &mut cap[0],
                "ops" => &mut cap[1],
                "window" => &mut cap[2],
                _ => return Err(err(&format!("unknown [capacity] key {key:?}"))),
            };
            let v = count(value).ok_or_else(|| {
                err(&format!(
                    "{key} must be a whole number from 1 to {MAX_CAPACITY}, without leading zeros"
                ))
            })?;
            if slot.replace(v).is_some() {
                return Err(err(&format!("{key} repeated")));
            }
            continue;
        }
        let cur = partials
            .last_mut()
            .ok_or_else(|| err("a key before the first [[area]]"))?;
        match key {
            "name" | "kind" => {
                let s = string(value).ok_or_else(|| err("expected one \"string\""))?;
                let slot = if key == "name" {
                    &mut cur.name
                } else {
                    &mut cur.kind
                };
                if slot.replace(s).is_some() {
                    return Err(err(&format!("{key} repeated")));
                }
            }
            "paths" | "lessons" => {
                // An array may span lines: gather text up to its closing `]`.
                let mut acc = value.to_owned();
                while !acc.contains(']') {
                    match lines.next() {
                        Some((_, more)) => {
                            acc.push(' ');
                            acc.push_str(more.trim());
                        }
                        None => return Err(err(&format!("{key} array not closed"))),
                    }
                }
                let items = array(&acc).ok_or_else(|| err("expected [\"…\", …]"))?;
                let slot = if key == "paths" {
                    &mut cur.paths
                } else {
                    &mut cur.lessons
                };
                if slot.replace(items).is_some() {
                    return Err(err(&format!("{key} repeated")));
                }
            }
            _ => return Err(err(&format!("unknown key {key:?}"))),
        }
    }
    if partials.is_empty() {
        return Err("no [[area]]".to_owned());
    }
    let mut areas = Vec::with_capacity(partials.len());
    let mut names = BTreeSet::new();
    let mut seen_paths = BTreeSet::new();
    for p in partials {
        let at = |m: String| format!("area at line {}: {m}", p.line);
        let name = p.name.ok_or_else(|| at("no name".to_owned()))?;
        let kind = match p.kind.as_deref() {
            Some("product") => Kind::Product,
            Some("process") => Kind::Process,
            Some(k) => return Err(at(format!("kind {k:?} is not product or process"))),
            None => return Err(at("no kind".to_owned())),
        };
        let paths = p.paths.ok_or_else(|| at("no paths".to_owned()))?;
        if !valid_name(&name) {
            return Err(at(format!(
                "name {name:?} is not [a-z][a-z0-9-]* of at most {MAX_NAME} bytes"
            )));
        }
        if !names.insert(name.clone()) {
            return Err(at(format!("name {name:?} repeated")));
        }
        if paths.is_empty() {
            return Err(at("paths is empty".to_owned()));
        }
        for path in &paths {
            if !valid_path(path) {
                return Err(at(format!("path {path:?} is not a clean relative path")));
            }
            if !seen_paths.insert(path.clone()) {
                return Err(at(format!("path {path:?} listed twice")));
            }
        }
        let mut seen_lessons = BTreeSet::new();
        for l in p.lessons.iter().flatten() {
            if !valid_name(l) {
                return Err(at(format!(
                    "lessons name {l:?} is not [a-z][a-z0-9-]* of at most {MAX_NAME} bytes"
                )));
            }
            if !seen_lessons.insert(l.clone()) {
                return Err(at(format!("lessons name {l:?} listed twice")));
            }
        }
        areas.push(Area {
            name,
            kind,
            paths,
            lessons: p.lessons,
        });
    }
    for req in REQUIRED_PROCESS {
        if !areas
            .iter()
            .any(|a| a.name == req && a.kind == Kind::Process)
        {
            return Err(format!("no area {req:?} with kind = \"process\""));
        }
    }
    let capacity = match (capacity_at, cap) {
        (None, _) => None,
        (Some(_), [Some(product), Some(ops), Some(window)]) => {
            // At most 2 × MAX_CAPACITY, so no overflow.
            let share = product.saturating_add(ops);
            if window.checked_rem(share) != Some(0) {
                return Err(format!(
                    "[capacity]: window {window} is not a multiple of product + ops ({share})"
                ));
            }
            Some(Capacity {
                product,
                ops,
                window,
            })
        }
        (Some(at), _) => {
            return Err(format!(
                "[capacity] at line {at}: product, ops and window are all required"
            ));
        }
    };
    Ok((areas, capacity))
}

/// A `[capacity]` value: ASCII digits, no leading zero, from 1 to `MAX_CAPACITY`.
fn count(s: &str) -> Option<u32> {
    if s.is_empty() || s.len() > 3 || !s.bytes().all(|b| b.is_ascii_digit()) || s.starts_with('0') {
        return None;
    }
    s.parse().ok().filter(|v| (1..=MAX_CAPACITY).contains(v))
}

/// The content of `"…"`: no `\`, `"` or control characters inside.
pub(crate) fn string(s: &str) -> Option<String> {
    let inner = s.strip_prefix('"')?.strip_suffix('"')?;
    inner
        .chars()
        .all(|c| c != '\\' && c != '"' && !c.is_control())
        .then(|| inner.to_owned())
}

/// The strings of `[ "a", "b", ]` (a trailing comma allowed, nothing after `]`).
pub(crate) fn array(s: &str) -> Option<Vec<String>> {
    let inner = s.strip_prefix('[')?.strip_suffix(']')?.trim();
    let inner = inner.strip_suffix(',').unwrap_or(inner);
    if inner.trim().is_empty() {
        return Some(Vec::new());
    }
    inner.split(',').map(|item| string(item.trim())).collect()
}

fn valid_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    name.len() <= MAX_NAME
        && bytes.next().is_some_and(|b| b.is_ascii_lowercase())
        && bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn valid_path(path: &str) -> bool {
    let trimmed = path.strip_suffix('/').unwrap_or(path);
    !trimmed.is_empty()
        && !path.starts_with('/')
        && !path.contains(['\\', '*'])
        && !path.chars().any(char::is_whitespace)
        && trimmed
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(name: &str, kind: &str, paths: &str) -> String {
        format!("[[area]]\nname = \"{name}\"\nkind = \"{kind}\"\npaths = {paths}\n")
    }

    fn base() -> String {
        format!(
            "{}{}",
            area("process", "process", r#"["ops/"]"#),
            area("records", "process", r#"["ops/journal/"]"#)
        )
    }

    #[test]
    fn live_command_flags() {
        assert_eq!(
            gh_args().join(" "),
            "issue list --state open --limit 1000 --json number,labels,body,milestone"
        );
        assert_eq!(
            milestone_args().join(" "),
            "api repos/jacobdam/jpdf3/milestones?state=open&per_page=100"
        );
        assert_eq!(git_args("r").join(" "), "-C r ls-files -z");
    }

    #[test]
    fn tree_from_nul_separated_paths() {
        assert_eq!(tree_from_z("a b\0c/d\0"), Ok("a b\nc/d".to_owned()));
        assert_eq!(tree_from_z(""), Ok(String::new()));
        for bad in ["a\nops/x.md\0", "foo\r\0"] {
            assert!(tree_from_z(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn repository_areas_parse_and_name_existing_paths() {
        // The checkout's files, not `git ls-files`: the test may run without `.git`. The live
        // lint checks the tracked files.
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = fs::read_to_string(root.join(AREAS_FILE)).expect("read ops/areas.toml");
        let areas = parse_areas(&text).expect("ops/areas.toml parses");
        for a in &areas {
            for p in &a.paths {
                let full = root.join(p);
                let ok = if p.ends_with('/') {
                    fs::read_dir(&full).is_ok_and(|mut d| d.next().is_some())
                } else {
                    full.is_file()
                };
                assert!(ok, "{p} of {} names no file", a.name);
            }
            // ADR 0028 clause 4: every area has the key, and each name is a lesson file.
            let names = a.lessons.as_ref().expect("every area has a lessons key");
            for l in names {
                assert!(
                    root.join(lesson_file(l)).is_file(),
                    "lessons {l} of {}",
                    a.name
                );
            }
        }
    }

    #[test]
    fn every_crate_belongs_to_an_area() {
        // #810: `crates/jpdf-alloc/` sat in no area, so a PR changing only it had no area. Each
        // directory with a `Cargo.toml` under these parents is a crate or tool; `bindings/` is
        // walked once it exists (CONSTITUTION 3).
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = fs::read_to_string(root.join(AREAS_FILE)).expect("read ops/areas.toml");
        let areas = parse_areas(&text).expect("ops/areas.toml parses");
        let covered = |file: &str| {
            areas
                .iter()
                .flat_map(|a| &a.paths)
                .any(|p| file.starts_with(p.as_str()))
        };
        let mut n = 0_u32;
        for parent in ["crates", "tools", "bindings"] {
            let Ok(dirs) = fs::read_dir(root.join(parent)) else {
                assert_eq!(parent, "bindings", "read {parent}/");
                continue;
            };
            for d in dirs {
                let d = d.expect("directory entry");
                if !d.path().join("Cargo.toml").is_file() {
                    continue;
                }
                let name = d.file_name().into_string().expect("UTF-8 directory name");
                let file = format!("{parent}/{name}/Cargo.toml");
                assert!(
                    covered(&file),
                    "{file} belongs to no area of ops/areas.toml"
                );
                n = n.saturating_add(1);
            }
        }
        assert!(n > 0, "no crate found");
        // The nearest miss: a crate directory no path names.
        assert!(!covered("crates/jpdf-none/Cargo.toml"));
    }

    #[test]
    fn arguments() {
        let s = |v: &[&str]| v.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>();
        assert!(parse(&[]).is_ok_and(|o| o.from.is_none()));
        assert!(parse(&s(&["--from", "d"])).is_ok_and(|o| o.from == Some(PathBuf::from("d"))));
        for bad in [
            &["--json", "d"][..],
            &["--from"],
            &["d"],
            &["--from", "d", "x"],
        ] {
            assert!(parse(&s(bad)).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn errors_name_their_line() {
        let e = parse_areas("# c\n\n[[area]]\ncolor = \"red\"\n").expect_err("unknown key");
        assert!(e.starts_with("line 4: "), "{e}");
        let e = parse_areas("# c\n[[area]]\nname = \"x\"\n").expect_err("no kind");
        assert!(e.starts_with("area at line 2: "), "{e}");
    }

    #[test]
    fn base_parses() {
        let a = parse_areas(&base()).expect("base parses");
        assert_eq!(a.len(), 2);
        assert_eq!(a[1].paths, vec!["ops/journal/".to_owned()]);
    }

    #[test]
    fn multi_line_array_with_trailing_comma_and_comments() {
        let text = format!(
            "# head\n\n{}[[area]]\n# c\nkind = \"product\"\npaths = [\n  \"a/\",\n  \"b.md\",\n]\nname = \"x-1\"\n",
            base()
        );
        let a = parse_areas(&text).expect("parses");
        assert_eq!(a[2].name, "x-1");
        assert_eq!(a[2].kind, Kind::Product);
        assert_eq!(a[2].paths, vec!["a/".to_owned(), "b.md".to_owned()]);
    }

    #[test]
    fn lessons_key_parses_or_is_absent() {
        // ADR 0028 clause 4: a multi-line array like `paths`, an empty one, or no key (`None`,
        // which the lint reports, not the parser).
        let text = format!(
            "{}[[area]]\nname = \"x\"\nkind = \"product\"\nlessons = [\n  \"engine\",\n  \"judge-ci\",\n]\npaths = [\"x/\"]\n[[area]]\nname = \"y\"\nkind = \"product\"\nlessons = []\npaths = [\"y/\"]\n",
            base()
        );
        let a = parse_areas(&text).expect("parses");
        assert_eq!(a[0].lessons, None);
        assert_eq!(
            a[2].lessons,
            Some(vec!["engine".to_owned(), "judge-ci".to_owned()])
        );
        assert_eq!(a[3].lessons, Some(Vec::new()));
        assert_eq!(lesson_file("judge-ci"), "ops/lessons/judge-ci.md");
    }

    #[test]
    fn name_length_boundary() {
        let ok = "a".repeat(MAX_NAME);
        let long = "a".repeat(MAX_NAME + 1);
        assert!(parse_areas(&format!("{}{}", base(), area(&ok, "product", r#"["x/"]"#))).is_ok());
        let e = parse_areas(&format!(
            "{}{}",
            base(),
            area(&long, "product", r#"["x/"]"#)
        ))
        .expect_err("46 bytes");
        assert!(e.contains("at most 45"), "{e}");
    }

    #[test]
    fn rejected_area_files() {
        let b = base();
        let cases: Vec<(String, &str)> = vec![
            (String::new(), "no [[area]]"),
            ("name = \"x\"\n".to_owned() + &b, "before the first"),
            (b.clone() + "[area]\n", "expected [[area]]"),
            (
                b.clone() + &area("x", "product", r#"["x/"]"#) + "color = \"red\"\n",
                "unknown key",
            ),
            (
                b.clone() + &area("x", "product", r#"["x/"]"#) + "name = \"y\"\n",
                "name repeated",
            ),
            (
                b.clone() + &area("x", "product", r#"["x/"]"#) + "kind = \"product\"\n",
                "kind repeated",
            ),
            (
                b.clone() + &area("x", "product", r#"["x/"]"#) + "paths = [\"y/\"]\n",
                "paths repeated",
            ),
            (
                b.clone() + "[[area]]\nkind = \"product\"\npaths = [\"x/\"]\n",
                "no name",
            ),
            (
                b.clone() + "[[area]]\nname = \"x\"\npaths = [\"x/\"]\n",
                "no kind",
            ),
            (
                b.clone() + "[[area]]\nname = \"x\"\nkind = \"product\"\n",
                "no paths",
            ),
            (
                b.clone() + &area("x", "both", r#"["x/"]"#),
                "not product or process",
            ),
            (b.clone() + &area("x", "product", "[]"), "paths is empty"),
            (b.clone() + &area("x", "product", "[\"x/\""), "not closed"),
            (
                b.clone() + &area("x", "product", r#"["x/"] # c"#),
                "expected [\"…\"",
            ),
            (
                b.clone() + &area("x", "product", r#"["x/" "y/"]"#),
                "expected [\"…\"",
            ),
            (
                b.clone() + &area("x", "product", "[\n  # c\n  \"x/\",\n]"),
                "expected [\"…\"",
            ),
            (
                b.clone() + &area("x\ty", "product", r#"["x/"]"#),
                "expected one",
            ),
            (
                b.clone() + &area("x", "product", "[\"a\tb\"]"),
                "expected [\"…\"",
            ),
            (b.clone() + "[[area]]\nname = \"x\" # c\n", "expected one"),
            (b.clone() + "[[area]]\nname = 'x'\n", "expected one"),
            (
                b.clone() + "[[area]]\nname = \"a\\u0041\"\n",
                "expected one",
            ),
            (
                b.clone() + &area("X", "product", r#"["x/"]"#),
                "is not [a-z]",
            ),
            (
                b.clone() + &area("1x", "product", r#"["x/"]"#),
                "is not [a-z]",
            ),
            (
                b.clone() + &area("x_y", "product", r#"["x/"]"#),
                "is not [a-z]",
            ),
            (
                b.clone() + &area("", "product", r#"["x/"]"#),
                "is not [a-z]",
            ),
            (
                b.clone() + &area("process", "product", r#"["x/"]"#),
                "repeated",
            ),
            (
                b.clone() + &area("x", "product", r#"["ops/"]"#),
                "listed twice",
            ),
            (
                b.clone() + &area("x", "product", r#"["/x"]"#),
                "clean relative",
            ),
            (
                b.clone() + &area("x", "product", r#"["a/../b"]"#),
                "clean relative",
            ),
            (
                b.clone() + &area("x", "product", r#"["./a"]"#),
                "clean relative",
            ),
            (
                b.clone() + &area("x", "product", r#"["a//b"]"#),
                "clean relative",
            ),
            (
                b.clone() + &area("x", "product", r#"["a\b"]"#),
                "expected [\"…\"",
            ),
            (
                b.clone() + &area("x", "product", r#"["a b"]"#),
                "clean relative",
            ),
            (
                b.clone() + &area("x", "product", r#"["a/*"]"#),
                "clean relative",
            ),
            (
                b.clone() + &area("x", "product", r#"["/"]"#),
                "clean relative",
            ),
            (
                b.clone() + &area("x", "product", r#"[""]"#),
                "clean relative",
            ),
            (
                area("process", "process", r#"["ops/"]"#),
                "no area \"records\"",
            ),
            // The `lessons` key (ADR 0028 clause 4): once, names like area names, each once,
            // an array that closes.
            (
                b.clone() + &area("x", "product", r#"["x/"]"#) + "lessons = []\nlessons = []\n",
                "lessons repeated",
            ),
            (
                b.clone() + &area("x", "product", r#"["x/"]"#) + "lessons = [\"Engine\"]\n",
                "lessons name \"Engine\" is not",
            ),
            (
                b.clone() + &area("x", "product", r#"["x/"]"#) + "lessons = [\"a/b\"]\n",
                "lessons name \"a/b\" is not",
            ),
            (
                b.clone() + &area("x", "product", r#"["x/"]"#) + "lessons = [\"a\", \"a\"]\n",
                "lessons name \"a\" listed twice",
            ),
            (
                b.clone() + &area("x", "product", r#"["x/"]"#) + "lessons = [\"a\",\n",
                "lessons array not closed",
            ),
            (
                b.clone() + &area("x", "product", r#"["x/"]"#) + "lessons = \"a\"]\n",
                "expected [\"…\"",
            ),
            (
                area("process", "process", r#"["ops/"]"#)
                    + &area("records", "product", r#"["r/"]"#),
                "no area \"records\"",
            ),
            (
                area("records", "process", r#"["r/"]"#)
                    + &area("process", "product", r#"["ops/"]"#),
                "no area \"process\"",
            ),
            // The `[capacity]` table (ADR 0027): each key once, a whole number from 1 to 100
            // without leading zeros, all three present, the window a multiple of the share.
            (
                cap("product = 3\nops = 1\nwindow = 12\n[capacity]\n"),
                "[capacity] repeated",
            ),
            (cap("product = 3\nops = 1\n"), "all required"),
            (
                cap("product = 3\nops = 1\nwindow = 12\nwindow = 12\n"),
                "window repeated",
            ),
            (
                cap("product = 3\nops = 1\nwindow = 12\nlimit = 4\n"),
                "unknown [capacity] key",
            ),
            (cap("product = 0\nops = 1\nwindow = 12\n"), "whole number"),
            (cap("product = 03\nops = 1\nwindow = 12\n"), "whole number"),
            (cap("product = 3\nops = 1\nwindow = 101\n"), "whole number"),
            (cap("product = 3\nops = -1\nwindow = 12\n"), "whole number"),
            (
                cap("product = \"3\"\nops = 1\nwindow = 12\n"),
                "whole number",
            ),
            (cap("product = 3\nops = 1\nwindow = 13\n"), "not a multiple"),
        ];
        for (text, want) in cases {
            let e = parse_areas(&text).expect_err(&text);
            assert!(e.contains(want), "{text:?}: {e:?} lacks {want:?}");
        }
    }

    /// `base()` with a `[capacity]` table holding `keys`, then one more area (so a key after
    /// the table is read as the table's, and an `[[area]]` ends it).
    fn cap(keys: &str) -> String {
        format!(
            "{}[capacity]\n{keys}{}",
            base(),
            area("x", "product", r#"["x/"]"#)
        )
    }

    #[test]
    fn capacity_table() {
        // Read, and the areas around it unchanged.
        let (areas, c) = parse_config(&cap("product = 3\nops = 1\nwindow = 12\n")).expect("parses");
        assert_eq!(areas.len(), 3);
        assert_eq!(
            c,
            Some(Capacity {
                product: 3,
                ops: 1,
                window: 12
            })
        );
        // The near misses of the bounds: 1 and 100 are accepted, and a window equal to the share.
        let (_, c) = parse_config(&cap("product = 99\nops = 1\nwindow = 100\n")).expect("100");
        assert_eq!(c.map(|c| c.window), Some(100));
        let (_, c) = parse_config(&cap("ops = 1\nwindow = 2\nproduct = 1\n")).expect("any order");
        assert_eq!(c.map(|c| (c.product, c.ops, c.window)), Some((1, 1, 2)));
        // No table: `None`, which the scheduler refuses (specs/tooling/next-session.md).
        let (_, c) = parse_config(&base()).expect("no table");
        assert_eq!(c, None);
        // The repository's own file has one.
        let text = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../ops/areas.toml"),
        )
        .expect("ops/areas.toml");
        let (_, c) = parse_config(&text).expect("ops/areas.toml parses");
        assert_eq!(
            c,
            Some(Capacity {
                product: 3,
                ops: 1,
                window: 12
            })
        );
    }

    #[test]
    fn cover_checks() {
        let files: BTreeSet<&str> = ["a/b/c.rs", "ab.md", "z"].into_iter().collect();
        assert!(covers("a/", &files));
        assert!(covers("a/b/", &files));
        assert!(covers("ab.md", &files));
        assert!(!covers("a/b/c/", &files));
        assert!(!covers("a", &files), "a file path needs an exact file");
        assert!(!covers("ab/", &files), "ab.md is not under ab/");
        assert!(!covers("b/", &files));
    }

    #[test]
    fn follow_up_line_shapes() {
        assert_eq!(follow_up_parent("Follow-up of: #7"), Some(7));
        assert_eq!(follow_up_parent("Follow-up of: #7 \r"), Some(7));
        assert_eq!(
            follow_up_parent("Follow-up of: #18446744073709551615"),
            Some(u64::MAX)
        );
        for bad in [
            "Follow-up of: #",
            "Follow-up of: #0",
            "Follow-up of: #07",
            "Follow-up of: 7",
            "Follow-up of: #7 and #8",
            "Follow-up of: #7.",
            "Follow-up of: #+7",
            "Follow-up of:  #7",
            "follow-up of: #7",
            "Follow-up of: #18446744073709551616",
        ] {
            assert_eq!(follow_up_parent(bad), None, "{bad}");
        }
    }
}
