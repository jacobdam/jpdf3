//! `cargo xtask next-session`: the session scheduler, precedence steps 1–8, 10 and 11 (ADR 0011
//! §2, tasks 1a, 1b, 2 and 3; specs/tooling/next-session.md), with the work-mix budget of §3. It runs
//! read commands only; its one write is a live run's line in the pick log (ADR 0018 task 2,
//! [`PICK_LOG`]), which never changes the pick or the exit code.

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use jpdf_testgen::json::{self, Value};

use crate::tag::{TAG, tagged};

mod close;
mod lessons;
mod outcome;
mod parked;
mod pushes;
mod repeat;
mod routes;
mod status;

use crate::tag::OWNER;
const ISSUE_URL: &str = "https://github.com/jacobdam/jpdf3/issues/";
/// The repository's URL, before `issues/<n>` or `pull/<n>` (ADR 0027 clause 2).
const REPO_URL: &str = "https://github.com/jacobdam/jpdf3/";
const FEED_SCRIPT: &str = "ops/driver/owner-issues.sh";
const ALARM_FILE: &str = "ops/state/judge-alarm-since";
/// The pick log (ADR 0018 task 2; specs/tooling/next-session.md, Persistence): one line per
/// live run, in the main checkout (the common git directory's parent), local and git-ignored.
const PICK_LOG: &str = "ops/state/picks.tsv";
/// Most bytes of the pick's first line kept in a log line (Limits).
const MAX_LOG_PICK: usize = 512;
const SKIP_LABELS: [&str; 3] = ["owner-todo", "blocked", "deferred"];
/// The head-branch prefix of the owner's own protected changes (AUTOMATION.md §6.1, #298).
const OWNER_BRANCH: &str = "owner/";
/// The label of a PR escalated to a Design: technical session (ops/tick/review.md step 6, ops/tick/design-technical.md).
const NEEDS_DESIGN: &str = "needs-design";
/// The PR label of a design ADR PR and of a later `docs/PRODUCT.md` change (ops/tick/design-technical.md step 5,
/// ops/tick/design-product.md step 6): it merges after a 24-hour window unless the owner holds it (ADR 0011 §7).
const DESIGN_LABEL: &str = "design";
/// The 24-hour window (ADR 0011 §7), in seconds.
const DESIGN_WINDOW: i64 = 86_400;
/// The most due design PRs one `worker design-window` brief lists (#896, as the owner feed's
/// `FEED_ITEMS`); the rest wait for the next pick.
const WINDOW_ITEMS: usize = 25;
/// The timeline event of a draft PR marked ready.
const READY_EVENT: &str = "ready_for_review";
/// How a review triage comment starts (ops/tick/review.md step 4). An `ai-review` success whose
/// `targetUrl` names such a comment on the same PR starts the design window at that comment's
/// time, so a success re-posted after a record-only update keeps the window (#373).
const TRIAGE_HEAD: &str = "🤖 jpdf-agent **AI review triage";
/// The owner's command that ends a design PR's 24-hour window early (#372, ADR 0011 §7). The
/// owner-commands workflow ignores it (it acts on `/hold` and `/release` only).
const APPROVE: &str = "/approve";
/// The session type files (ADR 0028 clause 3): each pick's `Load:` list names the one for the
/// session it starts; the core, ops/TICK.md, is the prompt and is never listed.
const WORKER_FILE: &str = "ops/tick/worker.md";
const TECH: &str = "ops/tick/design-technical.md";
const PRODUCT_FILE: &str = "ops/tick/design-product.md";
const PLANNER_FILE: &str = "ops/tick/planner.md";
const AUDIT_FILE: &str = "ops/tick/audit.md";
const RETRO_FILE: &str = "ops/tick/retro.md";
const FEED: &str = "ops/tick/owner-feed.md";
/// Read late through `Next:` lines, but listed for a pick that loads only one step of a file.
const RECORD_FILE: &str = "ops/tick/record.md";
/// The design window's step: the Planner files and closes a design ADR's tasks by it, and a
/// later `docs/PRODUCT.md` change follows it (ADR 0028 clause 2's duty cases).
fn window_step() -> String {
    format!("{TECH} step 5")
}
/// What a Design: technical session loads before the principles, after the PR or issue
/// (ops/tick/design-technical.md step 2).
const DESIGN_LOAD: [&str; 2] = [TECH, "specs/tooling/design-technical.md"];
/// What it loads after the principles.
const DESIGN_LOAD_ADRS: [&str; 3] = [
    "ops/adr/_TEMPLATE-design.md",
    "ops/adr/0010-review-rounds-converge.md",
    "ops/adr/0011-session-types-and-scheduler.md §5",
];
/// The product's principles (ADR 0029 clause 2).
const PRODUCT_PRINCIPLES: &str = "docs/PRINCIPLES.md";
/// The process's principles (ADR 0029 clause 2).
const PROCESS_PRINCIPLES: &str = "ops/PRINCIPLES.md";

/// A Design: technical session's `Load:` lines after the PR or issue (ADR 0029 clause 4): the
/// principles of its issue's area kind, or both files when that kind is unknown (no linked
/// issue, or not exactly one listed `area:` label).
fn design_load(side: Option<Side>) -> Vec<String> {
    let principles: &[&str] = match side {
        Some(Side::Product) => &[PRODUCT_PRINCIPLES],
        Some(Side::Ops) => &[PROCESS_PRINCIPLES],
        None => &[PRODUCT_PRINCIPLES, PROCESS_PRINCIPLES],
    };
    DESIGN_LOAD
        .iter()
        .chain(principles)
        .chain(&DESIGN_LOAD_ADRS)
        .map(|l| (*l).to_owned())
        .collect()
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
        _ => Err("it takes only --from DIR".to_owned()),
    }
}

/// What a `cargo xtask next-session` command runs: the scheduler, or (`--outcome noop`, #711)
/// only the pick log's outcome line (specs/tooling/next-session.md, Persistence).
pub enum Mode {
    Pick(Options),
    Outcome,
}

/// `next-session`'s arguments: [`parse`]'s, or exactly `--outcome noop`. `status` takes
/// [`parse`]'s only.
pub fn parse_mode(args: &[String]) -> Result<Mode, String> {
    match args {
        [flag, word] if flag == "--outcome" && word == outcome::NOOP => Ok(Mode::Outcome),
        [flag, ..] if flag == "--outcome" => Err("--outcome takes only noop".to_owned()),
        _ => parse(args)
            .map(Mode::Pick)
            .map_err(|e| format!("{e} or --outcome noop")),
    }
}

/// Exit 2 (`Unknown`: a command failed, the session does no work) or exit 1 (`Broken`).
pub enum Error {
    Unknown(String),
    Broken(String),
}

/// The raw inputs, one text per file name of the spec.
struct Inputs {
    feed: String,
    floor: String,
    owner_open: String,
    owner_closed: String,
    prs: String,
    issues: String,
    runs: String,
    /// `nightly-jobs.json`: the jobs of step 2's newest run when it is a nightly that failed
    /// (#638); `None` when it isn't one, or (`--from`) when the file is missing.
    nightly_jobs: Option<String>,
    worktrees: String,
    /// The judge-alarm file's text, if the file exists.
    alarm: Option<String>,
    now: String,
    main_log: String,
    tags: String,
    milestones: String,
    blocked: String,
    /// `<path>\t<line>` for each `- Session: ` line of the journal files of the last 7 UTC days
    /// (steps 8 and 11).
    records: String,
    /// The comments of each open PR (`number`, `comments`), for the owner's `/hold` (step 3).
    holds: String,
    /// The `ready_for_review` events of each open agent PR labeled `design` (`number`,
    /// `events`), for its 24-hour window (step 3, #314).
    design_ready: String,
    /// `ops/QUEUE.md` on origin/main, if it is there and readable (step 8).
    queue: Option<String>,
    /// Every issue, open or closed (`number`, `milestone`, `closedAt`, `labels`): the work
    /// records' sides and the work mix (ADR 0027 clauses 2 and 8), the close stages (#526).
    all_issues: String,
    /// `ops/areas.toml` in the current directory: each `area:` label's kind and the
    /// `[capacity]` table (ADR 0027).
    areas: String,
    /// `parked.json`: the trimmed timelines of step 1's park candidates (#679, `parked`).
    parked: String,
    /// `picks.tsv`: the newest part of the pick log, for step 1's repeat-pick alarm (#680,
    /// `repeat`); `None` when there is none (or, live, when it can't be read).
    picks: Option<String>,
    /// `owner-work.json`: the open issues labeled `owner-work` (`number`, `author`, `body`,
    /// `labels`), for step 1's routes (ADR 0020, #685, `routes`).
    owner_work: String,
}

/// Paths of the interim product-merge rule (ADR 0011 §3): code that ships or is graded.
const PRODUCT_PATHS: [&str; 6] = [
    "crates/",
    "bindings/",
    "apps/",
    "fuzz/",
    "tools/jpdf-cli/",
    "tools/fsio/",
];
/// Labels step 10 skips besides `SKIP_LABELS`. Since #275, `design` is defensive only: a
/// `design` and `ready` issue step 10 could take (no skip label, not in flight) is step 6's first.
const NOT_READY_LABELS: [&str; 4] = ["in-progress", "design", "design-pending", PRODUCT_LABEL];
/// The label of a Design: product session's issues (step 8, ops/tick/design-product.md).
const PRODUCT_LABEL: &str = "design-product";
/// What a Design: product session writes first (ADR 0011 §1: its v1 trigger).
const PRODUCT_DOC: &str = "docs/PRODUCT.md";
const WEEK: i64 = 7 * 86_400;
const AUDIT_MERGES: usize = 10;
const BLOCKED_INCIDENT: usize = 3;
const JOURNAL: &str = "ops/journal/";
const SESSION_LINE: &str = "- Session: ";
const QUEUE: &str = "ops/QUEUE.md";
const MILESTONE_LINE: &str = "Milestone: ";
/// Days of journal directories read for records: today and the 6 days before it (step 8's
/// "7 days since the last plan").
const RECORD_DAYS: i64 = 7;
/// The work-mix window: the newest 20 work records (ADR 0011 §3 as ADR 0027 clause 8 reads it).
const MIX_WINDOW: usize = 20;
/// The work-mix budget: at least 70% of the window on milestone work.
const MIX_PERCENT: usize = 70;
const AREAS: &str = "ops/areas.toml";
/// The milestone of process work (ADR 0012 §2); step 10's Ops queue (ADR 0027).
const OPS_MILESTONE: &str = "Ops";
/// The Planner's label for the current milestone's exit path (ADR 0027 clause 3).
const EXIT_PATH: &str = "exit-path";
/// The labels of an open `Ops` issue, exactly one each (ADR 0027 clause 4).
const OPS_LABELS: [&str; 4] = ["ops-tier:1", "ops-tier:2", "ops-tier:3", "ops-security"];
const ADR_CAPACITY: &str = "ops/adr/0027-product-and-ops-capacity-split.md";

/// The value of the script's `FLOOR="…"` line.
fn floor_of(script: &str) -> Option<&str> {
    script.lines().find_map(|l| {
        l.strip_prefix("FLOOR=\"")
            .and_then(|r| r.split_once('"'))
            .map(|(v, _)| v)
    })
}

fn read(dir: &Path, name: &str) -> Result<String, Error> {
    let p = dir.join(name);
    fs::read_to_string(&p).map_err(|e| Error::Broken(format!("read {}: {e}", p.display())))
}

/// The file's text, or `None` when it doesn't exist.
fn optional(p: &Path) -> Result<Option<String>, Error> {
    match fs::read_to_string(p) {
        Ok(t) => Ok(Some(t)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(Error::Broken(format!("read {}: {e}", p.display()))),
    }
}

/// Live `blocked.json`: each issue labeled `blocked` and updated since `since` (a day), with
/// its events (one page of 100), as `[{"number":N,"events":[…]}]`.
fn blocked_live(since: &str) -> Result<String, Error> {
    let list = gh(&format!(
        "issue list --label blocked --state all --search updated:>={since} --limit 100 --json number"
    ))?;
    let v = parse_list(&list, "gh issue list --label blocked").map_err(Error::Broken)?;
    let mut parts = Vec::new();
    for i in list_of(&v) {
        let n = number(i, "number", "gh issue list --label blocked").map_err(Error::Broken)?;
        let events = gh(&format!(
            "api repos/jacobdam/jpdf3/issues/{n}/events?per_page=100"
        ))?;
        parts.push(format!("{{\"number\":{n},\"events\":{events}}}"));
    }
    Ok(format!("[{}]", parts.join(",")))
}

/// Live `design-ready.json`: for each open agent PR labeled `design` in `prs`, the
/// `ready_for_review` events of its timeline (every page), as `[{"number":N,"events":[…]}]`.
/// Only `created_at` is kept, checked to be GitHub's fixed form, so the text is plain JSON.
fn design_ready_live(prs: &str) -> Result<String, Error> {
    let what = "gh api …/timeline";
    let mut parts = Vec::new();
    // Read once, and only when a design PR is open (no command runs otherwise).
    let mut pending: Option<std::collections::BTreeSet<String>> = None;
    for p in parse_prs(prs).map_err(Error::Broken)? {
        if !p.design_label() {
            continue;
        }
        let n = p.number;
        let pages = gh(&format!(
            "api --paginate --slurp repos/jacobdam/jpdf3/issues/{n}/timeline?per_page=100"
        ))?;
        let v = parse_list(&pages, what).map_err(Error::Broken)?;
        let mut events = Vec::new();
        for page in list_of(&v) {
            for e in list(page, what).map_err(Error::Broken)? {
                if e.get("event").and_then(Value::as_str) != Some(READY_EVENT) {
                    continue;
                }
                let at = text(e, "created_at", what).map_err(Error::Broken)?;
                if !valid_floor(at) {
                    return Err(Error::Broken(format!(
                        "{what}: created_at {at:?} is not YYYY-MM-DDTHH:MM:SSZ"
                    )));
                }
                events.push(format!(
                    r#"{{"event":"{READY_EVENT}","created_at":"{at}"}}"#
                ));
            }
        }
        // #631: the pushes since the branch was created, for step 3's triage binding.
        let on_main = match &pending {
            Some(set) => set,
            None => pending.insert(pushes::pending_on_main()?),
        };
        let member = pushes::live_member(&p.branch, p.head.as_deref(), on_main)?;
        parts.push(format!(
            r#"{{"number":{n},"events":[{}]{member}}}"#,
            events.join(",")
        ));
    }
    Ok(format!("[{}]", parts.join(",")))
}

/// Live `records.txt`: the `- Session: ` lines of the journal files dated `day` and the
/// `RECORD_DAYS - 1` days before it, on origin/main and on the head branch of each open agent
/// PR, as `<path>\t<line>`. The refs come from the last `git fetch` (TICK §1); a branch that
/// isn't fetched is exit 2.
fn records_live(prs: &str, day: i64) -> Result<String, Error> {
    let mut refs = vec!["refs/remotes/origin/main".to_owned()];
    for p in parse_prs(prs).map_err(Error::Broken)? {
        if p.open {
            // `refs/…` never reads as an option, and a ref name holds no `:` (git check-ref-format).
            refs.push(format!("refs/remotes/origin/{}", p.branch));
        }
    }
    let dirs =
        record_dirs(day).ok_or_else(|| Error::Broken("system clock out of range".to_owned()))?;
    let mut seen = std::collections::BTreeSet::new();
    let mut out = String::new();
    for r in &refs {
        // `--full-tree`: the path is from the repository root whatever the current directory
        // (R1.3). `core.quotePath`: any unusual byte in a name is C-quoted, so the listing is
        // ASCII and such a name is skipped below.
        let mut args = vec![
            "-c",
            "core.quotePath=true",
            "ls-tree",
            "-r",
            "--full-tree",
            r.as_str(),
            "--",
        ];
        args.extend(dirs.iter().map(String::as_str));
        let tree = cmd("git", &args).map_err(|e| match e {
            Error::Unknown(m) => Error::Unknown(format!("{m} (is {r} fetched? run git fetch)")),
            b @ Error::Broken(_) => b,
        })?;
        session_lines(&tree, &dirs, &mut seen, &mut out, |oid| {
            cmd("git", &["cat-file", "blob", oid]).ok()
        });
    }
    Ok(out)
}

/// The journal directories `records.txt` reads: `day` and the `RECORD_DAYS - 1` days before
/// it, oldest first, as `ops/journal/YYYY-MM-DD/`. `None` when `day` is too small.
fn record_dirs(day: i64) -> Option<Vec<String>> {
    let first = day.checked_sub(RECORD_DAYS - 1)?;
    Some(
        (first..=day)
            .map(|d| format!("{JOURNAL}{}/", crate::metrics::fmt_day(d)))
            .collect(),
    )
}

/// Appends `<path>\t<line>` to `out` for each `- Session: ` line of each journal file in a
/// `git ls-tree -r` listing (`<mode> blob <oid>\t<path>` lines) whose path is `<dir><name>.md`
/// for one of `dirs`
/// (`<name>` plain: no `/`, not C-quoted) and whose (oid, path) is not in `seen`. A blob that
/// `read` can't return (not UTF-8, over the output cap, a git error) is skipped: a missed record
/// costs one more Planner run that day, never a stopped scheduler (R1.1).
fn session_lines(
    tree: &str,
    dirs: &[String],
    seen: &mut std::collections::BTreeSet<(String, String)>,
    out: &mut String,
    mut read: impl FnMut(&str) -> Option<String>,
) {
    for line in tree.lines() {
        let Some((meta, path)) = line.split_once('\t') else {
            continue;
        };
        let Some(oid) = meta.strip_prefix("100644 blob ") else {
            continue;
        };
        let plain = dirs.iter().any(|dir| {
            path.strip_prefix(dir.as_str())
                .and_then(|n| n.strip_suffix(".md"))
                .is_some_and(|n| !n.is_empty() && !n.contains('/'))
        });
        if !plain || path.starts_with('"') || !seen.insert((oid.to_owned(), path.to_owned())) {
            continue;
        }
        let Some(text) = read(oid) else {
            continue;
        };
        for l in text.lines().filter(|l| l.starts_with(SESSION_LINE)) {
            let _ = writeln!(out, "{path}\t{l}");
        }
    }
}

/// Live `ops/QUEUE.md` on origin/main: `None` when the tree has no regular file at that path,
/// or its blob can't be read as text (the Planner rewrites it; a stopped scheduler would stop
/// the loop). A failed `ls-tree` is exit 2, as for `records.txt`.
fn queue_live() -> Result<Option<String>, Error> {
    let tree = cmd(
        "git",
        &[
            "ls-tree",
            "--full-tree",
            "refs/remotes/origin/main",
            "--",
            QUEUE,
        ],
    )?;
    Ok(queue_blob(&tree).and_then(|oid| cmd("git", &["cat-file", "blob", oid]).ok()))
}

/// The blob id of `ops/QUEUE.md` in a `git ls-tree` listing, if it is a regular file there.
fn queue_blob(tree: &str) -> Option<&str> {
    tree.lines().find_map(|l| {
        let (meta, path) = l.split_once('\t')?;
        (path == QUEUE).then_some(())?;
        meta.strip_prefix("100644 blob ")
    })
}

fn list_of(v: &Value) -> &[Value] {
    v.as_array().unwrap_or_default()
}

fn cmd(program: &str, args: &[&str]) -> Result<String, Error> {
    crate::macos::capture(program, args, None)
        .map(|(out, _)| out)
        .map_err(Error::Unknown)
}

fn gh(args: &str) -> Result<String, Error> {
    // The arguments hold no spaces, so split_whitespace is exact.
    cmd("gh", &args.split_whitespace().collect::<Vec<_>>())
}

fn load(root: &Path, from: Option<&Path>) -> Result<Inputs, Error> {
    if let Some(dir) = from {
        return Ok(Inputs {
            feed: read(dir, "feed.jsonl")?,
            floor: read(dir, "floor.txt")?.trim().to_owned(),
            owner_open: read(dir, "owner-open.json")?,
            owner_closed: read(dir, "owner-closed.json")?,
            prs: read(dir, "prs.json")?,
            issues: read(dir, "issues.json")?,
            runs: read(dir, "runs.json")?,
            nightly_jobs: optional(&dir.join("nightly-jobs.json"))?,
            worktrees: read(dir, "worktrees.txt")?,
            alarm: optional(&dir.join("judge-alarm-since"))?,
            now: read(dir, "now.txt")?.trim().to_owned(),
            main_log: read(dir, "main-log.txt")?,
            tags: read(dir, "tags.txt")?,
            milestones: read(dir, "milestones.json")?,
            blocked: read(dir, "blocked.json")?,
            records: read(dir, "records.txt")?,
            holds: read(dir, "holds.json")?,
            design_ready: read(dir, "design-ready.json")?,
            queue: optional(&dir.join("queue.md"))?,
            all_issues: read(dir, "all-issues.json")?,
            areas: read(dir, "areas.toml")?,
            parked: read(dir, "parked.json")?,
            picks: optional(&dir.join("picks.tsv"))?,
            owner_work: read(dir, "owner-work.json")?,
        });
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| Error::Broken(format!("system clock: {e}")))?
        .as_secs();
    let week_ago = crate::metrics::fmt_day(
        i64::try_from(now / 86_400)
            .ok()
            .and_then(|d| d.checked_sub(7))
            .ok_or_else(|| Error::Broken("system clock out of range".to_owned()))?,
    );
    let script = root.join(FEED_SCRIPT);
    let feed = cmd(&script.to_string_lossy(), &[])?;
    let text = read(root, FEED_SCRIPT)?;
    let floor = floor_of(&text)
        .ok_or_else(|| Error::Broken(format!("no FLOOR=\"…\" line in {FEED_SCRIPT}")))?
        .to_owned();
    let today = crate::metrics::today().map_err(Error::Broken)?;
    let since = crate::metrics::fmt_day(
        today
            .checked_sub(14)
            .ok_or_else(|| Error::Broken("system clock out of range".to_owned()))?,
    );
    let prs = gh(
        "pr list --author @me --state all --limit 200 --json number,state,isDraft,autoMergeRequest,createdAt,body,headRefName,headRefOid,labels,statusCheckRollup,mergeable,title",
    )?;
    let issues = gh(
        "issue list --state open --limit 1000 --json number,title,labels,body,milestone,createdAt",
    )?;
    let parked = parked::live(&feed, &prs, &issues)?;
    // The same day as `now.txt`, so a run at midnight reads the day step 11 compares with.
    let day = i64::try_from(now / 86_400)
        .map_err(|_| Error::Broken("system clock out of range".to_owned()))?;
    let records = records_live(&prs, day)?;
    let design_ready = design_ready_live(&prs)?;
    let runs = gh(
        "run list --workflow ci.yml --branch main --limit 20 --json databaseId,status,conclusion,event,updatedAt",
    )?;
    // Step 2 reads a failed nightly's jobs (#638); a broken `runs.json` fails later, in `choose`.
    let nightly_jobs = nightly_jobs_live(&runs, &mut |a: &str| gh(a))?;
    Ok(Inputs {
        feed,
        floor,
        owner_open: gh(&format!(
            "issue list --state open --author {OWNER} --limit 1000 --json number,labels,comments"
        ))?,
        owner_closed: gh(&format!(
            "issue list --state closed --author {OWNER} --search closed:>={since} --limit 1000 --json number,body,labels,comments"
        ))?,
        prs,
        issues,
        runs,
        nightly_jobs,
        worktrees: cmd("git", &["worktree", "list", "--porcelain"])?,
        alarm: optional(&root.join(ALARM_FILE))?,
        now: now.to_string(),
        main_log: cmd(
            "git",
            &[
                "log",
                "--first-parent",
                "--no-renames",
                "--name-status",
                "--format=commit %H %ct %s",
                "origin/main",
            ],
        )?,
        tags: cmd(
            "git",
            &[
                "for-each-ref",
                "--format=%(refname:short) %(creatordate:unix)",
                "refs/tags",
            ],
        )?,
        milestones: gh("api repos/jacobdam/jpdf3/milestones?state=open&per_page=100")?,
        blocked: blocked_live(&week_ago)?,
        records,
        holds: gh("pr list --author @me --state open --limit 200 --json number,comments")?,
        design_ready,
        queue: queue_live()?,
        all_issues: gh(
            "issue list --state all --limit 1000 --json number,milestone,closedAt,labels",
        )?,
        areas: read(root, AREAS)?,
        parked,
        picks: picks_live(root),
        owner_work: gh(&format!(
            "issue list --state open --label {} --limit 1000 --json number,author,body,labels",
            routes::ROUTE_LABEL
        ))?,
    })
}

/// Live input 24: the last [`repeat::LOG_TAIL`] bytes of the main checkout's pick log, from
/// the first line that starts inside them (a whole file when it is smaller). Best-effort, like
/// the log itself: a missing file is no history, and a failure to read it a stderr warning
/// and no history, never exit 1 or 2. Bytes that aren't UTF-8 become U+FFFD, which matches no
/// line's item (`repeat::entry`).
fn picks_live(root: &Path) -> Option<String> {
    picks_tail(root).unwrap_or_else(|e| {
        eprintln!("xtask: next-session: warning: pick log not read: {e}");
        None
    })
}

/// [`picks_live`]'s read, its failure the warning's reason. The read starts one byte before
/// the tail, so a line that starts at the tail's first byte is kept whole (PR #682 R1.5).
fn picks_tail(root: &Path) -> Result<Option<String>, String> {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let path = main_checkout(root)?.join(PICK_LOG);
    let mut f = match fs::File::open(&path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(format!("open {}: {e}", path.display())),
    };
    let len = f
        .metadata()
        .map_err(|e| format!("stat {}: {e}", path.display()))?
        .len();
    // One byte before the tail (none for a file that fits): the byte that says whether the
    // tail's first byte starts a line.
    let start = len.saturating_sub(repeat::LOG_TAIL.saturating_add(1));
    let mut bytes = Vec::new();
    f.seek(SeekFrom::Start(start))
        .and_then(|_| {
            f.take(repeat::LOG_TAIL.saturating_add(1))
                .read_to_end(&mut bytes)
        })
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    if len > repeat::LOG_TAIL {
        let cut = bytes
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |i| i.saturating_add(1));
        bytes.drain(..cut);
    }
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}

