//! `cargo xtask issue-lint --from` on built fixtures (specs/tooling/issue-lint.md). The base
//! fixture is clean; each case adds one issue with one problem, next to a near miss that
//! passes, with every other problem absent.
#![forbid(unsafe_code)]

use std::fs;
use std::io;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

const AREAS: &str = r#"
[capacity]
product = 3
ops = 1
window = 12

[[area]]
name = "engine"
kind = "product"
lessons = ["engine", "specs"]
paths = ["crates/jpdf-engine/", "tools/jpdf-cli/main.rs"]

[[area]]
name = "process"
kind = "process"
lessons = []
paths = ["ops/"]

[[area]]
name = "records"
kind = "process"
lessons = ["tooling"]
paths = ["ops/journal/"]
"#;
const TREE: &str = "crates/jpdf-engine/src/lib.rs\ntools/jpdf-cli/main.rs\nops/TICK.md\nops/journal/a.md\n\
     ops/lessons/engine.md\nops/lessons/specs.md\nops/lessons/tooling.md\n";

fn issue(n: u64, labels: &[&str], body: &str) -> String {
    in_milestone(n, labels, body, None)
}

/// An issue in milestone `m` (`None`: no milestone).
fn in_milestone(n: u64, labels: &[&str], body: &str, m: Option<&str>) -> String {
    let l: Vec<String> = labels
        .iter()
        .map(|name| format!(r#"{{"id":"LA_x","name":{name:?},"description":"","color":"0E8A16"}}"#))
        .collect();
    let m = m.map_or("null".to_owned(), |m| {
        format!(r#"{{"number":3,"title":{m:?},"state":"open"}}"#)
    });
    format!(
        r#"{{"body":{body:?},"labels":[{}],"milestone":{m},"number":{n}}}"#,
        l.join(",")
    )
}

/// The open milestones: M1 is current, M2 later, `Ops` and a near-miss title beside them.
const MILESTONES: &str = r#"[{"title":"M2","number":4},{"title":"Ops","number":12},{"title":"M1","number":3},{"title":"Mx","number":9}]"#;

fn clean(n: u64) -> String {
    issue(n, &["ready", "area:engine", "origin:owner"], "Scope: x")
}

fn dir_with(areas: &str, tree: &str, issues: &str) -> io::Result<PathBuf> {
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
        "issue-lint-{}-{}",
        std::process::id(),
        N.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d)?;
    fs::write(d.join("areas.toml"), areas)?;
    fs::write(d.join("tree.txt"), tree)?;
    fs::write(d.join("issues.json"), issues)?;
    fs::write(d.join("milestones.json"), MILESTONES)?;
    Ok(d)
}

fn run_dir(d: &PathBuf) -> io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["issue-lint", "--from"])
        .arg(d)
        .output()
}

