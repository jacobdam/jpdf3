//! End-to-end tests of `cargo xtask metrics --from` on saved inputs (specs/tooling/metrics.md).
#![forbid(unsafe_code)]

use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};

fn run(args: &[&str]) -> std::io::Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .output()
}

fn fixture() -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "tests", "fixtures", "metrics"]
        .iter()
        .collect()
}

/// A fresh, empty directory under cargo's per-target scratch space.
fn scratch(name: &str) -> std::io::Result<PathBuf> {
    let p = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("metrics-{name}"));
    let _ = fs::remove_dir_all(&p);
    fs::create_dir_all(&p)?;
    Ok(p)
}

fn s(p: &std::path::Path) -> String {
    p.to_string_lossy().into_owned()
}

#[test]
fn report_from_saved_inputs() {
    let out = scratch("ok").unwrap();
    let o = run(&[
        "metrics",
        "--from",
        &s(&fixture()),
        "--since",
        "2026-11-15",
        "--until",
        "2026-11-22",
        "--out",
        &s(&out),
    ])
    .unwrap();
    let err = String::from_utf8_lossy(&o.stderr);
    assert_eq!(o.status.code(), Some(0), "{err}");
    let md = String::from_utf8(o.stdout).unwrap();
    assert_eq!(fs::read_to_string(out.join("metrics.md")).unwrap(), md);
    assert!(!out.join("raw").exists(), "--from must not write raw/");
    for want in [
        "# Metrics 2026-11-15 to 2026-11-22\n\nPeriod: given (`--since`).\n",
        "| Merges on main | 2 |\n",
        "| Lines added / deleted (no lockfiles, no generated data) | 13 / 3 |\n",
        "| Merged PRs | 4 |\n",
        "| Closed issues | 2 |\n",
        "| Sessions (non-zero exit) | 2 (1) |\n",
        "| Session time, total | 30 min |\n",
        "| Session time, median | 20 min |\n",
        "| Session time per merged PR | 7.5 min |\n",
        "| Malformed index.tsv rows (skipped) | 1 |\n",
        // #7 has no Lane: line, #9 is light (final check at round 3), #10 declares light but
        // its reviewer answered strict (ADR 0012 §1); #8 has no review.
        "PRs reviewed: 3; median rounds: 2; at the lane's cap (4 rounds strict, 2 light): 1/3 (33%); with a final check: 1/3 (33%); with a design final check: 0/3 (0%).\n",
        "subagent 1/2/1/1, second reviewer 0/0/0/0; regrades: 1.\n",
        "| strict (cap 4, final check round 5) | 2 | 2 | 0/2 (0%) | 0/2 (0%) | 0/2 (0%) |\n",
        "| light (cap 2, final check round 3) | 1 | 3 | 1/1 (100%) | 1/1 (100%) | 0/1 (0%) |\n",
        "| #7 | strict | 2 | no | no | 0/1/1/0 | 0/0/0/0 | 1 |\n",
        "| #9 | light | 3 | yes | no | 1/1/0/0 | 0/0/0/0 | 0 |\n",
        "| #10 | strict | 2 | no | no | 0/0/0/1 | 0/0/0/0 | 0 |\n",
        "`blocked`: 1\n- #3 (12 days): stuck / here\n",
        "`flaky`: 0\n",
        "- docs/audits/0001.md: 2026-11-15 (first)\n",
        "Merges since the last audit record: 2.\n",
        "- docs/retros/0002.md: 2026-11-22 (7 days after the previous one)\n",
        "Days from the last retro record to 2026-11-22: 0.\n",
        "Runs: 4 (failure 3, success 1).\n",
        "Failed runs (conclusion `failure`): main 1, other branches 2.\n",
        "Re-runs (attempt > 1): 2, of which ended in success: 1.",
        "Failing jobs over 2 failed runs read (1 more without job data):\n\n",
        "| policy | 2 |\n| judge-verdict | 1 |\n",
        // #20 opened in the period, #21 the day after; #22 → #21 → #20 is a chain of 3.
        "| engine | 0 | 1 | 0 | n/a | 3 (#22) |\n| (no single area) | 1 | 0 | 2 | 0.0 | - |\n",
    ] {
        assert!(md.contains(want), "missing {want:?} in\n{md}");
    }
    assert!(!md.contains("outside-the-period"), "{md}");
    let json = fs::read_to_string(out.join("metrics.json")).unwrap();
    for want in [
        "\"since\":\"2026-11-15\",\"until\":\"2026-11-22\"",
        "\"merges\":2,\"lines_added\":13,\"lines_deleted\":3,\"merged_prs\":4,\"closed_issues\":2",
        "\"ci\":{\"runs\":4,\"by_conclusion\":{\"failure\":3,\"success\":1},\"failed_main\":1,\"failed_other\":2,\"reruns\":2,\"reruns_success\":1,\"jobs_read\":2,\"jobs_unknown\":1,\"jobs_capped\":false,\"failing_jobs\":{\"judge-verdict\":1,\"policy\":2}}",
        "\"at_cap\":1,\"final_checks\":1,\"design_final_checks\":0,",
        "\"lanes\":{\"strict\":{\"prs\":2,\"median_rounds\":2,\"at_cap\":0,\"final_checks\":0,\"design_final_checks\":0},\"light\":{\"prs\":1,\"median_rounds\":3,\"at_cap\":1,\"final_checks\":1,\"design_final_checks\":0}}",
        "{\"pr\":7,\"lane\":\"strict\",\"rounds\":2,\"final_check\":false,\"design_final_check\":false,",
        "{\"pr\":9,\"lane\":\"light\",\"rounds\":3,\"final_check\":true,\"design_final_check\":false,",
        "{\"pr\":10,\"lane\":\"strict\",\"rounds\":2,",
        "\"blocked\":[{\"number\":3,\"title\":\"stuck | here\",\"age_days\":12}]",
        "\"areas\":[{\"area\":\"engine\",\"open\":0,\"opened\":1,\"closed\":0,\"deepest_chain\":3,\"chain_end\":22},",
    ] {
        assert!(json.contains(want), "missing {want:?} in\n{json}");
    }
}