/// Runs the scheduler; returns the pick and brief (stdout). A live run (no `--from`) appends
/// its outcome to the pick log first, whatever it is (ADR 0018 task 2).
pub fn run(root: &Path, opts: &Options) -> Result<String, Error> {
    let out = load(root, opts.from.as_deref()).and_then(|inp| decide(&inp).map_err(Error::Broken));
    finish(root, opts.from.is_none(), out)
}

/// The end of `run`: a live run logs its outcome, any outcome, then the brief is returned.
fn finish(root: &Path, live: bool, out: Result<Decision, Error>) -> Result<String, Error> {
    if live {
        log_pick(root, &out);
    }
    out.map(|d| d.brief)
}

/// `cargo xtask status` (specs/tooling/status.md): the generated status, from the same inputs.
pub fn status(root: &Path, opts: &Options) -> Result<String, Error> {
    let inp = load(root, opts.from.as_deref())?;
    status::render(&inp).map_err(Error::Broken)
}

// ---------------------------------------------------------------------------------------------
// Parsing

fn field<'a>(v: &'a Value, key: &str, what: &str) -> Result<&'a Value, String> {
    v.get(key)
        .ok_or_else(|| format!("{what}: missing field {key:?}"))
}

fn text<'a>(v: &'a Value, key: &str, what: &str) -> Result<&'a str, String> {
    field(v, key, what)?
        .as_str()
        .ok_or_else(|| format!("{what}: field {key:?} is not a string"))
}

fn number(v: &Value, key: &str, what: &str) -> Result<u64, String> {
    match field(v, key, what)? {
        Value::Number(n) if !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit()) => n
            .parse()
            .map_err(|_| format!("{what}: field {key:?} out of range")),
        _ => Err(format!("{what}: field {key:?} is not a whole number")),
    }
}

fn list<'a>(v: &'a Value, what: &str) -> Result<&'a [Value], String> {
    v.as_array()
        .ok_or_else(|| format!("{what}: not a JSON array"))
}

fn parse_list(text: &str, what: &str) -> Result<Value, String> {
    let v = json::parse(text).map_err(|e| format!("{what}: {e}"))?;
    list(&v, what)?;
    Ok(v)
}

fn labels(v: &Value, what: &str) -> Result<Vec<String>, String> {
    list(field(v, "labels", what)?, what)?
        .iter()
        .map(|l| text(l, "name", what).map(str::to_owned))
        .collect()
}

/// Bodies of the comments the owner account wrote (a null author is not the owner).
fn owner_replies(v: &Value, what: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for c in list(field(v, "comments", what)?, what)? {
        let body = text(c, "body", what)?;
        let login = match field(c, "author", what)? {
            Value::Null => None,
            a => Some(text(a, "login", what)?),
        };
        if login == Some(OWNER) {
            out.push(body.to_owned());
        }
    }
    Ok(out)
}

fn has_label(labels: &[String], name: &str) -> bool {
    labels.iter().any(|l| l == name)
}

/// A nightly finding for step 5 (rule e, #638): labeled `bug` or `perf`, with a tagged body
/// holding a line that starts with the nightly's signature prefix (specs/tooling/nightly.md
/// item 16), and not labeled `security` (rule d's, or M10's release gate for `sev:medium` and
/// `sev:low`, ADR 0009). A `crash` one is step 4's first.
fn nightly_finding(i: &Issue) -> bool {
    (has_label(&i.labels, "bug") || has_label(&i.labels, "perf"))
        && !has_label(&i.labels, "security")
        && tagged(&i.body)
        && i.body
            .lines()
            .any(|l| l.starts_with(crate::nightly::SIGNATURE))
}

fn skipped(labels: &[String]) -> bool {
    SKIP_LABELS.iter().any(|s| has_label(labels, s))
}

/// The linked issue's labels stop an open design PR that isn't a draft: `blocked` or `deferred`
/// do (a session or the owner parked the work), `owner-todo` doesn't, since the issue carries it
/// while the PR's 24-hour window runs (ops/tick/design-technical.md step 5). Shared by step 3's failing-PR term (so a
/// design PR that conflicts in its window is picked, #372) and its window term (PR #333 R1.3).
fn window_parked(labels: &[String]) -> bool {
    has_label(labels, "blocked") || has_label(labels, "deferred")
}

/// `body` names `url` exactly: at a match, the next character isn't a digit (so a link to
/// `…-1234` never counts for `…-123`).
fn names_url(body: &str, url: &str) -> bool {
    body.match_indices(url).any(|(i, _)| {
        !body
            .get(i.saturating_add(url.len())..)
            .and_then(|r| r.chars().next())
            .is_some_and(|c| c.is_ascii_digit())
    })
}

/// An owner reply `<TAG> done: <url>` with the URL followed by whitespace or the end.
fn done_reply(replies: &[String], url: &str) -> bool {
    reply(replies, "done:", url)
}

/// An owner reply `<TAG> <word> <url>` with the URL followed by whitespace or the end.
fn reply(replies: &[String], word: &str, url: &str) -> bool {
    let prefix = format!("{TAG} {word} {url}");
    replies.iter().any(|b| {
        b.strip_prefix(&prefix)
            .is_some_and(|r| r.chars().next().is_none_or(char::is_whitespace))
    })
}

/// The numbers of every `Closes #N` of a PR body, in order.
/// `Closes #` without digits after it (a quoted `Closes #<issue>`) is skipped.
fn linked_issues(body: &str) -> impl Iterator<Item = u64> + '_ {
    body.split("Closes #").skip(1).filter_map(|rest| {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        digits.parse().ok()
    })
}

/// The number in the first `Closes #N` of a PR body (*Linked issue*): the issue a work record,
/// a brief and a PR's skip labels read.
fn linked_issue(body: &str) -> Option<u64> {
    linked_issues(body).next()
}

/// Whether a PR body links issue `n` on any of its `Closes #N` lines (#906): the in-flight and
/// route tests, so an issue a PR's later line closes is not picked again while it is open.
fn links(body: &str, n: u64) -> bool {
    linked_issues(body).any(|m| m == n)
}

struct Pr {
    number: u64,
    open: bool,
    body: String,
    /// `title`; a PR without the field (a `--from` fixture written before it) reads as "".
    title: String,
    branch: String,
    /// `headRefOid`, the head GitHub has now; `None` when the field is absent (#631 R1.4).
    head: Option<String>,
    labels: Vec<String>,
    failing: bool,
    /// `isDraft`.
    draft: bool,
    /// `autoMergeRequest` is not null: auto-merge is on.
    auto_merge: bool,
    /// `createdAt`, GitHub's `YYYY-MM-DDTHH:MM:SSZ`.
    created: String,
    /// The newest `ai-review` status context in state `SUCCESS` on the head (read for an open
    /// PR labeled `design` only).
    review: Option<Review>,
    /// Open and on the owner's `/hold` (`held_prs`), set by `choose` and `status::render`.
    held: bool,
    /// Open and `mergeable` is `CONFLICTING` (part of `failing`).
    conflict: bool,
    /// Open and its rollup has a failing check or no `ai-review` success (part of `failing`).
    rollup_bad: bool,
    /// FNV-1a 64 of the whole `prs.json` object as parsed (its state, draft, auto-merge,
    /// mergeability, labels, body and check rollup): changes when a session works the PR
    /// (step 1's repeat-pick alarm, #680).
    digest: u64,
}

impl Pr {
    /// The owner's own change: its head branch starts with `owner/` (AUTOMATION.md §6.1). The
    /// owner signs its commits, posts its `ai-review` and merges it; a session can't push to it
    /// (#298).
    fn owner_branch(&self) -> bool {
        self.branch.starts_with(OWNER_BRANCH)
    }

    /// Open, and not a session's to move: held (#295) or the owner's own change (#298).
    fn parked(&self) -> bool {
        self.open && (self.held || self.owner_branch())
    }

    /// Open and labeled `needs-design`: escalated to a design session (ops/tick/review.md step 6).
    /// It is a draft with `ai-review` failure on purpose, so it reads as failing; step 6 picks
    /// it, never step 3, and step 1 counts its issue in flight (#275).
    fn needs_design(&self) -> bool {
        self.open && has_label(&self.labels, NEEDS_DESIGN)
    }

    /// Open and labeled `design` (exact): a PR whose merge waits out the owner's 24-hour
    /// window (ADR 0011 §7, #314).
    fn design_label(&self) -> bool {
        self.open && has_label(&self.labels, DESIGN_LABEL)
    }
}

/// An `ai-review` success on a PR's head: when the status was posted, and the comment it
/// links (`targetUrl`, `None` when null or absent).
#[derive(Clone)]
struct Review {
    started: String,
    target: Option<String>,
}

/// The newest `ai-review` status context in state `SUCCESS` (#314), by `startedAt`.
fn review_time(rollup: &Value, what: &str) -> Result<Option<Review>, String> {
    let entries = match rollup {
        Value::Null => &[][..],
        v => list(v, what)?,
    };
    let mut newest: Option<(&str, Option<&str>)> = None;
    for e in entries {
        if e.get("__typename").and_then(Value::as_str) != Some("StatusContext")
            || text(e, "context", what)? != "ai-review"
            || text(e, "state", what)? != "SUCCESS"
        {
            continue;
        }
        let at = text(e, "startedAt", what)?;
        if !valid_floor(at) {
            return Err(format!(
                "{what}: startedAt {at:?} is not YYYY-MM-DDTHH:MM:SSZ"
            ));
        }
        let target = match e.get("targetUrl") {
            None | Some(Value::Null) => None,
            Some(Value::String(u)) => Some(u.as_str()),
            Some(_) => {
                return Err(format!(
                    "{what}: field \"targetUrl\" is not a string or null"
                ));
            }
        };
        if newest.is_none_or(|(t, _)| at > t) {
            newest = Some((at, target));
        }
    }
    Ok(newest.map(|(at, target)| Review {
        started: at.to_owned(),
        target: target.map(str::to_owned),
    }))
}

fn failing(rollup: &Value, what: &str) -> Result<bool, String> {
    let entries = match rollup {
        Value::Null => &[][..],
        v => list(v, what)?,
    };
    let mut reviewed = false;
    let mut bad = false;
    for e in entries {
        match e.get("__typename").and_then(Value::as_str) {
            Some("CheckRun") => {
                let c = e.get("conclusion").and_then(Value::as_str).unwrap_or("");
                bad |= matches!(
                    c,
                    "FAILURE" | "TIMED_OUT" | "STARTUP_FAILURE" | "ACTION_REQUIRED" | "CANCELLED"
                );
            }
            Some("StatusContext") => {
                let state = text(e, "state", what)?;
                bad |= matches!(state, "FAILURE" | "ERROR");
                reviewed |= text(e, "context", what)? == "ai-review" && state == "SUCCESS";
            }
            _ => {}
        }
    }
    Ok(bad || !reviewed)
}

/// `mergeable` is `CONFLICTING`: auto-merge can never land the PR (#270). `UNKNOWN` (GitHub
/// computes it lazily) and `MERGEABLE` don't count; any other value is a parse error.
fn conflicting(p: &Value, what: &str) -> Result<bool, String> {
    match text(p, "mergeable", what)? {
        "CONFLICTING" => Ok(true),
        "MERGEABLE" | "UNKNOWN" => Ok(false),
        other => Err(format!("{what}: unexpected mergeable {other:?}")),
    }
}

fn parse_prs(text_: &str) -> Result<Vec<Pr>, String> {
    let what = "prs.json";
    let v = parse_list(text_, what)?;
    let mut out = Vec::new();
    for p in list(&v, what)? {
        let open = text(p, "state", what)? == "OPEN";
        let body = text(p, "body", what)?;
        // Parsed for every PR (not only open ones), so a renamed field always fails.
        let conflict = conflicting(p, what)?;
        // Read before combining with `conflict`, so a conflicting PR's rollup is checked too.
        let rollup_bad = open && failing(field(p, "statusCheckRollup", what)?, what)?;
        let draft = match field(p, "isDraft", what)? {
            Value::Bool(b) => *b,
            _ => return Err(format!("{what}: field \"isDraft\" is not a boolean")),
        };
        let auto_merge = match field(p, "autoMergeRequest", what)? {
            Value::Null => false,
            Value::Object(_) => true,
            _ => {
                return Err(format!(
                    "{what}: field \"autoMergeRequest\" is not null or an object"
                ));
            }
        };
        let created = text(p, "createdAt", what)?;
        if !valid_floor(created) {
            return Err(format!(
                "{what}: createdAt {created:?} is not YYYY-MM-DDTHH:MM:SSZ"
            ));
        }
        let labels = labels(p, what)?;
        let review = if open && has_label(&labels, DESIGN_LABEL) {
            review_time(field(p, "statusCheckRollup", what)?, what)?
        } else {
            None
        };
        let pr = Pr {
            number: number(p, "number", what)?,
            open,
            body: body.to_owned(),
            title: match p.get("title") {
                None => String::new(),
                Some(_) => text(p, "title", what)?.to_owned(),
            },
            branch: text(p, "headRefName", what)?.to_owned(),
            // #631 R1.4: optional, as `title` (fixtures written before it have none).
            head: match p.get("headRefOid") {
                None => None,
                Some(_) => Some(text(p, "headRefOid", what)?.to_owned()),
            },
            labels,
            failing: open && (conflict || rollup_bad),
            draft,
            auto_merge,
            created: created.to_owned(),
            review,
            held: false,
            conflict: open && conflict,
            rollup_bad,
            digest: repeat::fnv(&format!("{:?}", without_mergeable(p))),
        };
        // The account is shared with the owner: only tagged PRs are the agent's own.
        if tagged(body) {
            out.push(pr);
        }
    }
    out.sort_by_key(|p| p.number);
    Ok(out)
}

/// A PR object without its `mergeable` member, which GitHub recomputes lazily (`UNKNOWN` for a
/// while after main moves), so the repeat-pick state doesn't change with it (PR #682 R1.4).
fn without_mergeable(p: &Value) -> Value {
    match p {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| k != "mergeable")
                .cloned()
                .collect(),
        ),
        v => v.clone(),
    }
}

/// An owner command on a PR (#630): `/hold` and `/release` (the owner-commands workflow's),
/// and `/approve` (#372).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Command {
    Hold,
    Release,
    Approve,
}

/// The one command reader (#630, audit 0007 AS.1): the command a comment is, if any. A command is
/// an owner-account comment without the tag (ASCII case; Actions' `contains` ignores case) whose
/// first word is `/hold`, `/release` or `/approve` in any ASCII case, exactly: the word ends at
/// ASCII whitespace or the end of the body, so `/Hold` is a hold and `/holdx`, `/hold,`,
/// `/release-notes` and `/approved` are no command, never a release. The body's first character
/// is the word's (` /hold` is no command, as for Actions' `startsWith`).
/// ops/proposals/owner-command-word.md makes `.github/workflows/owner-commands.yml` read the same.
fn owner_command(login: Option<&str>, body: &str) -> Option<Command> {
    if login != Some(OWNER)
        || body
            .to_ascii_lowercase()
            .contains(&TAG.to_ascii_lowercase())
    {
        return None;
    }
    let word = body
        .split(|c: char| c.is_ascii_whitespace())
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match word.as_str() {
        "/hold" => Some(Command::Hold),
        "/release" => Some(Command::Release),
        APPROVE => Some(Command::Approve),
        _ => None,
    }
}

/// The numbers of the PRs in `holds.json` whose newest `/hold` or `/release` (`owner_command`) is
/// a `/hold` (#295). Newest is the largest `createdAt` (GitHub's `YYYY-MM-DDTHH:MM:SSZ`, so text
/// order is time order); on a tie, the later in the list.
fn held_prs(text_: &str) -> Result<Vec<u64>, String> {
    Ok(newest_commands(text_)?
        .into_iter()
        .filter(|(_, _, hold)| *hold)
        .map(|(n, _, _)| n)
        .collect())
}

