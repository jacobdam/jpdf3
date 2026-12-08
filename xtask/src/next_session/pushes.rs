//! Step 3's design window binds a review and an owner `/approve` to content (#631, audit 0007
//! AS.4 and CX.1; specs/tooling/next-session.md, input 21 and step 3). An `ai-review` success
//! counts from the triage comment it links (#373) only when every push to the PR's head branch
//! at or after that comment's time holds record changes only (ops/tick/review.md's post-cap
//! terms): first-parent commits that change only `ops/journal/` files and add or edit pending
//! lesson files not on origin/main, and merges of a commit on origin/main whose remerge-diff
//! touches only those (a merge of any other commit never counts, R1.1). Otherwise
//! it counts from the status's own time, so a session that re-posts a success linking an old
//! triage after another push restarts the window and loses an earlier approval.
//!
//! The push times come from GitHub's repository activity (`timestamp`, written by GitHub when
//! the push arrives), not from commit dates, which the pusher sets. Each push's `before` and
//! `after` must chain from the branch's creation to its fetched head; any gap, a force push or
//! another kind of entry after the creation leaves the PR's pushes unknown, and an unknown PR
//! never counts from its triage (the safe side).

use super::{Error, cmd, gh, list, list_of, parse_list, text, valid_floor};
use jpdf_testgen::json::Value;
use std::collections::{BTreeMap, BTreeSet};

const WHAT: &str = "design-ready.json";
const LIVE: &str = "gh api …/activity";
const JOURNAL: &str = "ops/journal/";
const PENDING: &str = "ops/lessons/pending/";
const PENDING_README: &str = "ops/lessons/pending/README.md";

/// One PR's pushes, `(at, record)` newest first; `None` when unknown.
pub(super) type Pushes = Option<Vec<(String, bool)>>;

/// Whether a `git diff-tree --no-renames -r --name-status` listing (paths C-quoted when
/// unusual) is a record change: every changed path is under `ops/journal/`, or is a pending
/// lesson `.md` file other than the README that the change adds or edits and that isn't on
/// origin/main (`pending_on_main`). An empty listing is a record change (it changes nothing).
pub(super) fn record_change(listing: &str, pending_on_main: &BTreeSet<String>) -> bool {
    listing.lines().filter(|l| !l.is_empty()).all(|l| {
        let Some((status, path)) = l.split_once('\t') else {
            return false;
        };
        // A quoted path holds an unusual byte: never a record path (the safe side).
        if path.starts_with('"') || path.contains('\t') {
            return false;
        }
        if path.starts_with(JOURNAL) {
            return true;
        }
        path.strip_prefix(PENDING)
            .is_some_and(|name| name.ends_with(".md") && !name.contains('/'))
            && path != PENDING_README
            && (status == "A" || status == "M")
            && !pending_on_main.contains(path)
    })
}

/// A push from the activity list: when GitHub received it, its kind, and its two ends.
struct Push {
    at: String,
    kind: String,
    before: String,
    after: String,
}

/// The pushes of one activity listing (`--paginate --slurp`: an array of pages, each an array
/// of entries, newest first), in that order.
fn parse_activity(pages: &str) -> Result<Vec<Push>, String> {
    let v = parse_list(pages, LIVE)?;
    let mut out = Vec::new();
    for page in list_of(&v) {
        for e in list(page, LIVE)? {
            let at = text(e, "timestamp", LIVE)?;
            if !valid_floor(at) {
                return Err(format!(
                    "{LIVE}: timestamp {at:?} is not YYYY-MM-DDTHH:MM:SSZ"
                ));
            }
            out.push(Push {
                at: at.to_owned(),
                kind: text(e, "activity_type", LIVE)?.to_owned(),
                before: text(e, "before", LIVE)?.to_owned(),
                after: text(e, "after", LIVE)?.to_owned(),
            });
        }
    }
    Ok(out)
}

/// The kept pushes (`(at, record)`, newest first) when `pushes` chain from a branch creation to
/// `head`: the newest one's `after` is `head`, each one's `before` is the next older one's
/// `after`, the oldest is a `branch_creation` and every other is a `push`. `None` otherwise.
/// `record` decides each `push`; a creation is never a record change.
fn chain(
    pushes: &[Push],
    head: &str,
    record: &mut dyn FnMut(&str, &str) -> bool,
) -> Option<Vec<(String, bool)>> {
    let (oldest, rest) = pushes.split_last()?;
    if oldest.kind != "branch_creation" || pushes.first()?.after != head {
        return None;
    }
    for (newer, older) in pushes.iter().zip(pushes.iter().skip(1)) {
        if newer.before != older.after {
            return None;
        }
    }
    let mut out = Vec::new();
    for p in rest {
        if p.kind != "push" {
            return None;
        }
        out.push((p.at.clone(), record(&p.before, &p.after)));
    }
    out.push((oldest.at.clone(), false));
    Some(out)
}