fn lint(issues: &[String]) -> io::Result<Output> {
    run_dir(&dir_with(AREAS, TREE, &format!("[{}]", issues.join(",")))?)
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// The base issues plus `extra`: exit 1 and exactly `want` as the problem lines.
fn reports(extra: String, want: &[&str]) -> io::Result<()> {
    let o = lint(&[clean(1), extra, clean(3)])?;
    let out = stdout(&o);
    let problems: Vec<&str> = out
        .lines()
        .filter(|l| !l.starts_with("issue-lint: "))
        .collect();
    assert_eq!(problems, want, "{out}");
    assert_eq!(o.status.code(), Some(1), "{out}");
    let summary = format!(
        "issue-lint: {} problem(s) in 1 of 3 open issues",
        want.len()
    );
    assert!(out.ends_with(&format!("{summary}\n")), "{out}");
    Ok(())
}

/// The base issues plus `extra`: exit 0, no problem.
fn passes(extra: String) -> io::Result<()> {
    let o = lint(&[clean(1), extra, clean(3)])?;
    let out = stdout(&o);
    assert_eq!(out, "issue-lint: 3 open issues, no problems\n", "{out}");
    assert_eq!(o.status.code(), Some(0));
    Ok(())
}

#[test]
fn base_is_clean() -> io::Result<()> {
    passes(clean(2))?;
    Ok(())
}

#[test]
fn area_label_count() -> io::Result<()> {
    reports(issue(2, &["origin:owner"], ""), &["#2: no area: label"])?;
    reports(
        issue(2, &["area:engine", "area:process", "origin:owner"], ""),
        &["#2: 2 area: labels"],
    )?;
    passes(issue(
        2,
        &["area:records", "origin:owner", "areas", "arena:x"],
        "",
    ))?;
    Ok(())
}

#[test]
fn unknown_area_labels() -> io::Result<()> {
    for bad in [
        "Area:engine",
        "AREA:engine",
        "area: engine",
        "area:",
        "area:Engine",
        "area:ui",
    ] {
        reports(
            issue(2, &[bad, "origin:owner"], ""),
            &[&format!("#2: unknown area label {bad:?}")],
        )?;
    }
    reports(
        issue(2, &["area:engine", "area:x", "origin:owner"], ""),
        &["#2: 2 area: labels", "#2: unknown area label \"area:x\""],
    )?;
    Ok(())
}

#[test]
fn origin_label_count_and_values() -> io::Result<()> {
    reports(issue(2, &["area:engine"], ""), &["#2: no origin: label"])?;
    reports(
        issue(2, &["area:engine", "origin:owner", "origin:audit"], ""),
        &["#2: 2 origin: labels"],
    )?;
    for bad in [
        "Origin:owner",
        "origin:Owner",
        "origin: owner",
        "origin:",
        "origin:bot",
    ] {
        reports(
            issue(2, &["area:engine", bad], ""),
            &[&format!("#2: unknown origin label {bad:?}")],
        )?;
    }
    for good in ["owner", "review", "audit", "qc", "discovery"] {
        passes(issue(2, &["area:engine", &format!("origin:{good}")], ""))?;
    }
    Ok(())
}

#[test]
fn follow_up_needs_its_line() -> io::Result<()> {
    reports(
        issue(2, &["area:engine", "origin:follow-up"], "Scope: x"),
        &["#2: origin:follow-up without a Follow-up of: #N line"],
    )?;
    passes(issue(
        2,
        &["area:engine", "origin:follow-up"],
        "Scope: x\r\n  Follow-up of: #7 \r\nmore",
    ))?;
    Ok(())
}

#[test]
fn malformed_follow_up_lines() -> io::Result<()> {
    for bad in [
        "Follow-up of: #0",
        "Follow-up of: #07",
        "Follow-up of: 7",
        "Follow-up of: #7, #8",
        "follow-up of: #7",
        "FOLLOW-UP OF: #7",
        "Follow-up of: #18446744073709551616",
        "Follow-up of:",
    ] {
        let body = format!("x\n{bad}\n");
        reports(
            issue(2, &["area:engine", "origin:follow-up"], &body),
            &[
                &format!("#2: malformed Follow-up of: line {bad:?}"),
                "#2: origin:follow-up without a Follow-up of: #N line",
            ],
        )?;
    }
    // A line that only mentions it isn't one.
    passes(issue(
        2,
        &["area:engine", "origin:owner"],
        "See the Follow-up of: #7 line\n- Follow-up of: #7",
    ))?;
    Ok(())
}

#[test]
fn control_characters_are_escaped() -> io::Result<()> {
    let o = lint(&[
        clean(1),
        issue(2, &["area:engine\n#9: forged", "origin:owner"], ""),
    ])?;
    let out = stdout(&o);
    assert!(
        out.starts_with("#2: unknown area label \"area:engine\\n#9: forged\"\nissue-lint: "),
        "{out}"
    );
    Ok(())
}

#[test]
fn follow_up_line_on_another_origin() -> io::Result<()> {
    reports(
        issue(2, &["area:engine", "origin:review"], "Follow-up of: #7"),
        &["#2: Follow-up of: line but origin is not follow-up"],
    )?;
    // Two known origins: only the count is reported.
    reports(
        issue(
            2,
            &["area:engine", "origin:owner", "origin:review"],
            "Follow-up of: #7",
        ),
        &["#2: 2 origin: labels"],
    )?;
    // No known origin: only the origin problem is reported.
    reports(
        issue(2, &["area:engine"], "Follow-up of: #7"),
        &["#2: no origin: label"],
    )?;
    Ok(())
}

#[test]
fn one_parent_and_not_itself() -> io::Result<()> {
    reports(
        issue(
            2,
            &["area:engine", "origin:follow-up"],
            "Follow-up of: #7\nFollow-up of: #8",
        ),
        &["#2: 2 Follow-up of: lines"],
    )?;
    reports(
        issue(2, &["area:engine", "origin:follow-up"], "Follow-up of: #2"),
        &["#2: Follow-up of: itself"],
    )?;
    passes(issue(
        2,
        &["area:engine", "origin:follow-up"],
        "Follow-up of: #1",
    ))?;
    Ok(())
}

#[test]
fn issues_are_reported_in_number_order() -> io::Result<()> {
    let o = lint(&[
        issue(9, &["area:engine"], ""),
        clean(5),
        issue(4, &["origin:qc"], ""),
    ])?;
    assert_eq!(
        stdout(&o),
        "#4: no area: label\n#9: no origin: label\nissue-lint: 2 problem(s) in 2 of 3 open issues\n"
    );
    assert_eq!(o.status.code(), Some(1));
    Ok(())
}

#[test]
fn area_paths_must_match_tracked_files() -> io::Result<()> {
    let tree = format!("crates/jpdf-engine/src/lib.rs\nops/TICK.md\nops/journal/a.md\n{LESSONS}");
    let o = run_dir(&dir_with(AREAS, &tree, &format!("[{}]", clean(1)))?)?;
    assert_eq!(
        stdout(&o),
        "ops/areas.toml: path tools/jpdf-cli/main.rs of area engine matches no tracked file\n\
         issue-lint: 1 problem(s) in 0 of 1 open issues\n"
    );
    assert_eq!(o.status.code(), Some(1));
    // A directory path needs a file under it, not a sibling with the same prefix.
    let tree = format!(
        "crates/jpdf-engine-x/a.rs\ntools/jpdf-cli/main.rs\nops/TICK.md\nops/journal/a.md\n{LESSONS}"
    );
    let o = run_dir(&dir_with(AREAS, &tree, &format!("[{}]", clean(1)))?)?;
    assert!(stdout(&o).starts_with("ops/areas.toml: path crates/jpdf-engine/ of area engine"));
    assert_eq!(o.status.code(), Some(1));
    Ok(())
}

/// The lesson files `AREAS` names.
const LESSONS: &str = "ops/lessons/engine.md\nops/lessons/specs.md\nops/lessons/tooling.md\n";

#[test]
fn lessons_names_must_match_tracked_files() -> io::Result<()> {
    // ADR 0028 clause 4: each name is `ops/lessons/<name>.md` in the tracked files. The base
    // case (`base_is_clean`) has all three; here one is missing, one is a near miss (another
    // directory) and an area without the key is reported. `lessons = []` (process) is fine.
    let tree = TREE.replace("ops/lessons/specs.md\n", "ops/lessons/pending/specs.md\n");
    assert_ne!(tree, TREE);
    let areas = AREAS.replace("lessons = [\"tooling\"]\n", "");
    assert_ne!(areas, AREAS);
    let o = run_dir(&dir_with(&areas, &tree, &format!("[{}]", clean(1)))?)?;
    assert_eq!(
        stdout(&o),
        "ops/areas.toml: lessons name specs of area engine names no tracked file ops/lessons/specs.md\n\
         ops/areas.toml: area records has no lessons key (ADR 0028 clause 4)\n\
         issue-lint: 2 problem(s) in 0 of 1 open issues\n"
    );
    assert_eq!(o.status.code(), Some(1));
    Ok(())
}

fn fails_to_run(d: &PathBuf, want: &str) -> io::Result<()> {
    let o = run_dir(d)?;
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(2), "{err}");
    assert!(err.contains(want), "{err} lacks {want}");
    assert!(o.stdout.is_empty());
    Ok(())
}