/// For each PR in `holds.json` with an owner command (`held_prs`' rule), its number, the
/// newest command's `createdAt` and whether it is a hold. A release's time starts the
/// 24-hour window again (ADR 0011 §7, #314).
fn newest_commands(text_: &str) -> Result<Vec<(u64, String, bool)>, String> {
    let what = "holds.json";
    let v = parse_list(text_, what)?;
    let mut out = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for p in list(&v, what)? {
        let n = number(p, "number", what)?;
        let mut newest: Option<(&str, bool)> = None;
        for c in list(field(p, "comments", what)?, what)? {
            let body = text(c, "body", what)?;
            let login = match field(c, "author", what)? {
                Value::Null => None,
                a => Some(text(a, "login", what)?),
            };
            let hold = match owner_command(login, body) {
                Some(Command::Hold) => true,
                Some(Command::Release) => false,
                Some(Command::Approve) | None => continue,
            };
            let at = text(c, "createdAt", what)?;
            // A release's time starts the design window (#314), so it must compare as time.
            if !valid_floor(at) {
                return Err(format!(
                    "{what}: createdAt {at:?} is not YYYY-MM-DDTHH:MM:SSZ"
                ));
            }
            if newest.is_none_or(|(t, _)| at >= t) {
                newest = Some((at, hold));
            }
        }
        if !seen.insert(n) {
            return Err(format!("{what}: PR {n} listed twice"));
        }
        if let Some((at, hold)) = newest {
            out.push((n, at.to_owned(), hold));
        }
    }
    Ok(out)
}

/// For each PR in `holds.json` whose newest owner command (`owner_command`: `/approve`,
/// `/hold` or `/release`) is an `/approve`: its
/// `createdAt` and `url` (#372; an approval needs a string `url`, which step 1 matches). Newest is the largest `createdAt`; on a tie, the later in the list. A
/// `/release` or `/hold` after it ends the approval; it never releases a hold (the hold rule
/// ignores it).
fn approvals(text_: &str) -> Result<std::collections::BTreeMap<u64, (String, String)>, String> {
    let what = "holds.json";
    let v = parse_list(text_, what)?;
    let mut out = std::collections::BTreeMap::new();
    for p in list(&v, what)? {
        let n = number(p, "number", what)?;
        let mut newest: Option<(&str, Option<&str>)> = None;
        for c in list(field(p, "comments", what)?, what)? {
            let body = text(c, "body", what)?;
            let login = match field(c, "author", what)? {
                Value::Null => None,
                a => Some(text(a, "login", what)?),
            };
            let url = match owner_command(login, body) {
                Some(Command::Approve) => Some(text(c, "url", what)?),
                Some(Command::Hold | Command::Release) => None,
                None => continue,
            };
            let at = text(c, "createdAt", what)?;
            if !valid_floor(at) {
                return Err(format!(
                    "{what}: createdAt {at:?} is not YYYY-MM-DDTHH:MM:SSZ"
                ));
            }
            if newest.is_none_or(|(t, _)| at >= t) {
                newest = Some((at, url));
            }
        }
        if let Some((at, Some(url))) = newest {
            out.insert(n, (at.to_owned(), url.to_owned()));
        }
    }
    Ok(out)
}

/// For each PR in `holds.json`, the `createdAt` of each of its triage comments by URL: an
/// owner-account comment (the account the agent shares) whose body starts with `TRIAGE_HEAD`
/// (#373). Such a comment needs a string `url`; other comments need none.
fn triage_times(text_: &str) -> Result<std::collections::BTreeMap<(u64, String), String>, String> {
    let what = "holds.json";
    let v = parse_list(text_, what)?;
    let mut out = std::collections::BTreeMap::new();
    for p in list(&v, what)? {
        let n = number(p, "number", what)?;
        for c in list(field(p, "comments", what)?, what)? {
            let login = match field(c, "author", what)? {
                Value::Null => None,
                a => Some(text(a, "login", what)?),
            };
            if login != Some(OWNER) || !text(c, "body", what)?.starts_with(TRIAGE_HEAD) {
                continue;
            }
            let at = text(c, "createdAt", what)?;
            if !valid_floor(at) {
                return Err(format!(
                    "{what}: createdAt {at:?} is not YYYY-MM-DDTHH:MM:SSZ"
                ));
            }
            out.insert((n, text(c, "url", what)?.to_owned()), at.to_owned());
        }
    }
    Ok(out)
}

/// The latest `created_at` of a `ready_for_review` event of each PR in `design-ready.json`
/// (`None`: never marked ready, so it was created ready). Events of other kinds are ignored.
fn ready_times(text_: &str) -> Result<std::collections::BTreeMap<u64, Option<String>>, String> {
    let what = "design-ready.json";
    let v = parse_list(text_, what)?;
    let mut out = std::collections::BTreeMap::new();
    for i in list(&v, what)? {
        let n = number(i, "number", what)?;
        let mut newest: Option<String> = None;
        for e in list(field(i, "events", what)?, what)? {
            if text(e, "event", what)? != READY_EVENT {
                continue;
            }
            let at = text(e, "created_at", what)?;
            if !valid_floor(at) {
                return Err(format!(
                    "{what}: created_at {at:?} is not YYYY-MM-DDTHH:MM:SSZ"
                ));
            }
            if newest.as_deref().is_none_or(|t| at > t) {
                newest = Some(at.to_owned());
            }
        }
        if out.insert(n, newest).is_some() {
            return Err(format!("{what}: PR {n} listed twice"));
        }
    }
    Ok(out)
}

struct Issue {
    number: u64,
    title: String,
    labels: Vec<String>,
    body: String,
    /// The milestone's title, `None` without one.
    milestone: Option<String>,
    /// `createdAt`, in GitHub's `YYYY-MM-DDTHH:MM:SSZ` form (step 11's rerun, ADR 0015).
    created: String,
}

fn parse_issues(text_: &str) -> Result<Vec<Issue>, String> {
    let what = "issues.json";
    let v = parse_list(text_, what)?;
    let mut out = Vec::new();
    for i in list(&v, what)? {
        out.push(Issue {
            number: number(i, "number", what)?,
            title: text(i, "title", what)?.to_owned(),
            labels: labels(i, what)?,
            body: text(i, "body", what)?.to_owned(),
            milestone: match field(i, "milestone", what)? {
                Value::Null => None,
                m => Some(text(m, "title", what)?.to_owned()),
            },
            created: {
                let at = text(i, "createdAt", what)?;
                if !valid_floor(at) {
                    return Err(format!(
                        "{what}: createdAt {at:?} is not YYYY-MM-DDTHH:MM:SSZ"
                    ));
                }
                at.to_owned()
            },
        });
    }
    out.sort_by_key(|i| i.number);
    Ok(out)
}

/// The list on each dependency line: a line whose text, after leading whitespace and an
/// optional `**`, starts with `Depends on:` (#412: a mention inside prose, such as
/// ``Its `Depends on: #14` is met by``, names nothing). The list is `#N` items separated by
/// commas, spaces or `and`, each optionally followed by a `(…)` note. It ends at the first other
/// text, so prose after it (`Depends on: issues closed (#244)`) names nothing.
fn dependencies(body: &str) -> Vec<u64> {
    let mut out = Vec::new();
    for line in body.lines() {
        let start = line.trim_start();
        let start = start.strip_prefix("**").unwrap_or(start);
        if let Some(rest) = start.strip_prefix("Depends on:") {
            let mut r = rest;
            loop {
                r = r.trim_start_matches([' ', '*', ',']);
                if let Some(x) = r.strip_prefix("and ") {
                    r = x;
                    continue;
                }
                let Some(x) = r.strip_prefix('#') else { break };
                let len = x.bytes().take_while(u8::is_ascii_digit).count();
                let Some(n) = x.get(..len).and_then(|d| d.parse().ok()) else {
                    break;
                };
                out.push(n);
                r = x.get(len..).unwrap_or_default().trim_start();
                if r.starts_with('(') {
                    match r.find(')').and_then(|i| r.get(i.saturating_add(1)..)) {
                        Some(after) => r = after,
                        None => break,
                    }
                }
            }
        }
    }
    out
}

/// `N` of a milestone titled `M<N>` (ASCII digits that fit in `u64`), else `None`. The one
/// reading of a milestone number, shared with `cargo xtask issue-lint` (ADR 0027 task 5).
pub(crate) fn milestone_number(title: &str) -> Option<u64> {
    title
        .strip_prefix('M')
        .filter(|d| !d.is_empty() && d.bytes().all(|c| c.is_ascii_digit()))
        .and_then(|d| d.parse::<u64>().ok())
}

/// The lowest `M<n>` title among the open milestones (`n` digits only), as that title.
fn current_milestone(text_: &str) -> Result<Option<String>, String> {
    let what = "milestones.json";
    let v = parse_list(text_, what)?;
    let mut best: Option<(u64, String)> = None;
    for m in list(&v, what)? {
        let title = text(m, "title", what)?;
        if let Some(n) = milestone_number(title)
            && best.as_ref().is_none_or(|(b, _)| n < *b)
        {
            best = Some((n, title.to_owned()));
        }
    }
    Ok(best.map(|(_, t)| t))
}

/// Unix seconds: digits only, within the years 1970..=9999 (`metrics::utc_day`).
fn unix(s: &str, what: &str) -> Result<i64, String> {
    crate::metrics::utc_day(s)
        .and_then(|_| s.parse().ok())
        .ok_or_else(|| format!("{what}: {s:?} is not Unix seconds"))
}

/// Unix seconds as GitHub writes timestamps (`YYYY-MM-DDTHH:MM:SSZ`), so text comparison works.
fn iso(secs: i64) -> String {
    let t = secs.rem_euclid(86_400);
    format!(
        "{}T{:02}:{:02}:{:02}Z",
        crate::metrics::fmt_day(secs.div_euclid(86_400)),
        t / 3600,
        t % 3600 / 60,
        t % 60
    )
}

/// One first-parent commit of origin/main, newest first.
struct Commit {
    sha: String,
    time: i64,
    subject: String,
    /// (status letter, path) per `--name-status` line.
    files: Vec<(String, String)>,
}

fn parse_log(text_: &str) -> Result<Vec<Commit>, String> {
    let what = "main-log.txt";
    let mut out: Vec<Commit> = Vec::new();
    for line in text_.lines().filter(|l| !l.is_empty()) {
        if let Some(rest) = line.strip_prefix("commit ") {
            let (sha, rest) = rest
                .split_once(' ')
                .ok_or_else(|| format!("{what}: bad commit line {line:?}"))?;
            let (time, subject) = rest.split_once(' ').unwrap_or((rest, ""));
            if sha.len() != 40 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
                return Err(format!("{what}: bad commit id in {line:?}"));
            }
            out.push(Commit {
                sha: sha.to_owned(),
                time: unix(time, what)?,
                subject: subject.to_owned(),
                files: Vec::new(),
            });
            continue;
        }
        let (status, path) = line
            .split_once('\t')
            .filter(|(s, p)| matches!(*s, "A" | "M" | "D" | "T") && !p.is_empty())
            .ok_or_else(|| format!("{what}: unexpected line {line:?}"))?;
        out.last_mut()
            .ok_or_else(|| format!("{what}: file line before the first commit"))?
            .files
            .push((status.to_owned(), path.to_owned()));
    }
    Ok(out)
}

/// git C-quotes unusual paths (`"crates/\303\251.rs"`); compare without the opening quote.
fn unquoted(path: &str) -> &str {
    path.strip_prefix('"').unwrap_or(path)
}

/// `<dir>/NNNN.md` with exactly four digits.
fn is_record(path: &str, dir: &str) -> bool {
    path.strip_prefix(dir)
        .and_then(|r| r.strip_suffix(".md"))
        .is_some_and(|n| n.len() == 4 && n.bytes().all(|c| c.is_ascii_digit()))
}

/// The index of the newest commit that adds a record in one of `dirs`.
fn last_record(log: &[Commit], dirs: &[&str]) -> Option<usize> {
    log.iter().position(|c| {
        c.files
            .iter()
            .any(|(s, p)| s == "A" && dirs.iter().any(|d| is_record(p, d)))
    })
}

/// Whether `path` is on origin/main, from the newest first-parent commit that touches it: `D`
/// means deleted, any other status means present, no such commit means it was never added.
/// `--no-renames` turns a rename into `D` plus `A`, so both ends are seen.
fn on_main(log: &[Commit], path: &str) -> bool {
    log.iter()
        .find_map(|c| c.files.iter().find(|(_, p)| p == path))
        .is_some_and(|(s, _)| s != "D")
}

fn product_merge(c: &Commit) -> bool {
    c.files
        .iter()
        .any(|(_, p)| PRODUCT_PATHS.iter().any(|d| unquoted(p).starts_with(d)))
}

/// Creation times of the milestone tags `m<digits>` in `tags.txt`.
fn milestone_tags(text_: &str) -> Result<Vec<(String, i64)>, String> {
    let what = "tags.txt";
    let mut out = Vec::new();
    for line in text_.lines().filter(|l| !l.is_empty()) {
        let (name, time) = line
            .rsplit_once(' ')
            .ok_or_else(|| format!("{what}: bad line {line:?}"))?;
        let time = unix(time, what)?;
        let digits = name.strip_prefix('m').unwrap_or("");
        if !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()) {
            out.push((name.to_owned(), time));
        }
    }
    Ok(out)
}

/// Issues with a `labeled` `blocked` event created at or after `since` (ISO text).
fn blocked_since(text_: &str, since: &str) -> Result<Vec<u64>, String> {
    let what = "blocked.json";
    let v = parse_list(text_, what)?;
    let mut out = Vec::new();
    for i in list(&v, what)? {
        let n = number(i, "number", what)?;
        let mut hit = false;
        for e in list(field(i, "events", what)?, what)? {
            let at = text(e, "created_at", what)?;
            if !valid_floor(at) {
                return Err(format!(
                    "{what}: created_at {at:?} is not YYYY-MM-DDTHH:MM:SSZ"
                ));
            }
            if text(e, "event", what)? == "labeled" {
                hit |= text(field(e, "label", what)?, "name", what)? == "blocked" && at >= since;
            }
        }
        if hit && !out.contains(&n) {
            out.push(n);
        }
    }
    Ok(out)
}

enum Feed {
    Issue(u64),
    Comment { url: String, created_at: String },
}

fn parse_feed(text_: &str) -> Result<Vec<Feed>, String> {
    let what = "feed.jsonl";
    let mut out = Vec::new();
    for line in text_.lines().filter(|l| !l.trim().is_empty()) {
        let v = json::parse(line).map_err(|e| format!("{what}: {e}"))?;
        let item = match text(&v, "kind", what)? {
            "issue" => match field(&v, "is_pr", what)? {
                // An owner PR is the owner's own work, not an instruction; owner comments on
                // it still come as comment lines.
                Value::Bool(true) => continue,
                Value::Bool(false) => Feed::Issue(number(&v, "number", what)?),
                _ => return Err(format!("{what}: field \"is_pr\" is not a boolean")),
            },
            "comment" | "review_comment" | "review" => Feed::Comment {
                url: text(&v, "url", what)?.to_owned(),
                created_at: text(&v, "created_at", what)?.to_owned(),
            },
            k => return Err(format!("{what}: unknown kind {k:?}")),
        };
        // The script's filter strips only what jq's `\s` matches, while the guard lets the
        // agent post a body that starts with the tag after U+001C to U+001F too: such a body
        // is agent text, never an owner item (#217). `null` is an empty body (untagged).
        let agent = match field(&v, "body", what)? {
            Value::Null => false,
            b => tagged(
                b.as_str()
                    .ok_or_else(|| format!("{what}: field \"body\" is not a string"))?,
            ),
        };
        if !agent {
            out.push(item);
        }
    }
    Ok(out)
}

/// Step 2's run: the newest completed run not started by a pull request.
struct NewestRun {
    id: u64,
    red: bool,
    /// A nightly (`schedule` or `workflow_dispatch`) whose conclusion is `failure`: its jobs
    /// decide whether main is red (#638).
    nightly_failure: bool,
}

/// The run with the largest id among completed runs not started by a pull request.
fn newest_run(runs_text: &str) -> Result<Option<NewestRun>, String> {
    let what = "runs.json";
    let v = parse_list(runs_text, what)?;
    let mut newest: Option<NewestRun> = None;
    for r in list(&v, what)? {
        let id = number(r, "databaseId", what)?;
        let status = text(r, "status", what)?;
        let event = text(r, "event", what)?;
        let conclusion = text(r, "conclusion", what)?;
        if status != "completed" || event == "pull_request" {
            continue;
        }
        if newest.as_ref().is_none_or(|n| id > n.id) {
            newest = Some(NewestRun {
                id,
                red: matches!(conclusion, "failure" | "timed_out" | "startup_failure"),
                nightly_failure: matches!(event, "schedule" | "workflow_dispatch")
                    && conclusion == "failure",
            });
        }
    }
    Ok(newest)
}

/// The nightly job that runs `cargo xtask nightly --file-issues` (.github/workflows/ci.yml).
const NIGHTLY_JOB: &str = "project-nightly";
/// The judge's verdict job (.github/workflows/ci.yml `name:`).
const VERDICT_JOB: &str = "judge-verdict";

/// The annotation GitHub adds to a job whose step exited 4: in `cargo xtask nightly`, only a
/// failed limits case, filed as an issue (specs/tooling/nightly.md item 10).
const FINDINGS_EXIT: &str = "Process completed with exit code 4.";
/// How that annotation starts for any exit code.
const EXIT_ANNOTATION: &str = "Process completed with exit code ";

/// Live input 22 (#638): for step 2's run when it is a failed nightly, its jobs
/// (`run view <id> --json databaseId,jobs`) and the annotations of its one failed
/// `project-nightly` job (`api …/check-runs/<job>/annotations`, `[]` without such a job), as
/// `{"run":…,"annotations":…}`; `None` otherwise. A broken `runs.json` gives `None` here and
/// fails in `choose`; broken `gh` output makes the input fail to parse there (exit 1).
fn nightly_jobs_live(
    runs: &str,
    gh: &mut dyn FnMut(&str) -> Result<String, Error>,
) -> Result<Option<String>, Error> {
    let Ok(Some(r)) = newest_run(runs) else {
        return Ok(None);
    };
    if !r.nightly_failure {
        return Ok(None);
    }
    let run = gh(&format!("run view {} --json databaseId,jobs", r.id))?;
    let job = json::parse(&run)
        .ok()
        .and_then(|v| nightly_job(&v).ok().flatten());
    let annotations = match job {
        Some(j) => gh(&format!(
            "api repos/jacobdam/jpdf3/check-runs/{j}/annotations?per_page=100"
        ))?,
        None => "[]".to_owned(),
    };
    Ok(Some(format!(
        "{{\"run\":{run},\"annotations\":{annotations}}}"
    )))
}

/// The `databaseId` of the run's one `project-nightly` job when it concluded `failure`; `None`
/// when there is no such job or more than one job of that name.
fn nightly_job(run: &Value) -> Result<Option<u64>, String> {
    let what = "nightly-jobs.json";
    let mut found = Vec::new();
    for j in list(field(run, "jobs", what)?, what)? {
        if text(j, "name", what)? == NIGHTLY_JOB {
            found.push((number(j, "databaseId", what)?, text(j, "conclusion", what)?));
        }
    }
    Ok(match found.as_slice() {
        [(id, "failure")] => Some(*id),
        _ => None,
    })
}

/// Whether a failed nightly failed only on its findings (#638): `judge-verdict` passed (exactly
/// one such job), the one `project-nightly` job failed with exit 4 (a failure annotation
/// [`FINDINGS_EXIT`], and no failure annotation naming another exit code), and every other job
/// passed or was skipped. Its findings are filed as issues (steps 4 and 5), so main is not red.
/// Exit 1 (a tool failure) and 75 (infrastructure) stay red. The input must be about run `id`.
fn nightly_only(jobs_text: &str, id: u64) -> Result<bool, String> {
    let what = "nightly-jobs.json";
    let v = json::parse(jobs_text).map_err(|e| format!("{what}: {e}"))?;
    let run = field(&v, "run", what)?;
    let got = number(run, "databaseId", what)?;
    if got != id {
        return Err(format!("{what}: run {got}, not step 2's run {id}"));
    }
    let nightly = nightly_job(run)?;
    let (mut verdicts, mut other_failed) = (0usize, false);
    for j in list(field(run, "jobs", what)?, what)? {
        let name = text(j, "name", what)?;
        let conclusion = text(j, "conclusion", what)?;
        match name {
            VERDICT_JOB => {
                verdicts = verdicts.saturating_add(1);
                other_failed |= conclusion != "success";
            }
            NIGHTLY_JOB => {}
            _ => other_failed |= !matches!(conclusion, "success" | "skipped"),
        }
    }
    let (mut four, mut other_exit) = (false, false);
    for a in list(field(&v, "annotations", what)?, what)? {
        let level = text(a, "annotation_level", what)?;
        let message = text(a, "message", what)?;
        if level == "failure" && message.starts_with(EXIT_ANNOTATION) {
            if message == FINDINGS_EXIT {
                four = true;
            } else {
                other_exit = true;
            }
        }
    }
    Ok(verdicts == 1 && nightly.is_some() && four && !other_exit && !other_failed)
}