/// A hex object id, so it never reads as an option or a revision expression.
fn oid(s: &str) -> bool {
    (40..=64).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_hexdigit())
}

/// A git runner: the arguments after `git`, stdout on exit 0, an error otherwise.
type Git<'a> = &'a mut dyn FnMut(&[&str]) -> Result<String, Error>;

/// The live ref of the default branch, which a merge's second parent must be on.
const MAIN_REF: &str = "refs/remotes/origin/main";

/// Whether every first-parent commit in `before..after` is a record change. A merge counts only
/// when its second parent is on `main_ref` (ops/tick/review.md excludes only what merging
/// origin/main brings in; a merge of any other commit could carry unreviewed changes that
/// `--first-parent` never lists, R1.1), and then by its tree against git's own merge of its two
/// parents, which is what `--remerge-diff` shows. Any git error, a conflicted re-merge (exit 1)
/// or a merge of three or more parents is not a record change (the safe side).
fn push_records_only(
    git: Git<'_>,
    main_ref: &str,
    before: &str,
    after: &str,
    pending_on_main: &BTreeSet<String>,
) -> bool {
    if !oid(before) || !oid(after) {
        return false;
    }
    let range = format!("{before}..{after}");
    let Ok(revs) = git(&["rev-list", "--first-parent", "--parents", &range]) else {
        return false;
    };
    revs.lines().filter(|l| !l.is_empty()).all(|l| {
        let ids: Vec<&str> = l.split(' ').collect();
        let (commit, base) = match ids.as_slice() {
            [c, parent] => (*c, (*parent).to_owned()),
            [c, ours, theirs] => {
                if git(&["merge-base", "--is-ancestor", theirs, main_ref]).is_err() {
                    return false;
                }
                match git(&["merge-tree", "--write-tree", ours, theirs]) {
                    Ok(out) => match out.lines().next() {
                        Some(tree) if oid(tree) => (*c, tree.to_owned()),
                        _ => return false,
                    },
                    Err(_) => return false,
                }
            }
            _ => return false,
        };
        git(&[
            "-c",
            "core.quotePath=true",
            "diff-tree",
            "--no-renames",
            "-r",
            "--name-status",
            &base,
            commit,
        ])
        .is_ok_and(|listing| record_change(&listing, pending_on_main))
    })
}