#[test]
fn default_since_is_the_last_retro_and_index_can_be_given() {
    let out = scratch("default").unwrap();
    let index = scratch("index").unwrap().join("index.tsv");
    fs::write(&index, "20261122T000000Z\t0\tx\t120s\n").unwrap();
    let o = run(&[
        "metrics",
        "--from",
        &s(&fixture()),
        "--until",
        "2026-11-22",
        "--index",
        &s(&index),
        "--out",
        &s(&out),
    ])
    .unwrap();
    assert_eq!(
        o.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
    let md = String::from_utf8(o.stdout).unwrap();
    // Retro 0002 has no `Kind:` line: weekly, its period ending the day before its commit.
    assert!(
        md.starts_with(
            "# Metrics 2026-11-22 to 2026-11-22\n\nPeriod: daily, from the day after docs/retros/0002.md's `Period:` end (2026-11-21).\n"
        ),
        "{md}"
    );
    assert!(md.contains("| Merges on main | 1 |\n"), "{md}");
    assert!(
        md.contains("| Sessions (non-zero exit) | 1 (0) |\n"),
        "{md}"
    );
}

#[test]
fn bad_input_exits_1_and_bad_usage_exits_2() {
    let bad = scratch("bad-in").unwrap();
    for f in [
        "git-log.txt",
        "retros.txt",
        "issues-closed.json",
        "issues-open.json",
        "issues-opened.json",
        "follow-ups.json",
        "runs.json",
    ] {
        fs::copy(fixture().join(f), bad.join(f)).unwrap();
    }
    fs::write(bad.join("prs.json"), "[{\"number\":1,").unwrap();
    let out = s(&scratch("bad-out").unwrap());
    let o = run(&[
        "metrics",
        "--from",
        &s(&bad),
        "--until",
        "2026-11-22",
        "--out",
        &out,
    ])
    .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("prs.json"));
    fs::remove_file(bad.join("prs.json")).unwrap();
    let o = run(&[
        "metrics",
        "--from",
        &s(&bad),
        "--until",
        "2026-11-22",
        "--out",
        &out,
    ])
    .unwrap();
    assert_eq!(o.status.code(), Some(1), "a missing prs.json is an error");
    fs::copy(fixture().join("prs.json"), bad.join("prs.json")).unwrap();
    fs::remove_file(bad.join("runs.json")).unwrap();
    let o = run(&[
        "metrics",
        "--from",
        &s(&bad),
        "--until",
        "2026-11-22",
        "--out",
        &out,
    ])
    .unwrap();
    assert_eq!(o.status.code(), Some(1), "a missing runs.json is an error");
    assert!(String::from_utf8_lossy(&o.stderr).contains("runs.json"));
    fs::copy(fixture().join("runs.json"), bad.join("runs.json")).unwrap();
    // Each of the two #809 lists is required too.
    for f in ["issues-opened.json", "follow-ups.json"] {
        fs::remove_file(bad.join(f)).unwrap();
        let o = run(&[
            "metrics",
            "--from",
            &s(&bad),
            "--until",
            "2026-11-22",
            "--out",
            &out,
        ])
        .unwrap();
        assert_eq!(o.status.code(), Some(1), "a missing {f} is an error");
        assert!(String::from_utf8_lossy(&o.stderr).contains(f));
        fs::copy(fixture().join(f), bad.join(f)).unwrap();
    }
    // A malformed jobs file for a failed run that is read: exit 1, naming it.
    fs::write(bad.join("jobs-104.json"), "{\"nojobs\":[]}").unwrap();
    let o = run(&[
        "metrics",
        "--from",
        &s(&bad),
        "--until",
        "2026-11-22",
        "--out",
        &out,
    ])
    .unwrap();
    assert_eq!(o.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&o.stderr).contains("jobs-104.json: missing array `jobs`"));

    for args in [
        &["metrics", "--since", "2026-11-31"][..],
        &["metrics", "--since", "2026-11-23", "--until", "2026-11-22"],
        &["metrics", "--since", "9999-12-31"], // after the default --until (PR #220 R1.2)
        &["metrics", "--out"],
        &["metrics", "--frm", "x"],
        &[
            "metrics",
            "--weekly",
            "--since",
            "2026-11-20",
            "--until",
            "2026-11-22",
        ],
    ] {
        let o = run(args).unwrap();
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(
            String::from_utf8_lossy(&o.stderr).contains("usage:"),
            "{args:?}"
        );
    }
}