/// Step 2 (rule b): the red run, and the failed nightly that isn't main red (only its
/// nightly job failed), each by id. A failed nightly with no jobs file is red (fail closed).
fn main_red(runs_text: &str, jobs: Option<&str>) -> Result<(Option<u64>, Option<u64>), String> {
    let Some(r) = newest_run(runs_text)? else {
        return Ok((None, None));
    };
    if !r.red {
        return Ok((None, None));
    }
    match jobs {
        Some(t) if r.nightly_failure && nightly_only(t, r.id)? => Ok((None, Some(r.id))),
        _ => Ok((Some(r.id), None)),
    }
}

// ---------------------------------------------------------------------------------------------
// Decision

struct Pick {
    first: String,
    rule: String,
    load: Vec<String>,
    /// For an `idle` pick, the issues waiting for a Planner run (ADR 0018 task 2): step 11's
    /// new issues, whether or not the day's Planner runs are spent. Empty otherwise.
    waiting: Vec<u64>,
    /// For a step 1 pick that names an owner item, the item's state (`repeat::fingerprint`),
    /// logged as the pick log's fifth field (#680). `None` otherwise.
    state: Option<String>,
    /// For a step 10 pick, the numbers it used (ADR 0027), logged as the pick log's sixth
    /// field. `None` otherwise, and then the line keeps five fields.
    split: Option<String>,
}

fn pick(first: String, rule: &str, load: Vec<String>) -> Pick {
    Pick {
        first,
        rule: rule.to_owned(),
        load,
        waiting: Vec::new(),
        state: None,
        split: None,
    }
}

fn view_issue(n: u64) -> String {
    format!("gh issue view {n} --comments")
}

/// (number, labels, tagged body (owner-closed.json only, else false), owner replies) of each
/// entry. `labels` is required in both lists (owner-closed.json since #695, ADR 0020 step 1.4).
type OwnerIssue = (u64, Vec<String>, bool, Vec<String>);

fn parse_owner(text_: &str, what: &str, closed: bool) -> Result<Vec<OwnerIssue>, String> {
    let v = parse_list(text_, what)?;
    let mut out = Vec::new();
    for i in list(&v, what)? {
        out.push((
            number(i, "number", what)?,
            labels(i, what)?,
            closed && tagged(text(i, "body", what)?),
            owner_replies(i, what)?,
        ));
    }
    Ok(out)
}

/// The `FLOOR` value must be GitHub's `YYYY-MM-DDTHH:MM:SSZ` form, so text comparison works.
fn valid_floor(f: &str) -> bool {
    let b = f.as_bytes();
    b.len() == 20
        && b.iter().enumerate().all(|(i, c)| match i {
            4 | 7 => *c == b'-',
            10 => *c == b'T',
            13 | 16 => *c == b':',
            19 => *c == b'Z',
            _ => c.is_ascii_digit(),
        })
}

/// The owner feed's quiet period and trickle bound, in seconds (ADR 0020 step 1.3).
const FEED_QUIET: i64 = 600;
const FEED_TRICKLE: i64 = 3600;
/// The most items one owner feed brief lists (ADR 0020 step 1.3); the rest wait.
const FEED_ITEMS: usize = 25;

/// The `owner-feed` pick (ADR 0020 step 1.3, #694): its Load list is every unrouted owner
/// issue (lowest number first: an issue's feed line has no time, so none is newer), then every
/// unrouted comment and inline review comment in step 1's order (oldest, then URL), at most
/// `FEED_ITEMS`, then the session's section of TICK. A review body is never listed: it keeps
/// its own pick (invariant 5).
fn feed_pick(pending: &[u64], comments: &[(&str, &str)], notes: &mut Vec<String>) -> Pick {
    let mut issues = pending.to_vec();
    issues.sort_unstable();
    // An issue closed between the feed's fetch and owner-closed.json's is in both lists (#695 R1.5).
    issues.dedup();
    let items: Vec<String> = issues
        .iter()
        .map(|n| format!("{ISSUE_URL}{n}"))
        .chain(
            comments
                .iter()
                .filter(|(_, u)| !u.contains("#pullrequestreview-"))
                .map(|(_, u)| (*u).to_owned()),
        )
        .collect();
    if items.len() > FEED_ITEMS {
        notes.push(format!(
            "owner feed: {} more unrouted owner items wait for the next owner-feed pick (at most {FEED_ITEMS} per brief, ADR 0020 step 1.3)",
            items.len().saturating_sub(FEED_ITEMS)
        ));
    }
    let mut load: Vec<String> = items.into_iter().take(FEED_ITEMS).collect();
    load.push(format!("{FEED} (the owner feed session)"));
    pick(
        "owner-feed".to_owned(),
        "a (the owner feed: leave every listed owner item handled or routed, oldest first: ADR 0020 step 1.3; ops/tick/owner-feed.md)",
        load,
    )
}

/// `approved`: the URLs of owner `/approve` comments that step 3's window term acts on (#372).
/// Step 1 leaves them to that term, whose session posts both replies (ops/tick/design-technical.md step 5); an
/// approval that doesn't count stays rule a's, so its session replies why.
/// `parked`: the owner comments left out until new owner text (#679, `parked`).
/// Also returns a note per routed item (ADR 0020, #685, `routes`; #686, PR routes).
/// `now`: Unix seconds, for the owner feed's quiet period and trickle bound (#694).
fn step1(
    inp: &Inputs,
    prs: &[Pr],
    issues: &[Issue],
    approved: &[String],
    parked: &[parked::Parked],
    now: i64,
) -> Result<(Option<Pick>, Vec<String>), String> {
    let feed = parse_feed(&inp.feed)?;
    if !valid_floor(&inp.floor) {
        return Err(format!("floor {:?} is not YYYY-MM-DDTHH:MM:SSZ", inp.floor));
    }
    let open = parse_owner(&inp.owner_open, "owner-open.json", false)?;
    let closed = parse_owner(&inp.owner_closed, "owner-closed.json", true)?;
    let in_flight_issue = |n: u64| {
        prs.iter()
            .any(|p| p.open && (!p.failing || p.parked() || p.needs_design()) && links(&p.body, n))
    };
    // The pending owner issues (ADR 0020 invariant 1): no done: reply, no skip label.
    let mut pending_issues: Vec<u64> = Vec::new();
    for item in &feed {
        if let Feed::Issue(n) = item {
            let url = format!("{ISSUE_URL}{n}");
            let (labels, replies) = open
                .iter()
                .find(|(m, ..)| m == n)
                .map(|(_, l, _, r)| (l.clone(), r.clone()))
                .unwrap_or_default();
            if !done_reply(&replies, &url) && !skipped(&labels) {
                pending_issues.push(*n);
            }
        }
    }
    // The owner comments a route's line may name: from the floor on, not an approval that
    // step 3 counts, not a review body (invariant 1; review bodies keep their own pick).
    let routable: Vec<&str> = feed
        .iter()
        .filter_map(|f| match f {
            Feed::Comment { url, created_at }
                if *created_at >= inp.floor
                    && !approved.iter().any(|a| a == url)
                    && !url.contains("#pullrequestreview-") =>
            {
                Some(url.as_str())
            }
            _ => None,
        })
        .collect();
    let routes = routes::routes(&inp.owner_work, &routable, &pending_issues)?;
    // PR routes (#686): an open agent PR (tagged, by the owner account: `prs.json` holds no
    // other) whose body has the line for a routable comment routes it; one that links
    // (`Closes #N`) an open route issue is that route's work. Either is picked only by step
    // 3's own test (`own_pr_due`).
    let pr_items = |p: &Pr| -> Vec<&str> {
        routable
            .iter()
            .copied()
            .filter(|u| p.open && routes::routes_url(&p.body, u))
            .collect()
    };
    let route_issues = |p: &Pr| -> Vec<u64> {
        routes
            .iter()
            .map(|r| r.number)
            .filter(|n| p.open && links(&p.body, *n))
            .collect()
    };
    let pr_routes: Vec<&Pr> = prs
        .iter()
        .filter(|p| !route_issues(p).is_empty() || !pr_items(p).is_empty())
        .collect();
    let routed = |u: &str| {
        routes.iter().any(|r| r.items.iter().any(|i| i == u))
            || pr_routes.iter().any(|p| pr_items(p).contains(&u))
    };
    let mut notes = Vec::new();
    for r in &routes {
        for u in &r.items {
            notes.push(format!(
                "owner item {u} is routed by #{} ({}, ADR 0020): rule a's per-item picks leave it out while the route is open",
                r.number,
                routes::ROUTE_LABEL
            ));
        }
    }
    for p in &pr_routes {
        for u in pr_items(p) {
            notes.push(format!(
                "owner item {u} is routed by PR #{} (its body's Owner instruction: line, ADR 0020): rule a's per-item picks leave it out while the PR is open",
                p.number
            ));
        }
    }
    let pending: Vec<u64> = pending_issues
        .iter()
        .copied()
        .filter(|n| !in_flight_issue(*n) && !routed(&format!("{ISSUE_URL}{n}")))
        .collect();
    // Closed owner issues still owing a done: (ADR 0020 step 1.4, #695): untagged, labeled
    // `owner-work` (routed by its own label, invariant 1) or with a legacy picked up reply,
    // and no done: reply. They are unrouted items of the owner feed with no time, so they are
    // picked at once, as an open owner issue is. `owner-closed.json` holds the last 14 days.
    // One that an open PR links (`Closes #N`) waits: its done: waits for that PR's merge
    // (TICK §0), and a failing one is step 3's (#695 R1.3).
    let closed_items: Vec<u64> = closed
        .iter()
        .filter(|(n, labels, is_tagged, replies)| {
            let url = format!("{ISSUE_URL}{n}");
            !is_tagged
                && !prs.iter().any(|p| p.open && links(&p.body, *n))
                && (labels.iter().any(|l| l == routes::ROUTE_LABEL)
                    || reply(replies, "picked up", &url))
                && !done_reply(replies, &url)
        })
        .map(|(n, ..)| *n)
        .collect();
    for n in &closed_items {
        notes.push(format!(
            "owner issue #{n} is closed with no done: reply ({} or a picked up reply): the owner feed posts its done: (ADR 0020 step 1.4)",
            routes::ROUTE_LABEL
        ));
    }
    // The owner feed's issue items: the pending open ones and the closed ones (#695).
    let feed_issues: Vec<u64> = pending.iter().chain(&closed_items).copied().collect();
    let mut comments: Vec<(&str, &str)> = feed
        .iter()
        .filter_map(|f| match f {
            Feed::Comment { url, created_at } => Some((created_at.as_str(), url.as_str())),
            Feed::Issue(_) => None,
        })
        .filter(|(at, url)| {
            *at >= inp.floor.as_str()
                && !approved.iter().any(|a| a == url)
                && !parked.iter().any(|p| p.url == *url)
                && !routed(url)
                && !prs.iter().any(|p| {
                    p.open
                        && (!p.failing || p.parked() || p.needs_design())
                        && names_url(&p.body, url)
                })
        })
        .collect();
    comments.sort_unstable();
    let comment_pick = |url: &str, rule: &str| {
        let id = url.rsplit(['-', 'r']).next().unwrap_or(url);
        pick(format!("worker owner-comment {url}"), rule, {
            let mut load = vec![
                url.to_owned(),
                format!("gh pr list --state all --search \"{id} in:body\""),
            ];
            // The reviewed PR's type file (ADR 0028 clause 3), a worker's when the PR
            // isn't open in the list.
            let on = url
                .split("/pull/")
                .nth(1)
                .and_then(|t| t.split(['#', '/']).next())
                .and_then(|n| n.parse::<u64>().ok())
                .and_then(|n| prs.iter().find(|p| p.number == n));
            load.extend(on.map_or_else(
                || vec![WORKER_FILE.to_owned()],
                |p| pr_type_files(p, issues),
            ));
            load
        })
    };
    // Review bodies first (ADR 0020 invariant 5, step 1.1; #687), oldest first, unless an
    // older pending comment sits on the same PR `<n>` (its URL's number is `<n>` or the issue
    // the agent PR `<n>` links): that one goes first, so no review is worked before an older
    // correction on its PR is read. `comments` is in step 1's order (oldest, then URL), and
    // the review itself sits on `<n>`, so the search always finds an item.
    if let Some((_, review)) = comments
        .iter()
        .find(|(_, u)| u.contains("#pullrequestreview-"))
    {
        // The first pending comment on the review's subjects; the review itself when nothing
        // older sits there (it is on its own PR), and nothing when its URL has no number.
        let older = parked::url_number(review).and_then(|n| {
            let s = parked::subjects(n, prs);
            comments
                .iter()
                .find(|(_, u)| parked::url_number(u).is_some_and(|m| s.contains(&m)))
                .filter(|(_, u)| u != review)
                .map(|(_, u)| (n, *u))
        });
        return Ok(match older {
            Some((n, older)) => {
                notes.push(format!(
                    "owner item {review} waits behind the older {older} on PR #{n} (ADR 0020 invariant 5): a review is worked only after the older owner text on its PR"
                ));
                // The older item goes to the owner feed at once (ADR 0020 step 1.3: it
                // suspends the review's pick), with every other unrouted item (#694).
                notes.push(format!(
                    "owner feed: {older} suspends the review's pick, so it is picked at once (ADR 0020 step 1.3)"
                ));
                (Some(feed_pick(&feed_issues, &comments, &mut notes)), notes)
            }
            None => (
                Some(comment_pick(
                    review,
                    "a (an owner review body without a done: reply, first in step 1: ADR 0020 invariant 5; TICK §0 replies)",
                )),
                notes,
            ),
        });
    }
    // Then routes (invariant 3): open, linked by no open PR, no skip label, and no item that
    // the per-item terms below would pick sits on it (it may change the work, so it goes
    // first; so a suspended route always leaves a pick).
    let linked = |n: u64| prs.iter().any(|p| p.open && links(&p.body, n));
    let sits = |n: u64| {
        pending.contains(&n) || comments.iter().any(|(_, u)| routes::sits_on(u) == Some(n))
    };
    let issue_pick = routes
        .iter()
        .find(|r| !skipped(&r.labels) && !linked(r.number) && !sits(r.number))
        .map(|r| {
            let mut load = vec![view_issue(r.number)];
            load.extend(r.items.iter().cloned());
            load.push(format!(
                "gh pr list --state all --search '\"Closes #{}\" in:body'",
                r.number
            ));
            load.extend(issue_type_files(&r.labels));
            (
                r.number,
                pick(
                    format!("{} owner-routed #{}", routes::kind(&r.labels), r.number),
                    "a (an owner item's route: an owner-work issue, ADR 0020 invariant 3; TICK §0 replies)",
                    load,
                ),
            )
        });
    // A routed PR, or a route issue's PR, that step 3's own test would pick (#686), unless an
    // unrouted item sits on the PR or on the route issue it links (it may change the work).
    let pr_pick = pr_routes
        .iter()
        .filter(|p| own_pr_due(p, issues))
        .find(|p| !sits(p.number) && !route_issues(p).into_iter().any(sits))
        .map(|p| {
            // The PR's own list, then each item it carries: its own lines' and, for each route
            // issue it links, that route's (#686 R1.6), after the route issue itself when a
            // later `Closes` line names it (#906 R1.3: `own_pr_load` views the first only).
            let mut load = own_pr_load(p);
            load.extend(pr_items(p).into_iter().map(str::to_owned));
            let linked_routes = route_issues(p);
            for r in routes.iter().filter(|r| linked_routes.contains(&r.number)) {
                let view = view_issue(r.number);
                if !load.contains(&view) {
                    load.push(view);
                }
                load.extend(r.items.iter().filter(|u| !load.contains(u)).cloned().collect::<Vec<_>>());
            }
            load.extend(pr_type_files(p, issues));
            (
                p.number,
                pick(
                    format!("worker owner-routed #{}", p.number),
                    "a (a routed PR, or a route issue's PR, that step 3's own-PR test picks: ADR 0020 invariant 3; TICK §0 replies)",
                    load,
                ),
            )
        });
    // Routes by number, lowest first (ADR 0020 step 1.2).
    if let Some((_, p)) = [issue_pick, pr_pick]
        .into_iter()
        .flatten()
        .min_by_key(|(n, _)| *n)
    {
        return Ok((Some(p), notes));
    }
    // The owner feed (ADR 0020 step 1.3, #694): every unrouted owner issue and comment (no
    // review body is left here: the first term took any) in one pick, when an item suspends a
    // route (a route the term above would pick without it), an owner issue is pending (its
    // feed line has no time), the newest comment is at least 10 minutes old (the quiet
    // period), or the oldest is at least 60 (the trickle bound). GitHub's timestamps compare
    // as text (`iso`, the floor term).
    let suspended = routes
        .iter()
        .any(|r| !skipped(&r.labels) && !linked(r.number) && sits(r.number))
        || pr_routes
            .iter()
            .filter(|p| own_pr_due(p, issues))
            .any(|p| sits(p.number) || route_issues(p).into_iter().any(sits));
    let quiet = iso(now.saturating_sub(FEED_QUIET));
    let trickle = iso(now.saturating_sub(FEED_TRICKLE));
    let newest = comments.iter().map(|(at, _)| *at).max();
    let oldest = comments.iter().map(|(at, _)| *at).min();
    let why = if suspended {
        Some("an item suspends a route's pick, so it is picked at once")
    } else if !pending.is_empty() {
        Some("an owner issue is pending (its feed line has no time), so it is picked at once")
    } else if !closed_items.is_empty() {
        Some("a closed owner issue has no done: reply (it has no time), so it is picked at once")
    } else if newest.is_some_and(|t| t <= quiet.as_str()) {
        Some("the newest item is at least 10 minutes old (the quiet period)")
    } else if oldest.is_some_and(|t| t <= trickle.as_str()) {
        Some("the oldest item is at least 60 minutes old (the trickle bound)")
    } else {
        None
    };
    match why {
        Some(why) => {
            notes.push(format!("owner feed: {why} (ADR 0020 step 1.3)"));
            return Ok((Some(feed_pick(&feed_issues, &comments, &mut notes)), notes));
        }
        None => {
            // One note per waiting comment, at most `FEED_ITEMS`, as the brief's Load list.
            for (at, url) in comments.iter().take(FEED_ITEMS) {
                notes.push(format!(
                    "owner item {url} (created {at}) waits for the owner feed's quiet period: picked once the newest unrouted item is 10 minutes old or the oldest 60 (ADR 0020 step 1.3)"
                ));
            }
            if comments.len() > FEED_ITEMS {
                notes.push(format!(
                    "owner feed: {} more unrouted owner items wait for the quiet period too",
                    comments.len().saturating_sub(FEED_ITEMS)
                ));
            }
        }
    }
    Ok((None, notes))
}

/// Step 7 (TICK rules g, h): an audit slot due, then a retro due. `audit_pr` and `retro_pr` are
/// the open agent PRs already doing that slot (#282): a due term with one is not picked, and the
/// returned notes say so.
fn step7(
    inp: &Inputs,
    now: i64,
    alarm: Option<i64>,
    audit_pr: Option<u64>,
    retro_pr: Option<u64>,
) -> Result<(Option<Pick>, Vec<String>), String> {
    let mut notes = Vec::new();
    let mut in_flight = |kind: &str, why: &str, pr: Option<u64>| {
        pr.map(|n| {
            notes.push(format!(
                "{kind} due ({why}) but PR #{n} is open for it: not picked"
            ))
        })
        .is_some()
    };
    let log = parse_log(&inp.main_log)?;
    let tags = milestone_tags(&inp.tags)?;
    let short = |c: &Commit| c.sha.get(..7).unwrap_or(&c.sha).to_owned();
    let age = |t: i64| {
        now.checked_sub(t)
            .ok_or_else(|| "time difference out of range".to_owned())
    };
    let root = log
        .last()
        .ok_or_else(|| "main-log.txt: no commits".to_owned())?;

    // The retro's inputs are parsed before the audit can return, so a malformed `blocked.json`
    // fails every run (R1.1).
    let (since, newer, from, has_record) = match last_record(&log, &["docs/retros/"]) {
        Some(i) => {
            let c = log.get(i).ok_or("record index")?;
            (c.time, log.get(..i).unwrap_or_default(), short(c), true)
        }
        None => (root.time, &log[..], "the first commit".to_owned(), false),
    };
    // Rule h's blocked term counts since the newest retro record: with the daily term that is at
    // most a day or two, since an older record makes the retro due by its UTC day anyway.
    let blocked = blocked_since(&inp.blocked, &iso(since.saturating_add(1)))?;

    let audit = match last_record(&log, &["docs/audits/", "docs/advocate/"]) {
        None => Some("no audit record on origin/main".to_owned()),
        Some(i) => {
            let c = log.get(i).ok_or("record index")?;
            let merges = log
                .get(..i)
                .unwrap_or_default()
                .iter()
                .filter(|c| product_merge(c))
                .count();
            let days = age(c.time)?;
            if merges >= AUDIT_MERGES {
                Some(format!("{merges} product merges since {}", short(c)))
            } else if days >= WEEK {
                Some(format!("{} days since {}", days / 86_400, short(c)))
            } else {
                None
            }
        }
    };
    let audit = audit.filter(|why| !in_flight("audit", why, audit_pr));
    if let Some(why) = audit {
        let range = last_record(&log, &["docs/audits/", "docs/advocate/"])
            .and_then(|i| log.get(i))
            .map_or_else(
                || "git log --first-parent --oneline origin/main".to_owned(),
                |c| format!("git log --first-parent --oneline {}..origin/main", short(c)),
            );
        let p = pick(
            "audit due".to_owned(),
            &format!("g (audit due: {why})"),
            // The audit's issue rules apply the Planner's step 2 (owner picks, pulls, exit-path).
            vec![
                AUDIT_FILE.to_owned(),
                range,
                format!("{PLANNER_FILE} step 2"),
            ],
        );
        return Ok((Some(p), notes));
    }

    // Rule h is daily (ADR 0018 clause 2): due when no retro record is dated today, the UTC day
    // of `now` and of the record commit's `%ct` (never a 24-hour age, and never the local clock),
    // or on an incident after the newest record (today's terms, on a day that has one).
    let (today, dated) = (now.div_euclid(86_400), since.div_euclid(86_400));
    let why = if !has_record {
        Some("no retro record on origin/main".to_owned())
    } else if dated < today {
        Some(format!(
            "no retro record dated {} (newest: {from}, {})",
            crate::metrics::fmt_day(today),
            crate::metrics::fmt_day(dated)
        ))
    } else if let Some(c) = newer.iter().find(|c| c.subject.starts_with("Revert \"")) {
        Some(format!("incident: revert {} since {from}", short(c)))
    } else if alarm.is_some_and(|t| t > since) {
        Some(format!("incident: judge alarm since {from}"))
    } else if let Some((name, _)) = tags.iter().find(|(_, t)| *t > since) {
        Some(format!("incident: milestone tag {name} since {from}"))
    } else if blocked.len() >= BLOCKED_INCIDENT {
        let list: Vec<String> = blocked.iter().map(|n| format!("#{n}")).collect();
        Some(format!(
            "incident: {} issues labeled blocked since {from} ({})",
            blocked.len(),
            list.join(", ")
        ))
    } else {
        None
    };
    let why = why.filter(|why| !in_flight("retro", why, retro_pr));
    let p = why.map(|why| {
        pick(
            "retro due".to_owned(),
            &format!("h (retro due: {why})"),
            vec![
                RETRO_FILE.to_owned(),
                "cargo xtask metrics --index <main checkout>/ops/logs/index.tsv".to_owned(),
            ],
        )
    });
    Ok((p, notes))
}