/// The `"pushes"` member of a live `design-ready.json` entry for the open PR on `branch`, or
/// `""` when its pushes are unknown (no member: step 3 then never counts from the triage). The
/// branch must be fetched (TICK §1); a missing ref is exit 2, as for `records.txt`.
/// `github_head` is the PR's `headRefOid` from `prs.json`: when it differs from the fetched
/// ref, the local view is stale and the pushes are unknown (R1.4).
pub(super) fn live_member(
    branch: &str,
    github_head: Option<&str>,
    pending_on_main: &BTreeSet<String>,
) -> Result<String, Error> {
    // Agent branches are `t/<issue>-<slug>`; anything else is not looked up (unknown).
    if branch.is_empty()
        || !branch
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"/-_.".contains(&c))
    {
        return Ok(String::new());
    }
    let reference = format!("refs/remotes/origin/{branch}");
    let head = cmd("git", &["rev-parse", "--verify", &reference])
        .map_err(|e| match e {
            Error::Unknown(m) => {
                Error::Unknown(format!("{m} (is {reference} fetched? run git fetch)"))
            }
            b @ Error::Broken(_) => b,
        })?
        .trim()
        .to_owned();
    if !head_current(&head, github_head) {
        return Ok(String::new());
    }
    let pages = gh(&format!(
        "api --paginate --slurp repos/jacobdam/jpdf3/activity?ref=refs/heads/{branch}&per_page=100"
    ))?;
    let pushes = parse_activity(&pages).map_err(Error::Broken)?;
    let mut git = |args: &[&str]| cmd("git", args);
    let kept = chain(&pushes, &head, &mut |b, a| {
        push_records_only(&mut git, MAIN_REF, b, a, pending_on_main)
    });
    Ok(kept.map_or_else(String::new, |k| {
        let items: Vec<String> = k
            .iter()
            .map(|(at, record)| format!(r#"{{"at":"{at}","record":{record}}}"#))
            .collect();
        format!(r#","pushes":[{}]"#, items.join(","))
    }))
}

/// Whether the fetched head is the one GitHub has now (`headRefOid`; `None`: not read, as in a
/// fixture written before #631, so the fetched head stands). A stale fetch is not (R1.4).
fn head_current(fetched: &str, github_head: Option<&str>) -> bool {
    github_head.is_none_or(|h| h == fetched)
}

/// The pending lesson files on origin/main, for [`record_change`].
pub(super) fn pending_on_main() -> Result<BTreeSet<String>, Error> {
    let tree = cmd(
        "git",
        &[
            "-c",
            "core.quotePath=true",
            "ls-tree",
            "--full-tree",
            "--name-only",
            MAIN_REF,
            "--",
            PENDING,
        ],
    )?;
    Ok(tree.lines().map(str::to_owned).collect())
}

/// Each entry's pushes in `design-ready.json` (`None`: no `pushes` member, so unknown). A
/// `pushes` member is an array of objects with `at` (`YYYY-MM-DDTHH:MM:SSZ`) and a boolean
/// `record`.
pub(super) fn parse(text_: &str) -> Result<BTreeMap<u64, Pushes>, String> {
    let v = parse_list(text_, WHAT)?;
    let mut out = BTreeMap::new();
    for i in list(&v, WHAT)? {
        let n = super::number(i, "number", WHAT)?;
        let pushes = match i.get("pushes") {
            None => None,
            Some(p) => {
                let mut kept = Vec::new();
                for e in list(p, WHAT)? {
                    let at = text(e, "at", WHAT)?;
                    if !valid_floor(at) {
                        return Err(format!("{WHAT}: at {at:?} is not YYYY-MM-DDTHH:MM:SSZ"));
                    }
                    let record = match e.get("record") {
                        Some(Value::Bool(b)) => *b,
                        _ => return Err(format!("{WHAT}: field \"record\" is not a boolean")),
                    };
                    kept.push((at.to_owned(), record));
                }
                Some(kept)
            }
        };
        out.insert(n, pushes);
    }
    Ok(out)
}

/// Whether a review counted from the triage at `triage` keeps that time: the PR's pushes are
/// known and every one at or after `triage` (a push in the triage's second counts as after)
/// is a record change.
pub(super) fn records_since(pushes: Option<&Pushes>, triage: &str) -> bool {
    match pushes {
        Some(Some(list)) => list
            .iter()
            .all(|(at, record)| *record || at.as_str() < triage),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(paths: &str) -> BTreeSet<String> {
        paths.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn record_change_paths() {
        let main = set("ops/lessons/pending/README.md ops/lessons/pending/old.md");
        // Each row: a listing (`|` for a newline, `>` for a tab) and whether it is a record change.
        for (listing, want) in [
            ("", true),
            ("A>ops/journal/2026-12-08/0300-631-x.md", true),
            ("M>ops/journal/2026-12-08.md|D>ops/journal/old.md", true),
            ("A>ops/lessons/pending/2026-12-08-0300-x.md", true),
            ("M>ops/lessons/pending/new.md", true),
            ("D>ops/lessons/pending/new.md", false),
            ("M>ops/lessons/pending/old.md", false),
            ("A>ops/lessons/pending/README.md", false),
            ("A>ops/lessons/pending/x.txt", false),
            ("A>ops/lessons/pending/sub/x.md", false),
            ("M>ops/lessons/all.md", false),
            ("M>ops/journalx/a.md", false),
            ("M>ops/LESSONS.md", false),
            ("A>ops/journal/a.md|M>xtask/src/main.rs", false),
            ("A>\"ops/journal/\\303\\251.md\"", false),
            ("ops/journal/a.md", false),
        ] {
            let l = listing.replace('|', "\n").replace('>', "\t");
            assert_eq!(record_change(&l, &main), want, "{listing}");
        }
    }

    fn push(at: &str, kind: &str, before: &str, after: &str) -> Push {
        Push {
            at: at.to_owned(),
            kind: kind.to_owned(),
            before: before.to_owned(),
            after: after.to_owned(),
        }
    }

    #[test]
    fn chain_needs_every_push_from_creation_to_head() {
        let ok = vec![
            push("T3", "push", "b", "c"),
            push("T2", "push", "a", "b"),
            push("T1", "branch_creation", "0", "a"),
        ];
        let mut rec = |b: &str, _a: &str| b == "b";
        assert_eq!(
            chain(&ok, "c", &mut rec),
            Some(vec![
                ("T3".to_owned(), true),
                ("T2".to_owned(), false),
                ("T1".to_owned(), false)
            ])
        );
        // The head moved past the newest push, a gap, a force push, no creation, nothing.
        assert_eq!(chain(&ok, "d", &mut rec), None);
        let gap = vec![
            push("T3", "push", "x", "c"),
            push("T1", "branch_creation", "0", "a"),
        ];
        assert_eq!(chain(&gap, "c", &mut rec), None);
        let forced = vec![
            push("T3", "force_push", "a", "c"),
            push("T1", "branch_creation", "0", "a"),
        ];
        assert_eq!(chain(&forced, "c", &mut rec), None);
        let headless = vec![push("T2", "push", "a", "b")];
        assert_eq!(chain(&headless, "b", &mut rec), None);
        assert_eq!(chain(&[], "b", &mut rec), None);
        // A branch created at its head and never pushed again: only the creation.
        let created = vec![push("T1", "branch_creation", "0", "a")];
        assert_eq!(
            chain(&created, "a", &mut rec),
            Some(vec![("T1".to_owned(), false)])
        );
    }

    #[test]
    fn activity_pages() {
        let pages = r#"[[{"timestamp":"2026-12-08T00:16:30Z","activity_type":"push","before":"a","after":"b","ref":"refs/heads/t/1"}],[]]"#;
        let p = parse_activity(pages).unwrap();
        assert_eq!(p.len(), 1);
        assert_eq!(
            (p[0].at.as_str(), p[0].kind.as_str()),
            ("2026-12-08T00:16:30Z", "push")
        );
        for bad in [
            "{}",
            "[{}]",
            r#"[[{"timestamp":"2026-12-08 00:16:30","activity_type":"push","before":"a","after":"b"}]]"#,
            r#"[[{"timestamp":"2026-12-08T00:16:30Z","before":"a","after":"b"}]]"#,
            r#"[[{"timestamp":"2026-12-08T00:16:30Z","activity_type":"push","after":"b"}]]"#,
        ] {
            assert!(parse_activity(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn records_since_the_triage() {
        const T: &str = "2026-12-08T01:00:00Z";
        let p = |v: &[(&str, bool)]| Some(v.iter().map(|(a, r)| ((*a).to_owned(), *r)).collect());
        // Unknown (no entry, no member): never.
        assert!(!records_since(None, T));
        assert!(!records_since(Some(&None), T));
        // Only the creation, before the triage.
        assert!(records_since(
            Some(&p(&[("2026-12-08T00:00:00Z", false)])),
            T
        ));
        // A record push after it; a non-record one before it.
        assert!(records_since(
            Some(&p(&[
                ("2026-12-08T03:00:00Z", true),
                ("2026-12-08T00:59:59Z", false)
            ])),
            T
        ));
        // A non-record push after it, or in its second.
        assert!(!records_since(
            Some(&p(&[("2026-12-08T03:00:00Z", false)])),
            T
        ));
        assert!(!records_since(Some(&p(&[(T, false)])), T));
        assert!(records_since(Some(&p(&[(T, true)])), T));
    }

    /// A scratch repository, and a runner for git in it.
    fn repo(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("xtask-pushes-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        run(&dir, &["init", "-q", "-b", "main"]);
        run(&dir, &["config", "user.email", "t@example.invalid"]);
        run(&dir, &["config", "user.name", "t"]);
        dir
    }

    fn run(dir: &std::path::Path, args: &[&str]) -> String {
        let o = std::process::Command::new("git")
            .args(args)
            .current_dir(dir)
            .env("GIT_CEILING_DIRECTORIES", std::env::temp_dir())
            // R2.2: no user or system config (signing, hooks) changes these commits.
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        assert!(
            o.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).trim().to_owned()
    }

    /// Write `files` (`path=text`, space-split) and commit them; the new head.
    fn commit(dir: &std::path::Path, files: &str) -> String {
        for f in files.split_whitespace() {
            let (path, body) = f.split_once('=').unwrap();
            let p = dir.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        run(dir, &["add", "-A"]);
        run(dir, &["commit", "-q", "-m", "c"]);
        run(dir, &["rev-parse", "HEAD"])
    }

    #[test]
    fn push_records_only_in_a_repository() {
        let dir = repo("records");
        let mut git = |args: &[&str]| {
            let o = std::process::Command::new("git")
                .args(args)
                .current_dir(&dir)
                .env("GIT_CEILING_DIRECTORIES", std::env::temp_dir())
                // R2.2: no user or system config (signing, hooks) changes these commits.
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .map_err(|e| Error::Unknown(e.to_string()))?;
            if o.status.success() {
                Ok(String::from_utf8_lossy(&o.stdout).into_owned())
            } else {
                Err(Error::Unknown("git failed".to_owned()))
            }
        };
        let none = BTreeSet::new();
        let base = commit(&dir, "src/a.rs=1 docs/b.md=1");
        run(&dir, &["checkout", "-q", "-b", "t/1-x"]);
        let head = commit(&dir, "src/a.rs=2");
        // A record commit, then a code commit.
        let rec = commit(&dir, "ops/journal/2026-12-08/0300-x.md=j");
        assert!(push_records_only(
            &mut git,
            "refs/heads/main",
            &head,
            &rec,
            &none
        ));
        // #1134: refs that are not object ids (both, only `after`, only `before`), naming this
        // same record-only range (HEAD~1 is `head`, HEAD is `rec`), so only the object-id check
        // makes the result false.
        assert_eq!(
            run(&dir, &["rev-parse", "HEAD~1", "HEAD"]),
            format!("{head}\n{rec}")
        );
        assert!(!push_records_only(
            &mut git,
            "refs/heads/main",
            "HEAD~1",
            "HEAD",
            &none
        ));
        assert!(!push_records_only(
            &mut git,
            "refs/heads/main",
            &head,
            "HEAD",
            &none
        ));
        assert!(!push_records_only(
            &mut git,
            "refs/heads/main",
            "HEAD~1",
            &rec,
            &none
        ));
        let code = commit(&dir, "src/a.rs=3");
        assert!(!push_records_only(
            &mut git,
            "refs/heads/main",
            &rec,
            &code,
            &none
        ));
        assert!(!push_records_only(
            &mut git,
            "refs/heads/main",
            &head,
            &code,
            &none
        ));
        // main moves on in another file; a clean merge of it is a record change.
        run(&dir, &["checkout", "-q", "main"]);
        let main2 = commit(&dir, "docs/b.md=2");
        run(&dir, &["checkout", "-q", "t/1-x"]);
        run(&dir, &["merge", "-q", "--no-edit", "--no-ff", &main2]);
        let merged = run(&dir, &["rev-parse", "HEAD"]);
        assert!(push_records_only(
            &mut git,
            "refs/heads/main",
            &code,
            &merged,
            &none
        ));
        // The same merge, amended to also change code: not a record change.
        std::fs::write(dir.join("src/a.rs"), "4").unwrap();
        run(&dir, &["commit", "-q", "-a", "--amend", "--no-edit"]);
        let evil = run(&dir, &["rev-parse", "HEAD"]);
        assert!(!push_records_only(
            &mut git,
            "refs/heads/main",
            &code,
            &evil,
            &none
        ));
        // R1.1: a clean --no-ff merge of a commit not on main that changes code.
        run(&dir, &["reset", "-q", "--hard", &merged]);
        run(&dir, &["checkout", "-q", "-b", "side"]);
        let side = commit(&dir, "src/a.rs=5");
        run(&dir, &["checkout", "-q", "t/1-x"]);
        run(&dir, &["merge", "-q", "--no-edit", "--no-ff", &side]);
        let smuggled = run(&dir, &["rev-parse", "HEAD"]);
        assert!(!push_records_only(
            &mut git,
            "refs/heads/main",
            &merged,
            &smuggled,
            &none
        ));
        // A conflicted merge of main, resolved: not a record change.
        run(&dir, &["reset", "-q", "--hard", &merged]);
        run(&dir, &["checkout", "-q", "main"]);
        let main3 = commit(&dir, "src/a.rs=6");
        run(&dir, &["checkout", "-q", "t/1-x"]);
        let _ = std::process::Command::new("git")
            .args(["merge", "-q", "--no-edit", &main3])
            .current_dir(&dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        std::fs::write(dir.join("src/a.rs"), "7").unwrap();
        run(&dir, &["commit", "-q", "-a", "--no-edit"]);
        let resolved = run(&dir, &["rev-parse", "HEAD"]);
        assert!(!push_records_only(
            &mut git,
            "refs/heads/main",
            &merged,
            &resolved,
            &none
        ));
        // An unknown object id: not a record change.
        assert!(!push_records_only(
            &mut git,
            "refs/heads/main",
            &base,
            &"0".repeat(40),
            &none
        ));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn head_current_compares_with_github() {
        assert!(head_current("a1", Some("a1")));
        assert!(head_current("a1", None));
        assert!(!head_current("a1", Some("b2")));
        assert!(!head_current("a1", Some("")));
    }

    #[test]
    fn oids() {
        assert!(oid(&"a".repeat(40)));
        assert!(oid(&"0".repeat(64)));
        assert!(!oid(&"a".repeat(39)));
        assert!(!oid(&format!("-{}", "a".repeat(40))));
        assert!(!oid("HEAD"));
    }
}