#[test]
fn nothing_checked_fails() -> io::Result<()> {
    fails_to_run(&dir_with(AREAS, TREE, "[]")?, "open issue list is empty")?;
    fails_to_run(
        &dir_with(AREAS, "\n", &format!("[{}]", clean(1)))?,
        "tracked-file list is empty",
    )?;
    Ok(())
}

#[test]
fn bad_inputs_fail() -> io::Result<()> {
    let one = format!("[{}]", clean(1));
    fails_to_run(&dir_with("", TREE, &one)?, "ops/areas.toml: no [[area]]")?;
    fails_to_run(
        &dir_with(
            &AREAS.replace("kind = \"product\"", "kind = \"x\""),
            TREE,
            &one,
        )?,
        "not product or process",
    )?;
    for (json, want) in [
        ("{}", "not a JSON list"),
        ("[", "gh issue list"),
        (r#"[{"labels":[],"body":""}]"#, "without a number"),
        (
            r#"[{"number":"1","labels":[],"body":""}]"#,
            "without a number",
        ),
        (
            r#"[{"number":-1,"labels":[],"body":""}]"#,
            "bad issue number",
        ),
        (r#"[{"number":1,"body":""}]"#, "no labels list"),
        (
            r#"[{"number":1,"labels":[{"id":"x"}],"body":""}]"#,
            "label without a name",
        ),
        (r#"[{"number":1,"labels":[]}]"#, "no body string"),
        (
            r#"[{"number":1,"labels":[],"body":null}]"#,
            "no body string",
        ),
    ] {
        fails_to_run(&dir_with(AREAS, TREE, json)?, want)?;
    }
    let d = dir_with(AREAS, TREE, &one)?;
    fs::remove_file(d.join("tree.txt")).expect("rm");
    fails_to_run(&d, "tree.txt")?;
    Ok(())
}

#[test]
fn bad_arguments_fail() -> io::Result<()> {
    for args in [&["issue-lint", "--from"][..], &["issue-lint", "--json"][..]] {
        let o = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(args)
            .output()
            .expect("run xtask");
        assert_eq!(o.status.code(), Some(2));
    }
    Ok(())
}

fn many(count: u64) -> String {
    let all: Vec<String> = (1..=count).map(clean).collect();
    format!("[{}]", all.join(","))
}

#[test]
fn list_below_limit_runs() -> io::Result<()> {
    let o = run_dir(&dir_with(AREAS, TREE, &many(999))?)?;
    assert_eq!(stdout(&o), "issue-lint: 999 open issues, no problems\n");
    assert_eq!(o.status.code(), Some(0));
    Ok(())
}

#[test]
fn list_at_limit_fails() -> io::Result<()> {
    fails_to_run(&dir_with(AREAS, TREE, &many(1000))?, "may be cut off")?;
    Ok(())
}

// ADR 0027 task 5 (#808): the label rules of clauses 3, 4 and 7, and the `[capacity]` table.

/// A product issue (`area:engine`, `origin:owner`) with `extra` labels in milestone `m`.
fn labelled(n: u64, extra: &[&str], m: Option<&str>) -> String {
    let mut l = vec!["area:engine", "origin:owner"];
    l.extend_from_slice(extra);
    in_milestone(n, &l, "Scope: x", m)
}

/// A process issue (`area:process`) with `extra` labels in milestone `m`.
fn process_issue(n: u64, extra: &[&str], m: Option<&str>) -> String {
    let mut l = vec!["area:process", "origin:owner"];
    l.extend_from_slice(extra);
    in_milestone(n, &l, "Scope: x", m)
}

#[test]
fn both_tracks_on_one_issue() -> io::Result<()> {
    reports(
        labelled(
            2,
            &["security", "sev:medium", "ops-security", "ops-sev:medium"],
            Some("M10"),
        ),
        &[
            "#2: both security and ops-security",
            "#2: both sev: and ops-sev: labels",
        ],
    )?;
    reports(
        labelled(2, &["security", "ops-security", "ops-sev:low"], Some("Ops")),
        &["#2: both security and ops-security"],
    )?;
    // `sev:*` on an ops-track issue without `security`: reported on its own (ADR 0027 clause 7).
    reports(
        process_issue(
            2,
            &["ops-security", "ops-sev:high", "sev:high"],
            Some("Ops"),
        ),
        &["#2: both sev: and ops-sev: labels"],
    )?;
    // Wrong case is another label (matched exactly): `Security` is not `security`.
    passes(process_issue(
        2,
        &["Security", "ops-security", "ops-sev:high"],
        Some("Ops"),
    ))?;
    // Near misses: one track each.
    passes(labelled(2, &["security", "sev:medium"], Some("M10")))?;
    passes(process_issue(
        2,
        &["ops-security", "ops-sev:high"],
        Some("Ops"),
    ))?;
    Ok(())
}

#[test]
fn ops_security_has_one_ops_sev() -> io::Result<()> {
    reports(
        process_issue(2, &["ops-security"], Some("Ops")),
        &["#2: ops-security with 0 ops-sev: labels"],
    )?;
    reports(
        process_issue(
            2,
            &["ops-security", "ops-sev:high", "ops-sev:low"],
            Some("Ops"),
        ),
        &["#2: ops-security with 2 ops-sev: labels"],
    )?;
    reports(
        process_issue(2, &["ops-tier:1", "ops-sev:high"], Some("Ops")),
        &["#2: ops-sev: label without ops-security"],
    )?;
    // Near miss: exactly one, and labels that only look like one (matched exactly).
    passes(process_issue(
        2,
        &["ops-security", "ops-sev:critical"],
        Some("Ops"),
    ))?;
    passes(process_issue(
        2,
        &["ops-tier:2", "Ops-sev:high"],
        Some("Ops"),
    ))?;
    Ok(())
}

#[test]
fn ops_issue_has_one_ops_label() -> io::Result<()> {
    reports(
        process_issue(2, &[], Some("Ops")),
        &["#2: in Ops with 0 of ops-tier:1, ops-tier:2, ops-tier:3, ops-security"],
    )?;
    reports(
        process_issue(2, &["ops-tier:1", "ops-tier:3"], Some("Ops")),
        &["#2: in Ops with 2 of ops-tier:1, ops-tier:2, ops-tier:3, ops-security"],
    )?;
    reports(
        process_issue(
            2,
            &["ops-tier:2", "ops-security", "ops-sev:low"],
            Some("Ops"),
        ),
        &["#2: in Ops with 2 of ops-tier:1, ops-tier:2, ops-tier:3, ops-security"],
    )?;
    // Near misses: one label; a label outside `Ops` (no rule there); `ops` and `OPS` are other
    // milestones; a tier-like label that isn't one.
    for one in ["ops-tier:1", "ops-tier:2", "ops-tier:3"] {
        passes(process_issue(2, &[one], Some("Ops")))?;
    }
    passes(process_issue(2, &[], Some("M1")))?;
    passes(process_issue(2, &[], Some("ops")))?;
    passes(process_issue(2, &[], Some("OPS")))?;
    passes(process_issue(2, &[], None))?;
    reports(
        process_issue(2, &["ops-tier:4"], Some("Ops")),
        &["#2: in Ops with 0 of ops-tier:1, ops-tier:2, ops-tier:3, ops-security"],
    )?;
    // Wrong case is another label: `OPS-TIER:1` and `Ops-Security` are not Ops labels.
    for wrong in ["OPS-TIER:1", "Ops-Tier:2", "Ops-Security"] {
        reports(
            process_issue(2, &[wrong], Some("Ops")),
            &["#2: in Ops with 0 of ops-tier:1, ops-tier:2, ops-tier:3, ops-security"],
        )?;
    }
    Ok(())
}

#[test]
fn exit_path_in_the_current_milestone_on_product_issues() -> io::Result<()> {
    passes(labelled(2, &["exit-path"], Some("M1")))?;
    reports(
        labelled(2, &["exit-path"], Some("M2")),
        &["#2: exit-path outside the current milestone M1"],
    )?;
    reports(
        labelled(2, &["exit-path"], None),
        &["#2: exit-path outside the current milestone M1"],
    )?;
    reports(
        process_issue(2, &["exit-path"], Some("M1")),
        &["#2: exit-path on a process-area issue"],
    )?;
    reports(
        process_issue(2, &["exit-path", "ops-tier:1"], Some("Ops")),
        &[
            "#2: exit-path outside the current milestone M1",
            "#2: exit-path on a process-area issue",
        ],
    )?;
    // Near miss: a label that only starts like it.
    passes(labelled(2, &["exit-paths"], Some("M2")))?;
    passes(labelled(2, &["Exit-Path"], Some("M2")))?;
    passes(process_issue(2, &["EXIT-PATH", "ops-tier:1"], Some("Ops")))?;
    // No current milestone: an `exit-path` label anywhere is reported.
    let d = dir_with(
        AREAS,
        TREE,
        &format!(
            "[{},{},{}]",
            clean(1),
            labelled(2, &["exit-path"], Some("M1")),
            clean(3)
        ),
    )?;
    fs::write(
        d.join("milestones.json"),
        r#"[{"title":"Ops"},{"title":"M"},{"title":"M1x"}]"#,
    )?;
    let o = run_dir(&d)?;
    assert!(
        stdout(&o).starts_with("#2: exit-path with no current milestone\n"),
        "{}",
        stdout(&o)
    );
    assert_eq!(o.status.code(), Some(1));
    // The same with the issue in no milestone (none is not the missing current one).
    let d = dir_with(
        AREAS,
        TREE,
        &format!("[{},{}]", clean(1), labelled(2, &["exit-path"], None)),
    )?;
    fs::write(d.join("milestones.json"), r#"[{"title":"Ops"}]"#)?;
    let o = run_dir(&d)?;
    assert_eq!(
        stdout(&o),
        "#2: exit-path with no current milestone\nissue-lint: 1 problem(s) in 1 of 2 open issues\n"
    );
    assert_eq!(o.status.code(), Some(1));
    // Read as next-session reads it (`next_session::milestone_number`): a 20-digit title that
    // fits in u64 is a number, so `M00000000000000000001` (1) is current, not `M2`.
    let d = dir_with(
        AREAS,
        TREE,
        &format!("[{},{}]", clean(1), labelled(2, &["exit-path"], Some("M2"))),
    )?;
    fs::write(
        d.join("milestones.json"),
        r#"[{"title":"M2"},{"title":"M00000000000000000001"}]"#,
    )?;
    let o = run_dir(&d)?;
    assert!(
        stdout(&o)
            .starts_with("#2: exit-path outside the current milestone M00000000000000000001\n"),
        "{}",
        stdout(&o)
    );
    // The current milestone is the smallest number, not the first listed or the smallest text.
    let d = dir_with(
        AREAS,
        TREE,
        &format!(
            "[{},{},{}]",
            clean(1),
            labelled(2, &["exit-path"], Some("M9")),
            clean(3)
        ),
    )?;
    fs::write(
        d.join("milestones.json"),
        r#"[{"title":"M10"},{"title":"M9"}]"#,
    )?;
    let o = run_dir(&d)?;
    assert_eq!(o.status.code(), Some(0), "{}", stdout(&o));
    Ok(())
}

#[test]
fn capacity_table_is_reported_missing() -> io::Result<()> {
    let without = AREAS.replace("[capacity]\nproduct = 3\nops = 1\nwindow = 12\n", "");
    assert_ne!(without, AREAS);
    let o = run_dir(&dir_with(&without, TREE, &format!("[{}]", clean(1)))?)?;
    assert_eq!(
        stdout(&o),
        "ops/areas.toml: no [capacity] table (ADR 0027 clause 1; cargo xtask next-session needs it)\n\
         issue-lint: 1 problem(s) in 0 of 1 open issues\n"
    );
    assert_eq!(o.status.code(), Some(1));
    // A malformed table is an error, not a problem (the parser's unit tests list each shape).
    let bad = AREAS.replace("window = 12", "window = 13");
    fails_to_run(
        &dir_with(&bad, TREE, &format!("[{}]", clean(1)))?,
        "not a multiple",
    )?;
    Ok(())
}

#[test]
fn milestone_inputs_fail() -> io::Result<()> {
    let one = format!("[{}]", clean(1));
    for (json, want) in [
        (
            r#"[{"number":1,"labels":[],"body":""}]"#,
            "no milestone field",
        ),
        (
            r#"[{"number":1,"labels":[],"body":"","milestone":{"number":3}}]"#,
            "milestone without a title",
        ),
        (
            r#"[{"number":1,"labels":[],"body":"","milestone":"M1"}]"#,
            "milestone without a title",
        ),
    ] {
        fails_to_run(&dir_with(AREAS, TREE, json)?, want)?;
    }
    for (json, want) in [
        ("{}", "not a JSON list"),
        ("[", "gh api milestones"),
        (r#"[{"number":3}]"#, "a milestone without a title"),
    ] {
        let d = dir_with(AREAS, TREE, &one)?;
        fs::write(d.join("milestones.json"), json)?;
        fails_to_run(&d, want)?;
    }
    let d = dir_with(AREAS, TREE, &one)?;
    fs::remove_file(d.join("milestones.json"))?;
    fails_to_run(&d, "milestones.json")?;
    // A full page (per_page=100) may be cut off: 100 milestones is exit 2, 99 runs.
    let page = |k: usize| {
        let items: Vec<String> = (1..=k).map(|i| format!(r#"{{"title":"M{i}"}}"#)).collect();
        format!("[{}]", items.join(","))
    };
    let d = dir_with(AREAS, TREE, &one)?;
    fs::write(d.join("milestones.json"), page(100))?;
    fails_to_run(&d, "the list may be cut off")?;
    let d = dir_with(AREAS, TREE, &one)?;
    fs::write(d.join("milestones.json"), page(99))?;
    let o = run_dir(&d)?;
    assert_eq!(o.status.code(), Some(0), "{}", stdout(&o));
    Ok(())
}