/// The lines of `records.txt` as (path, UTC day of the path, text after `- Session: `). Every
/// line is checked, so a malformed one always fails, whatever is picked.
fn parse_records(text_: &str) -> Result<Vec<(&str, i64, &str)>, String> {
    let what = "records.txt";
    let mut out = Vec::new();
    for line in text_.lines().filter(|l| !l.is_empty()) {
        let (path, record) = line
            .split_once('\t')
            .ok_or_else(|| format!("{what}: no tab in {line:?}"))?;
        let day = path
            .strip_prefix(JOURNAL)
            .and_then(|r| r.split_once('/'))
            .filter(|(_, n)| n.ends_with(".md") && !n.contains('/'))
            .and_then(|(d, _)| crate::metrics::parse_date(d))
            .ok_or_else(|| format!("{what}: {path:?} is not {JOURNAL}YYYY-MM-DD/<name>.md"))?;
        let rest = record
            .strip_prefix(SESSION_LINE)
            .ok_or_else(|| format!("{what}: {record:?} is not a {SESSION_LINE:?} line"))?;
        out.push((path, day, rest));
    }
    Ok(out)
}

/// When the Planner last ran, from `records.txt`'s `- Session: planner` lines (the first word
/// `planner`, so `planner due` counts too): `(today, week)`, whether one is in a journal file
/// dated `today` (ADR 0011 §1, the Planner's bound) and whether one is dated from `today - 6`
/// to `today` (step 8's 7-day trigger).
fn planner_ran(records: &[(&str, i64, &str)], today: i64) -> (bool, bool) {
    let (mut ran, mut week) = (false, false);
    for (_, day, rest) in records {
        if rest.split_whitespace().next() == Some("planner") {
            ran |= *day == today;
            // Both are days of years 0000–9999 at most, so `today - day` never saturates.
            week |= *day <= today && today.saturating_sub(*day) < RECORD_DAYS;
        }
    }
    (ran, week)
}

/// The most Planner sessions a UTC day: the first run and at most two reruns (ADR 0015 §2).
const PLANNER_RUNS: usize = 3;

/// The minute of the day in a journal file name's `HHMM-` start (ops/tick/record.md), `None`
/// unless it starts with four digits forming a valid time (`HH` < 24, `MM` < 60) and a `-`.
fn record_minute(name: &str) -> Option<i64> {
    let [h1, h2, m1, m2, b'-', ..] = *name.as_bytes() else {
        return None;
    };
    if ![h1, h2, m1, m2].iter().all(u8::is_ascii_digit) {
        return None;
    }
    // Each is an ASCII digit, so `c - b'0'` is 0–9 and no step below fails.
    let d = |c: u8| i64::from(c.saturating_sub(b'0'));
    let two = |a: u8, b: u8| d(a).checked_mul(10)?.checked_add(d(b));
    let (h, m) = (two(h1, h2)?, two(m1, m2)?);
    if h < 24 && m < 60 {
        h.checked_mul(60)?.checked_add(m)
    } else {
        None
    }
}

/// Today's Planner runs (ADR 0015 §2–3): the distinct journal files dated `today` that hold a
/// `- Session: planner…` record (one file on two refs counts once), and the time from which an
/// issue is new: the end of the minute in the newest file's name, as `YYYY-MM-DDTHH:MM:SSZ`.
/// `None` when no file is dated today, or when one has no valid time in its name: that reads as
/// the end of its day, so no issue is new.
fn planner_today(records: &[(&str, i64, &str)], today: i64) -> (usize, Option<String>) {
    let files: std::collections::BTreeSet<&str> = records
        .iter()
        .filter(|(_, day, rest)| *day == today && rest.split_whitespace().next() == Some("planner"))
        .map(|(path, _, _)| *path)
        .collect();
    let mut newest: Option<i64> = None;
    for path in &files {
        let name = path.rsplit('/').next().unwrap_or_default();
        match record_minute(name) {
            Some(m) => newest = Some(newest.map_or(m, |n| n.max(m))),
            None => return (files.len(), None),
        }
    }
    // Checked: `today` is a day of the years 1970–9999 and `m` < 1440, so it fits.
    let from = newest.and_then(|m| {
        today
            .checked_mul(86_400)?
            .checked_add(m.checked_add(1)?.checked_mul(60)?)
    });
    (files.len(), from.map(iso))
}

/// The issue or PR a `- Session: ` record names when it is a *work record* (ADR 0027 clause
/// 2): exactly three words, the first `worker` or `qc`, the second not `design-window` (a merge
/// step), and the last `#<digits>` or an issue or PR URL of this repository
/// (`https://github.com/jacobdam/jpdf3/issues/<digits>` or `…/pull/<digits>`, then anything
/// after a `#`), as `worker owner-comment` records name an owner comment. Owner instructions
/// (`worker owner-…`) count; Design, Planner, audit, retro, owner-feed routing and records that
/// name nothing (`worker main-red`, a leftover worktree, an interactive `none (…)`) don't.
fn work_target(rest: &str) -> Option<u64> {
    let words: Vec<&str> = rest.split_whitespace().collect();
    let [kind, step, last] = words.as_slice() else {
        return None;
    };
    if !matches!(*kind, "worker" | "qc") || *step == "design-window" {
        return None;
    }
    named_number(last)
}

/// The issue or PR number a pick's or record's last word names: `#<digits>`, or an issue or PR
/// URL of this repository (`…/issues/<digits>` or `…/pull/<digits>`, then anything after a
/// `#`); `None` for anything else.
fn named_number(last: &str) -> Option<u64> {
    let digits = match last.strip_prefix('#') {
        Some(d) => d,
        None => {
            let path = last.strip_prefix(REPO_URL)?;
            let path = path
                .strip_prefix("issues/")
                .or_else(|| path.strip_prefix("pull/"))?;
            path.split('#').next().unwrap_or_default()
        }
    };
    if digits.is_empty() || digits.len() > 19 || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// Which share a work record fills (ADR 0027 clause 2), by the `area:` kind of its issue.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    Product,
    Ops,
}

/// The kind of every `area:<name>` label of `ops/areas.toml`.
fn area_kinds(
    areas: &[crate::issue_lint::Area],
) -> std::collections::BTreeMap<String, crate::issue_lint::Kind> {
    areas
        .iter()
        .map(|a| (format!("area:{}", a.name), a.kind))
        .collect()
}

/// The side of an issue with these labels: the kind of its one listed `area:` label; `None`
/// when it has none, or more than one (issue-lint reports both).
fn side_of(
    labels: &[String],
    kinds: &std::collections::BTreeMap<String, crate::issue_lint::Kind>,
) -> Option<Side> {
    let mut found = labels.iter().filter_map(|l| kinds.get(l));
    match (found.next(), found.next()) {
        (Some(crate::issue_lint::Kind::Product), None) => Some(Side::Product),
        (Some(crate::issue_lint::Kind::Process), None) => Some(Side::Ops),
        _ => None,
    }
}

/// How many of the four `Ops` labels an issue carries (ADR 0027 clause 4: exactly one).
fn ops_label_count(labels: &[String]) -> usize {
    OPS_LABELS.iter().filter(|l| has_label(labels, l)).count()
}

/// The `ops-sev:*` labels of an issue.
fn ops_sevs(labels: &[String]) -> Vec<&str> {
    labels
        .iter()
        .map(String::as_str)
        .filter(|l| l.starts_with("ops-sev:"))
        .collect()
}

/// The Ops queue's rank of an `Ops` issue (ADR 0027 clause 4): 0 for `ops-security` with
/// exactly `ops-sev:high`, 1 for `ops-tier:1`, 2 for `ops-tier:2`; `None` (never step 10's) for
/// `ops-tier:3`, any other `ops-sev:*`, or a set that isn't exactly one of the four labels.
fn ops_rank(labels: &[String]) -> Option<u8> {
    if ops_label_count(labels) != 1 {
        return None;
    }
    if has_label(labels, "ops-security") {
        return (ops_sevs(labels) == ["ops-sev:high"]).then_some(0);
    }
    if has_label(labels, "ops-tier:1") {
        Some(1)
    } else if has_label(labels, "ops-tier:2") {
        Some(2)
    } else {
        None
    }
}

/// An `all-issues.json` entry's milestone title (`None` without one) and labels.
struct IssueMeta {
    milestone: Option<String>,
    labels: Vec<String>,
}

/// The milestone and labels of every issue in `all-issues.json`, open or closed (ADR 0027
/// clause 2 classes a record by its issue's labels whether the issue is open or closed).
fn issue_meta(text_: &str) -> Result<std::collections::BTreeMap<u64, IssueMeta>, String> {
    let what = "all-issues.json";
    let v = parse_list(text_, what)?;
    let mut out = std::collections::BTreeMap::new();
    for i in list(&v, what)? {
        let milestone = match field(i, "milestone", what)? {
            Value::Null => None,
            m => Some(text(m, "title", what)?.to_owned()),
        };
        out.insert(
            number(i, "number", what)?,
            IssueMeta {
                milestone,
                labels: labels(i, what)?,
            },
        );
    }
    Ok(out)
}

/// The work records of `records` as (side, issue), oldest first: ordered by path (a journal
/// file's name starts with its UTC time; lines of one file keep their order), each (path,
/// text) pair once. A record naming a PR in `prs` counts as the issue its first `Closes #N`
/// links; one whose issue isn't in `meta`, has no single listed `area:` label, or whose PR links
/// none is left out.
fn work_records(
    records: &[(&str, i64, &str)],
    prs: &[Pr],
    meta: &std::collections::BTreeMap<u64, IssueMeta>,
    kinds: &std::collections::BTreeMap<String, crate::issue_lint::Kind>,
) -> Vec<(Side, u64)> {
    let mut sorted: Vec<(&str, &str)> = records.iter().map(|(p, _, r)| (*p, *r)).collect();
    // Stable, so lines of one file keep their order.
    sorted.sort_by_key(|(p, _)| *p);
    let mut seen = std::collections::BTreeSet::new();
    sorted
        .into_iter()
        .filter(|pair| seen.insert(*pair))
        .filter_map(|(_, r)| {
            let n = work_target(r)?;
            let issue = match prs.iter().find(|p| p.number == n) {
                Some(p) => linked_issue(&p.body)?,
                None => n,
            };
            Some((side_of(&meta.get(&issue)?.labels, kinds)?, issue))
        })
        .collect()
}

/// The split's reading (ADR 0027 clause 1): `n` work records in the window, `o` of them Ops,
/// and whether `Ops` is due: `o × (product + ops) < n × ops`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Split {
    n: usize,
    o: usize,
    ops_due: bool,
}

fn split(work: &[(Side, u64)], cap: crate::issue_lint::Capacity) -> Split {
    let window = usize::try_from(cap.window).unwrap_or(usize::MAX);
    let newest = work.iter().rev().take(window);
    let n = newest.clone().count();
    let o = newest.filter(|(s, _)| *s == Side::Ops).count();
    // n and o are at most `window` (≤ 100) and the share at most 200: no overflow.
    let wide = |x: usize| u64::try_from(x).unwrap_or(u64::MAX);
    let lhs = wide(o).saturating_mul(u64::from(cap.product.saturating_add(cap.ops)));
    let rhs = wide(n).saturating_mul(u64::from(cap.ops));
    Split {
        n,
        o,
        ops_due: lhs < rhs,
    }
}

/// The work-mix reading (ADR 0011 §3 as ADR 0027 clause 8 reads it): how many of the newest
/// `MIX_WINDOW` work records are milestone work.
#[derive(Debug, PartialEq, Eq)]
enum Mix {
    /// Fewer than `MIX_WINDOW` work records (this many).
    Few(usize),
    /// No current milestone, so no milestone work.
    NoMilestone,
    /// This many of the `MIX_WINDOW` work records are milestone work.
    Measured(usize),
}

impl Mix {
    /// Below the budget: `counted / MIX_WINDOW < MIX_PERCENT / 100`, in whole numbers.
    fn below(&self) -> bool {
        matches!(self, Mix::Measured(c) if c.saturating_mul(100) < MIX_PERCENT * MIX_WINDOW)
    }

    fn note(&self) -> String {
        match self {
            Mix::Few(n) => {
                format!("work mix: not measured ({n} of the {MIX_WINDOW} work records it needs)")
            }
            Mix::NoMilestone => "work mix: not measured (no current milestone)".to_owned(),
            Mix::Measured(c) => format!(
                "work mix: {c} of the last {MIX_WINDOW} work records on milestone work ({}%; budget {MIX_PERCENT}%)",
                c.saturating_mul(100) / MIX_WINDOW
            ),
        }
    }
}

/// The work mix (ADR 0027 clause 8): of the newest `MIX_WINDOW` work records, those on a
/// product-area issue whose milestone is `current`.
fn work_mix(
    work: &[(Side, u64)],
    current: Option<&str>,
    meta: &std::collections::BTreeMap<u64, IssueMeta>,
) -> Mix {
    let Some(current) = current else {
        return Mix::NoMilestone;
    };
    if work.len() < MIX_WINDOW {
        return Mix::Few(work.len());
    }
    Mix::Measured(
        work.iter()
            .rev()
            .take(MIX_WINDOW)
            .filter(|(s, n)| {
                *s == Side::Product
                    && meta
                        .get(n)
                        .is_some_and(|m| m.milestone.as_deref() == Some(current))
            })
            .count(),
    )
}

/// The milestone that `ops/QUEUE.md` plans: the text after `Milestone: ` on its first line
/// starting that way, trimmed. `None` when the file or the line is missing (no plan).
fn plan_milestone(queue: Option<&str>) -> Option<&str> {
    queue?
        .lines()
        .find_map(|l| l.strip_prefix(MILESTONE_LINE))
        .map(str::trim)
}

/// The labels of open issue `n` in `issues.json` (none when it isn't there: closed).
fn issue_labels(issues: &[Issue], n: u64) -> &[String] {
    issues
        .iter()
        .find(|i| i.number == n)
        .map(|i| i.labels.as_slice())
        .unwrap_or_default()
}

/// Step 3's failing-own-PR test (rule c), shared with step 1's routed PRs so the two terms
/// can't drift (ADR 0020 invariant 3, Enforcement 2; #686): open and failing (CI, a conflict,
/// or no `ai-review` success on its head), not held, not on an `owner/` branch, not
/// `needs-design`, no skip label on the PR, and none on the issue it closes, except that a
/// design PR that is not a draft isn't parked by that issue's `owner-todo`: it is its 24-hour
/// window's own (#372: else no step picks a design PR that conflicts in its window).
fn own_pr_due(p: &Pr, issues: &[Issue]) -> bool {
    p.open
        && p.failing
        && !skipped(&p.labels)
        && !p.parked()
        && !p.needs_design()
        && linked_issue(&p.body).is_none_or(|n| {
            let l = issue_labels(issues, n);
            if p.design_label() && !p.draft {
                !window_parked(l)
            } else {
                !skipped(l)
            }
        })
}

/// The brief's `Load:` list for a session on own PR `p` (step 3's `own-pr`, step 1's
/// `owner-routed #<PR>`): the PR, its checks and its linked issue. Each caller ends the list
/// with `pr_type_files`.
fn own_pr_load(p: &Pr) -> Vec<String> {
    let mut load = vec![
        format!("gh pr view {} --comments", p.number),
        format!("gh pr checks {}", p.number),
    ];
    load.extend(linked_issue(&p.body).map(view_issue));
    load
}

/// The session type files of an issue's work (ADR 0028 clause 3), by the label that
/// `routes::kind` reads: Design: product (with the design window step its later
/// `docs/PRODUCT.md` PR merges by, as `design product #N` has), Design: technical, else a
/// worker's.
fn issue_type_files(labels: &[String]) -> Vec<String> {
    match routes::kind(labels) {
        "design" => vec![PRODUCT_FILE.to_owned(), window_step()],
        "design-technical" => vec![TECH.to_owned()],
        _ => vec![WORKER_FILE.to_owned()],
    }
}

/// A Planner PR's title: `Planner YYYY-MM-DD:` (ops/tick/planner.md step 6).
fn planner_title(title: &str) -> bool {
    title.strip_prefix("Planner ").is_some_and(|t| {
        let b = t.as_bytes();
        b.len() > 10
            && b.get(10) == Some(&b':')
            && b.iter().take(10).enumerate().all(|(i, c)| {
                if i == 4 || i == 7 {
                    *c == b'-'
                } else {
                    c.is_ascii_digit()
                }
            })
    })
}

/// The session type files of work on PR `p` (ADR 0028 clause 3), by its linked open issue. A
/// PR labeled `design` is a Design: product PR when that issue is labeled `design-product`,
/// else a design ADR PR; with no linked open issue it gets both design files (the scheduler
/// reads no PR's changed files). Any other PR: an `audit` or `retro` issue's gets that file, a
/// Planner PR (titled `Planner YYYY-MM-DD: …`, ops/tick/planner.md step 6) planner.md, else a
/// worker's: a records PR or a rule b fix or revert also closes nothing (R2.1 of PR #826).
fn pr_type_files(p: &Pr, issues: &[Issue]) -> Vec<String> {
    let linked = linked_issue(&p.body);
    let issue = linked.and_then(|n| issues.iter().find(|i| i.number == n));
    if !has_label(&p.labels, DESIGN_LABEL) {
        let file = match issue {
            Some(i) if has_label(&i.labels, "audit") => AUDIT_FILE,
            Some(i) if has_label(&i.labels, "retro") => RETRO_FILE,
            _ if planner_title(&p.title) => PLANNER_FILE,
            _ => WORKER_FILE,
        };
        return vec![file.to_owned()];
    }
    match issue {
        // A later `docs/PRODUCT.md` PR merges by the design window.
        Some(i) if has_label(&i.labels, PRODUCT_LABEL) => {
            vec![PRODUCT_FILE.to_owned(), window_step()]
        }
        Some(_) => vec![TECH.to_owned()],
        None => vec![TECH.to_owned(), PRODUCT_FILE.to_owned()],
    }
}

/// [`choose_pick`]'s pick with its lesson files added at the end of its `Load:` list, each
/// once (ADR 0028 clause 4, `lessons`), so no line the pick listed moves.
fn choose(inp: &Inputs) -> Result<(Pick, Vec<String>), String> {
    let (mut p, notes) = choose_pick(inp)?;
    let prs = parse_prs(&inp.prs)?;
    let meta = issue_meta(&inp.all_issues)?;
    let (areas, _) =
        crate::issue_lint::parse_config(&inp.areas).map_err(|e| format!("{AREAS}: {e}"))?;
    for f in lessons::files(&p.first, &prs, &meta, &areas) {
        if !p.load.contains(&f) {
            p.load.push(f);
        }
    }
    Ok((p, notes))
}