/// A copy of the fixture whose git log and retro heads are replaced.
fn with_retros(name: &str, git_log: &str, retros: &str) -> std::io::Result<PathBuf> {
    let dir = scratch(name)?;
    for f in [
        "issues-closed.json",
        "issues-open.json",
        "issues-opened.json",
        "follow-ups.json",
        "prs.json",
        "runs.json",
    ] {
        fs::copy(fixture().join(f), dir.join(f))?;
    }
    fs::write(dir.join("git-log.txt"), git_log)?;
    fs::write(dir.join("retros.txt"), retros)?;
    Ok(dir)
}

/// (exit code, stdout, stderr) of a `--from` run.
fn report(dir: &std::path::Path, extra: &[&str]) -> std::io::Result<(Option<i32>, String, String)> {
    let name = dir.file_name().unwrap_or_default().to_string_lossy();
    let out = scratch(&format!("{name}-out"))?;
    let mut args = vec!["metrics", "--from"];
    let (d, o) = (s(dir), s(&out));
    args.extend([d.as_str()]);
    args.extend(extra);
    args.extend(["--out", o.as_str()]);
    let r = run(&args)?;
    Ok((
        r.status.code(),
        String::from_utf8_lossy(&r.stdout).into_owned(),
        String::from_utf8_lossy(&r.stderr).into_owned(),
    ))
}

