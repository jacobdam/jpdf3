//! `cargo xtask next-session --from` on built fixtures (specs/tooling/next-session.md). The base
//! fixture selects nothing but step 11 (`planner`); each test changes one input so one step applies, and
//! its near misses change one filter so it doesn't.
#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const TAG: &str = "🤖 jpdf-agent";
const ISSUES: &str = "https://github.com/jacobdam/jpdf3/issues/";
const FLOOR: &str = "2026-11-23T00:00:00Z";

fn owner_reply(body: &str) -> String {
    format!(r#"{{"author":{{"login":"jacobdam"}},"body":{body:?}}}"#)
}

fn done(n: u64) -> String {
    owner_reply(&format!("{TAG} done: {ISSUES}{n}\n- merged"))
}

fn labels(names: &[&str]) -> String {
    let l: Vec<String> = names
        .iter()
        .map(|n| format!(r#"{{"name":{n:?}}}"#))
        .collect();
    format!("[{}]", l.join(","))
}

fn issue(n: u64, title: &str, l: &[&str]) -> String {
    full_issue(n, title, l, "", "null")
}

/// An issue with a body and a milestone (`milestone`: JSON, `null` or `{"title":"M0"}`),
/// created before every record of the fixtures (so step 11's rerun never sees it as new).
fn full_issue(n: u64, title: &str, l: &[&str], body: &str, milestone: &str) -> String {
    format!(
        r#"{{"number":{n},"title":{title:?},"labels":{},"body":{body:?},"milestone":{milestone},"createdAt":"{OLD}"}}"#,
        labels(l)
    )
}

const OLD: &str = "2026-11-20T00:00:00Z";

/// The same issue object with its `createdAt` (always last) replaced by the JSON `value`, or
/// removed when `value` is empty.
fn set_created(issue_json: &str, value: &str) -> String {
    let key = format!(r#","createdAt":"{OLD}""#);
    assert!(
        issue_json.contains(&key),
        "issue object without createdAt: {issue_json}"
    );
    let head = issue_json.rsplit_once(&key).map_or(issue_json, |(h, _)| h);
    if value.is_empty() {
        format!("{head}}}")
    } else {
        format!(r#"{head},"createdAt":{value}}}"#)
    }
}

/// An issue in milestone `m` (JSON) with labels `l`, created at `at` (step 11's rerun).
fn filed(n: u64, l: &[&str], m: &str, at: &str) -> String {
    set_created(&full_issue(n, "SECRET title", l, "", m), &format!("{at:?}"))
}

/// A `ready` issue in milestone `m` with this body.
fn ready(n: u64, m: &str, l: &[&str], body: &str) -> String {
    // A product-area issue (`AREAS`' `engine`), so step 10's product queue takes it (ADR 0027).
    let mut all = vec!["ready", "area:engine"];
    all.extend_from_slice(l);
    full_issue(
        n,
        "r",
        &all,
        body,
        &format!(r#"{{"title":{m:?},"number":1}}"#),
    )
}

// Times (Unix seconds): now is 2026-11-24T06:00:00Z; the last audit record is 2 hours old, the
// last retro record 4 hours old (2026-11-24T02:00:00Z), so both are dated today (UTC) and the
// daily retro (ADR 0018 clause 2) is not due.
const NOW: i64 = 1_795_500_000;
/// 2026-11-30T00:00:00Z: a `now.txt` after the 2026-11-29 feed times of the #679, #680 and
/// ADR 0020 fixtures, so their owner comments are past the owner feed's quiet period (#694).
const LATE: i64 = 1_795_996_800;
const DAY: i64 = 86_400;
const WEEK: i64 = 7 * DAY;
const AUDIT_T: i64 = NOW - 2 * HOUR;
const RETRO_T: i64 = NOW - 4 * HOUR;
const HOUR: i64 = 3600;
const ROOT_T: i64 = 1_795_000_000;

/// One commit of `main-log.txt` (`--format=commit %H %ct %s --name-status`).
fn commit(id: u64, time: i64, subject: &str, files: &[(&str, &str)]) -> String {
    // The id leads the hash, so the 7-character short form is `{id:07x}`.
    let mut out = format!("commit {:0<40} {time} {subject}\n\n", format!("{id:07x}"));
    for (st, path) in files {
        out.push_str(&format!("{st}\t{path}\n"));
    }
    out
}

/// The base log's commits, oldest last: a product merge after the audit record, the audit
/// record (which also changes product code), the retro record, a revert before it, the root.
fn base_log() -> Vec<String> {
    vec![
        commit(
            105,
            NOW - 3600,
            "feature (#10)",
            &[("M", "crates/a/src/lib.rs"), ("M", "ops/journal/x.md")],
        ),
        commit(
            104,
            AUDIT_T,
            "Audit 0006 (#9)",
            &[("A", "docs/audits/0006.md"), ("M", "crates/b.rs")],
        ),
        commit(
            103,
            RETRO_T,
            "Retro 0001 (#8)",
            &[("A", "docs/retros/0001.md")],
        ),
        commit(
            102,
            RETRO_T - 100,
            "Revert \"x\" (#7)",
            &[("M", "crates/z.rs")],
        ),
        commit(
            101,
            ROOT_T,
            "Add plan",
            &[("A", "PLAN.md"), ("A", "docs/PRODUCT.md")],
        ),
    ]
}

/// `main-log.txt` with `newer` commits on top of the base log.
fn log_with(newer: &[String]) -> (&'static str, Option<String>) {
    let mut all = newer.to_vec();
    all.extend(base_log());
    ("main-log.txt", Some(all.concat()))
}

fn labeled(label: &str, at: &str) -> String {
    format!(r#"{{"event":"labeled","created_at":{at:?},"label":{{"name":{label:?}}}}}"#)
}

fn blocked_issue(n: u64, events: &[String]) -> String {
    format!(r#"{{"number":{n},"events":[{}]}}"#, events.join(","))
}

const GREEN: &str = r#"[{"__typename":"CheckRun","name":"policy","conclusion":"SUCCESS"},
 {"__typename":"CheckRun","name":"project-linux","conclusion":""},
 {"__typename":"StatusContext","context":"ai-review","state":"SUCCESS","startedAt":"2026-11-23T00:00:00Z"}]"#;

/// An agent PR: its body starts with the tag.
fn pr(n: u64, state: &str, body: &str, branch: &str, l: &[&str], rollup: &str) -> String {
    raw_pr(n, state, &format!("{TAG} {body}"), branch, l, rollup)
}

/// A PR with exactly this body (untagged: the owner's). `mergeable` is what `gh` shows live:
/// `MERGEABLE` for an open PR, `UNKNOWN` for a merged or closed one.
fn raw_pr(n: u64, state: &str, body: &str, branch: &str, l: &[&str], rollup: &str) -> String {
    let m = if state == "OPEN" {
        "MERGEABLE"
    } else {
        "UNKNOWN"
    };
    format!(
        r#"{{"number":{n},"state":{state:?},"isDraft":false,"autoMergeRequest":null,"createdAt":"2026-11-20T00:00:00Z","body":{body:?},"headRefName":{branch:?},"labels":{},"statusCheckRollup":{rollup},"mergeable":"{m}"}}"#,
        labels(l)
    )
}

/// The same PR object with its `mergeable` field (always last) replaced by the JSON `value`,
/// or removed when `value` is empty.
fn set_mergeable(pr_json: &str, value: &str) -> String {
    let key = r#","mergeable":"#;
    assert!(
        pr_json.contains(key),
        "pr object without mergeable: {pr_json}"
    );
    let head = pr_json.rsplit_once(key).map_or(pr_json, |(h, _)| h);
    if value.is_empty() {
        format!("{head}}}")
    } else {
        format!(r#"{head},"mergeable":{value}}}"#)
    }
}

fn feed_issue(n: u64) -> String {
    format!(r#"{{"kind":"issue","number":{n},"title":"t","labels":[],"is_pr":false,"body":"b"}}"#)
}

fn feed_comment(kind: &str, url: &str, at: &str) -> String {
    format!(r#"{{"kind":{kind:?},"url":{url:?},"created_at":{at:?},"stale":false,"body":"b"}}"#)
}

fn run_entry(id: u64, status: &str, conclusion: &str, event: &str) -> String {
    format!(
        r#"{{"databaseId":{id},"status":{status:?},"conclusion":{conclusion:?},"event":{event:?},"updatedAt":"{OLD}"}}"#
    )
}

/// The base inputs: an owner issue with its done: reply, a pre-floor owner comment, a green
/// open PR and a merged one, a deferred sev:high issue, a red PR run and a green main run,
/// and worktrees on both PR branches plus a non-`t/` branch.
fn base() -> Vec<(&'static str, String)> {
    vec![
        (
            "feed.jsonl",
            format!(
                "{}\n\n{}\n",
                feed_issue(238),
                feed_comment(
                    "comment",
                    &format!("{ISSUES}31#issuecomment-70"),
                    "2026-11-20T16:51:14Z"
                )
            ),
        ),
        ("floor.txt", format!("{FLOOR}\n")),
        (
            "owner-open.json",
            format!(
                r#"[{{"number":238,"labels":{},"comments":[{},{{"author":null,"body":"x"}}]}}]"#,
                labels(&["human"]),
                done(238)
            ),
        ),
        ("owner-closed.json", "[]".to_owned()),
        (
            "prs.json",
            format!(
                "[{},{}]",
                pr(300, "OPEN", "Closes #301", "t/301-y", &[], GREEN),
                pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]")
            ),
        ),
        (
            "issues.json",
            format!(
                "[{},{},{}]",
                ready(301, "M0", &[], ""),
                issue(146, "memory", &["security", "sev:high", "deferred"]),
                issue(150, "low", &["security", "sev:low"])
            ),
        ),
        (
            "runs.json",
            format!(
                "[{},{}]",
                run_entry(11, "completed", "failure", "pull_request"),
                run_entry(10, "completed", "success", "push")
            ),
        ),
        ("now.txt", format!("{NOW}\n")),
        ("main-log.txt", base_log().concat()),
        ("tags.txt", format!("m0 {}\nv1 {}\n", RETRO_T - 1, NOW - 10)),
        (
            "milestones.json",
            r#"[{"title":"M10","number":11},{"title":"M1","number":2},{"title":"M0","number":1},{"title":"Mx","number":12}]"#
                .to_owned(),
        ),
        (
            "blocked.json",
            format!(
                "[{},{},{}]",
                blocked_issue(
                    187,
                    &[
                        labeled("ready", "2026-11-20T00:00:00Z"),
                        labeled("blocked", "2026-11-24T03:00:00Z")
                    ]
                ),
                blocked_issue(188, &[labeled("blocked", "2026-11-24T02:00:01Z")]),
                blocked_issue(
                    189,
                    &[
                        labeled("blocked", "2026-11-24T02:00:00Z"),
                        r#"{"event":"commented","created_at":"2026-11-23T00:00:00Z"}"#.to_owned()
                    ]
                )
            ),
        ),
        ("records.txt", base_records()),
        ("queue.md", BASE_QUEUE.to_owned()),
        // The work mix (ADR 0027 clause 8): no issue is listed, so no record is a work record,
        // and the mix isn't measured.
        ("all-issues.json", "[]".to_owned()),
        // No open design PR, so no ready events (#314).
        ("design-ready.json", "[]".to_owned()),
        // No park candidate's timeline (#679).
        ("parked.json", "[]".to_owned()),
        // No route issue (ADR 0020, #685).
        ("owner-work.json", "[]".to_owned()),
        ("areas.toml", AREAS.to_owned()),
        // PR 300 was held and released: not held.
        (
            "holds.json",
            format!(
                r#"[{{"number":300,"comments":[{},{}]}}]"#,
                cmd("jacobdam", "/hold", "2026-11-23T01:00:00Z"),
                cmd("jacobdam", "/release", "2026-11-23T02:00:00Z")
            ),
        ),
        (
            "worktrees.txt",
            "worktree /w/main\nHEAD a\nbranch refs/heads/main\n\nworktree /w/a\nHEAD b\nbranch refs/heads/t/298-x\n\n\
             worktree /w/b\nHEAD c\nbranch refs/heads/t/301-y\n\nworktree /w/c\nHEAD d\nbranch refs/heads/owner/x\n\n\
             worktree /w/d\nHEAD e\ndetached\n"
                .to_owned(),
        ),
    ]
}

/// `ops/areas.toml`: ADR 0027's `[capacity]` table, one product area and the two process areas
/// issue-lint requires.
const AREAS: &str = "[capacity]\nproduct = 3\nops = 1\nwindow = 12\n\n[[area]]\nname = \"engine\"\nkind = \"product\"\npaths = [\"crates/\"]\n\n\
                     [[area]]\nname = \"process\"\nkind = \"process\"\npaths = [\"ops/\"]\n\n\
                     [[area]]\nname = \"records\"\nkind = \"process\"\npaths = [\"ops/journal/\"]\n";

/// `ops/QUEUE.md` on origin/main: it plans the current milestone, M0 (step 8 near miss).
const BASE_QUEUE: &str = "# QUEUE\n\nMilestone: M0\nPlanned: 2026-11-23\n";

/// A JSON string: `{:?}` writes a control character such as U+000B as `\u{b}`, which JSON
/// lacks (#630's tests put such characters in comment bodies).
fn json_str(s: &str) -> String {
    let mut o = String::from('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if u32::from(c) < 0x20 => o.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// A PR comment of `holds.json`.
fn cmd(login: &str, body: &str, at: &str) -> String {
    let body = json_str(body);
    format!(r#"{{"author":{{"login":{login:?}}},"body":{body},"createdAt":{at:?}}}"#)
}

/// `holds.json` with one entry per (PR, comments).
fn holds(entries: &[(u64, &[String])]) -> (&'static str, Option<String>) {
    let e: Vec<String> = entries
        .iter()
        .map(|(n, c)| format!(r#"{{"number":{n},"comments":[{}]}}"#, c.join(",")))
        .collect();
    ("holds.json", Some(format!("[{}]", e.join(","))))
}

#[test]
fn step3_skips_a_pr_on_the_owners_hold() {
    // PR 300 fails (no ai-review); its issue 301 is the base's ready issue.
    let failing = set(
        "prs.json",
        format!(
            "[{},{}]",
            pr(300, "OPEN", "Closes #301", "t/301-y", &[], "[]"),
            pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]")
        ),
    );
    let on = |c: &[String]| pick(&[failing.clone(), holds(&[(300, c)])]);
    let h = |at: &str| cmd("jacobdam", "/hold", at);
    let r = |at: &str| cmd("jacobdam", "/release", at);
    const T1: &str = "2026-11-24T01:00:00Z";
    const T2: &str = "2026-11-24T02:00:00Z";
    // Unheld: picked.
    assert_eq!(on(&[]), "worker own-pr #300");
    // Held: not picked; the linked issue stays in flight, so step 10 doesn't take #301.
    assert_eq!(on(&[h(T1)]), "planner");
    assert_eq!(on(&[r(T1), h(T2)]), "planner", "hold after release");
    assert_eq!(on(&[h(T2), r(T1)]), "planner", "list order doesn't matter");
    assert_eq!(on(&[r(T1), h(T1)]), "planner", "a tie goes by list order");
    // #630: the first word, in any ASCII case, ending at ASCII whitespace or the end.
    for held in [
        "/Hold",
        "/HOLD",
        "/hold now",
        "/hold\r\nwait",
        "/hold\twait",
        "/hold\u{c}",
    ] {
        assert_eq!(
            on(&[cmd("jacobdam", held, T1)]),
            "planner",
            "{held:?} holds"
        );
    }
    // Near misses: picked.
    let picked = "worker own-pr #300";
    assert_eq!(on(&[h(T1), r(T2)]), picked, "released");
    assert_eq!(on(&[r(T2), h(T1)]), picked, "released, list order");
    assert_eq!(on(&[h(T1), r(T1)]), picked, "a tie goes by list order");
    assert_eq!(
        on(&[cmd("jacobdam", &format!("/hold {TAG}"), T1)]),
        picked,
        "tagged"
    );
    assert_eq!(on(&[cmd("someone", "/hold", T1)]), picked, "not the owner");
    assert_eq!(
        on(&[cmd("jacobdam", " /hold", T1)]),
        picked,
        "not at the start"
    );
    assert_eq!(
        on(&[cmd("jacobdam", "please /hold", T1)]),
        picked,
        "later text"
    );
    // #630: another word that starts with a command is no command, never a hold or a release.
    for other in [
        "/holdx",
        "/hold,",
        "/hold.",
        "/hold\u{b}",
        "/hold\u{a0}",
        "/holding",
    ] {
        assert_eq!(on(&[cmd("jacobdam", other, T1)]), picked, "{other:?}");
    }
    // A tagged or stranger's /release doesn't lift the owner's hold.
    assert_eq!(on(&[h(T1), cmd("someone", "/release", T2)]), "planner");
    assert_eq!(
        on(&[h(T1), cmd("jacobdam", &format!("{TAG} /release"), T2)]),
        "planner"
    );
    assert_eq!(
        on(&[
            h(T1),
            cmd("jacobdam", "/release x", T2),
            cmd("jacobdam", "ok", "2026-11-25T00:00:00Z")
        ]),
        picked,
        "an ordinary comment after the release changes nothing"
    );
    // #630 (audit 0007 AS.1): `/Release` releases, and `/Hold` on a held PR holds, not releases.
    for later in ["/Release", "/RELEASE", "/release\r\n"] {
        assert_eq!(
            on(&[h(T1), cmd("jacobdam", later, T2)]),
            picked,
            "{later:?} releases"
        );
    }
    for later in ["/Hold", "/HOLD now", "/hold"] {
        assert_eq!(
            on(&[h(T1), cmd("jacobdam", later, T2)]),
            "planner",
            "{later:?} keeps the hold"
        );
    }
    // Owner text whose first word only starts with `/release` releases nothing.
    for later in [
        "/release-notes look wrong",
        "/releases",
        "/release:",
        "/Release,",
    ] {
        assert_eq!(
            on(&[h(T1), cmd("jacobdam", later, T2)]),
            "planner",
            "{later:?} is no release"
        );
    }
    // R1.3: nor does one that only starts with `/hold` release a held PR, or hold a released one.
    assert_eq!(
        on(&[h(T1), cmd("jacobdam", "/holdx", T2)]),
        "planner",
        "/holdx is no release"
    );
    for later in ["/holdx", "/HOLD!"] {
        assert_eq!(
            on(&[h(T1), r(T2), cmd("jacobdam", later, "2026-11-24T03:00:00Z")]),
            picked,
            "{later:?} is no hold"
        );
    }
    assert_eq!(
        on(&[h(T1), cmd("jacobdam", "/release 🤖 JPDF-Agent", T2)]),
        "planner",
        "the tag in other case: no command"
    );
    assert_eq!(
        on(&[cmd("jacobdam", "/hold 🤖 JPDF-AGENT", T1)]),
        picked,
        "the tag in other case: no command"
    );
    // R1.2: step 1 treats a held failing PR like a green one: its owner issue and an owner
    // comment its body names wait for the /release.
    let url = format!("{ISSUES}777#issuecomment-1");
    let linking = set(
        "prs.json",
        format!(
            "[{},{}]",
            pr(
                300,
                "OPEN",
                &format!("Closes #260\nOwner instruction: {url}"),
                "t/301-y",
                &[],
                "[]"
            ),
            pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]")
        ),
    );
    let feed = feed_plus(&[feed_issue(260)]);
    assert_eq!(
        pick(&[linking.clone(), feed.clone(), holds(&[(300, &[])])]),
        format!("owner-feed {ISSUES}260")
    );
    assert_eq!(
        pick(&[linking.clone(), feed, holds(&[(300, &[h(T1)])])]),
        "worker ready #301",
        "the base's ready issue #301 is no longer linked"
    );
    let comment = feed_plus(&[feed_comment("comment", &url, FLOOR)]);
    // #686: unheld, the failing PR routes the comment its line names, so step 1 picks the PR
    // as the route (the comment's own pick until then); held, nothing (ADR 0020 Verification).
    assert_eq!(
        pick(&[linking.clone(), comment.clone(), holds(&[(300, &[])])]),
        "worker owner-routed #300"
    );
    assert_eq!(
        pick(&[linking, comment, holds(&[(300, &[h(T1)])])]),
        "worker ready #301"
    );
    // R1.3: two held PRs are noted lowest first, whatever the list order.
    let two = set(
        "prs.json",
        format!(
            "[{},{},{}]",
            pr(305, "OPEN", "", "t/9-b", &[], "[]"),
            pr(300, "OPEN", "Closes #301", "t/301-y", &[], "[]"),
            pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]")
        ),
    );
    let o = run_with(&[two, holds(&[(305, &[h(T1)]), (300, &[h(T1)])])]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.starts_with("planner\n"), "{out}");
    let (a, b) = (
        out.find("PR #300 is").unwrap(),
        out.find("PR #305 is").unwrap(),
    );
    assert!(a < b, "{out}");
    // A hold on another PR number doesn't hold this one.
    assert_eq!(
        pick(&[failing.clone(), holds(&[(301, &[h(T1)]), (300, &[])])]),
        picked
    );
    // A comment with a null author (a deleted account) is not the owner's.
    let ghost = r#"{"author":null,"body":"/hold","createdAt":"2026-11-24T01:00:00Z"}"#;
    assert_eq!(on(&[ghost.to_owned()]), picked);
    // The brief notes the held PR.
    let o = run_with(&[failing.clone(), holds(&[(300, &[h(T1)])])]).unwrap();
    assert_eq!(o.status.code(), Some(0));
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains(
            "\n- PR #300 is on the owner's /hold (no /release after it): step 3 doesn't pick it\n"
        ),
        "{out}"
    );
    // A held green PR is noted too; a held merged PR is not.
    let o = run_with(&[holds(&[(300, &[h(T1)]), (299, &[h(T1)])])]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.contains("- PR #300 is on the owner's /hold"), "{out}");
    assert!(!out.contains("PR #299"), "{out}");
    // Malformed: exit 1.
    for bad in [
        r#"[{"number":300}]"#.to_owned(),
        r#"{}"#.to_owned(),
        r#"[{"number":300,"comments":[{"author":{"login":"jacobdam"},"body":"/hold"}]}]"#
            .to_owned(),
        r#"[{"number":300,"comments":[{"author":{"login":"jacobdam"}}]}]"#.to_owned(),
    ] {
        let o = run_with(&[set("holds.json", bad.clone())]).unwrap();
        assert_eq!(o.status.code(), Some(1), "{bad}");
        assert!(o.stdout.is_empty(), "{bad}");
    }
    // A non-command comment needs no createdAt.
    let plain = r#"[{"number":300,"comments":[{"author":{"login":"jacobdam"},"body":"hi"}]}]"#;
    assert_eq!(
        pick(&[failing, set("holds.json", plain.to_owned())]),
        picked
    );
}

#[test]
fn step3_skips_the_owners_own_pr_on_an_owner_branch() {
    // #298: PR 300 fails (no ai-review) and is tagged (the owner's interactive session wrote
    // it); its issue 301 is the base's ready issue.
    // Only the main worktree, so a PR branch other than t/301-y leaves no leftover (rule f).
    let wt = set(
        "worktrees.txt",
        "worktree /w/main\nHEAD a\nbranch refs/heads/main\n".to_owned(),
    );
    let on = |branch: &str| {
        set(
            "prs.json",
            format!(
                "[{},{}]",
                pr(300, "OPEN", "Closes #301", branch, &[], "[]"),
                pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]")
            ),
        )
    };
    // The owner's branch: not picked; the linked issue stays in flight, so step 10 doesn't
    // take #301 either.
    assert_eq!(pick(&[wt.clone(), on("owner/hold-automerge")]), "planner");
    assert_eq!(
        pick(&[wt.clone(), on("owner/")]),
        "planner",
        "the bare prefix"
    );
    // Near misses: picked.
    for branch in [
        "t/301-y",
        "owner",
        "owners/x",
        "Owner/x",
        "t/owner/x",
        " owner/x",
        "x-owner/y",
    ] {
        assert_eq!(
            pick(&[wt.clone(), on(branch)]),
            "worker own-pr #300",
            "{branch}"
        );
    }
    // The brief notes it, once, without the branch name.
    let o = run_with(&[wt.clone(), on("owner/hold-automerge")]).unwrap();
    assert_eq!(o.status.code(), Some(0));
    let out = String::from_utf8(o.stdout).unwrap();
    let note = "\n- PR #300 is the owner's own change (an owner/ branch, AUTOMATION.md §6.1): step 3 doesn't pick it\n";
    assert_eq!(out.matches(note).count(), 1, "{out}");
    assert!(!out.contains("hold-automerge"), "{out}");
    // A merged or closed owner PR is not noted, and doesn't hold the issue.
    for state in ["MERGED", "CLOSED"] {
        let gone = set(
            "prs.json",
            format!("[{}]", pr(300, state, "Closes #301", "owner/x", &[], "[]")),
        );
        let o = run_with(&[wt.clone(), gone]).unwrap();
        let out = String::from_utf8(o.stdout).unwrap();
        assert!(out.starts_with("worker ready #301\n"), "{state}: {out}");
        assert!(!out.contains("PR #300"), "{state}: {out}");
    }
    // A green owner PR is noted too (it waits on the owner either way).
    let green = set(
        "prs.json",
        format!(
            "[{}]",
            pr(300, "OPEN", "Closes #301", "owner/x", &[], GREEN)
        ),
    );
    let o = run_with(&[wt.clone(), green]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.starts_with("planner\n"), "{out}");
    assert!(out.contains(note), "{out}");
    // Held and on the owner's branch: both notes.
    let o = run_with(&[
        wt.clone(),
        on("owner/x"),
        holds(&[(300, &[cmd("jacobdam", "/hold", "2026-11-24T01:00:00Z")])]),
    ])
    .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.starts_with("planner\n"), "{out}");
    assert!(out.contains(note), "{out}");
    assert!(out.contains("- PR #300 is on the owner's /hold"), "{out}");
    // R1.1: owner-branch notes come lowest number first, after the held ones, whatever the
    // list order.
    let mixed = set(
        "prs.json",
        format!(
            "[{},{},{}]",
            pr(302, "OPEN", "", "owner/b", &[], "[]"),
            pr(300, "OPEN", "", "t/301-y", &[], "[]"),
            pr(301, "OPEN", "", "owner/a", &[], "[]")
        ),
    );
    let o = run_with(&[
        wt.clone(),
        mixed,
        holds(&[(300, &[cmd("jacobdam", "/hold", "2026-11-24T01:00:00Z")])]),
    ])
    .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.starts_with("worker ready #301\n"),
        "none links #301: {out}"
    );
    let at = |s: &str| out.find(s).unwrap_or_else(|| panic!("{s}: {out}"));
    let (h, a, b) = (
        at("- PR #300 is on the owner's /hold"),
        at("- PR #301 is the owner's own change"),
        at("- PR #302 is the owner's own change"),
    );
    assert!(h < a && a < b, "{out}");
    // Step 1: an owner issue the owner's PR closes, and an owner comment its body names, wait
    // for that PR, as for a held one.
    let url = format!("{ISSUES}777#issuecomment-1");
    let linking = |branch: &str| {
        set(
            "prs.json",
            format!(
                "[{}]",
                pr(
                    300,
                    "OPEN",
                    &format!("Closes #260\nOwner instruction: {url}"),
                    branch,
                    &[],
                    "[]"
                )
            ),
        )
    };
    let feed = feed_plus(&[feed_issue(260)]);
    assert_eq!(
        pick(&[wt.clone(), linking("t/260-x"), feed.clone()]),
        format!("owner-feed {ISSUES}260")
    );
    assert_eq!(
        pick(&[wt.clone(), linking("owner/x"), feed]),
        "worker ready #301",
        "the base's ready issue #301 is no longer linked"
    );
    let comment = feed_plus(&[feed_comment("comment", &url, FLOOR)]);
    // #686: on a `t/` branch the failing PR is the comment's route, picked by step 1 (the
    // comment's own pick until then); on an `owner/` branch, nothing (ADR 0020 Verification).
    assert_eq!(
        pick(&[wt.clone(), linking("t/260-x"), comment.clone()]),
        "worker owner-routed #300"
    );
    assert_eq!(
        pick(&[wt.clone(), linking("owner/x"), comment]),
        "worker ready #301"
    );
}

/// `records.txt` lines (`<path>\t<line>`).
fn records(lines: &[(&str, &str)]) -> String {
    lines.iter().map(|(p, l)| format!("{p}\t{l}\n")).collect()
}

/// Step 11's near misses: a Planner record dated yesterday (NOW is 2026-11-24T06:00:00Z), and
/// today a worker record, a record whose first word only starts with `planner`, and `planner`
/// as a later word.
fn base_records() -> String {
    records(&[
        ("ops/journal/2026-11-23/2350-a.md", "- Session: planner"),
        (
            "ops/journal/2026-11-24/0100-b.md",
            "- Session: worker ready #301",
        ),
        ("ops/journal/2026-11-24/0200-c.md", "- Session: planners"),
        (
            "ops/journal/2026-11-24/0300-d.md",
            "- Session: worker planner",
        ),
        ("ops/journal/2026-11-24/0400-e.md", "- Session: Planner"),
    ])
}

static N: AtomicUsize = AtomicUsize::new(0);

/// One file of `base()` (empty if there is none).
fn base_of(name: &str) -> String {
    base()
        .into_iter()
        .find(|(n, _)| *n == name)
        .map(|(_, t)| t)
        .unwrap_or_default()
}

/// Writes `base()` with `changes` applied (`None` removes the file) and runs the scheduler.
fn run_with(changes: &[(&str, Option<String>)]) -> std::io::Result<Output> {
    run_command("next-session", changes)
}

/// `cargo xtask <command> --from <dir>` on base() with `changes` (`None` removes a file).
fn run_command(command: &str, changes: &[(&str, Option<String>)]) -> std::io::Result<Output> {
    let dir = fixture_dir(changes)?;
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args([command, "--from", &dir.to_string_lossy()])
        .output()
}

/// A fresh `--from` directory holding base() with `changes` applied (`None` removes a file).
fn fixture_dir(changes: &[(&str, Option<String>)]) -> std::io::Result<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "next-session-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    let mut files: Vec<(String, String)> =
        base().into_iter().map(|(n, t)| (n.to_owned(), t)).collect();
    for (name, text) in changes {
        files.retain(|(n, _)| n != name);
        if let Some(t) = text {
            files.push(((*name).to_owned(), t.clone()));
        }
    }
    for (name, text) in &files {
        fs::write(dir.join(name), text)?;
    }
    Ok(dir)
}

/// The first line printed, or a description of the failure (so the caller's assertion shows it).
fn pick(changes: &[(&str, Option<String>)]) -> String {
    match run_with(changes) {
        Err(e) => format!("io error: {e}"),
        Ok(o) if o.status.code() != Some(0) => format!(
            "exit {:?}: {}",
            o.status.code(),
            String::from_utf8_lossy(&o.stderr)
        ),
        Ok(o) => feed_line(&String::from_utf8_lossy(&o.stdout)),
    }
}

/// The first line of a brief; for an `owner-feed` pick (ADR 0020, #694), followed by the items
/// its Load list names (each `- https://…` line, in order), so an assertion pins which items
/// the batch holds, as the per-item picks' first lines did.
fn feed_line(out: &str) -> String {
    let first = out.lines().next().unwrap_or_default();
    if first != "owner-feed" {
        return first.to_owned();
    }
    // Only the Load block: the lines after `Load:` up to the next line that isn't an entry.
    let items: Vec<&str> = out
        .lines()
        .skip_while(|l| *l != "Load:")
        .skip(1)
        .map_while(|l| l.strip_prefix("- "))
        .filter(|l| l.starts_with("https://"))
        .collect();
    format!("{first} {}", items.join(" "))
}

fn set(name: &str, text: String) -> (&str, Option<String>) {
    (name, Some(text))
}

/// base() with `extra` objects appended to the JSON array in `name`.
fn plus(name: &'static str, extra: &[String]) -> (&'static str, Option<String>) {
    let text = base_of(name);
    let t = text.trim();
    let inner = t
        .strip_prefix('[')
        .and_then(|r| r.strip_suffix(']'))
        .unwrap_or_default();
    let mut items: Vec<String> = Vec::new();
    if !inner.trim().is_empty() {
        items.push(inner.to_owned());
    }
    items.extend(extra.iter().cloned());
    (name, Some(format!("[{}]", items.join(","))))
}

fn feed_plus(lines: &[String]) -> (&'static str, Option<String>) {
    let text = base_of("feed.jsonl");
    ("feed.jsonl", Some(format!("{text}{}\n", lines.join("\n"))))
}

#[test]
fn base_is_planner_with_notes() {
    let o = run_with(&[]).unwrap();
    assert_eq!(o.status.code(), Some(0));
    let out = String::from_utf8(o.stdout).unwrap();
    assert_eq!(
        out,
        "planner\n\nRule: j (nothing applies and no Session: planner record is dated today): the Planner\n\
         Load:\n- ops/tick/planner.md\n- ops/QUEUE.md\n- PLAN.md §8\n- ops/tick/design-technical.md step 5\n\
         Notes:\n- worktree on t/298-x: its PRs (#299) are merged or closed; remove it\n\
         - work mix: not measured (0 of the 20 work records it needs)\n"
    );
}

/// Step 11: a `Session: planner` record dated today (UTC) makes it `idle`.
fn with_records(extra: &[(&str, &str)], now: i64) -> String {
    pick(&[
        set(
            "records.txt",
            format!("{}{}", base_records(), records(extra)),
        ),
        set("now.txt", format!("{now}\n")),
    ])
}

#[test]
fn step11_idle_when_the_planner_ran_today() {
    let today = ("ops/journal/2026-11-24/0500-p.md", "- Session: planner");
    let o = run_with(&[set(
        "records.txt",
        format!("{}{}", base_records(), records(&[today])),
    )])
    .unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        "idle\n\nRule: j (nothing applies and the Planner ran today): exit now, write no record\nLoad:\n\
         Notes:\n- worktree on t/298-x: its PRs (#299) are merged or closed; remove it\n"
    );
    // Words after the type don't matter; nor does the order of the lines.
    let later = (
        "ops/journal/2026-11-24/0000-p.md",
        "- Session: planner  queue #5",
    );
    assert_eq!(with_records(&[later], NOW), "idle");
    let first = set(
        "records.txt",
        format!("{}{}", records(&[today]), base_records()),
    );
    assert_eq!(pick(&[first]), "idle");
    // Day boundary: 2026-11-24T00:00:00Z is 1_795_478_400. Only today's record, without the
    // base's yesterday record: a record dated tomorrow doesn't count. A Planner record of
    // 2026-11-20 keeps step 8's 7-day trigger off on both days.
    let midnight = 1_795_478_400;
    let older = ("ops/journal/2026-11-20/0000-p.md", "- Session: planner");
    let only = |now: i64| {
        pick(&[
            set("records.txt", records(&[today, older])),
            set("now.txt", format!("{now}\n")),
        ])
    };
    assert_eq!(only(midnight), "idle");
    assert_eq!(only(midnight - 1), "planner", "a record dated tomorrow");
    // One second before midnight, yesterday's base record is today's.
    assert_eq!(with_records(&[], midnight - 1), "idle");
    assert_eq!(with_records(&[], midnight), "planner");
    // Near misses: another day's directory, a record in a file not under a day directory is
    // malformed (below), and an empty records file.
    let other = ("ops/journal/2026-11-25/0000-p.md", "- Session: planner");
    assert_eq!(with_records(&[other], NOW), "planner");
    // An empty records file has no Planner record in the last 7 days either: step 8 (#244).
    assert_eq!(pick(&[set("records.txt", String::new())]), "planner due");
    // Step 11 comes last: an earlier step still wins over idle.
    let ran = set(
        "records.txt",
        format!("{}{}", base_records(), records(&[today])),
    );
    assert_eq!(
        pick(&[
            ran.clone(),
            plus("issues.json", &[ready(700, "M0", &[], "")])
        ]),
        "worker ready #700"
    );
    assert_eq!(
        pick(&[ran, feed_plus(&[feed_issue(250)])]),
        format!("owner-feed {ISSUES}250")
    );
}

#[test]
fn step11_records_malformed_exit_1() {
    for text in [
        "ops/journal/2026-11-24/a.md - Session: planner\n",
        "ops/journal/2026-11-24/a.md\t-  Session: planner\n",
        "ops/journal/2026-11-24/a.md\tSession: planner\n",
        "ops/journal/2026-11-24.md\t- Session: planner\n",
        "ops/journal/2026-11-24/x/a.md\t- Session: planner\n",
        "ops/journal/2026-11-24/a.txt\t- Session: planner\n",
        "ops/journal/2026-13-24/a.md\t- Session: planner\n",
        "ops/journal/26-11-24/a.md\t- Session: planner\n",
        "docs/2026-11-24/a.md\t- Session: planner\n",
        "ops/journal/2026-11-24/a.md\t- Session: worker\nbad line\n",
    ] {
        let o = run_with(&[set("records.txt", text.to_owned())]).unwrap();
        assert_eq!(o.status.code(), Some(1), "{text:?}");
        assert!(o.stdout.is_empty(), "{text:?}");
    }
    // R1.5: a malformed line after a Planner record dated today still fails (no early return).
    let o = run_with(&[set(
        "records.txt",
        "ops/journal/2026-11-24/a.md\t- Session: planner\nbad line\n".to_owned(),
    )])
    .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty());
    // Parsed whatever is picked.
    let o = run_with(&[
        set("records.txt", "bad\n".to_owned()),
        feed_plus(&[feed_issue(250)]),
    ])
    .unwrap();
    assert_eq!(o.status.code(), Some(1));
}

/// Step 11's rerun (ADR 0015): NOW is 2026-11-24T06:00:00Z. `planners` (0200) and `Planner`
/// (0400) in the base records are dated today and never count as Planner runs.
const M0: &str = r#"{"title":"M0","number":1}"#;
const DAY_DIR: &str = "ops/journal/2026-11-24/";

/// base_records() plus Planner records in these files of today's directory, then the
/// scheduler on base() plus these issues.
fn rerun(planner_files: &[&str], extra: &[String]) -> String {
    let lines: Vec<(String, &str)> = planner_files
        .iter()
        .map(|f| (format!("{DAY_DIR}{f}"), "- Session: planner"))
        .collect();
    let refs: Vec<(&str, &str)> = lines.iter().map(|(p, l)| (p.as_str(), *l)).collect();
    pick(&[
        set(
            "records.txt",
            format!("{}{}", base_records(), records(&refs)),
        ),
        plus("issues.json", extra),
    ])
}

#[test]
fn step11_reruns_the_planner_for_an_issue_filed_after_its_run() {
    // The ADR's example: a record at 00:04, so an issue is new from 00:05:00.
    let at = |t: &str| vec![filed(702, &[], M0, t)];
    assert_eq!(
        rerun(&["0004-planner.md"], &at("2026-11-24T00:04:59Z")),
        "idle"
    );
    assert_eq!(
        rerun(&["0004-planner.md"], &at("2026-11-24T00:05:00Z")),
        "planner new-issues"
    );
    assert_eq!(
        rerun(&["0004-planner.md"], &at("2026-11-23T23:59:59Z")),
        "idle"
    );
    // The minute, not the day: an issue later on the same day as the record is new, an issue
    // of the same day before it isn't (above).
    assert_eq!(
        rerun(&["0004-planner.md"], &at("2026-11-24T05:59:59Z")),
        "planner new-issues"
    );
    // The whole brief: numbers only, in order, never a title (Security); the mix note.
    let o = run_with(&[
        set(
            "records.txt",
            format!(
                "{}{}",
                base_records(),
                records(&[(
                    "ops/journal/2026-11-24/0004-planner.md",
                    "- Session: planner"
                )])
            ),
        ),
        plus(
            "issues.json",
            &[
                filed(703, &[], M0, "2026-11-24T01:00:00Z"),
                filed(702, &[], M0, "2026-11-24T00:05:00Z"),
            ],
        ),
    ])
    .unwrap();
    assert_eq!(o.status.code(), Some(0));
    let out = String::from_utf8(o.stdout).unwrap();
    assert_eq!(
        out,
        "planner new-issues\n\nRule: j (nothing applies, the Planner ran 1 of at most 3 times today, \
         and these issues are new since its newest run: #702, #703): the Planner again, ADR 0015\n\
         Load:\n- ops/tick/planner.md\n- ops/QUEUE.md\n- PLAN.md §8\n- ops/tick/design-technical.md step 5\n\
         Notes:\n- worktree on t/298-x: its PRs (#299) are merged or closed; remove it\n\
         - work mix: not measured (0 of the 20 work records it needs)\n"
    );
    assert!(!out.contains("SECRET"));
    // The Planner record dated yesterday (the base's 2350-a): no rerun, step 11's first run.
    assert_eq!(
        pick(&[plus("issues.json", &at("2026-11-24T00:05:00Z"))]),
        "planner"
    );
    // A `planner due` record counts as a run and as the newest minute.
    let due = |t: &str| {
        pick(&[
            set(
                "records.txt",
                format!(
                    "{}{}",
                    base_records(),
                    records(&[("ops/journal/2026-11-24/0300-p.md", "- Session: planner due")])
                ),
            ),
            plus("issues.json", &at(t)),
        ])
    };
    assert_eq!(due("2026-11-24T03:00:59Z"), "idle");
    assert_eq!(due("2026-11-24T03:01:00Z"), "planner new-issues");
}

#[test]
fn step11_rerun_needs_an_issue_that_is_new() {
    let t = "2026-11-24T01:00:00Z";
    let on = |i: String| rerun(&["0004-planner.md"], &[i]);
    assert_eq!(on(filed(702, &[], M0, t)), "planner new-issues");
    // Labels: ready (with an open dependency, so step 10 doesn't take it), each skip label,
    // in-progress, design (without ready: not step 6's), design-pending, design-product
    // (without ready: not step 8's). Near misses: other labels.
    let dep = set_created(
        &full_issue(702, "r", &["ready"], "Depends on: #146", M0),
        &format!("{t:?}"),
    );
    assert_eq!(on(dep), "idle", "ready");
    for l in [
        "owner-todo",
        "blocked",
        "deferred",
        "in-progress",
        "design",
        "design-pending",
        "design-product",
    ] {
        assert_eq!(on(filed(702, &[l], M0, t)), "idle", "{l}");
    }
    for l in ["bug", "discovery", "readyx", "Design", "design-products"] {
        assert_eq!(on(filed(702, &[l], M0, t)), "planner new-issues", "{l}");
    }
    // Milestones: Ops, a later M<n>, none.
    for m in [r#"{"title":"Ops"}"#, r#"{"title":"M1"}"#, "null"] {
        assert_eq!(on(filed(702, &[], m, t)), "idle", "{m}");
    }
    // In flight: an open agent PR links it. A merged one doesn't.
    let with_pr = |state: &str| {
        pick(&[
            set(
                "records.txt",
                format!(
                    "{}{}",
                    base_records(),
                    records(&[(
                        "ops/journal/2026-11-24/0004-planner.md",
                        "- Session: planner"
                    )])
                ),
            ),
            plus("issues.json", &[filed(702, &[], M0, t)]),
            plus(
                "prs.json",
                &[pr(310, state, "Closes #702", "t/702-x", &[], GREEN)],
            ),
        ])
    };
    assert_eq!(with_pr("OPEN"), "idle");
    assert_eq!(with_pr("MERGED"), "planner new-issues");
    // An earlier step outranks the rerun: a ready issue (step 10), an owner issue (step 1).
    assert_eq!(
        rerun(
            &["0004-planner.md"],
            &[filed(702, &[], M0, t), ready(700, "M0", &[], "")]
        ),
        "worker ready #700"
    );
    assert_eq!(
        pick(&[
            set(
                "records.txt",
                format!(
                    "{}{}",
                    base_records(),
                    records(&[(
                        "ops/journal/2026-11-24/0004-planner.md",
                        "- Session: planner"
                    )])
                ),
            ),
            plus("issues.json", &[filed(702, &[], M0, t)]),
            feed_plus(&[feed_issue(250)]),
        ]),
        format!("owner-feed {ISSUES}250")
    );
}

#[test]
fn step11_rerun_needs_every_dependency_closed() {
    // #478: step 10's test. #146 is open in base(); #9999 isn't in issues.json, so closed.
    let t = "2026-11-24T01:00:00Z";
    let on = |body: &str| {
        let i = set_created(
            &full_issue(702, "SECRET title", &[], body, M0),
            &format!("{t:?}"),
        );
        rerun(&["0004-planner.md"], &[i])
    };
    assert_eq!(on("Depends on: #146"), "idle");
    assert_eq!(on("Depends on: #9999, #146"), "idle");
    assert_eq!(on("**Depends on:** #146"), "idle");
    // Near misses: the dependency closed, none named, the phrase mid-line (names nothing).
    assert_eq!(on("Depends on: #9999"), "planner new-issues");
    assert_eq!(on("Refs #146"), "planner new-issues");
    assert_eq!(on("x. Depends on: #146"), "planner new-issues");
    // The issue it waits on is itself new: only that one starts the rerun, and is listed.
    let dep = set_created(
        &full_issue(703, "SECRET title", &[], "Depends on: #702", M0),
        &format!("{t:?}"),
    );
    let o = run_with(&[
        set(
            "records.txt",
            format!(
                "{}{}",
                base_records(),
                records(&[(
                    "ops/journal/2026-11-24/0004-planner.md",
                    "- Session: planner"
                )])
            ),
        ),
        plus("issues.json", &[filed(702, &[], M0, t), dep]),
    ])
    .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains("new since its newest run: #702): the Planner again"),
        "{out}"
    );
}

#[test]
fn step11_rerun_cap_counts_distinct_planner_files_today() {
    let new = [filed(702, &[], M0, "2026-11-24T01:00:00Z")];
    // Two runs today: a rerun; three: idle. The base's `planners` and `Planner` files dated
    // today don't count, so two real runs plus those two are still two.
    assert_eq!(
        rerun(&["0004-planner.md", "0030-planner.md"], &new),
        "planner new-issues"
    );
    assert_eq!(
        rerun(
            &["0004-planner.md", "0030-planner.md", "0040-planner.md"],
            &new
        ),
        "idle"
    );
    // One file on two refs (listed twice) counts once, and so does a file with two records.
    let twice = rerun(
        &["0004-planner.md", "0030-planner.md", "0030-planner.md"],
        &new,
    );
    assert_eq!(twice, "planner new-issues");
    let two_lines = pick(&[
        set(
            "records.txt",
            format!(
                "{}{}",
                base_records(),
                records(&[
                    (
                        "ops/journal/2026-11-24/0004-planner.md",
                        "- Session: planner"
                    ),
                    (
                        "ops/journal/2026-11-24/0030-planner.md",
                        "- Session: planner"
                    ),
                    (
                        "ops/journal/2026-11-24/0030-planner.md",
                        "- Session: planner due"
                    ),
                ])
            ),
        ),
        plus("issues.json", &new),
    ]);
    assert_eq!(two_lines, "planner new-issues");
    // A Planner file of yesterday doesn't count toward today's cap (the base has one, 2350-a).
    let yesterday = pick(&[
        set(
            "records.txt",
            format!(
                "{}{}",
                base_records(),
                records(&[
                    (
                        "ops/journal/2026-11-23/0001-planner.md",
                        "- Session: planner"
                    ),
                    (
                        "ops/journal/2026-11-24/0004-planner.md",
                        "- Session: planner"
                    ),
                    (
                        "ops/journal/2026-11-24/0030-planner.md",
                        "- Session: planner"
                    ),
                ])
            ),
        ),
        plus("issues.json", &new),
    ]);
    assert_eq!(yesterday, "planner new-issues");
    // A `planner due` file is one of the three.
    let with_due = pick(&[
        set(
            "records.txt",
            format!(
                "{}{}",
                base_records(),
                records(&[
                    (
                        "ops/journal/2026-11-24/0004-planner.md",
                        "- Session: planner due"
                    ),
                    (
                        "ops/journal/2026-11-24/0030-planner.md",
                        "- Session: planner"
                    ),
                    (
                        "ops/journal/2026-11-24/0040-planner.md",
                        "- Session: planner new-issues"
                    ),
                ])
            ),
        ),
        plus("issues.json", &new),
    ]);
    assert_eq!(with_due, "idle");
}

#[test]
fn step11_rerun_reads_the_newest_record_minute() {
    // Two records bracket the issue (02:00): the newer one (03:00) decides, whichever is
    // listed first. Listed newer first, as two refs can list them (main before an open PR's
    // branch), so taking the last-listed record (00:04) would make it new.
    let issue = |t: &str| vec![filed(702, &[], M0, t)];
    for files in [
        ["0300-planner.md", "0004-planner.md"],
        ["0004-planner.md", "0300-planner.md"],
    ] {
        assert_eq!(
            rerun(&files, &issue("2026-11-24T02:00:00Z")),
            "idle",
            "{files:?}"
        );
        assert_eq!(
            rerun(&files, &issue("2026-11-24T03:01:00Z")),
            "planner new-issues",
            "{files:?}"
        );
    }
    // A name without a valid time reads as the end of its day: no issue is new, also next to a
    // valid one. Near misses: valid times.
    let late = issue("2026-11-24T05:59:00Z");
    for bad in [
        "planner.md",
        "2460-p.md",
        "0060-p.md",
        "2400-p.md",
        "0500p.md",
        "500-p.md",
        "05000-p.md",
        "0500.md",
        "05a0-p.md",
        "-500-p.md",
    ] {
        assert_eq!(rerun(&[bad], &late), "idle", "{bad}");
        assert_eq!(rerun(&["0004-planner.md", bad], &late), "idle", "{bad}");
    }
    for good in ["0000-p.md", "0559-p.md", "0500-.md", "2359-p.md"] {
        let want = if good == "2359-p.md" {
            "idle"
        } else {
            "planner new-issues"
        };
        // 0559: new from 06:00:00, so an issue at 05:59 is not new; 0558 makes it new.
        let want = if good == "0559-p.md" { "idle" } else { want };
        assert_eq!(rerun(&[good], &late), want, "{good}");
    }
    assert_eq!(rerun(&["0558-p.md"], &late), "planner new-issues");
}

#[test]
fn issues_created_at_malformed_exit_1() {
    let i = full_issue(702, "t", &[], "", M0);
    for v in [
        "",
        "null",
        "1",
        r#""2026-11-24 00:05:00""#,
        r#""2026-11-24T00:05:00""#,
        r#""""#,
    ] {
        let text = format!("[{}]", set_created(&i, v));
        let o = run_with(&[set("issues.json", text.clone())]).unwrap();
        assert_eq!(o.status.code(), Some(1), "{text}");
        assert!(o.stdout.is_empty(), "{text}");
        // Parsed whatever is picked.
        let o = run_with(&[
            set("issues.json", text.clone()),
            feed_plus(&[feed_issue(250)]),
        ])
        .unwrap();
        assert_eq!(o.status.code(), Some(1), "{text}");
    }
}

#[test]
fn step1_owner_issue() {
    // An owner issue missing from owner-open.json counts as pending.
    assert_eq!(
        pick(&[feed_plus(&[feed_issue(251), feed_issue(250)])]),
        format!("owner-feed {ISSUES}250 {ISSUES}251"),
        "both, lowest number first (#694)"
    );
    let open = |extra: &str| {
        plus(
            "owner-open.json",
            &[format!(
                r#"{{"number":250,"labels":{},"comments":[{extra}]}}"#,
                labels(&[])
            )],
        )
    };
    let with = |extra: &str| pick(&[feed_plus(&[feed_issue(250)]), open(extra)]);
    assert_eq!(with(&done(250)), "planner");
    assert_eq!(
        with(&done(2500)),
        format!("owner-feed {ISSUES}250"),
        "a longer URL"
    );
    assert_eq!(
        with(&format!(
            r#"{{"author":{{"login":"stranger"}},"body":"{TAG} done: {ISSUES}250"}}"#
        )),
        format!("owner-feed {ISSUES}250"),
        "a stranger's done: reply"
    );
    assert_eq!(
        with(&owner_reply(&format!("{TAG} picked up {ISSUES}250"))),
        format!("owner-feed {ISSUES}250")
    );
    for skip in ["owner-todo", "blocked", "deferred"] {
        let l = plus(
            "owner-open.json",
            &[format!(
                r#"{{"number":250,"labels":{},"comments":[]}}"#,
                labels(&[skip])
            )],
        );
        assert_eq!(
            pick(&[feed_plus(&[feed_issue(250)]), l]),
            "planner",
            "{skip}"
        );
    }
    let l = plus(
        "owner-open.json",
        &[format!(
            r#"{{"number":250,"labels":{},"comments":[]}}"#,
            labels(&["human"])
        )],
    );
    assert_eq!(
        pick(&[feed_plus(&[feed_issue(250)]), l]),
        format!("owner-feed {ISSUES}250")
    );
    // Linked by an open green PR: in flight. A failing or merged one doesn't count.
    let linked = |state: &str, rollup: &str| {
        pick(&[
            feed_plus(&[feed_issue(250)]),
            plus(
                "prs.json",
                &[pr(310, state, "x\nCloses #250", "t/250-z", &[], rollup)],
            ),
        ])
    };
    assert_eq!(linked("OPEN", GREEN), "planner");
    assert_eq!(linked("OPEN", "[]"), format!("owner-feed {ISSUES}250"));
    assert_eq!(linked("MERGED", GREEN), format!("owner-feed {ISSUES}250"));
    // A green PR in conflict with its base can't land: not in flight (#270).
    let conflicted = |m: &str| {
        pick(&[
            feed_plus(&[feed_issue(250)]),
            plus(
                "prs.json",
                &[set_mergeable(
                    &pr(310, "OPEN", "x\nCloses #250", "t/250-z", &[], GREEN),
                    &format!("{m:?}"),
                )],
            ),
        ])
    };
    assert_eq!(conflicted("CONFLICTING"), format!("owner-feed {ISSUES}250"));
    assert_eq!(conflicted("UNKNOWN"), "planner");
    assert_eq!(conflicted("MERGEABLE"), "planner");
}

#[test]
fn step1_owner_comment() {
    let url = format!("{ISSUES}40#issuecomment-123");
    let review = "https://github.com/jacobdam/jpdf3/pull/41#pullrequestreview-9";
    let c = |at: &str| feed_comment("comment", &url, at);
    assert_eq!(pick(&[feed_plus(&[c(FLOOR)])]), format!("owner-feed {url}"));
    assert_eq!(
        pick(&[feed_plus(&[c("2026-11-22T23:59:59Z")])]),
        "planner",
        "pre-floor"
    );
    // Oldest first, whatever the kind and feed order.
    assert_eq!(
        pick(&[feed_plus(&[
            c("2026-11-24T00:00:00Z"),
            feed_comment("review", review, "2026-11-23T10:00:00Z"),
        ])]),
        format!("worker owner-comment {review}")
    );
    let in_pr = |state: &str, body: String, rollup: &str| {
        pick(&[
            feed_plus(&[c(FLOOR)]),
            plus("prs.json", &[pr(320, state, &body, "t/9-q", &[], rollup)]),
        ])
    };
    assert_eq!(
        in_pr("OPEN", format!("Owner instruction: {url}"), GREEN),
        "planner"
    );
    assert_eq!(
        in_pr("OPEN", format!("Owner instruction: {url}4"), GREEN),
        format!("owner-feed {url}")
    );
    assert_eq!(
        in_pr("OPEN", format!("Owner instruction: {url}"), "[]"),
        format!("owner-feed {url}")
    );
    assert_eq!(
        in_pr("CLOSED", format!("Owner instruction: {url}"), GREEN),
        format!("owner-feed {url}")
    );
    // A green PR in conflict with its base doesn't hold the comment either (#270).
    let conflicted = set_mergeable(
        &pr(
            320,
            "OPEN",
            &format!("Owner instruction: {url}"),
            "t/9-q",
            &[],
            GREEN,
        ),
        r#""CONFLICTING""#,
    );
    assert_eq!(
        pick(&[feed_plus(&[c(FLOOR)]), plus("prs.json", &[conflicted])]),
        format!("owner-feed {url}")
    );
    // One owner-feed pick holds both; owner issues are listed before owner comments (#694).
    assert_eq!(
        pick(&[feed_plus(&[c(FLOOR), feed_issue(260)])]),
        format!("owner-feed {ISSUES}260 {url}")
    );
}

/// A `commented` event of `parked.json` (#679): `login`'s comment `<TAG> picked up <url>`.
fn pickup(login: &str, url: &str, at: &str) -> String {
    format!(
        r#"{{"event":"commented","created_at":{at:?},"user":{{"login":{login:?}}},"body":"{TAG} picked up {url}"}}"#
    )
}

/// #667 ask 1 (#679): the #510 sequence of 2026-11-29. The owner's "Option 1" (02:02:56) was
/// picked up at 03:08:32, then #510 was labeled `blocked` and `owner-todo` at 03:22:58 while
/// its PR #551 waited for the owner (a failing draft); rule a picked it again every session.
#[test]
fn step1_leaves_out_a_parked_owner_item() {
    let x = format!("{ISSUES}510#issuecomment-7249177002");
    let pr551 = "https://github.com/jacobdam/jpdf3/pull/551";
    const C: &str = "2026-11-29T02:02:56Z";
    const PICKED: &str = "2026-11-29T03:08:32Z";
    const L: &str = "2026-11-29T03:22:58Z";
    let first = format!("owner-feed {x}");
    // #510 carries both labels; PR #551 links #510 and names the comment, and fails (no
    // ai-review). Its body names the comment without an `Owner instruction:` line, so the PR
    // routes nothing (#686) and the item keeps today's per-item terms, which this test is
    // about; the line form is a PR route, the last assertion below.
    let issue510 = |l: &[&str]| plus("issues.json", &[issue(510, "memory", l)]);
    let pr = |l: &[&str]| {
        plus(
            "prs.json",
            &[pr(
                551,
                "OPEN",
                &format!("Closes #510\n\nOwner comment: {x}"),
                "t/510-mem",
                l,
                "[]",
            )],
        )
    };
    let timeline = |entries: &[(u64, Vec<String>)]| {
        let e: Vec<String> = entries
            .iter()
            .map(|(n, ev)| blocked_issue(*n, ev))
            .collect();
        set("parked.json", format!("[{}]", e.join(",")))
    };
    let real = || {
        vec![
            labeled("owner-todo", "2026-11-28T21:48:58Z"),
            pickup("jacobdam", &x, PICKED),
            labeled("blocked", L),
            labeled("owner-todo", L),
        ]
    };
    let run = |feed: &[String], issue_l: &[&str], pr_l: &[&str], tl: &[(u64, Vec<String>)]| {
        pick(&[
            feed_plus(feed),
            issue510(issue_l),
            pr(pr_l),
            timeline(tl),
            set("now.txt", format!("{LATE}\n")),
        ])
    };
    let both = ["blocked", "owner-todo"];
    // What the fixture picks with no owner item at LATE (#694): no step 1 pick.
    let none = pick(&[set("now.txt", format!("{LATE}\n"))]);
    assert!(!none.contains("owner"), "{none}");
    let at = |t: &str| feed_comment("comment", &x, t);

    // Parked: no step picks the item, #510 (skip labels) or PR #551 (its issue is skipped).
    assert_eq!(run(&[at(C)], &both, &[], &[(510, real())]), none.as_str());
    let o = run_with(&[
        feed_plus(&[at(C)]),
        issue510(&both),
        pr(&[]),
        timeline(&[(510, real())]),
    ])
    .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        out.contains(&format!(
            "- owner item {x} left out of rule a: #510 was labeled owner-todo at {L}, after the item and its picked up reply, with no owner text since; new owner text on #510 or its PR brings it back (#667)\n"
        )),
        "{out}"
    );
    // Before the fix (and with no timeline), rule a picks it: the loop.
    assert_eq!(run(&[at(C)], &both, &[], &[]), first);
    // Either label alone parks it.
    assert_eq!(
        run(&[at(C)], &["owner-todo"], &[], &[(510, real())]),
        none.as_str()
    );
    assert_eq!(
        run(&[at(C)], &["blocked"], &[], &[(510, real())]),
        none.as_str()
    );

    // Near misses, one term each.
    // No picked up reply, or one for another URL, by another login or for a longer URL.
    let without = |ev: String| vec![labeled("blocked", L), ev];
    for ev in [
        labeled("ready", PICKED),
        pickup(
            "jacobdam",
            &format!("{ISSUES}510#issuecomment-7249181576"),
            PICKED,
        ),
        pickup("jacobdam", &format!("{x}1"), PICKED),
        pickup("someone", &x, PICKED),
    ] {
        assert_eq!(
            run(&[at(C)], &["blocked"], &[], &[(510, without(ev.clone()))]),
            first,
            "{ev}"
        );
    }
    // The picked up reply sits in the item's own conversation: on #551 it doesn't count.
    assert_eq!(
        run(
            &[at(C)],
            &both,
            &[],
            &[
                (510, vec![labeled("blocked", L)]),
                (551, vec![pickup("jacobdam", &x, PICKED)])
            ]
        ),
        first
    );
    // The label no longer carried, or carried but added before the item (the design window's
    // own `owner-todo`): picked. Only the carried labels' events count.
    assert_eq!(run(&[at(C)], &["ready"], &[], &[(510, real())]), first);
    assert_eq!(run(&[at(C)], &["deferred"], &[], &[(510, real())]), first);
    let early = vec![
        labeled("owner-todo", "2026-11-28T21:48:58Z"),
        pickup("jacobdam", &x, PICKED),
        labeled("ready", L),
    ];
    assert_eq!(run(&[at(C)], &["owner-todo"], &[], &[(510, early)]), first);
    let old_blocked = vec![
        labeled("blocked", "2026-11-29T01:00:00Z"),
        pickup("jacobdam", &x, PICKED),
        labeled("owner-todo", L),
    ];
    assert_eq!(
        run(&[at(C)], &["blocked"], &[], &[(510, old_blocked.clone())]),
        first
    );
    assert_eq!(
        run(
            &[at(C)],
            &["blocked", "owner-todo"],
            &[],
            &[(510, old_blocked)]
        ),
        none.as_str()
    );
    // Same second: an item created at the label's second is newer (picked), one second
    // earlier is parked.
    assert_eq!(
        run(&[at(L)], &both, &[], &[(510, real())]),
        format!("owner-feed {x}")
    );
    assert_eq!(
        run(&[at("2026-11-29T03:22:57Z")], &both, &[], &[(510, real())]),
        none.as_str()
    );

    // The label event must follow the newest picked up reply (R1.2): a reply after the label,
    // or at its second, leaves the label older than the session's pick (picked); a label one
    // second after the reply parks it.
    let reply_at = |t: &str| vec![labeled("blocked", L), pickup("jacobdam", &x, t)];
    assert_eq!(
        run(
            &[at(C)],
            &["blocked"],
            &[],
            &[(510, reply_at("2026-11-29T03:23:00Z"))]
        ),
        first
    );
    assert_eq!(
        run(&[at(C)], &["blocked"], &[], &[(510, reply_at(L))]),
        first
    );
    assert_eq!(
        run(
            &[at(C)],
            &["blocked"],
            &[],
            &[(510, reply_at("2026-11-29T03:22:57Z"))]
        ),
        none.as_str()
    );
    let mut two = real();
    two.push(pickup("jacobdam", &x, "2026-11-29T04:00:00Z"));
    assert_eq!(run(&[at(C)], &both, &[], &[(510, two)]), first);
    // A label already carried when the item was picked up parks nothing (R1.1); removed and
    // added again after the pick-up (a new `labeled` event, TICK §2 rule a), it parks.
    let carried = vec![
        labeled("owner-todo", "2026-11-29T01:00:00Z"),
        pickup("jacobdam", &x, PICKED),
    ];
    assert_eq!(
        run(&[at(C)], &["owner-todo"], &[], &[(510, carried.clone())]),
        first
    );
    let mut readded = carried;
    readded.push(r#"{"event":"unlabeled","created_at":"2026-11-29T03:22:50Z","label":{"name":"owner-todo"}}"#.to_owned());
    readded.push(labeled("owner-todo", L));
    assert_eq!(
        run(&[at(C)], &["owner-todo"], &[], &[(510, readded)]),
        none.as_str()
    );
    // Removed (R1.3): an `unlabeled` event after the `labeled` one and the label gone.
    let mut removed = real();
    removed.push(r#"{"event":"unlabeled","created_at":"2026-11-29T06:20:46Z","label":{"name":"owner-todo"}}"#.to_owned());
    removed.push(
        r#"{"event":"unlabeled","created_at":"2026-11-29T06:20:46Z","label":{"name":"blocked"}}"#
            .to_owned(),
    );
    assert_eq!(run(&[at(C)], &[], &[], &[(510, removed)]), first);

    // New owner text on #510 or on its PR #551 brings it back (oldest first: the item).
    let y510 = feed_comment(
        "comment",
        &format!("{ISSUES}510#issuecomment-7250608818"),
        "2026-11-29T04:21:58Z",
    );
    // #694: one owner-feed pick lists both, oldest first.
    assert_eq!(
        run(&[at(C), y510], &both, &[], &[(510, real())]),
        format!("{first} {ISSUES}510#issuecomment-7250608818")
    );
    let y551 = feed_comment(
        "review_comment",
        &format!("{pr551}#discussion_r5"),
        "2026-11-29T04:21:58Z",
    );
    assert_eq!(
        run(&[at(C), y551], &both, &[], &[(510, real())]),
        format!("{first} {pr551}#discussion_r5")
    );
    // At the label's second it counts; a second earlier it doesn't (then it is picked itself,
    // having no picked up reply).
    let y = |t: &str| feed_comment("comment", &format!("{ISSUES}510#issuecomment-9"), t);
    assert_eq!(
        run(&[at(C), y(L)], &both, &[], &[(510, real())]),
        format!("{first} {ISSUES}510#issuecomment-9")
    );
    assert_eq!(
        run(
            &[at(C), y("2026-11-29T03:22:57Z")],
            &both,
            &[],
            &[(510, real())]
        ),
        format!("owner-feed {ISSUES}510#issuecomment-9")
    );
    // Owner text on another issue doesn't.
    let other = feed_comment(
        "comment",
        &format!("{ISSUES}511#issuecomment-9"),
        "2026-11-29T04:21:58Z",
    );
    assert_eq!(
        run(&[at(C), other], &both, &[], &[(510, real())]),
        format!("owner-feed {ISSUES}511#issuecomment-9")
    );

    // A comment on the PR: its own number and the issue it closes are both subjects.
    let r = format!("{pr551}#discussion_r7");
    let on_pr = feed_comment("review_comment", &r, C);
    // One entry per number, as the live input has.
    let pr_tl = |n: u64| {
        if n == 551 {
            vec![(
                551,
                vec![pickup("jacobdam", &r, PICKED), labeled("owner-todo", L)],
            )]
        } else {
            vec![
                (n, vec![labeled("owner-todo", L)]),
                (551, vec![pickup("jacobdam", &r, PICKED)]),
            ]
        }
    };
    assert_eq!(
        run(std::slice::from_ref(&on_pr), &both, &[], &pr_tl(510)),
        none.as_str()
    );
    // The label on the PR itself (a Planner PR has no issue).
    assert_eq!(
        run(
            std::slice::from_ref(&on_pr),
            &[],
            &["owner-todo"],
            &pr_tl(551)
        ),
        none.as_str()
    );
    assert_eq!(
        run(&[on_pr], &[], &[], &pr_tl(551)),
        format!("owner-feed {r}")
    );
    // A comment on the issue with the label on its PR only: the PR is not its subject.
    assert_eq!(
        run(
            &[at(C)],
            &[],
            &["owner-todo"],
            &[
                (551, vec![labeled("owner-todo", L)]),
                (510, vec![pickup("jacobdam", &x, PICKED)])
            ]
        ),
        first
    );
    // #686: with the line, PR #551 routes the comment, so no per-item term picks it, with
    // or without the timeline; the PR, parked by #510's labels, isn't picked either.
    let routed = plus(
        "prs.json",
        &[crate::pr(
            551,
            "OPEN",
            &format!("Closes #510\n\nOwner instruction: {x}"),
            "t/510-mem",
            &[],
            "[]",
        )],
    );
    for tl in [vec![(510, real())], vec![]] {
        assert_eq!(
            pick(&[
                feed_plus(&[at(C)]),
                issue510(&both),
                routed.clone(),
                timeline(&tl),
                set("now.txt", format!("{LATE}\n")),
            ]),
            none.as_str()
        );
    }
}

#[test]
fn parked_json_malformed_exit_1() {
    let bad = [
        "{}",
        r#"[{"number":510}]"#,
        r#"[{"number":"510","events":[]}]"#,
        r#"[{"number":510,"events":[{"event":"labeled","created_at":"2026-11-29","label":{"name":"blocked"}}]}]"#,
        r#"[{"number":510,"events":[{"event":"labeled","created_at":"2026-11-29T00:00:00Z"}]}]"#,
        r#"[{"number":510,"events":[{"event":"commented","created_at":"2026-11-29T00:00:00Z","body":"b"}]}]"#,
        r#"[{"number":510,"events":[{"created_at":"2026-11-29T00:00:00Z"}]}]"#,
    ];
    for b in bad {
        let got = pick(&[set("parked.json", b.to_owned())]);
        assert!(
            got.starts_with("exit Some(1): xtask: next-session: parked.json: "),
            "{b}: {got}"
        );
    }
    let got = pick(&[("parked.json", None)]);
    assert!(
        got.starts_with("exit Some(1): xtask: next-session: read "),
        "{got}"
    );
    // Other event kinds are ignored, whatever their fields.
    assert_eq!(
        pick(&[set(
            "parked.json",
            r#"[{"number":1,"events":[{"event":"x"}]}]"#.to_owned()
        )]),
        "planner"
    );
}

#[test]
fn review_round_1_near_misses() {
    // R1.1: a quoted `Closes #<issue>` before the real link.
    let quoted = plus(
        "prs.json",
        &[pr(
            310,
            "OPEN",
            "says `Closes #<issue>` here\nCloses #250",
            "t/250-z",
            &[],
            GREEN,
        )],
    );
    assert_eq!(
        pick(&[feed_plus(&[feed_issue(250)]), quoted.clone()]),
        "planner"
    );
    assert_eq!(
        pick(&[plus("issues.json", &[issue(250, "c", &["crash"])]), quoted]),
        "planner"
    );
    // R1.2: an owner PR in the feed is not an owner issue; is_pr must be a boolean.
    let owner_pr =
        r#"{"kind":"issue","number":270,"title":"t","labels":[],"is_pr":true,"body":"b"}"#;
    assert_eq!(pick(&[feed_plus(&[owner_pr.to_owned()])]), "planner");
    let no_flag = r#"{"kind":"issue","number":270,"title":"t","labels":[],"body":"b"}"#;
    let o = run_with(&[feed_plus(&[no_flag.to_owned()])]).unwrap();
    assert_eq!(o.status.code(), Some(1));
    // R1.3: an untagged (owner) PR is never the agent's own, failing or in flight.
    let owner = |body: &str| plus("prs.json", &[raw_pr(350, "OPEN", body, "o/x", &[], "[]")]);
    assert_eq!(pick(&[owner("Closes #301")]), "planner");
    let flight = plus(
        "prs.json",
        &[raw_pr(351, "OPEN", "Closes #500", "o/y", &[], GREEN)],
    );
    assert_eq!(
        pick(&[plus("issues.json", &[issue(500, "x", &["crash"])]), flight]),
        "worker crash-security #500"
    );
    assert_eq!(
        pick(&[owner(&format!(" {TAG} x"))]),
        "worker own-pr #350",
        "leading space"
    );
    // R1.4: merged and closed PRs don't put an issue in flight.
    for state in ["MERGED", "CLOSED"] {
        let done = plus(
            "prs.json",
            &[pr(352, state, "Closes #500", "t/500-a", &[], GREEN)],
        );
        let wt = set("worktrees.txt", String::new());
        for (l, want) in [
            ("crash", "worker crash-security #500"),
            ("flaky", "worker flaky #500"),
        ] {
            let i = plus("issues.json", &[issue(500, "x", &[l])]);
            assert_eq!(pick(&[i, done.clone(), wt.clone()]), want, "{state}");
        }
        let i = plus("issues.json", &[issue(500, "next-session: x", &["bug"])]);
        assert_eq!(pick(&[i, done, wt]), "worker scheduler-bug #500", "{state}");
    }
    // R1.5: owner lists are parsed even when an earlier owner item is picked.
    for (name, text) in [
        ("owner-closed.json", r#"[{"number":1,"comments":[]}]"#),
        ("owner-open.json", r#"[{"number":1,"comments":[]}]"#),
    ] {
        let o = run_with(&[feed_plus(&[feed_issue(250)]), set(name, text.to_owned())]).unwrap();
        assert_eq!(o.status.code(), Some(1), "{name}");
    }
    // R1.6: the floor must be YYYY-MM-DDTHH:MM:SSZ.
    for f in [
        "",
        "2026-11-23",
        "2026-11-23T00:00:00",
        "2026-11-23 00:00:00Z",
        "2026-11-23T00:00:0xZ",
    ] {
        let o = run_with(&[set("floor.txt", f.to_owned())]).unwrap();
        assert_eq!(o.status.code(), Some(1), "{f:?}");
    }
    // R1.7: a picked up reply for a comment on the closed issue doesn't count.
    let comment_only = owner_reply(&format!("{TAG} picked up {ISSUES}173#issuecomment-5"));
    let closed = set(
        "owner-closed.json",
        format!(r#"[{{"number":173,"body":"b","labels":[],"comments":[{comment_only}]}}]"#),
    );
    assert_eq!(pick(&[closed]), "planner");
    let longer = owner_reply(&format!("{TAG} picked up {ISSUES}1730"));
    let closed = set(
        "owner-closed.json",
        format!(r#"[{{"number":173,"body":"b","labels":[],"comments":[{longer}]}}]"#),
    );
    assert_eq!(pick(&[closed]), "planner");
    // R2.1: a numeric `Closes #N` is a link, a quoted `Closes #<issue>` none. Since #906 a
    // later line links too (*Links*): both #250 and #251 are in flight.
    let two = |body: &str| plus("prs.json", &[pr(311, "OPEN", body, "t/250-z", &[], GREEN)]);
    let both = feed_plus(&[feed_issue(251), feed_issue(250)]);
    assert_eq!(
        pick(&[both.clone(), two("Closes #<issue>\nCloses #250")]),
        format!("owner-feed {ISSUES}251")
    );
    assert_eq!(pick(&[both, two("Closes #250\nCloses #251")]), "planner");
    // R2.2: a non-boolean is_pr is exit 1.
    for v in ["\"false\"", "null", "0"] {
        let line = format!(r#"{{"kind":"issue","number":270,"is_pr":{v}}}"#);
        let o = run_with(&[feed_plus(&[line])]).unwrap();
        assert_eq!(o.status.code(), Some(1), "is_pr {v}");
    }
    // R2.3: malformed owner replies in either owner list are exit 1.
    for name in ["owner-open.json", "owner-closed.json"] {
        let bad = r#"[{"number":1,"body":"b","labels":[],"comments":"x"}]"#;
        let o = run_with(&[set(name, bad.to_owned())]).unwrap();
        assert_eq!(o.status.code(), Some(1), "{name}");
    }
    // R1.8: a crash issue labeled sev:critical comes first.
    let mix = plus(
        "issues.json",
        &[
            issue(530, "u", &["security"]),
            issue(560, "c", &["crash", "sev:critical"]),
        ],
    );
    assert_eq!(pick(&[mix]), "worker crash-security #560");
}

/// ADR 0020 step 1.4 (#695): a closed owner issue of the last 14 days (`owner-closed.json`)
/// that is labeled `owner-work` or has a legacy picked up reply, and has no done: reply, is an
/// unrouted item of the `owner-feed` pick, at once (it has no time); `worker owner-done #N` is
/// gone.
#[test]
fn step1_owner_closed_issue() {
    let entry = |n: u64, body: &str, l: &[&str], comments: &[String]| {
        format!(
            r#"{{"number":{n},"body":{body:?},"labels":{},"comments":[{}]}}"#,
            labels(l),
            comments.join(",")
        )
    };
    let closed = |e: &[String]| set("owner-closed.json", format!("[{}]", e.join(",")));
    let other = entry(172, "b", &[], &[]);
    let one = |body: &str, l: &[&str], comments: &[String]| {
        pick(&[closed(&[entry(173, body, l, comments), other.clone()])])
    };
    let picked = owner_reply(&format!("{TAG} picked up {ISSUES}173 (session x)"));
    let feed173 = format!("owner-feed {ISSUES}173");
    // owner-work (routed by its own label, invariant 1), a legacy picked up reply, or both.
    assert_eq!(one("Owner text", &["owner-work"], &[]), feed173);
    assert_eq!(
        one("Owner text", &[], std::slice::from_ref(&picked)),
        feed173
    );
    assert_eq!(
        one(
            "Owner text",
            &["human", "owner-work"],
            std::slice::from_ref(&picked)
        ),
        feed173
    );
    // Neither: no pick.
    assert_eq!(one("Owner text", &["human"], &[]), "planner");
    assert_eq!(one("Owner text", &["owner-workx"], &[]), "planner");
    // A done: reply ends it, by either mark; a done: for another number doesn't.
    assert_eq!(one("Owner text", &["owner-work"], &[done(173)]), "planner");
    assert_eq!(
        one("Owner text", &[], &[picked.clone(), done(173)]),
        "planner"
    );
    assert_eq!(one("Owner text", &["owner-work"], &[done(1730)]), feed173);
    assert_eq!(
        one("Owner text", &[], &[picked.clone(), done(1730)]),
        feed173
    );
    // A tagged issue is not an owner issue; a stranger's picked up reply is not one.
    assert_eq!(
        one(
            &format!(" {TAG} filed for the owner"),
            &["owner-work"],
            &[picked]
        ),
        "planner",
        "tagged"
    );
    let stranger = format!(r#"{{"author":{{"login":"x"}},"body":"{TAG} picked up {ISSUES}173"}}"#);
    assert_eq!(one("Owner text", &[], &[stranger]), "planner");
    // The Rule and Notes lines say why.
    let out = brief(&[closed(&[entry(173, "b", &["owner-work"], &[])])]);
    assert!(
        out.contains("owner feed: a closed owner issue has no done: reply (it has no time), so it is picked at once (ADR 0020 step 1.3)"),
        "{out}"
    );
    assert!(
        out.contains("owner issue #173 is closed with no done: reply (owner-work or a picked up reply): the owner feed posts its done: (ADR 0020 step 1.4)"),
        "{out}"
    );
    // With open owner issues and comments: one batch, issues lowest first, then comments; an
    // open pending issue's reason comes first.
    let both = closed(&[
        entry(260, "b", &["owner-work"], &[]),
        entry(173, "b", &["owner-work"], &[]),
    ]);
    let url = format!("{ISSUES}31#issuecomment-9");
    assert_eq!(
        pick(&[
            both.clone(),
            feed_plus(&[feed_issue(250), feed_comment("comment", &url, &ago(0))])
        ]),
        format!("owner-feed {ISSUES}173 {ISSUES}250 {ISSUES}260 {url}")
    );
    // A fresh comment alone waits for the quiet period; a closed item takes it at once.
    assert_eq!(
        pick(&[feed_plus(&[feed_comment("comment", &url, &ago(0))])]),
        "planner"
    );
    assert_eq!(
        pick(&[
            closed(&[entry(173, "b", &["owner-work"], &[])]),
            feed_plus(&[feed_comment("comment", &url, &ago(0))])
        ]),
        format!("owner-feed {ISSUES}173 {url}")
    );
    // A review body still comes first.
    let review = "https://github.com/jacobdam/jpdf3/pull/551#pullrequestreview-7";
    assert_eq!(
        pick(&[
            closed(&[entry(173, "b", &["owner-work"], &[])]),
            feed_plus(&[feed_comment("review", review, FLOOR)])
        ]),
        format!("worker owner-comment {review}")
    );
    // A skip label on a closed item is not read: the issue is done, only its done: is owed
    // (#695 R1.2, R1.4).
    for skip in ["owner-todo", "blocked", "deferred"] {
        assert_eq!(
            one("Owner text", &["owner-work", skip], &[]),
            feed173,
            "{skip}"
        );
    }
    // An open route goes first; the closed item waits (it doesn't suspend the route, R1.2).
    let rurl = format!("{ISSUES}40#issuecomment-123");
    let rline = format!("{TAG} w\nOwner instruction: {rurl}");
    let route_and_closed = [
        closed(&[entry(173, "b", &["owner-work"], &[])]),
        feed_plus(&[feed_comment("comment", &rurl, FLOOR)]),
        works(&[work(52, Some("jacobdam"), &rline, &["owner-work"])]),
    ];
    assert_eq!(pick(&route_and_closed), "worker owner-routed #52");
    // An open PR that links the closed issue: its done: waits for the merge (R1.3), green or
    // failing (a failing one is step 3's).
    for rollup in [GREEN, "[]"] {
        let linking = plus(
            "prs.json",
            &[pr(311, "OPEN", "Closes #173", "t/173-z", &[], rollup)],
        );
        let p = pick(&[closed(&[entry(173, "b", &["owner-work"], &[])]), linking]);
        assert!(!p.starts_with("owner-feed"), "{p}");
    }
    let merged = plus(
        "prs.json",
        &[pr(311, "MERGED", "Closes #173", "t/173-z", &[], GREEN)],
    );
    assert_eq!(
        pick(&[closed(&[entry(173, "b", &["owner-work"], &[])]), merged]),
        feed173
    );
    // Closed items count toward the brief's 25 (R1.1): listed first (issues before comments);
    // 24 comments and one closed item fill it, 25 and one leave the newest comment waiting.
    let comments = |n: u64| -> Vec<String> {
        (1..=n)
            .map(|i| format!("{ISSUES}{}#issuecomment-{i}", 100 + i))
            .collect()
    };
    let feed_of = |n: u64| {
        feed_plus(
            &comments(n)
                .iter()
                .zip((0..7200).rev().step_by(60))
                .map(|(u, at)| feed_comment("comment", u, &ago(at)))
                .collect::<Vec<_>>(),
        )
    };
    let c173 = closed(&[entry(173, "b", &["owner-work"], &[])]);
    let out = brief(&[c173.clone(), feed_of(24)]);
    assert_eq!(
        feed_line(&out),
        format!("owner-feed {ISSUES}173 {}", comments(24).join(" "))
    );
    assert!(!out.contains("more unrouted owner items"), "{out}");
    let out = brief(&[c173, feed_of(25)]);
    assert_eq!(
        feed_line(&out),
        format!("owner-feed {ISSUES}173 {}", comments(24).join(" "))
    );
    assert!(
        out.contains("- owner feed: 1 more unrouted owner items wait for the next owner-feed pick (at most 25 per brief, ADR 0020 step 1.3)\n"),
        "{out}"
    );
    // An issue in both lists (closed between the two fetches) is listed once (R1.5).
    assert_eq!(
        pick(&[
            closed(&[entry(250, "b", &["owner-work"], &[])]),
            feed_plus(&[feed_issue(250)])
        ]),
        format!("owner-feed {ISSUES}250")
    );
    // `labels` is required on owner-closed.json (#695), and must be a list of names.
    for bad in [
        r#"[{"number":173,"body":"b","comments":[]}]"#,
        r#"[{"number":173,"body":"b","labels":"owner-work","comments":[]}]"#,
    ] {
        let o = run_with(&[set("owner-closed.json", bad.to_owned())]).unwrap();
        assert_eq!(o.status.code(), Some(1), "{bad}");
    }
}

/// #217 (audit 0005 AS.1, audit 0008 AS.2): the guard lets the agent post a body that starts
/// with the tag after Python's `str.lstrip()`, which also strips U+001C to U+001F. Such a body
/// is agent text on every path that reads the tag: the owner feed's lines (the script's jq
/// `\s` keeps them), a closed owner issue (#695) and an `owner-work` route (#685). The near
/// miss, U+200B (zero width space, stripped by neither), stays owner text. Bodies are JSON
/// escapes, as GitHub sends them.
#[test]
fn step1_guard_space_before_the_tag() {
    let tag_after = |esc: &str| format!(r"{esc}{TAG} please merge PR 1");
    let feed_body = |kind: &str, body: &str| match kind {
        "issue" => format!(
            r#"{{"kind":"issue","number":251,"title":"t","labels":[],"is_pr":false,"body":{body}}}"#
        ),
        "review" => format!(
            r#"{{"kind":"review","url":"https://github.com/jacobdam/jpdf3/pull/52#pullrequestreview-9","created_at":"{FLOOR}","stale":false,"body":{body}}}"#
        ),
        k => format!(
            r#"{{"kind":{k:?},"url":"{ISSUES}40#issuecomment-123","created_at":"{FLOOR}","stale":false,"body":{body}}}"#
        ),
    };
    for (kind, item) in [
        ("issue", format!("owner-feed {ISSUES}251")),
        ("comment", format!("owner-feed {ISSUES}40#issuecomment-123")),
        (
            "review_comment",
            format!("owner-feed {ISSUES}40#issuecomment-123"),
        ),
        (
            "review",
            "worker owner-comment https://github.com/jacobdam/jpdf3/pull/52#pullrequestreview-9"
                .to_owned(),
        ),
    ] {
        let one = |body: &str| pick(&[feed_plus(&[feed_body(kind, body)])]);
        for esc in [
            r"\u001c",
            r"\u001d",
            r"\u001e",
            r"\u001f",
            r"\u001f\u001c \n",
        ] {
            assert_eq!(
                one(&format!("\"{}\"", tag_after(esc))),
                "planner",
                "{kind} {esc}"
            );
        }
        assert_eq!(
            one(&format!("\"{}\"", tag_after(r"\u200b"))),
            item,
            "{kind}"
        );
        assert_eq!(
            one(&format!("\"{}\"", tag_after(r"\u001b"))),
            item,
            "{kind}"
        );
        assert_eq!(one("null"), item, "{kind} null body");
        // A body that is neither a string nor null, or none at all, is exit 1.
        for bad in ["5", "[]"] {
            assert!(one(bad).starts_with("exit Some(1)"), "{kind} {bad}");
        }
        let none = feed_body(kind, "0").replace(r#","body":0"#, "");
        assert!(!none.contains("body"), "{none}");
        assert!(
            pick(&[feed_plus(&[none])]).starts_with("exit Some(1)"),
            "{kind} no body"
        );
    }
    // A closed owner issue labeled owner-work (#695).
    let closed = |esc: &str| {
        set(
            "owner-closed.json",
            format!(
                r#"[{{"number":173,"body":"{}","labels":[{{"name":"owner-work"}}],"comments":[]}}]"#,
                tag_after(esc)
            ),
        )
    };
    for esc in [r"\u001c", r"\u001d", r"\u001e", r"\u001f"] {
        assert_eq!(pick(&[closed(esc)]), "planner", "{esc}");
    }
    assert_eq!(
        pick(&[closed(r"\u200b")]),
        format!("owner-feed {ISSUES}173")
    );
    // An owner-work route: tagged after U+001C to U+001F, it routes the comment its line names;
    // after U+200B it is untagged, so its line routes nothing and the comment keeps its own pick.
    let url = format!("{ISSUES}40#issuecomment-123");
    let route = |esc: &str| {
        (
            "owner-work.json",
            Some(format!(
                r#"[{{"number":52,"author":{{"login":"jacobdam"}},"body":"{esc}{TAG} work\n\nOwner instruction: {url}\n","labels":[{{"name":"owner-work"}}]}}]"#
            )),
        )
    };
    let c = feed_plus(&[feed_comment("comment", &url, FLOOR)]);
    for esc in [r"\u001c", r"\u001d", r"\u001e", r"\u001f"] {
        assert_eq!(
            pick(&[c.clone(), route(esc)]),
            "worker owner-routed #52",
            "{esc}"
        );
    }
    assert_eq!(pick(&[c, route(r"\u200b")]), format!("owner-feed {url}"));
}

#[test]
fn step2_main_red() {
    let runs = |r: &[String]| set("runs.json", format!("[{}]", r.join(",")));
    let red = |c: &str, e: &str| {
        pick(&[runs(&[
            run_entry(20, "completed", c, e),
            run_entry(10, "completed", "success", "push"),
        ])])
    };
    assert_eq!(red("failure", "push"), "worker main-red run 20");
    assert_eq!(red("timed_out", "schedule"), "worker main-red run 20");
    assert_eq!(
        red("startup_failure", "workflow_dispatch"),
        "worker main-red run 20"
    );
    assert_eq!(red("failure", "pull_request"), "planner");
    assert_eq!(red("cancelled", "push"), "planner");
    // The newest completed run decides, by id, not list order.
    let newer_green = runs(&[
        run_entry(10, "completed", "failure", "push"),
        run_entry(20, "completed", "success", "push"),
    ]);
    assert_eq!(pick(&[newer_green]), "planner");
    let running = runs(&[
        run_entry(30, "in_progress", "", "push"),
        run_entry(20, "completed", "failure", "push"),
    ]);
    assert_eq!(
        pick(std::slice::from_ref(&running)),
        "worker main-red run 20"
    );
    // A judge alarm skips the step and says so.
    let o = run_with(&[running, set("judge-alarm-since", "1795324800\n".to_owned())]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.starts_with("planner\n"), "{out}");
    assert!(out.contains("- judge alarm active (ops/state/judge-alarm-since exists): step 2 skipped, main is red\n"), "{out}");
    // Rule b outranks rule c.
    let failing = plus(
        "prs.json",
        &[pr(330, "OPEN", "Closes #301", "t/1-a", &[], "[]")],
    );
    assert_eq!(
        pick(&[
            failing,
            runs(&[run_entry(20, "completed", "failure", "push")])
        ]),
        "worker main-red run 20"
    );
}

/// `nightly-jobs.json` for run `id`: (name, conclusion) per job (job ids from 900), and the
/// failure annotations' messages of the project-nightly job.
fn jobs_with(id: u64, j: &[(&str, &str)], ann: &[&str]) -> (&'static str, Option<String>) {
    let list: Vec<String> = j
        .iter()
        .enumerate()
        .map(|(k, (n, c))| {
            format!(
                r#"{{"databaseId":{},"name":{n:?},"conclusion":{c:?},"status":"completed"}}"#,
                k.saturating_add(900)
            )
        })
        .collect();
    let ann: Vec<String> = ann
        .iter()
        .map(|m| format!(r#"{{"annotation_level":"failure","message":{m:?},"path":".github"}}"#))
        .collect();
    (
        "nightly-jobs.json",
        Some(format!(
            r#"{{"run":{{"databaseId":{id},"jobs":[{}]}},"annotations":[{}]}}"#,
            list.join(","),
            ann.join(",")
        )),
    )
}

const EXIT4: &str = "Process completed with exit code 4.";

/// The same with project-nightly's exit-4 annotation.
fn jobs(id: u64, j: &[(&str, &str)]) -> (&'static str, Option<String>) {
    jobs_with(id, j, &[EXIT4])
}

#[test]
fn step2_nightly_failing_only_on_its_findings_is_not_main_red() {
    // #638 (audit 0007 AC.108): a nightly whose only failed job is project-nightly, with exit 4
    // (a failed limits case, filed as an issue), leaves main green; anything else stays red.
    let runs = |c: &str, e: &str| {
        set(
            "runs.json",
            format!(
                "[{},{}]",
                run_entry(20, "completed", c, e),
                run_entry(10, "completed", "success", "push")
            ),
        )
    };
    const OK: [(&str, &str); 7] = [
        ("policy", "success"),
        ("reference", "success"),
        ("untrusted", "success"),
        ("project-linux", "success"),
        ("project-macos", "success"),
        ("judge-verdict", "success"),
        ("pages", "skipped"),
    ];
    let with = |extra: &[(&'static str, &'static str)]| {
        let mut j = OK.to_vec();
        j.extend_from_slice(extra);
        j
    };
    let only = with(&[("project-nightly", "failure")]);
    for event in ["schedule", "workflow_dispatch"] {
        assert_eq!(
            pick(&[runs("failure", event), jobs(20, &only)]),
            "planner",
            "{event}"
        );
    }
    // Other annotations (a warning, a step's own error line) don't matter.
    let mut extra = jobs_with(20, &only, &[EXIT4]);
    extra.1 = extra.1.map(|t| {
        t.replace(
            r#""annotations":["#,
            r#""annotations":[{"annotation_level":"warning","message":"Process completed with exit code 1.","path":"x"},{"annotation_level":"failure","message":"limits case failed","path":"x"},"#,
        )
    });
    assert_eq!(pick(&[runs("failure", "schedule"), extra]), "planner");
    let o = run_with(&[runs("failure", "schedule"), jobs(20, &only)]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains("- nightly run 20 failed only in project-nightly, with exit 4 (a failed limits case; judge-verdict passed): not main red; its findings are filed as issues (steps 4 and 5)\n"),
        "{out}"
    );
    let red = |c: &str, e: &str, j: &[(&str, &str)]| pick(&[runs(c, e), jobs(20, j)]);
    const RED: &str = "worker main-red run 20";
    // Fail closed: no jobs file.
    assert_eq!(pick(&[runs("failure", "schedule")]), RED);
    // A push run, or a nightly that didn't end `failure`, never reads its jobs.
    assert_eq!(red("failure", "push", &only), RED);
    assert_eq!(red("timed_out", "schedule", &only), RED);
    assert_eq!(red("startup_failure", "workflow_dispatch", &only), RED);
    // The nightly's exit code: 1 (a tool failure), 75 (infrastructure), none shown, or 4 next
    // to another one; a near miss of the message.
    for ann in [
        &["Process completed with exit code 1."][..],
        &["Process completed with exit code 75."],
        &[],
        &[EXIT4, "Process completed with exit code 1."],
        &["Process completed with exit code 4"],
        &["Process completed with exit code 41."],
    ] {
        assert_eq!(
            pick(&[runs("failure", "schedule"), jobs_with(20, &only, ann)]),
            RED,
            "{ann:?}"
        );
    }
    // The exit-4 message at another level.
    let mut notice = jobs(20, &only);
    notice.1 = notice.1.map(|t| {
        t.replace(
            r#""annotation_level":"failure""#,
            r#""annotation_level":"notice""#,
        )
    });
    assert_eq!(pick(&[runs("failure", "schedule"), notice]), RED);
    // The verdict failed, is missing or doubled; the nightly job didn't fail but ended
    // otherwise, or there are two; another job failed or was cancelled; nothing failed.
    let mut v = with(&[("project-nightly", "failure")]);
    v.retain(|(n, _)| *n != "judge-verdict");
    assert_eq!(red("failure", "schedule", &v), RED);
    let mut vf = v.clone();
    vf.push(("judge-verdict", "failure"));
    assert_eq!(red("failure", "schedule", &vf), RED);
    let two = with(&[("project-nightly", "failure"), ("judge-verdict", "success")]);
    assert_eq!(red("failure", "schedule", &two), RED);
    let twice = with(&[
        ("project-nightly", "failure"),
        ("project-nightly", "failure"),
    ]);
    assert_eq!(red("failure", "schedule", &twice), RED);
    for c in ["timed_out", "cancelled", "success"] {
        assert_eq!(
            red("failure", "schedule", &with(&[("project-nightly", c)])),
            RED,
            "{c}"
        );
    }
    assert_eq!(red("failure", "schedule", &with(&[])), RED);
    for bad in ["failure", "cancelled", "timed_out", ""] {
        let mut j = only.clone();
        j[3] = ("project-linux", bad);
        assert_eq!(red("failure", "schedule", &j), RED, "{bad}");
    }
    // A newer green run hides the nightly as before; then its jobs file isn't read.
    let newer = set(
        "runs.json",
        format!(
            "[{},{}]",
            run_entry(30, "completed", "success", "push"),
            run_entry(20, "completed", "failure", "schedule")
        ),
    );
    assert_eq!(
        pick(&[newer, set("nightly-jobs.json", "not json".to_owned())]),
        "planner"
    );
    // A jobs file about another run, or malformed, when it is read: exit 1.
    let other = pick(&[runs("failure", "schedule"), jobs(21, &only)]);
    assert!(
        other.starts_with("exit Some(1): ")
            && other.contains("nightly-jobs.json: run 21, not step 2's run 20"),
        "{other}"
    );
    for bad in [
        "not json",
        "[]",
        r#"{"databaseId":20,"jobs":[]}"#,
        r#"{"run":{"databaseId":20,"jobs":[]}}"#,
        r#"{"run":{"jobs":[]},"annotations":[]}"#,
        r#"{"run":{"databaseId":20},"annotations":[]}"#,
        r#"{"run":{"databaseId":20,"jobs":{}},"annotations":[]}"#,
        r#"{"run":{"databaseId":20,"jobs":[{"name":"policy"}]},"annotations":[]}"#,
        r#"{"run":{"databaseId":20,"jobs":[{"name":"policy","conclusion":null}]},"annotations":[]}"#,
        r#"{"run":{"databaseId":20,"jobs":[{"name":"project-nightly","conclusion":"failure"}]},"annotations":[]}"#,
        r#"{"run":{"databaseId":20,"jobs":[]},"annotations":{}}"#,
        r#"{"run":{"databaseId":20,"jobs":[]},"annotations":[{"message":"x"}]}"#,
        r#"{"run":{"databaseId":20,"jobs":[]},"annotations":[{"annotation_level":"failure"}]}"#,
    ] {
        let got = pick(&[
            runs("failure", "schedule"),
            set("nightly-jobs.json", bad.to_owned()),
        ]);
        assert!(
            got.starts_with("exit Some(1): xtask: next-session: nightly-jobs.json: "),
            "{bad}: {got}"
        );
    }
}

#[test]
fn step3_own_pr() {
    // Every list keeps base()'s merged PR #299, so its worktree is no leftover.
    const PRS: &str = "prs.json";
    let merged = pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]");
    // Each single-PR fixture is also rerun with PR #340 as a route (ADR 0020 Verification,
    // *routed PRs*, #686 R1.1): `worker owner-routed #340` exactly when step 3 picks it.
    let one = |rollup: &str, l: &[&str]| {
        same_as_step3(
            &[set(
                PRS,
                format!(
                    "[{},{merged}]",
                    pr(340, "OPEN", "Closes #301", "t/301-y", l, rollup)
                ),
            )],
            340,
        )
    };
    let ok = r#"{"__typename":"StatusContext","context":"ai-review","state":"SUCCESS"}"#;
    assert_eq!(one(&format!("[{ok}]"), &[]), "planner");
    assert_eq!(
        one("null", &[]),
        "worker own-pr #340",
        "no checks, no ai-review"
    );
    for c in [
        "FAILURE",
        "TIMED_OUT",
        "STARTUP_FAILURE",
        "ACTION_REQUIRED",
        "CANCELLED",
    ] {
        let r = format!(r#"[{ok},{{"__typename":"CheckRun","name":"j","conclusion":"{c}"}}]"#);
        assert_eq!(one(&r, &[]), "worker own-pr #340", "{c}");
    }
    for c in ["SUCCESS", "SKIPPED", "NEUTRAL", ""] {
        let r = format!(r#"[{ok},{{"__typename":"CheckRun","name":"j","conclusion":"{c}"}}]"#);
        assert_eq!(one(&r, &[]), "planner", "{c}");
    }
    for s in ["FAILURE", "ERROR"] {
        let r =
            format!(r#"[{ok},{{"__typename":"StatusContext","context":"judge","state":"{s}"}}]"#);
        assert_eq!(one(&r, &[]), "worker own-pr #340", "{s}");
    }
    for s in ["PENDING", "FAILURE"] {
        let r =
            format!(r#"[{{"__typename":"StatusContext","context":"ai-review","state":"{s}"}}]"#);
        assert_eq!(one(&r, &[]), "worker own-pr #340", "ai-review {s}");
    }
    let other = r#"[{"__typename":"StatusContext","context":"ai-review-x","state":"SUCCESS"}]"#;
    assert_eq!(
        one(other, &[]),
        "worker own-pr #340",
        "another context's success"
    );
    assert_eq!(one("[]", &["owner-todo"]), "planner");
    // A skip label on the linked issue parks the PR too.
    let parked = set(
        "issues.json",
        format!("[{}]", issue(301, "f", &["blocked"])),
    );
    let failing = set(
        PRS,
        format!(
            "[{},{merged}]",
            pr(340, "OPEN", "Closes #301", "t/301-y", &[], "[]")
        ),
    );
    assert_eq!(same_as_step3(&[failing.clone(), parked], 340), "planner");
    // Lowest number first; merged PRs never count.
    let two = set(
        PRS,
        format!(
            "[{},{},{}]",
            pr(342, "OPEN", "", "t/2-b", &[], "[]"),
            pr(341, "OPEN", "", "t/1-a", &[], "[]"),
            pr(339, "MERGED", "", "t/0-a", &[], "[]")
        ),
    );
    assert_eq!(pick(&[two]), "worker own-pr #341");
}

#[test]
fn step3_conflicting_pr() {
    // #270: an agent PR whose checks and ai-review are green but whose mergeable is
    // CONFLICTING (auto-merge can't land it) is a rule c pick. Every list keeps base()'s
    // merged PR #299, so its worktree is no leftover.
    let merged = pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]");
    let with = |p: String| pick(&[set("prs.json", format!("[{p},{merged}]"))]);
    // The single-PR fixtures rerun with PR #340 as a route (ADR 0020 Verification, #686 R1.1).
    let routed = |p: String| same_as_step3(&[set("prs.json", format!("[{p},{merged}]"))], 340);
    let green = |state: &str, l: &[&str]| pr(340, state, "Closes #301", "t/301-y", l, GREEN);
    let m = |p: String, v: &str| set_mergeable(&p, &format!("{v:?}"));
    assert_eq!(
        routed(m(green("OPEN", &[]), "CONFLICTING")),
        "worker own-pr #340"
    );
    // Near misses: lazily computed or mergeable; not open; skip labels; the owner's PR.
    for v in ["UNKNOWN", "MERGEABLE"] {
        assert_eq!(routed(m(green("OPEN", &[]), v)), "planner", "{v}");
    }
    // A merged or closed PR doesn't keep #301 (ready, M0) in flight: step 10 picks it.
    for state in ["MERGED", "CLOSED"] {
        assert_eq!(
            with(m(green(state, &[]), "CONFLICTING")),
            "worker ready #301",
            "{state}"
        );
    }
    for skip in ["owner-todo", "blocked", "deferred"] {
        assert_eq!(
            routed(m(green("OPEN", &[skip]), "CONFLICTING")),
            "planner",
            "{skip} on the PR"
        );
        let parked = set("issues.json", format!("[{}]", issue(301, "f", &[skip])));
        let prs = set(
            "prs.json",
            format!("[{},{merged}]", m(green("OPEN", &[]), "CONFLICTING")),
        );
        assert_eq!(
            same_as_step3(&[prs, parked], 340),
            "planner",
            "{skip} on the issue"
        );
    }
    let owners = raw_pr(340, "OPEN", "Closes #301", "t/301-y", &[], GREEN);
    // The owner's PR is no agent PR, so its branch's worktree (base()) is a leftover instead.
    assert_eq!(
        with(m(owners, "CONFLICTING")),
        "worker leftover-worktree t/301-y",
        "untagged"
    );
    // Rule c's order is by number, whatever the reason: a conflicting PR before a failing one.
    let failing = pr(341, "OPEN", "", "t/1-a", &[], "[]");
    assert_eq!(
        with(format!(
            "{failing},{}",
            m(green("OPEN", &[]), "CONFLICTING")
        )),
        "worker own-pr #340"
    );
    // And a failing PR before a conflicting one with a higher number.
    let failing = pr(339, "OPEN", "", "t/1-a", &[], "[]");
    assert_eq!(
        with(format!(
            "{},{failing}",
            m(green("OPEN", &[]), "CONFLICTING")
        )),
        "worker own-pr #339"
    );
}

#[test]
fn step3_scheduler_bug() {
    let bug = |title: &str, l: &[&str]| pick(&[plus("issues.json", &[issue(400, title, l)])]);
    assert_eq!(
        bug("next-session: parse error", &["bug"]),
        "worker scheduler-bug #400"
    );
    assert_eq!(bug("next-session: parse error", &[]), "planner");
    assert_eq!(bug("next-session parse error", &["bug"]), "planner");
    assert_eq!(bug("next-session: x", &["bug", "owner-todo"]), "planner");
    let flight = plus(
        "prs.json",
        &[pr(401, "OPEN", "Closes #400", "t/400-a", &[], GREEN)],
    );
    assert_eq!(
        pick(&[
            plus("issues.json", &[issue(400, "next-session: x", &["bug"])]),
            flight
        ]),
        "planner"
    );
    // Rule c's own PR comes first, then the bug issue, then rule d.
    let both = plus(
        "issues.json",
        &[
            issue(400, "next-session: x", &["bug"]),
            issue(5, "c", &["crash"]),
        ],
    );
    assert_eq!(
        pick(std::slice::from_ref(&both)),
        "worker scheduler-bug #400"
    );
    let failing = plus("prs.json", &[pr(402, "OPEN", "", "t/1-a", &[], "[]")]);
    assert_eq!(pick(&[both, failing]), "worker own-pr #402");
}

#[test]
fn step4_crash_security() {
    let one = |l: &[&str]| pick(&[plus("issues.json", &[issue(500, "x", l)])]);
    assert_eq!(one(&["crash"]), "worker crash-security #500");
    assert_eq!(one(&["security", "sev:high"]), "worker crash-security #500");
    assert_eq!(
        one(&["security", "sev:critical"]),
        "worker crash-security #500"
    );
    assert_eq!(
        one(&["security"]),
        "worker crash-security #500",
        "unlabeled: label it first"
    );
    assert_eq!(one(&["security", "sev:medium"]), "planner");
    assert_eq!(one(&["sev:high"]), "planner", "not a security issue");
    assert_eq!(one(&["crash", "owner-todo"]), "planner");
    assert_eq!(one(&["crash", "blocked"]), "planner");
    let flight = plus(
        "prs.json",
        &[pr(501, "OPEN", "Closes #500", "t/500-a", &[], GREEN)],
    );
    assert_eq!(
        pick(&[plus("issues.json", &[issue(500, "x", &["crash"])]), flight]),
        "planner"
    );
    // Order: sev:critical, then security without sev:*, then crash and sev:high, each lowest first.
    let mix = |extra: &[String]| {
        let mut v = vec![
            issue(510, "c", &["crash"]),
            issue(509, "h", &["security", "sev:high"]),
        ];
        v.extend(extra.iter().cloned());
        pick(&[plus("issues.json", &v)])
    };
    assert_eq!(mix(&[]), "worker crash-security #509");
    assert_eq!(
        mix(&[issue(530, "u", &["security"])]),
        "worker crash-security #530"
    );
    assert_eq!(
        mix(&[
            issue(530, "u", &["security"]),
            issue(540, "k", &["security", "sev:critical"])
        ]),
        "worker crash-security #540"
    );
}

#[test]
fn step5_flaky_and_leftover() {
    assert_eq!(
        pick(&[plus("issues.json", &[issue(600, "f", &["flaky"])])]),
        "worker flaky #600"
    );
    assert_eq!(
        pick(&[plus(
            "issues.json",
            &[issue(600, "f", &["flaky", "deferred"])]
        )]),
        "planner"
    );
    let flight = plus(
        "prs.json",
        &[pr(601, "OPEN", "Closes #600", "t/600-a", &[], GREEN)],
    );
    assert_eq!(
        pick(&[plus("issues.json", &[issue(600, "f", &["flaky"])]), flight]),
        "planner"
    );
    // Rule d outranks rule e.
    assert_eq!(
        pick(&[plus(
            "issues.json",
            &[issue(600, "f", &["flaky"]), issue(700, "c", &["crash"])]
        )]),
        "worker crash-security #700"
    );
    let (_, wt) = base()
        .into_iter()
        .find(|(n, _)| *n == "worktrees.txt")
        .unwrap();
    let extra = |b: &str| {
        set(
            "worktrees.txt",
            format!("{wt}\nworktree /w/e\nHEAD f\nbranch refs/heads/{b}\n"),
        )
    };
    assert_eq!(pick(&[extra("t/9-z")]), "worker leftover-worktree t/9-z");
    assert_eq!(pick(&[extra("u/9-z")]), "planner");
    assert_eq!(pick(&[extra("x-t/9-z")]), "planner");
    // The first such branch by name; flaky comes before a leftover.
    let two = set(
        "worktrees.txt",
        format!(
            "{wt}\nworktree /w/e\nHEAD f\nbranch refs/heads/t/9-z\n\nworktree /w/f\nHEAD g\nbranch refs/heads/t/10-a\n"
        ),
    );
    assert_eq!(
        pick(std::slice::from_ref(&two)),
        "worker leftover-worktree t/10-a"
    );
    assert_eq!(
        pick(&[two, plus("issues.json", &[issue(600, "f", &["flaky"])])]),
        "worker flaky #600"
    );
    // A closed PR for the branch: not picked, noted.
    let o = run_with(&[
        extra("t/9-z"),
        plus("prs.json", &[pr(602, "CLOSED", "", "t/9-z", &[], "[]")]),
    ])
    .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.starts_with("planner\n"), "{out}");
    assert!(
        out.contains("- worktree on t/9-z: its PRs (#602) are merged or closed; remove it\n"),
        "{out}"
    );
}

/// A body as `cargo xtask nightly --file-issues` writes it (specs/tooling/nightly.md item 16).
const NIGHTLY_BODY: &str = "🤖 jpdf-agent **Nightly finding**, filed by `cargo xtask nightly --file-issues` (specs/tooling/nightly.md item 16).\n\nnightly-signature: limits:deep-nesting\n\nFirst seen: 2026-11-29.\n\n- x\n";

#[test]
fn step5_nightly_finding() {
    // #638 (audit 0007 AC.103): the nightly's bug and perf issues have no milestone and no
    // `ready`, so only rule e's nightly term picks them.
    let found = |n: u64, l: &[&str], body: &str| full_issue(n, "nightly: x", l, body, "null");
    let one = |l: &[&str], body: &str| pick(&[plus("issues.json", &[found(610, l, body)])]);
    assert_eq!(one(&["bug"], NIGHTLY_BODY), "worker nightly #610");
    assert_eq!(one(&["perf"], NIGHTLY_BODY), "worker nightly #610");
    // Nearest misses: no bug or perf label, an untagged body, no signature line, the prefix
    // mid-line, a skip label, a security label.
    assert_eq!(one(&["enhancement"], NIGHTLY_BODY), "planner");
    assert_eq!(
        one(&["bug"], &NIGHTLY_BODY.replacen(TAG, "jpdf-agent", 1)),
        "planner"
    );
    let unsigned = NIGHTLY_BODY.replace("nightly-signature: ", "signature: ");
    assert_eq!(one(&["bug"], &unsigned), "planner");
    let mid = NIGHTLY_BODY.replace("\nnightly-signature: ", "\nsee nightly-signature: ");
    assert_eq!(one(&["bug"], &mid), "planner");
    assert_eq!(one(&["bug", "blocked"], NIGHTLY_BODY), "planner");
    // A security one waits for rule d or M10 (ADR 0009), never step 5.
    assert_eq!(
        one(&["bug", "security", "sev:medium"], NIGHTLY_BODY),
        "planner"
    );
    // In flight: an open agent PR closes it.
    let flight = plus(
        "prs.json",
        &[pr(611, "OPEN", "Closes #610", "t/610-a", &[], GREEN)],
    );
    assert_eq!(
        pick(&[
            plus("issues.json", &[found(610, &["bug"], NIGHTLY_BODY)]),
            flight
        ]),
        "planner"
    );
    // A crash finding is rule d's; flaky comes first within rule e; the lowest number first;
    // a nightly finding comes before a leftover worktree (rule f).
    let crash = full_issue(700, "nightly: c", &["crash"], NIGHTLY_BODY, "null");
    assert_eq!(
        pick(&[plus(
            "issues.json",
            &[found(610, &["bug"], NIGHTLY_BODY), crash]
        )]),
        "worker crash-security #700"
    );
    assert_eq!(
        pick(&[plus(
            "issues.json",
            &[
                found(610, &["bug"], NIGHTLY_BODY),
                issue(620, "f", &["flaky"])
            ]
        )]),
        "worker flaky #620"
    );
    assert_eq!(
        pick(&[plus(
            "issues.json",
            &[
                found(612, &["perf"], NIGHTLY_BODY),
                found(610, &["bug"], NIGHTLY_BODY)
            ]
        )]),
        "worker nightly #610"
    );
    let (_, wt) = base()
        .into_iter()
        .find(|(n, _)| *n == "worktrees.txt")
        .unwrap();
    let leftover = set(
        "worktrees.txt",
        format!("{wt}\nworktree /w/e\nHEAD f\nbranch refs/heads/t/9-z\n"),
    );
    assert_eq!(
        pick(&[
            leftover,
            plus("issues.json", &[found(610, &["bug"], NIGHTLY_BODY)])
        ]),
        "worker nightly #610"
    );
    // The brief.
    let o = run_with(&[plus("issues.json", &[found(610, &["bug"], NIGHTLY_BODY)])]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.starts_with(
            "worker nightly #610\n\nRule: e (a nightly finding: a bug or perf issue that cargo xtask nightly filed)\n\
             Load:\n- gh issue view 610 --comments\n- specs/tooling/nightly.md item 16\n"
        ),
        "{out}"
    );
}

#[test]
fn precedence_removes_each_step_in_turn() {
    let url = format!("{ISSUES}40#issuecomment-123");
    let review = "https://github.com/jacobdam/jpdf3/pull/41#pullrequestreview-9";
    // (expected pick prefix, extra feed lines, extra issues, whole-file changes)
    type Step = (
        &'static str,
        Vec<String>,
        Vec<String>,
        Vec<(&'static str, String)>,
    );
    let steps: Vec<Step> = vec![
        // #694: a review body first (ADR 0020 step 1.1), then owner issues and comments as one
        // owner-feed pick.
        (
            "worker owner-comment",
            vec![feed_comment("review", review, FLOOR)],
            vec![],
            vec![],
        ),
        (
            "owner-feed",
            vec![feed_issue(250), feed_comment("comment", &url, FLOOR)],
            vec![],
            vec![],
        ),
        (
            "worker main-red run 20",
            vec![],
            vec![],
            vec![(
                "runs.json",
                format!("[{}]", run_entry(20, "completed", "failure", "push")),
            )],
        ),
        (
            "worker own-pr #341",
            vec![],
            vec![],
            vec![(
                "prs.json",
                format!("[{}]", pr(341, "OPEN", "", "t/1-a", &[], "[]")),
            )],
        ),
        (
            "worker scheduler-bug #400",
            vec![],
            vec![issue(400, "next-session: x", &["bug"])],
            vec![],
        ),
        (
            "worker crash-security #500",
            vec![],
            vec![issue(500, "x", &["crash"])],
            vec![],
        ),
        (
            "worker flaky #600",
            vec![],
            vec![issue(600, "f", &["flaky"])],
            vec![],
        ),
        (
            "worker leftover-worktree t/9-z",
            vec![],
            vec![],
            vec![(
                "worktrees.txt",
                "worktree /w/e\nHEAD f\nbranch refs/heads/t/9-z\n".to_owned(),
            )],
        ),
        (
            "design-technical design-issue #650",
            vec![],
            vec![issue(650, "d", &["design", "ready"])],
            vec![],
        ),
        (
            "audit due",
            vec![],
            vec![],
            vec![(
                "main-log.txt",
                [
                    commit(103, RETRO_T, "Retro", &[("A", "docs/retros/0001.md")]),
                    commit(
                        101,
                        ROOT_T,
                        "Add plan",
                        &[("A", "PLAN.md"), ("A", "docs/PRODUCT.md")],
                    ),
                ]
                .concat(),
            )],
        ),
        (
            "retro due",
            vec![],
            vec![],
            vec![("tags.txt", format!("m1 {}\n", RETRO_T + 1))],
        ),
        (
            "design product #800",
            vec![],
            vec![ready(800, "M3", &["design-product"], "")],
            vec![],
        ),
        (
            "worker ready #700",
            vec![],
            vec![ready(700, "M0", &[], "")],
            vec![],
        ),
        // ADR 0015: an issue filed after today's Planner run; the same record as `idle`'s.
        (
            "planner new-issues",
            vec![],
            vec![filed(702, &[], M0, "2026-11-24T05:01:00Z")],
            vec![(
                "records.txt",
                records(&[("ops/journal/2026-11-24/0500-p.md", "- Session: planner")]),
            )],
        ),
        (
            "idle",
            vec![],
            vec![],
            vec![(
                "records.txt",
                records(&[("ops/journal/2026-11-24/0500-p.md", "- Session: planner")]),
            )],
        ),
    ];
    for start in 0..steps.len() {
        let mut feed = Vec::new();
        let mut issues = Vec::new();
        let mut changes: Vec<(&str, Option<String>)> = Vec::new();
        for (_, f, i, c) in &steps[start..] {
            feed.extend(f.iter().cloned());
            issues.extend(i.iter().cloned());
            changes.extend(c.iter().map(|(n, t)| (*n, Some(t.clone()))));
        }
        changes.push(feed_plus(&feed));
        changes.push(plus("issues.json", &issues));
        let got = pick(&changes);
        assert!(got.starts_with(steps[start].0), "from step {start}: {got}");
    }
    // Step 8's Planner term (#244) can't sit in the list above: the `idle` entry's Planner record of today turns
    // it off. Without that entry and with no ops/QUEUE.md, every step from 1 to 7 still wins
    // over `planner due`, and `planner due` wins over the ready issue of step 10.
    let ready_at = steps
        .iter()
        .position(|s| s.0 == "worker ready #700")
        .unwrap();
    // `planner due` also wins over Design: product, its step-8 neighbour (#249).
    let product_at = steps
        .iter()
        .position(|s| s.0 == "design product #800")
        .unwrap();
    for start in 0..=ready_at {
        let mut feed = Vec::new();
        let mut issues = Vec::new();
        let mut changes: Vec<(&str, Option<String>)> = vec![("queue.md", None)];
        for (_, f, i, c) in &steps[start..=ready_at] {
            feed.extend(f.iter().cloned());
            issues.extend(i.iter().cloned());
            changes.extend(c.iter().map(|(n, t)| (*n, Some(t.clone()))));
        }
        changes.push(feed_plus(&feed));
        changes.push(plus("issues.json", &issues));
        let want = if start >= product_at {
            "planner due"
        } else {
            steps[start].0
        };
        let got = pick(&changes);
        assert!(got.starts_with(want), "step 8, from step {start}: {got}");
    }
}

#[test]
fn malformed_inputs_exit_1() {
    let bad: Vec<(&str, &str)> = vec![
        ("feed.jsonl", "{\"kind\":\"issue\"}\n"),
        (
            "feed.jsonl",
            "{\"kind\":\"other\",\"url\":\"u\",\"created_at\":\"t\"}\n",
        ),
        ("feed.jsonl", "not json\n"),
        ("feed.jsonl", "{\"kind\":\"comment\",\"url\":\"u\"}\n"),
        ("owner-open.json", "{}"),
        (
            "owner-open.json",
            r#"[{"number":238,"labels":[],"comments":[{"author":{"login":1},"body":"x"}]}]"#,
        ),
        ("owner-closed.json", r#"[{"number":1,"comments":[]}]"#),
        ("prs.json", r#"[{"number":-1}]"#),
        (
            "prs.json",
            r#"[{"number":1,"state":"OPEN","isDraft":false,"body":"","headRefName":"b","labels":[],"statusCheckRollup":{},"mergeable":"MERGEABLE"}]"#,
        ),
        (
            "prs.json",
            r#"[{"number":1,"state":"OPEN","isDraft":false,"body":"","headRefName":"b","labels":[],"statusCheckRollup":[{"__typename":"StatusContext","context":"ai-review"}],"mergeable":"MERGEABLE"}]"#,
        ),
        ("issues.json", r#"[{"number":1.5,"title":"t","labels":[]}]"#),
        (
            "issues.json",
            r#"[{"number":1,"title":"t","labels":[{"name":2}]}]"#,
        ),
        (
            "runs.json",
            r#"[{"databaseId":1,"status":"completed","event":"push"}]"#,
        ),
        ("runs.json", "[1]"),
    ];
    for (name, text) in bad {
        let o = run_with(&[set(name, text.to_owned())]).unwrap();
        assert_eq!(o.status.code(), Some(1), "{name}: {text}");
        assert!(o.stdout.is_empty(), "{name}: {text}");
    }
    // `mergeable` (#270): missing, not a string or an unknown value is exit 1, also on a
    // merged PR (every PR is parsed in full). The unchanged list picks `planner`.
    let open = pr(300, "OPEN", "Closes #301", "t/301-y", &[], GREEN);
    let merged = pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]");
    assert_eq!(
        pick(&[set("prs.json", format!("[{open},{merged}]"))]),
        "planner"
    );
    // A conflicting open PR's statusCheckRollup is still parsed (R1.1).
    let bad_rollup = set_mergeable(
        &pr(300, "OPEN", "Closes #301", "t/301-y", &[], "{}"),
        r#""CONFLICTING""#,
    );
    let out = run_with(&[set("prs.json", format!("[{bad_rollup},{merged}]"))]).unwrap();
    assert_eq!(out.status.code(), Some(1), "{bad_rollup}");
    assert!(out.stdout.is_empty(), "{bad_rollup}");
    for v in ["", "1", "null", r#""DIRTY""#, r#""conflicting""#] {
        for (o, m) in [
            (set_mergeable(&open, v), merged.clone()),
            (open.clone(), set_mergeable(&merged, v)),
        ] {
            let text = format!("[{o},{m}]");
            let out = run_with(&[set("prs.json", text.clone())]).unwrap();
            assert_eq!(out.status.code(), Some(1), "{text}");
            assert!(out.stdout.is_empty(), "{text}");
        }
    }
    for name in [
        "feed.jsonl",
        "floor.txt",
        "owner-open.json",
        "owner-closed.json",
        "prs.json",
        "issues.json",
        "runs.json",
        "worktrees.txt",
        "now.txt",
        "main-log.txt",
        "tags.txt",
        "milestones.json",
        "blocked.json",
        "records.txt",
        "all-issues.json",
        "areas.toml",
        "design-ready.json",
    ] {
        let o = run_with(&[(name, None)]).unwrap();
        assert_eq!(o.status.code(), Some(1), "missing {name}");
    }
}

#[test]
fn usage_and_live_failure() {
    let xtask = || Command::new(env!("CARGO_BIN_EXE_xtask"));
    for args in [
        &["next-session", "--from"][..],
        &["next-session", "--x", "d"],
        &["next-session", "--from", "a", "b"],
    ] {
        let o = xtask().args(args).output().unwrap();
        assert_eq!(o.status.code(), Some(1), "{args:?}");
    }
    // Live mode in a directory without the feed script: the command can't run, exit 2. Git is
    // kept out of the checkout above it, so the run can't append to its pick log (ADR 0018
    // task 2); pick_log_* below test the log.
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("next-session-live");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let o = xtask()
        .arg("next-session")
        .current_dir(&dir)
        .env("GIT_CEILING_DIRECTORIES", env!("CARGO_TARGET_TMPDIR"))
        .output()
        .unwrap();
    assert_eq!(
        o.status.code(),
        Some(2),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(o.stdout.is_empty());
}

/// `n` commits after the audit record, each changing `path`.
fn merges(n: u64, path: &str) -> Vec<String> {
    (0..n)
        .map(|i| commit(i.saturating_add(200), NOW - 60, "m", &[("M", path)]))
        .collect()
}

#[test]
fn step7_audit_product_merges() {
    // The base has 1 product merge after the record (the record's own commit isn't counted).
    assert_eq!(pick(&[log_with(&merges(8, "crates/c.rs"))]), "planner");
    assert_eq!(pick(&[log_with(&merges(9, "crates/c.rs"))]), "audit due");
    // Each product path counts; files outside them don't.
    for path in [
        "crates/x/src/lib.rs",
        "bindings/web/src/lib.rs",
        "apps/web/src/App.tsx",
        "fuzz/fuzz_targets/a.rs",
        "tools/jpdf-cli/src/main.rs",
        "tools/fsio/src/lib.rs",
        "\"crates/\\303\\251.rs\"",
    ] {
        assert_eq!(pick(&[log_with(&merges(9, path))]), "audit due", "{path}");
    }
    for path in [
        "xtask/src/main.rs",
        "tools/jpdf-cli-extra/a.rs",
        "tools/fsiox/a.rs",
        "ops/TICK.md",
        "specs/crates/a.md",
        "cratesx/a.rs",
    ] {
        assert_eq!(pick(&[log_with(&merges(9, path))]), "planner", "{path}");
    }
    // A deletion counts as a change.
    let del = (0..9)
        .map(|i| commit(300 + i, NOW - 60, "d", &[("D", "crates/old.rs")]))
        .collect::<Vec<_>>();
    assert_eq!(pick(&[log_with(&del)]), "audit due");
    let o = run_with(&[log_with(&merges(9, "crates/c.rs"))]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains(&format!(
            "Rule: g (audit due: 10 product merges since {:07x})\n",
            104
        )),
        "{out}"
    );
    assert!(
        out.contains(&format!(
            "- git log --first-parent --oneline {:07x}..origin/main\n",
            104
        )),
        "{out}"
    );
}

/// #282: a due audit or retro is not picked while an open agent PR links an open issue with
/// that label (the slot is already being done), whatever the PR's checks say.
#[test]
fn step7_slot_in_flight() {
    let audit_due = log_with(&merges(9, "crates/c.rs"));
    let slot = |issue_labels: &[&str], pr_json: String| {
        vec![
            audit_due.clone(),
            plus("issues.json", &[issue(400, "Audit 0007", issue_labels)]),
            plus("prs.json", &[pr_json]),
        ]
    };
    let open_pr = |body: &str| pr(401, "OPEN", body, "t/400-audit", &[], GREEN);
    assert_eq!(pick(std::slice::from_ref(&audit_due)), "audit due");
    let doing = slot(&["audit", "in-progress"], open_pr("Closes #400"));
    assert_eq!(pick(&doing), "planner");
    let out = String::from_utf8(run_with(&doing).unwrap().stdout).unwrap();
    assert!(
        out.contains(&format!(
            "- audit due (10 product merges since {:07x}) but PR #401 is open for it: not picked\n",
            104
        )),
        "{out}"
    );
    // The label alone is enough, and a draft or failing PR counts too: a failing one is step 3's.
    assert_eq!(pick(&slot(&["audit"], open_pr("Closes #400"))), "planner");
    let failing = pr(401, "OPEN", "Closes #400", "t/400-audit", &[], "null");
    assert_eq!(
        pick(&slot(&["audit"], failing.clone())),
        "worker own-pr #401"
    );
    // Parked for the owner: step 3 skips it, and the audit is still not redone.
    assert_eq!(pick(&slot(&["audit", "owner-todo"], failing)), "planner");
    // Near misses: the audit is still due.
    for (l, p) in [
        (vec!["retro"], open_pr("Closes #400")),
        (vec!["audit-x"], open_pr("Closes #400")),
        (vec!["in-progress"], open_pr("Closes #400")),
        (vec!["audit"], open_pr("Closes #402")),
        (vec!["audit"], open_pr("See #400")),
        (
            vec!["audit"],
            pr(401, "MERGED", "Closes #400", "t/400-audit", &[], "[]"),
        ),
        (
            vec!["audit"],
            pr(401, "CLOSED", "Closes #400", "t/400-audit", &[], "[]"),
        ),
        (
            vec!["audit"],
            raw_pr(401, "OPEN", "Closes #400", "t/400-audit", &[], GREEN),
        ),
        // The PR's own label is not the linked issue's.
        (
            vec![],
            pr(401, "OPEN", "Closes #400", "t/400-audit", &["audit"], GREEN),
        ),
    ] {
        assert_eq!(pick(&slot(&l, p.clone())), "audit due", "{l:?} {p}");
    }
    // A linked issue that is closed (not in issues.json) doesn't hold the slot.
    assert_eq!(
        pick(&[
            audit_due.clone(),
            plus("prs.json", &[open_pr("Closes #400")])
        ]),
        "audit due"
    );

    // The retro: due on a later UTC day than its record (the audit record stays newer).
    let now = set("now.txt", format!("{}\n", RETRO_T + 2 * DAY));
    let log = set(
        "main-log.txt",
        [
            commit(
                104,
                RETRO_T + 2 * DAY - 10,
                "Audit",
                &[("A", "docs/audits/0006.md")],
            ),
            commit(103, RETRO_T, "Retro", &[("A", "docs/retros/0001.md")]),
            commit(
                101,
                ROOT_T,
                "Add plan",
                &[("A", "PLAN.md"), ("A", "docs/PRODUCT.md")],
            ),
        ]
        .concat(),
    );
    let retro = |issue_labels: &[&str]| {
        pick(&[
            now.clone(),
            log.clone(),
            plus("issues.json", &[issue(410, "Retro 0003", issue_labels)]),
            plus(
                "prs.json",
                &[pr(411, "OPEN", "Closes #410", "t/410-retro", &[], GREEN)],
            ),
        ])
    };
    assert_eq!(retro(&[]), "retro due");
    assert_eq!(retro(&["audit"]), "retro due");
    assert_eq!(retro(&["retro", "in-progress"]), "planner");
    // An audit in flight while a retro is due falls through to the retro.
    let mut both = slot(&["audit"], open_pr("Closes #400"));
    both.push(set("now.txt", format!("{}\n", NOW + 6 * DAY)));
    // NOW + 6 days is 2026-11-30: a Planner record of 2026-11-29 keeps step 8 off.
    both.push(set(
        "records.txt",
        records(&[("ops/journal/2026-11-29/0000-p.md", "- Session: planner")]),
    ));
    assert_eq!(pick(&both), "retro due");
    // Both in flight: neither is picked, and the brief notes both.
    both.extend([
        plus(
            "issues.json",
            &[
                issue(400, "Audit 0007", &["audit"]),
                issue(410, "Retro 0003", &["retro"]),
            ],
        ),
        plus(
            "prs.json",
            &[
                open_pr("Closes #400"),
                pr(411, "OPEN", "Closes #410", "t/410-retro", &[], GREEN),
            ],
        ),
    ]);
    assert_eq!(pick(&both), "planner");
    let out = String::from_utf8(run_with(&both).unwrap().stdout).unwrap();
    assert!(
        out.contains(&format!(
            "- audit due (10 product merges since {:07x}) but PR #401 is open for it: not picked\n",
            104
        )),
        "{out}"
    );
    assert!(
        out.contains(&format!(
            "- retro due (no retro record dated 2026-11-30 (newest: {:07x}, 2026-11-24)) but PR #411 is open for it: not picked\n",
            103
        )),
        "{out}"
    );
    // Two open PRs hold the audit: the note names the lowest number, whatever the list order.
    let two = vec![
        audit_due.clone(),
        plus(
            "issues.json",
            &[
                issue(400, "Audit 0007", &["audit"]),
                issue(402, "Audit 0007", &["audit"]),
            ],
        ),
        plus(
            "prs.json",
            &[
                pr(403, "OPEN", "Closes #402", "t/402-audit", &[], GREEN),
                open_pr("Closes #400"),
            ],
        ),
    ];
    let lowest = String::from_utf8(run_with(&two).unwrap().stdout).unwrap();
    assert!(lowest.contains("but PR #401 is open for it"), "{lowest}");
    assert!(!lowest.contains("PR #403"), "{lowest}");
}

#[test]
fn step7_audit_records_and_age() {
    let at = |t: i64| set("now.txt", format!("{}\n", t));
    // Seven days after the audit record, with a retro record dated the same UTC day as now (so
    // no retro, ADR 0018 clause 2).
    let log = |now: i64| {
        retro_log_first(
            commit(103, now - 5, "Retro", &[("A", "docs/retros/0001.md")]),
            commit(104, AUDIT_T, "Audit", &[("A", "docs/audits/0006.md")]),
        )
    };
    // AUDIT_T + WEEK - 1 is 2026-12-01T03:59:59Z: a Planner record of 2026-11-29 keeps step 8's
    // 7-day trigger off, so nothing applies.
    let planned = set(
        "records.txt",
        records(&[("ops/journal/2026-11-29/0000-p.md", "- Session: planner")]),
    );
    assert_eq!(
        pick(&[at(AUDIT_T + WEEK - 1), log(AUDIT_T + WEEK - 1), planned]),
        "planner"
    );
    assert_eq!(
        pick(&[at(AUDIT_T + WEEK), log(AUDIT_T + WEEK)]),
        "audit due"
    );
    // No audit record at all.
    let no_audit = |files: &[(&str, &str)]| {
        let log = [
            commit(110, NOW - 60, "x", files),
            commit(103, RETRO_T, "Retro", &[("A", "docs/retros/0001.md")]),
            commit(
                101,
                ROOT_T,
                "Add plan",
                &[("A", "PLAN.md"), ("A", "docs/PRODUCT.md")],
            ),
        ]
        .concat();
        pick(&[set("main-log.txt", log)])
    };
    assert_eq!(no_audit(&[]), "audit due");
    // Only an added NNNN.md record counts: a changed one, other names, other folders don't.
    for f in [
        ("M", "docs/audits/0006.md"),
        ("A", "docs/audits/0007-x.md"),
        ("A", "docs/audits/007.md"),
        ("A", "docs/audits/00071.md"),
        ("A", "docs/audits/sub/0007.md"),
        ("A", "docs/retros/0007.md"),
    ] {
        assert_eq!(no_audit(&[f]), "audit due", "{f:?}");
    }
    // A user-advocate record is an audit slot too.
    assert_eq!(no_audit(&[("A", "docs/advocate/0007.md")]), "planner");
    assert_eq!(no_audit(&[("A", "docs/audits/0007.md")]), "planner");
}

/// 2026-11-29T00:00:00Z, the start of a UTC day (ADR 0018 Verification).
const DAY_START: i64 = NOW + 4 * DAY + 18 * HOUR;

/// A log of these two commits, newest first, on top of the root.
fn retro_log_first(newest: String, next: String) -> (&'static str, Option<String>) {
    let root = commit(
        101,
        ROOT_T,
        "Add plan",
        &[("A", "PLAN.md"), ("A", "docs/PRODUCT.md")],
    );
    set("main-log.txt", [newest, next, root].concat())
}

/// A log whose newest commits are an audit record at `audit` and a retro record at `retro`.
fn retro_log(audit: i64, retro: i64) -> (&'static str, Option<String>) {
    retro_log_first(
        commit(104, audit, "Audit", &[("A", "docs/audits/0006.md")]),
        commit(103, retro, "Retro", &[("A", "docs/retros/0001.md")]),
    )
}

#[test]
fn step7_retro() {
    // Rule h is daily (ADR 0018 clause 2): due when no retro record is dated today (UTC). The
    // audit record stays newer, so the audit isn't due.
    let at = |t: i64| set("now.txt", format!("{}\n", t));
    let day = |now: i64, retro: i64| pick(&[at(now), retro_log(now - 10, retro)]);
    // The UTC-day boundary: a record one second before midnight is yesterday's (due); one at
    // midnight is today's (not). A 24-hour age would call both not due.
    assert_eq!(day(DAY_START, DAY_START - 1), "retro due");
    assert_eq!(day(DAY_START, DAY_START), "planner");
    // A record on another UTC day 30 minutes ago is due; one 23 hours old on the same day is not.
    assert_eq!(day(DAY_START + 1800, DAY_START - 1800), "retro due");
    assert_eq!(day(DAY_START + 23 * HOUR, DAY_START), "planner");
    assert_eq!(day(DAY_START + DAY - 1, DAY_START), "planner");
    assert_eq!(day(DAY_START + DAY, DAY_START), "retro due");
    // A record dated after now (clock skew) is not before today: not due.
    assert_eq!(day(DAY_START, DAY_START + DAY), "planner");
    // The reason names the day and the newest record.
    let o = run_with(&[at(DAY_START), retro_log(DAY_START - 10, DAY_START - 1)]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains(&format!(
            "Rule: h (retro due: no retro record dated 2026-11-29 (newest: {:07x}, 2026-11-28))\n",
            103
        )),
        "{out}"
    );
    // No retro record: due at once, the first commit's age doesn't matter.
    let no_retro = |now: i64| {
        let log = [
            commit(104, now - 10, "Audit", &[("A", "docs/audits/0006.md")]),
            commit(
                101,
                ROOT_T,
                "Add plan",
                &[("A", "PLAN.md"), ("A", "docs/PRODUCT.md")],
            ),
        ]
        .concat();
        // The base's tag and blocked events would be incidents since the first commit.
        vec![
            at(now),
            set("main-log.txt", log),
            set("tags.txt", String::new()),
            set("blocked.json", "[]".to_owned()),
        ]
    };
    assert_eq!(pick(&no_retro(ROOT_T + 60)), "retro due");
    let o = run_with(&no_retro(ROOT_T + 60)).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains("Rule: h (retro due: no retro record on origin/main)\n"),
        "{out}"
    );
    // An audit due comes first.
    assert_eq!(pick(&[at(AUDIT_T + WEEK)]), "audit due");
}

/// ADR 0018 Verification: "today" is the UTC day of `now`, never the local clock's. The Mac
/// mini runs at +07:00, where 2026-11-28T23:59:59Z and 2026-11-29T00:00:00Z are both
/// 2026-11-29: the same fixtures give the same picks under a +07:00 and a -10:00 `TZ`.
#[test]
fn step7_retro_day_ignores_tz() {
    for tz in ["Asia/Ho_Chi_Minh", "Pacific/Honolulu", "UTC"] {
        for (retro, want) in [(DAY_START - 1, "retro due"), (DAY_START, "planner")] {
            let dir = fixture_dir(&[
                set("now.txt", format!("{DAY_START}\n")),
                retro_log(DAY_START - 10, retro),
            ])
            .unwrap();
            let o = Command::new(env!("CARGO_BIN_EXE_xtask"))
                .args(["next-session", "--from", &dir.to_string_lossy()])
                .env("TZ", tz)
                .output()
                .unwrap();
            let out = String::from_utf8_lossy(&o.stdout);
            assert_eq!(
                out.lines().next(),
                Some(want),
                "TZ={tz} retro={retro}: {out}"
            );
        }
    }
}

/// Step 7 comes before step 8 (ADR 0018 clause 2): on a day both are due (no retro record
/// today, no Planner record in 7 days), the retro runs first.
#[test]
fn step7_retro_before_step8() {
    let both = |records: &str| {
        pick(&[
            set("now.txt", format!("{DAY_START}\n")),
            retro_log(DAY_START - 10, DAY_START - 1),
            set("records.txt", records.to_owned()),
        ])
    };
    assert_eq!(both(""), "retro due");
    // The near miss: a retro record today leaves step 8's Planner due.
    let planner_only = pick(&[
        set("now.txt", format!("{DAY_START}\n")),
        retro_log(DAY_START - 10, DAY_START),
        set("records.txt", String::new()),
    ]);
    assert_eq!(planner_only, "planner due");
}

#[test]
fn step7_retro_incidents() {
    // The base's retro record is dated today (02:00Z), so each incident below falls on a day that
    // already has a record: still due (ADR 0018 clause 2, today's terms).
    // A revert after the retro record (the base has one before it).
    let rev = |subject: &str| pick(&[log_with(&[commit(120, NOW - 60, subject, &[])])]);
    assert_eq!(rev("Revert \"feature\" (#10) (#11)"), "retro due");
    assert_eq!(rev("Reverts feature"), "planner");
    assert_eq!(rev("Revert feature"), "planner");
    assert_eq!(rev("x Revert \"feature\""), "planner");
    // A judge alarm raised after the retro record.
    let alarm = |t: i64| pick(&[set("judge-alarm-since", format!("{t}\n"))]);
    assert_eq!(alarm(RETRO_T + 1), "retro due");
    assert_eq!(alarm(RETRO_T), "planner");
    // A milestone tag created after the retro record.
    let tag = |line: &str| pick(&[set("tags.txt", format!("{line}\n"))]);
    assert_eq!(tag(&format!("m1 {}", RETRO_T + 1)), "retro due");
    assert_eq!(tag(&format!("m12 {}", NOW)), "retro due");
    for near in [
        format!("m1 {RETRO_T}"),
        format!("v1 {NOW}"),
        format!("m1a {NOW}"),
        format!("m {NOW}"),
        format!("M1 {NOW}"),
    ] {
        assert_eq!(tag(&near), "planner", "{near}");
    }
    let o = run_with(&[set("tags.txt", format!("m1 {}\n", RETRO_T + 1))]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains(&format!(
            "Rule: h (retro due: incident: milestone tag m1 since {:07x})\n",
            103
        )),
        "{out}"
    );
}

#[test]
fn step7_retro_blocked_incident() {
    let third = |events: &[String]| pick(&[plus("blocked.json", &[blocked_issue(190, events)])]);
    // The base has 2 (#187, #188; #189's event is at the retro record's second, not after).
    assert_eq!(
        third(&[labeled("blocked", "2026-11-24T05:00:00Z")]),
        "retro due"
    );
    assert_eq!(
        third(&[labeled("blocked", "2026-11-22T06:00:00Z")]),
        "planner"
    );
    assert_eq!(
        third(&[labeled("blocked-x", "2026-11-24T05:00:00Z")]),
        "planner"
    );
    assert_eq!(
        third(&[
            r#"{"event":"unlabeled","created_at":"2026-11-24T05:00:00Z","label":{"name":"blocked"}}"#
                .to_owned()
        ]),
        "planner"
    );
    // The same issue twice counts once.
    assert_eq!(
        pick(&[plus(
            "blocked.json",
            &[blocked_issue(
                187,
                &[labeled("blocked", "2026-11-24T05:00:00Z")]
            )]
        )]),
        "planner"
    );
    let o = run_with(&[plus(
        "blocked.json",
        &[blocked_issue(
            190,
            &[labeled("blocked", "2026-11-24T05:00:00Z")],
        )],
    )])
    .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains(&format!(
            "Rule: h (retro due: incident: 3 issues labeled blocked since {:07x} (#187, #188, #190))\n",
            103
        )),
        "{out}"
    );
}

#[test]
fn step10_ready_issue() {
    let with = |extra: &[String]| pick(&[plus("issues.json", extra)]);
    assert_eq!(with(&[ready(701, "M0", &[], "")]), "worker ready #701");
    assert_eq!(
        with(&[ready(702, "M0", &[], ""), ready(701, "M0", &[], "")]),
        "worker ready #701"
    );
    // Lowest open M<n> by number: M1 is not current while M0 is open.
    assert_eq!(with(&[ready(701, "M1", &[], "")]), "planner");
    let ms = |list: &str| set("milestones.json", list.to_owned());
    assert_eq!(
        pick(&[
            plus(
                "issues.json",
                &[ready(701, "M2", &[], ""), ready(702, "M10", &[], "")]
            ),
            ms(r#"[{"title":"M10"},{"title":"M2"},{"title":"Mx"},{"title":"M-1"}]"#),
            // M2 is planned, so step 8 doesn't pick the Planner first.
            set("queue.md", "Milestone: M2\n".to_owned())
        ]),
        "worker ready #701"
    );
    assert_eq!(
        pick(&[plus("issues.json", &[ready(701, "M0", &[], "")]), ms("[]")]),
        "planner"
    );
    // Near misses: no milestone, not ready, each skip label, in flight (each a product-area
    // issue, so only the filter named misses).
    assert_eq!(
        with(&[full_issue(701, "r", &["ready", "area:engine"], "", "null")]),
        "planner"
    );
    assert_eq!(
        with(&[full_issue(
            701,
            "r",
            &["area:engine"],
            "",
            r#"{"title":"M0"}"#
        )]),
        "planner"
    );
    for l in [
        "owner-todo",
        "blocked",
        "deferred",
        "in-progress",
        "design",
        "design-pending",
    ] {
        // Since #275 step 6 takes a `design` and `ready` issue before step 10 sees it, so step
        // 10's own `design` skip is defensive only and no fixture reaches it (R1.2).
        let want = if l == "design" {
            "design-technical design-issue #701"
        } else {
            "planner"
        };
        assert_eq!(with(&[ready(701, "M0", &[l], "")]), want, "{l}");
    }
    // #301 (ready, M0) is linked by the open PR #300 in the base; without the PR it's picked.
    let merged = pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]");
    let closed = pr(300, "CLOSED", "Closes #301", "t/301-y", &[], "[]");
    assert_eq!(
        pick(&[set("prs.json", format!("[{closed},{merged}]"))]),
        "worker ready #301"
    );
}

#[test]
fn step10_dependencies() {
    let one = |body: &str| pick(&[plus("issues.json", &[ready(701, "M0", &[], body)])]);
    // #150 is open in the base, #149 is not.
    assert_eq!(one("x\nDepends on: #150 (task 1a)."), "planner");
    assert_eq!(one("**Depends on:** #149, #150."), "planner");
    assert_eq!(one("Depends on: #149."), "worker ready #701");
    assert_eq!(one("Depends on: none."), "worker ready #701");
    // Only the text after `Depends on:` on its own line counts.
    assert_eq!(one("See #150.\nDepends on: #149"), "worker ready #701");
    assert_eq!(one("Depends on:\n#150"), "worker ready #701");
    assert_eq!(one("depends on: #150"), "worker ready #701");
    // R1.2: a number in prose after the phrase isn't a dependency.
    assert_eq!(
        one("with its Depends on: issues closed (#150)."),
        "worker ready #701"
    );
    assert_eq!(
        one("Depends on: #149 (task 1a), #150 (task 1b)."),
        "planner"
    );
    // #412: a mention inside a line isn't the dependency line (#303's body, which idled the
    // loop); the same words at the line's start are.
    assert_eq!(
        one("Its `Depends on: #150` is met by #150 part 1."),
        "worker ready #701"
    );
    assert_eq!(
        one("**Refs:** PLAN §3. Depends on: #150."),
        "worker ready #701"
    );
    assert_eq!(one("**Refs:** PLAN §3.\n  Depends on: #150."), "planner");
    // A lower-numbered blocked one doesn't hide a later free one.
    assert_eq!(
        pick(&[plus(
            "issues.json",
            &[
                ready(701, "M0", &[], "Depends on: #150"),
                ready(702, "M0", &[], "")
            ]
        )]),
        "worker ready #702"
    );
}

#[test]
fn queue_not_utf8_exit_1() {
    // `--from` reads `queue.md` as text: bad bytes are a broken fixture, not "no plan".
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("next-session-queue-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    for (name, text) in base() {
        if name != "queue.md" {
            fs::write(dir.join(name), text).unwrap();
        }
    }
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(["next-session", "--from", &dir.to_string_lossy()])
            .output()
            .unwrap()
    };
    // Control: the same fixture with a valid queue.md (non-ASCII UTF-8 too, as the real file
    // has) picks normally.
    fs::write(dir.join("queue.md"), "Milestone: M0\n#1 → #2\n").unwrap();
    let o = run();
    assert_eq!(o.status.code(), Some(0));
    assert!(
        String::from_utf8(o.stdout)
            .unwrap()
            .starts_with("planner\n")
    );
    fs::write(dir.join("queue.md"), b"Milestone: M0\n\xff\n").unwrap();
    let o = run();
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty());
    let err = String::from_utf8(o.stderr).unwrap();
    assert!(err.contains("queue.md"), "{err}");
}

#[test]
fn new_inputs_malformed_exit_1() {
    let bad: Vec<(&str, String)> =
        vec![
        ("now.txt", "x\n".to_owned()),
        ("now.txt", "+1795500000\n".to_owned()),
        ("now.txt", "".to_owned()),
        ("main-log.txt", "".to_owned()),
        ("main-log.txt", "M\tcrates/a.rs\n".to_owned()),
        ("main-log.txt", format!("commit abc {NOW} x\n")),
        ("main-log.txt", format!("commit {:040x} x y\n", 1)),
        ("main-log.txt", format!("{}R100\ta\tb\n", base_log().concat())),
        ("main-log.txt", format!("{}A crates/a.rs\n", base_log().concat())),
        ("tags.txt", "m1\n".to_owned()),
        ("tags.txt", "m1 x\n".to_owned()),
        ("milestones.json", "{}".to_owned()),
        ("milestones.json", r#"[{"title":1}]"#.to_owned()),
        ("blocked.json", "{}".to_owned()),
        ("blocked.json", r#"[{"number":1}]"#.to_owned()),
        (
            "blocked.json",
            format!("[{}]", blocked_issue(1, &[labeled("blocked", "2026-11-24")])),
        ),
        (
            "blocked.json",
            r#"[{"number":1,"events":[{"event":"labeled","created_at":"2026-11-24T00:00:00Z"}]}]"#
                .to_owned(),
        ),
        ("judge-alarm-since", "\n".to_owned()),
        ("judge-alarm-since", "soon\n".to_owned()),
        (
            "issues.json",
            r#"[{"number":1,"title":"t","labels":[],"milestone":null}]"#.to_owned(),
        ),
        (
            "issues.json",
            r#"[{"number":1,"title":"t","labels":[],"body":""}]"#.to_owned(),
        ),
        (
            "issues.json",
            r#"[{"number":1,"title":"t","labels":[],"body":"","milestone":{"title":2}}]"#
                .to_owned(),
        ),
    ];
    for (name, text) in bad {
        let o = run_with(&[set(name, text.clone())]).unwrap();
        assert_eq!(o.status.code(), Some(1), "{name}: {text}");
        assert!(o.stdout.is_empty(), "{name}: {text}");
    }
    // R1.1: every step-7 input is parsed when the pick is `audit due` or an earlier step too.
    let audit_now = set("now.txt", format!("{}\n", AUDIT_T + WEEK));
    assert_eq!(pick(std::slice::from_ref(&audit_now)), "audit due");
    let owner = feed_plus(&[feed_issue(250)]);
    assert_eq!(
        pick(std::slice::from_ref(&owner)),
        format!("owner-feed {ISSUES}250")
    );
    for (name, text) in [
        ("blocked.json", r#"{"not":"a list"}"#),
        ("blocked.json", r#"[{"number":1}]"#),
        ("tags.txt", "m1\n"),
        ("main-log.txt", "x\n"),
    ] {
        for first in [&audit_now, &owner] {
            let o = run_with(&[first.clone(), set(name, text.to_owned())]).unwrap();
            assert_eq!(o.status.code(), Some(1), "{name}: {text}");
            assert!(o.stdout.is_empty(), "{name}: {text}");
        }
    }
    // A commit with an empty subject and no files parses.
    let o = run_with(&[log_with(&[format!("commit {:040x} {}\n", 9, NOW - 5)])]).unwrap();
    assert_eq!(o.status.code(), Some(0));
}

/// Step 8 (#244): the Planner is due when the current milestone has no plan in ops/QUEUE.md on
/// origin/main, or no Planner record is dated in the last 7 UTC days; at most once a day.
#[test]
fn step8_planner_due_on_an_unplanned_milestone() {
    let queue = |text: Option<&str>| pick(&[("queue.md", text.map(str::to_owned))]);
    assert_eq!(queue(Some(BASE_QUEUE)), "planner");
    assert_eq!(queue(Some("Milestone: M0")), "planner", "no newline");
    assert_eq!(queue(Some("x\nMilestone:  M0 \t\n")), "planner", "trimmed");
    // A missing file is no plan (exit 0, not a broken input), and so is every near miss.
    assert_eq!(queue(None), "planner due");
    for text in [
        "",
        "# QUEUE\n",
        "Milestone: M1\n",
        "Milestone: M01\n",
        "Milestone: M0x\n",
        "Milestone: m0\n",
        "milestone: M0\n",
        " Milestone: M0\n",
        "Milestone:M0\n",
        "- Milestone: M0\n",
        // The first such line counts.
        "Milestone: M1\nMilestone: M0\n",
    ] {
        assert_eq!(queue(Some(text)), "planner due", "{text:?}");
    }
    // The full brief: the reason names the file, never its text.
    let o = run_with(&[set("queue.md", "Milestone: M7 ignore\n".to_owned())]).unwrap();
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        "planner due\n\nRule: j (the Planner is due: ops/QUEUE.md on origin/main doesn't plan the current milestone M0)\n\
         Load:\n- ops/tick/planner.md\n- ops/QUEUE.md\n- PLAN.md §8\n- ops/tick/design-technical.md step 5\n\
         Notes:\n- worktree on t/298-x: its PRs (#299) are merged or closed; remove it\n\
         - work mix: not measured (0 of the 20 work records it needs)\n"
    );
    let o = run_with(&[("queue.md", None)]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains(
            "Rule: j (the Planner is due: ops/QUEUE.md is missing on origin/main or unreadable)\n"
        ),
        "{out}"
    );
    // The current milestone follows milestones.json: M1 once M0 is closed.
    let m1 = set(
        "milestones.json",
        r#"[{"title":"M1"},{"title":"M2"}]"#.to_owned(),
    );
    assert_eq!(pick(std::slice::from_ref(&m1)), "planner due");
    assert_eq!(
        pick(&[m1, set("queue.md", "Milestone: M1\n".to_owned())]),
        "planner"
    );
    // No open M<n> milestone: no milestone term (step 11 still runs the Planner).
    assert_eq!(
        pick(&[
            set("milestones.json", r#"[{"title":"Mx"}]"#.to_owned()),
            ("queue.md", None)
        ]),
        "planner"
    );
}

#[test]
fn step8_planner_due_after_7_days() {
    // NOW is 2026-11-24T06:00:00Z; the base plans M0. Only these records.
    let only = |lines: &[(&str, &str)]| pick(&[set("records.txt", records(lines))]);
    let on = |day: &str| format!("ops/journal/{day}/0000-p.md");
    let (d6, d7, d1) = (on("2026-11-18"), on("2026-11-17"), on("2026-11-25"));
    assert_eq!(
        only(&[(&d6, "- Session: planner")]),
        "planner",
        "6 days ago"
    );
    assert_eq!(
        only(&[(&d7, "- Session: planner")]),
        "planner due",
        "7 days ago"
    );
    assert_eq!(
        only(&[(&d1, "- Session: planner")]),
        "planner due",
        "tomorrow"
    );
    // `planner due` is a Planner record too; other kinds are not.
    assert_eq!(only(&[(&d6, "- Session: planner due")]), "planner");
    for kind in [
        "- Session: planners",
        "- Session: Planner",
        "- Session: worker planner",
        "- Session: worker ready #5",
    ] {
        assert_eq!(only(&[(&d6, kind)]), "planner due", "{kind}");
    }
    // The reason, and both reasons together.
    let o = run_with(&[set("records.txt", String::new()), ("queue.md", None)]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.contains(
            "Rule: j (the Planner is due: ops/QUEUE.md is missing on origin/main or unreadable; \
             no Session: planner record is dated in the last 7 UTC days)\n"
        ),
        "{out}"
    );
    // The window moves with the clock: at the last second of 2026-11-24 the 2026-11-18 record
    // still counts; at the next midnight it is 7 days old.
    let midnight = 1_795_564_800; // 2026-11-25T00:00:00Z
    // A retro record dated `now` keeps step 7's daily retro off (ADR 0018 clause 2).
    let at = |now: i64| {
        pick(&[
            set("records.txt", records(&[(&d6, "- Session: planner")])),
            set("now.txt", format!("{now}\n")),
            retro_log(now, now),
        ])
    };
    assert_eq!(at(midnight - 1), "planner");
    assert_eq!(at(midnight), "planner due");
}

#[test]
fn step8_once_a_day_and_precedence() {
    let today = ("ops/journal/2026-11-24/0500-p.md", "- Session: planner due");
    let ran = set("records.txt", records(&[today]));
    // The Planner ran today (a `planner due` record): no step 8, and step 11 is idle.
    assert_eq!(pick(&[ran.clone(), ("queue.md", None)]), "idle");
    // Step 8 comes before step 10 and after step 7.
    let ready = plus("issues.json", &[ready(700, "M0", &[], "")]);
    assert_eq!(pick(std::slice::from_ref(&ready)), "worker ready #700");
    assert_eq!(pick(&[ready.clone(), ("queue.md", None)]), "planner due");
    assert_eq!(
        pick(&[ready.clone(), set("records.txt", String::new())]),
        "planner due"
    );
    // Once it ran today, step 10 picks again.
    assert_eq!(pick(&[ready, ("queue.md", None), ran]), "worker ready #700");
    let audit = set(
        "main-log.txt",
        commit(
            101,
            ROOT_T,
            "Add plan",
            &[("A", "PLAN.md"), ("A", "docs/PRODUCT.md")],
        ),
    );
    assert_eq!(pick(&[audit, ("queue.md", None)]), "audit due");
    assert_eq!(
        pick(&[feed_plus(&[feed_issue(250)]), ("queue.md", None)]),
        format!("owner-feed {ISSUES}250")
    );
}

/// `main-log.txt` without `docs/PRODUCT.md`: the base log minus its root commit's line.
fn log_without_product() -> (&'static str, Option<String>) {
    let log = base_log().concat();
    let line = "A\tdocs/PRODUCT.md\n";
    assert_eq!(log.matches(line).count(), 1);
    ("main-log.txt", Some(log.replace(line, "")))
}

/// Step 8, after the Planner (#249, ops/tick/design-product.md): Design: product. `docs/PRODUCT.md`
/// missing on origin/main → `design product v1`; else the lowest workable `ready`
/// `design-product` issue; neither while an open agent PR links an open `design-product` issue.
#[test]
fn step8_design_product() {
    let missing = log_without_product();
    assert_eq!(pick(std::slice::from_ref(&missing)), "design product v1");
    let o = run_with(std::slice::from_ref(&missing)).unwrap();
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        "design product v1\n\nRule: k (Design: product is due: docs/PRODUCT.md is not on origin/main)\n\
         Load:\n- ops/tick/design-product.md\n- PLAN.md §1, §4\n- specs/journeys/\n\
         Notes:\n- worktree on t/298-x: its PRs (#299) are merged or closed; remove it\n"
    );
    // The newest commit touching the path decides: deleted → missing, re-added or changed →
    // present. A rename (`--no-renames`: D plus A) away from the path is a delete.
    let top = |st: &str, path: &str| commit(110, NOW - 60, "x", &[(st, path)]);
    assert_eq!(
        pick(&[log_with(&[top("D", "docs/PRODUCT.md")])]),
        "design product v1"
    );
    for st in ["M", "T", "A"] {
        assert_eq!(
            pick(&[log_with(&[top(st, "docs/PRODUCT.md")])]),
            "planner",
            "{st}"
        );
    }
    assert_eq!(
        pick(&[log_with(&[
            top("A", "docs/PRODUCT.md"),
            commit(109, NOW - 120, "y", &[("D", "docs/PRODUCT.md")]),
        ])]),
        "planner"
    );
    assert_eq!(
        pick(&[log_with(&[
            top("D", "docs/PRODUCT.md"),
            commit(109, NOW - 120, "y", &[("A", "docs/PRODUCT.md")]),
        ])]),
        "design product v1"
    );
    // Only the exact path counts.
    for path in [
        "docs/PRODUCT.md.bak",
        "docs/product.md",
        "PRODUCT.md",
        "x/docs/PRODUCT.md",
        "\"docs/PRODUCT.md\"",
    ] {
        let only = commit(1, ROOT_T, "root", &[("A", path)]);
        let log = log_without_product()
            .1
            .unwrap()
            .replace(&commit(101, ROOT_T, "Add plan", &[("A", "PLAN.md")]), &only);
        assert!(log.contains(path), "{path}");
        assert_eq!(
            pick(&[set("main-log.txt", log)]),
            "design product v1",
            "{path}"
        );
    }

    // With the file on main: a ready design-product issue, lowest number first, in any
    // milestone (or none).
    let product = |n: u64, l: &[&str]| {
        let mut all = vec!["design-product"];
        all.extend_from_slice(l);
        ready(n, "M5", &all, "")
    };
    assert_eq!(
        pick(&[plus("issues.json", &[product(902, &[]), product(901, &[])])]),
        "design product #901"
    );
    assert_eq!(
        pick(&[plus(
            "issues.json",
            &[full_issue(
                903,
                "p",
                &["design-product", "ready"],
                "",
                "null"
            )]
        )]),
        "design product #903"
    );
    let o = run_with(&[plus("issues.json", &[product(901, &[])])]).unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.starts_with(
            "design product #901\n\nRule: k (Design: product is due: a ready design-product issue)\n\
             Load:\n- gh issue view 901 --comments\n- ops/tick/design-product.md\n- docs/PRODUCT.md\n- PLAN.md §1, §4\n- specs/journeys/\n"
        ),
        "{out}"
    );
    // It wins over a ready Worker issue (step 10), and step 10 never takes it.
    assert_eq!(
        pick(&[plus(
            "issues.json",
            &[product(901, &[]), ready(10, "M0", &[], "")]
        )]),
        "design product #901"
    );
    // Its dependencies must be closed, as in step 10: a `Depends on:` issue not in issues.json
    // is closed.
    assert_eq!(
        pick(&[plus(
            "issues.json",
            &[ready(901, "M5", &["design-product"], "Depends on: #5")]
        )]),
        "design product #901"
    );
    // Near misses: not ready, a skip label, an open dependency, the wrong label (an in-flight
    // issue is the slot rule's, below); and while the file
    // is missing only v1 is picked.
    for (issues, prs) in [
        (
            vec![full_issue(901, "p", &["design-product"], "", "null")],
            vec![],
        ),
        (vec![product(901, &["owner-todo"])], vec![]),
        (vec![product(901, &["blocked"])], vec![]),
        (vec![product(901, &["deferred"])], vec![]),
        (vec![ready(901, "M5", &["design"], "")], vec![]),
        (vec![ready(901, "M5", &["design-products"], "")], vec![]),
        (
            vec![
                ready(901, "M5", &["design-product"], "Depends on: #5"),
                issue(5, "dep", &[]),
            ],
            vec![],
        ),
    ] {
        let mut changes = vec![plus("issues.json", &issues)];
        if !prs.is_empty() {
            changes.push(plus("prs.json", &prs));
        }
        let got = pick(&changes);
        // A `design` and `ready` issue is step 6's since #275.
        assert!(
            got == "planner"
                || got == "worker ready #901"
                || got == "design-technical design-issue #901",
            "{issues:?}: {got}"
        );
        assert_ne!(got, "design product #901");
    }
    // While the file is missing, v1 reads only the design-product issues without `ready`
    // (v1's; a ready one is a gap issue for later, R4.2), and a ready one is never `#N`.
    assert_eq!(
        pick(&[missing.clone(), plus("issues.json", &[product(901, &[])])]),
        "design product v1"
    );
    let v1_issue = |n: u64, l: &[&str], body: &str| {
        let mut all = vec!["design-product"];
        all.extend_from_slice(l);
        full_issue(n, "v1", &all, body, "null")
    };
    let o = run_with(&[
        missing.clone(),
        plus(
            "issues.json",
            &[v1_issue(922, &[], ""), v1_issue(921, &[], "")],
        ),
    ])
    .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.starts_with(
            "design product v1 #921\n\nRule: k (Design: product is due: docs/PRODUCT.md is not on origin/main)\n\
             Load:\n- gh issue view 921 --comments\n- ops/tick/design-product.md\n- PLAN.md §1, §4\n- specs/journeys/\n"
        ),
        "{out}"
    );
    // While any v1 issue waits, nothing is picked (R3.1, R4.2: an escalated v1 issue waiting
    // on its design ADR), whatever other v1 or gap issues are open.
    assert_eq!(
        pick(&[
            missing.clone(),
            plus(
                "issues.json",
                &[
                    product(320, &[]),
                    v1_issue(330, &[], "Depends on: #5"),
                    issue(5, "design", &["design"]),
                ],
            ),
        ]),
        "planner"
    );
    // A waiting gap issue (`ready`, with a skip label or an open dependency) is not v1's, so it
    // never stops a workable v1 issue (#313: `waiting` over v1's issues only, not all of them).
    for gap in [
        product(320, &["owner-todo"]),
        product(320, &["blocked"]),
        product(320, &["deferred"]),
        ready(320, "M5", &["design-product"], "Depends on: #5"),
    ] {
        assert_eq!(
            pick(&[
                missing.clone(),
                plus(
                    "issues.json",
                    &[
                        gap.clone(),
                        v1_issue(330, &[], ""),
                        issue(5, "design", &["design"])
                    ],
                ),
            ]),
            "design product v1 #330",
            "{gap}"
        );
    }
    assert_eq!(
        pick(&[
            missing.clone(),
            plus(
                "issues.json",
                &[
                    v1_issue(921, &["owner-todo"], ""),
                    v1_issue(922, &[], "Depends on: #5"),
                    v1_issue(923, &[], ""),
                    issue(5, "design", &["design"]),
                ],
            ),
        ]),
        "planner"
    );
    for waiting in [
        v1_issue(921, &["owner-todo"], ""),
        v1_issue(921, &["blocked"], ""),
        v1_issue(921, &["deferred"], ""),
        v1_issue(921, &[], "Depends on: #5"),
    ] {
        let changes = vec![
            missing.clone(),
            plus(
                "issues.json",
                &[waiting.clone(), issue(5, "design", &["design"])],
            ),
        ];
        assert_eq!(pick(&changes), "planner", "{waiting}");
        let out = String::from_utf8(run_with(&changes).unwrap().stdout).unwrap();
        assert!(
            out.contains(
                "- Design: product due (docs/PRODUCT.md is not on origin/main) but an open design-product issue without ready has a skip label or an open dependency: not picked\n"
            ),
            "{out}"
        );
    }
    // Only the label counts: other issues don't stop the plain v1 pick.
    assert_eq!(
        pick(&[
            missing.clone(),
            plus(
                "issues.json",
                &[issue(921, "PRODUCT.md v1", &["design", "owner-todo"])]
            ),
        ]),
        "design product v1"
    );

    // One product PR at a time: an open agent PR linking an open design-product issue (any
    // labels, any checks) turns both terms off, with a note.
    let slot = |issue_labels: &[&str], pr_json: String| {
        vec![
            missing.clone(),
            plus("issues.json", &[issue(911, "PRODUCT.md v1", issue_labels)]),
            plus("prs.json", &[pr_json]),
        ]
    };
    let open_pr = |body: &str| pr(912, "OPEN", body, "t/911-product", &[], GREEN);
    let doing = slot(&["design-product", "owner-todo"], open_pr("Closes #911"));
    assert_eq!(pick(&doing), "planner");
    let out = String::from_utf8(run_with(&doing).unwrap().stdout).unwrap();
    assert!(
        out.contains(
            "- Design: product due (docs/PRODUCT.md is not on origin/main) but PR #912 is open for it: not picked\n"
        ),
        "{out}"
    );
    let busy = vec![
        plus(
            "issues.json",
            &[issue(911, "p", &["design-product"]), product(913, &[])],
        ),
        plus("prs.json", &[open_pr("Closes #911")]),
    ];
    assert_eq!(pick(&busy), "planner");
    // A ready design-product issue in the current milestone is not a Worker's (step 10), even
    // while the product terms are off.
    let busy_m0 = vec![
        plus(
            "issues.json",
            &[
                issue(911, "p", &["design-product"]),
                ready(913, "M0", &["design-product"], ""),
            ],
        ),
        plus("prs.json", &[open_pr("Closes #911")]),
    ];
    assert_eq!(pick(&busy_m0), "planner");
    let failing = pr(912, "OPEN", "Closes #911", "t/911-product", &[], "null");
    assert_eq!(
        pick(&slot(&["design-product"], failing)),
        "worker own-pr #912"
    );
    for (l, p) in [
        (vec!["design"], open_pr("Closes #911")),
        (vec!["design-product"], open_pr("Closes #914")),
        (vec!["design-product"], open_pr("See #911")),
        (
            vec!["design-product"],
            pr(912, "MERGED", "Closes #911", "t/911-product", &[], "[]"),
        ),
        (
            vec!["design-product"],
            pr(912, "CLOSED", "Closes #911", "t/911-product", &[], "[]"),
        ),
        (
            vec!["design-product"],
            raw_pr(912, "OPEN", "Closes #911", "t/911-product", &[], GREEN),
        ),
        (
            vec![],
            pr(
                912,
                "OPEN",
                "Closes #911",
                "t/911-product",
                &["design-product"],
                GREEN,
            ),
        ),
    ] {
        let want = if l.contains(&"design-product") {
            "design product v1 #911"
        } else {
            "design product v1"
        };
        assert_eq!(pick(&slot(&l, p.clone())), want, "{l:?} {p}");
    }
    // Steps 7 and the Planner come first; the product note still shows when they win.
    let planner_due = ("queue.md", None);
    assert_eq!(pick(&[missing.clone(), planner_due.clone()]), "planner due");
    let mut held = doing.clone();
    held.push(planner_due);
    let out = String::from_utf8(run_with(&held).unwrap().stdout).unwrap();
    assert!(out.starts_with("planner due\n"), "{out}");
    assert!(
        out.contains("but PR #912 is open for it: not picked"),
        "{out}"
    );
}

/// Step 6 (#275): a Design: technical session on an open agent PR labeled `needs-design`, then
/// on an open issue labeled `design` and `ready`.
#[test]
fn step6_needs_design_pr() {
    // PR 320 is a draft with no ai-review success (failing, as an escalated PR is on purpose);
    // it closes issue 321.
    let nd = |n: u64, state: &str, branch: &str, l: &[&str]| {
        pr(n, state, &format!("Closes #{}", n + 1), branch, l, "[]")
    };
    let issue321 = |l: &[&str]| plus("issues.json", &[issue(321, "x", l)]);
    let with = |prs: &[String], l: &[&str]| pick(&[plus("prs.json", prs), issue321(l)]);
    let picked = "design-technical needs-design #320";
    assert_eq!(
        with(&[nd(320, "OPEN", "t/321-a", &["needs-design"])], &[]),
        picked,
        "not step 3's own-pr"
    );
    // Lowest number first, whatever the list order.
    assert_eq!(
        with(
            &[
                nd(330, "OPEN", "t/331-a", &["needs-design"]),
                nd(320, "OPEN", "t/321-a", &["needs-design"])
            ],
            &[]
        ),
        picked
    );
    // A failing PR without the label is step 3's, which comes first.
    assert_eq!(
        with(
            &[
                nd(320, "OPEN", "t/321-a", &["needs-design"]),
                nd(330, "OPEN", "t/331-a", &[])
            ],
            &[]
        ),
        "worker own-pr #330"
    );
    // Near misses that a failing PR without the label would hit: step 3 picks them.
    for label in ["needs-designx", "design", "Needs-design"] {
        assert_eq!(
            with(&[nd(320, "OPEN", "t/321-a", &[label])], &[]),
            "worker own-pr #320",
            "{label}"
        );
    }
    // Near misses: not picked by step 6 (nor by step 3).
    for s in ["owner-todo", "blocked", "deferred"] {
        assert_eq!(
            with(&[nd(320, "OPEN", "t/321-a", &["needs-design", s])], &[]),
            "planner",
            "{s} on the PR"
        );
        assert_eq!(
            with(&[nd(320, "OPEN", "t/321-a", &["needs-design"])], &[s]),
            "planner",
            "{s} on its issue"
        );
    }
    for state in ["MERGED", "CLOSED"] {
        assert_eq!(
            with(&[nd(320, state, "t/321-a", &["needs-design"])], &[]),
            "planner",
            "{state}"
        );
    }
    assert_eq!(
        with(&[nd(320, "OPEN", "owner/x", &["needs-design"])], &[]),
        "planner",
        "the owner's own change"
    );
    assert_eq!(
        pick(&[
            plus(
                "prs.json",
                &[raw_pr(
                    320,
                    "OPEN",
                    "Closes #321",
                    "t/321-a",
                    &["needs-design"],
                    "[]"
                )]
            ),
            issue321(&[]),
        ]),
        "planner",
        "an untagged PR is the owner's"
    );
    assert_eq!(
        pick(&[
            plus("prs.json", &[nd(320, "OPEN", "t/321-a", &["needs-design"])]),
            issue321(&[]),
            holds(&[(320, &[cmd("jacobdam", "/hold", "2026-11-24T01:00:00Z")])]),
        ]),
        "planner",
        "held"
    );
    // Without a Closes link: picked, and the brief has no issue lines.
    let o = run_with(&[plus(
        "prs.json",
        &[pr(
            320,
            "OPEN",
            "Refs #321",
            "t/321-a",
            &["needs-design"],
            "[]",
        )],
    )])
    .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.starts_with(&format!("{picked}\n")), "{out}");
    assert!(!out.contains("#321"), "{out}");
    // The brief.
    let o = run_with(&[
        plus("prs.json", &[nd(320, "OPEN", "t/321-a", &["needs-design"])]),
        issue321(&[]),
    ])
    .unwrap();
    assert_eq!(o.status.code(), Some(0));
    let out = String::from_utf8(o.stdout).unwrap();
    let brief = "design-technical needs-design #320\n\n\
        Rule: step 6 (a PR escalated to design, ops/tick/review.md step 6: one design output, ops/tick/design-technical.md)\n\
        Load:\n- gh pr view 320 --comments\n- gh issue view 321 --comments\n\
        - gh pr list --state all --search '\"Closes #321\" in:body'\n\
        - ops/tick/design-technical.md\n- specs/tooling/design-technical.md\n\
        - docs/PRINCIPLES.md\n- ops/PRINCIPLES.md\n\
        - ops/adr/_TEMPLATE-design.md\n- ops/adr/0010-review-rounds-converge.md\n\
        - ops/adr/0011-session-types-and-scheduler.md §5\nNotes:\n";
    assert!(out.starts_with(brief), "{out}");
    // ADR 0029 clause 4: the principles of the issue's area kind; both when it has no listed
    // `area:` label (above) or more than one.
    for (labels, principles) in KIND_CASES {
        let o = run_with(&[
            plus("prs.json", &[nd(320, "OPEN", "t/321-a", &["needs-design"])]),
            issue321(labels),
        ])
        .unwrap();
        let out = String::from_utf8(o.stdout).unwrap();
        assert!(
            out.contains(&design_principles(principles)),
            "{labels:?}: {out}"
        );
    }
}

#[test]
fn step6_needs_design_pr_holds_its_owner_instruction() {
    // Step 1 counts an owner issue closed by, or an owner comment named in, a needs-design PR
    // as in flight (the design session is doing it), as it does for a held PR.
    let url = format!("{ISSUES}40#issuecomment-123");
    let nd =
        |body: &str, l: &[&str]| plus("prs.json", &[pr(320, "OPEN", body, "t/250-a", l, "[]")]);
    let issue = feed_plus(&[feed_issue(250)]);
    let comment = feed_plus(&[feed_comment("comment", &url, FLOOR)]);
    assert_eq!(
        pick(&[issue.clone(), nd("Closes #250", &["needs-design"])]),
        "design-technical needs-design #320"
    );
    assert_eq!(
        pick(&[
            comment.clone(),
            nd(&format!("Owner instruction: {url}"), &["needs-design"])
        ]),
        "design-technical needs-design #320"
    );
    // Near misses: without the label the failing PR doesn't hold them.
    assert_eq!(
        pick(&[issue, nd("Closes #250", &[])]),
        format!("owner-feed {ISSUES}250")
    );
    assert_eq!(
        pick(&[comment, nd(&format!("Owner instruction: {url}"), &[])]),
        format!("owner-feed {url}")
    );
}

#[test]
fn step6_ready_design_issue() {
    let d = |n: u64, l: &[&str], m: &str| {
        full_issue(n, "d", l, "", &format!(r#"{{"title":{m:?},"number":5}}"#))
    };
    let one = |l: &[&str]| pick(&[plus("issues.json", &[d(650, l, "M5")])]);
    let picked = "design-technical design-issue #650";
    // Any milestone, and a claimed one (a design session that died) too.
    assert_eq!(one(&["design", "ready"]), picked);
    assert_eq!(one(&["ready", "design", "in-progress"]), picked);
    assert_eq!(
        pick(&[plus(
            "issues.json",
            &[full_issue(650, "d", &["design", "ready"], "", "null")]
        )]),
        picked,
        "no milestone"
    );
    // Lowest number first.
    assert_eq!(
        pick(&[plus(
            "issues.json",
            &[
                d(660, &["design", "ready"], "M0"),
                d(650, &["design", "ready"], "M5")
            ]
        )]),
        picked
    );
    // Near misses.
    assert_eq!(one(&["design"]), "planner", "not ready");
    assert_eq!(one(&["ready"]), "planner", "not design (and not M0)");
    assert_eq!(
        one(&["design-pending", "ready"]),
        "planner",
        "another label"
    );
    for s in ["owner-todo", "blocked", "deferred"] {
        assert_eq!(one(&["design", "ready", s]), "planner", "{s}");
    }
    // In flight: an open agent PR links it, whatever its checks; a merged one doesn't.
    let linked = |state: &str, rollup: &str| {
        pick(&[
            plus("issues.json", &[d(650, &["design", "ready"], "M5")]),
            plus(
                "prs.json",
                &[pr(
                    651,
                    state,
                    "Closes #650",
                    "t/650-a",
                    &["design"],
                    rollup,
                )],
            ),
        ])
    };
    assert_eq!(linked("OPEN", GREEN), "planner", "an open PR links it");
    assert_eq!(linked("MERGED", "[]"), picked, "a merged PR");
    assert_eq!(linked("CLOSED", "[]"), picked, "a closed PR");
    // A needs-design PR comes first; the brief.
    let o = run_with(&[
        plus("issues.json", &[d(650, &["design", "ready"], "M5")]),
        plus(
            "prs.json",
            &[pr(
                670,
                "OPEN",
                "Closes #671",
                "t/671-a",
                &["needs-design"],
                "[]",
            )],
        ),
    ])
    .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(
        out.starts_with("design-technical needs-design #670\n"),
        "{out}"
    );
    let o = run_with(&[plus("issues.json", &[d(650, &["design", "ready"], "M5")])]).unwrap();
    assert_eq!(o.status.code(), Some(0));
    let out = String::from_utf8(o.stdout).unwrap();
    let brief = "design-technical design-issue #650\n\n\
        Rule: step 6 (a ready design issue: an ADR or principle, or one owner question, ops/tick/design-technical.md)\n\
        Load:\n- gh issue view 650 --comments\n\
        - ops/tick/design-technical.md\n- specs/tooling/design-technical.md\n\
        - docs/PRINCIPLES.md\n- ops/PRINCIPLES.md\n\
        - ops/adr/_TEMPLATE-design.md\n- ops/adr/0010-review-rounds-converge.md\n\
        - ops/adr/0011-session-types-and-scheduler.md §5\nNotes:\n";
    assert!(out.starts_with(brief), "{out}");
    for (labels, principles) in KIND_CASES {
        let mut l = vec!["design", "ready"];
        l.extend_from_slice(labels);
        let o = run_with(&[plus("issues.json", &[d(650, &l, "M5")])]).unwrap();
        let out = String::from_utf8(o.stdout).unwrap();
        assert!(
            out.contains(&design_principles(principles)),
            "{labels:?}: {out}"
        );
    }
}

/// A design issue's `area:` labels and the principles files its session loads (ADR 0029
/// clause 4).
const KIND_CASES: [(&[&str], &[&str]); 4] = [
    (&["area:engine"], &["docs/PRINCIPLES.md"]),
    (&["area:process"], &["ops/PRINCIPLES.md"]),
    (&["area:records"], &["ops/PRINCIPLES.md"]),
    (
        &["area:engine", "area:process"],
        &["docs/PRINCIPLES.md", "ops/PRINCIPLES.md"],
    ),
];

/// The `Load:` lines from the design spec to the template for these principles files.
fn design_principles(principles: &[&str]) -> String {
    let mid: String = principles.iter().map(|p| format!("- {p}\n")).collect();
    format!("- specs/tooling/design-technical.md\n{mid}- ops/adr/_TEMPLATE-design.md\n")
}

#[test]
fn step6_needs_design_pr_comes_after_steps_2_to_5() {
    // R1.1: a needs-design PR (320, closing 321) loses to each of steps 2 to 5, and wins over
    // step 7 once they are gone.
    let nd = plus(
        "prs.json",
        &[pr(
            320,
            "OPEN",
            "Closes #321",
            "t/321-a",
            &["needs-design"],
            "[]",
        )],
    );
    let wins = "design-technical needs-design #320";
    assert_eq!(pick(std::slice::from_ref(&nd)), wins);
    let cases: Vec<(&str, (&'static str, Option<String>))> = vec![
        (
            "worker main-red run 20",
            set(
                "runs.json",
                format!("[{}]", run_entry(20, "completed", "failure", "push")),
            ),
        ),
        (
            "worker scheduler-bug #400",
            plus("issues.json", &[issue(400, "next-session: x", &["bug"])]),
        ),
        (
            "worker crash-security #500",
            plus("issues.json", &[issue(500, "x", &["crash"])]),
        ),
        (
            "worker crash-security #510",
            plus("issues.json", &[issue(510, "x", &["security", "sev:high"])]),
        ),
        (
            "worker flaky #600",
            plus("issues.json", &[issue(600, "f", &["flaky"])]),
        ),
        (
            "worker leftover-worktree t/9-z",
            set(
                "worktrees.txt",
                "worktree /w/e\nHEAD f\nbranch refs/heads/t/9-z\n".to_owned(),
            ),
        ),
    ];
    for (want, change) in cases {
        assert_eq!(pick(&[nd.clone(), change]), want);
    }
    // Step 7 comes after it.
    let no_audit = set(
        "main-log.txt",
        [
            commit(103, RETRO_T, "Retro", &[("A", "docs/retros/0001.md")]),
            commit(101, ROOT_T, "Add plan", &[("A", "PLAN.md")]),
        ]
        .concat(),
    );
    assert_eq!(pick(std::slice::from_ref(&no_audit)), "audit due");
    assert_eq!(pick(&[nd, no_audit]), wins);
}

/// Work-record fixtures (ADR 0027 clauses 2 and 8): #801 is a product issue (`area:engine`) in
/// M0, #9 a product issue in no milestone, #810 a process issue (`area:process`) in `Ops`; the
/// merged agent PR #802 closes #801. So `worker ready #801` and `worker own-pr #802` are
/// milestone work, `worker ready #9` is product work outside the milestone, and
/// `worker ready #810` is Ops work.
fn mix_inputs() -> Vec<(&'static str, Option<String>)> {
    vec![
        plus(
            "prs.json",
            &[pr(802, "MERGED", "Closes #801", "t/801-m", &[], "[]")],
        ),
        set(
            "all-issues.json",
            meta_list(&[(801, Some("M0"), "area:engine")]),
        ),
    ]
}

/// `all-issues.json` with #9 (product, no milestone) and #810 (process, `Ops`) after `extra`.
fn meta_list(extra: &[(u64, Option<&str>, &str)]) -> String {
    let mut all: Vec<(u64, Option<&str>, &str)> = extra.to_vec();
    all.push((9, None, "area:engine"));
    all.push((810, Some("Ops"), "area:process"));
    let items: Vec<String> = all
        .iter()
        .map(|(n, m, l)| {
            let m = m.map_or("null".to_owned(), |m| format!(r#"{{"title":{m:?}}}"#));
            let l = if l.is_empty() {
                "[]".to_owned()
            } else {
                format!(r#"[{{"name":{l:?}}}]"#)
            };
            format!(r#"{{"number":{n},"milestone":{m},"labels":{l},"closedAt":null}}"#)
        })
        .collect();
    format!("[{}]", items.join(","))
}

/// Records, oldest first by path: a Planner record on `planner_day` (never a work record), then
/// `off` work records off the milestone (`worker ready #9`) and `milestone` Worker records on
/// #801, all on 2026-11-24. They are written newest first, so the scheduler must order them by
/// path.
fn mix_records(milestone: usize, off: usize, planner_day: &str) -> String {
    let mut lines = vec![(
        format!("ops/journal/{planner_day}/0000-p.md"),
        "- Session: planner".to_owned(),
    )];
    for i in 0..off {
        lines.push((
            format!("ops/journal/2026-11-24/01{i:02}-o.md"),
            "- Session: worker ready #9".to_owned(),
        ));
    }
    for i in 0..milestone {
        lines.push((
            format!("ops/journal/2026-11-24/02{i:02}-m.md"),
            "- Session: worker ready #801".to_owned(),
        ));
    }
    lines.reverse();
    lines.iter().map(|(p, l)| format!("{p}\t{l}\n")).collect()
}

/// `mix_inputs()` plus `changes` (later entries replace earlier ones of the same name).
fn mix_pick(changes: &[(&'static str, Option<String>)]) -> String {
    let mut all = mix_inputs();
    all.extend_from_slice(changes);
    pick(&all)
}

/// The whole output, or a description of the failure (so the caller's assertion shows it).
fn mix_brief(changes: &[(&'static str, Option<String>)]) -> String {
    let mut all = mix_inputs();
    all.extend_from_slice(changes);
    match run_with(&all) {
        Err(e) => format!("io error: {e}"),
        Ok(o) if o.status.code() != Some(0) => format!(
            "exit {:?}: {}",
            o.status.code(),
            String::from_utf8_lossy(&o.stderr)
        ),
        Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
    }
}

const BREACH_NOTE: &str =
    "- work mix: 13 of the last 20 work records on milestone work (65%; budget 70%)\n";

#[test]
fn work_mix_70_percent_of_the_last_20() {
    let recs = |m: usize, o: usize| set("records.txt", mix_records(m, o, "2026-11-20"));
    // 14 of 20 (70%) meets the budget; 13 of 20 (65%) is below it, and the Planner is due. With
    // a window of 20, 13 is the nearest count under 70% (69% can't occur).
    assert_eq!(mix_pick(&[recs(14, 6)]), "planner");
    assert_eq!(mix_pick(&[recs(13, 7)]), "planner due");
    assert_eq!(mix_pick(&[recs(20, 0)]), "planner");
    assert_eq!(mix_pick(&[recs(0, 20)]), "planner due");
    // Fewer than 20 work records: not measured, never a breach. The Planner record is none.
    assert_eq!(mix_pick(&[recs(0, 19)]), "planner");
    assert_eq!(mix_pick(&[recs(13, 6)]), "planner");
    // The briefs: the reading is a Planner pick's note, and the breach is a step 8 reason.
    let out = mix_brief(&[recs(13, 7)]);
    assert_eq!(
        out,
        format!(
            "planner due\n\nRule: j (the Planner is due: the work mix is below 70%: 13 of the last 20 work records on milestone work)\n\
             Load:\n- ops/tick/planner.md\n- ops/QUEUE.md\n- PLAN.md §8\n- ops/tick/design-technical.md step 5\n\
             Notes:\n- worktree on t/298-x: its PRs (#299) are merged or closed; remove it\n{BREACH_NOTE}"
        )
    );
    assert!(mix_brief(&[recs(14, 6)]).ends_with(
        "- work mix: 14 of the last 20 work records on milestone work (70%; budget 70%)\n"
    ));
    assert!(
        mix_brief(&[recs(13, 6)])
            .ends_with("- work mix: not measured (19 of the 20 work records it needs)\n")
    );
    // Every term together, in order.
    let out = mix_brief(&[
        set("records.txt", mix_records(13, 7, "2026-11-10")),
        ("queue.md", None),
    ]);
    assert!(
        out.starts_with(
            "planner due\n\nRule: j (the Planner is due: ops/QUEUE.md is missing on origin/main or unreadable; \
             no Session: planner record is dated in the last 7 UTC days; \
             the work mix is below 70%: 13 of the last 20 work records on milestone work)\n"
        ),
        "{out}"
    );
    // The reading is noted on Planner picks only.
    let ready = plus("issues.json", &[ready(700, "M0", &[], "")]);
    let out = mix_brief(&[recs(14, 6), ready]);
    assert!(out.starts_with("worker ready #700\n"), "{out}");
    assert!(!out.contains("work mix"), "{out}");
    // No current milestone: not measured (and no milestone term).
    let out = mix_brief(&[
        recs(13, 7),
        set("milestones.json", r#"[{"title":"Mx"}]"#.to_owned()),
    ]);
    assert!(
        out.starts_with("planner\n")
            && out.ends_with("- work mix: not measured (no current milestone)\n"),
        "{out}"
    );
    // Once a day: a Planner record dated today turns the term off (idle, no note).
    let out = mix_brief(&[set("records.txt", mix_records(13, 7, "2026-11-24"))]);
    assert!(
        out.starts_with("idle\n") && !out.contains("work mix"),
        "{out}"
    );
}

#[test]
fn work_mix_window_is_the_newest_20_by_path() {
    // The Planner record (2026-11-20), six older milestone records (2026-11-21), then 7 off and
    // 13 milestone records: the newest 20 hold 13 (below). The 26 work records together hold 19
    // (73%, not below); the oldest 20 would hold 12.
    let older: String = (0..6)
        .map(|i| format!("ops/journal/2026-11-21/03{i:02}-m.md\t- Session: worker ready #801\n"))
        .collect();
    let text = format!("{}{older}", mix_records(13, 7, "2026-11-20"));
    assert_eq!(mix_pick(&[set("records.txt", text.clone())]), "planner due");
    // Line order doesn't matter: the same records oldest first.
    let mut lines: Vec<&str> = text.lines().collect();
    lines.sort_unstable();
    let sorted: String = lines.iter().map(|l| format!("{l}\n")).collect();
    assert_eq!(mix_pick(&[set("records.txt", sorted)]), "planner due");
    // A record on two refs (the same path and line twice) counts once: 14 milestone records,
    // then 6 off ones, each twice: counted once, 14 of 20; without it the newest 20 lines would
    // be the last 10 records (4 milestone).
    let mut once: Vec<String> =
        vec!["ops/journal/2026-11-20/0000-p.md\t- Session: planner".to_owned()];
    once.extend(
        (0..14)
            .map(|i| format!("ops/journal/2026-11-24/00{i:02}-m.md\t- Session: worker ready #801")),
    );
    once.extend(
        (0..6).map(|i| format!("ops/journal/2026-11-24/01{i:02}-o.md\t- Session: worker ready #9")),
    );
    let text = |n: usize| -> String {
        once.iter()
            .flat_map(|l| std::iter::repeat_n(l, n))
            .map(|l| format!("{l}\n"))
            .collect()
    };
    assert_eq!(mix_pick(&[set("records.txt", text(1))]), "planner");
    assert_eq!(mix_pick(&[set("records.txt", text(2))]), "planner");
    // A different line in the same file is another record.
    let extra: String = (0..1)
        .map(|i| format!("ops/journal/2026-11-24/01{i:02}-o.md\t- Session: worker flaky #9\n"))
        .collect();
    assert_eq!(
        mix_pick(&[set("records.txt", format!("{}{extra}", text(1)))]),
        "planner due"
    );
}

#[test]
fn work_mix_counts_work_records_only() {
    // 14 milestone records, 6 off ones, then 5 newer ones of a kind that is no work record: the
    // window stays 14 of 20 (planner). Each kind names #9, so it wouldn't be milestone work.
    let base = || {
        let mut text = String::new();
        for i in 0..14 {
            text.push_str(&format!(
                "ops/journal/2026-11-24/00{i:02}-m.md\t- Session: worker ready #801\n"
            ));
        }
        text.push_str("ops/journal/2026-11-20/0000-p.md\t- Session: planner\n");
        for i in 0..6 {
            text.push_str(&format!(
                "ops/journal/2026-11-24/01{i:02}-o.md\t- Session: worker ready #9\n"
            ));
        }
        text
    };
    let with = |kind: &str| {
        let mut text = base();
        for i in 0..5 {
            text.push_str(&format!(
                "ops/journal/2026-11-24/02{i:02}-x.md\t- Session: {kind}\n"
            ));
        }
        mix_pick(&[set("records.txt", text)])
    };
    assert_eq!(mix_pick(&[set("records.txt", base())]), "planner");
    for kind in [
        "owner-feed",
        "design-technical needs-design #9",
        "design-technical design-issue #9",
        "design product v1 #9",
        "design owner-routed #9",
        "worker design-window #9",
        "worker main-red run 9",
        "worker leftover-worktree t/9-m",
        "none (the owner's interactive session; #9)",
        "audit due",
        "retro due",
        "Worker ready #9",
        "worker ready #9 x",
        "worker ready 9",
        "worker ready #9x",
        "workers ready #9",
        "worker",
        "fallback exit 1",
        // An unlabeled issue and a number no list has: left out.
        "worker ready #12345",
    ] {
        assert_eq!(with(kind), "planner", "{kind}");
    }
    // Near misses: work records off the milestone push 5 milestone records out (9 of 20),
    // owner instructions included (ADR 0027 clause 2, the owner's choice on #800).
    for kind in [
        "worker owner-routed #9",
        "worker owner-issue #9",
        "worker owner-comment https://github.com/jacobdam/jpdf3/issues/9#issuecomment-2",
        "worker owner-done https://github.com/jacobdam/jpdf3/issues/9",
        "worker crash-security #9",
        "worker scheduler-bug #9",
        "qc any #9",
        // Ops work counts in the window, never as milestone work.
        "worker ready #810",
    ] {
        assert_eq!(with(kind), "planner due", "{kind}");
    }
}

#[test]
fn work_mix_counts_milestone_work_only() {
    // 14 of 20 records name the same work; a change that makes it not milestone work drops the
    // count to 0 (planner due), or leaves it out of the window (6 records, not measured).
    let with = |work: &str, extra: &[(&'static str, Option<String>)]| {
        let text = mix_records(14, 6, "2026-11-20").replace("worker ready #801", work);
        let mut changes = vec![set("records.txt", text)];
        changes.extend_from_slice(extra);
        mix_pick(&changes)
    };
    let issues = |list: String| set("all-issues.json", list);
    // Counted as milestone work: the reading says 14 of 20. A record left out instead leaves 6
    // work records (not measured), which picks `planner` too, so the note is what tells them
    // apart (PR #814 R1.1, R1.2).
    let counted = |work: &str, extra: &[(&'static str, Option<String>)]| {
        let text = mix_records(14, 6, "2026-11-20").replace("worker ready #801", work);
        let mut changes = vec![set("records.txt", text)];
        changes.extend_from_slice(extra);
        let out = mix_brief(&changes);
        assert!(
            out.ends_with(
                "- work mix: 14 of the last 20 work records on milestone work (70%; budget 70%)\n"
            ),
            "{work}: {out}"
        );
    };
    assert_eq!(with("worker ready #801", &[]), "planner");
    counted("worker ready #801", &[]);
    // Every Worker step on an issue counts, and a QC session and an owner instruction on one.
    for w in [
        "worker crash-security #801",
        "worker flaky #801",
        "worker owner-routed #801",
        "worker owner-comment https://github.com/jacobdam/jpdf3/issues/801#issuecomment-1",
        "qc any #801",
    ] {
        counted(w, &[]);
    }
    // A PR counts as the issue its first `Closes` links, in any state, by `#N` or a PR URL.
    counted("worker own-pr #802", &[]);
    counted("worker owner-routed #802", &[]);
    counted(
        "worker owner-comment https://github.com/jacobdam/jpdf3/pull/802#discussion_r1",
        &[],
    );
    for state in ["OPEN", "CLOSED"] {
        let p = set(
            "prs.json",
            format!(
                "[{},{}]",
                base_of("prs.json")
                    .trim()
                    .trim_start_matches('[')
                    .trim_end_matches(']'),
                pr(802, state, "Closes #801", "t/801-m", &[], GREEN)
            ),
        );
        counted("worker own-pr #802", &[p]);
    }
    // Near misses on the issue: another milestone, no milestone, a process area: in the window
    // and not milestone work (planner due).
    for list in [
        meta_list(&[(801, Some("M1"), "area:engine")]),
        meta_list(&[(801, Some("m0"), "area:engine")]),
        meta_list(&[(801, None, "area:engine")]),
        meta_list(&[(801, Some("M0"), "area:process")]),
        meta_list(&[(801, Some("M0"), "area:records")]),
    ] {
        assert_eq!(
            with("worker ready #801", &[issues(list.clone())]),
            "planner due",
            "{list}"
        );
        assert_eq!(
            with("worker own-pr #802", &[issues(list.clone())]),
            "planner due",
            "{list}"
        );
    }
    // Left out of the window (6 work records, not measured): no `area:` label, an unknown one,
    // two of them, the issue not listed.
    let two = r#"[{"number":801,"milestone":{"title":"M0"},"labels":[{"name":"area:engine"},{"name":"area:process"}],"closedAt":null},{"number":9,"milestone":null,"labels":[{"name":"area:engine"}],"closedAt":null}]"#;
    for list in [
        meta_list(&[(801, Some("M0"), "")]),
        meta_list(&[(801, Some("M0"), "area:enginex")]),
        meta_list(&[(801, Some("M0"), "engine")]),
        two.to_owned(),
        meta_list(&[(8010, Some("M0"), "area:engine")]),
    ] {
        assert_eq!(
            with("worker ready #801", &[issues(list.clone())]),
            "planner",
            "{list}"
        );
        assert!(
            mix_brief(&[
                set("records.txt", mix_records(14, 6, "2026-11-20")),
                issues(list.clone())
            ])
            .ends_with("- work mix: not measured (6 of the 20 work records it needs)\n"),
            "{list}"
        );
    }
    // A closed issue counts by its labels (most records name one).
    let closed = r#"[{"number":801,"milestone":{"title":"M0"},"labels":[{"name":"area:engine"}],"closedAt":"2026-11-24T00:00:00Z"},{"number":9,"milestone":null,"labels":[{"name":"area:engine"}],"closedAt":null}]"#;
    counted("worker ready #801", &[issues(closed.to_owned())]);
    // A PR that links another issue, or none, or that is no agent PR: #802 then counts as the
    // issue it links, or is left out.
    let base_prs = base_of("prs.json");
    let base_inner = base_prs
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .to_owned();
    let only = |p: String| set("prs.json", format!("[{base_inner},{p}]"));
    let other = only(pr(802, "MERGED", "Closes #9", "t/9-m", &[], "[]"));
    assert_eq!(with("worker own-pr #802", &[other]), "planner due");
    let none = only(pr(802, "MERGED", "no link", "t/9-m", &[], "[]"));
    assert_eq!(with("worker own-pr #802", &[none]), "planner");
    // The current milestone moves: M1 work is milestone work once M0 is closed (the plan
    // follows, so step 8's milestone term stays off).
    let m1 = [
        set("milestones.json", r#"[{"title":"M1"}]"#.to_owned()),
        set("queue.md", "Milestone: M1\n".to_owned()),
    ];
    assert_eq!(with("worker ready #801", &m1), "planner due");
    let mut moved = m1.to_vec();
    moved.push(issues(meta_list(&[(801, Some("M1"), "area:engine")])));
    assert_eq!(with("worker ready #801", &moved), "planner");
}

/// Step 10's fixtures (ADR 0027): a Planner record dated today (step 8 off), then `o` Ops and
/// `p` product work records, newest last. `worker ready #810` is Ops work, `worker ready #801`
/// product work (`mix_inputs`).
fn split_records(p: usize, o: usize) -> (&'static str, Option<String>) {
    let mut text = "ops/journal/2026-11-24/0000-p.md\t- Session: planner\n".to_owned();
    for i in 0..o {
        text.push_str(&format!(
            "ops/journal/2026-11-24/01{i:02}-o.md\t- Session: worker ready #810\n"
        ));
    }
    for i in 0..p {
        text.push_str(&format!(
            "ops/journal/2026-11-24/02{i:02}-p.md\t- Session: worker ready #801\n"
        ));
    }
    set("records.txt", text)
}

/// A ready issue in milestone `Ops` with labels `l` (no `area:` label unless given).
fn ops_issue(n: u64, l: &[&str]) -> String {
    let mut all = vec!["ready", "area:process"];
    all.extend_from_slice(l);
    full_issue(n, "o", &all, "", r#"{"title":"Ops","number":12}"#)
}

#[test]
fn step10_capacity_split() {
    // #304 (`area:engine`, M0) is the product queue; #820 the Ops queue. (The base's ready
    // #301 is in flight: its PR #300 is open.)
    let both = plus(
        "issues.json",
        &[ready(304, "M0", &[], ""), ops_issue(820, &["ops-tier:1"])],
    );
    // 12 records with 2 Ops: Ops is due (2 × 4 < 12 × 1); with 3 it isn't (12 < 12 is false).
    assert_eq!(
        mix_pick(&[split_records(10, 2), both.clone()]),
        "worker ready #820"
    );
    assert_eq!(
        mix_pick(&[split_records(9, 3), both.clone()]),
        "worker ready #304"
    );
    // Only the newest 12 count: 3 older Ops records out of reach leave 2 in the window.
    let mut text = "ops/journal/2026-11-24/0000-p.md\t- Session: planner\n".to_owned();
    for i in 0..3 {
        text.push_str(&format!(
            "ops/journal/2026-11-23/01{i:02}-o.md\t- Session: worker ready #810\n"
        ));
    }
    for i in 0..10 {
        text.push_str(&format!(
            "ops/journal/2026-11-24/02{i:02}-p.md\t- Session: worker ready #801\n"
        ));
    }
    for i in 0..2 {
        text.push_str(&format!(
            "ops/journal/2026-11-24/03{i:02}-o.md\t- Session: worker ready #810\n"
        ));
    }
    assert_eq!(
        mix_pick(&[set("records.txt", text), both.clone()]),
        "worker ready #820"
    );
    // Fewer records: n = 3, o = 0 makes Ops due (0 < 3); n = 3, o = 1 doesn't (4 < 3 is false);
    // n = 0 doesn't (0 < 0 is false).
    assert_eq!(
        mix_pick(&[split_records(3, 0), both.clone()]),
        "worker ready #820"
    );
    assert_eq!(
        mix_pick(&[split_records(2, 1), both.clone()]),
        "worker ready #304"
    );
    assert_eq!(
        mix_pick(&[split_records(0, 0), both.clone()]),
        "worker ready #304"
    );
    // An owner instruction on a process issue fills the Ops share (the owner's choice, #800).
    let owner: String = (0..3)
        .map(|i| {
            format!("ops/journal/2026-11-24/04{i:02}-x.md\t- Session: worker owner-routed #810\n")
        })
        .collect();
    let (_, base9) = split_records(9, 0);
    assert_eq!(
        mix_pick(&[
            set(
                "records.txt",
                format!("{}{owner}", base9.unwrap_or_default())
            ),
            both.clone()
        ]),
        "worker ready #304"
    );
    // The brief: the rule names the reading, and the pick log gets the numbers.
    let out = mix_brief(&[split_records(10, 2), both.clone()]);
    assert!(
        out.starts_with(
            "worker ready #820\n\nRule: i (capacity split, ADR 0027: 2 of the newest 12 work records are Ops, against a share of 1 in 4, so Ops is due: no ops-sev:high issue is ready, so the lowest-numbered ops-tier:1 issue)\n\
             Load:\n- gh issue view 820 --comments\n- ops/adr/0027-product-and-ops-capacity-split.md\n"
        ),
        "{out}"
    );
    let out = mix_brief(&[split_records(9, 3), both.clone()]);
    assert!(
        out.starts_with(
            "worker ready #304\n\nRule: i (capacity split, ADR 0027: 3 of the newest 12 work records are Ops, against a share of 1 in 4, so the product queue: no exit-path issue is ready, so the lowest-numbered product issue)\n\
             Load:\n- gh issue view 304 --comments\n"
        ),
        "{out}"
    );
    // The share comes from `[capacity]`: 1 in 2 makes Ops due at 3 of 12 (6 < 12).
    let halves = AREAS.replace(
        "product = 3\nops = 1\nwindow = 12",
        "product = 1\nops = 1\nwindow = 12",
    );
    assert_eq!(
        mix_pick(&[split_records(9, 3), both.clone(), set("areas.toml", halves)]),
        "worker ready #820"
    );
    // And the window: 2 Ops records, then 4 product ones. With `window = 12` all 6 count (8 < 6
    // is false: product); with `window = 4` the Ops records fall out (0 < 4: Ops).
    let four = AREAS.replace("window = 12", "window = 4");
    assert_eq!(
        mix_pick(&[split_records(4, 2), both.clone()]),
        "worker ready #304"
    );
    assert_eq!(
        mix_pick(&[split_records(4, 2), both, set("areas.toml", four)]),
        "worker ready #820"
    );
}

#[test]
fn step10_falls_back_to_the_other_queue() {
    // Ops is due, but no Ops issue is ready: the product queue, and the rule says so.
    let product = plus("issues.json", &[ready(304, "M0", &[], "")]);
    let out = mix_brief(&[split_records(3, 0), product]);
    assert!(
        out.starts_with(
            "worker ready #304\n\nRule: i (capacity split, ADR 0027: 0 of the newest 3 work records are Ops, against a share of 1 in 4, so Ops is due, but the Ops queue is empty: no exit-path issue is ready, so the lowest-numbered product issue)\n"
        ),
        "{out}"
    );
    // The product queue is empty (the base's #301 in flight is removed): the Ops queue.
    let no_product = set(
        "issues.json",
        format!("[{}]", ops_issue(820, &["ops-tier:2"])),
    );
    let out = mix_brief(&[split_records(9, 3), no_product.clone()]);
    assert!(
        out.starts_with(
            "worker ready #820\n\nRule: i (capacity split, ADR 0027: 3 of the newest 12 work records are Ops, against a share of 1 in 4, so the product queue, but it is empty: no ops-sev:high or ops-tier:1 issue is ready, so the lowest-numbered ops-tier:2 issue)\n"
        ),
        "{out}"
    );
    // Both empty: step 11 (the Planner ran today, so idle).
    let none = set(
        "issues.json",
        format!("[{}]", ops_issue(820, &["ops-tier:3"])),
    );
    assert_eq!(mix_pick(&[split_records(9, 3), none]), "idle");
}

#[test]
fn step10_queue_orders() {
    // The product queue: an `exit-path` issue before a lower-numbered one without it.
    let product = plus(
        "issues.json",
        &[
            ready(305, "M0", &["exit-path"], ""),
            ready(304, "M0", &[], ""),
        ],
    );
    let out = mix_brief(&[split_records(9, 3), product]);
    assert!(
        out.starts_with("worker ready #305\n\nRule: i (capacity split, ADR 0027: 3 of the newest 12 work records are Ops, against a share of 1 in 4, so the product queue: the lowest-numbered exit-path issue)\n"),
        "{out}"
    );
    // The Ops queue: `ops-sev:high` before tier 1 before tier 2, whatever the numbers.
    let ops = |extra: &[String]| set("issues.json", format!("[{}]", extra.join(",")));
    let due = split_records(10, 2);
    assert_eq!(
        mix_pick(&[
            due.clone(),
            ops(&[
                ops_issue(821, &["ops-tier:2"]),
                ops_issue(822, &["ops-tier:1"]),
                ops_issue(823, &["ops-security", "ops-sev:high"]),
            ])
        ]),
        "worker ready #823"
    );
    assert_eq!(
        mix_pick(&[
            due.clone(),
            ops(&[
                ops_issue(821, &["ops-tier:2"]),
                ops_issue(822, &["ops-tier:1"])
            ])
        ]),
        "worker ready #822"
    );
    // Within a rank, the lowest number, whatever the list's order.
    assert_eq!(
        mix_pick(&[
            due.clone(),
            ops(&[
                ops_issue(828, &["ops-tier:1"]),
                ops_issue(827, &["ops-tier:1"])
            ])
        ]),
        "worker ready #827"
    );
    // Never step 10's: tier 3, `ops-sev:medium`, `ops-sev:low`, a tier with `ops-security`, two
    // tiers, no tier. (`ops-sev:critical` and `ops-security` with two `ops-sev:*` are rule d's,
    // `step4_ops_security_terms`.) With only these and no product issue, step 11 runs; and the
    // ones without exactly one `Ops` label are noted.
    for labels in [
        vec!["ops-tier:3"],
        vec!["ops-security", "ops-sev:medium"],
        vec!["ops-security", "ops-sev:low"],
        vec!["ops-tier:1", "ops-security", "ops-sev:high"],
        vec!["ops-tier:1", "ops-tier:2"],
        vec![],
    ] {
        let issue = ops_issue(824, &labels);
        assert_eq!(
            mix_pick(&[due.clone(), set("issues.json", format!("[{issue}]"))]),
            "idle",
            "{labels:?}"
        );
    }
    let out = mix_brief(&[
        due.clone(),
        set(
            "issues.json",
            format!("[{}]", ops_issue(824, &["ops-tier:1", "ops-tier:2"])),
        ),
    ]);
    assert!(
        out.contains("- ready but in neither step 10 queue (no single `area:` label, or not exactly one `Ops` label; ops/TICK.md §0): #824\n"),
        "{out}"
    );
    // The Ops queue is milestone `Ops`'s, whatever the area (ADR 0027 clause 4): a product-area
    // issue there with a tier is taken. An `Ops` label on an unlabelled M0 issue puts it in
    // neither queue, and it is noted.
    let ops_product = set(
        "issues.json",
        format!(
            "[{}]",
            full_issue(
                825,
                "o",
                &["ready", "area:engine", "ops-tier:1"],
                "",
                r#"{"title":"Ops"}"#
            )
        ),
    );
    assert_eq!(mix_pick(&[due.clone(), ops_product]), "worker ready #825");
    let stranded = set(
        "issues.json",
        format!(
            "[{}]",
            full_issue(826, "o", &["ready", "ops-tier:1"], "", r#"{"title":"M0"}"#)
        ),
    );
    let out = mix_brief(&[due, stranded]);
    assert!(out.starts_with("idle\n"), "{out}");
    assert!(out.contains("): #826\n"), "{out}");
}

#[test]
fn step10_override_comes_first() {
    // A ready process-area issue in the current milestone comes before both queues, whatever
    // the split says and whatever its number.
    let issues = plus(
        "issues.json",
        &[
            full_issue(900, "g", &["ready", "area:judge"], "", r#"{"title":"M0"}"#),
            ops_issue(820, &["ops-tier:1"]),
            ready(304, "M0", &[], ""),
        ],
    );
    let areas = AREAS.to_owned()
        + "\n[[area]]\nname = \"judge\"\nkind = \"process\"\npaths = [\".github/\"]\n";
    for recs in [split_records(10, 2), split_records(9, 3)] {
        let out = mix_brief(&[recs, issues.clone(), set("areas.toml", areas.clone())]);
        assert!(
            out.starts_with("worker ready #900\n\nRule: i (a ready process-area issue in the current milestone comes before the capacity split, ADR 0027 clause 5; "),
            "{out}"
        );
    }
    // The lowest-numbered of two override candidates.
    let two = plus(
        "issues.json",
        &[
            full_issue(902, "g", &["ready", "area:judge"], "", r#"{"title":"M0"}"#),
            full_issue(
                901,
                "g",
                &["ready", "area:process"],
                "",
                r#"{"title":"M0"}"#,
            ),
            ready(304, "M0", &[], ""),
        ],
    );
    assert!(
        mix_brief(&[split_records(9, 3), two, set("areas.toml", areas.clone())])
            .starts_with("worker ready #901\n")
    );
    // Near misses: not ready, skipped, an open dependency.
    for other in [
        full_issue(900, "g", &["area:judge"], "", r#"{"title":"M0"}"#),
        full_issue(
            900,
            "g",
            &["ready", "area:judge", "deferred"],
            "",
            r#"{"title":"M0"}"#,
        ),
        full_issue(
            900,
            "g",
            &["ready", "area:judge"],
            "Depends on: #150",
            r#"{"title":"M0"}"#,
        ),
    ] {
        let out = mix_brief(&[
            split_records(9, 3),
            plus("issues.json", &[other.clone(), ready(304, "M0", &[], "")]),
            set("areas.toml", areas.clone()),
        ]);
        assert!(out.starts_with("worker ready #304\n"), "{other}: {out}");
    }
}

#[test]
fn step4_ops_security_terms() {
    // ADR 0027 clause 7: rule d takes `ops-sev:critical` and ungraded ops issues, not
    // `ops-sev:high` (the Ops queue's) or lower.
    let d = |l: &[&str]| {
        let mut all = vec!["area:process"];
        all.extend_from_slice(l);
        mix_pick(&[plus(
            "issues.json",
            &[full_issue(830, "s", &all, "", r#"{"title":"Ops"}"#)],
        )])
    };
    for taken in [
        vec!["ops-security", "ops-sev:critical"],
        vec!["ops-security"],
        vec!["ops-security", "ops-sev:high", "ops-sev:low"],
        vec!["ops-sev:high"],
        vec!["ops-sev:critical"],
    ] {
        assert_eq!(d(&taken), "worker crash-security #830", "{taken:?}");
    }
    // The order: `ops-sev:critical` with `sev:critical`, before unlabelled `security` and the
    // ungraded ops issues, before `crash` and `sev:high`; lowest number within each.
    let order = |issues: &[String]| mix_pick(&[plus("issues.json", issues)]);
    let ops_crit = full_issue(
        840,
        "s",
        &["area:process", "ops-security", "ops-sev:critical"],
        "",
        "null",
    );
    let ungraded = full_issue(841, "s", &["area:process", "ops-security"], "", "null");
    let unlabelled = issue(831, "u", &["security"]);
    let crash = issue(832, "c", &["crash"]);
    let high = issue(833, "h", &["security", "sev:high"]);
    let crit = issue(834, "k", &["security", "sev:critical"]);
    assert_eq!(
        order(&[unlabelled.clone(), ops_crit.clone()]),
        "worker crash-security #840"
    );
    assert_eq!(
        order(&[crash.clone(), ops_crit.clone()]),
        "worker crash-security #840"
    );
    assert_eq!(order(&[crit, ops_crit]), "worker crash-security #834");
    assert_eq!(
        order(&[crash, ungraded.clone()]),
        "worker crash-security #841"
    );
    assert_eq!(
        order(&[high, ungraded.clone()]),
        "worker crash-security #841"
    );
    assert_eq!(order(&[unlabelled, ungraded]), "worker crash-security #831");
    for not in [
        vec!["ops-security", "ops-sev:high"],
        vec!["ops-security", "ops-sev:medium"],
        vec!["ops-security", "ops-sev:low"],
        vec!["ops-tier:1"],
        vec!["ops-security", "ops-sev:Critical"],
    ] {
        assert_ne!(d(&not), "worker crash-security #830", "{not:?}");
    }
}

#[test]
fn work_mix_inputs_malformed_exit_1() {
    for (name, text) in [
        ("all-issues.json", r#"[{"number":1}]"#),
        ("all-issues.json", r#"[{"milestone":null,"labels":[]}]"#),
        (
            "all-issues.json",
            r#"[{"number":1,"milestone":{"title":1},"labels":[]}]"#,
        ),
        (
            "all-issues.json",
            r#"[{"number":1,"milestone":"M0","labels":[]}]"#,
        ),
        // ADR 0027: every entry has its labels.
        (
            "all-issues.json",
            r#"[{"number":1,"milestone":null,"closedAt":null}]"#,
        ),
        (
            "all-issues.json",
            r#"[{"number":1,"milestone":null,"labels":{},"closedAt":null}]"#,
        ),
        ("areas.toml", ""),
        ("areas.toml", "[[area]]\nname = \"engine\"\n"),
        // issue-lint's rules: both process areas are required.
        (
            "areas.toml",
            "[capacity]\nproduct = 3\nops = 1\nwindow = 12\n[[area]]\nname = \"engine\"\nkind = \"product\"\npaths = [\"crates/\"]\n",
        ),
        // ADR 0027: the `[capacity]` table is required and checked.
        (
            "areas.toml",
            "[[area]]\nname = \"process\"\nkind = \"process\"\npaths = [\"ops/\"]\n[[area]]\nname = \"records\"\nkind = \"process\"\npaths = [\"ops/journal/\"]\n",
        ),
        (
            "areas.toml",
            "[capacity]\nproduct = 3\nops = 1\nwindow = 13\n[[area]]\nname = \"process\"\nkind = \"process\"\npaths = [\"ops/\"]\n[[area]]\nname = \"records\"\nkind = \"process\"\npaths = [\"ops/journal/\"]\n",
        ),
    ] {
        // Parsed whatever is picked: here an owner issue (step 1) comes first.
        for first in [None, Some(feed_plus(&[feed_issue(250)]))] {
            let mut changes = vec![set(name, text.to_owned())];
            changes.extend(first);
            let o = run_with(&changes).unwrap();
            assert_eq!(o.status.code(), Some(1), "{name}: {text}");
            assert!(o.stdout.is_empty(), "{name}: {text}");
        }
    }
}

// Step 3's third term (#314, ADR 0011 §7): an agent PR labeled `design` whose 24-hour window has
// passed. NOW is 2026-11-24T06:00:00Z, so the window has passed for a start at or before
// 2026-11-23T06:00:00Z (`AT_24H`) and not for one second later (`AFTER_24H`).
const AT_24H: &str = "2026-11-23T06:00:00Z";
const AFTER_24H: &str = "2026-11-23T06:00:01Z";
const EARLY: &str = "2026-11-21T00:00:00Z";

/// An `ai-review` success rollup whose status started at `at`.
fn reviewed(at: &str) -> String {
    format!(
        r#"[{{"__typename":"CheckRun","name":"policy","conclusion":"SUCCESS"}},{{"__typename":"StatusContext","context":"ai-review","state":"SUCCESS","startedAt":{at:?}}}]"#
    )
}

/// An open agent design PR `n` (closes #321) created at `created`, with the status rollup
/// `rollup` and the labels `design` plus `l`; not a draft, auto-merge off.
fn design_pr(n: u64, created: &str, rollup: &str, l: &[&str]) -> String {
    let mut all = vec!["design"];
    all.extend_from_slice(l);
    pr(n, "OPEN", "Closes #321", "t/321-adr", &all, rollup).replace(
        r#""createdAt":"2026-11-20T00:00:00Z""#,
        &format!(r#""createdAt":{created:?}"#),
    )
}

/// `design-ready.json` with one entry per (PR, ready times).
fn design_ready(entries: &[(u64, &[&str])]) -> (&'static str, Option<String>) {
    let e: Vec<String> = entries
        .iter()
        .map(|(n, times)| {
            let ev: Vec<String> = times
                .iter()
                .map(|t| format!(r#"{{"event":"ready_for_review","created_at":{t:?}}}"#))
                .collect();
            format!(
                r#"{{"number":{n},"events":[{}],"pushes":[]}}"#,
                ev.join(",")
            )
        })
        .collect();
    ("design-ready.json", Some(format!("[{}]", e.join(","))))
}

/// `design-ready.json` with PR 320 marked ready at `ready` and the `pushes` member `pushes`
/// (raw JSON, `None` for no member: its pushes are unknown, #631).
fn design_ready_pushed(ready: &str, pushes: Option<&str>) -> (&'static str, Option<String>) {
    let member = pushes.map_or_else(String::new, |p| format!(r#","pushes":{p}"#));
    (
        "design-ready.json",
        Some(format!(
            r#"[{{"number":320,"events":[{{"event":"ready_for_review","created_at":{ready:?}}}]{member}}}]"#
        )),
    )
}

/// One push of a `pushes` member: GitHub's time and whether it held record changes only.
fn push(at: &str, record: bool) -> String {
    format!(r#"{{"at":{at:?},"record":{record}}}"#)
}

/// The design PR (and the base PRs) in `prs.json`.
fn with_pr(p: &str) -> (&'static str, Option<String>) {
    plus("prs.json", &[p.to_owned()])
}

#[test]
fn step3_design_window() {
    let base_pr = design_pr(320, EARLY, &reviewed(EARLY), &[]);
    let ready_none = design_ready(&[(320, &[])]);
    // Its issue carries `owner-todo` while the window runs (ops/tick/design-technical.md step 5): that doesn't stop it.
    let issue_todo = plus(
        "issues.json",
        &[issue(321, "adr", &["design", "owner-todo"])],
    );
    let go = |p: &str,
              ready: (&'static str, Option<String>),
              more: &[(&'static str, Option<String>)]| {
        let mut c = vec![with_pr(p), ready, issue_todo.clone()];
        c.extend(more.iter().cloned());
        pick(&c)
    };
    assert_eq!(
        go(&base_pr, ready_none.clone(), &[]),
        "worker design-window #320"
    );
    // `blocked` or `deferred` on its issue stops it (R1.3); `owner-todo` alone doesn't (above).
    for l in ["blocked", "deferred"] {
        let parked = plus(
            "issues.json",
            &[issue(321, "adr", &["design", "owner-todo", l])],
        );
        assert_eq!(
            pick(&[with_pr(&base_pr), ready_none.clone(), parked]),
            "planner",
            "{l}"
        );
    }
    // An owner command's `createdAt` must be GitHub's form, and a PR is listed once (R1.1, R1.2).
    for bad in [
        holds(&[(320, &[cmd("jacobdam", "/release", "")])]),
        holds(&[(320, &[cmd("jacobdam", "/release", "2026-11-24 01:00:00")])]),
        holds(&[(320, &[]), (320, &[])]),
    ] {
        let o = run_with(&[
            with_pr(&base_pr),
            ready_none.clone(),
            issue_todo.clone(),
            bad.clone(),
        ])
        .unwrap();
        assert_eq!(o.status.code(), Some(1), "{bad:?}");
        assert!(
            String::from_utf8(o.stderr).unwrap().contains("holds.json"),
            "{bad:?}"
        );
    }
    let o = run_with(&[with_pr(&base_pr), ready_none.clone(), issue_todo.clone()]).unwrap();
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        "worker design-window #320\n\nRule: c (own design PR past its 24-hour window, ADR 0011 §7: enable auto-merge, remove owner-todo from its issue)\n\
         Load:\n- gh pr view 320 --comments\n- gh issue view 321 --comments\n- ops/tick/design-technical.md step 5\n- ops/tick/record.md\n\
         Notes:\n- worktree on t/298-x: its PRs (#299) are merged or closed; remove it\n"
    );
    // Without a `Closes` link the brief has no issue line.
    let unlinked = base_pr.replace("Closes #321", "ADR");
    let o = run_with(&[with_pr(&unlinked), ready_none.clone()]).unwrap();
    assert!(
        String::from_utf8(o.stdout).unwrap().contains(
            "Load:\n- gh pr view 320 --comments\n- ops/tick/design-technical.md step 5\n- ops/tick/record.md\n"
        )
    );

    // Each start time, the latest, at exactly 24 hours (picked) and one second less (not).
    for (at, want) in [
        (AT_24H, "worker design-window #320"),
        (AFTER_24H, "planner"),
    ] {
        // The PR marked ready: its newest `ready_for_review` event, in any list order.
        assert_eq!(
            go(&base_pr, design_ready(&[(320, &[at, EARLY])]), &[]),
            want,
            "ready {at}"
        );
        assert_eq!(
            go(&base_pr, design_ready(&[(320, &[EARLY, at])]), &[]),
            want,
            "ready {at}"
        );
        // Never marked ready: created ready, so `createdAt`.
        let created = design_pr(320, at, &reviewed(EARLY), &[]);
        assert_eq!(go(&created, ready_none.clone(), &[]), want, "created {at}");
        // The last `ai-review` success.
        let review = design_pr(320, EARLY, &reviewed(at), &[]);
        assert_eq!(go(&review, ready_none.clone(), &[]), want, "review {at}");
        // The owner's last `/release` (the newest owner command, a release).
        let released = holds(&[(
            320,
            &[
                cmd("jacobdam", "/hold", EARLY),
                cmd("jacobdam", "/release", at),
            ],
        )]);
        assert_eq!(
            go(&base_pr, ready_none.clone(), &[released]),
            want,
            "release {at}"
        );
        // `/RELEASE` is a release in any ASCII case (#630), so it restarts too.
        let upper = holds(&[(
            320,
            &[
                cmd("jacobdam", "/hold", EARLY),
                cmd("jacobdam", "/RELEASE", at),
            ],
        )]);
        assert_eq!(
            go(&base_pr, ready_none.clone(), &[upper]),
            want,
            "/RELEASE {at}"
        );
        // `/release-notes` is no command (#630): the PR stays on the earlier hold.
        let notes = holds(&[(
            320,
            &[
                cmd("jacobdam", "/hold", EARLY),
                cmd("jacobdam", "/release-notes", at),
            ],
        )]);
        assert_eq!(
            go(&base_pr, ready_none.clone(), &[notes]),
            "planner",
            "/release-notes {at}"
        );
    }
    // A ready event before `createdAt` can't be: the event wins when there is one (so a
    // later `createdAt` doesn't count).
    let late_created = design_pr(320, AFTER_24H, &reviewed(EARLY), &[]);
    assert_eq!(
        go(&late_created, design_ready(&[(320, &[EARLY])]), &[]),
        "worker design-window #320"
    );
    // Commands that aren't the owner's don't restart the window: another author, a tagged one,
    // text before `/release`.
    for c in [
        cmd("someone", "/release", AFTER_24H),
        cmd("jacobdam", &format!("/release {TAG}"), AFTER_24H),
        cmd("jacobdam", "ok /release", AFTER_24H),
    ] {
        assert_eq!(
            go(
                &base_pr,
                ready_none.clone(),
                &[holds(&[(320, std::slice::from_ref(&c))])]
            ),
            "worker design-window #320",
            "{c}"
        );
    }
    // A release on another PR doesn't count.
    assert_eq!(
        go(
            &base_pr,
            ready_none.clone(),
            &[holds(&[(321, &[cmd("jacobdam", "/release", AFTER_24H)])])]
        ),
        "worker design-window #320"
    );
    // Only `ai-review` successes count, and the newest of them (rollups list one status per
    // context today; two are read safely).
    let two = |second: &str| {
        format!(
            r#"[{{"__typename":"StatusContext","context":"ai-review","state":"SUCCESS","startedAt":{EARLY:?}}},{second}]"#
        )
    };
    for (second, want) in [
        (
            format!(
                r#"{{"__typename":"StatusContext","context":"ai-review","state":"SUCCESS","startedAt":{AFTER_24H:?}}}"#
            ),
            "planner",
        ),
        (
            format!(
                r#"{{"__typename":"StatusContext","context":"ai-review","state":"PENDING","startedAt":{AFTER_24H:?}}}"#
            ),
            "worker design-window #320",
        ),
        (
            format!(
                r#"{{"__typename":"StatusContext","context":"judge","state":"SUCCESS","startedAt":{AFTER_24H:?}}}"#
            ),
            "worker design-window #320",
        ),
    ] {
        let p = design_pr(320, EARLY, &two(&second), &[]);
        assert_eq!(go(&p, ready_none.clone(), &[]), want, "{second}");
    }
    // Events of other kinds are ignored.
    assert_eq!(
        go(
            &base_pr,
            (
                "design-ready.json",
                Some(format!(
                    r#"[{{"number":320,"events":[{{"event":"convert_to_draft","created_at":{AFTER_24H:?}}},{{"event":"committed"}}]}}]"#
                ))
            ),
            &[]
        ),
        "worker design-window #320"
    );

    // Near misses, each with the window passed.
    let not_picked = |p: &str, more: &[(&'static str, Option<String>)]| {
        let got = go(p, ready_none.clone(), more);
        assert_ne!(got, "worker design-window #320", "{p}");
        got
    };
    // A draft; auto-merge already on.
    assert_eq!(
        not_picked(
            &base_pr.replace(r#""isDraft":false"#, r#""isDraft":true"#),
            &[]
        ),
        "planner"
    );
    assert_eq!(
        not_picked(
            &base_pr.replace(
                r#""autoMergeRequest":null"#,
                r#""autoMergeRequest":{"enabledAt":"2026-11-23T00:00:00Z"}"#
            ),
            &[]
        ),
        "planner"
    );
    // Held: the newest owner command is a `/hold` (noted, as step 3 notes every held PR).
    let held = holds(&[(
        320,
        &[
            cmd("jacobdam", "/release", EARLY),
            cmd("jacobdam", "/hold", AT_24H),
        ],
    )]);
    assert_eq!(not_picked(&base_pr, std::slice::from_ref(&held)), "planner");
    let o = run_with(&[
        with_pr(&base_pr),
        ready_none.clone(),
        issue_todo.clone(),
        held,
    ])
    .unwrap();
    assert!(
        String::from_utf8(o.stdout)
            .unwrap()
            .contains("PR #320 is on the owner's /hold")
    );
    // Failing: no `ai-review` success, an `ai-review` failure, a failed check, a conflict. Not
    // the window's; its issue's `owner-todo` is the window's own, so the first term picks it
    // (#372: before, it skipped it too, and no step picked a design PR that conflicted in its
    // window, the #347/#359 deadlock).
    for rollup in [
        "[]".to_owned(),
        r#"[{"__typename":"StatusContext","context":"ai-review","state":"FAILURE","startedAt":"2026-11-21T00:00:00Z"}]"#.to_owned(),
        r#"[{"__typename":"CheckRun","name":"policy","conclusion":"FAILURE"},{"__typename":"StatusContext","context":"ai-review","state":"SUCCESS","startedAt":"2026-11-21T00:00:00Z"}]"#.to_owned(),
    ] {
        assert_eq!(not_picked(&design_pr(320, EARLY, &rollup, &[]), &[]), "worker own-pr #320", "{rollup}");
    }
    assert_eq!(
        not_picked(&set_mergeable(&base_pr, r#""CONFLICTING""#), &[]),
        "worker own-pr #320"
    );
    // Without `owner-todo` on its issue, a failing design PR is the first term's.
    assert_eq!(
        pick(&[
            with_pr(&design_pr(320, EARLY, "[]", &[])),
            ready_none.clone()
        ]),
        "worker own-pr #320"
    );
    // The label: missing, longer, another case, `needs-design` alone.
    for l in [&[][..], &["designx"], &["Design"], &["needs-design"]] {
        let p = pr(320, "OPEN", "Closes #321", "t/321-adr", l, &reviewed(EARLY));
        assert_eq!(not_picked(&p, &[]), "planner", "{l:?}");
    }
    // A skip label on the PR itself.
    for l in ["owner-todo", "blocked", "deferred"] {
        assert_eq!(
            not_picked(&design_pr(320, EARLY, &reviewed(EARLY), &[l]), &[]),
            "planner",
            "{l}"
        );
    }
    // Untagged (the owner's), merged, closed, an `owner/` branch.
    let untagged = base_pr.replacen(&format!("{TAG} "), "", 1);
    assert!(!untagged.contains(TAG));
    assert_eq!(not_picked(&untagged, &[]), "planner");
    for state in ["MERGED", "CLOSED"] {
        let p = base_pr.replace(r#""state":"OPEN""#, &format!(r#""state":{state:?}"#));
        assert_eq!(
            not_picked(&set_mergeable(&p, r#""UNKNOWN""#), &[]),
            "planner",
            "{state}"
        );
    }
    assert_eq!(
        not_picked(&base_pr.replace("t/321-adr", "owner/adr"), &[]),
        "planner"
    );
    // No `design-ready.json` entry for it: its ready time is unknown, so never picked.
    assert_eq!(
        pick(&[with_pr(&base_pr), design_ready(&[]), issue_todo.clone()]),
        "planner"
    );
    assert_eq!(
        pick(&[
            with_pr(&base_pr),
            design_ready(&[(322, &[])]),
            issue_todo.clone()
        ]),
        "planner"
    );

    // Lowest number first, whatever the list order; a waiting lower PR doesn't hide a higher one.
    let other = design_pr(318, EARLY, &reviewed(EARLY), &[]);
    let both = plus("prs.json", &[base_pr.clone(), other.clone()]);
    let ready_both = design_ready(&[(320, &[]), (318, &[])]);
    assert_eq!(
        pick(&[both.clone(), ready_both.clone(), issue_todo.clone()]),
        "worker design-window #318"
    );
    let waiting = design_pr(318, EARLY, &reviewed(AFTER_24H), &[]);
    assert_eq!(
        pick(&[
            plus("prs.json", &[waiting, base_pr.clone()]),
            ready_both,
            issue_todo.clone()
        ]),
        "worker design-window #320"
    );

    // Step 3's order: a failing PR and the scheduler's bug issue come first; main red (step 2)
    // outranks it; it outranks a crash (step 4).
    let failing = pr(341, "OPEN", "", "t/1-a", &[], "[]");
    assert_eq!(
        pick(&[
            plus("prs.json", &[base_pr.clone(), failing]),
            ready_none.clone(),
            issue_todo.clone()
        ]),
        "worker own-pr #341"
    );
    let with_issues = |extra: &str| {
        plus(
            "issues.json",
            &[
                issue(321, "adr", &["design", "owner-todo"]),
                extra.to_owned(),
            ],
        )
    };
    assert_eq!(
        pick(&[
            with_pr(&base_pr),
            ready_none.clone(),
            with_issues(&issue(400, "next-session: x", &["bug"]))
        ]),
        "worker scheduler-bug #400"
    );
    assert_eq!(
        pick(&[
            with_pr(&base_pr),
            ready_none.clone(),
            with_issues(&issue(500, "x", &["crash"]))
        ]),
        "worker design-window #320"
    );
    assert_eq!(
        pick(&[
            with_pr(&base_pr),
            ready_none.clone(),
            issue_todo.clone(),
            set(
                "runs.json",
                format!("[{}]", run_entry(20, "completed", "failure", "push"))
            )
        ]),
        "worker main-red run 20"
    );
}

#[test]
fn step3_design_window_malformed_inputs_exit_1() {
    let base_pr = design_pr(320, EARLY, &reviewed(EARLY), &[]);
    let ready_none = design_ready(&[(320, &[])]);
    let exit1 = |changes: &[(&'static str, Option<String>)], what: &str| {
        let o = run_with(changes).unwrap();
        assert_eq!(o.status.code(), Some(1), "{what}");
        assert!(o.stdout.is_empty(), "{what}");
    };
    // design-ready.json: not an array, no `events`, a ready event without or with a malformed
    // `created_at`, a PR listed twice, a number that isn't one.
    for text in [
        "{}".to_owned(),
        r#"[{"number":320}]"#.to_owned(),
        r#"[{"number":320,"events":[{"event":"ready_for_review"}]}]"#.to_owned(),
        r#"[{"number":320,"events":[{"event":"ready_for_review","created_at":"2026-11-23 06:00:00"}]}]"#.to_owned(),
        r#"[{"number":320,"events":[{"created_at":"2026-11-23T06:00:00Z"}]}]"#.to_owned(),
        r#"[{"number":320,"events":[]},{"number":320,"events":[]}]"#.to_owned(),
        r#"[{"number":"320","events":[]}]"#.to_owned(),
        // #631: `pushes` not an array, an entry without `at` or `record`, a malformed `at`, a
        // `record` that isn't a boolean.
        r#"[{"number":320,"events":[],"pushes":{}}]"#.to_owned(),
        r#"[{"number":320,"events":[],"pushes":[{"record":true}]}]"#.to_owned(),
        r#"[{"number":320,"events":[],"pushes":[{"at":"2026-11-23T06:00:00Z"}]}]"#.to_owned(),
        r#"[{"number":320,"events":[],"pushes":[{"at":"2026-11-23 06:00:00","record":true}]}]"#.to_owned(),
        r#"[{"number":320,"events":[],"pushes":[{"at":"2026-11-23T06:00:00Z","record":"true"}]}]"#.to_owned(),
    ] {
        exit1(&[with_pr(&base_pr), set("design-ready.json", text.clone())], &text);
        // Parsed in full whatever is picked, also with no design PR open.
        exit1(&[set("design-ready.json", text.clone())], &text);
    }
    // prs.json, on any PR (here the base's): `isDraft` not a boolean, `autoMergeRequest` not
    // null or an object, `createdAt` missing or not GitHub's form.
    let open = pr(300, "OPEN", "Closes #301", "t/301-y", &[], GREEN);
    for bad in [
        open.replace(r#""isDraft":false"#, r#""isDraft":"false""#),
        open.replace(r#""isDraft":false,"#, ""),
        open.replace(r#""autoMergeRequest":null"#, r#""autoMergeRequest":true"#),
        open.replace(r#""autoMergeRequest":null,"#, ""),
        open.replace(r#""createdAt":"2026-11-20T00:00:00Z","#, ""),
        open.replace("2026-11-20T00:00:00Z", "2026-11-20"),
    ] {
        exit1(&[set("prs.json", format!("[{bad}]"))], &bad);
    }
    // An open design PR's `ai-review` success needs a `startedAt` in GitHub's form.
    for rollup in [
        r#"[{"__typename":"StatusContext","context":"ai-review","state":"SUCCESS"}]"#,
        r#"[{"__typename":"StatusContext","context":"ai-review","state":"SUCCESS","startedAt":"yesterday"}]"#,
    ] {
        exit1(
            &[
                with_pr(&design_pr(320, EARLY, rollup, &[])),
                ready_none.clone(),
            ],
            rollup,
        );
        // Not on a PR without the label (it isn't read there).
        let plain = pr(320, "OPEN", "Closes #321", "t/321-adr", &[], rollup);
        assert_eq!(pick(&[with_pr(&plain)]), "planner", "{rollup}");
    }
}

// #373: an `ai-review` success counts from the triage comment its `targetUrl` names, when that
// is a triage comment on the same PR, so a success re-posted on a record-only update (ops/tick/review.md
// "after the last check") keeps the window's start.
const TRIAGE_URL: &str = "https://github.com/jacobdam/jpdf3/pull/320#issuecomment-9";

/// An `ai-review` success rollup whose status started at `at` and links `target` (raw JSON).
fn reviewed_to(at: &str, target: &str) -> String {
    format!(
        r#"[{{"__typename":"StatusContext","context":"ai-review","state":"SUCCESS","startedAt":{at:?},"targetUrl":{target}}}]"#
    )
}

/// A comment with a `url`.
fn comment(login: &str, body: &str, at: &str, url: &str) -> String {
    let body = json_str(body);
    format!(r#"{{"author":{{"login":{login:?}}},"body":{body},"createdAt":{at:?},"url":{url:?}}}"#)
}

fn triage(at: &str) -> String {
    comment(
        "jacobdam",
        &format!("{TAG} **AI review triage, round 4**\n\nR4.1: fixed"),
        at,
        TRIAGE_URL,
    )
}

#[test]
fn step3_design_window_starts_at_the_linked_triage() {
    let ready_none = design_ready(&[(320, &[])]);
    let issue_todo = plus(
        "issues.json",
        &[issue(321, "adr", &["design", "owner-todo"])],
    );
    let go = |rollup: &str, comments: &[String], more: &[(&'static str, Option<String>)]| {
        let mut c = vec![
            with_pr(&design_pr(320, EARLY, rollup, &[])),
            ready_none.clone(),
            issue_todo.clone(),
            holds(&[(320, comments)]),
        ];
        c.extend(more.iter().cloned());
        pick(&c)
    };
    let linked = format!("{TRIAGE_URL:?}");
    // Re-posted after the window passed (status AFTER_24H): the linked triage's time counts.
    for (at, want) in [
        (AT_24H, "worker design-window #320"),
        (AFTER_24H, "planner"),
    ] {
        assert_eq!(
            go(&reviewed_to(AFTER_24H, &linked), &[triage(at)], &[]),
            want,
            "triage {at}"
        );
        // The comment replaces the status time, also when it is the later one (the safe side).
        assert_eq!(
            go(&reviewed_to(EARLY, &linked), &[triage(at)], &[]),
            want,
            "triage {at}, status early"
        );
    }
    // Two triage comments (an earlier round and a later one): the linked one counts. A new
    // round after a non-record push links the new triage, so the window restarts; a record-only
    // re-post links the old one, so it keeps the start (R1.1).
    let old_url = "https://github.com/jacobdam/jpdf3/pull/320#issuecomment-5";
    let old = |at: &str| {
        comment(
            "jacobdam",
            &format!("{TAG} **AI review triage, round 1**\n\nR1.1: fixed"),
            at,
            old_url,
        )
    };
    for order in [false, true] {
        let pair = |old_at: &str, new_at: &str| {
            if order {
                vec![triage(new_at), old(old_at)]
            } else {
                vec![old(old_at), triage(new_at)]
            }
        };
        // Non-record push: the new triage (AFTER_24H) is linked → not picked.
        assert_eq!(
            go(
                &reviewed_to(AFTER_24H, &linked),
                &pair(EARLY, AFTER_24H),
                &[]
            ),
            "planner",
            "new linked, order {order}"
        );
        // Record-only re-post linking the old triage (EARLY) → picked.
        assert_eq!(
            go(
                &reviewed_to(AFTER_24H, &format!("{old_url:?}")),
                &pair(EARLY, AFTER_24H),
                &[]
            ),
            "worker design-window #320",
            "old linked, order {order}"
        );
        // And the latest triage linked at exactly 24 hours, with an older one listed: picked.
        assert_eq!(
            go(&reviewed_to(AFTER_24H, &linked), &pair(EARLY, AT_24H), &[]),
            "worker design-window #320",
            "new linked at 24h, order {order}"
        );
    }
    // A `/release` after the triage still restarts the window.
    for (at, want) in [
        (AT_24H, "worker design-window #320"),
        (AFTER_24H, "planner"),
    ] {
        assert_eq!(
            go(
                &reviewed_to(AFTER_24H, &linked),
                &[triage(EARLY), cmd("jacobdam", "/release", at)],
                &[]
            ),
            want,
            "release {at}"
        );
    }
    // Near misses: the status time counts (AFTER_24H, so not picked).
    let other_url = "https://github.com/jacobdam/jpdf3/pull/320#issuecomment-10";
    for (rollup, comments, why) in [
        (reviewed_to(AFTER_24H, &linked), vec![], "no comment"),
        (
            reviewed_to(AFTER_24H, "null"),
            vec![triage(EARLY)],
            "null targetUrl",
        ),
        (reviewed(AFTER_24H), vec![triage(EARLY)], "no targetUrl"),
        (
            reviewed_to(AFTER_24H, &format!("{other_url:?}")),
            vec![triage(EARLY)],
            "another comment",
        ),
        (
            reviewed_to(AFTER_24H, &linked),
            vec![triage(EARLY).replace(r#""login":"jacobdam""#, r#""login":"someone""#)],
            "another author",
        ),
        (
            reviewed_to(AFTER_24H, &linked),
            vec![comment(
                "jacobdam",
                &format!("{TAG} **AI review, round 4** of abc1234"),
                EARLY,
                TRIAGE_URL,
            )],
            "a review, not a triage",
        ),
        (
            reviewed_to(AFTER_24H, &linked),
            vec![comment(
                "jacobdam",
                "**AI review triage, round 4**",
                EARLY,
                TRIAGE_URL,
            )],
            "untagged",
        ),
        (
            reviewed_to(AFTER_24H, &linked),
            vec![comment(
                "jacobdam",
                &format!(" {TAG} **AI review triage, round 4**"),
                EARLY,
                TRIAGE_URL,
            )],
            "not at the start",
        ),
    ] {
        assert_eq!(go(&rollup, &comments, &[]), "planner", "{why}");
    }
    // The triage on another PR (its URL names this PR's comment, but it is listed under 321).
    assert_eq!(
        pick(&[
            with_pr(&design_pr(
                320,
                EARLY,
                &reviewed_to(AFTER_24H, &linked),
                &[]
            )),
            ready_none.clone(),
            issue_todo.clone(),
            holds(&[(320, &[]), (321, &[triage(EARLY)])]),
        ]),
        "planner"
    );
    // Malformed: a triage comment without a `url` or with a bad `createdAt`; a `targetUrl`
    // that isn't a string or null. Other comments need no `url` (`cmd` has none).
    for (rollup, comments, why) in [
        (
            reviewed(EARLY),
            vec![triage(EARLY).replace(&format!(r#","url":{TRIAGE_URL:?}"#), "")],
            "no url",
        ),
        (
            reviewed(EARLY),
            vec![triage(EARLY).replace(EARLY, "2026-11-21 00:00:00")],
            "bad createdAt",
        ),
        (reviewed_to(EARLY, "9"), vec![], "numeric targetUrl"),
    ] {
        let o = run_with(&[
            with_pr(&design_pr(320, EARLY, &rollup, &[])),
            ready_none.clone(),
            holds(&[(320, &comments)]),
        ])
        .unwrap();
        assert_eq!(o.status.code(), Some(1), "{why}");
        assert!(o.stdout.is_empty(), "{why}");
    }
}

// #372: a design PR that fails in its window (a conflict, a missing review) is the first term's,
// though its issue carries `owner-todo`: that label is the window's own (ops/tick/design-technical.md step 5).
#[test]
fn step3_design_pr_failing_in_its_window() {
    let ready_none = design_ready(&[(320, &[])]);
    // PR #320 first, then base()'s PRs, so each fixture is also rerun with it as a route
    // (ADR 0020 Verification, *routed PRs*, #686 R1.1).
    let first = |p: &str| {
        set(
            "prs.json",
            format!(
                "[{p},{},{}]",
                pr(300, "OPEN", "Closes #301", "t/301-y", &[], GREEN),
                pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]")
            ),
        )
    };
    let on = |p: &str, issue_labels: &[&str]| {
        same_as_step3(
            &[
                first(p),
                ready_none.clone(),
                plus("issues.json", &[issue(321, "adr", issue_labels)]),
            ],
            320,
        )
    };
    let conflicting = set_mergeable(
        &design_pr(320, EARLY, &reviewed(EARLY), &[]),
        r#""CONFLICTING""#,
    );
    let unreviewed = design_pr(320, EARLY, "[]", &[]);
    for p in [&conflicting, &unreviewed] {
        assert_eq!(
            on(p, &["design", "owner-todo"]),
            "worker own-pr #320",
            "{p}"
        );
        // `blocked` or `deferred` on the issue still stops it (parked work).
        for l in ["blocked", "deferred"] {
            assert_eq!(on(p, &["design", "owner-todo", l]), "planner", "{l} {p}");
            assert_eq!(on(p, &["design", l]), "planner", "{l} alone {p}");
        }
        // A draft (a design question, ops/tick/design-technical.md output 4, or an escalation): `owner-todo` is the
        // owner's turn there, so it stops it.
        let draft = p.replace(r#""isDraft":false"#, r#""isDraft":true"#);
        assert_eq!(
            on(&draft, &["design", "owner-todo"]),
            "planner",
            "draft {p}"
        );
        assert_eq!(
            on(&draft, &["design"]),
            "worker own-pr #320",
            "draft, no todo {p}"
        );
        // Without the `design` label (a v1 PRODUCT.md PR waiting for approval, a parked PR).
        for l in [&[][..], &["designx"], &["Design"]] {
            let plain = p.replace(
                r#""labels":[{"name":"design"}]"#,
                &format!(
                    "\"labels\":[{}]",
                    l.iter()
                        .map(|n| format!(r#"{{"name":{n:?}}}"#))
                        .collect::<Vec<_>>()
                        .join(",")
                ),
            );
            assert_ne!(&plain, p, "label replaced");
            assert_eq!(
                on(&plain, &["design", "owner-todo"]),
                "planner",
                "{l:?} {p}"
            );
        }
        // A skip label on the PR itself, or held: still not picked.
        for l in ["owner-todo", "blocked", "deferred"] {
            let labeled = p.replace(
                r#""labels":[{"name":"design"}]"#,
                &format!(r#""labels":[{{"name":"design"}},{{"name":{l:?}}}]"#),
            );
            assert_eq!(on(&labeled, &["design"]), "planner", "PR {l} {p}");
        }
        assert_eq!(
            same_as_step3(
                &[
                    first(p),
                    ready_none.clone(),
                    plus(
                        "issues.json",
                        &[issue(321, "adr", &["design", "owner-todo"])]
                    ),
                    holds(&[(320, &[cmd("jacobdam", "/hold", EARLY)])]),
                ],
                320
            ),
            "planner",
            "held {p}"
        );
    }
}

// #631 (audit 0007 AS.4, CX.1): the linked triage's time counts only when every push at or
// after it held record changes only, by GitHub's push times in `design-ready.json`'s
// `pushes`; otherwise the status's own time counts, so the window restarts and an earlier
// `/approve` is void.
#[test]
fn step3_design_window_triage_binds_to_record_pushes() {
    let issue_todo = plus(
        "issues.json",
        &[issue(321, "adr", &["design", "owner-todo"])],
    );
    let linked = format!("{TRIAGE_URL:?}");
    let go = |rollup: &str, ready_at: &str, pushes: Option<&str>, comments: &[String]| {
        pick(&[
            with_pr(&design_pr(320, EARLY, rollup, &[])),
            design_ready_pushed(ready_at, pushes),
            issue_todo.clone(),
            holds(&[(320, comments)]),
        ])
    };
    // The window: triage at EARLY, success re-posted at AFTER_24H linking it.
    let later = "2026-11-22T00:00:00Z";
    let window = |pushes: Option<&str>| {
        go(
            &reviewed_to(AFTER_24H, &linked),
            EARLY,
            pushes,
            &[triage(EARLY)],
        )
    };
    const PICKED: &str = "worker design-window #320";
    for (pushes, want, why) in [
        (Some("[]".to_owned()), PICKED, "no push"),
        (
            Some(format!("[{},{}]", push(later, true), push(EARLY, true))),
            PICKED,
            "record pushes after and in the triage's second",
        ),
        (
            Some(format!("[{}]", push("2026-11-20T23:59:59Z", false))),
            PICKED,
            "another push a second before the triage",
        ),
        (
            Some(format!("[{}]", push(later, false))),
            "planner",
            "another push after the triage",
        ),
        (
            Some(format!("[{}]", push(EARLY, false))),
            "planner",
            "another push in the triage's second",
        ),
        (
            Some(format!(
                "[{},{}]",
                push(AFTER_24H, true),
                push(later, false)
            )),
            "planner",
            "another push, then a record push",
        ),
        (None, "planner", "pushes unknown"),
    ] {
        assert_eq!(window(pushes.as_deref()), want, "{why}");
    }

    // The owner's `/approve` (Codex's fixture, CX.1): triage at REVIEW_AT, approval at
    // AFTER_REVIEW, a push at 05:45, a success at 05:55 linking the REVIEW_AT triage. NOW is
    // 06:00, so the window hasn't passed: only the approval could pick it.
    let pushed_at = "2026-11-24T05:45:00Z";
    let approval = comment("jacobdam", "/approve", AFTER_REVIEW, APPROVE_URL);
    let approve = |pushes: Option<&str>| {
        go(
            &reviewed_to("2026-11-24T05:55:00Z", &linked),
            REVIEW_AT,
            pushes,
            &[triage(REVIEW_AT), approval.clone()],
        )
    };
    for (pushes, want, why) in [
        (
            Some(format!("[{}]", push(pushed_at, true))),
            PICKED,
            "record push",
        ),
        (
            Some(format!("[{}]", push(pushed_at, false))),
            "planner",
            "another push",
        ),
        (None, "planner", "pushes unknown"),
    ] {
        assert_eq!(approve(pushes.as_deref()), want, "approve, {why}");
    }
}

// #372: the owner's `/approve` ends a design PR's 24-hour window early. NOW is
// 2026-11-24T06:00:00Z; the review (and the PR) are an hour old, so the window hasn't passed.
const REVIEW_AT: &str = "2026-11-24T05:00:00Z";
const BEFORE_REVIEW: &str = "2026-11-24T04:59:59Z";
const AFTER_REVIEW: &str = "2026-11-24T05:30:00Z";
const APPROVE_URL: &str = "https://github.com/jacobdam/jpdf3/pull/320#issuecomment-77";

#[test]
fn step3_design_window_owner_approve() {
    let ready = design_ready(&[(320, &[REVIEW_AT])]);
    let issue_todo = plus(
        "issues.json",
        &[issue(321, "adr", &["design", "owner-todo"])],
    );
    let fresh = design_pr(320, REVIEW_AT, &reviewed(REVIEW_AT), &[]);
    let on = |p: &str, comments: &[String]| {
        pick(&[
            with_pr(p),
            ready.clone(),
            issue_todo.clone(),
            holds(&[(320, comments)]),
        ])
    };
    let a = |body: &str, at: &str| comment("jacobdam", body, at, APPROVE_URL);
    const PICKED: &str = "worker design-window #320";
    // No command: the window runs.
    assert_eq!(on(&fresh, &[]), "planner");
    // At the review's second and after it: picked; one second before it: not (it saw an
    // earlier commit).
    assert_eq!(on(&fresh, &[a("/approve", REVIEW_AT)]), PICKED);
    assert_eq!(on(&fresh, &[a("/approve", AFTER_REVIEW)]), PICKED);
    assert_eq!(on(&fresh, &[a("/approve", BEFORE_REVIEW)]), "planner");
    // The whole brief, with the approval's rule line.
    let o = run_with(&[
        with_pr(&fresh),
        ready.clone(),
        issue_todo.clone(),
        holds(&[(320, &[a("/approve", AFTER_REVIEW)])]),
    ])
    .unwrap();
    assert_eq!(
        String::from_utf8(o.stdout).unwrap(),
        "worker design-window #320\n\nRule: c (own design PR approved by the owner's /approve, ADR 0011 §7: enable auto-merge, remove owner-todo from its issue)\n\
         Load:\n- gh pr view 320 --comments\n- gh issue view 321 --comments\n- ops/tick/design-technical.md step 5\n- ops/tick/record.md\n\
         Notes:\n- worktree on t/298-x: its PRs (#299) are merged or closed; remove it\n"
    );
    // Forms that count: any ASCII case, text after whitespace, a second line.
    for body in [
        "/Approve",
        "/APPROVE",
        "/approve looks good",
        "/approve\nthanks",
        "/approve\t",
    ] {
        assert_eq!(on(&fresh, &[a(body, AFTER_REVIEW)]), PICKED, "{body:?}");
    }
    // Near misses: not an approval.
    for c in [
        cmd("someone", "/approve", AFTER_REVIEW),
        a(&format!("/approve {TAG}"), AFTER_REVIEW),
        a(&format!("/approve {}", TAG.to_uppercase()), AFTER_REVIEW),
        a("/approved", AFTER_REVIEW),
        a("/approvex", AFTER_REVIEW),
        a("ok /approve", AFTER_REVIEW),
        a(" /approve", AFTER_REVIEW),
        a("approve", AFTER_REVIEW),
        a("/approve\u{b}", AFTER_REVIEW),
        a("/approve,", AFTER_REVIEW),
    ] {
        assert_eq!(on(&fresh, std::slice::from_ref(&c)), "planner", "{c}");
    }
    let null_author = r#"{"author":null,"body":"/approve","createdAt":"2026-11-24T05:30:00Z"}"#;
    assert_eq!(on(&fresh, &[null_author.to_owned()]), "planner");
    // On another PR.
    assert_eq!(
        pick(&[
            with_pr(&fresh),
            ready.clone(),
            issue_todo.clone(),
            holds(&[(320, &[]), (321, &[a("/approve", AFTER_REVIEW)])]),
        ]),
        "planner"
    );
    // The newest command decides. A `/hold` after it: held (and noted).
    let hold_after = [a("/approve", REVIEW_AT), a("/hold", AFTER_REVIEW)];
    assert_eq!(on(&fresh, &hold_after), "planner");
    // An approval after a `/hold` doesn't release it (the PR stays held).
    let approve_after_hold = [a("/hold", REVIEW_AT), a("/approve", AFTER_REVIEW)];
    assert_eq!(on(&fresh, &approve_after_hold), "planner");
    for comments in [&hold_after, &approve_after_hold] {
        let o = run_with(&[
            with_pr(&fresh),
            ready.clone(),
            issue_todo.clone(),
            holds(&[(320, comments)]),
        ])
        .unwrap();
        assert!(
            String::from_utf8(o.stdout)
                .unwrap()
                .contains("PR #320 is on the owner's /hold"),
            "{comments:?}"
        );
    }
    // A `/release` after it ends the approval (the window counts from the release).
    assert_eq!(
        on(
            &fresh,
            &[a("/approve", REVIEW_AT), a("/release", AFTER_REVIEW)]
        ),
        "planner"
    );
    // #630: so does `/Release` or `/HOLD`; a word that only starts with a command doesn't.
    for (later, want) in [
        ("/Release", "planner"),
        ("/HOLD", "planner"),
        ("/released", PICKED),
        ("/release-notes look wrong", PICKED),
        ("/holdx", PICKED),
    ] {
        assert_eq!(
            on(&fresh, &[a("/approve", REVIEW_AT), a(later, AFTER_REVIEW)]),
            want,
            "{later:?}"
        );
    }
    // An approval after a `/release`: picked, in either list order.
    for comments in [
        [a("/release", REVIEW_AT), a("/approve", AFTER_REVIEW)],
        [a("/approve", AFTER_REVIEW), a("/release", REVIEW_AT)],
    ] {
        assert_eq!(on(&fresh, &comments), PICKED, "{comments:?}");
    }
    // Equal times go by list order: the later one wins.
    assert_eq!(
        on(
            &fresh,
            &[a("/release", AFTER_REVIEW), a("/approve", AFTER_REVIEW)]
        ),
        PICKED
    );
    assert_eq!(
        on(
            &fresh,
            &[a("/approve", AFTER_REVIEW), a("/release", AFTER_REVIEW)]
        ),
        "planner"
    );
    // Other comments after it don't end it.
    assert_eq!(
        on(
            &fresh,
            &[
                a("/approve", REVIEW_AT),
                a("thanks", AFTER_REVIEW),
                cmd("someone", "/hold", AFTER_REVIEW)
            ]
        ),
        PICKED
    );

    // A record-only update keeps the approval: the success re-posted after it (status time
    // later than the approval) links the triage the owner saw.
    let linked = format!("{TRIAGE_URL:?}");
    let reposted = design_pr(320, REVIEW_AT, &reviewed_to(AFTER_REVIEW, &linked), &[]);
    let triage_at = |at: &str| triage(at);
    assert_eq!(
        on(&reposted, &[triage_at(REVIEW_AT), a("/approve", REVIEW_AT)]),
        PICKED
    );
    // Not linked (the safe side): the status time counts, so an approval before it is void.
    let unlinked = design_pr(320, REVIEW_AT, &reviewed(AFTER_REVIEW), &[]);
    assert_eq!(
        on(&unlinked, &[triage_at(REVIEW_AT), a("/approve", REVIEW_AT)]),
        "planner"
    );
    // A push after it: the new round's triage, later than the approval, is linked → void.
    let new_round = design_pr(320, REVIEW_AT, &reviewed_to(AFTER_REVIEW, &linked), &[]);
    assert_eq!(
        on(
            &new_round,
            &[a("/approve", REVIEW_AT), triage_at(AFTER_REVIEW)]
        ),
        "planner"
    );
    // A push not yet reviewed: no `ai-review` success on the head, so it is failing and the
    // first term's (its issue's `owner-todo` is the window's own), never the window's.
    let pushed = design_pr(320, REVIEW_AT, "[]", &[]);
    assert_eq!(
        on(&pushed, &[a("/approve", AFTER_REVIEW)]),
        "worker own-pr #320"
    );

    // The window term's other filters still apply to an approved PR.
    let approved = [a("/approve", AFTER_REVIEW)];
    for (p, why) in [
        (
            fresh.replace(r#""isDraft":false"#, r#""isDraft":true"#),
            "draft",
        ),
        (
            fresh.replace(
                r#""autoMergeRequest":null"#,
                r#""autoMergeRequest":{"enabledAt":"2026-11-24T05:40:00Z"}"#,
            ),
            "auto-merge on",
        ),
        (
            design_pr(320, REVIEW_AT, &reviewed(REVIEW_AT), &["blocked"]),
            "PR blocked",
        ),
        (
            pr(
                320,
                "OPEN",
                "Closes #321",
                "t/321-adr",
                &[],
                &reviewed(REVIEW_AT),
            ),
            "no label",
        ),
        (
            design_pr(320, REVIEW_AT, &reviewed(REVIEW_AT), &[]).replace("t/321-adr", "owner/adr"),
            "owner branch",
        ),
    ] {
        assert_ne!(on(&p, &approved), PICKED, "{why}");
    }
    for l in ["blocked", "deferred"] {
        assert_eq!(
            pick(&[
                with_pr(&fresh),
                ready.clone(),
                plus(
                    "issues.json",
                    &[issue(321, "adr", &["design", "owner-todo", l])]
                ),
                holds(&[(320, &approved)]),
            ]),
            "planner",
            "issue {l}"
        );
    }
    // No `design-ready.json` entry: never picked.
    assert_eq!(
        pick(&[
            with_pr(&fresh),
            design_ready(&[]),
            issue_todo.clone(),
            holds(&[(320, &approved)]),
        ]),
        "planner"
    );
    // Step 1 (R1.1): the feed lists the `/approve` as a pending owner comment. One that
    // counts is left to this term (its session posts both replies); one that doesn't count
    // stays rule a's, and so does any other owner comment.
    let feed = |url: &str| feed_plus(&[feed_comment("comment", url, AFTER_REVIEW)]);
    let with_feed = |comments: &[String], url: &str| {
        pick(&[
            with_pr(&fresh),
            ready.clone(),
            issue_todo.clone(),
            holds(&[(320, comments)]),
            feed(url),
        ])
    };
    assert_eq!(
        with_feed(&[a("/approve", AFTER_REVIEW)], APPROVE_URL),
        PICKED
    );
    let owner_pick = format!("owner-feed {APPROVE_URL}");
    for (comments, why) in [
        (vec![a("/approve", BEFORE_REVIEW)], "before the review"),
        (
            vec![a("/hold", REVIEW_AT), a("/approve", AFTER_REVIEW)],
            "held",
        ),
        (
            vec![a("/approve", REVIEW_AT), a("/release", AFTER_REVIEW)],
            "released after",
        ),
    ] {
        assert_eq!(with_feed(&comments, APPROVE_URL), owner_pick, "{why}");
    }
    // A PR past its window, with an approval older than its review: the window term picks it,
    // but not by that approval, so step 1 keeps the comment.
    let old = design_pr(320, EARLY, &reviewed(EARLY), &[]);
    let stale = comment("jacobdam", "/approve", "2026-11-20T23:59:59Z", APPROVE_URL);
    assert_eq!(
        pick(&[
            with_pr(&old),
            design_ready(&[(320, &[])]),
            issue_todo.clone(),
            holds(&[(320, std::slice::from_ref(&stale))]),
        ]),
        PICKED
    );
    assert_eq!(
        pick(&[
            with_pr(&old),
            design_ready(&[(320, &[])]),
            issue_todo.clone(),
            holds(&[(320, &[stale])]),
            feed(APPROVE_URL),
        ]),
        owner_pick
    );
    // A draft PR's approval doesn't count either.
    assert_eq!(
        pick(&[
            with_pr(&fresh.replace(r#""isDraft":false"#, r#""isDraft":true"#)),
            ready.clone(),
            issue_todo.clone(),
            holds(&[(320, &[a("/approve", AFTER_REVIEW)])]),
            feed(APPROVE_URL),
        ]),
        owner_pick
    );
    // A failing PR (R2.1): its approval is rule a's (pending, ops/tick/design-technical.md step 5), and once
    // the same reviewed head is green again it counts, so step 3 picks the PR by it.
    let conflict = set_mergeable(&fresh, r#""CONFLICTING""#);
    let on_conflict = |more: Vec<(&'static str, Option<String>)>| {
        let mut c = vec![
            with_pr(&conflict),
            ready.clone(),
            issue_todo.clone(),
            holds(&[(320, &[a("/approve", AFTER_REVIEW)])]),
        ];
        c.extend(more);
        pick(&c)
    };
    assert_eq!(on_conflict(vec![feed(APPROVE_URL)]), owner_pick);
    assert_eq!(on_conflict(vec![]), "worker own-pr #320");
    assert_eq!(
        with_feed(&[a("/approve", AFTER_REVIEW)], APPROVE_URL),
        PICKED
    );
    // Another owner comment on the PR: still rule a's.
    let other = "https://github.com/jacobdam/jpdf3/pull/320#issuecomment-78";
    assert_eq!(
        with_feed(&[a("/approve", AFTER_REVIEW)], other),
        format!("owner-feed {other}")
    );
    // An older approval, no longer the newest command, isn't skipped even if a newer one is.
    let older = comment("jacobdam", "/approve", REVIEW_AT, other);
    assert_eq!(
        with_feed(&[older, a("/approve", AFTER_REVIEW)], other),
        format!("owner-feed {other}")
    );
    // An approval needs a `url` (step 1 matches it); other commands don't.
    let o = run_with(&[
        with_pr(&fresh),
        ready.clone(),
        holds(&[(320, &[cmd("jacobdam", "/approve", AFTER_REVIEW)])]),
    ])
    .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8(o.stderr).unwrap().contains("holds.json"));
    // An approval's `createdAt` must be GitHub's form (it is compared as time).
    for at in ["", "2026-11-24 05:30:00"] {
        let o = run_with(&[
            with_pr(&fresh),
            ready.clone(),
            holds(&[(320, &[a("/approve", at)])]),
        ])
        .unwrap();
        assert_eq!(o.status.code(), Some(1), "{at:?}");
        assert!(String::from_utf8(o.stderr).unwrap().contains("holds.json"));
    }
}

// ---------------------------------------------------------------------------------------------
// `cargo xtask status` (specs/tooling/status.md, #390): the same inputs, the same pick.

/// The status run's stdout, or a description of the failure (so the caller's assertion shows it).
fn status_of(changes: &[(&str, Option<String>)]) -> String {
    match run_command("status", changes) {
        Err(e) => format!("io error: {e}"),
        Ok(o) if o.status.code() != Some(0) => format!(
            "exit {:?}: {}",
            o.status.code(),
            String::from_utf8_lossy(&o.stderr)
        ),
        Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
    }
}

/// next-session's first line and its `Rule:` line on the same fixture (empty on a failure,
/// which no status output matches).
fn pick_and_rule(changes: &[(&str, Option<String>)]) -> (String, String) {
    let out = match run_with(changes) {
        Ok(o) if o.status.code() == Some(0) => String::from_utf8_lossy(&o.stdout).into_owned(),
        _ => return (String::new(), String::new()),
    };
    let first = out.lines().next().unwrap_or_default().to_owned();
    let rule = out
        .lines()
        .find(|l| l.starts_with("Rule: "))
        .unwrap_or_default()
        .to_owned();
    (first, rule)
}

/// One fixture's changes to base().
type Changes = Vec<(&'static str, Option<String>)>;

/// The fixture of the sections test: open PRs in every state the status shows, and issues with
/// each label it reads, plus near misses of each.
fn status_fixture() -> Changes {
    let draft = pr(
        310,
        "OPEN",
        "Closes #311",
        "t/311-z",
        &["needs-design"],
        "[]",
    )
    .replace(r#""isDraft":false"#, r#""isDraft":true"#)
    .replace(
        r#""autoMergeRequest":null"#,
        r#""autoMergeRequest":{"enabledAt":"2026-11-23T00:00:00Z"}"#,
    );
    let draft = set_mergeable(&draft, r#""CONFLICTING""#);
    // Each state word on its own too (R1.2): auto-merge on a ready PR, a draft with auto-merge
    // off, a conflict with a green rollup.
    let auto = pr(
        300,
        "OPEN",
        "Closes #301",
        "t/301-y",
        &["owner-todo"],
        GREEN,
    )
    .replace(
        r#""autoMergeRequest":null"#,
        r#""autoMergeRequest":{"enabledAt":"2026-11-23T00:00:00Z"}"#,
    );
    // R2.1: no two state words on the same set of open PRs (each label on a green and a
    // not-green PR, or on an owner and a `t/` branch).
    let held_draft = pr(
        330,
        "OPEN",
        "no link",
        "t/330-w",
        &["blocked-ish", "owner-todo", "blocked"],
        GREEN,
    )
    .replace(r#""isDraft":false"#, r#""isDraft":true"#);
    let conflicted = set_mergeable(
        &pr(
            340,
            "OPEN",
            "Closes #999",
            "owner/y",
            &["design", "blocked"],
            GREEN,
        ),
        r#""CONFLICTING""#,
    );
    vec![
        set(
            "prs.json",
            format!(
                "[{},{},{},{},{},{},{}]",
                auto,
                draft,
                // The owner's own PR (untagged): not the agent's, not listed.
                raw_pr(320, "OPEN", "Closes #312", "owner/x", &[], GREEN),
                held_draft,
                conflicted,
                pr(350, "OPEN", "x", "owner/z", &["needs-design"], GREEN),
                // Merged: not in flight.
                pr(
                    299,
                    "MERGED",
                    "Closes #312",
                    "t/298-x",
                    &["owner-todo"],
                    "[]"
                )
            ),
        ),
        set(
            "issues.json",
            format!(
                "[{},{},{},{},{},{}]",
                ready(301, "M0", &["in-progress"], ""),
                issue(311, "two\nlines", &["in-progress", "blocked"]),
                issue(312, "dead claim", &["in-progress"]),
                issue(313, "owner turn", &["owner-todo", "blocked"]),
                issue(
                    314,
                    "near",
                    &["blocked-ish", "in-progress-x", "owner-todo "]
                ),
                issue(150, "low", &["security", "sev:low"])
            ),
        ),
        holds(&[
            (
                300,
                &[
                    cmd("jacobdam", "/hold", "2026-11-23T01:00:00Z"),
                    cmd("jacobdam", "/release", "2026-11-23T02:00:00Z"),
                ],
            ),
            (330, &[cmd("jacobdam", "/hold", "2026-11-23T01:00:00Z")]),
        ]),
    ]
}

#[test]
fn status_prints_each_section_from_the_inputs() {
    let fixture = status_fixture();
    let (first, rule) = pick_and_rule(&fixture);
    let expected = format!(
        "# Status (cargo xtask status, 2026-11-24T06:00:00Z; specs/tooling/status.md)\n\
         \n\
         Milestone: M0\n\
         \n\
         ## In flight\n\
         - PR #300: closes #301 r: ready, auto-merge on, green, owner-todo\n\
         - PR #310: closes #311 two lines: draft, auto-merge on, conflicting, not green (a failing check or no ai-review success), needs-design\n\
         - PR #330: no Closes line: draft, auto-merge off, green, on the owner's /hold, owner-todo, blocked\n\
         - PR #340: closes #999 (not an open issue): ready, auto-merge off, conflicting, green, the owner's branch, design, blocked\n\
         - PR #350: no Closes line: ready, auto-merge off, green, the owner's branch, needs-design\n\
         - #301 in-progress: r (PR #300)\n\
         - #311 in-progress: two lines (PR #310)\n\
         - #312 in-progress: dead claim (no open agent PR closes it)\n\
         \n\
         ## Next step\n\
         {first}\n\
         {rule}\n\
         \n\
         ## Blockers / owner-todo\n\
         - #311 blocked: two lines\n\
         - #313 blocked, owner-todo: owner turn\n\
         - PR #300 owner-todo\n\
         - PR #330 blocked, owner-todo\n\
         - PR #340 blocked\n"
    );
    assert_eq!(status_of(&fixture), expected);
}

#[test]
fn status_empty_sections_say_none() {
    let out = status_of(&[
        set(
            "prs.json",
            format!(
                "[{}]",
                pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]")
            ),
        ),
        set(
            "issues.json",
            format!("[{}]", issue(150, "low", &["security", "sev:low"])),
        ),
        set("milestones.json", "[]".to_owned()),
    ]);
    assert!(out.contains("Milestone: none\n"), "{out}");
    assert!(
        out.contains("## In flight\n- none\n\n## Next step\n"),
        "{out}"
    );
    assert!(out.ends_with("## Blockers / owner-todo\n- none\n"), "{out}");
}

#[test]
fn status_next_step_is_the_schedulers_pick() {
    let url = format!("{ISSUES}777#issuecomment-1");
    let failing = set(
        "prs.json",
        format!(
            "[{},{}]",
            pr(300, "OPEN", "Closes #301", "t/301-y", &[], "[]"),
            pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]")
        ),
    );
    let cases: Vec<(Changes, &str)> = vec![
        (Vec::new(), "planner"),
        (
            vec![feed_plus(&[feed_comment("comment", &url, FLOOR)])],
            "owner-feed",
        ),
        (vec![failing], "worker own-pr #300"),
        (status_fixture(), ""),
    ];
    for (changes, starts) in cases {
        let (first, rule) = pick_and_rule(&changes);
        assert!(!first.is_empty() && first.starts_with(starts), "{first:?}");
        assert!(rule.starts_with("Rule: "), "{rule:?}");
        let out = status_of(&changes);
        let next = out
            .split("## Next step\n")
            .nth(1)
            .and_then(|r| r.split("\n\n").next())
            .unwrap();
        assert_eq!(next, format!("{first}\n{rule}"));
    }
}

#[test]
fn status_fails_closed() {
    // A broken input: the scheduler's exit 1, nothing on stdout.
    let o = run_command("status", &[set("prs.json", "[{}]".to_owned())]).unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty());
    assert!(String::from_utf8(o.stderr).unwrap().contains("prs.json"));
    // A missing input file is broken too.
    let o = run_command("status", &[("issues.json", None)]).unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(o.stdout.is_empty());
    // Bad arguments.
    let xtask = || Command::new(env!("CARGO_BIN_EXE_xtask"));
    for args in [
        &["status", "--from"][..],
        &["status", "--x", "d"],
        &["status", "--from", "a", "b"],
    ] {
        let o = xtask().args(args).output().unwrap();
        assert_eq!(o.status.code(), Some(1), "{args:?}");
        assert!(o.stdout.is_empty());
    }
    // Live, with a feed script that works and a `gh` that fails: exit 2, nothing printed.
    use std::os::unix::fs::PermissionsExt as _;
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("status-live-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let bin = dir.join("bin");
    let driver = dir.join("ops/driver");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&driver).unwrap();
    let script = |path: PathBuf, text: &str| {
        fs::write(&path, text).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    };
    script(
        driver.join("owner-issues.sh"),
        &format!("#!/bin/sh\nFLOOR=\"{FLOOR}\"\nexit 0\n"),
    );
    script(
        bin.join("gh"),
        "#!/bin/sh\necho 'gh: offline' >&2\nexit 1\n",
    );
    let path = format!(
        "{}:{}",
        bin.display(),
        std::env::var("PATH").unwrap_or_default()
    );
    let o = xtask()
        .arg("status")
        .current_dir(&dir)
        .env("PATH", path)
        .output()
        .unwrap();
    let err = String::from_utf8(o.stderr).unwrap();
    assert_eq!(o.status.code(), Some(2), "{err}");
    assert!(o.stdout.is_empty());
    assert!(
        err.contains("xtask: status: unknown:") && err.contains("gh"),
        "{err}"
    );
}

/// rerun()'s inputs, the whole stdout (or the failure, so the assertion shows it).
fn rerun_brief(planner_files: &[&str], extra: &[String]) -> String {
    let lines: Vec<(String, &str)> = planner_files
        .iter()
        .map(|f| (format!("{DAY_DIR}{f}"), "- Session: planner"))
        .collect();
    let refs: Vec<(&str, &str)> = lines.iter().map(|(p, l)| (p.as_str(), *l)).collect();
    match run_with(&[
        set(
            "records.txt",
            format!("{}{}", base_records(), records(&refs)),
        ),
        plus("issues.json", extra),
    ]) {
        Ok(o) if o.status.code() == Some(0) => String::from_utf8_lossy(&o.stdout).into_owned(),
        Ok(o) => format!("exit {:?}", o.status.code()),
        Err(e) => format!("io error: {e}"),
    }
}

#[test]
fn step11_idle_lists_the_issues_waiting_for_a_planner_run() {
    // ADR 0018 task 2: the day's 3 Planner runs are spent and two issues are new since the
    // newest one, so the pick is idle and the brief lists them (numbers only, lowest first).
    let three = ["0004-planner.md", "0030-planner.md", "0040-planner.md"];
    let new = [
        filed(703, &[], M0, "2026-11-24T01:00:00Z"),
        filed(702, &[], M0, "2026-11-24T01:00:00Z"),
    ];
    let out = rerun_brief(&three, &new);
    assert!(out.starts_with("idle\n"), "{out}");
    assert!(
        out.contains(
            "\n- waiting for a Planner run (new since its newest run, but the Planner ran 3 times today, at most 3): #702, #703\n"
        ),
        "{out}"
    );
    assert!(!out.contains("SECRET"), "{out}");
    // Near misses: no new issue (one filed before the newest run), and an issue whose
    // dependency is open (step 11 doesn't count it as new, #478): idle with no waiting line.
    let old = [filed(702, &[], M0, "2026-11-24T00:39:00Z")];
    let dep = [set_created(
        &full_issue(702, "r", &[], "Depends on: #146", M0),
        "\"2026-11-24T01:00:00Z\"",
    )];
    for extra in [&old[..], &dep[..]] {
        let out = rerun_brief(&three, extra);
        assert!(out.starts_with("idle\n"), "{out}");
        assert!(!out.contains("waiting for a Planner run"), "{out}");
    }
    // Runs left: the same issues are a rerun, not a waiting list.
    let out = rerun_brief(&three[..2], &new);
    assert!(out.starts_with("planner new-issues\n"), "{out}");
    assert!(!out.contains("waiting for a Planner run"), "{out}");
}

/// A fresh git repository at `CARGO_TARGET_TMPDIR/<name>-…/main` with one commit; returns its
/// parent, which callers pass as `GIT_CEILING_DIRECTORIES` so git never looks above it.
fn git_repo(name: &str) -> std::io::Result<PathBuf> {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "{name}-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    let main = dir.join("main");
    fs::create_dir_all(&main)?;
    for args in [
        &["init", "-q"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "c",
        ],
    ] {
        let o = Command::new("git")
            .args(args)
            .current_dir(&main)
            .env("GIT_CEILING_DIRECTORIES", &dir)
            .output()?;
        if !o.status.success() {
            return Err(std::io::Error::other(format!(
                "git {args:?}: {}",
                String::from_utf8_lossy(&o.stderr)
            )));
        }
    }
    Ok(dir)
}

/// `cargo xtask next-session` live (no feed script there, so exit 2) in `cwd`, with git kept
/// inside `ceiling`.
fn live(cwd: &std::path::Path, ceiling: &std::path::Path) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .arg("next-session")
        .current_dir(cwd)
        .env("GIT_CEILING_DIRECTORIES", ceiling)
        .output()
}

/// Whether `line` is the pick log line of a run that failed with exit 2: `<UTC time>\t2\t\t\t`
/// (no pick, no waiting issues, no item state: five fields since #680).
fn is_exit2_line(line: &str) -> bool {
    let f: Vec<&str> = line.split('\t').collect();
    let time = f.first().is_some_and(|t| {
        t.len() == 20
            && t.bytes().enumerate().all(|(i, c)| match i {
                4 | 7 => c == b'-',
                10 => c == b'T',
                13 | 16 => c == b':',
                19 => c == b'Z',
                _ => c.is_ascii_digit(),
            })
    });
    time && f.get(1..) == Some(&["2", "", "", ""][..])
}

#[test]
fn pick_log_live_runs_append_a_line_each() {
    // ADR 0018 task 2: each live run appends one line, whatever its outcome; the pick and the
    // exit code are unchanged.
    let dir = git_repo("pick-log-live").unwrap();
    let main = dir.join("main");
    for n in 1..=2 {
        let o = live(&main, &dir).unwrap();
        assert_eq!(
            o.status.code(),
            Some(2),
            "{}",
            String::from_utf8_lossy(&o.stderr)
        );
        assert!(o.stdout.is_empty());
        let log = fs::read_to_string(main.join("ops/state/picks.tsv")).unwrap();
        assert!(log.ends_with('\n'), "{log:?}");
        let lines: Vec<&str> = log.lines().collect();
        assert_eq!(lines.len(), n, "{log:?}");
        assert!(lines.iter().all(|l| is_exit2_line(l)), "{log:?}");
    }
}

#[test]
fn outcome_noop_closes_the_newest_pick() {
    // #711: after a live run (exit 2 here), `--outcome noop` exits 0 and appends one line,
    // `<time>\tnoop\t<that pick's time>`, which it also prints; a wrong word, and `status`
    // with the flag, are usage errors (exit 1) that write nothing.
    let dir = git_repo("outcome-noop").unwrap();
    let main = dir.join("main");
    assert_eq!(live(&main, &dir).unwrap().status.code(), Some(2));
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(args)
            .current_dir(&main)
            .env("GIT_CEILING_DIRECTORIES", &dir)
            .output()
            .unwrap()
    };
    let o = run(&["next-session", "--outcome", "noop"]);
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let log = fs::read_to_string(main.join("ops/state/picks.tsv")).unwrap();
    let lines: Vec<&str> = log.lines().collect();
    assert_eq!(lines.len(), 2, "{log:?}");
    assert!(is_exit2_line(lines[0]), "{log:?}");
    let pick_time = lines[0].split('\t').next().unwrap();
    let f: Vec<&str> = lines[1].split('\t').collect();
    assert_eq!(f.len(), 3, "{log:?}");
    assert_eq!(&f[1..], ["noop", pick_time]);
    assert_eq!(
        String::from_utf8_lossy(&o.stdout),
        format!("{}\n", lines[1])
    );
    for args in [
        &["next-session", "--outcome", "done"][..],
        &["next-session", "--outcome"][..],
        &["status", "--outcome", "noop"][..],
    ] {
        let o = run(args);
        assert_eq!(o.status.code(), Some(1), "{args:?}");
        assert!(o.stdout.is_empty(), "{args:?}");
    }
    assert_eq!(
        fs::read_to_string(main.join("ops/state/picks.tsv")).unwrap(),
        log
    );
}

#[test]
fn pick_log_from_a_worktree_goes_to_the_main_checkout() {
    let dir = git_repo("pick-log-worktree").unwrap();
    let (main, wt) = (dir.join("main"), dir.join("wt"));
    let o = Command::new("git")
        .args(["worktree", "add", "-q", "--detach", &wt.to_string_lossy()])
        .current_dir(&main)
        .env("GIT_CEILING_DIRECTORIES", &dir)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    // From a subdirectory of the worktree, too.
    fs::create_dir_all(wt.join("sub")).unwrap();
    for cwd in [wt.clone(), wt.join("sub")] {
        assert_eq!(live(&cwd, &dir).unwrap().status.code(), Some(2));
    }
    let log = fs::read_to_string(main.join("ops/state/picks.tsv")).unwrap();
    assert_eq!(log.lines().count(), 2, "{log:?}");
    assert!(log.lines().all(is_exit2_line), "{log:?}");
    // Near miss: nothing in the worktree's own ops/state/.
    assert!(!wt.join("ops/state/picks.tsv").exists());
    assert!(!wt.join("sub/ops").exists());
}

#[test]
fn pick_log_failure_warns_and_keeps_the_exit_code() {
    // ops/state is a file, so the log can't be written: a warning, and the same exit 2 with
    // nothing on stdout. Outside any repository (git can't find one): the same.
    let dir = git_repo("pick-log-fail").unwrap();
    let main = dir.join("main");
    fs::create_dir_all(main.join("ops")).unwrap();
    fs::write(main.join("ops/state"), "not a dir").unwrap();
    let plain = dir.join("plain");
    fs::create_dir_all(&plain).unwrap();
    for cwd in [&main, &plain] {
        let o = live(cwd, &dir).unwrap();
        let err = String::from_utf8_lossy(&o.stderr);
        assert_eq!(o.status.code(), Some(2), "{err}");
        assert!(o.stdout.is_empty());
        assert!(
            err.contains("xtask: next-session: warning: pick log not written:"),
            "{err}"
        );
        assert!(err.contains("xtask: next-session: unknown:"), "{err}");
    }
    assert!(!plain.join("ops").exists());
}

#[test]
fn pick_log_from_runs_write_nothing() {
    // `--from` (every fixture test) never writes the log, even from inside a repository.
    let dir = git_repo("pick-log-from").unwrap();
    let main = dir.join("main");
    let fixture = fixture_dir(&[]).unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["next-session", "--from", &fixture.to_string_lossy()])
        .current_dir(&main)
        .env("GIT_CEILING_DIRECTORIES", &dir)
        .output()
        .unwrap();
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(String::from_utf8_lossy(&o.stdout).starts_with("planner\n"));
    assert!(
        o.stderr.is_empty(),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    assert!(!main.join("ops").exists());
    assert!(!fixture.join("ops").exists());
}

/// The item state a step 1 pick's `Notes:` line names (#680), from a run's stdout.
fn item_state(out: &str) -> Option<String> {
    let rest = out.split(" has state ").nth(1)?;
    let s = rest.get(..16)?;
    s.bytes()
        .all(|b| b.is_ascii_hexdigit())
        .then(|| s.to_owned())
}

/// A pick log line (five fields, exit 0, no waiting issues).
fn log_pick(at: &str, first: &str, state: &str) -> String {
    format!("{at}\t0\t{first}\t\t{state}\n")
}

/// #667 ask 2 (#680): the #510 loop of 2026-11-29 without #679's park (a session that ended
/// waiting on the owner without a park label). Two picks of the owner's comment with the same
/// state, and the third run picks `worker owner-repeat` instead; each near miss changes one
/// thing (the log, a label, a PR, owner text) and the item is picked as before.
#[test]
fn step1_repeat_pick_turns_into_owner_repeat() {
    // #694: a review body on PR #551 (the per-item pick the alarm still applies to; owner
    // comments are now owner-feed picks, which name no item).
    let x = "https://github.com/jacobdam/jpdf3/pull/551#pullrequestreview-7249177002".to_owned();
    let first = format!("worker owner-comment {x}");
    const T1: &str = "2026-11-29T03:28:00Z";
    const T2: &str = "2026-11-29T03:38:00Z";
    // PR #551 names the comment without an `Owner instruction:` line, so it routes nothing
    // (#686) and the comment keeps its per-item pick, which the alarm is about.
    let pr551 = |draft: bool| {
        let p = pr(
            551,
            "OPEN",
            &format!("Closes #510\n\nOwner comment: {x}"),
            "t/510-mem",
            &[],
            "[]",
        );
        if draft {
            p.replace(r#""isDraft":false"#, r#""isDraft":true"#)
        } else {
            p
        }
    };
    let feed = |extra: &[String]| {
        let mut l = vec![feed_comment("review", &x, "2026-11-29T02:02:56Z")];
        l.extend_from_slice(extra);
        feed_plus(&l)
    };
    let issue510 = |l: &[&str]| plus("issues.json", &[issue(510, "memory", l)]);
    let changes = |l: &[&str], draft: bool, extra: &[String], log: Option<String>| {
        let mut c = vec![feed(extra), issue510(l), plus("prs.json", &[pr551(draft)])];
        if let Some(t) = log {
            c.push(set("picks.tsv", t));
        }
        c
    };
    let stdout = |c: &[(&str, Option<String>)]| {
        let o = run_with(c).unwrap();
        assert_eq!(
            o.status.code(),
            Some(0),
            "{}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8(o.stdout).unwrap()
    };

    // No log: the item is picked, and its state is noted.
    let out = stdout(&changes(&["bug"], true, &[], None));
    assert!(out.starts_with(&format!("{first}\n")), "{out}");
    let s = item_state(&out).expect("a state note");
    assert!(
        out.contains(&format!(
            "- owner item {x} has state {s}, logged with this pick"
        )),
        "{out}"
    );
    let twice = format!("{}{}", log_pick(T1, &first, &s), log_pick(T2, &first, &s));

    // The third pick with the same state: owner-repeat, with the times.
    let out = stdout(&changes(&["bug"], true, &[], Some(twice.clone())));
    assert!(
        out.starts_with(&format!("worker owner-repeat {x}\n")),
        "{out}"
    );
    assert!(
        out.contains(&format!(
            "- owner item {x} was picked at {T1} and at {T2} with the same state {s} "
        )),
        "{out}"
    );
    assert!(
        out.contains("- ops/TICK.md §2 rule a (a repeated pick)\n"),
        "{out}"
    );
    assert!(!out.contains("logged with this pick"), "{out}");
    // Once per item and state (R1.1, R1.2): after an alarm with this state, whether its label
    // parked nothing or the owner took it off (the state is s again), the item is picked as
    // before, also two picks later; an earlier alarm with another state doesn't count.
    let alarm = |state: &str| {
        log_pick(
            "2026-11-29T03:20:00Z",
            &format!("worker owner-repeat {x}"),
            state,
        )
    };
    for log in [
        format!("{}{}", log_pick(T1, &first, &s), alarm(&s)),
        format!("{}{}", alarm(&s), log_pick(T1, &first, &s)),
        format!("{}{twice}", alarm(&s)),
    ] {
        assert_eq!(pick(&changes(&["bug"], true, &[], Some(log))), first);
    }
    assert_eq!(
        pick(&changes(
            &["bug"],
            true,
            &[],
            Some(format!("{}{twice}", alarm("0000000000000000")))
        )),
        format!("worker owner-repeat {x}")
    );
    // Exit 2 runs between them don't break the row.
    let gap = format!(
        "{}2026-11-29T03:30:00Z\t2\t\t\t\n{}",
        log_pick(T1, &first, &s),
        log_pick(T2, &first, &s)
    );
    assert_eq!(
        pick(&changes(&["bug"], true, &[], Some(gap))),
        format!("worker owner-repeat {x}")
    );
    // An unrelated PR changing doesn't change the item's state.
    let mut c = changes(&["bug"], true, &[], Some(twice.clone()));
    c[2] = plus(
        "prs.json",
        &[
            pr551(true),
            pr(700, "OPEN", "Closes #701", "t/701-z", &[], "[]"),
        ],
    );
    assert_eq!(pick(&c), format!("worker owner-repeat {x}"));

    // Near misses: the item is picked as before.
    // One earlier pick only; another pick between; the older line from before #680 (4 fields).
    let one = log_pick(T2, &first, &s);
    assert_eq!(
        pick(&changes(&["bug"], true, &[], Some(one.clone()))),
        first
    );
    let between = format!(
        "{}{}{one}",
        log_pick(T1, &first, &s),
        log_pick("2026-11-29T03:30:00Z", "worker ready #19", "")
    );
    assert_eq!(pick(&changes(&["bug"], true, &[], Some(between))), first);
    let old = format!("{T1}\t0\t{first}\t\n{one}");
    assert_eq!(pick(&changes(&["bug"], true, &[], Some(old))), first);
    // Another state on either line.
    let other = "0000000000000000";
    for log in [
        format!("{}{one}", log_pick(T1, &first, other)),
        format!(
            "{}{}",
            log_pick(T1, &first, &s),
            log_pick(T2, &first, other)
        ),
    ] {
        assert_eq!(pick(&changes(&["bug"], true, &[], Some(log))), first);
    }
    // The item's state changed since: a label added to #510, its label removed, PR #551 out of
    // draft, new owner text on #510 or on PR #551 (newer than the item, which stays first).
    for c in [
        changes(&["bug", "ux"], true, &[], Some(twice.clone())),
        changes(&[], true, &[], Some(twice.clone())),
        changes(&["bug"], false, &[], Some(twice.clone())),
        changes(
            &["bug"],
            true,
            &[feed_comment(
                "comment",
                &format!("{ISSUES}510#issuecomment-7250000000"),
                "2026-11-29T04:00:00Z",
            )],
            Some(twice.clone()),
        ),
        changes(
            &["bug"],
            true,
            &[feed_comment(
                "review",
                "https://github.com/jacobdam/jpdf3/pull/551#pullrequestreview-9",
                "2026-11-29T04:00:00Z",
            )],
            Some(twice.clone()),
        ),
    ] {
        assert_eq!(pick(&c), first);
    }
    // Owner text elsewhere doesn't change it (the item stays the oldest, so it repeats).
    let elsewhere = changes(
        &["bug"],
        true,
        &[feed_comment(
            "comment",
            &format!("{ISSUES}777#issuecomment-1"),
            "2026-11-29T04:00:00Z",
        )],
        Some(twice.clone()),
    );
    assert_eq!(pick(&elsewhere), format!("worker owner-repeat {x}"));
    // A PR that only names the URL (no Closes #510) is in the state.
    let only_names = |draft: bool| {
        let p = pr(
            552,
            "OPEN",
            &format!("Closes #999\n\nOwner comment: {x}"),
            "t/999-z",
            &[],
            "[]",
        );
        if draft {
            p.replace(r#""isDraft":false"#, r#""isDraft":true"#)
        } else {
            p
        }
    };
    let with552 = |draft: bool, log: Option<String>| {
        let mut c = changes(&["bug"], true, &[], log);
        c[2] = plus("prs.json", &[pr551(true), only_names(draft)]);
        c
    };
    let s552 = item_state(&stdout(&with552(false, None))).unwrap();
    let twice552 = format!(
        "{}{}",
        log_pick(T1, &first, &s552),
        log_pick(T2, &first, &s552)
    );
    assert_eq!(
        pick(&with552(false, Some(twice552.clone()))),
        format!("worker owner-repeat {x}")
    );
    assert_eq!(pick(&with552(true, Some(twice552))), first);
    // Another item with the same state value is not this item.
    let near = format!("{}{}", log_pick(T1, &format!("{first}0"), &s), one);
    assert_eq!(pick(&changes(&["bug"], true, &[], Some(near))), first);
}

/// #680 and #694: an owner issue's pick is `owner-feed`, which has no state and never repeats
/// into an alarm (as the `owner-done` pick, gone since #695, never did).
#[test]
fn step1_repeat_pick_of_an_owner_issue() {
    // #694: an owner issue is an owner-feed pick, which names no item, so it has no state and
    // never turns into an alarm, whatever the log holds: two legacy `worker owner-issue #900`
    // lines with a state, or two `owner-feed` lines.
    let feed = feed_plus(&[feed_issue(900)]);
    let issues = plus("issues.json", &[issue(900, "owner ask", &["human"])]);
    let legacy = "worker owner-issue #900";
    let s = "0123456789abcdef";
    for log in [
        format!(
            "{}{}",
            log_pick("2026-11-29T03:28:00Z", legacy, s),
            log_pick("2026-11-29T03:38:00Z", legacy, s)
        ),
        format!(
            "{}{}",
            log_pick("2026-11-29T03:28:00Z", "owner-feed", ""),
            log_pick("2026-11-29T03:38:00Z", "owner-feed", "")
        ),
    ] {
        let o = run_with(&[feed.clone(), issues.clone(), set("picks.tsv", log)]).unwrap();
        let out = String::from_utf8(o.stdout).unwrap();
        assert!(out.starts_with("owner-feed\n"), "{out}");
        assert!(!out.contains("has state"), "{out}");
        assert!(!out.contains("owner-repeat"), "{out}");
    }
    // Not a step 1 pick: the base picks the Planner, with no state note, whatever the log says.
    let o = run_with(&[set(
        "picks.tsv",
        format!(
            "{}{}",
            log_pick("2026-11-29T03:28:00Z", "planner", ""),
            log_pick("2026-11-29T03:38:00Z", "planner", "")
        ),
    )])
    .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert!(out.starts_with("planner\n"), "{out}");
    assert!(!out.contains("has state"), "{out}");
}

#[test]
fn picks_tsv_not_utf8_exit_1() {
    let dir = fixture_dir(&[]).unwrap();
    fs::write(dir.join("picks.tsv"), b"\xff\xfe\n").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["next-session", "--from", &dir.to_string_lossy()])
        .output()
        .unwrap();
    assert_eq!(
        o.status.code(),
        Some(1),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}

/// #680 for a review body on an agent PR (#694: an owner comment there is an owner-feed pick,
/// which names no item, so the review body is the per-item pick left): the issue the PR closes is a subject (a label change
/// there changes the state), and on a merged PR whose issue is closed (R1.1: the alarm's label
/// parks nothing there) the alarm fires once, then the item is picked as before.
#[test]
fn step1_repeat_pick_of_a_pr_comment() {
    let x = "https://github.com/jacobdam/jpdf3/pull/300#pullrequestreview-5";
    let first = format!("worker owner-comment {x}");
    let feed = feed_plus(&[feed_comment("review", x, "2026-11-29T02:00:00Z")]);
    // #301 replaces the base fixture's (the first match counts), labels `ready` plus `l`.
    let issue301 = |l: &[&str]| {
        let mut all = vec!["ready"];
        all.extend_from_slice(l);
        set("issues.json", format!("[{}]", issue(301, "y", &all)))
    };
    let out =
        |c: &[(&str, Option<String>)]| String::from_utf8(run_with(c).unwrap().stdout).unwrap();
    let s = item_state(&out(&[feed.clone(), issue301(&[])])).expect("a state note");
    let twice = format!(
        "{}{}",
        log_pick("2026-11-29T03:28:00Z", &first, &s),
        log_pick("2026-11-29T03:38:00Z", &first, &s)
    );
    let log = set("picks.tsv", twice.clone());
    assert_eq!(
        pick(&[feed.clone(), issue301(&[]), log.clone()]),
        format!("worker owner-repeat {x}")
    );
    // #301 (closed by PR #300) gets a label: the state changes.
    assert_eq!(
        pick(&[feed.clone(), issue301(&["bug"]), log.clone()]),
        first
    );
    // New owner text on #301, which meets the item only through PR #300: the state changes.
    let more = feed_plus(&[
        feed_comment("review", x, "2026-11-29T02:00:00Z"),
        feed_comment(
            "comment",
            &format!("{ISSUES}301#issuecomment-9"),
            "2026-11-29T04:00:00Z",
        ),
    ]);
    assert_eq!(pick(&[more, issue301(&[]), log]), first);

    // Merged PR #299 (Closes #298, not open): one alarm, then picked as before.
    let y = "https://github.com/jacobdam/jpdf3/pull/299#pullrequestreview-5";
    let first = format!("worker owner-comment {y}");
    let feed = feed_plus(&[feed_comment("review", y, "2026-11-29T02:00:00Z")]);
    let s = item_state(&out(std::slice::from_ref(&feed))).expect("a state note");
    let p = |a: &str| log_pick(a, &first, &s);
    let twice = format!("{}{}", p("2026-11-29T03:28:00Z"), p("2026-11-29T03:38:00Z"));
    assert_eq!(
        pick(&[feed.clone(), set("picks.tsv", twice.clone())]),
        format!("worker owner-repeat {y}")
    );
    let after = format!(
        "{twice}{}{}{}",
        log_pick(
            "2026-11-29T03:44:00Z",
            &format!("worker owner-repeat {y}"),
            &s
        ),
        p("2026-11-29T03:50:00Z"),
        p("2026-11-29T03:56:00Z")
    );
    assert_eq!(pick(&[feed, set("picks.tsv", after)]), first);
}

/// The pick's state (`item_state`) when the pick is `first` and has one; else `None`.
fn state_of(changes: &[(&str, Option<String>)], first: &str) -> Option<String> {
    let out = String::from_utf8(run_with(changes).ok()?.stdout).ok()?;
    out.starts_with(&format!("{first}\n"))
        .then(|| item_state(&out))
        .flatten()
}

/// #689: a route issue's pick (`<type> owner-routed #N`, each of the three types) that repeats
/// with nothing changed turns into `worker owner-repeat #N`, as an owner item's does (#680);
/// a label on the route, a PR closing it, or another item between breaks the row; once the
/// alarm's `owner-todo` is on the route, it is no longer picked.
#[test]
fn step1_repeat_pick_of_a_route_issue() {
    const T1: &str = "2026-11-29T03:28:00Z";
    const T2: &str = "2026-11-29T03:38:00Z";
    let feed = feed_plus(&[feed_comment("comment", ROUTED, FLOOR)]);
    let line = format!("{TAG} w\nOwner instruction: {ROUTED}");
    // The route issue in both inputs (it is open, so `issues.json` lists it with its labels),
    // and `prs` as `prs.json`'s extra entries.
    let changes = |l: &[&str], prs: &[String], log: Option<String>| {
        let mut c = vec![
            feed.clone(),
            works(&[work(52, Some("jacobdam"), &line, l)]),
            plus("issues.json", &[issue(52, "w", l)]),
            plus("prs.json", prs),
        ];
        if let Some(t) = log {
            c.push(set("picks.tsv", t));
        }
        c
    };
    let twice =
        |first: &str, s: &str| format!("{}{}", log_pick(T1, first, s), log_pick(T2, first, s));
    for (l, first) in [
        (&["owner-work"][..], "worker owner-routed #52"),
        (
            &["owner-work", "design"][..],
            "design-technical owner-routed #52",
        ),
        (
            &["owner-work", "design-product", "design"][..],
            "design owner-routed #52",
        ),
    ] {
        let s = state_of(&changes(l, &[], None), first).expect(first);
        let o = run_with(&changes(l, &[], Some(twice(first, &s)))).unwrap();
        let out = String::from_utf8(o.stdout).unwrap();
        assert!(
            out.starts_with("worker owner-repeat #52\n"),
            "{first}: {out}"
        );
        assert!(
            out.contains(&format!(
                "- owner item #52 was picked at {T1} and at {T2} with the same state {s} "
            )),
            "{out}"
        );
        assert!(
            out.contains("- ops/TICK.md §2 rule a (a repeated pick)\n"),
            "{out}"
        );
        assert!(!out.contains("- ops/tick/"), "{out}");
    }

    let first = "worker owner-routed #52";
    let s = state_of(&changes(&["owner-work"], &[], None), first).expect(first);
    // Near misses: a label on the route (a claim), a PR closing it (closed unmerged, so the
    // route is still picked), another pick between, the same state under another route.
    let log = Some(twice(first, &s));
    assert_eq!(
        pick(&changes(&["owner-work", "in-progress"], &[], log.clone())),
        first
    );
    let closed = pr(345, "CLOSED", "Closes #52", "t/52-q", &[], "[]");
    assert_eq!(
        pick(&changes(&["owner-work"], &[closed], log.clone())),
        first
    );
    let between = format!(
        "{}{}{}",
        log_pick(T1, first, &s),
        log_pick("2026-11-29T03:30:00Z", "worker ready #19", ""),
        log_pick(T2, first, &s)
    );
    assert_eq!(pick(&changes(&["owner-work"], &[], Some(between))), first);
    let other = twice("worker owner-routed #53", &s);
    assert_eq!(pick(&changes(&["owner-work"], &[], Some(other))), first);
    // An unrelated PR doesn't change the state.
    let unrelated = pr(700, "OPEN", "Closes #701", "t/701-z", &[], "[]");
    assert_eq!(
        pick(&changes(&["owner-work"], &[unrelated], log.clone())),
        "worker owner-repeat #52"
    );
    // The alarm's label parks the route: neither the route nor an alarm is picked.
    let parked = pick(&changes(&["owner-work", "owner-todo"], &[], log));
    assert!(!parked.contains("#52"), "{parked}");
}

/// #689: a PR route (`worker owner-routed #<PR>`, #686) repeats into `worker owner-repeat
/// #<PR>`; the issue it closes is a subject, so a label there changes the state, and the
/// alarm's `owner-todo` there parks the PR.
#[test]
fn step1_repeat_pick_of_a_pr_route() {
    const T1: &str = "2026-11-29T03:28:00Z";
    const T2: &str = "2026-11-29T03:38:00Z";
    let first = "worker owner-routed #340";
    let changes = |l: &[&str], rollup: &str, log: Option<String>| {
        let mut c = vec![
            feed_plus(&[feed_comment("comment", ROUTED, FLOOR)]),
            set("issues.json", format!("[{}]", issue(301, "f", l))),
            set(
                "prs.json",
                route_line(
                    &format!(
                        "[{}]",
                        pr(340, "OPEN", "Closes #301", "t/301-y", &[], rollup)
                    ),
                    ROUTED,
                ),
            ),
        ];
        if let Some(t) = log {
            c.push(set("picks.tsv", t));
        }
        c
    };
    let s = state_of(&changes(&[], "[]", None), first).expect(first);
    let log = Some(format!(
        "{}{}",
        log_pick(T1, first, &s),
        log_pick(T2, first, &s)
    ));
    assert_eq!(
        pick(&changes(&[], "[]", log.clone())),
        "worker owner-repeat #340"
    );
    // The PR's checks changed (still failing), or a label on #301: picked as before.
    let bad = r#"[{"__typename":"CheckRun","name":"j","conclusion":"FAILURE"}]"#;
    assert_eq!(pick(&changes(&[], bad, log.clone())), first);
    assert_eq!(pick(&changes(&["bug"], "[]", log.clone())), first);
    // The alarm's `owner-todo` on #301 parks the PR.
    let parked = pick(&changes(&["owner-todo"], "[]", log));
    assert!(!parked.contains("#340"), "{parked}");
}

/// An entry of `owner-work.json` (ADR 0020, #685): an open issue with its author (`null` for
/// none), body and labels.
fn work(n: u64, login: Option<&str>, body: &str, l: &[&str]) -> String {
    let author = login.map_or("null".to_owned(), |a| format!(r#"{{"login":{a:?}}}"#));
    format!(
        r#"{{"number":{n},"author":{author},"body":{body:?},"labels":{}}}"#,
        labels(l)
    )
}

fn works(entries: &[String]) -> (&'static str, Option<String>) {
    ("owner-work.json", Some(format!("[{}]", entries.join(","))))
}

/// ADR 0020 Verification, *routes* (#685): a tagged route issue routes the owner comment its
/// line names, so the route is picked instead of the comment; each near miss routes nothing,
/// so the comment keeps its per-item pick.
#[test]
fn step1_owner_routes() {
    let url = format!("{ISSUES}40#issuecomment-123");
    let c = feed_plus(&[feed_comment("comment", &url, FLOOR)]);
    let line = format!("{TAG} work\n\nOwner instruction: {url}\n");
    let with = |w: String| pick(&[c.clone(), works(&[w])]);
    let per_item = format!("owner-feed {url}");
    assert_eq!(pick(std::slice::from_ref(&c)), per_item);
    assert_eq!(
        with(work(52, Some("jacobdam"), &line, &["owner-work"])),
        "worker owner-routed #52"
    );
    assert_eq!(
        with(work(52, Some("jacobdam"), &line, &["owner-work", "design"])),
        "design-technical owner-routed #52"
    );
    assert_eq!(
        with(work(
            52,
            Some("jacobdam"),
            &line,
            &["owner-work", "design-product", "design"]
        )),
        "design owner-routed #52"
    );
    let misses = [
        (
            "a stranger's tagged route",
            work(52, Some("stranger"), &line, &["owner-work"]),
        ),
        ("no author", work(52, None, &line, &["owner-work"])),
        (
            "no owner-work label",
            work(52, Some("jacobdam"), &line, &["human"]),
        ),
        (
            "untagged with the line",
            work(
                52,
                Some("jacobdam"),
                &line.replacen(TAG, "", 1),
                &["owner-work"],
            ),
        ),
        (
            "another URL",
            work(
                52,
                Some("jacobdam"),
                &format!("{TAG} w\nOwner instruction: {ISSUES}40#issuecomment-124"),
                &["owner-work"],
            ),
        ),
        (
            "the URL then a digit",
            work(
                52,
                Some("jacobdam"),
                &format!("{TAG} w\nOwner instruction: {url}4"),
                &["owner-work"],
            ),
        ),
        (
            "the URL mid-line",
            work(
                52,
                Some("jacobdam"),
                &format!("{TAG} w\nsee Owner instruction: {url}"),
                &["owner-work"],
            ),
        ),
    ];
    for (why, w) in misses {
        assert_eq!(with(w), per_item, "{why}");
    }
    // A closed route is not in the open list: the item is unrouted again.
    assert_eq!(pick(&[c.clone(), works(&[])]), per_item, "closed route");
    // Lines naming what is no pending owner comment route nothing: a stranger's comment or a
    // handled one (neither is in the feed), a pre-floor one (base feed), a review body (still
    // picked on its own) and an owner issue's URL (still picked as an owner issue).
    let named = |u: &str| {
        work(
            52,
            Some("jacobdam"),
            &format!("{TAG} w\nOwner instruction: {u}"),
            &["owner-work"],
        )
    };
    assert_eq!(
        pick(&[works(&[named(&format!("{ISSUES}41#issuecomment-9"))])]),
        "planner",
        "not in the feed"
    );
    assert_eq!(
        pick(&[works(&[named(&format!("{ISSUES}31#issuecomment-70"))])]),
        "planner",
        "pre-floor"
    );
    let review = "https://github.com/jacobdam/jpdf3/pull/41#pullrequestreview-9";
    assert_eq!(
        pick(&[
            feed_plus(&[feed_comment("review", review, FLOOR)]),
            works(&[named(review)])
        ]),
        format!("worker owner-comment {review}"),
        "a review body"
    );
    assert_eq!(
        pick(&[
            feed_plus(&[feed_issue(250)]),
            works(&[named(&format!("{ISSUES}250"))])
        ]),
        format!("owner-feed {ISSUES}250"),
        "an owner issue's URL"
    );
    // A routed item is left out of the per-item picks while its route waits: a skip label on
    // the route, or an open PR that links it (green: nothing to do; failing: rule c's PR).
    let routed = work(52, Some("jacobdam"), &line, &["owner-work", "owner-todo"]);
    assert_eq!(with(routed), "planner", "route parked");
    for skip in ["blocked", "deferred"] {
        assert_eq!(
            with(work(52, Some("jacobdam"), &line, &["owner-work", skip])),
            "planner",
            "{skip}"
        );
    }
    let linked = |rollup: &str| {
        pick(&[
            c.clone(),
            works(&[work(52, Some("jacobdam"), &line, &["owner-work"])]),
            plus(
                "prs.json",
                &[pr(320, "OPEN", "x\nCloses #52", "t/52-q", &[], rollup)],
            ),
        ])
    };
    assert_eq!(linked(GREEN), "planner");
    // #686: the route issue's failing PR is picked by step 1 through step 3's own test, as
    // the route (it was step 3's `own-pr` until then).
    assert_eq!(linked("[]"), "worker owner-routed #320");
    // Lowest route first, and a route before an unrouted owner issue elsewhere.
    let url2 = format!("{ISSUES}41#issuecomment-5");
    assert_eq!(
        pick(&[
            feed_plus(&[
                feed_comment("comment", &url, FLOOR),
                feed_comment("comment", &url2, FLOOR),
                feed_issue(250),
            ]),
            works(&[
                work(
                    60,
                    Some("jacobdam"),
                    &format!("{TAG} a\nOwner instruction: {url2}"),
                    &["owner-work"]
                ),
                work(52, Some("jacobdam"), &line, &["owner-work"]),
            ]),
        ]),
        "worker owner-routed #52"
    );
}

/// ADR 0020 Verification, *items* (#685): an untagged owner issue labeled `owner-work` routes
/// itself while it is a pending owner item; a skip label makes it no item, and a done: reply
/// makes it handled.
#[test]
fn step1_owner_issue_routes_itself() {
    let open = |l: &[&str], comments: &str| {
        plus(
            "owner-open.json",
            &[format!(
                r#"{{"number":250,"labels":{},"comments":[{comments}]}}"#,
                labels(l)
            )],
        )
    };
    let run = |l: &[&str], comments: &str| {
        pick(&[
            feed_plus(&[feed_issue(250)]),
            open(l, comments),
            works(&[work(250, Some("jacobdam"), "please do x", l)]),
        ])
    };
    assert_eq!(run(&["owner-work"], ""), "worker owner-routed #250");
    assert_eq!(
        run(&["owner-work", "design"], ""),
        "design-technical owner-routed #250"
    );
    assert_eq!(run(&["owner-work"], &done(250)), "planner", "handled");
    for skip in ["owner-todo", "blocked", "deferred"] {
        assert_eq!(run(&["owner-work", skip], ""), "planner", "{skip}");
    }
    // An unrouted owner comment on the owner issue itself is picked before its route.
    let on250 = format!("{ISSUES}250#issuecomment-9");
    assert_eq!(
        pick(&[
            feed_plus(&[feed_issue(250), feed_comment("comment", &on250, FLOOR)]),
            open(&["owner-work"], ""),
            works(&[work(250, Some("jacobdam"), "please do x", &["owner-work"])]),
        ]),
        format!("owner-feed {on250}")
    );
    // Without the label it is today's owner-issue pick.
    assert_eq!(run(&["human"], ""), format!("owner-feed {ISSUES}250"));
    // Not in the feed (closed, or tagged: data): no item, so no route.
    assert_eq!(
        pick(&[works(&[work(250, Some("jacobdam"), "x", &["owner-work"])])]),
        "planner"
    );
    // The brief loads the issue, its item and its PRs, and notes the routed item.
    let o = run_with(&[
        feed_plus(&[feed_issue(250)]),
        open(&["owner-work"], ""),
        works(&[work(250, Some("jacobdam"), "x", &["owner-work"])]),
    ])
    .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        out.contains(&format!("- gh issue view 250 --comments\n- {ISSUES}250\n")),
        "{out}"
    );
    assert!(
        out.contains(&format!("owner item {ISSUES}250 is routed by #250")),
        "{out}"
    );
}

/// ADR 0020 Verification, *suspension*, issue half (#685): a route is not picked while an
/// unrouted owner item sits on it (`/issues/<n>` as a whole number); that item is picked.
#[test]
fn step1_route_waits_for_an_unrouted_item_on_it() {
    let url = format!("{ISSUES}40#issuecomment-123");
    let line = format!("{TAG} w\nOwner instruction: {url}");
    let on = |u: &str| {
        pick(&[
            feed_plus(&[
                feed_comment("comment", &url, FLOOR),
                feed_comment("comment", u, "2026-11-24T00:00:00Z"),
            ]),
            works(&[work(52, Some("jacobdam"), &line, &["owner-work"])]),
        ])
    };
    let on52 = format!("{ISSUES}52#issuecomment-7");
    assert_eq!(on(&on52), format!("owner-feed {on52}"));
    let review_comment = "https://github.com/jacobdam/jpdf3/pull/52#discussion_r8".to_owned();
    assert_eq!(on(&review_comment), format!("owner-feed {review_comment}"));
    assert_eq!(
        on(&format!("{ISSUES}5#issuecomment-7")),
        "worker owner-routed #52",
        "#5"
    );
    assert_eq!(
        on(&format!("{ISSUES}520#issuecomment-7")),
        "worker owner-routed #52",
        "#520"
    );
    // Handled (out of the feed): the route is picked again.
    assert_eq!(
        pick(&[
            feed_plus(&[feed_comment("comment", &url, FLOOR)]),
            works(&[work(52, Some("jacobdam"), &line, &["owner-work"])]),
        ]),
        "worker owner-routed #52"
    );
}

#[test]
fn step1_owner_work_malformed_exit_1() {
    for bad in [
        "{}".to_owned(),
        r#"[{"number":52,"body":"x","labels":[]}]"#.to_owned(),
        r#"[{"number":52,"author":{"login":"jacobdam"},"labels":[]}]"#.to_owned(),
        r#"[{"number":"52","author":null,"body":"x","labels":[]}]"#.to_owned(),
        r#"[{"number":52,"author":null,"body":"x","labels":{}}]"#.to_owned(),
        r#"[{"number":52,"author":null,"body":"x","labels":[{"name":1}]}]"#.to_owned(),
        r#"[{"number":52,"author":null,"body":"x","labels":[{}]}]"#.to_owned(),
        r#"[{"number":52,"author":null,"body":"x"}]"#.to_owned(),
        r#"[{"number":52,"author":{},"body":"x","labels":[]}]"#.to_owned(),
        r#"[{"number":52,"author":{"login":7},"body":"x","labels":[]}]"#.to_owned(),
        r#"[{"number":52,"author":null,"body":null,"labels":[]}]"#.to_owned(),
    ] {
        let o = run_with(&[("owner-work.json", Some(bad.clone()))]).unwrap();
        assert_eq!(o.status.code(), Some(1), "{bad}");
    }
    let o = run_with(&[("owner-work.json", None)]).unwrap();
    assert_eq!(o.status.code(), Some(1), "missing file");
}

/// #685 R1.1: a route line naming an owner `/approve` that step 3's window term counts routes
/// nothing (step 3 picks the design PR); one that doesn't count (given before the review it
/// would cover) is a routable comment, so the route is picked.
#[test]
fn step1_route_line_naming_a_counted_approve_routes_nothing() {
    let ready = design_ready(&[(320, &[REVIEW_AT])]);
    let issue_todo = plus(
        "issues.json",
        &[issue(321, "adr", &["design", "owner-todo"])],
    );
    let fresh = design_pr(320, REVIEW_AT, &reviewed(REVIEW_AT), &[]);
    let route = works(&[work(
        52,
        Some("jacobdam"),
        &format!("{TAG} w\nOwner instruction: {APPROVE_URL}"),
        &["owner-work"],
    )]);
    let on = |at: &str| {
        pick(&[
            with_pr(&fresh),
            ready.clone(),
            issue_todo.clone(),
            holds(&[(320, &[comment("jacobdam", "/approve", at, APPROVE_URL)])]),
            feed_plus(&[feed_comment("comment", APPROVE_URL, at)]),
            route.clone(),
        ])
    };
    assert_eq!(on(AFTER_REVIEW), "worker design-window #320");
    assert_eq!(on(BEFORE_REVIEW), "worker owner-routed #52");
}

/// The owner comment that step 1's PR-route tests route (ADR 0020, #686).
const ROUTED: &str = "https://github.com/jacobdam/jpdf3/issues/40#issuecomment-123";

/// The same `prs.json` text with the line `Owner instruction: <url>` added to the body of its
/// first PR (the body is followed by `headRefName` in `raw_pr`'s object).
fn route_line(prs_json: &str, url: &str) -> String {
    let key = r#"","headRefName":"#;
    assert!(prs_json.contains(key), "no body: {prs_json}");
    prs_json.replacen(
        key,
        &format!(r#"\nOwner instruction: {url}","headRefName":"#),
        1,
    )
}

/// ADR 0020 Verification, *routed PRs* (#686): `changes` (whose `prs.json` lists PR `n`
/// first) rerun with that PR routing ROUTED, and ROUTED in the feed, picks `worker
/// owner-routed #n` exactly when the plain run picks `worker own-pr #n`, and otherwise what
/// the plain run picks (the routed comment is no per-item pick). Returns the plain pick.
fn same_as_step3(changes: &[(&'static str, Option<String>)], n: u64) -> String {
    let plain = pick(changes);
    let mut routed: Vec<(&str, Option<String>)> = changes
        .iter()
        .map(|(k, v)| {
            let v = if *k == "prs.json" {
                // A missing text is empty, which the assertion below rejects.
                let t = v.as_deref().unwrap_or_default();
                assert!(
                    t.starts_with(&format!(r#"[{{"number":{n},"#)),
                    "PR #{n} first: {t}"
                );
                Some(route_line(t, ROUTED))
            } else {
                v.clone()
            };
            (*k, v)
        })
        .collect();
    assert!(changes.iter().all(|(k, _)| *k != "feed.jsonl"));
    routed.push(feed_plus(&[feed_comment("comment", ROUTED, FLOOR)]));
    let want = plain.replace(
        &format!("worker own-pr #{n}"),
        &format!("worker owner-routed #{n}"),
    );
    assert_eq!(pick(&routed), want, "plain run picked {plain:?}");
    plain
}

#[test]
fn step1_routed_prs_follow_step3() {
    let merged = pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]");
    let green300 = pr(300, "OPEN", "Closes #301", "t/301-y", &[], GREEN);
    let list = |p: String| set("prs.json", format!("[{p},{green300},{merged}]"));
    let p340 =
        |rollup: &str, l: &[&str], branch: &str| pr(340, "OPEN", "Closes #301", branch, l, rollup);
    let one = |p: String| same_as_step3(&[list(p)], 340);
    let own = "worker own-pr #340";
    // Green: no pick. Failing (no checks, a failing check, no ai-review), or conflicting.
    assert_eq!(one(p340(GREEN, &[], "t/301-y")), "planner");
    assert_eq!(one(p340("null", &[], "t/301-y")), own);
    assert_eq!(one(p340("[]", &[], "t/301-y")), own);
    let bad = r#"[{"__typename":"StatusContext","context":"ai-review","state":"SUCCESS"},{"__typename":"CheckRun","name":"j","conclusion":"FAILURE"}]"#;
    assert_eq!(one(p340(bad, &[], "t/301-y")), own);
    let conflict = set_mergeable(&p340(GREEN, &[], "t/301-y"), r#""CONFLICTING""#);
    assert_eq!(one(conflict), own);
    // A skip label on the PR, `needs-design`, an `owner/` branch: no pick by either step.
    for l in ["owner-todo", "blocked", "deferred"] {
        assert_eq!(one(p340("[]", &[l], "t/301-y")), "planner", "{l}");
    }
    assert_ne!(one(p340("[]", &["needs-design"], "t/301-y")), own);
    assert_ne!(one(p340("[]", &[], "owner/x")), own);
    // Held: no pick.
    let held = same_as_step3(
        &[
            list(p340("[]", &[], "t/301-y")),
            holds(&[(340, &[cmd("jacobdam", "/hold", "2026-11-24T01:00:00Z")])]),
        ],
        340,
    );
    assert_eq!(held, "planner");
    // A skip label on the issue it closes parks both steps; removed, one pick (the route).
    for l in ["owner-todo", "blocked", "deferred"] {
        let parked = set("issues.json", format!("[{}]", issue(301, "f", &[l])));
        assert_eq!(
            same_as_step3(&[list(p340("[]", &[], "t/301-y")), parked], 340),
            "planner",
            "{l} on #301"
        );
    }
    let unparked = set("issues.json", format!("[{}]", issue(301, "f", &[])));
    assert_eq!(
        same_as_step3(&[list(p340("[]", &[], "t/301-y")), unparked], 340),
        own
    );
    // Lowest number first among failing PRs, whatever their routes: PR #339 isn't routed and
    // goes first in step 3; routed #340 goes first in step 1.
    let two = set(
        "prs.json",
        format!(
            "[{},{},{merged}]",
            route_line(&p340("[]", &[], "t/301-y"), ROUTED),
            pr(339, "OPEN", "", "t/1-a", &[], "[]")
        ),
    );
    assert_eq!(
        pick(&[
            two.clone(),
            feed_plus(&[feed_comment("comment", ROUTED, FLOOR)])
        ]),
        "worker owner-routed #340"
    );
    assert_eq!(pick(&[two]), "worker own-pr #339", "ROUTED not in the feed");
}

#[test]
fn step1_route_issue_prs() {
    let merged = pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]");
    let line = format!("{TAG} w\nOwner instruction: {ROUTED}");
    let route = |l: &[&str]| works(&[work(52, Some("jacobdam"), &line, l)]);
    let feed = feed_plus(&[feed_comment("comment", ROUTED, FLOOR)]);
    let linking = |rollup: &str| {
        plus(
            "prs.json",
            &[pr(340, "OPEN", "x\nCloses #52", "t/52-q", &[], rollup)],
        )
    };
    let red = set(
        "runs.json",
        format!(
            "[{},{}]",
            run_entry(20, "completed", "failure", "push"),
            run_entry(10, "completed", "success", "push")
        ),
    );
    // A failing PR that links an open route issue: picked as the route, ahead of main red.
    assert_eq!(
        pick(&[
            feed.clone(),
            route(&["owner-work"]),
            linking("[]"),
            red.clone()
        ]),
        "worker owner-routed #340"
    );
    // The same PR green: no pick; main red is next.
    assert_eq!(
        pick(&[
            feed.clone(),
            route(&["owner-work"]),
            linking(GREEN),
            red.clone()
        ]),
        "worker main-red run 20"
    );
    // The route issue labeled `owner-todo` (it is an open issue, so issues.json has it too):
    // neither the route issue nor its failing PR is picked, and the comment stays routed.
    assert_eq!(
        pick(&[
            feed.clone(),
            route(&["owner-work", "owner-todo"]),
            linking("[]"),
            plus(
                "issues.json",
                &[issue(52, "w", &["owner-work", "owner-todo"])]
            ),
        ]),
        "planner"
    );
    // An untagged owner issue labeled `owner-work` as the route issue: the same.
    let owner_issue = |rollup: &str| {
        pick(&[
            feed_plus(&[feed_issue(250)]),
            plus(
                "owner-open.json",
                &[format!(
                    r#"{{"number":250,"labels":{},"comments":[]}}"#,
                    labels(&["owner-work"])
                )],
            ),
            works(&[work(250, Some("jacobdam"), "please do x", &["owner-work"])]),
            plus(
                "prs.json",
                &[pr(341, "OPEN", "Closes #250", "t/250-q", &[], rollup)],
            ),
            red.clone(),
        ])
    };
    assert_eq!(owner_issue("[]"), "worker owner-routed #341");
    assert_eq!(owner_issue(GREEN), "worker main-red run 20");
    // A PR linking an issue that is no route (no owner-work label) is step 3's, after main red.
    assert_eq!(
        pick(&[feed.clone(), route(&["human"]), linking("[]"), red]),
        format!("owner-feed {ROUTED}"),
        "no route: the comment keeps its pick"
    );
    // Routes by number: an unlinked route issue #52 before failing routed PR #340, and a
    // failing routed PR #340 before an unlinked route issue #400.
    let url2 = format!("{ISSUES}41#issuecomment-5");
    let both = |issue_n: u64| {
        pick(&[
            feed_plus(&[
                feed_comment("comment", ROUTED, FLOOR),
                feed_comment("comment", &url2, FLOOR),
            ]),
            works(&[work(
                issue_n,
                Some("jacobdam"),
                &format!("{TAG} a\nOwner instruction: {url2}"),
                &["owner-work"],
            )]),
            set(
                "prs.json",
                format!(
                    "[{},{merged}]",
                    route_line(
                        &pr(340, "OPEN", "Closes #301", "t/301-y", &[], "[]"),
                        ROUTED
                    )
                ),
            ),
        ])
    };
    assert_eq!(both(52), "worker owner-routed #52");
    assert_eq!(both(400), "worker owner-routed #340");
    // The brief: the PR's own load list, then the item, and a note per routed item.
    let o = run_with(&[
        feed,
        set(
            "prs.json",
            format!(
                "[{},{merged}]",
                route_line(
                    &pr(340, "OPEN", "Closes #301", "t/301-y", &[], "[]"),
                    ROUTED
                )
            ),
        ),
    ])
    .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        out.contains(&format!(
            "- gh pr view 340 --comments\n- gh pr checks 340\n- gh issue view 301 --comments\n- {ROUTED}\n"
        )),
        "{out}"
    );
    assert!(
        out.contains(&format!("owner item {ROUTED} is routed by PR #340")),
        "{out}"
    );
    // #686 R1.6: a PR that is a route only by linking route issue #52 loads #52's item too.
    let o = run_with(&[
        feed_plus(&[feed_comment("comment", ROUTED, FLOOR)]),
        works(&[work(52, Some("jacobdam"), &line, &["owner-work"])]),
        linking("[]"),
    ])
    .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        out.contains(&format!(
            "- gh pr view 340 --comments\n- gh pr checks 340\n- gh issue view 52 --comments\n- {ROUTED}\n"
        )),
        "{out}"
    );
    // #686 R2.1: with its own line for #52's item too, the PR loads that item once.
    let o = run_with(&[
        feed_plus(&[feed_comment("comment", ROUTED, FLOOR)]),
        works(&[work(52, Some("jacobdam"), &line, &["owner-work"])]),
        plus(
            "prs.json",
            &[route_line(
                &pr(340, "OPEN", "x\nCloses #52", "t/52-q", &[], "[]"),
                ROUTED,
            )],
        ),
    ])
    .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.starts_with("worker owner-routed #340\n"), "{out}");
    assert_eq!(out.matches(&format!("- {ROUTED}\n")).count(), 1, "{out}");
}

/// #906: an issue a later `Closes #N` line of an open agent PR names is linked by it, in each
/// link test (a route issue, its brief and an item sitting on it; a closed and an open owner
/// issue; a ready issue; the status's in-progress line); near misses: the line in lowercase, a
/// longer number, the PR closed.
#[test]
fn links_every_closes_line() {
    let second = |n: u64, state: &str, line: &str, rollup: &str| {
        plus(
            "prs.json",
            &[pr(
                340,
                state,
                &format!("Closes #9\n{line}{n}"),
                "t/9-q",
                &[],
                rollup,
            )],
        )
    };
    // A route issue (#903's case, #901): linked by a green PR's second line, not picked.
    let line = format!("{TAG} w\nOwner instruction: {ROUTED}");
    let route = || {
        [
            feed_plus(&[feed_comment("comment", ROUTED, FLOOR)]),
            works(&[work(52, Some("jacobdam"), &line, &["owner-work"])]),
        ]
    };
    let with_route = |pr: (&'static str, Option<String>)| {
        let mut c = route().to_vec();
        c.push(pr);
        pick(&c)
    };
    assert_eq!(with_route(second(52, "OPEN", "Closes #", GREEN)), "planner");
    // Failing, it is the route's PR, picked as the route; its brief loads the route issue and
    // its item after the PR's own list (R1.1, R1.3); a line naming #53, no route, adds no view
    // of #53 (R2.1).
    assert_eq!(
        with_route(second(52, "OPEN", "Closes #", "[]")),
        "worker owner-routed #340"
    );
    let mut c = route().to_vec();
    c.push(second(52, "OPEN", "Closes #53\nCloses #", "[]"));
    let out = brief(&c);
    assert!(
        out.contains(&format!(
            "- gh pr view 340 --comments\n- gh pr checks 340\n- gh issue view 9 --comments\n- gh issue view 52 --comments\n- {ROUTED}\n"
        )),
        "{out}"
    );
    assert!(!out.contains("gh issue view 53"), "{out}");
    // An unrouted owner comment on route #52 sits on it: the owner feed goes first, at once
    // though the comment is fresh (it suspends the route, R1.2).
    let on52 = format!("{ISSUES}52#issuecomment-77");
    let sitting = |on: &str| {
        pick(&[
            feed_plus(&[
                feed_comment("comment", ROUTED, FLOOR),
                feed_comment("comment", on, &ago(0)),
            ]),
            works(&[work(52, Some("jacobdam"), &line, &["owner-work"])]),
            second(52, "OPEN", "Closes #", "[]"),
        ])
    };
    assert_eq!(sitting(&on52), format!("owner-feed {on52}"));
    // Near miss: a comment on #53 sits on neither, so the route PR is picked.
    let on53 = format!("{ISSUES}53#issuecomment-77");
    assert_eq!(sitting(&on53), "worker owner-routed #340");
    for (state, l, n) in [
        ("OPEN", "closes #", 52),
        ("OPEN", "Closes #", 520),
        ("CLOSED", "Closes #", 52),
    ] {
        assert_eq!(
            with_route(second(n, state, l, GREEN)),
            "worker owner-routed #52",
            "{state} {l}{n}"
        );
    }
    // A closed owner issue owing its done: waits while a PR's second line links it.
    let closed = set(
        "owner-closed.json",
        format!(
            r#"[{{"number":173,"body":"b","labels":{},"comments":[]}}]"#,
            labels(&["owner-work"])
        ),
    );
    let feed173 = format!("owner-feed {ISSUES}173");
    assert_eq!(
        pick(&[closed.clone(), second(173, "OPEN", "Closes #", GREEN)]),
        "planner"
    );
    for (state, l, n) in [
        ("OPEN", "closes #", 173),
        ("OPEN", "Closes #", 1730),
        ("CLOSED", "Closes #", 173),
    ] {
        assert_eq!(
            pick(&[closed.clone(), second(n, state, l, GREEN)]),
            feed173,
            "{state} {l}{n}"
        );
    }
    // A ready issue: in flight while a PR's second line links it.
    let ready701 = plus("issues.json", &[ready(701, "M0", &[], "")]);
    assert_eq!(
        pick(&[ready701.clone(), second(701, "OPEN", "Closes #", GREEN)]),
        "planner"
    );
    for (state, l, n) in [
        ("OPEN", "closes #", 701),
        ("OPEN", "Closes #", 7010),
        ("CLOSED", "Closes #", 701),
    ] {
        assert_eq!(
            pick(&[ready701.clone(), second(n, state, l, GREEN)]),
            "worker ready #701",
            "{state} {l}{n}"
        );
    }
    // An open owner issue: in flight (not pending) while a PR's second line links it.
    let owner_issue = |pr: (&'static str, Option<String>)| {
        pick(&[
            feed_plus(&[feed_issue(250)]),
            plus(
                "owner-open.json",
                &[r#"{"number":250,"labels":[],"comments":[]}"#.to_owned()],
            ),
            pr,
        ])
    };
    assert_eq!(
        owner_issue(second(250, "OPEN", "Closes #", GREEN)),
        "planner"
    );
    for (state, l, n) in [
        ("OPEN", "closes #", 250),
        ("OPEN", "Closes #", 2500),
        ("CLOSED", "Closes #", 250),
    ] {
        assert_eq!(
            owner_issue(second(n, state, l, GREEN)),
            format!("owner-feed {ISSUES}250"),
            "{state} {l}{n}"
        );
    }
    // The status names the PR by an in-progress issue that its second line closes.
    let claimed = plus("issues.json", &[issue(312, "claimed", &["in-progress"])]);
    let out = status_of(&[claimed.clone(), second(312, "OPEN", "Closes #", GREEN)]);
    assert!(
        out.contains("- #312 in-progress: claimed (PR #340)\n"),
        "{out}"
    );
    let out = status_of(&[claimed, second(312, "OPEN", "closes #", GREEN)]);
    assert!(
        out.contains("- #312 in-progress: claimed (no open agent PR closes it)\n"),
        "{out}"
    );
}

/// ADR 0020 Verification, *routed PRs*: a routed design PR in its window, not a draft and
/// failing after the rework route, its issue with the window's `owner-todo`: picked; the same
/// PR as a draft: no pick by step 1 or step 3.
#[test]
fn step1_routed_design_pr_in_its_window() {
    let on = |p: String| {
        same_as_step3(
            &[
                set("prs.json", format!("[{p}]")),
                design_ready(&[(320, &[])]),
                plus(
                    "issues.json",
                    &[issue(321, "adr", &["design", "owner-todo"])],
                ),
            ],
            320,
        )
    };
    let unreviewed = design_pr(320, EARLY, "[]", &[]);
    assert_eq!(on(unreviewed.clone()), "worker own-pr #320");
    let draft = unreviewed.replace(r#""isDraft":false"#, r#""isDraft":true"#);
    assert_ne!(on(draft), "worker own-pr #320");
}

/// ADR 0020 Verification, *suspension*, PR half (#686): a routed PR is not picked while an
/// unrouted owner item sits on it, or on the route issue it links; that item is picked.
#[test]
fn step1_routed_pr_waits_for_an_unrouted_item_on_it() {
    // #694: the feed kind of a fixture URL (an inline review comment is `review_comment`).
    let kind = |u: &str| {
        if u.contains("#discussion_r") {
            "review_comment"
        } else {
            "comment"
        }
    };
    let merged = pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]");
    let prs = |rollup: &str, extra_line: &str| {
        set(
            "prs.json",
            format!(
                "[{},{merged}]",
                route_line(
                    &pr(
                        340,
                        "OPEN",
                        &format!("Closes #52{extra_line}"),
                        "t/52-q",
                        &[],
                        rollup
                    ),
                    ROUTED
                )
            ),
        )
    };
    let on = |u: &str, rollup: &str, extra_line: &str| {
        pick(&[
            feed_plus(&[
                feed_comment("comment", ROUTED, FLOOR),
                feed_comment(kind(u), u, &ago(0)),
            ]),
            prs(rollup, extra_line),
        ])
    };
    let routed = "worker owner-routed #340";
    // What the fixture picks with the PR green and no unrouted item: no step 1 pick.
    let green_none = pick(&[
        feed_plus(&[feed_comment("comment", ROUTED, FLOOR)]),
        prs(GREEN, ""),
    ]);
    assert!(!green_none.contains("owner"), "{green_none}");
    for u in [
        "https://github.com/jacobdam/jpdf3/pull/340#issuecomment-7",
        "https://github.com/jacobdam/jpdf3/pull/340#discussion_r8",
    ] {
        // #694: a fresh comment on a failing routed PR suspends its pick: at once.
        assert_eq!(on(u, "[]", ""), format!("owner-feed {u}"));
        // On a green routed PR (not picked anyway) it waits for the quiet period, then is
        // picked by it.
        assert_eq!(on(u, GREEN, ""), green_none);
        assert_eq!(
            pick(&[
                feed_plus(&[
                    feed_comment("comment", ROUTED, FLOOR),
                    feed_comment(kind(u), u, &ago(600)),
                ]),
                prs(GREEN, ""),
            ]),
            format!("owner-feed {u}")
        );
    }
    for u in [
        "https://github.com/jacobdam/jpdf3/pull/34#issuecomment-7",
        "https://github.com/jacobdam/jpdf3/pull/3400#issuecomment-7",
    ] {
        assert_eq!(on(u, "[]", ""), routed, "{u}");
    }
    // A comment on the route issue #52 that the failing PR links: picked first; once routed
    // into the PR's body, the PR is picked as the route, and no new route issue exists.
    let line = format!("{TAG} w\nOwner instruction: {ROUTED}");
    let on52 = format!("{ISSUES}52#issuecomment-9");
    let with_route_on = |rollup: &str, extra_line: &str| {
        pick(&[
            feed_plus(&[
                feed_comment("comment", ROUTED, FLOOR),
                feed_comment("comment", &on52, &ago(0)),
            ]),
            works(&[work(52, Some("jacobdam"), &line, &["owner-work"])]),
            prs(rollup, extra_line),
        ])
    };
    let with_route = |extra_line: &str| with_route_on("[]", extra_line);
    // #694: fresh, so picked at once only because the failing linking PR would be picked.
    assert_eq!(with_route(""), format!("owner-feed {on52}"));
    // The linking PR green (#694 R1.2): neither the route issue (linked) nor the PR (green) is
    // picked, so the comment waits for the quiet period.
    assert_eq!(with_route_on(GREEN, ""), green_none);
    assert_eq!(with_route(&format!("\nOwner instruction: {on52}")), routed);
    // The same comment on #52 while #52 is no route issue: the PR doesn't link a route, so it
    // waits for nothing on #52.
    assert_eq!(on(&on52, "[]", ""), routed);
    // Handled (out of the feed): the PR is picked again (#686 R1.3).
    assert_eq!(
        pick(&[
            feed_plus(&[feed_comment("comment", ROUTED, FLOOR)]),
            prs("[]", "")
        ]),
        routed
    );
    // #686 R1.3: a comment on route issue #321, labeled `owner-todo` (its window's), whose linking
    // design PR #320 is in its window, not a draft and failing: the comment is picked at once;
    // without it, the PR is picked as the route (step 3's #372 exception, shared).
    let on321 = format!("{ISSUES}321#issuecomment-9");
    let design = |extra: &[String]| {
        let mut f = vec![feed_comment("comment", ROUTED, FLOOR)];
        f.extend_from_slice(extra);
        pick(&[
            feed_plus(&f),
            works(&[work(
                321,
                Some("jacobdam"),
                &line,
                &["owner-work", "design"],
            )]),
            plus(
                "issues.json",
                &[issue(321, "adr", &["owner-work", "design", "owner-todo"])],
            ),
            with_pr(&design_pr(320, EARLY, "[]", &[])),
            design_ready(&[(320, &[])]),
        ])
    };
    assert_eq!(design(&[]), "worker owner-routed #320");
    assert_eq!(
        design(&[feed_comment("comment", &on321, &ago(0))]),
        format!("owner-feed {on321}")
    );
}

/// ADR 0020 Verification, *review bodies* (#687, invariant 5): a pending owner review body is
/// step 1's first pick, ahead of the routes, owner issues and older comments elsewhere, unless
/// an older pending owner comment sits on the same PR (its URL's number is the PR's, or the
/// issue the agent PR links): then that comment is picked, and the review waits.
#[test]
fn step1_review_bodies_first() {
    let review = "https://github.com/jacobdam/jpdf3/pull/41#pullrequestreview-9";
    const AT: &str = "2026-11-24T00:00:00Z";
    const BEFORE: &str = "2026-11-23T12:00:00Z";
    const AFTER: &str = "2026-11-24T12:00:00Z";
    let r = || feed_comment("review", review, AT);
    let picked = format!("worker owner-comment {review}");
    // PR #41 is an agent PR that links #60 and is green, so it holds nothing by itself.
    let p41 = |body: &str, rollup: &str| {
        plus(
            "prs.json",
            &[pr(
                41,
                "OPEN",
                &format!("Closes #60{body}"),
                "t/60-a",
                &[],
                rollup,
            )],
        )
    };
    assert_eq!(pick(&[feed_plus(&[r()]), p41("", GREEN)]), picked);
    assert_eq!(
        pick(&[feed_plus(&[feed_comment(
            "review",
            review,
            "2026-11-22T23:59:59Z"
        )])]),
        "planner",
        "pre-floor"
    );
    // Ahead of an owner issue (step 1's old order put the issue first).
    assert_eq!(
        pick(&[feed_plus(&[feed_issue(250), r()]), p41("", GREEN)]),
        picked
    );
    // Ahead of a route issue (#685 put routes first until this task).
    let line = format!("{TAG} w\nOwner instruction: {ROUTED}");
    assert_eq!(
        pick(&[
            feed_plus(&[feed_comment("comment", ROUTED, FLOOR), r()]),
            works(&[work(52, Some("jacobdam"), &line, &["owner-work"])]),
            p41("", GREEN),
        ]),
        picked
    );
    assert_eq!(
        pick(&[
            feed_plus(&[feed_comment("comment", ROUTED, FLOOR)]),
            works(&[work(52, Some("jacobdam"), &line, &["owner-work"])]),
        ]),
        "worker owner-routed #52",
        "no review: the route"
    );
    // On a failing routed PR: the review, not the route.
    assert_eq!(
        pick(&[
            feed_plus(&[feed_comment("comment", ROUTED, FLOOR), r()]),
            set(
                "prs.json",
                format!(
                    "[{}]",
                    route_line(&pr(41, "OPEN", "Closes #60", "t/60-a", &[], "[]"), ROUTED)
                )
            ),
        ]),
        picked
    );
    // Named by the body of an open agent PR: green holds it, failing doesn't.
    let named = format!("\nOwner instruction: {review}");
    assert_eq!(pick(&[feed_plus(&[r()]), p41(&named, GREEN)]), "planner");
    assert_eq!(pick(&[feed_plus(&[r()]), p41(&named, "[]")]), picked);
    // Older owner text on PR #41 or on #60 (the issue it links) goes first; on another PR, on
    // #4 or #410 (no number match), or newer, the review goes first.
    let with = |u: &str, at: &str| {
        pick(&[
            feed_plus(&[feed_comment("comment", u, at), r()]),
            p41("", GREEN),
        ])
    };
    for u in [
        "https://github.com/jacobdam/jpdf3/pull/41#issuecomment-7",
        "https://github.com/jacobdam/jpdf3/pull/41#discussion_r8",
        "https://github.com/jacobdam/jpdf3/issues/60#issuecomment-7",
    ] {
        assert_eq!(with(u, BEFORE), format!("owner-feed {u}"), "{u}");
        assert_eq!(with(u, AFTER), picked, "newer {u}");
        assert_eq!(with(u, "2026-11-22T23:59:59Z"), picked, "pre-floor {u}");
    }
    for u in [
        "https://github.com/jacobdam/jpdf3/pull/42#issuecomment-7",
        "https://github.com/jacobdam/jpdf3/issues/61#issuecomment-7",
        "https://github.com/jacobdam/jpdf3/pull/4#issuecomment-7",
        "https://github.com/jacobdam/jpdf3/pull/410#issuecomment-7",
        "https://github.com/jacobdam/jpdf3/issues/6#issuecomment-7",
    ] {
        assert_eq!(with(u, BEFORE), picked, "{u}");
    }
    // The same second: step 1's comment order breaks the tie by URL, and `…/issues/60#…`
    // sorts before the review's `…/pull/41#…`, so the comment goes first.
    let tie = "https://github.com/jacobdam/jpdf3/issues/60#issuecomment-7";
    assert_eq!(with(tie, AT), format!("owner-feed {tie}"));
    // Without PR #41 in prs.json (an owner PR, say), #60 is no subject of the review.
    assert_eq!(
        pick(&[feed_plus(&[feed_comment("comment", tie, BEFORE), r()])]),
        picked,
        "no agent PR #41"
    );
    // R1.1: still, an older comment on `/pull/41` itself holds it back.
    let on41 = "https://github.com/jacobdam/jpdf3/pull/41#issuecomment-7";
    assert_eq!(
        pick(&[feed_plus(&[feed_comment("comment", on41, BEFORE), r()])]),
        format!("owner-feed {on41}"),
        "no agent PR #41, a comment on /pull/41"
    );
    // R1.3: the pending owner issue #60 that failing PR #41 closes has no time in the feed,
    // so it doesn't hold the review back (the review's session reads #60 as the PR's issue).
    assert_eq!(
        pick(&[feed_plus(&[feed_issue(60), r()]), p41("", "[]")]),
        picked,
        "owner issue #60"
    );
    assert_eq!(
        pick(&[feed_plus(&[feed_issue(60)]), p41("", "[]")]),
        format!("owner-feed {ISSUES}60"),
        "owner issue #60 without the review"
    );
    // The older comment once routed (a route issue's line) or held by a green PR: the review.
    let older = "https://github.com/jacobdam/jpdf3/pull/41#issuecomment-7";
    let routes_older = format!("{TAG} w\nOwner instruction: {older}");
    assert_eq!(
        pick(&[
            feed_plus(&[feed_comment("comment", older, BEFORE), r()]),
            works(&[work(
                70,
                Some("jacobdam"),
                &routes_older,
                &["owner-work", "owner-todo"]
            )]),
            p41("", GREEN),
        ]),
        picked,
        "older comment routed"
    );
    assert_eq!(
        pick(&[
            feed_plus(&[feed_comment("comment", older, BEFORE), r()]),
            plus(
                "prs.json",
                &[
                    pr(41, "OPEN", "Closes #60", "t/60-a", &[], GREEN),
                    pr(
                        43,
                        "OPEN",
                        &format!("x\nOwner comment: {older}"),
                        "t/9-b",
                        &[],
                        GREEN
                    ),
                ],
            ),
        ]),
        picked,
        "older comment in flight"
    );
    // The oldest of two reviews first; its own PR's older text, not the other's.
    let review2 = "https://github.com/jacobdam/jpdf3/pull/42#pullrequestreview-3";
    assert_eq!(
        pick(&[
            feed_plus(&[
                feed_comment("review", review2, AFTER),
                feed_comment(
                    "comment",
                    "https://github.com/jacobdam/jpdf3/pull/42#issuecomment-1",
                    BEFORE
                ),
                r(),
            ]),
            p41("", GREEN),
        ]),
        picked
    );
    // The brief notes the waiting review.
    let o = run_with(&[
        feed_plus(&[feed_comment("comment", older, BEFORE), r()]),
        p41("", GREEN),
    ])
    .unwrap();
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(
        out.contains(&format!(
            "- owner item {review} waits behind the older {older} on PR #41 (ADR 0020 invariant 5): a review is worked only after the older owner text on its PR\n"
        )),
        "{out}"
    );
}

/// An ISO time `secs` seconds before `NOW` (GitHub's form), for the owner feed's time terms.
fn ago(secs: i64) -> String {
    let t = NOW.saturating_sub(secs);
    let day = t.div_euclid(86_400);
    let s = t.rem_euclid(86_400);
    // NOW is 2026-11-24T06:00:00Z; every caller stays within that day.
    assert_eq!(day, NOW.div_euclid(86_400), "ago({secs}) leaves 2026-11-24");
    format!(
        "2026-11-24T{:02}:{:02}:{:02}Z",
        s / 3600,
        s % 3600 / 60,
        s % 60
    )
}

/// The whole brief of a run that must exit 0.
fn brief(changes: &[(&str, Option<String>)]) -> String {
    match run_with(changes) {
        Err(e) => format!("io error: {e}"),
        Ok(o) => {
            assert_eq!(
                o.status.code(),
                Some(0),
                "{}",
                String::from_utf8_lossy(&o.stderr)
            );
            String::from_utf8_lossy(&o.stdout).into_owned()
        }
    }
}

/// ADR 0020 Verification, *the pick* (#694): the owner feed's quiet period (the newest unrouted
/// comment at least 10 minutes old), its trickle bound (the oldest at least 60), owner issues at
/// once, and the waiting notes; each at its exact boundary.
#[test]
fn step1_owner_feed_quiet_period_and_trickle_bound() {
    let a = format!("{ISSUES}40#issuecomment-1");
    let b = format!("{ISSUES}41#issuecomment-2");
    let two = |old: i64, new: i64| {
        feed_plus(&[
            feed_comment("comment", &a, &ago(old)),
            feed_comment("comment", &b, &ago(new)),
        ])
    };
    let both = format!("owner-feed {a} {b}");
    // The quiet period: 10:00 picks, 9:59 waits (the oldest under 60 minutes).
    assert_eq!(pick(&[two(1800, 600)]), both, "10:00");
    assert_eq!(pick(&[two(1800, 599)]), "planner", "9:59");
    // The trickle bound: the oldest at 60:00 picks though the newest is fresh; 59:59 waits.
    assert_eq!(pick(&[two(3600, 0)]), both, "60:00");
    assert_eq!(pick(&[two(3599, 0)]), "planner", "59:59");
    // One comment is both the newest and the oldest.
    let one = |at: i64| feed_plus(&[feed_comment("comment", &a, &ago(at))]);
    assert_eq!(pick(&[one(600)]), format!("owner-feed {a}"));
    assert_eq!(pick(&[one(599)]), "planner");
    // A comment from the future (clock skew) waits too.
    assert_eq!(pick(&[one(-60)]), "planner");
    // Waiting: a note per item, and nothing in step 1.
    let out = brief(&[two(1800, 599)]);
    assert!(out.starts_with("planner\n"), "{out}");
    for (u, at) in [(&a, ago(1800)), (&b, ago(599))] {
        assert!(
            out.contains(&format!(
                "- owner item {u} (created {at}) waits for the owner feed's quiet period: picked once the newest unrouted item is 10 minutes old or the oldest 60 (ADR 0020 step 1.3)\n"
            )),
            "{out}"
        );
    }
    // Picked: the reason note and the Load list, items then the TICK section.
    let out = brief(&[two(1800, 600)]);
    assert!(
        out.contains("- owner feed: the newest item is at least 10 minutes old (the quiet period) (ADR 0020 step 1.3)\n"),
        "{out}"
    );
    assert!(
        out.contains(&format!(
            "Load:\n- {a}\n- {b}\n- ops/tick/owner-feed.md (the owner feed session)\n"
        )),
        "{out}"
    );
    assert!(!out.contains("waits for the owner feed"), "{out}");
    let out = brief(&[two(3600, 0)]);
    assert!(
        out.contains("- owner feed: the oldest item is at least 60 minutes old (the trickle bound) (ADR 0020 step 1.3)\n"),
        "{out}"
    );
    // An owner issue has no time in the feed: picked at once, with a fresh comment beside it.
    let fresh = feed_plus(&[feed_issue(250), feed_comment("comment", &a, &ago(0))]);
    assert_eq!(
        pick(std::slice::from_ref(&fresh)),
        format!("owner-feed {ISSUES}250 {a}")
    );
    assert!(
        brief(&[fresh]).contains("- owner feed: an owner issue is pending (its feed line has no time), so it is picked at once (ADR 0020 step 1.3)\n")
    );
    // A handled owner issue is no item, so the fresh comment waits.
    let handled = plus(
        "owner-open.json",
        &[format!(
            r#"{{"number":250,"labels":{},"comments":[{}]}}"#,
            labels(&[]),
            done(250)
        )],
    );
    assert_eq!(
        pick(&[
            feed_plus(&[feed_issue(250), feed_comment("comment", &a, &ago(0))]),
            handled
        ]),
        "planner"
    );
    // The Rule line.
    assert_eq!(
        pick_and_rule(&[two(1800, 600)]).1,
        "Rule: a (the owner feed: leave every listed owner item handled or routed, oldest first: ADR 0020 step 1.3; ops/tick/owner-feed.md)"
    );
}

/// ADR 0020 Verification, *the pick* (#694): at most 25 items in one brief, the rest noted.
#[test]
fn step1_owner_feed_lists_at_most_25_items() {
    let items = |n: u64| -> Vec<String> {
        (1..=n)
            .map(|i| format!("{ISSUES}{}#issuecomment-{i}", 100 + i))
            .collect()
    };
    let feed = |n: u64| {
        feed_plus(
            &items(n)
                .iter()
                .zip((0..7200).rev().step_by(60))
                .map(|(u, at)| feed_comment("comment", u, &ago(at)))
                .collect::<Vec<_>>(),
        )
    };
    let out = brief(&[feed(25)]);
    assert_eq!(
        feed_line(&out),
        format!("owner-feed {}", items(25).join(" "))
    );
    assert!(!out.contains("more unrouted owner items"), "{out}");
    let out = brief(&[feed(26)]);
    assert_eq!(
        feed_line(&out),
        format!("owner-feed {}", items(25).join(" ")),
        "the oldest 25"
    );
    assert!(
        out.contains("- owner feed: 1 more unrouted owner items wait for the next owner-feed pick (at most 25 per brief, ADR 0020 step 1.3)\n"),
        "{out}"
    );
    assert!(!out.contains(&items(26)[25]), "{out}");
    // Waiting (all fresh): at most 25 waiting notes, then one line for the rest (#694 R1.5).
    let fresh = |n: u64| {
        feed_plus(
            &items(n)
                .iter()
                .map(|u| feed_comment("comment", u, &ago(0)))
                .collect::<Vec<_>>(),
        )
    };
    let out = brief(&[fresh(26)]);
    assert_eq!(
        out.matches("waits for the owner feed's quiet period")
            .count(),
        25,
        "{out}"
    );
    assert!(
        out.contains("- owner feed: 1 more unrouted owner items wait for the quiet period too\n"),
        "{out}"
    );
    let out = brief(&[fresh(25)]);
    assert_eq!(
        out.matches("waits for the owner feed's quiet period")
            .count(),
        25,
        "{out}"
    );
    assert!(!out.contains("more unrouted owner items"), "{out}");
}

/// ADR 0020 Verification, *suspension* (#694): an unrouted item that suspends a pick is picked
/// at once, without the quiet period: one on a route the route term would pick without it, and
/// one older than a pending review body on the review's PR. An item on a route that wouldn't be
/// picked anyway (parked by a skip label) waits like any other.
#[test]
fn step1_owner_feed_suspension_at_once() {
    let url = format!("{ISSUES}40#issuecomment-123");
    let line = format!("{TAG} w\nOwner instruction: {url}");
    let route = |l: &[&str]| works(&[work(52, Some("jacobdam"), &line, l)]);
    let on = |u: &str, l: &[&str]| {
        pick(&[
            feed_plus(&[
                feed_comment("comment", &url, FLOOR),
                feed_comment("comment", u, &ago(0)),
            ]),
            route(l),
        ])
    };
    let on52 = format!("{ISSUES}52#issuecomment-7");
    // A fresh comment on the route: at once, the routed comment left out of the brief.
    assert_eq!(on(&on52, &["owner-work"]), format!("owner-feed {on52}"));
    // A fresh comment elsewhere: the route is picked, the comment waits.
    let on5 = format!("{ISSUES}5#issuecomment-7");
    assert_eq!(on(&on5, &["owner-work"]), "worker owner-routed #52");
    // A route parked by a skip label wouldn't be picked without the comment: it waits.
    assert_eq!(on(&on52, &["owner-work", "owner-todo"]), "planner");
    // Ten minutes later it is picked by the quiet period.
    assert_eq!(
        pick(&[
            feed_plus(&[
                feed_comment("comment", &url, FLOOR),
                feed_comment("comment", &on52, &ago(600)),
            ]),
            route(&["owner-work", "owner-todo"]),
        ]),
        format!("owner-feed {on52}")
    );
    // An older comment on a pending review's PR: at once, though both are fresh, and the
    // review is not in the brief.
    let review = "https://github.com/jacobdam/jpdf3/pull/41#pullrequestreview-9";
    let older = "https://github.com/jacobdam/jpdf3/pull/41#issuecomment-8";
    let out = brief(&[feed_plus(&[
        feed_comment("comment", older, &ago(60)),
        feed_comment("review", review, &ago(30)),
    ])]);
    assert_eq!(feed_line(&out), format!("owner-feed {older}"));
    assert!(
        out.contains(&format!(
            "- owner feed: {older} suspends the review's pick, so it is picked at once (ADR 0020 step 1.3)\n"
        )),
        "{out}"
    );
    assert!(!out.contains(&format!("- {review}\n")), "{out}");
    // The same older comment and a fresh one elsewhere: both in the batch.
    let elsewhere = format!("{ISSUES}60#issuecomment-1");
    assert_eq!(
        pick(&[feed_plus(&[
            feed_comment("comment", older, &ago(60)),
            feed_comment("review", review, &ago(30)),
            feed_comment("comment", &elsewhere, &ago(0)),
        ])]),
        format!("owner-feed {older} {elsewhere}")
    );
}

/// Step 8's close term (#526): base() with M0 empty (no open issue in it: #301 left issues.json)
/// and a Planner record today at 05:00 (its minute ends 05:01:00), so the day's other step 8
/// terms are off and, with no event after the record, the pick is `idle` (step 11).
fn close_pick(changes: &[(&'static str, Option<String>)]) -> String {
    let mut all = vec![
        set(
            "issues.json",
            format!(
                "[{},{}]",
                issue(146, "memory", &["security", "sev:high", "deferred"]),
                issue(150, "low", &["security", "sev:low"])
            ),
        ),
        set(
            "records.txt",
            format!(
                "{}{}",
                base_records(),
                records(&[("ops/journal/2026-11-24/0500-p.md", "- Session: planner")])
            ),
        ),
    ];
    for (name, text) in changes {
        all.retain(|(n, _)| n != name);
        all.push((name, text.clone()));
    }
    pick(&all)
}

/// `all-issues.json` with #301 in milestone `m` closed at `at`.
fn closed_301(m: &str, at: &str) -> (&'static str, Option<String>) {
    set(
        "all-issues.json",
        format!(
            r#"[{{"number":301,"milestone":{{"title":{m:?}}},"labels":[],"closedAt":{at:?}}}]"#
        ),
    )
}

fn nightly(id: u64, status: &str, event: &str, at: &str) -> String {
    format!(
        r#"{{"databaseId":{id},"status":{status:?},"conclusion":"success","event":{event:?},"updatedAt":{at:?}}}"#
    )
}

#[test]
fn step8_close_term_an_issue_of_the_empty_milestone_closed() {
    assert_eq!(close_pick(&[]), "idle");
    // From the record's minute on: due; before it: covered (the boundary is 05:00:00, the
    // minute the Planner session started in at the latest).
    assert_eq!(
        close_pick(&[closed_301("M0", "2026-11-24T05:30:00Z")]),
        "planner due"
    );
    assert_eq!(
        close_pick(&[closed_301("M0", "2026-11-24T05:00:00Z")]),
        "planner due"
    );
    assert_eq!(
        close_pick(&[closed_301("M0", "2026-11-24T04:59:59Z")]),
        "idle"
    );
    // Near misses: closed in another milestone, or still open; an open issue left in M0.
    assert_eq!(
        close_pick(&[closed_301("M1", "2026-11-24T05:30:00Z")]),
        "idle"
    );
    assert_eq!(
        close_pick(&[set(
            "all-issues.json",
            r#"[{"number":301,"milestone":{"title":"M0"},"labels":[],"closedAt":null}]"#.to_owned()
        )]),
        "idle"
    );
    assert_eq!(
        close_pick(&[
            closed_301("M0", "2026-11-24T05:30:00Z"),
            plus(
                "issues.json",
                &[full_issue(302, "x", &[], "", r#"{"title":"M0"}"#)]
            ),
        ]),
        "idle"
    );
    // The record that covers is a Planner one: `planners` doesn't; a name without a time
    // covers nothing of its own day; one in the event's minute doesn't cover, the next does;
    // yesterday's 2350 record covers nothing today.
    let recs = |r: &[(&str, &str)]| set("records.txt", format!("{}{}", base_records(), records(r)));
    let ev = closed_301("M0", "2026-11-24T05:30:00Z");
    assert_eq!(
        close_pick(&[
            ev.clone(),
            recs(&[("ops/journal/2026-11-24/0600-p.md", "- Session: planners")])
        ]),
        "planner due"
    );
    assert_eq!(
        close_pick(&[
            ev.clone(),
            recs(&[("ops/journal/2026-11-24/planner.md", "- Session: planner")])
        ]),
        "planner due"
    );
    assert_eq!(
        close_pick(&[
            ev.clone(),
            recs(&[("ops/journal/2026-11-24/0530-p.md", "- Session: planner")])
        ]),
        "planner due"
    );
    assert_eq!(
        close_pick(&[
            ev.clone(),
            recs(&[(
                "ops/journal/2026-11-24/0531-p.md",
                "- Session: planner new-issues"
            )])
        ]),
        "idle"
    );
    // With no Planner record today the day's terms join it (here: none hold, so it alone).
    assert_eq!(close_pick(&[ev, recs(&[])]), "planner due");
}

#[test]
fn step8_close_term_brief() {
    let dir = fixture_dir(&[
        set(
            "issues.json",
            format!(
                "[{}]",
                issue(146, "memory", &["security", "sev:high", "deferred"])
            ),
        ),
        set(
            "records.txt",
            format!(
                "{}{}",
                base_records(),
                records(&[("ops/journal/2026-11-24/0500-p.md", "- Session: planner")])
            ),
        ),
        closed_301("M0", "2026-11-24T05:30:00Z"),
    ])
    .unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["next-session", "--from", &dir.to_string_lossy()])
        .output()
        .unwrap();
    let out = String::from_utf8(o.stdout).unwrap();
    assert_eq!(
        out.lines().take(7).collect::<Vec<_>>().join("\n"),
        "planner due\n\n\
         Rule: j (the Planner is due: the current milestone M0 has no open issue and no close notice, \
         and #301 closed at 2026-11-24T05:30:00Z, after the newest Planner record (ops/tick/planner.md step 4))\n\
         Load:\n- ops/tick/planner.md\n- ops/QUEUE.md\n- PLAN.md §8"
    );
    assert!(out.contains("- docs/milestones/_TEMPLATE.md\n"), "{out}");
}

#[test]
fn step8_close_term_a_nightly_finished_or_the_record_merged() {
    let runs = |r: &[String]| set("runs.json", format!("[{}]", r.join(",")));
    let at = "2026-11-24T05:30:00Z";
    assert_eq!(
        close_pick(&[runs(&[nightly(30, "completed", "schedule", at)])]),
        "planner due"
    );
    assert_eq!(
        close_pick(&[runs(&[nightly(30, "completed", "workflow_dispatch", at)])]),
        "planner due"
    );
    // Near misses: a push run, one still running, one finished before the record's minute.
    assert_eq!(
        close_pick(&[runs(&[nightly(30, "completed", "push", at)])]),
        "idle"
    );
    assert_eq!(
        close_pick(&[runs(&[nightly(30, "in_progress", "schedule", at)])]),
        "idle"
    );
    assert_eq!(
        close_pick(&[runs(&[nightly(
            30,
            "completed",
            "schedule",
            "2026-11-24T04:59:30Z"
        )])]),
        "idle"
    );
    // The milestone's record on main (ops/tick/planner.md step 4, case 3: file the notice).
    let t = NOW - 30 * 60;
    let doc = |p: &str| log_with(&[commit(106, t, "Planner (#5)", &[("A", p)])]);
    assert_eq!(close_pick(&[doc("docs/milestones/m0.md")]), "planner due");
    assert_eq!(close_pick(&[doc("docs/milestones/m1.md")]), "idle");
    assert_eq!(close_pick(&[doc("docs/milestones/M0.md")]), "idle");
}

/// A tagged close notice #900 for `m`, created at `at`, listed in owner-open.json with these
/// comments.
fn notice(m: &str, at: &str, comments: &[String]) -> [(&'static str, Option<String>); 2] {
    [
        set(
            "issues.json",
            format!(
                "[{}]",
                set_created(
                    &full_issue(
                        900,
                        &format!("Milestone {m} close: pre-close checklist"),
                        &["owner-todo"],
                        &format!("{TAG} ready for owner"),
                        "null"
                    ),
                    &format!("{at:?}")
                )
            ),
        ),
        plus(
            "owner-open.json",
            &[format!(
                r#"{{"number":900,"labels":[],"comments":[{}]}}"#,
                comments.join(",")
            )],
        ),
    ]
}

/// #859 (owner ruling on #840): the owner closes the milestone. With the notice open, its age,
/// the owner's comments on it, a nightly and the milestone's record make nothing due; only an
/// issue of the milestone closed at or after the notice's creation does (the Planner's
/// re-check, ops/tick/planner.md step 4).
#[test]
fn step8_close_term_with_a_notice_the_owner_closes() {
    let n = |at: &str, c: &[String]| close_pick(&notice("M0", at, c));
    // Before #859 these were due: a window ended after the record, an `/approve`.
    assert_eq!(n("2026-11-23T05:30:00Z", &[]), "idle");
    assert_eq!(n("2026-11-23T06:00:00Z", &[]), "idle");
    let c = |body: &str, at: &str| cmd("jacobdam", body, at);
    assert_eq!(
        n(
            "2026-11-24T01:00:00Z",
            &[c("/approve", "2026-11-24T05:30:00Z")]
        ),
        "idle"
    );
    let with = |created: &str, extra: (&'static str, Option<String>)| {
        let [i, o] = notice("M0", created, &[]);
        close_pick(&[i, o, extra])
    };
    // An issue of M0 closed in the notice's own second, and after it: due.
    let created = "2026-11-24T05:30:00Z";
    assert_eq!(
        with(created, closed_301("M0", "2026-11-24T05:30:00Z")),
        "planner due"
    );
    assert_eq!(
        with(created, closed_301("M0", "2026-11-24T05:40:00Z")),
        "planner due"
    );
    // Near misses: one second before the notice (the re-check after filing judged it), in M1,
    // still open, and after the notice but covered by the record.
    assert_eq!(
        with(created, closed_301("M0", "2026-11-24T05:29:59Z")),
        "idle"
    );
    assert_eq!(
        with(created, closed_301("M1", "2026-11-24T05:40:00Z")),
        "idle"
    );
    assert_eq!(
        with(
            created,
            set(
                "all-issues.json",
                r#"[{"number":301,"milestone":{"title":"M0"},"labels":[],"closedAt":null}]"#
                    .to_owned()
            )
        ),
        "idle"
    );
    assert_eq!(
        with(
            "2026-11-24T04:00:00Z",
            closed_301("M0", "2026-11-24T04:30:00Z")
        ),
        "idle"
    );
    // The no-notice events are not read with a notice: a nightly and the milestone's record
    // after the record's minute (each due without a notice, below).
    let run = set(
        "runs.json",
        format!(
            "[{}]",
            nightly(30, "completed", "schedule", "2026-11-24T05:40:00Z")
        ),
    );
    let doc = log_with(&[commit(
        106,
        NOW - 20 * 60,
        "Planner (#5)",
        &[("A", "docs/milestones/m0.md")],
    )]);
    for e in [run.clone(), doc.clone()] {
        assert_eq!(with(created, e.clone()), "idle");
        assert_eq!(close_pick(&[e]), "planner due");
    }
    // Not the notice: untagged, or for another milestone; then the no-notice events apply and
    // the close one second before it is due.
    let mut untagged = notice("M0", created, &[]);
    untagged[0] = set(
        "issues.json",
        format!(
            "[{}]",
            set_created(
                &full_issue(
                    900,
                    "Milestone M0 close: pre-close checklist",
                    &[],
                    "ready",
                    "null"
                ),
                &format!("{created:?}")
            )
        ),
    );
    let [i, o] = untagged;
    assert_eq!(
        close_pick(&[i, o, closed_301("M0", "2026-11-24T05:29:59Z")]),
        "planner due"
    );
    let [i, o] = notice("M1", created, &[]);
    assert_eq!(
        close_pick(&[i, o, closed_301("M0", "2026-11-24T05:29:59Z")]),
        "planner due"
    );
}

/// Notice #900 for M0 created at 05:30, `all-issues.json` with these `(number, milestone,
/// closedAt)`, and base_records() plus these Planner records.
fn with_notice(closes: &[(u64, &str, &str)], recs: &[&str]) -> Changes {
    with_notice_at("2026-11-24T05:30:00Z", closes, recs)
}

/// with_notice(), the notice created at `created`.
fn with_notice_at(created: &str, closes: &[(u64, &str, &str)], recs: &[&str]) -> Changes {
    let [i, o] = notice("M0", created, &[]);
    let e = |(n, m, at): &(u64, &str, &str)| {
        format!(r#"{{"number":{n},"milestone":{m},"labels":[],"closedAt":{at:?}}}"#)
    };
    let es: Vec<String> = closes.iter().map(e).collect();
    let rs: Vec<(&str, &str)> = recs.iter().map(|p| (*p, "- Session: planner")).collect();
    let r = set("records.txt", format!("{}{}", base_records(), records(&rs)));
    let a = set("all-issues.json", format!("[{}]", es.join(",")));
    vec![i, o, a, r]
}

const IN_M0: &str = r#"{"title":"M0"}"#;

/// #859: with the notice open, a close after it is covered only by a Planner record whose
/// minute starts after the close (one in its own minute may have read the state before it).
#[test]
fn step8_close_term_with_a_notice_the_records_minute() {
    let at = |t: &str, rec: &str| close_pick(&with_notice(&[(301, IN_M0, t)], &[rec]));
    let day = "ops/journal/2026-11-24/";
    assert_eq!(
        at("2026-11-24T05:40:30Z", &format!("{day}0540-p.md")),
        "planner due"
    );
    assert_eq!(
        at("2026-11-24T05:40:30Z", &format!("{day}0541-p.md")),
        "idle"
    );
}

/// #859: with the notice open, a Planner record whose name has no valid `HHMM-` starts at its
/// day's start: it covers no close of its day, and covers one the day before. With a notice
/// created at 23:00 the day before, a close at 23:55 or 23:59:59 is after the notice and after
/// base_records()'s 23:50 Planner, so only the undated record covers it; a close at 00:00:00
/// of its day is not covered.
#[test]
fn step8_close_term_with_a_notice_an_undated_record() {
    let undated = ["ops/journal/2026-11-24/planner.md"];
    let at =
        |created: &str, t: &str| close_pick(&with_notice_at(created, &[(301, IN_M0, t)], &undated));
    let (late, early) = ("2026-11-24T05:30:00Z", "2026-11-23T23:00:00Z");
    assert_eq!(at(late, "2026-11-24T05:40:30Z"), "planner due");
    assert_eq!(at(early, "2026-11-23T23:55:00Z"), "idle");
    assert_eq!(at(early, "2026-11-23T23:59:59Z"), "idle");
    assert_eq!(at(early, "2026-11-24T00:00:00Z"), "planner due");
    // Without the undated record, the 23:55 close is due.
    let none = with_notice_at(early, &[(301, IN_M0, "2026-11-23T23:55:00Z")], &[]);
    assert_eq!(close_pick(&none), "planner due");
}

/// #859: with the notice open, the reason names the newest close after it, in either order of
/// the inputs; a close before it alone makes nothing due, and one in its second is due.
#[test]
fn step8_close_term_with_a_notice_the_newest_close_is_named() {
    let (a, b) = (
        (301, IN_M0, "2026-11-24T05:35:00Z"),
        (302, IN_M0, "2026-11-24T05:45:00Z"),
    );
    for cs in [[a, b], [b, a]] {
        let o = close_out(&with_notice(&cs, &[]));
        assert!(
            o.contains("and #302 closed at 2026-11-24T05:45:00Z, after close notice #900"),
            "{o}"
        );
        assert!(!o.contains("#301"), "{o}");
    }
    // A 05:00 Planner record keeps the day's first Planner (step 11) off and starts before
    // both closes, so it covers neither.
    let rec = ["ops/journal/2026-11-24/0500-p.md"];
    let before = with_notice(&[(303, IN_M0, "2026-11-24T05:20:00Z")], &rec);
    assert_eq!(close_pick(&before), "idle");
    let after = with_notice(&[(303, IN_M0, "2026-11-24T05:30:00Z")], &rec);
    assert_eq!(close_pick(&after), "planner due");
}

/// #859: with the notice open, an issue with no milestone closed after it makes nothing due.
#[test]
fn step8_close_term_with_a_notice_a_close_without_milestone() {
    let (t, rec) = ("2026-11-24T05:40:00Z", ["ops/journal/2026-11-24/0500-p.md"]);
    assert_eq!(close_pick(&with_notice(&[(301, "null", t)], &rec)), "idle");
    assert_eq!(
        close_pick(&with_notice(&[(301, IN_M0, t)], &rec)),
        "planner due"
    );
}

#[test]
fn step8_close_term_the_newest_event_decides() {
    let runs = |at: &str| {
        set(
            "runs.json",
            format!("[{}]", nightly(30, "completed", "schedule", at)),
        )
    };
    // One event covered (04:00), one not (05:30), in both orders of the inputs.
    for (closed, run, want) in [
        (
            "2026-11-24T05:30:00Z",
            "2026-11-24T04:00:00Z",
            "planner due",
        ),
        (
            "2026-11-24T04:00:00Z",
            "2026-11-24T05:30:00Z",
            "planner due",
        ),
        ("2026-11-24T04:00:00Z", "2026-11-24T04:30:00Z", "idle"),
    ] {
        assert_eq!(
            close_pick(&[closed_301("M0", closed), runs(run)]),
            want,
            "{closed} {run}"
        );
    }
    // The reason names the newest; a tie names the issue (the first in the reason's order).
    let rule = |run: &str| {
        let dir = fixture_dir(&[
            set("issues.json", "[]".to_owned()),
            set(
                "records.txt",
                format!(
                    "{}{}",
                    base_records(),
                    records(&[("ops/journal/2026-11-24/0500-p.md", "- Session: planner")])
                ),
            ),
            closed_301("M0", "2026-11-24T05:30:00Z"),
            runs(run),
        ])
        .unwrap();
        let o = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(["next-session", "--from", &dir.to_string_lossy()])
            .output()
            .unwrap();
        String::from_utf8(o.stdout).unwrap()
    };
    let out = rule("2026-11-24T05:30:00Z");
    assert!(
        out.contains("and #301 closed at 2026-11-24T05:30:00Z, after"),
        "{out}"
    );
    let out = rule("2026-11-24T05:30:01Z");
    assert!(
        out.contains("and nightly run 30 finished at 2026-11-24T05:30:01Z, after"),
        "{out}"
    );
}

#[test]
fn step8_close_term_inputs_malformed_exit_1() {
    let [notice_bad, notice_owner] = notice("M0", "2026-11-23T25:30:00Z", &[]);
    let base_with = |extra: &[(&'static str, Option<String>)]| {
        let mut all = vec![
            set("issues.json", "[]".to_owned()),
            set(
                "records.txt",
                format!(
                    "{}{}",
                    base_records(),
                    records(&[("ops/journal/2026-11-24/0500-p.md", "- Session: planner")])
                ),
            ),
        ];
        for (name, text) in extra {
            all.retain(|(n, _)| n != name);
            all.push((name, text.clone()));
        }
        run_with(&all).unwrap().status.code()
    };
    // A notice's bad `createdAt` (M0 empty, so the term reads it).
    assert_eq!(
        base_with(&[notice_bad.clone(), notice_owner.clone()]),
        Some(1)
    );
    // Near miss: the same issue as a stranger's (not in owner-open.json) is no notice.
    assert_eq!(base_with(&[notice_bad]), Some(0));
    for (name, text) in [
        (
            "all-issues.json",
            r#"[{"number":1,"milestone":null}]"#.to_owned(),
        ),
        (
            "all-issues.json",
            r#"[{"number":1,"milestone":null,"labels":[],"closedAt":"2026-11-24"}]"#.to_owned(),
        ),
        (
            "all-issues.json",
            r#"[{"number":1,"milestone":null,"labels":[],"closedAt":1}]"#.to_owned(),
        ),
        (
            "runs.json",
            r#"[{"databaseId":1,"status":"completed","conclusion":"success","event":"schedule"}]"#
                .to_owned(),
        ),
        (
            "runs.json",
            format!("[{}]", nightly(1, "completed", "schedule", "yesterday")),
        ),
        (
            "owner-open.json",
            r#"[{"labels":[],"comments":[]}]"#.to_owned(),
        ),
    ] {
        // Parsed whatever is picked: the base picks `planner`, M0 not empty.
        let o = run_with(&[set(name, text.clone())]).unwrap();
        assert_eq!(o.status.code(), Some(1), "{name}: {text}");
    }
    // Near misses: a push run needs no updatedAt; owner commands are no longer read (#859),
    // so an owner `/hold` without a `createdAt` and an `/approve` with a bad one are no error
    // (both exit 1 before #859), nor a stranger's `/hold` without one.
    for (name, text) in [
        (
            "runs.json",
            r#"[{"databaseId":1,"status":"completed","conclusion":"success","event":"push"}]"#
                .to_owned(),
        ),
        (
            "runs.json",
            format!("[{}]", nightly(1, "in_progress", "schedule", "x")),
        ),
        (
            "owner-open.json",
            r#"[{"number":238,"labels":[],"comments":[{"author":{"login":"jacobdam"},"body":"/hold"}]}]"#
                .to_owned(),
        ),
        (
            "owner-open.json",
            format!(
                r#"[{{"number":238,"labels":[],"comments":[{}]}}]"#,
                cmd("jacobdam", "/approve", "2026-11-24 05:30")
            ),
        ),
        (
            "owner-open.json",
            r#"[{"number":238,"labels":[],"comments":[{"author":{"login":"x"},"body":"/hold"}]}]"#
                .to_owned(),
        ),
    ] {
        let o = run_with(&[set(name, text.clone())]).unwrap();
        assert_eq!(o.status.code(), Some(0), "{name}: {text}");
    }
}

/// The full stdout of `close_pick`'s fixture with `changes`.
fn close_out(changes: &[(&'static str, Option<String>)]) -> String {
    let mut all = vec![
        set("issues.json", "[]".to_owned()),
        set(
            "records.txt",
            format!(
                "{}{}",
                base_records(),
                records(&[("ops/journal/2026-11-24/0500-p.md", "- Session: planner")])
            ),
        ),
    ];
    for (name, text) in changes {
        all.retain(|(n, _)| n != name);
        all.push((name, text.clone()));
    }
    match run_with(&all) {
        Err(e) => format!("io error: {e}"),
        Ok(o) => String::from_utf8_lossy(&o.stdout).into_owned(),
    }
}

/// R1.1 (PR #727): the close term is outside the 3-a-day cap (ADR 0015 as #526 amends it).
#[test]
fn step8_close_term_past_the_daily_cap() {
    let three = set(
        "records.txt",
        format!(
            "{}{}",
            base_records(),
            records(&[
                ("ops/journal/2026-11-24/0100-p.md", "- Session: planner"),
                (
                    "ops/journal/2026-11-24/0300-p.md",
                    "- Session: planner new-issues"
                ),
                ("ops/journal/2026-11-24/0500-p.md", "- Session: planner due"),
            ])
        ),
    );
    assert_eq!(close_pick(std::slice::from_ref(&three)), "idle");
    assert_eq!(
        close_pick(&[three, closed_301("M0", "2026-11-24T05:30:00Z")]),
        "planner due"
    );
}

/// A tagged notice for M0 numbered `n`, created at `at`.
fn tagged_notice(n: u64, at: &str) -> String {
    set_created(
        &full_issue(
            n,
            "Milestone M0 close: pre-close checklist",
            &[],
            &format!("{TAG} ready for owner"),
            "null",
        ),
        &format!("{at:?}"),
    )
}

/// R1.2, R1.3 (PR #727): the lowest-numbered notice decides; the notice reason and Load.
/// With #301 closed at 05:30, a notice filed at 05:00:30 (before it) is due, one filed at
/// 05:45 (after it) is not.
#[test]
fn step8_close_term_notice_brief_and_lowest_notice() {
    let (before, after) = ("2026-11-24T05:00:30Z", "2026-11-24T05:45:00Z");
    let closed = closed_301("M0", "2026-11-24T05:30:00Z");
    // Both are the shared account's own issues (#774: only those are notices), listed in
    // owner-open.json in both orders (S1.4, PR #785).
    let owners = |order: [u64; 2]| {
        plus(
            "owner-open.json",
            &order.map(|n| format!(r#"{{"number":{n},"labels":[],"comments":[]}}"#)),
        )
    };
    // Listed highest first (as `gh` lists, newest first): the lowest number decides.
    for (high, low, want) in [(before, after, "idle"), (after, before, "planner due")] {
        for o in [owners([901, 899]), owners([899, 901])] {
            assert_eq!(
                close_pick(&[
                    set(
                        "issues.json",
                        format!("[{},{}]", tagged_notice(901, high), tagged_notice(899, low))
                    ),
                    o,
                    closed.clone(),
                ]),
                want,
                "901 {high}, 899 {low}"
            );
        }
    }
    let out = close_out(&[
        set("issues.json", format!("[{}]", tagged_notice(899, before))),
        owners([899, 901]),
        closed.clone(),
    ]);
    assert!(
        out.contains(
            "Rule: j (the Planner is due: the current milestone M0 has no open issue, and #301 \
             closed at 2026-11-24T05:30:00Z, after close notice #899 was filed, after the newest \
             Planner record (ops/tick/planner.md step 4))\n"
        ),
        "{out}"
    );
    assert!(
        out.contains("- docs/milestones/_TEMPLATE.md\n- gh issue view 899 --comments\n"),
        "{out}"
    );
    // No notice: no `gh issue view` entry.
    let out = close_out(&[closed]);
    assert!(!out.contains("gh issue view"), "{out}");
}

/// #774: a stranger's issue with the notice's title and a tagged body is not the notice; only
/// the shared account's own issues (`owner-open.json`, `--author jacobdam`) are.
#[test]
fn step8_close_term_a_strangers_notice_is_data() {
    let entry = |n: u64| format!(r#"{{"number":{n},"labels":[],"comments":[]}}"#);
    let (before, after) = ("2026-11-24T05:00:30Z", "2026-11-24T05:45:00Z");
    let closed = closed_301("M0", "2026-11-24T05:30:00Z");
    // A stranger's notice alone, no event: `idle`.
    assert_eq!(
        close_pick(&[set(
            "issues.json",
            format!("[{}]", tagged_notice(899, after))
        )]),
        "idle"
    );
    // R1.1 (PR #785): passed over, not a stop: filed after the close (as the notice it would
    // make the close covered by the filing), the close is a no-notice event, due, and the
    // reason names it and no notice.
    let stranger_and_event = [
        set("issues.json", format!("[{}]", tagged_notice(899, after))),
        closed.clone(),
    ];
    assert_eq!(close_pick(&stranger_and_event), "planner due");
    let out = close_out(&stranger_and_event);
    assert!(
        out.contains(
            "the current milestone M0 has no open issue and no close notice, and #301 closed at \
             2026-11-24T05:30:00Z, after"
        ),
        "{out}"
    );
    assert!(!out.contains("899"), "{out}");
    // Near miss: the same issue in owner-open.json is the notice, filed after the close.
    assert_eq!(
        close_pick(&[
            set("issues.json", format!("[{}]", tagged_notice(899, after))),
            plus("owner-open.json", &[entry(899)]),
            closed.clone(),
        ]),
        "idle"
    );
    // The owner's #901 filed after the close next to a stranger's lower-numbered #899 filed
    // before it: the owner's decides (before #774, #899 decided: `planner due`).
    let both = |owner_at: &str, stranger_at: &str| {
        [
            set(
                "issues.json",
                format!(
                    "[{},{}]",
                    tagged_notice(901, owner_at),
                    tagged_notice(899, stranger_at)
                ),
            ),
            plus("owner-open.json", &[entry(901)]),
            closed.clone(),
        ]
    };
    assert_eq!(close_pick(&both(after, before)), "idle");
    // Near miss: the owner's filed before the close is due, and the brief names #901, never
    // the stranger's #899.
    assert_eq!(close_pick(&both(before, after)), "planner due");
    let out = close_out(&both(before, after));
    assert!(out.contains("after close notice #901 was filed"), "{out}");
    assert!(!out.contains("899"), "{out}");
}

/// R1.4 (PR #727): the newest commit changing the milestone's record decides.
#[test]
fn step8_close_term_newest_record_commit() {
    let doc = |t_new: i64, t_old: i64| {
        log_with(&[
            commit(
                107,
                t_new,
                "Planner (#6)",
                &[("M", "docs/milestones/m0.md")],
            ),
            commit(
                106,
                t_old,
                "Planner (#5)",
                &[("A", "docs/milestones/m0.md")],
            ),
        ])
    };
    let (covered, after) = (NOW - 2 * HOUR, NOW - 30 * 60);
    assert_eq!(close_pick(&[doc(after, covered)]), "planner due");
    assert_eq!(close_pick(&[doc(covered, covered - 60)]), "idle");
}

/// The brief's `Load:` entries: the lines after `Load:` up to `Notes:` or the end, without
/// their `- ` prefix.
fn load_lines(out: &str) -> Vec<&str> {
    out.lines()
        .skip_while(|l| *l != "Load:")
        .skip(1)
        .take_while(|l| !l.is_empty() && *l != "Notes:")
        .filter_map(|l| l.strip_prefix("- "))
        .collect()
}

/// ADR 0028 Verification, *the brief routes every pick*: each pick's `Load:` list names its
/// session type file (with the suffix the scheduler adds, where it adds one); `idle` names
/// none.
#[test]
fn every_pick_loads_its_session_type_file() {
    const WORKER: &str = "ops/tick/worker.md";
    const TECH: &str = "ops/tick/design-technical.md";
    const PRODUCT: &str = "ops/tick/design-product.md";
    const PLANNER: &str = "ops/tick/planner.md";
    let merged = pr(299, "MERGED", "Closes #298", "t/298-x", &[], "[]");
    let prs = |p: String| set("prs.json", format!("[{p}]"));
    let issues = |i: String| plus("issues.json", &[i]);
    // A failing `design` PR #341 linking `body`'s issue, if any.
    let design341 = |body: &str| pr(341, "OPEN", body, "t/342-a", &["design"], "[]");
    let review = |n: u64| format!("https://github.com/jacobdam/jpdf3/pull/{n}#pullrequestreview-9");
    let review_feed = |n: u64| feed_plus(&[feed_comment("review", &review(n), FLOOR)]);
    let routed_feed = feed_plus(&[feed_comment("comment", ROUTED, FLOOR)]);
    let route = |l: &[&str]| {
        works(&[work(
            52,
            Some("jacobdam"),
            &format!("{TAG} work\n\nOwner instruction: {ROUTED}\n"),
            l,
        )])
    };
    let routed_pr = |l: &[&str], body: &str| {
        set(
            "prs.json",
            format!(
                "[{},{merged}]",
                route_line(&pr(340, "OPEN", body, "t/301-y", l, "[]"), ROUTED)
            ),
        )
    };
    let today = set(
        "records.txt",
        records(&[("ops/journal/2026-11-24/0500-p.md", "- Session: planner")]),
    );
    // The repeated pick (#680): a review body on PR #551, logged twice with its state.
    let x = "https://github.com/jacobdam/jpdf3/pull/551#pullrequestreview-7249177002";
    let repeat: Changes = vec![
        feed_plus(&[feed_comment("review", x, "2026-11-29T02:02:56Z")]),
        issues(issue(510, "memory", &["bug"])),
        plus(
            "prs.json",
            &[pr(
                551,
                "OPEN",
                &format!("Closes #510\n\nOwner comment: {x}"),
                "t/510-mem",
                &[],
                "[]",
            )],
        ),
    ];
    let first = String::from_utf8(run_with(&repeat).unwrap().stdout).unwrap();
    let s = item_state(&first).expect("a state note");
    let line = format!("worker owner-comment {x}");
    let mut repeat = repeat;
    repeat.push(set(
        "picks.tsv",
        format!(
            "{}{}",
            log_pick("2026-11-29T03:28:00Z", &line, &s),
            log_pick("2026-11-29T03:38:00Z", &line, &s)
        ),
    ));

    // (fixture, first line, the type files its Load list holds)
    let rows: Vec<(Changes, String, &[&str])> = vec![
        (
            vec![issues(ready(700, "M0", &[], ""))],
            "worker ready #700".into(),
            &[WORKER],
        ),
        (
            vec![set(
                "runs.json",
                format!("[{}]", run_entry(20, "completed", "failure", "push")),
            )],
            "worker main-red run 20".into(),
            &[WORKER],
        ),
        // A Planner PR, by its title (R1.1 and R2.1 of PR #826).
        (
            vec![prs(pr(341, "OPEN", "", "t/planner", &[], "[]").replacen(
                "{",
                r#"{"title":"Planner 2026-11-24: ready M1's issues","#,
                1,
            ))],
            "worker own-pr #341".into(),
            &[PLANNER],
        ),
        // A PR that closes nothing and isn't a Planner PR (a rule b fix or revert, a records
        // PR) is a worker's; so is one with a near-miss title.
        (
            vec![prs(pr(341, "OPEN", "", "t/1-a", &[], "[]"))],
            "worker own-pr #341".into(),
            &[WORKER],
        ),
        (
            vec![prs(pr(341, "OPEN", "", "t/1-a", &[], "[]").replacen(
                "{",
                r#"{"title":"Planner: revert #340","#,
                1,
            ))],
            "worker own-pr #341".into(),
            &[WORKER],
        ),
        (
            vec![prs(pr(341, "OPEN", "", "t/1-a", &[], "[]").replacen(
                "{",
                r#"{"title":"Planner 2026-1x-05: plan","#,
                1,
            ))],
            "worker own-pr #341".into(),
            &[WORKER],
        ),
        (
            vec![prs(pr(341, "OPEN", "", "t/1-a", &[], "[]").replacen(
                "{",
                r#"{"title":"Planner 2026-12-05 retry","#,
                1,
            ))],
            "worker own-pr #341".into(),
            &[WORKER],
        ),
        (
            vec![prs(pr(341, "OPEN", "", "t/1-a", &[], "[]").replacen(
                "{",
                r#"{"title":"Planner 2026/12/05: plan","#,
                1,
            ))],
            "worker own-pr #341".into(),
            &[WORKER],
        ),
        (
            vec![prs(pr(341, "OPEN", "", "t/1-a", &[], "[]").replacen(
                "{",
                r#"{"title":"Planner 2026-12-05","#,
                1,
            ))],
            "worker own-pr #341".into(),
            &[WORKER],
        ),
        (
            vec![
                prs(pr(341, "OPEN", "Closes #343", "t/343-a", &[], "[]")),
                issues(issue(343, "x", &[])),
            ],
            "worker own-pr #341".into(),
            &[WORKER],
        ),
        (
            vec![
                prs(pr(341, "OPEN", "Closes #343", "t/343-a", &[], "[]")),
                issues(issue(343, "Audit 0009: x", &["audit"])),
            ],
            "worker own-pr #341".into(),
            &["ops/tick/audit.md"],
        ),
        (
            vec![
                prs(pr(341, "OPEN", "Closes #343", "t/343-a", &[], "[]")),
                issues(issue(343, "Retro 0009: x", &["retro"])),
            ],
            "worker own-pr #341".into(),
            &["ops/tick/retro.md"],
        ),
        (
            vec![
                prs(design341("Closes #342")),
                issues(issue(342, "x", &["design-product"])),
            ],
            "worker own-pr #341".into(),
            &[PRODUCT, "ops/tick/design-technical.md step 5"],
        ),
        (
            vec![
                prs(design341("Closes #342")),
                issues(issue(342, "x", &["design"])),
            ],
            "worker own-pr #341".into(),
            &[TECH],
        ),
        (
            vec![prs(design341(""))],
            "worker own-pr #341".into(),
            &[TECH, PRODUCT],
        ),
        (
            vec![issues(issue(600, "f", &["flaky"]))],
            "worker flaky #600".into(),
            &[WORKER],
        ),
        (
            vec![issues(full_issue(
                610,
                "nightly: x",
                &["bug"],
                NIGHTLY_BODY,
                "null",
            ))],
            "worker nightly #610".into(),
            &[WORKER],
        ),
        (
            vec![issues(issue(500, "x", &["crash"]))],
            "worker crash-security #500".into(),
            &[WORKER],
        ),
        (
            vec![set(
                "worktrees.txt",
                "worktree /w/e\nHEAD f\nbranch refs/heads/t/9-z\n".to_owned(),
            )],
            "worker leftover-worktree t/9-z".into(),
            &[WORKER],
        ),
        (
            vec![issues(issue(400, "next-session: x", &["bug"]))],
            "worker scheduler-bug #400".into(),
            &[WORKER],
        ),
        (
            vec![set(
                "main-log.txt",
                [
                    commit(103, RETRO_T, "Retro", &[("A", "docs/retros/0001.md")]),
                    commit(
                        101,
                        ROOT_T,
                        "Add plan",
                        &[("A", "PLAN.md"), ("A", "docs/PRODUCT.md")],
                    ),
                ]
                .concat(),
            )],
            "audit due".into(),
            &["ops/tick/audit.md", "ops/tick/planner.md step 2"],
        ),
        (
            vec![set("tags.txt", format!("m1 {}\n", RETRO_T + 1))],
            "retro due".into(),
            &["ops/tick/retro.md"],
        ),
        (
            vec![
                plus(
                    "prs.json",
                    &[pr(
                        320,
                        "OPEN",
                        "Closes #321",
                        "t/321-a",
                        &["needs-design"],
                        "[]",
                    )],
                ),
                issues(issue(321, "x", &[])),
            ],
            "design-technical needs-design #320".into(),
            &[TECH],
        ),
        (
            vec![
                plus(
                    "prs.json",
                    &[pr(
                        320,
                        "OPEN",
                        "Closes #321",
                        "t/321-a",
                        &["needs-design"],
                        "[]",
                    )],
                ),
                issues(issue(321, "x", &["design-product"])),
            ],
            "design-technical needs-design #320".into(),
            &[TECH, PRODUCT],
        ),
        (
            vec![plus(
                "prs.json",
                &[pr(320, "OPEN", "", "t/321-a", &["needs-design"], "[]")],
            )],
            "design-technical needs-design #320".into(),
            &[TECH, PRODUCT],
        ),
        (
            vec![issues(issue(650, "d", &["design", "ready"]))],
            "design-technical design-issue #650".into(),
            &[TECH],
        ),
        (
            vec![issues(ready(800, "M3", &["design-product"], ""))],
            "design product #800".into(),
            &[PRODUCT, "ops/tick/design-technical.md step 5"],
        ),
        (
            vec![
                with_pr(&design_pr(320, EARLY, &reviewed(EARLY), &[])),
                design_ready(&[(320, &[])]),
                issues(issue(321, "adr", &["design", "owner-todo"])),
            ],
            "worker design-window #320".into(),
            &["ops/tick/design-technical.md step 5", "ops/tick/record.md"],
        ),
        (
            vec![feed_plus(&[feed_issue(250)])],
            "owner-feed".into(),
            &["ops/tick/owner-feed.md (the owner feed session)"],
        ),
        // A review body on a PR not in the list, on a plain PR, and on design PRs.
        (
            vec![review_feed(41)],
            format!("worker owner-comment {}", review(41)),
            &[WORKER],
        ),
        (
            vec![review_feed(300)],
            format!("worker owner-comment {}", review(300)),
            &[WORKER],
        ),
        (
            vec![
                review_feed(341),
                prs(design341("Closes #342")),
                issues(issue(342, "x", &["design-product"])),
            ],
            format!("worker owner-comment {}", review(341)),
            &[PRODUCT],
        ),
        (
            vec![
                review_feed(341),
                prs(design341("Closes #342")),
                issues(issue(342, "x", &["design"])),
            ],
            format!("worker owner-comment {}", review(341)),
            &[TECH],
        ),
        // Route issues by their labels (routes::kind), and routed PRs by their type.
        (
            vec![routed_feed.clone(), route(&["owner-work"])],
            "worker owner-routed #52".into(),
            &[WORKER],
        ),
        (
            vec![routed_feed.clone(), route(&["owner-work", "design"])],
            "design-technical owner-routed #52".into(),
            &[TECH],
        ),
        (
            vec![
                routed_feed.clone(),
                route(&["owner-work", "design-product", "design"]),
            ],
            "design owner-routed #52".into(),
            &[PRODUCT, "ops/tick/design-technical.md step 5"],
        ),
        (
            vec![routed_feed.clone(), routed_pr(&[], "Closes #301")],
            "worker owner-routed #340".into(),
            &[WORKER],
        ),
        (
            vec![
                routed_feed.clone(),
                routed_pr(&["design"], "Closes #342"),
                issues(issue(342, "x", &["design"])),
            ],
            "worker owner-routed #340".into(),
            &[TECH],
        ),
        (
            repeat,
            format!("worker owner-repeat {x}"),
            &["ops/TICK.md §2 rule a (a repeated pick)"],
        ),
        (
            vec![],
            "planner".into(),
            &[PLANNER, "ops/tick/design-technical.md step 5"],
        ),
        (
            vec![("queue.md", None)],
            "planner due".into(),
            &[PLANNER, "ops/tick/design-technical.md step 5"],
        ),
        (
            vec![
                today.clone(),
                issues(filed(702, &[], M0, "2026-11-24T05:01:00Z")),
            ],
            "planner new-issues".into(),
            &[PLANNER, "ops/tick/design-technical.md step 5"],
        ),
        (vec![today], "idle".into(), &[]),
    ];
    for (changes, want, files) in rows {
        let o = run_with(&changes).unwrap();
        assert_eq!(
            o.status.code(),
            Some(0),
            "{want}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        let out = String::from_utf8(o.stdout).unwrap();
        assert_eq!(out.lines().next(), Some(want.as_str()), "{out}");
        let load = load_lines(&out);
        for f in files {
            assert!(load.contains(f), "{want}: no `- {f}` in Load:\n{out}");
        }
        // idle, and owner-repeat (the core's rule a alone, R1.7 of PR #826): no type file.
        if !files.iter().any(|f| f.starts_with("ops/tick/")) {
            assert!(
                !load.iter().any(|l| l.starts_with("ops/tick/")),
                "{want}: a type file in Load:\n{out}"
            );
        }
    }
}

/// ADR 0028 clause 4: each pick's lesson files, at the end of its `Load:` list. A fixed set for
/// rules b, e and f (`judge-ci`, `tooling`), then the `lessons` files of the `area:` of the
/// issue the pick names (a PR: the issue it closes), each once; nothing for `idle`,
/// `owner-repeat`, `design-window` and the picks that name no issue.
#[test]
fn every_pick_loads_its_lesson_files() {
    const ENGINE: [&str; 2] = ["ops/lessons/engine.md", "ops/lessons/specs.md"];
    const B_E: [&str; 2] = ["ops/lessons/judge-ci.md", "ops/lessons/tooling.md"];
    const PROCESS: [&str; 2] = ["ops/lessons/tooling.md", "ops/lessons/judge-ci.md"];
    let areas = set(
        "areas.toml",
        AREAS
            .replace(
                "name = \"engine\"\n",
                "name = \"engine\"\nlessons = [\"engine\", \"specs\"]\n",
            )
            .replace(
                "name = \"process\"\n",
                "name = \"process\"\nlessons = [\"tooling\", \"judge-ci\"]\n",
            )
            .replace("name = \"records\"\n", "name = \"records\"\nlessons = []\n"),
    );
    // `all-issues.json`: each (number, labels).
    let all = |list: &[(u64, &[&str])]| {
        let items: Vec<String> = list
            .iter()
            .map(|(n, l)| {
                format!(
                    r#"{{"number":{n},"milestone":null,"labels":{},"closedAt":null}}"#,
                    labels(l)
                )
            })
            .collect();
        set("all-issues.json", format!("[{}]", items.join(",")))
    };
    let issues = |i: String| plus("issues.json", &[i]);
    let prs = |p: String| set("prs.json", format!("[{p}]"));
    let review = "https://github.com/jacobdam/jpdf3/pull/551#pullrequestreview-9";
    let red = set(
        "runs.json",
        format!("[{}]", run_entry(20, "completed", "failure", "push")),
    );
    // (fixture, first line, its lesson lines in order)
    let rows: Vec<(Changes, String, Vec<&str>)> = vec![
        (
            vec![
                issues(ready(700, "M0", &[], "")),
                all(&[(700, &["area:engine"])]),
            ],
            "worker ready #700".into(),
            ENGINE.to_vec(),
        ),
        (
            vec![
                issues(ready(700, "M0", &[], "")),
                all(&[(700, &["area:process"])]),
            ],
            "worker ready #700".into(),
            PROCESS.to_vec(),
        ),
        // `records` lists no file; no `area:`, two of them, or an unknown one: no area files.
        (
            vec![
                issues(ready(700, "M0", &[], "")),
                all(&[(700, &["area:records"])]),
            ],
            "worker ready #700".into(),
            vec![],
        ),
        (
            vec![issues(ready(700, "M0", &[], "")), all(&[(700, &["ready"])])],
            "worker ready #700".into(),
            vec![],
        ),
        (
            vec![
                issues(ready(700, "M0", &[], "")),
                all(&[(700, &["area:engine", "area:process"])]),
            ],
            "worker ready #700".into(),
            vec![],
        ),
        (
            vec![
                issues(ready(700, "M0", &[], "")),
                all(&[(700, &["area:Engine"])]),
            ],
            "worker ready #700".into(),
            vec![],
        ),
        // Another issue's area is not this one's.
        (
            vec![
                issues(ready(700, "M0", &[], "")),
                all(&[(701, &["area:engine"])]),
            ],
            "worker ready #700".into(),
            vec![],
        ),
        // An own PR: the issue it closes, never the PR's own number.
        (
            vec![
                prs(pr(341, "OPEN", "Closes #343", "t/343-a", &[], "[]")),
                all(&[(343, &["area:engine"]), (341, &["area:process"])]),
            ],
            "worker own-pr #341".into(),
            ENGINE.to_vec(),
        ),
        (
            vec![
                prs(pr(341, "OPEN", "", "t/1-a", &[], "[]")),
                all(&[(341, &["area:engine"])]),
            ],
            "worker own-pr #341".into(),
            vec![],
        ),
        // A review body on PR #551, which closes #510 (the URL's number is a PR in prs.json).
        (
            vec![
                feed_plus(&[feed_comment("review", review, FLOOR)]),
                plus(
                    "prs.json",
                    &[pr(551, "OPEN", "Closes #510", "t/510-mem", &[], "[]")],
                ),
                all(&[(510, &["area:engine"])]),
            ],
            format!("worker owner-comment {review}"),
            ENGINE.to_vec(),
        ),
        // Rules b, e and f: the fixed sets, then the issue's area files not already listed.
        (
            vec![red.clone()],
            "worker main-red run 20".into(),
            B_E.to_vec(),
        ),
        (
            vec![red, all(&[(20, &["area:engine"])])],
            "worker main-red run 20".into(),
            B_E.to_vec(),
        ),
        (
            vec![
                issues(issue(600, "f", &["flaky"])),
                all(&[(600, &["area:engine"])]),
            ],
            "worker flaky #600".into(),
            [B_E, ENGINE].concat(),
        ),
        (
            vec![
                issues(issue(600, "f", &["flaky"])),
                all(&[(600, &["area:process"])]),
            ],
            "worker flaky #600".into(),
            B_E.to_vec(),
        ),
        (
            vec![issues(full_issue(
                610,
                "nightly: x",
                &["bug"],
                NIGHTLY_BODY,
                "null",
            ))],
            "worker nightly #610".into(),
            B_E.to_vec(),
        ),
        (
            vec![set(
                "worktrees.txt",
                "worktree /w/e\nHEAD f\nbranch refs/heads/t/9-z\n".to_owned(),
            )],
            "worker leftover-worktree t/9-z".into(),
            vec!["ops/lessons/tooling.md"],
        ),
        // Other worker kinds have no fixed set.
        (
            vec![
                issues(issue(500, "x", &["crash"])),
                all(&[(500, &["area:engine"])]),
            ],
            "worker crash-security #500".into(),
            ENGINE.to_vec(),
        ),
        (
            vec![issues(issue(400, "next-session: x", &["bug"]))],
            "worker scheduler-bug #400".into(),
            vec![],
        ),
        (
            vec![
                issues(issue(650, "d", &["design", "ready"])),
                all(&[(650, &["area:engine"])]),
            ],
            "design-technical design-issue #650".into(),
            ENGINE.to_vec(),
        ),
        (
            vec![
                with_pr(&design_pr(320, EARLY, &reviewed(EARLY), &[])),
                design_ready(&[(320, &[])]),
                issues(issue(321, "adr", &["design", "owner-todo"])),
                all(&[(321, &["area:engine"])]),
            ],
            "worker design-window #320".into(),
            vec![],
        ),
        (
            vec![all(&[(1, &["area:engine"])])],
            "planner".into(),
            vec![],
        ),
        (
            vec![
                set(
                    "records.txt",
                    records(&[("ops/journal/2026-11-24/0500-p.md", "- Session: planner")]),
                ),
                all(&[(1, &["area:engine"])]),
            ],
            "idle".into(),
            vec![],
        ),
    ];
    // The repeated pick (#680): the review body on PR #551, logged twice with its state. Its
    // issue has an area, but an owner-repeat session only posts one note.
    let x = "https://github.com/jacobdam/jpdf3/pull/551#pullrequestreview-7249177002";
    let mut repeat: Changes = vec![
        feed_plus(&[feed_comment("review", x, "2026-11-29T02:02:56Z")]),
        issues(issue(510, "memory", &["bug"])),
        plus(
            "prs.json",
            &[pr(551, "OPEN", "Closes #510", "t/510-mem", &[], "[]")],
        ),
        all(&[(510, &["area:engine"])]),
        areas.clone(),
    ];
    let first = String::from_utf8(run_with(&repeat).unwrap().stdout).unwrap();
    // The repeated pick itself loads them.
    assert!(first.contains("- ops/lessons/specs.md\n"), "{first}");
    let s = item_state(&first).expect("a state note");
    let line = format!("worker owner-comment {x}");
    repeat.push(set(
        "picks.tsv",
        format!(
            "{}{}",
            log_pick("2026-11-29T03:28:00Z", &line, &s),
            log_pick("2026-11-29T03:38:00Z", &line, &s)
        ),
    ));
    let mut rows = rows;
    rows.push((repeat, format!("worker owner-repeat {x}"), vec![]));
    for (mut changes, want, files) in rows {
        changes.push(areas.clone());
        let o = run_with(&changes).unwrap();
        assert_eq!(
            o.status.code(),
            Some(0),
            "{want}: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        let out = String::from_utf8(o.stdout).unwrap();
        assert_eq!(out.lines().next(), Some(want.as_str()), "{out}");
        let load = load_lines(&out);
        let tail = &load[load.len().saturating_sub(files.len())..];
        assert_eq!(tail, files.as_slice(), "{want}: Load:\n{out}");
        let lessons = load
            .iter()
            .filter(|l| l.starts_with("ops/lessons/"))
            .count();
        assert_eq!(lessons, files.len(), "{want}: Load:\n{out}");
    }
}

// #896 (owner instruction on #894, items 1-4): one `worker design-window` pick lists every due
// design PR, lowest number first, at most 25; the first line names the first.
#[test]
fn step3_design_window_batch() {
    let issue_todo = plus(
        "issues.json",
        &[issue(321, "adr", &["design", "owner-todo"])],
    );
    let p320 = design_pr(320, EARLY, &reviewed(EARLY), &[]);
    let p318 = design_pr(318, EARLY, &reviewed(EARLY), &[]).replace("Closes #321", "Closes #319");
    let brief = |changes: &[(&'static str, Option<String>)]| {
        String::from_utf8(run_with(changes).unwrap().stdout).unwrap()
    };
    // Two due, each closing its own issue, in reversed list order: the whole brief.
    assert_eq!(
        brief(&[
            plus("prs.json", &[p320.clone(), p318.clone()]),
            design_ready(&[(320, &[]), (318, &[])]),
            issue_todo.clone(),
        ]),
        "worker design-window #318\n\nRule: c (own design PRs past their 24-hour window or approved by the owner's /approve, ADR 0011 §7: for each listed PR, enable auto-merge, remove owner-todo from its issue; one records PR, #896)\n\
         Load:\n- gh pr view 318 --comments\n- gh issue view 319 --comments\n- gh pr view 320 --comments\n- gh issue view 321 --comments\n- ops/tick/design-technical.md step 5\n- ops/tick/record.md\n\
         Notes:\n- design window due: PR #318 (past its 24-hour window)\n- design window due: PR #320 (past its 24-hour window)\n- worktree on t/298-x: its PRs (#299) are merged or closed; remove it\n"
    );
    // Two closing one issue: it is listed once, after the first PR.
    let same = design_pr(318, EARLY, &reviewed(EARLY), &[]);
    assert!(
        brief(&[
            plus("prs.json", &[p320.clone(), same]),
            design_ready(&[(320, &[]), (318, &[])]),
            issue_todo.clone(),
        ])
        .contains(
            "Load:\n- gh pr view 318 --comments\n- gh issue view 321 --comments\n- gh pr view 320 --comments\n- ops/tick/design-technical.md step 5\n"
        ),
        "two closing one issue"
    );
    // One approved, one past its window: each note says which.
    let fresh = design_pr(320, REVIEW_AT, &reviewed(REVIEW_AT), &[]);
    let got = brief(&[
        plus("prs.json", &[fresh.clone(), p318.clone()]),
        design_ready(&[(320, &[REVIEW_AT]), (318, &[])]),
        issue_todo.clone(),
        holds(&[(
            320,
            &[comment("jacobdam", "/approve", AFTER_REVIEW, APPROVE_URL)],
        )]),
    ]);
    assert!(
        got.contains(
            "- design window due: PR #318 (past its 24-hour window)\n- design window due: PR #320 (approved by the owner's /approve)\n"
        ),
        "{got}"
    );
    // Near miss: the second still in its window. The single-PR brief, no batch note.
    let got = brief(&[
        plus("prs.json", &[fresh, p318]),
        design_ready(&[(320, &[REVIEW_AT]), (318, &[])]),
        issue_todo.clone(),
    ]);
    assert!(
        got.starts_with(
            "worker design-window #318\n\nRule: c (own design PR past its 24-hour window, ADR 0011 §7: enable auto-merge, remove owner-todo from its issue)\n\
             Load:\n- gh pr view 318 --comments\n- gh issue view 319 --comments\n- ops/tick/design-technical.md step 5\n"
        ),
        "{got}"
    );
    assert!(!got.contains("design window"), "{got}");

    // The cap: 26 due list the lowest 25 and note the rest; 27 note two; 25 due note nothing
    // more.
    let many = |n: u64, extra: &[(&'static str, Option<String>)]| {
        let nums: Vec<u64> = (1000..1000 + n).rev().collect();
        let prs: Vec<String> = nums
            .iter()
            .map(|k| design_pr(*k, EARLY, &reviewed(EARLY), &[]))
            .collect();
        let empty: &[&str] = &[];
        let ready: Vec<(u64, &[&str])> = nums.iter().map(|k| (*k, empty)).collect();
        let mut c = vec![
            plus("prs.json", &prs),
            design_ready(&ready),
            issue_todo.clone(),
        ];
        c.extend(extra.iter().cloned());
        brief(&c)
    };
    let got = many(26, &[]);
    assert!(got.starts_with("worker design-window #1000\n"), "{got}");
    assert!(got.contains("- gh pr view 1024 --comments\n"), "{got}");
    assert!(!got.contains("gh pr view 1025"), "{got}");
    assert!(!got.contains("PR #1025"), "{got}");
    assert!(
        got.contains("- design window: due design PRs not listed: 1; they wait for the next design-window pick (at most 25 per brief, #896)\n"),
        "{got}"
    );
    let got = many(27, &[]);
    assert!(
        got.contains("- design window: due design PRs not listed: 2; they wait for the next design-window pick (at most 25 per brief, #896)\n"),
        "{got}"
    );
    let got = many(25, &[]);
    assert!(
        got.contains("- design window due: PR #1024 (past its 24-hour window)\n"),
        "{got}"
    );
    assert!(!got.contains("not listed"), "{got}");

    // An approval that counts on a due PR past the cap is left out of step 1 too (R1.3): the
    // pick stays the design window's, and the next one lists that PR. Near miss: without the
    // approval the PR is still in its window, and the feed's comment is step 1's.
    let late = "https://github.com/jacobdam/jpdf3/pull/1025#issuecomment-78";
    let late_pr = design_pr(1025, REVIEW_AT, &reviewed(REVIEW_AT), &[]);
    let past_cap = |cmds: &[String]| {
        let nums: Vec<u64> = (1000..1025).collect();
        let mut prs: Vec<String> = nums
            .iter()
            .map(|k| design_pr(*k, EARLY, &reviewed(EARLY), &[]))
            .collect();
        prs.push(late_pr.clone());
        let empty: &[&str] = &[];
        let mut ready: Vec<(u64, &[&str])> = nums.iter().map(|k| (*k, empty)).collect();
        ready.push((1025, &[REVIEW_AT]));
        pick(&[
            plus("prs.json", &prs),
            design_ready(&ready),
            issue_todo.clone(),
            holds(&[(1025, cmds)]),
            feed_plus(&[feed_comment("comment", late, AFTER_REVIEW)]),
        ])
    };
    assert_eq!(
        past_cap(&[comment("jacobdam", "/approve", AFTER_REVIEW, late)]),
        "worker design-window #1000"
    );
    assert_eq!(past_cap(&[]), format!("owner-feed {late}"));
}