/// The pick and the brief's notes.
fn choose_pick(inp: &Inputs) -> Result<(Pick, Vec<String>), String> {
    let mut prs = parse_prs(&inp.prs)?;
    let held = held_prs(&inp.holds)?;
    for p in &mut prs {
        p.held = p.open && held.contains(&p.number);
    }
    let commands = newest_commands(&inp.holds)?;
    let ready_at = ready_times(&inp.design_ready)?;
    let triaged = triage_times(&inp.holds)?;
    let pushed = pushes::parse(&inp.design_ready)?;
    let approved = approvals(&inp.holds)?;
    let issues = parse_issues(&inp.issues)?;
    let (red, nightly_red) = main_red(&inp.runs, inp.nightly_jobs.as_deref())?;
    let now = unix(&inp.now, "now.txt")?;
    let alarm = inp
        .alarm
        .as_deref()
        .map(|t| unix(t.trim(), "judge-alarm-since"))
        .transpose()?;
    let milestone = current_milestone(&inp.milestones)?;
    let records = parse_records(&inp.records)?;
    let (planned, planned_week) = planner_ran(&records, now.div_euclid(86_400));
    // ADR 0027: the areas' kinds, the `[capacity]` table, the work records, the work mix and the
    // split; parsed whatever is picked, so a broken input always fails.
    let (areas, capacity) =
        crate::issue_lint::parse_config(&inp.areas).map_err(|e| format!("{AREAS}: {e}"))?;
    let capacity =
        capacity.ok_or_else(|| format!("{AREAS}: no [capacity] table (ADR 0027 clause 1)"))?;
    let kinds = area_kinds(&areas);
    let meta = issue_meta(&inp.all_issues)?;
    let work = work_records(&records, &prs, &meta, &kinds);
    let mix = work_mix(&work, milestone.as_deref(), &meta);
    let reading = split(&work, capacity);
    let in_flight = |n: u64| prs.iter().any(|p| p.open && links(&p.body, n));
    let workable = |i: &&Issue| !skipped(&i.labels) && !in_flight(i.number);
    let labels_of = |n: u64| issue_labels(&issues, n);

    // ADR 0011 §7: the window starts at the latest of the PR marked ready, its last
    // `ai-review` success and the owner's last `/release`; at exactly 24 hours it has passed.
    // The success counts from the triage comment it links when that is one of this PR's
    // (#373): a success re-posted on a record-only update links the same comment, so the
    // window keeps its start; else from the status itself (the safe side: a restart).
    // `now` is in the years 1970–9999 (`unix`), so this can't overflow; before 1970-01-02
    // the cutoff is the epoch, which no GitHub time precedes.
    let cutoff = iso(now.saturating_sub(DESIGN_WINDOW).max(0));
    let window: Vec<(&Pr, bool)> = prs
        .iter()
        .filter(|p| {
            p.design_label()
                && !p.draft
                && !p.auto_merge
                && !p.failing
                && !p.parked()
                && !skipped(&p.labels)
                // Its issue's `owner-todo` is the window's own; `blocked` or `deferred`
                // there stops the merge (the safe side, PR #333 R1.3).
                && !linked_issue(&p.body).is_some_and(|n| window_parked(labels_of(n)))
        })
        .filter_map(|p| {
            // No entry: its ready time is unknown, so it is never picked (the safe side;
            // live, every open agent design PR gets one).
            let ready = ready_at.get(&p.number)?;
            let ready = ready.clone().unwrap_or_else(|| p.created.clone());
            let release = commands
                .iter()
                .find(|(n, _, hold)| *n == p.number && !hold)
                .map(|(_, at, _)| at.clone());
            // Not failing implies an `ai-review` success on the head; `review` is checked
            // anyway, so a PR without its time is never picked.
            let review = p.review.as_ref()?;
            // #631: the triage counts only when every push at or after it is a record
            // change (GitHub's push times, so a re-post after another push can't keep it).
            let reviewed = review
                .target
                .as_ref()
                .and_then(|u| triaged.get(&(p.number, u.clone())))
                .filter(|t| pushes::records_since(pushed.get(&p.number), t))
                .unwrap_or(&review.started)
                .clone();
            // #372: the owner's newest command is an `/approve` at or after the review it
            // saw, so it covers the reviewed content. A record-only re-post links the same
            // triage, so it keeps the approval; a new round's triage, later, ends it, and so
            // does any other push after the triage (#631: the review then counts from the
            // status's own time, after the push).
            if approved.get(&p.number).is_some_and(|(a, _)| *a >= reviewed) {
                return Some((p, true));
            }
            [Some(ready), Some(reviewed), release]
                .into_iter()
                .flatten()
                .all(|t| t <= cutoff)
                .then_some((p, false))
        })
        .collect();
    // Step 1 leaves an approval that counts to this term (#372, PR #376 R1.1).
    let approve_urls: Vec<String> = window
        .iter()
        .filter(|(_, by_approval)| *by_approval)
        .filter_map(|(p, _)| approved.get(&p.number).map(|(_, u)| u.clone()))
        .collect();

    // Step 1 leaves out an owner item parked after its pick (#667 ask 1, #679).
    let parked = parked::parked(&parse_feed(&inp.feed)?, &prs, &issues, &inp.parked)?;
    let (mut chosen, route_notes) = step1(inp, &prs, &issues, &approve_urls, &parked, now)?;
    // Step 1's repeat-pick alarm (#667 ask 2, #680): the same item twice before, unchanged.
    let mut repeat_note = None;
    if let Some(p) = chosen.take() {
        let (p, note) = repeat::check(
            p,
            inp.picks.as_deref(),
            &parse_feed(&inp.feed)?,
            &issues,
            &prs,
        );
        chosen = Some(p);
        repeat_note = note;
    }
    if chosen.is_none() && alarm.is_none() {
        chosen = red.map(|id| {
            pick(
                format!("worker main-red run {id}"),
                "b (main is red; infra failure → rerun, real failure → fix)",
                vec![
                    format!("gh run view {id} --log-failed"),
                    format!("gh run download {id} -n judge-report"),
                    WORKER_FILE.to_owned(),
                ],
            )
        });
    }
    if chosen.is_none() {
        chosen = prs.iter().find(|p| own_pr_due(p, &issues)).map(|p| {
            pick(
                format!("worker own-pr #{}", p.number),
                "c (own open PR failing CI, in conflict with its base, or without ai-review success on its head)",
                {
                    let mut load = own_pr_load(p);
                    load.extend(pr_type_files(p, &issues));
                    load
                },
            )
        });
    }
    if chosen.is_none() {
        chosen = issues
            .iter()
            .filter(workable)
            .find(|i| has_label(&i.labels, "bug") && i.title.starts_with("next-session: "))
            .map(|i| {
                pick(
                    format!("worker scheduler-bug #{}", i.number),
                    "c (the scheduler's own bug issue, ADR 0011 §2 Failure)",
                    vec![
                        view_issue(i.number),
                        "specs/tooling/next-session.md".to_owned(),
                        "xtask/src/next_session.rs".to_owned(),
                        WORKER_FILE.to_owned(),
                    ],
                )
            });
    }
    // #896 (owner instruction on #894, items 1-4): one pick for every due design PR, lowest
    // number (oldest) first, at most `WINDOW_ITEMS`; the first line names the first, so the
    // pick log, the work mix and the lesson rule read it as before.
    let mut window_notes: Vec<String> = Vec::new();
    if let (None, Some((first, _))) = (&chosen, window.first()) {
        let due: Vec<(&Pr, bool)> = window.iter().take(WINDOW_ITEMS).copied().collect();
        let mut load = Vec::new();
        for (p, _) in &due {
            load.push(format!("gh pr view {} --comments", p.number));
            // Two PRs closing one issue list it once, after the first.
            if let Some(i) = linked_issue(&p.body).map(view_issue)
                && !load.contains(&i)
            {
                load.push(i);
            }
        }
        load.push(window_step());
        // This pick reads one step, not the file to its `Next:` line, and records.
        load.push(RECORD_FILE.to_owned());
        if due.len() > 1 {
            for (p, approved) in &due {
                window_notes.push(format!(
                    "design window due: PR #{} ({})",
                    p.number,
                    if *approved {
                        "approved by the owner's /approve"
                    } else {
                        "past its 24-hour window"
                    }
                ));
            }
        }
        if window.len() > WINDOW_ITEMS {
            window_notes.push(format!(
                "design window: due design PRs not listed: {}; they wait for the next design-window pick (at most {WINDOW_ITEMS} per brief, #896)",
                window.len().saturating_sub(WINDOW_ITEMS)
            ));
        }
        let rule = match due.as_slice() {
            [(_, true)] => {
                "c (own design PR approved by the owner's /approve, ADR 0011 §7: enable auto-merge, remove owner-todo from its issue)"
            }
            [(_, false)] => {
                "c (own design PR past its 24-hour window, ADR 0011 §7: enable auto-merge, remove owner-todo from its issue)"
            }
            _ => {
                "c (own design PRs past their 24-hour window or approved by the owner's /approve, ADR 0011 §7: for each listed PR, enable auto-merge, remove owner-todo from its issue; one records PR, #896)"
            }
        };
        chosen = Some(pick(
            format!("worker design-window #{}", first.number),
            rule,
            load,
        ));
    }
    if chosen.is_none() {
        let rank = |i: &Issue| {
            let security = has_label(&i.labels, "security");
            let sev = |s: &str| has_label(&i.labels, s);
            // The ops track (ADR 0027 clause 7): an active bypass, or an issue not yet graded
            // (`ops-security` without exactly one `ops-sev:*`, or an `ops-sev:*` without it).
            let ops = has_label(&i.labels, "ops-security");
            let ops_sev = ops_sevs(&i.labels);
            let ops_critical = ops && ops_sev == ["ops-sev:critical"];
            let ops_ungraded = (ops && ops_sev.len() != 1) || (!ops && !ops_sev.is_empty());
            if ((security || has_label(&i.labels, "crash")) && sev("sev:critical")) || ops_critical
            {
                Some(0)
            } else if (security && !i.labels.iter().any(|l| l.starts_with("sev:"))) || ops_ungraded
            {
                Some(1)
            } else if has_label(&i.labels, "crash") || (security && sev("sev:high")) {
                Some(2)
            } else {
                None
            }
        };
        chosen = issues
            .iter()
            .filter(workable)
            .filter_map(|i| rank(i).map(|r| (r, i.number)))
            .min()
            .map(|(_, n)| {
                pick(
                    format!("worker crash-security #{n}"),
                    "d (crash, security sev:critical/sev:high or without a sev:* label, or ops-security ops-sev:critical or not yet graded)",
                    vec![
                        view_issue(n),
                        "ops/adr/0009-security-severity-and-release-gates.md".to_owned(),
                        ADR_CAPACITY.to_owned(),
                        WORKER_FILE.to_owned(),
                    ],
                )
            });
    }
    if chosen.is_none() {
        chosen = issues
            .iter()
            .filter(workable)
            .find(|i| has_label(&i.labels, "flaky"))
            .map(|i| {
                pick(
                    format!("worker flaky #{}", i.number),
                    "e (flaky test; fix within 5 sessions)",
                    vec![view_issue(i.number), WORKER_FILE.to_owned()],
                )
            });
    }
    if chosen.is_none() {
        chosen = issues
            .iter()
            .filter(workable)
            .find(|i| nightly_finding(i))
            .map(|i| {
                pick(
                    format!("worker nightly #{}", i.number),
                    "e (a nightly finding: a bug or perf issue that cargo xtask nightly filed)",
                    vec![
                        view_issue(i.number),
                        "specs/tooling/nightly.md item 16".to_owned(),
                        WORKER_FILE.to_owned(),
                    ],
                )
            });
    }
    let mut branches: Vec<&str> = inp
        .worktrees
        .lines()
        .filter_map(|l| l.strip_prefix("branch refs/heads/"))
        .filter(|b| b.starts_with("t/"))
        .collect();
    branches.sort_unstable();
    let mut notes: Vec<String> = repeat_note.into_iter().collect();
    notes.extend(window_notes);
    notes.extend(route_notes);
    for p in parked
        .iter()
        .filter(|p| p.created >= inp.floor && !approve_urls.contains(&p.url))
    {
        notes.push(format!(
            "owner item {} left out of rule a: #{} was labeled {} at {}, after the item and its picked up reply, with no owner text since; new owner text on #{} or its PR brings it back (#667)",
            p.url, p.on, p.label, p.since, p.on
        ));
    }
    for p in prs.iter().filter(|p| p.held) {
        notes.push(format!(
            "PR #{} is on the owner's /hold (no /release after it): step 3 doesn't pick it",
            p.number
        ));
    }
    for p in prs.iter().filter(|p| p.open && p.owner_branch()) {
        notes.push(format!(
            "PR #{} is the owner's own change (an owner/ branch, AUTOMATION.md §6.1): step 3 doesn't pick it",
            p.number
        ));
    }
    if let Some(id) = nightly_red {
        notes.push(format!(
            "nightly run {id} failed only in {NIGHTLY_JOB}, with exit 4 (a failed limits case; {VERDICT_JOB} passed): not main red; its findings are filed as issues (steps 4 and 5)"
        ));
    }
    if alarm.is_some() {
        notes.push(format!(
            "judge alarm active ({ALARM_FILE} exists): step 2 skipped{}",
            if red.is_some() { ", main is red" } else { "" }
        ));
    }
    for b in &branches {
        let done: Vec<String> = prs
            .iter()
            .filter(|p| p.branch == *b)
            .map(|p| format!("#{}", p.number))
            .collect();
        if !done.is_empty() && !prs.iter().any(|p| p.branch == *b && p.open) {
            notes.push(format!(
                "worktree on {b}: its PRs ({}) are merged or closed; remove it",
                done.join(", ")
            ));
        }
    }
    if chosen.is_none() {
        chosen = branches
            .iter()
            .find(|b| !prs.iter().any(|p| p.branch == **b))
            .map(|b| {
                pick(
                    format!("worker leftover-worktree {b}"),
                    "f (a worktree whose branch has no PR: resume it if valuable, else remove it)",
                    vec![
                        format!("git log --oneline origin/main..{b}"),
                        "git worktree list".to_owned(),
                        WORKER_FILE.to_owned(),
                    ],
                )
            });
    }
    // Step 6 (#275; ADR 0011 §2, ops/tick/design-technical.md): a Design: technical session on an open agent PR
    // labeled `needs-design`, then on an open issue labeled `design` and `ready`. Skip labels
    // count on the PR and its linked issue, as in step 3; a held or `owner/` PR waits for the
    // owner (ops/tick/record.md).
    if chosen.is_none() {
        chosen = prs
            .iter()
            .filter(|p| p.needs_design() && !skipped(&p.labels) && !p.parked())
            .find(|p| linked_issue(&p.body).is_none_or(|n| !skipped(labels_of(n))))
            .map(|p| {
                let mut load = vec![format!("gh pr view {} --comments", p.number)];
                if let Some(n) = linked_issue(&p.body) {
                    load.push(view_issue(n));
                    load.push(format!(
                        "gh pr list --state all --search '\"Closes #{n}\" in:body'"
                    ));
                }
                let side = linked_issue(&p.body).and_then(|n| side_of(labels_of(n), &kinds));
                load.extend(design_load(side));
                // A Design: product PR's escalation hands it back to that file (step 6).
                if linked_issue(&p.body).is_none_or(|n| has_label(labels_of(n), PRODUCT_LABEL)) {
                    load.push(PRODUCT_FILE.to_owned());
                }
                pick(
                    format!("design-technical needs-design #{}", p.number),
                    "step 6 (a PR escalated to design, ops/tick/review.md step 6: one design output, ops/tick/design-technical.md)",
                    load,
                )
            });
    }
    if chosen.is_none() {
        chosen = issues
            .iter()
            .filter(workable)
            .find(|i| has_label(&i.labels, "design") && has_label(&i.labels, "ready"))
            .map(|i| {
                let mut load = vec![view_issue(i.number)];
                load.extend(design_load(side_of(&i.labels, &kinds)));
                pick(
                    format!("design-technical design-issue #{}", i.number),
                    "step 6 (a ready design issue: an ADR or principle, or one owner question, ops/tick/design-technical.md)",
                    load,
                )
            });
    }
    // Step 7 runs whatever is picked and parses all its inputs before it returns, so a broken
    // input always fails.
    // An open agent PR whose linked issue is open and labeled `audit` or `retro` is doing that
    // slot already (#282), whatever its checks say: a failing one is step 3's, or skipped as the
    // owner's turn. Lowest number first.
    let slot_pr = |label: &str| {
        prs.iter()
            .filter(|p| p.open)
            .find(|p| linked_issue(&p.body).is_some_and(|n| has_label(labels_of(n), label)))
            .map(|p| p.number)
    };
    let (seven, seven_notes) = step7(inp, now, alarm, slot_pr("audit"), slot_pr("retro"))?;
    notes.extend(seven_notes);
    if chosen.is_none() {
        chosen = seven;
    }
    // Step 8: the Planner is due (ADR 0011 §1) when the current milestone has no plan in
    // ops/QUEUE.md on origin/main, or no Planner record is dated in the last 7 UTC days; at most
    // once a day.
    // The close term (#526) holds even after today's Planner runs: it is bounded by the
    // events it names (`close`), not by the day.
    let log = parse_log(&inp.main_log)?;
    let closes = close::closes(&inp.all_issues)?;
    let nightlies = close::nightlies(&inp.runs)?;
    let closing = match &milestone {
        Some(m) => close::due(&close::Inputs {
            milestone: m,
            issues: &issues,
            closes: &closes,
            nightlies: &nightlies,
            log: &log,
            owner_open: &inp.owner_open,
            records: &records,
        })?,
        None => None,
    };
    if chosen.is_none() && (!planned || closing.is_some()) {
        let mut why = Vec::new();
        if !planned
            && let Some(m) = &milestone
            && plan_milestone(inp.queue.as_deref()) != Some(m.as_str())
        {
            // The file's text is not printed (Security: no file or issue text in the brief).
            why.push(match inp.queue {
                None => format!("{QUEUE} is missing on origin/main or unreadable"),
                Some(_) => format!("{QUEUE} on origin/main doesn't plan the current milestone {m}"),
            });
        }
        if !planned && !planned_week {
            why.push("no Session: planner record is dated in the last 7 UTC days".to_owned());
        }
        if !planned
            && let Mix::Measured(c) = mix
            && mix.below()
        {
            why.push(format!(
                "the work mix is below {MIX_PERCENT}%: {c} of the last {MIX_WINDOW} work records on milestone work"
            ));
        }
        let mut load = vec![
            PLANNER_FILE.to_owned(),
            QUEUE.to_owned(),
            "PLAN.md §8".to_owned(),
            window_step(),
        ];
        if let Some((reason, notice)) = &closing {
            why.push(reason.clone());
            load.push("docs/milestones/_TEMPLATE.md".to_owned());
            if let Some(n) = notice {
                load.push(view_issue(*n));
            }
        }
        if !why.is_empty() {
            chosen = Some(pick(
                "planner due".to_owned(),
                &format!("j (the Planner is due: {})", why.join("; ")),
                load,
            ));
        }
    }
    // Step 8, after the Planner: Design: product (ADR 0011 §1, ops/tick/design-product.md). Off while an
    // open agent PR links an open `design-product` issue (one product PR at a time, as #282
    // does for audits); `docs/PRODUCT.md` missing on origin/main → v1, else the lowest
    // `design-product` issue labeled `ready`, without a skip label, with its dependencies
    // closed (step 10's test). An in-flight one is already covered by the slot rule.
    let product_pr = slot_pr(PRODUCT_LABEL);
    let has_doc = on_main(&log, PRODUCT_DOC);
    let open = |n: u64| issues.iter().any(|i| i.number == n);
    // An open `design-product` issue is workable without a skip label and with its
    // dependencies closed (step 10's test); in flight is the slot rule's.
    let product_issues: Vec<&Issue> = issues
        .iter()
        .filter(|i| has_label(&i.labels, PRODUCT_LABEL))
        .collect();
    let workable_product =
        |i: &&&Issue| !skipped(&i.labels) && !dependencies(&i.body).into_iter().any(open);
    let issue_load = |n: u64, doc: bool| {
        let mut l = vec![view_issue(n), PRODUCT_FILE.to_owned()];
        if doc {
            l.push(PRODUCT_DOC.to_owned());
        }
        l.extend(["PLAN.md §1, §4".to_owned(), "specs/journeys/".to_owned()]);
        // A later change to the file gets the design window (not v1, which the owner approves).
        if doc {
            l.push(window_step());
        }
        l
    };
    let product = if has_doc {
        product_issues
            .iter()
            .filter(workable_product)
            .find(|i| has_label(&i.labels, "ready"))
            .map(|i| {
                (
                    format!("#{}", i.number),
                    format!("a ready {PRODUCT_LABEL} issue"),
                    issue_load(i.number, true),
                )
            })
    } else {
        let why = format!("{PRODUCT_DOC} is not on origin/main");
        // v1's issues are the `design-product` ones without `ready` (ready ones are gap
        // issues for after v1, R4.2): the lowest is worked, one is filed when there is none,
        // and nothing is picked while any of them waits.
        let v1: Vec<&&Issue> = product_issues
            .iter()
            .filter(|i| !has_label(&i.labels, "ready"))
            .collect();
        let waiting = v1.iter().any(|i| !workable_product(i));
        match v1.first() {
            Some(i) if !waiting => Some((
                format!("v1 #{}", i.number),
                why,
                issue_load(i.number, false),
            )),
            // With a product PR open, the slot rule's note says why instead.
            _ if v1.is_empty() || product_pr.is_some() => Some((
                "v1".to_owned(),
                why,
                vec![
                    PRODUCT_FILE.to_owned(),
                    "PLAN.md §1, §4".to_owned(),
                    "specs/journeys/".to_owned(),
                ],
            )),
            _ => {
                notes.push(format!(
                    "Design: product due ({why}) but an open {PRODUCT_LABEL} issue without ready has a skip label or an open dependency: not picked"
                ));
                None
            }
        }
    };
    if let Some((reference, why, load)) = product {
        match product_pr {
            Some(n) => notes.push(format!(
                "Design: product due ({why}) but PR #{n} is open for it: not picked"
            )),
            None if chosen.is_none() => {
                chosen = Some(pick(
                    format!("design product {reference}"),
                    &format!("k (Design: product is due: {why})"),
                    load,
                ));
            }
            None => {}
        }
    }
    if chosen.is_none() {
        // Step 10 (ADR 0027, P16): every candidate is workable, ready, not claimed or queued
        // for design, with its dependencies closed.
        let ready: Vec<&Issue> = issues
            .iter()
            .filter(workable)
            .filter(|i| has_label(&i.labels, "ready"))
            .filter(|i| !NOT_READY_LABELS.iter().any(|l| has_label(&i.labels, l)))
            .filter(|i| !dependencies(&i.body).into_iter().any(open))
            .collect();
        let in_current = |i: &&Issue| milestone.is_some() && i.milestone == milestone;
        let side = |i: &&Issue| side_of(&i.labels, &kinds);
        // The product queue: the current milestone's product-area issues, `exit-path` first.
        let mut product_q: Vec<&Issue> = ready
            .iter()
            .copied()
            .filter(in_current)
            .filter(|i| side(i) == Some(Side::Product))
            .collect();
        product_q.sort_by_key(|i| (!has_label(&i.labels, EXIT_PATH), i.number));
        let exit_candidates = product_q
            .iter()
            .filter(|i| has_label(&i.labels, EXIT_PATH))
            .count();
        // The Ops queue: milestone `Ops`, `ops-sev:high`, then tier 1, then tier 2.
        let mut ops_q: Vec<(u8, &Issue)> = ready
            .iter()
            .copied()
            .filter(|i| i.milestone.as_deref() == Some(OPS_MILESTONE))
            .filter_map(|i| ops_rank(&i.labels).map(|r| (r, i)))
            .collect();
        ops_q.sort_by_key(|(r, i)| (*r, i.number));
        let numbers = format!(
            "n={} o={} product={} ops={} exit-path={exit_candidates}",
            reading.n,
            reading.o,
            product_q.len(),
            ops_q.len()
        );
        let share = format!(
            "{} of the newest {} work records are Ops, against a share of {} in {}",
            reading.o,
            reading.n,
            capacity.ops,
            capacity.product.saturating_add(capacity.ops)
        );
        let product_why = |i: &Issue| {
            if has_label(&i.labels, EXIT_PATH) {
                "the lowest-numbered exit-path issue"
            } else {
                "no exit-path issue is ready, so the lowest-numbered product issue"
            }
        };
        let ops_why = |r: u8| match r {
            0 => "the lowest-numbered ops-sev:high issue",
            1 => "no ops-sev:high issue is ready, so the lowest-numbered ops-tier:1 issue",
            _ => {
                "no ops-sev:high or ops-tier:1 issue is ready, so the lowest-numbered ops-tier:2 issue"
            }
        };
        let overridden = ready
            .iter()
            .copied()
            .filter(in_current)
            .find(|i| side(i) == Some(Side::Ops));
        let decided: Option<(&Issue, &str, String)> = if let Some(i) = overridden {
            Some((
                i,
                "override",
                format!(
                    "i (a ready process-area issue in the current milestone comes before the capacity split, ADR 0027 clause 5; {share})"
                ),
            ))
        } else {
            let product = product_q.first().copied();
            let ops = ops_q.first().copied();
            match (reading.ops_due, product, ops) {
                (true, _, Some((r, i))) => Some((
                    i,
                    "ops",
                    format!(
                        "i (capacity split, ADR 0027: {share}, so Ops is due: {})",
                        ops_why(r)
                    ),
                )),
                (true, Some(i), None) => Some((
                    i,
                    "product",
                    format!(
                        "i (capacity split, ADR 0027: {share}, so Ops is due, but the Ops queue is empty: {})",
                        product_why(i)
                    ),
                )),
                (false, Some(i), _) => Some((
                    i,
                    "product",
                    format!(
                        "i (capacity split, ADR 0027: {share}, so the product queue: {})",
                        product_why(i)
                    ),
                )),
                (false, None, Some((r, i))) => Some((
                    i,
                    "ops",
                    format!(
                        "i (capacity split, ADR 0027: {share}, so the product queue, but it is empty: {})",
                        ops_why(r)
                    ),
                )),
                (_, None, None) => None,
            }
        };
        chosen = decided.map(|(i, queue, rule)| {
            let mut load = vec![view_issue(i.number)];
            if queue != "product" {
                load.push(ADR_CAPACITY.to_owned());
            }
            load.push(WORKER_FILE.to_owned());
            Pick {
                split: Some(format!("queue={queue} {numbers}")),
                ..pick(format!("worker ready #{}", i.number), &rule, load)
            }
        });
        // A ready issue in neither queue: in the current milestone or `Ops` without a single
        // listed `area:` label, or in `Ops` without exactly one of the four `Ops` labels. Numbers
        // only (Security).
        let stranded: Vec<String> = ready
            .iter()
            .filter(|i| {
                (in_current(i) && side(i).is_none())
                    || (i.milestone.as_deref() == Some(OPS_MILESTONE)
                        && ops_label_count(&i.labels) != 1)
            })
            .map(|i| format!("#{}", i.number))
            .collect();
        if !stranded.is_empty() {
            notes.push(format!(
                "ready but in neither step 10 queue (no single `area:` label, or not exactly one `Ops` label; ops/TICK.md §0): {}",
                stranded.join(", ")
            ));
        }
    }
    // Step 11 (ADR 0015): on a day with a Planner record, rerun it while fewer than 3 files
    // dated today hold one and an issue is new: one the newest run couldn't see, with every
    // dependency closed (#478).
    let (runs, new_from) = planner_today(&records, now.div_euclid(86_400));
    let new_issues: Vec<u64> = issues
        .iter()
        .filter(workable)
        .filter(|i| milestone.is_some() && i.milestone == milestone)
        .filter(|i| !has_label(&i.labels, "ready"))
        .filter(|i| !NOT_READY_LABELS.iter().any(|l| has_label(&i.labels, l)))
        .filter(|i| new_from.as_deref().is_some_and(|t| i.created.as_str() >= t))
        // Step 10's dependency test (#478): an issue waiting on an open issue (a design
        // ADR's task before the ADR merges) can't be worked, so it starts no rerun.
        .filter(|i| !dependencies(&i.body).into_iter().any(open))
        .map(|i| i.number)
        .collect();
    let p = chosen.unwrap_or_else(|| {
        if planned && runs < PLANNER_RUNS && !new_issues.is_empty() {
            // Numbers only: no title or body of a new issue is printed (Security).
            let list: Vec<String> = new_issues.iter().map(|n| format!("#{n}")).collect();
            pick(
                "planner new-issues".to_owned(),
                &format!(
                    "j (nothing applies, the Planner ran {runs} of at most {PLANNER_RUNS} times today, and these issues are new since its newest run: {}): the Planner again, ADR 0015",
                    list.join(", ")
                ),
                vec![
                    PLANNER_FILE.to_owned(),
                    QUEUE.to_owned(),
                    "PLAN.md §8".to_owned(),
                    window_step(),
                ],
            )
        } else if planned {
            Pick {
                waiting: new_issues.clone(),
                ..pick(
                    "idle".to_owned(),
                    "j (nothing applies and the Planner ran today): exit now, write no record",
                    Vec::new(),
                )
            }
        } else {
            pick(
                "planner".to_owned(),
                "j (nothing applies and no Session: planner record is dated today): the Planner",
                vec![
                    PLANNER_FILE.to_owned(),
                    QUEUE.to_owned(),
                    "PLAN.md §8".to_owned(),
                    window_step(),
                ],
            )
        }
    });
    // Numbers only, as in the rerun's rule line (Security); the pick log records them.
    if !p.waiting.is_empty() {
        let list: Vec<String> = p.waiting.iter().map(|n| format!("#{n}")).collect();
        notes.push(format!(
            "waiting for a Planner run (new since its newest run, but the Planner ran {runs} times today, at most {PLANNER_RUNS}): {}",
            list.join(", ")
        ));
    }
    // The Planner writes the reading into ops/QUEUE.md (ops/tick/planner.md).
    if p.first.starts_with("planner") {
        notes.push(mix.note());
    }
    Ok((p, notes))
}