// %ct: 1795219200 is 2026-11-21T00:00:00Z, 1795392000 2026-11-23T00:00:00Z.
const KIND_LOG: &str = "@@c3\t1795392000\tdaily and incident\n\
     \x20create mode 100644 docs/retros/0003.md\n\
     \x20create mode 100644 docs/retros/0004.md\n\
     @@c2\t1795219200\tweekly\n\
     \x20create mode 100644 docs/retros/0002.md\n";

#[test]
fn daily_and_weekly_periods_follow_the_kind_lines() {
    // 0002 weekly to 2026-11-19; 0003 daily for 2026-11-22; 0004 an incident the same day.
    let heads = "origin/main:docs/retros/0002.md:1:# Retro 0002\n\
         origin/main:docs/retros/0002.md:2:Kind: weekly\n\
         origin/main:docs/retros/0002.md:3:Period: 2026-11-13..2026-11-19\n\
         origin/main:docs/retros/0003.md:1:# Retro 0003\n\
         origin/main:docs/retros/0003.md:2:Kind: daily\n\
         origin/main:docs/retros/0003.md:3:Period: 2026-11-22..2026-11-22\n\
         origin/main:docs/retros/0004.md:1:# Retro 0004\n\
         origin/main:docs/retros/0004.md:2:Kind: incident\n\
         origin/main:docs/retros/0004.md:3:Period: none\n";
    let dir = with_retros("kinds", KIND_LOG, heads).unwrap();
    let (code, md, err) = report(&dir, &["--until", "2026-11-23"]).unwrap();
    assert_eq!(code, Some(0), "{err}");
    assert!(
        md.starts_with("# Metrics 2026-11-23 to 2026-11-23\n\nPeriod: daily, from the day after docs/retros/0003.md's `Period:` end (2026-11-22).\n"),
        "{md}"
    );
    let (code, md, err) = report(&dir, &["--until", "2026-11-26", "--weekly"]).unwrap();
    assert_eq!(code, Some(0), "{err}");
    assert!(
        md.starts_with("# Metrics 2026-11-20 to 2026-11-26\n\nPeriod: weekly, from the day after docs/retros/0002.md's `Period:` end (2026-11-19).\n"),
        "{md}"
    );
    // The daily period would start after --until: a retro already covers it.
    let (code, _, err) = report(&dir, &["--until", "2026-11-22"]).unwrap();
    assert_eq!(code, Some(1));
    assert!(err.contains("no default period: docs/retros/0003.md's `Period:` ends 2026-11-22, not before --until 2026-11-22; give --since"), "{err}");
    // A missing retros.txt is an error.
    fs::remove_file(dir.join("retros.txt")).unwrap();
    let (code, _, err) = report(&dir, &["--until", "2026-11-23"]).unwrap();
    assert_eq!(code, Some(1));
    assert!(err.contains("retros.txt"), "{err}");
}

#[test]
fn a_malformed_record_blocks_only_the_default_period() {
    let heads = "origin/main:docs/retros/0002.md:1:# Retro 0002\n\
         origin/main:docs/retros/0002.md:2:Kind: weekly\n\
         origin/main:docs/retros/0002.md:3:Period: last week\n";
    let dir = with_retros("malformed", KIND_LOG, heads).unwrap();
    let (code, _, err) = report(&dir, &["--until", "2026-11-23"]).unwrap();
    assert_eq!(code, Some(1));
    assert!(
        err.contains("docs/retros/0002.md line 3: unexpected `Period: last week`"),
        "{err}"
    );
    let (code, md, err) =
        report(&dir, &["--since", "2026-11-20", "--until", "2026-11-23"]).unwrap();
    assert_eq!(code, Some(0), "{err}");
    assert!(md.contains("Period: given (`--since`).\n"), "{md}");
}