/// The brief (stdout) and the pick it was printed from, whose first line and waiting issues
/// (the ones the brief's note lists) go into the pick log.
struct Decision {
    brief: String,
    pick: Pick,
}

fn decide(inp: &Inputs) -> Result<Decision, String> {
    let (p, notes) = choose(inp)?;
    let mut out = format!("{}\n\nRule: {}\nLoad:\n", p.first, p.rule);
    for l in &p.load {
        let _ = writeln!(out, "- {l}");
    }
    if !notes.is_empty() {
        out.push_str("Notes:\n");
        for n in &notes {
            let _ = writeln!(out, "- {n}");
        }
    }
    Ok(Decision {
        brief: out,
        pick: p,
    })
}

// ---------------------------------------------------------------------------------------------
// Pick log (ADR 0018 task 2)

/// The exit code `main` gives this outcome (0, 2 for `Unknown`, 1 for `Broken`).
fn exit_code(out: &Result<Decision, Error>) -> u8 {
    match out {
        Ok(_) => 0,
        Err(Error::Unknown(_)) => 2,
        Err(Error::Broken(_)) => 1,
    }
}

/// One pick log line: the UTC time, the exit code, the pick's first line (empty on an error)
/// the waiting issues (`#N` comma-separated, empty when none) and a step 1 pick's item state
/// (#680, 16 hex digits, empty otherwise), tab-separated, then for a step 10 pick its numbers
/// as a sixth field (ADR 0027). A control character in the first line becomes a space and it is
/// cut to [`MAX_LOG_PICK`] bytes, so a line is always one line of five fields, or six on a step
/// 10 pick.
fn log_line(now: i64, out: &Result<Decision, Error>) -> String {
    let (first, waiting, state, split) = match out {
        Ok(d) => (
            d.pick.first.as_str(),
            d.pick.waiting.as_slice(),
            d.pick.state.as_deref().unwrap_or(""),
            d.pick.split.as_deref(),
        ),
        Err(_) => ("", &[][..], "", None),
    };
    let mut pick: String = first
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    if pick.len() > MAX_LOG_PICK {
        let mut cut = MAX_LOG_PICK;
        while !pick.is_char_boundary(cut) {
            cut = cut.saturating_sub(1);
        }
        pick.truncate(cut);
    }
    let waiting: Vec<String> = waiting.iter().map(|n| format!("#{n}")).collect();
    // The sixth field only on a step 10 pick, so owner-item lines keep the five fields the
    // repeat alarm reads (`repeat::entry`).
    let split = split.map(|s| format!("\t{s}")).unwrap_or_default();
    format!(
        "{}\t{}\t{pick}\t{}\t{state}{split}\n",
        iso(now),
        exit_code(out),
        waiting.join(",")
    )
}

/// The main checkout of the repository that holds `dir`: the parent of its common git
/// directory, so a run from a linked worktree finds the same checkout as one from the main one.
fn main_checkout(dir: &Path) -> Result<PathBuf, String> {
    let (out, _) = crate::macos::capture(
        "git",
        &[
            "-C",
            &dir.to_string_lossy(),
            "rev-parse",
            "--path-format=absolute",
            "--git-common-dir",
        ],
        None,
    )?;
    checkout_of(&out)
}

/// The main checkout from `git rev-parse --git-common-dir`'s output: the parent of an absolute
/// path (one trailing newline allowed). Anything else is an error.
fn checkout_of(out: &str) -> Result<PathBuf, String> {
    let common = PathBuf::from(out.trim_end_matches(['\n', '\r']));
    match common.parent() {
        Some(p) if common.is_absolute() => Ok(p.to_path_buf()),
        _ => Err(format!("unexpected git common dir {:?}", common.display())),
    }
}

/// Appends `line` to `checkout`'s pick log, creating `ops/state/` if needed. One write call
/// per line, so lines of concurrent runs don't interleave within a line.
fn append_log(checkout: &Path, line: &str) -> Result<(), String> {
    use std::io::Write as _;
    let path = checkout.join(PICK_LOG);
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    }
    fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut f| f.write_all(line.as_bytes()))
        .map_err(|e| format!("write {}: {e}", path.display()))
}

/// The clock as Unix seconds, or the warning's reason.
fn now_secs() -> Result<i64, String> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .and_then(|d| i64::try_from(d.as_secs()).ok())
        .ok_or_else(|| "system clock out of range".to_owned())
}

/// A live run's log line in the main checkout of `root`; a failure is a stderr warning only.
fn log_pick(root: &Path, out: &Result<Decision, Error>) {
    let written = now_secs().and_then(|now| append_log(&main_checkout(root)?, &log_line(now, out)));
    if let Err(e) = written {
        eprintln!("xtask: next-session: warning: pick log not written: {e}");
    }
}

/// `cargo xtask next-session --outcome noop` (#711): appends the outcome line
/// ([`outcome::line`]) to the main checkout's pick log, after reading its tail as input 24 is
/// read. Best-effort like the pick line: a failure is a stderr warning and an empty stdout,
/// and the command exits 0 either way. Returns stdout: the line written, for the session's eyes.
pub fn log_outcome(root: &Path) -> String {
    log_outcome_at(root, now_secs())
}

/// Whether the file at `path` is non-empty and its last byte is not a newline (a cut write). A
/// missing or unreadable file is `false`: the append then fails or starts the file.
fn ends_inside_line(path: &Path) -> bool {
    use std::io::{Read as _, Seek as _, SeekFrom};
    let mut last = [0u8; 1];
    fs::File::open(path)
        .and_then(|mut f| {
            f.seek(SeekFrom::End(-1))?;
            f.read_exact(&mut last)
        })
        .is_ok_and(|()| last[0] != b'\n')
}

/// [`log_outcome`] with the clock given, for tests.
fn log_outcome_at(root: &Path, now: Result<i64, String>) -> String {
    let written = now.and_then(|now| {
        let checkout = main_checkout(root)?;
        let cut = ends_inside_line(&checkout.join(PICK_LOG));
        let line = outcome::line(now, picks_live(root).as_deref(), cut);
        append_log(&checkout, &line).map(|()| line)
    });
    written.unwrap_or_else(|e| {
        eprintln!("xtask: next-session: warning: pick log not written: {e}");
        String::new()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floor_line() {
        let s = "# FLOOR=\"x\"\nOWNER=1\nFLOOR=\"2026-11-23T00:00:00Z\"\nFLOOR=\"later\"\n";
        assert_eq!(floor_of(s), Some("2026-11-23T00:00:00Z"));
        assert_eq!(floor_of("FLOOR=2026\n"), None);
        assert_eq!(floor_of("FLOOR=\"open\n"), None);
    }

    #[test]
    fn done_url_is_exact() {
        let u = "https://github.com/jacobdam/jpdf3/issues/12";
        let r = |s: &str| vec![s.to_owned()];
        assert!(done_reply(&r(&format!("{TAG} done: {u}")), u));
        assert!(done_reply(&r(&format!("{TAG} done: {u}\n- x")), u));
        assert!(!done_reply(&r(&format!("{TAG} done: {u}3")), u));
        assert!(!done_reply(
            &r(&format!("{TAG} done: {u}#issuecomment-1")),
            u
        ));
        assert!(!done_reply(&r(&format!(" {TAG} done: {u}")), u));
        assert!(!done_reply(&r(&format!("{TAG} picked up {u}")), u));
    }

    #[test]
    fn url_in_body_is_exact() {
        let u = "https://github.com/jacobdam/jpdf3/issues/1#issuecomment-123";
        assert!(names_url(&format!("Owner instruction: {u}"), u));
        assert!(names_url(&format!("{u}4 and {u}."), u));
        assert!(!names_url(&format!("{u}4"), u));
    }

    #[test]
    fn iso_time() {
        assert_eq!(iso(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso(86_399), "1970-01-01T23:59:59Z");
        assert_eq!(iso(1_795_500_000), "2026-11-24T06:00:00Z");
        assert_eq!(iso(1_795_327_201), "2026-11-22T06:00:01Z");
    }

    #[test]
    fn depends_on_lines() {
        assert_eq!(
            dependencies("**Depends on:** #4, #12, #13, #19."),
            [4, 12, 13, 19]
        );
        assert_eq!(
            dependencies("a #1\nDepends on: #242 (task 1a), #273"),
            [242, 273]
        );
        assert!(dependencies("Depends on: # 5, #6").is_empty());
        assert!(dependencies("Depends on: PR #7").is_empty());
        assert!(dependencies("depends on: #5\nDepends on:\n#6").is_empty());
        assert_eq!(
            dependencies("Depends on: #1 and #2 (x, #9), #3. See #4"),
            [1, 2, 3]
        );
        assert_eq!(dependencies("Depends on: #1 (open"), [1]);
        // R1.2: prose after the phrase names nothing.
        assert!(dependencies("with its Depends on: issues closed, task 2 (#244).").is_empty());
        // #412: only a line that starts with the phrase is a dependency line.
        assert!(dependencies("Its `Depends on: #14` is met by #14 part 1").is_empty());
        assert!(dependencies("**Refs:** PLAN §3. Depends on: #5").is_empty());
        assert!(dependencies("x\n**Size:** small. **Depends on:** #5.").is_empty());
        assert!(dependencies("* Depends on: #5").is_empty());
        // R1.2: no space between `**` and the phrase.
        assert!(dependencies("** Depends on: #5").is_empty());
        assert_eq!(dependencies("  **Depends on:** #5"), [5]);
        assert_eq!(dependencies("\tDepends on: #6\nsee Depends on: #7"), [6]);
    }

    #[test]
    fn session_lines_from_a_listing() {
        // Two of the window's days; a file of a day outside `dirs` is not read.
        let dir = &[
            "ops/journal/2026-11-24/".to_owned(),
            "ops/journal/2026-11-18/".to_owned(),
        ];
        let tree = "100644 blob aa\tops/journal/2026-11-24/0100-a.md\n\
                    100644 blob a3\tops/journal/2026-11-18/0900-w.md\n\
                    100644 blob a4\tops/journal/2026-11-17/0900-v.md\n\
                    100644 blob bb\tops/journal/2026-11-24/sub/b.md\n\
                    100644 blob cc\t\"ops/journal/2026-11-24/\\303\\251.md\"\n\
                    120000 blob dd\tops/journal/2026-11-24/link.md\n\
                    100644 blob ee\tops/journal/2026-11-24/notes.txt\n\
                    100644 blob ff\tops/journal/2026-11-24/0200-bad.md\n\
                    100644 blob 11\tops/journal/2026-11-24/.md\n\
                    100644 blob aa\tops/journal/2026-11-24/0100-a.md\n\
                    100644 blob a2\tops/journal/2026-11-240/x.md\n\
                    no tab here\n";
        let mut read_ids = Vec::new();
        let mut seen = std::collections::BTreeSet::new();
        let mut out = String::new();
        session_lines(tree, dir, &mut seen, &mut out, |oid| {
            read_ids.push(oid.to_owned());
            match oid {
                "aa" => Some(
                    "## x\n- Session: planner\n - Session: worker\n- Session: idle\n".to_owned(),
                ),
                "a3" => Some("- Session: worker ready #5\n".to_owned()),
                // Unreadable (not UTF-8, too large): skipped, never an error.
                _ => None,
            }
        });
        assert_eq!(read_ids, ["aa", "a3", "ff"]);
        assert_eq!(
            out,
            "ops/journal/2026-11-24/0100-a.md\t- Session: planner\n\
             ops/journal/2026-11-24/0100-a.md\t- Session: idle\n\
             ops/journal/2026-11-18/0900-w.md\t- Session: worker ready #5\n"
        );
        // The same (oid, path) on a second ref is read once.
        session_lines(tree, dir, &mut seen, &mut out, |_| {
            Some("- Session: planner\n".to_owned())
        });
        assert_eq!(out.lines().count(), 3);
    }

    #[test]
    fn record_dirs_are_seven_days_to_today() {
        // 2026-11-24 is day 20 781 since 1970.
        assert_eq!(
            record_dirs(20_781).unwrap(),
            [
                "ops/journal/2026-11-18/",
                "ops/journal/2026-11-19/",
                "ops/journal/2026-11-20/",
                "ops/journal/2026-11-21/",
                "ops/journal/2026-11-22/",
                "ops/journal/2026-11-23/",
                "ops/journal/2026-11-24/",
            ]
        );
        assert!(record_dirs(i64::MIN).is_none());
    }

    #[test]
    fn queue_blob_from_a_listing() {
        assert_eq!(queue_blob("100644 blob ab12\tops/QUEUE.md\n"), Some("ab12"));
        // Not a regular file, another path, a path that only starts the same, no tab.
        assert_eq!(queue_blob("120000 blob ab12\tops/QUEUE.md\n"), None);
        assert_eq!(queue_blob("040000 tree ab12\tops/QUEUE.md\n"), None);
        assert_eq!(queue_blob("100644 blob ab12\tops/QUEUE.mdx\n"), None);
        assert_eq!(queue_blob("100644 blob ab12 ops/QUEUE.md\n"), None);
        assert_eq!(queue_blob(""), None);
    }

    #[test]
    fn plan_milestone_line() {
        assert_eq!(
            plan_milestone(Some("# Q\nMilestone: M3 \nMilestone: M4\n")),
            Some("M3")
        );
        assert_eq!(
            plan_milestone(Some("# Q\n Milestone: M3\nmilestone: M3\n")),
            None
        );
        assert_eq!(plan_milestone(None), None);
    }

    #[test]
    fn work_target_words() {
        // ADR 0027 clause 2: worker and qc records on one issue or PR, owner sessions included.
        for (rest, n) in [
            ("worker ready #801", 801),
            ("worker  flaky\t#7 ", 7),
            ("qc any #8", 8),
            ("worker own-pr #9", 9),
            ("worker crash-security #217", 217),
            ("worker owner-routed #749", 749),
            ("worker owner-issue #1", 1),
            (
                "worker owner-comment https://github.com/jacobdam/jpdf3/issues/510#issuecomment-7249177002",
                510,
            ),
            (
                "worker owner-comment https://github.com/jacobdam/jpdf3/pull/551#discussion_r1",
                551,
            ),
            (
                "worker owner-done https://github.com/jacobdam/jpdf3/issues/4",
                4,
            ),
            // #314's near miss: only `design-window` is a merge step.
            ("worker design-windows #9", 9),
        ] {
            assert_eq!(work_target(rest), Some(n), "{rest}");
        }
        for not_work in [
            "",
            "planner",
            "planner due",
            "audit due",
            "retro due",
            "owner-feed",
            // A merge step, not work on the issue.
            "worker design-window #9",
            "design-technical needs-design #3",
            "design product v1 #311",
            "design owner-routed #5",
            "none (the owner's interactive session; #800)",
            "worker main-red run 5",
            "worker leftover-worktree t/5-x",
            "worker ready #5 x",
            "worker ready x #5",
            "worker ready 5",
            "worker ready #",
            "worker ready #5x",
            "worker ready #-5",
            "worker ready #99999999999999999999",
            "worker #5",
            "qc #5",
            "Worker ready #5",
            // URLs of another repository or of no issue or PR.
            "worker owner-comment https://github.com/other/jpdf3/issues/5",
            "worker owner-comment https://github.com/jacobdam/jpdf3/commit/5",
            "worker owner-comment https://github.com/jacobdam/jpdf3/issues/5x",
            "worker owner-comment https://github.com/jacobdam/jpdf3/issues/",
            "worker owner-comment http://github.com/jacobdam/jpdf3/issues/5",
        ] {
            assert_eq!(work_target(not_work), None, "{not_work:?}");
        }
    }

    #[test]
    fn nightly_jobs_fetched_live_only_for_a_failed_nightly() {
        // #638 (PR #642 R1.3): which `gh` calls build input 22, and what they compose.
        let run = |c: &str, e: &str| {
            format!(
                r#"[{{"databaseId":20,"status":"completed","conclusion":"{c}","event":"{e}"}},{{"databaseId":10,"status":"completed","conclusion":"success","event":"push"}}]"#
            )
        };
        let view = r#"{"databaseId":20,"jobs":[{"databaseId":901,"name":"project-nightly","conclusion":"failure"},{"databaseId":902,"name":"judge-verdict","conclusion":"success"}]}"#;
        let live = |runs: &str, view: &str| {
            let mut calls = Vec::new();
            let got = nightly_jobs_live(runs, &mut |a: &str| {
                calls.push(a.to_owned());
                Ok(if a.starts_with("run view") {
                    view.to_owned()
                } else {
                    "[1]".to_owned()
                })
            });
            (got.ok().flatten(), calls)
        };
        let (got, calls) = live(&run("failure", "schedule"), view);
        assert_eq!(
            calls,
            [
                "run view 20 --json databaseId,jobs",
                "api repos/jacobdam/jpdf3/check-runs/901/annotations?per_page=100"
            ]
        );
        assert_eq!(got, Some(format!(r#"{{"run":{view},"annotations":[1]}}"#)));
        let (got, calls) = live(&run("failure", "workflow_dispatch"), view);
        assert_eq!((got.is_some(), calls.len()), (true, 2));
        // No failed project-nightly job: the run's jobs only, with no annotations.
        let passed = view.replacen(r#""conclusion":"failure""#, r#""conclusion":"success""#, 1);
        let (got, calls) = live(&run("failure", "schedule"), &passed);
        assert_eq!(calls, ["run view 20 --json databaseId,jobs"]);
        assert_eq!(got, Some(format!(r#"{{"run":{passed},"annotations":[]}}"#)));
        let (got, calls) = live(&run("failure", "schedule"), "not json");
        assert_eq!(
            (got, calls.len()),
            (Some(r#"{"run":not json,"annotations":[]}"#.to_owned()), 1)
        );
        // Not a failed nightly, or a broken runs.json: no call.
        for runs in [
            run("failure", "push"),
            run("timed_out", "schedule"),
            run("success", "schedule"),
            "[]".to_owned(),
            "not json".to_owned(),
        ] {
            let (got, calls) = live(&runs, view);
            assert_eq!((got, calls.len()), (None, 0), "{runs}");
        }
        // A failed call fails the input.
        let mut fail = |_: &str| Err(Error::Unknown("gh: offline".to_owned()));
        assert!(nightly_jobs_live(&run("failure", "schedule"), &mut fail).is_err());
    }

    #[test]
    fn closes_link() {
        assert_eq!(linked_issue("x\nCloses #42.\nCloses #7"), Some(42));
        assert_eq!(linked_issue("closes #42"), None);
        assert_eq!(linked_issue("Closes #x"), None);
        // Every line (#906): in order, quoted and lowercase ones skipped.
        let all = |b: &str| linked_issues(b).collect::<Vec<_>>();
        assert_eq!(
            all("Closes #865\nCloses #857\nCloses #901"),
            [865, 857, 901]
        );
        assert_eq!(all("Closes #<issue>\ncloses #3\nCloses #4"), [4]);
        assert_eq!(all("no link"), [0; 0]);
        assert!(links("Closes #865\nCloses #901", 901));
        assert!(links("Closes #865\nCloses #901", 865));
        assert!(!links("Closes #865\nCloses #9011", 901));
        assert!(!links("Closes #865\ncloses #901", 901));
    }

    #[test]
    fn record_minute_and_planner_day() {
        assert_eq!(record_minute("0000-a.md"), Some(0));
        assert_eq!(record_minute("2359-a.md"), Some(23 * 60 + 59));
        assert_eq!(record_minute("0004-.md"), Some(4));
        for bad in [
            "",
            "0004",
            "0004.md",
            "2400-a.md",
            "0060-a.md",
            "004-a.md",
            "00a4-a.md",
            "a.md",
            "+004-a.md",
            "０００４-a.md",
        ] {
            assert_eq!(record_minute(bad), None, "{bad:?}");
        }
        // 2026-11-24 is day 20 781.
        let today = 20_781;
        let r = |p: &'static str, t: &'static str| (p, today, t);
        let recs = [
            r("ops/journal/2026-11-24/0300-a.md", "planner"),
            r("ops/journal/2026-11-24/0004-b.md", "planner due"),
            r("ops/journal/2026-11-24/0300-a.md", "planner"),
            r("ops/journal/2026-11-24/0500-c.md", "worker ready #1"),
            r("ops/journal/2026-11-24/0600-d.md", "planners"),
            ("ops/journal/2026-11-23/0700-e.md", today - 1, "planner"),
        ];
        assert_eq!(
            planner_today(&recs, today),
            (2, Some("2026-11-24T03:01:00Z".to_owned()))
        );
        assert_eq!(planner_today(&recs, today + 1), (0, None));
        let late = [r("ops/journal/2026-11-24/2359-a.md", "planner")];
        assert_eq!(
            planner_today(&late, today),
            (1, Some("2026-11-25T00:00:00Z".to_owned()))
        );
        let bad = [
            r("ops/journal/2026-11-24/0004-a.md", "planner"),
            r("ops/journal/2026-11-24/p.md", "planner"),
        ];
        assert_eq!(planner_today(&bad, today), (2, None));
    }

    fn decision(first: &str, waiting: &[u64]) -> Result<Decision, Error> {
        Ok(Decision {
            brief: format!("{first}\n\nRule: r\n"),
            pick: Pick {
                waiting: waiting.to_vec(),
                ..pick(first.to_owned(), "r", Vec::new())
            },
        })
    }

    #[test]
    fn pick_log_line() {
        // 2026-11-24T06:00:00Z
        let t = 1_795_500_000;
        assert_eq!(
            log_line(t, &decision("idle", &[702, 703])),
            "2026-11-24T06:00:00Z\t0\tidle\t#702,#703\t\n"
        );
        assert_eq!(
            log_line(t, &decision("idle", &[])),
            "2026-11-24T06:00:00Z\t0\tidle\t\t\n"
        );
        assert_eq!(
            log_line(t, &decision("worker ready #19", &[])),
            "2026-11-24T06:00:00Z\t0\tworker ready #19\t\t\n"
        );
        // A step 1 pick logs its item's state as the fifth field (#680).
        let owner = Ok(Decision {
            brief: String::new(),
            pick: Pick {
                state: Some("0123456789abcdef".to_owned()),
                ..pick("worker owner-issue #5".to_owned(), "r", Vec::new())
            },
        });
        assert_eq!(
            log_line(t, &owner),
            "2026-11-24T06:00:00Z\t0\tworker owner-issue #5\t\t0123456789abcdef\n"
        );
        // A step 10 pick logs its numbers as a sixth field (ADR 0027); others keep five, so the
        // repeat alarm's five-field match still reads an owner item's line.
        let step10 = Ok(Decision {
            brief: String::new(),
            pick: Pick {
                split: Some("queue=ops n=12 o=2 product=3 ops=1 exit-path=0".to_owned()),
                ..pick("worker ready #820".to_owned(), "r", Vec::new())
            },
        });
        assert_eq!(
            log_line(t, &step10),
            "2026-11-24T06:00:00Z\t0\tworker ready #820\t\t\tqueue=ops n=12 o=2 product=3 ops=1 exit-path=0\n"
        );
        // An error logs its exit code and no pick: the message stays on stderr only.
        assert_eq!(
            log_line(t, &Err(Error::Unknown("gh: SECRET".to_owned()))),
            "2026-11-24T06:00:00Z\t2\t\t\t\n"
        );
        assert_eq!(
            log_line(t, &Err(Error::Broken("bad".to_owned()))),
            "2026-11-24T06:00:00Z\t1\t\t\t\n"
        );
    }

    #[test]
    fn pick_log_line_stays_one_line_of_five_fields() {
        let t = 0;
        // Control characters (a tab, a newline, CR, DEL) become spaces; other text is kept.
        assert_eq!(
            log_line(
                t,
                &decision("worker leftover-worktree a\tb\nc\rd\u{7f}é", &[])
            ),
            "1970-01-01T00:00:00Z\t0\tworker leftover-worktree a b c d é\t\t\n"
        );
        // At the limit the first line is kept whole; one byte past it is cut to the limit.
        let at = "x".repeat(MAX_LOG_PICK);
        let line = log_line(t, &decision(&at, &[]));
        assert_eq!(line.split('\t').nth(2), Some(at.as_str()));
        let past = format!("{at}y");
        let line = log_line(t, &decision(&past, &[]));
        assert_eq!(line.split('\t').nth(2), Some(at.as_str()));
        // A cut never splits a character: a 2-byte character across the limit goes whole.
        let across = format!("{}é", "x".repeat(MAX_LOG_PICK - 1));
        let line = log_line(t, &decision(&across, &[]));
        assert_eq!(
            line.split('\t').nth(2),
            Some("x".repeat(MAX_LOG_PICK - 1).as_str())
        );
        for l in [line, log_line(t, &decision("a\nb", &[1]))] {
            assert_eq!(l.matches('\n').count(), 1, "{l:?}");
            assert!(l.ends_with('\n'));
            assert_eq!(l.split('\t').count(), 5, "{l:?}");
        }
    }

    #[test]
    fn pick_log_tail_is_read_from_a_line_start() {
        // Input 24 live (#680): in a fresh repository, a missing log is no history; a log under
        // the tail size is read whole; one over it from the first line that starts inside the
        // tail; `ops/state` as a file is a warning and no history.
        let dir = std::env::temp_dir().join(format!("xtask-pick-tail-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let git = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .env("GIT_CEILING_DIRECTORIES", std::env::temp_dir())
            .status()
            .unwrap();
        assert!(git.success());
        assert_eq!(picks_live(&dir), None);
        append_log(&dir, "a\tb\n").unwrap();
        assert_eq!(picks_live(&dir).as_deref(), Some("a\tb\n"));
        // Exactly the tail size: whole. One byte more: the first (cut) line is dropped.
        let tail = usize::try_from(repeat::LOG_TAIL).unwrap();
        let line = format!("{}\n", "x".repeat(99));
        let n = tail / line.len();
        let rest = tail - n * line.len();
        let head = format!("{}\n", "h".repeat(rest - 1));
        let body = line.repeat(n);
        fs::write(dir.join(PICK_LOG), format!("{head}{body}")).unwrap();
        assert_eq!(picks_live(&dir).map(|t| t.len()), Some(tail));
        fs::write(dir.join(PICK_LOG), format!("h{head}{body}")).unwrap();
        assert_eq!(picks_live(&dir).as_deref(), Some(body.as_str()));
        // A line that starts at the tail's first byte is kept whole (R1.5): the byte before the
        // tail is a newline, one byte before the file's end or the file's first byte.
        let whole = format!("{head}{body}");
        fs::write(dir.join(PICK_LOG), format!("z\n{whole}")).unwrap();
        assert_eq!(picks_live(&dir).as_deref(), Some(whole.as_str()));
        fs::write(dir.join(PICK_LOG), format!("\n{whole}")).unwrap();
        assert_eq!(picks_live(&dir).as_deref(), Some(whole.as_str()));
        // Bytes that aren't UTF-8 are replaced, not an error.
        fs::write(dir.join(PICK_LOG), b"\xffz\n").unwrap();
        assert_eq!(picks_live(&dir).as_deref(), Some("\u{fffd}z\n"));
        fs::remove_dir_all(dir.join("ops/state")).unwrap();
        fs::write(dir.join("ops/state"), "not a dir").unwrap();
        assert_eq!(picks_live(&dir), None);
        // The warning's reason names the file.
        let e = picks_tail(&dir).unwrap_err();
        assert!(
            e.starts_with("open ") && e.contains("ops/state/picks.tsv"),
            "{e}"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pick_log_appends() {
        let dir = std::env::temp_dir().join(format!("xtask-pick-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        append_log(&dir, "a\n").unwrap();
        append_log(&dir, "b\n").unwrap();
        assert_eq!(fs::read_to_string(dir.join(PICK_LOG)).unwrap(), "a\nb\n");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn outcome_mode_arguments() {
        // #711: exactly `--outcome noop`; `--from DIR` and no arguments are the scheduler's.
        let a = |s: &str| -> Vec<String> { s.split_whitespace().map(str::to_owned).collect() };
        assert!(matches!(
            parse_mode(&a("--outcome noop")),
            Ok(Mode::Outcome)
        ));
        assert!(matches!(parse_mode(&a("")), Ok(Mode::Pick(o)) if o.from.is_none()));
        assert!(matches!(parse_mode(&a("--from d")), Ok(Mode::Pick(o)) if o.from.is_some()));
        // Near misses: another word, a case change, a missing or an extra word, with --from.
        for bad in "--outcome|--outcome done|--outcome NOOP|--outcome noop x|--from d --outcome noop|--outcome noop --from d|noop|--from"
            .split('|')
        {
            assert!(parse_mode(&a(bad)).is_err(), "{bad:?}");
        }
        assert_eq!(
            parse_mode(&a("--outcome done")).err().as_deref(),
            Some("--outcome takes only noop")
        );
        // `parse`'s own message is kept (R1.4).
        // Built from `parse`'s message, so a hard-coded copy fails once `parse` changes (R2.1).
        for bad in ["noop", "--from", "--from d x"] {
            let want = format!("{} or --outcome noop", parse(&a(bad)).err().unwrap());
            assert_eq!(parse_mode(&a(bad)).err(), Some(want), "{bad:?}");
        }
        // `status` takes no outcome.
        assert!(parse(&a("--outcome noop")).is_err());
    }

    #[test]
    fn now_secs_reads_the_clock() {
        // After 2026-01-01 and before 2100: the real clock, not a constant.
        let now = now_secs().unwrap();
        assert!((1_767_225_600..4_102_444_800).contains(&now), "{now}");
    }

    #[test]
    fn outcome_line_is_appended_live() {
        // In a fresh repository: a pick line, then `--outcome noop` names it; a clock error and
        // an unwritable log are warnings with an empty stdout, the log unchanged.
        let dir = std::env::temp_dir().join(format!("xtask-outcome-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let git = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .env("GIT_CEILING_DIRECTORIES", std::env::temp_dir())
            .status()
            .unwrap();
        assert!(git.success());
        let log = || fs::read_to_string(dir.join(PICK_LOG)).unwrap_or_default();
        // No log yet: the line closes no pick.
        let out = log_outcome_at(&dir, Ok(1_795_500_000));
        assert_eq!(out, "2026-11-24T06:00:00Z\tnoop\t\n");
        let pick = "2026-11-24T06:01:00Z\t0\tworker owner-routed #711\t\t\n";
        append_log(&dir, pick).unwrap();
        let out = log_outcome_at(&dir, Ok(1_795_500_120));
        assert_eq!(out, "2026-11-24T06:02:00Z\tnoop\t2026-11-24T06:01:00Z\n");
        assert_eq!(log(), format!("2026-11-24T06:00:00Z\tnoop\t\n{pick}{out}"));
        // A file that ends inside a line (a cut write), even one longer than the tail (R1.3):
        // the outcome starts on a line of its own.
        let long = "x".repeat(usize::try_from(repeat::LOG_TAIL).unwrap() + 10);
        append_log(&dir, &long).unwrap();
        let out = log_outcome_at(&dir, Ok(1_795_500_140));
        assert_eq!(out, "\n2026-11-24T06:02:20Z\tnoop\t\n");
        assert!(log().ends_with(&format!("x{out}")));
        assert!(!ends_inside_line(&dir.join(PICK_LOG)));
        assert!(!ends_inside_line(&dir.join("ops/state/missing")));
        let before = log();
        assert_eq!(log_outcome_at(&dir, Err("clock".to_owned())), "");
        assert_eq!(log(), before);
        fs::remove_dir_all(dir.join("ops/state")).unwrap();
        fs::write(dir.join("ops/state"), "not a dir").unwrap();
        assert_eq!(log_outcome_at(&dir, Ok(1_795_500_180)), "");
        assert_eq!(
            fs::read_to_string(dir.join("ops/state")).unwrap(),
            "not a dir"
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn pick_log_checkout_of_git_output() {
        assert_eq!(checkout_of("/a/b/.git\n"), Ok(PathBuf::from("/a/b")));
        assert_eq!(checkout_of("/a/b/.git"), Ok(PathBuf::from("/a/b")));
        // Relative, empty, the root (no parent): errors.
        for bad in ["", "\n", ".git\n", "a/.git", "/"] {
            assert!(checkout_of(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn pick_log_finish_logs_a_live_runs_pick() {
        // `run`'s last step on an exit-0 decision, in a fresh repository: the idle pick with its
        // waiting issues, a Planner pick, then an error; the brief and errors pass through.
        let dir = std::env::temp_dir().join(format!("xtask-pick-finish-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let git = std::process::Command::new("git")
            .args(["init", "-q"])
            .current_dir(&dir)
            .status()
            .unwrap();
        assert!(git.success());
        let log = || fs::read_to_string(dir.join(PICK_LOG)).unwrap_or_default();
        // Not live (`--from`): nothing written, the brief returned.
        let b = finish(&dir, false, decision("idle", &[702, 703])).ok();
        assert_eq!(b.as_deref(), Some("idle\n\nRule: r\n"));
        assert_eq!(log(), "");
        let b = finish(&dir, true, decision("idle", &[702, 703])).ok();
        assert_eq!(b.as_deref(), Some("idle\n\nRule: r\n"));
        assert!(finish(&dir, true, decision("planner", &[])).is_ok());
        let e = finish(&dir, true, Err(Error::Unknown("x".to_owned())));
        assert!(matches!(e, Err(Error::Unknown(m)) if m == "x"));
        let text = log();
        let fields: Vec<Vec<&str>> = text.lines().map(|l| l.split('\t').collect()).collect();
        let tails: Vec<&[&str]> = fields
            .iter()
            .map(|f| f.get(1..).unwrap_or_default())
            .collect();
        assert_eq!(
            tails,
            [
                &["0", "idle", "#702,#703", ""][..],
                &["0", "planner", "", ""],
                &["2", "", "", ""]
            ],
            "{text:?}"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
