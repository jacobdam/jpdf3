//! specs/tooling/nightly.md "Tests".

use super::*;

fn p(args: &[&str]) -> Result<Options, String> {
    parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("xtask-nightly-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn blob(n: u8) -> String {
    format!("{:040x}", n)
}

#[test]
fn parses_flags_and_defaults() {
    assert_eq!(
        p(&[]).unwrap(),
        Options {
            out: PathBuf::from("target/xtask-out"),
            cache: None,
            limit: None,
            previous: None,
            max_minutes: 120,
            bench_minutes: 20,
            fuzz_seconds: 510,
            file_issues: false,
            all_regress: false,
        }
    );
    let o = p(&[
        "--out",
        "o",
        "--cache",
        "c",
        "--limit",
        "200000",
        "--previous",
        "prev.json",
        "--max-minutes",
        "1440",
        "--bench-minutes",
        "120",
        "--fuzz-seconds",
        "3600",
        "--file-issues",
        "--all-regress",
    ])
    .unwrap();
    assert_eq!(
        o,
        Options {
            out: PathBuf::from("o"),
            cache: Some(PathBuf::from("c")),
            limit: Some(200_000),
            previous: Some(PathBuf::from("prev.json")),
            max_minutes: 1440,
            bench_minutes: 120,
            fuzz_seconds: 3600,
            file_issues: true,
            all_regress: true,
        }
    );
    // `--all-regress` takes no value either, and is off unless given.
    let o = p(&["--all-regress", "--limit", "3"]).unwrap();
    assert!(o.all_regress && !o.file_issues);
    assert_eq!(o.limit, Some(3));
    assert!(!p(&["--file-issues"]).unwrap().all_regress);
    // `--file-issues` takes no value: the next argument is the next flag (spec item 16).
    let o = p(&["--file-issues", "--limit", "3"]).unwrap();
    assert!(o.file_issues);
    assert_eq!(o.limit, Some(3));
    // 0 skips the bench or the fuzz pass (spec items 12 and 13).
    let o = p(&["--bench-minutes", "0", "--fuzz-seconds", "0"]).unwrap();
    assert_eq!((o.bench_minutes, o.fuzz_seconds), (0, 0));
    assert_eq!(
        p(&["--limit", "1", "--max-minutes", "1"]).unwrap().limit,
        Some(1)
    );
}

#[test]
fn usage_errors() {
    for (args, want) in [
        (&["--limit", "0"][..], "bad --limit"),
        (&["--limit", "200001"][..], "bad --limit"),
        (&["--limit", "+5"][..], "bad --limit"),
        (&["--limit", "-1"][..], "bad --limit"),
        (&["--limit", " 5"][..], "bad --limit"),
        (&["--limit", ""][..], "bad --limit"),
        (&["--max-minutes", "0"][..], "bad --max-minutes"),
        (&["--max-minutes", "1441"][..], "bad --max-minutes"),
        (
            &["--max-minutes", "99999999999999999999999"][..],
            "bad --max-minutes",
        ),
        (&["--bench-minutes", "121"][..], "bad --bench-minutes"),
        (&["--bench-minutes", "-1"][..], "bad --bench-minutes"),
        (&["--fuzz-seconds", "3601"][..], "bad --fuzz-seconds"),
        (&["--fuzz-seconds", "+1"][..], "bad --fuzz-seconds"),
        (
            &["--fuzz-seconds", "1", "--fuzz-seconds", "1"][..],
            "given twice",
        ),
        (
            &["--bench-minutes", "1", "--bench-minutes", "1"][..],
            "given twice",
        ),
        (&["--limit"][..], "needs a value"),
        (&["--out", "a", "--out", "b"][..], "given twice"),
        (&["--cache", "a", "--cache", "b"][..], "given twice"),
        (&["--previous", "a", "--previous", "b"][..], "given twice"),
        (&["--limit", "2", "--limit", "2"][..], "given twice"),
        (
            &["--max-minutes", "2", "--max-minutes", "2"][..],
            "given twice",
        ),
        (&["--manifest", "x"][..], "unknown argument"),
        (&["--file-issues", "--file-issues"][..], "given twice"),
        (&["--file-issues=yes"][..], "needs a value"),
        (&["--all-regress", "--all-regress"][..], "given twice"),
        (&["--all-regress=yes"][..], "needs a value"),
        (
            &["--all-regress", "--file-issues", "--all-regress"][..],
            "given twice",
        ),
        (&["--tier", "smoke"][..], "unknown argument"),
        (&["regress", "x"][..], "unknown argument"),
    ] {
        let e = p(args).unwrap_err();
        assert!(e.contains(want), "{args:?}: {e}");
    }
}

#[test]
fn op_arguments_and_limits_follow_the_contract() {
    let (f, w) = (
        Path::new("/c/regress/x.pdf"),
        Path::new("/o/work/render.png"),
    );
    let s = |op: Op| -> Vec<String> {
        op.args(f, w)
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect()
    };
    assert_eq!(s(Op::Info), ["info", "/c/regress/x.pdf"]);
    assert_eq!(
        s(Op::Render1),
        [
            "render",
            "/c/regress/x.pdf",
            "--page",
            "1",
            "--dpi",
            "72",
            "--out",
            "/o/work/render.png"
        ]
    );
    assert_eq!(
        s(Op::Render2),
        [
            "render",
            "/c/regress/x.pdf",
            "--page",
            "2",
            "--dpi",
            "72",
            "--out",
            "/o/work/render.png"
        ]
    );
    assert_eq!(s(Op::Text1), ["text", "/c/regress/x.pdf", "--page", "1"]);
    assert_eq!(s(Op::Text2), ["text", "/c/regress/x.pdf", "--page", "2"]);
    let limits: Vec<u64> = OPS.iter().map(|o| o.limit().as_secs()).collect();
    assert_eq!(limits, [20, 30, 30, 60, 60]);
    let ids: Vec<&str> = OPS.iter().map(|o| o.id()).collect();
    assert_eq!(ids, ["info", "render1", "render2", "text1", "text2"]);
    for op in OPS {
        assert_eq!(Op::from_id(op.id()), Some(op));
    }
    assert_eq!(Op::from_id("render"), None);
    assert_eq!(Op::from_id("INFO"), None);
}

#[test]
fn constants_match_the_judge() {
    assert_eq!(MEM_KIB * 1024, 2 * 1024 * 1024 * 1024);
    assert_eq!(MEM_PROBE, format!("ulimit -v {MEM_KIB} && ulimit -v"));
    assert!(MEM_WRAPPER.starts_with(&format!("ulimit -v {MEM_KIB} || exit 125; ")));
    assert_eq!(
        (MAX_ROWS, MAX_MINUTES, DEFAULT_MINUTES),
        (200_000, 1440, 120)
    );
    assert_eq!((STDERR_CAP, MAX_PREVIOUS), (4096, 64 * 1024 * 1024));
}

fn outcome(status: Status, code: Option<i32>) -> Option<Outcome> {
    Some(Outcome {
        status,
        code,
        signal: None,
        took: Duration::from_millis(5),
        stderr: b"e".to_vec(),
    })
}

fn jobs(n: u8, missing: &[u8]) -> Vec<Job> {
    (0..n)
        .map(|i| Job {
            blob: blob(i),
            url: format!("https://raw.githubusercontent.com/o/r/c/{i}.pdf"),
            path: (!missing.contains(&i)).then(|| PathBuf::from(format!("/c/{i}.pdf"))),
        })
        .collect()
}

#[test]
fn every_file_gets_five_runs_and_missing_files_none() {
    let mut calls = Vec::new();
    let (files, complete) = run_files(
        &jobs(3, &[1]),
        Path::new("/nonexistent/render.png"),
        Duration::from_secs(60),
        &mut || Duration::ZERO,
        &mut |op, args| {
            calls.push((op, args.get(1).cloned()));
            outcome(Status::NotImplemented, Some(3))
        },
    );
    assert!(complete);
    assert_eq!(calls.len(), 10, "two present files × five ops");
    assert_eq!(calls[0], (Op::Info, Some("/c/0.pdf".into())));
    assert_eq!(calls[5], (Op::Info, Some("/c/2.pdf".into())));
    assert_eq!(files.len(), 3);
    assert_eq!(files[1].runs, None);
    let runs = files[0].runs.as_ref().unwrap();
    let ops: Vec<Op> = runs.iter().map(|r| r.op).collect();
    assert_eq!(ops, OPS);
    assert!(runs.iter().all(|r| r.status == "not_implemented"
        && r.exit == Some(3)
        && r.ms == Some(5)
        && r.stderr.is_none()));
}

#[test]
fn the_budget_stops_runs_at_exactly_the_limit() {
    // elapsed: below the budget for the first 7 checks, then budget − 1 ns, then the budget.
    let budget = Duration::from_secs(60);
    let mut ticks = 0u32;
    let mut ran = 0u32;
    let (files, complete) = run_files(
        &jobs(2, &[]),
        Path::new("/nonexistent/render.png"),
        budget,
        &mut || {
            ticks += 1;
            match ticks {
                1..=7 => Duration::ZERO,
                8 => budget - Duration::from_nanos(1),
                _ => budget,
            }
        },
        &mut |_, _| {
            ran += 1;
            outcome(Status::Ok, Some(0))
        },
    );
    assert!(!complete);
    assert_eq!(ran, 8, "the run at budget − 1 ns ran");
    assert_eq!(ticks, 9, "no clock read after the budget was reached");
    let st: Vec<&str> = files
        .iter()
        .flat_map(|f| f.runs.as_ref().unwrap())
        .map(|r| r.status)
        .collect();
    assert_eq!(
        st,
        [
            "ok", "ok", "ok", "ok", "ok", "ok", "ok", "ok", "not_run", "not_run"
        ]
    );
    let last = files[1].runs.as_ref().unwrap().last().unwrap().clone();
    assert_eq!((last.exit, last.signal, last.ms), (None, None, None));
    // A zero-length budget runs nothing.
    let (files, complete) = run_files(
        &jobs(1, &[]),
        Path::new("/nonexistent/render.png"),
        Duration::ZERO,
        &mut || Duration::ZERO,
        &mut |_, _| panic!("ran"),
    );
    assert!(!complete);
    assert!(
        files[0]
            .runs
            .as_ref()
            .unwrap()
            .iter()
            .all(|r| r.status == "not_run")
    );
}

#[test]
fn renders_start_without_an_old_png() {
    let d = scratch("png");
    let png = d.join("render.png");
    let mut seen = Vec::new();
    run_files(
        &jobs(1, &[]),
        &png,
        Duration::from_secs(60),
        &mut || Duration::ZERO,
        &mut |op, _| {
            seen.push((op, png.exists()));
            std::fs::write(&png, b"old").unwrap();
            outcome(Status::Ok, Some(0))
        },
    );
    assert_eq!(
        seen,
        [
            (Op::Info, false),
            (Op::Render1, false),
            (Op::Render2, false),
            (Op::Text1, true),
            (Op::Text2, true)
        ]
    );
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn records_keep_stderr_only_for_crashes_and_timeouts() {
    for (st, keep) in [
        (Status::Ok, false),
        (Status::Error, false),
        (Status::NotImplemented, false),
        (Status::Crash, true),
        (Status::Timeout, true),
    ] {
        let r = record(Op::Info, outcome(st, None));
        assert_eq!(r.status, st.id());
        assert_eq!(r.stderr.is_some(), keep, "{st:?}");
    }
    let r = record(
        Op::Text1,
        Some(Outcome {
            status: Status::Crash,
            code: None,
            signal: Some(6),
            took: Duration::from_micros(2999),
            stderr: vec![b'a', 0xff, b'b'],
        }),
    );
    assert_eq!(
        (r.exit, r.signal, r.ms, r.stderr.as_deref()),
        (None, Some(6), Some(2), Some("a\u{fffd}b"))
    );
    let r = record(Op::Info, None);
    assert_eq!(
        (r.status, r.exit, r.signal, r.ms),
        ("crash", None, None, None)
    );
    // Only a run that never started counts as unstarted (a tool failure, spec item 10).
    let mut files = sample_files();
    assert_eq!(unstarted(&files), 0, "crash with an exit, timeout, not_run");
    if let Some(runs) = files[0].runs.as_mut() {
        runs.push(r);
    }
    assert_eq!(unstarted(&files), 1);
}

/// A fake `jpdf-cli` that acts on its first argument (the command) and page.
#[cfg(unix)]
fn fake_cli(dir: &Path) -> PathBuf {
    let script = dir.join("jpdf-cli");
    std::fs::write(
        &script,
        "#!/bin/sh\n\
         case \"$1:$4\" in\n\
         info:) echo '{\"pages\": 1}'; exit 0;;\n\
         render:1) exit 3;;\n\
         render:2) echo 'page 2 of 1' >&2; exit 2;;\n\
         text:1) head -c 5000 /dev/zero | tr '\\0' x >&2; echo 'panicked: tail' >&2; exit 101;;\n\
         text:2) kill -s ABRT $$;;\n\
         ulimit:) ulimit -v; exit 0;;\n\
         esac\n\
         exit 9\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// status, exit, signal, stderr length.
type Seen<'a> = (&'a str, Option<i32>, Option<i32>, Option<usize>);

#[cfg(unix)]
#[test]
fn real_runs_are_classified_with_exit_signal_and_stderr() {
    engine::start_watchdog().unwrap();
    let d = scratch("real");
    let cli = fake_cli(&d);
    let mem = memory_limit_applies();
    let file = d.join("x.pdf");
    std::fs::write(&file, b"%PDF").unwrap();
    let job = vec![Job {
        blob: blob(1),
        url: "u".into(),
        path: Some(file),
    }];
    let (files, complete) = run_files(
        &job,
        &d.join("render.png"),
        Duration::from_secs(600),
        &mut || Duration::ZERO,
        &mut |op, args| exec(&cli, mem, args, op.limit()),
    );
    assert!(complete);
    let got: Vec<Seen> = files[0]
        .runs
        .as_ref()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r.status,
                r.exit,
                r.signal,
                r.stderr.as_ref().map(String::len),
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            ("ok", Some(0), None, None),
            ("not_implemented", Some(3), None, None),
            ("error", Some(2), None, None),
            ("crash", Some(101), None, Some(4096)),
            ("crash", None, Some(6), Some(0)),
        ]
    );
    // The kept 4096 bytes are the tail: the panic line after 5000 bytes of log (item 5).
    let crash = files[0].runs.as_ref().unwrap()[3]
        .stderr
        .as_deref()
        .unwrap();
    assert!(crash.ends_with("xpanicked: tail\n"), "{crash:?}");
    assert_eq!(crash.len(), 4096);
    // A hang past the limit is a timeout, with no exit code or signal.
    let o = exec(
        Path::new("/bin/sh"),
        mem,
        &["-c".into(), "exec sleep 10".into()],
        Duration::from_millis(200),
    )
    .unwrap();
    assert_eq!((o.status, o.code, o.signal), (Status::Timeout, None, None));
    std::fs::remove_dir_all(&d).unwrap();
}

#[cfg(unix)]
#[test]
fn the_wrapper_applies_the_judges_memory_limit() {
    // Linux (the judge's OS) must enforce it; elsewhere the probe may refuse.
    let mem = memory_limit_applies();
    if cfg!(target_os = "linux") {
        assert!(mem, "ulimit -v must work on Linux");
    }
    if !mem {
        return;
    }
    engine::start_watchdog().unwrap();
    let d = scratch("mem");
    let cli = fake_cli(&d);
    // The fake prints its own `ulimit -v`; through the wrapper the child must see 2 GiB.
    let out = d.join("seen");
    let script = format!("{} ulimit > {}", cli.display(), out.display());
    let o = exec(
        Path::new("/bin/sh"),
        true,
        &["-c".into(), script.into()],
        Duration::from_secs(20),
    )
    .unwrap();
    assert_eq!(o.status, Status::Ok);
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        format!("{MEM_KIB}\n")
    );
    std::fs::remove_dir_all(&d).unwrap();
}

fn sample_files() -> Vec<FileResult> {
    let run = |op, status, exit, stderr: Option<&str>| Run {
        op,
        status,
        exit,
        signal: None,
        ms: Some(7),
        stderr: stderr.map(str::to_string),
    };
    vec![
        FileResult {
            blob: blob(1),
            url: "https://raw.githubusercontent.com/o/r/c/a \"b\".pdf".into(),
            runs: Some(vec![
                run(Op::Info, "ok", Some(0), None),
                run(Op::Render1, "crash", Some(101), Some("panic\n\u{1}")),
                run(Op::Render2, "error", Some(2), None),
                run(Op::Text1, "timeout", None, Some("")),
                Run {
                    ms: None,
                    ..run(Op::Text2, "not_run", None, None)
                },
            ]),
        },
        FileResult {
            blob: blob(2),
            url: "https://raw.githubusercontent.com/o/r/c/m.pdf".into(),
            runs: None,
        },
    ]
}

#[test]
fn results_json_has_the_spec_shape_and_escapes_text() {
    let text = results_json(&sample_files(), true, 90, false);
    let v = json::parse(&text).unwrap();
    assert_eq!(v.get("schema"), Some(&Value::Number("1".into())));
    assert_eq!(v.get("tier").and_then(Value::as_str), Some("regress"));
    assert_eq!(v.get("rows"), Some(&Value::Number("2".into())));
    assert_eq!(
        v.get("memory_limit_kib"),
        Some(&Value::Number("2097152".into()))
    );
    assert_eq!(v.get("max_minutes"), Some(&Value::Number("90".into())));
    assert_eq!(v.get("complete"), Some(&Value::Bool(false)));
    let counts = v.get("counts").unwrap();
    for (k, n) in [
        ("ok", "1"),
        ("error", "1"),
        ("not_implemented", "0"),
        ("timeout", "1"),
        ("crash", "1"),
        ("not_run", "1"),
        ("missing", "1"),
    ] {
        assert_eq!(counts.get(k), Some(&Value::Number(n.into())), "{k}");
    }
    let files = v.get("files").and_then(Value::as_array).unwrap();
    assert_eq!(
        files[0].get("url").and_then(Value::as_str),
        Some("https://raw.githubusercontent.com/o/r/c/a \"b\".pdf")
    );
    let runs = files[0].get("runs").and_then(Value::as_array).unwrap();
    assert_eq!(
        runs[1].get("stderr").and_then(Value::as_str),
        Some("panic\n\u{1}")
    );
    assert_eq!(runs[1].get("exit"), Some(&Value::Number("101".into())));
    assert_eq!(runs[3].get("exit"), Some(&Value::Null));
    assert_eq!(runs[4].get("ms"), Some(&Value::Null));
    assert_eq!(runs[0].get("stderr"), None);
    assert_eq!(files[1].get("missing"), Some(&Value::Bool(true)));
    assert_eq!(
        files[1]
            .get("runs")
            .and_then(Value::as_array)
            .map(<[Value]>::len),
        Some(0)
    );
    let no_mem = json::parse(&results_json(&[], false, 120, true)).unwrap();
    assert_eq!(no_mem.get("memory_limit_kib"), Some(&Value::Null));
    assert_eq!(no_mem.get("complete"), Some(&Value::Bool(true)));
    // The writer's output is a valid previous file, and reads back the same statuses.
    assert_eq!(
        parse_previous(&text, MAX_ROWS).unwrap(),
        PreviousFile::Current(current_statuses(&sample_files()))
    );
}

/// The statuses of a previous file of this build's schema; any other answer fails the test.
fn current(text: &str) -> Statuses {
    match parse_previous(text, MAX_ROWS) {
        Ok(PreviousFile::Current(m)) => m,
        other => panic!("{text}: {other:?}"),
    }
}

/// A previous results file with the given files array text.
fn prev(files: &str) -> String {
    format!("{{\"schema\":1,\"extra\":true,\"files\":[{files}]}}")
}

fn file(b: &str, missing: bool, runs: &str) -> String {
    format!("{{\"blob\":\"{b}\",\"url\":\"u\",\"missing\":{missing},\"runs\":[{runs}],\"x\":1}}")
}

#[test]
fn the_previous_file_is_checked_strictly() {
    // Letters in the id, so the uppercase case really differs.
    let b1 = blob(0xab);
    let ok_run = "{\"op\":\"info\",\"status\":\"ok\"}";
    // Near misses that pass: extra members, missing:false with runs, a missing file.
    let good = prev(&[file(&b1, false, ok_run), file(&blob(2), true, "")].join(","));
    let m = current(&good);
    assert_eq!(m.len(), 1 + 5);
    assert_eq!(
        m.get(&(b1.clone(), Op::Info)).map(|x| x.0.as_str()),
        Some("ok")
    );
    assert_eq!(
        m.get(&(blob(2), Op::Text2)).map(|x| x.0.as_str()),
        Some("missing")
    );
    for st in STATUSES {
        let r = format!("{{\"op\":\"text2\",\"status\":\"{st}\"}}");
        assert_eq!(current(&prev(&file(&b1, false, &r))).len(), 1, "{st}");
    }
    // Schema 2 is #500's case; everything else in the file is unread.
    let bad = [
        (
            "{\"schema\":\"1\",\"files\":[]}".to_string(),
            "schema is not an integer",
        ),
        (
            "{\"schema\":\"2\",\"files\":[]}".to_string(),
            "schema is not an integer",
        ),
        ("{\"files\":[]}".to_string(), "schema is not an integer"),
        ("{\"schema\":null}".to_string(), "schema is not an integer"),
        ("{\"schema\":[2]}".to_string(), "schema is not an integer"),
        (
            "{\"schema\":1.0,\"files\":[]}".to_string(),
            "schema is not an integer",
        ),
        ("{\"schema\":2.5}".to_string(), "schema is not an integer"),
        (
            "{\"schema\":1e0,\"files\":[]}".to_string(),
            "schema is not an integer",
        ),
        ("{\"schema\":-1}".to_string(), "schema is not an integer"),
        ("{\"schema\":-0}".to_string(), "schema is not an integer"),
        (
            "{\"schema\":18446744073709551616}".to_string(),
            "schema is not an integer",
        ),
        ("{\"schema\":1}".to_string(), "no files"),
        ("{\"schema\":1,\"files\":{}}".to_string(), "no files"),
        ("[]".to_string(), "not a JSON object"),
        ("2".to_string(), "not a JSON object"),
        ("[{\"schema\":2}]".to_string(), "not a JSON object"),
        (prev(&file(&b1.to_uppercase(), false, ok_run)), "bad blob"),
        (prev(&file(&b1[1..], false, ok_run)), "bad blob"),
        (prev(&file(&format!("{b1}0"), false, ok_run)), "bad blob"),
        (
            prev(&[file(&b1, false, ok_run), file(&b1, true, "")].join(",")),
            "listed twice",
        ),
        (
            prev(&file(&b1, false, "{\"op\":\"render\",\"status\":\"ok\"}")),
            "unknown op",
        ),
        (prev(&file(&b1, false, "{\"status\":\"ok\"}")), "unknown op"),
        (
            prev(&file(&b1, false, &[ok_run, ok_run].join(","))),
            "op listed twice",
        ),
        (
            prev(&file(
                &b1,
                false,
                "{\"op\":\"info\",\"status\":\"missing\"}",
            )),
            "unknown status",
        ),
        (
            prev(&file(&b1, false, "{\"op\":\"info\",\"status\":\"OK\"}")),
            "unknown status",
        ),
        (
            prev(&file(&b1, false, "{\"op\":\"info\"}")),
            "unknown status",
        ),
        (prev(&file(&b1, true, ok_run)), "missing file has runs"),
        (
            prev(&file(&b1, false, ok_run).replace("\"missing\":false", "\"missing\":0")),
            "not a boolean",
        ),
        (
            prev(&file(&b1, false, ok_run).replace("\"url\":\"u\"", "\"url\":1")),
            "no url",
        ),
        (
            prev(&file(&b1, false, ok_run).replace("\"runs\":[", "\"runz\":[")),
            "no runs",
        ),
        ("{\"schema\":1,\"files\":[]".to_string(), ""),
    ];
    for (text, want) in bad {
        let e = parse_previous(&text, MAX_ROWS).unwrap_err();
        assert!(e.contains(want), "{text}: {e}");
    }
}

/// #500: a previous file of another integer schema is no previous, whatever its other members
/// hold, so a format change can't fail every night; this build's schema is still checked.
#[test]
fn a_previous_file_of_another_schema_is_not_read_further() {
    for (text, want) in [
        ("{\"schema\":2,\"files\":[]}", 2),
        ("{\"schema\":2}", 2),
        ("{\"schema\":2,\"files\":\"not an array\",\"x\":[1]}", 2),
        ("{\"files\":{},\"schema\":0}", 0),
        ("{\"schema\":10,\"files\":null}", 10),
        ("{\"schema\":18446744073709551615,\"files\":[1]}", u64::MAX),
    ] {
        assert_eq!(
            parse_previous(text, MAX_ROWS),
            Ok(PreviousFile::OtherSchema(want)),
            "{text}"
        );
    }
    // The same bad members under this build's schema fail.
    for text in [
        "{\"schema\":1}",
        "{\"schema\":1,\"files\":\"not an array\",\"x\":[1]}",
        "{\"files\":{},\"schema\":1}",
        "{\"schema\":1,\"files\":null}",
        "{\"schema\":1,\"files\":[1]}",
    ] {
        assert!(parse_previous(text, MAX_ROWS).is_err(), "{text}");
    }
    // The file is still bounded and strict JSON first.
    assert!(parse_previous("{\"schema\":2,}", MAX_ROWS).is_err());
    assert!(parse_previous("{\"schema\":2,\"schema\":1}", MAX_ROWS).is_err());
    assert_eq!(RESULTS_SCHEMA, 1);
}

#[test]
fn the_previous_file_count_cap_is_exact() {
    let files: Vec<String> = (0..3).map(|i| file(&blob(i), true, "")).collect();
    let text = prev(&files.join(","));
    assert!(parse_previous(&text, 3).is_ok());
    let e = parse_previous(&text, 2).unwrap_err();
    assert!(e.contains("more than 2 files"), "{e}");
}

#[test]
fn reading_the_previous_file_is_bounded() {
    let d = scratch("read");
    let f = d.join("prev.json");
    assert_eq!(read_bounded(&f, 10), Ok(None), "nothing there: no diff");
    std::fs::write(&f, "0123456789").unwrap();
    assert_eq!(
        read_bounded(&f, 10),
        Ok(Some("0123456789".into())),
        "exactly the cap"
    );
    let e = read_bounded(&f, 9).unwrap_err();
    assert!(e.contains("larger than 9"), "{e}");
    std::fs::write(&f, [0xffu8, 0xfe]).unwrap();
    assert!(read_bounded(&f, 10).unwrap_err().contains("UTF-8"));
    assert!(read_bounded(&d, 10).unwrap_err().contains("regular file"));
    std::fs::remove_file(&f).unwrap();
    assert!(
        Command::new("mkfifo").arg(&f).status().unwrap().success(),
        "mkfifo"
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let f2 = f.clone();
    std::thread::spawn(move || {
        let _ = tx.send(read_bounded(&f2, 10));
    });
    let r = rx
        .recv_timeout(Duration::from_secs(30))
        .expect("read_bounded blocked on a FIFO");
    assert!(r.unwrap_err().contains("regular file"));
    std::fs::remove_dir_all(&d).unwrap();
}

fn statuses(rows: &[(u8, Op, &str)]) -> Statuses {
    rows.iter()
        .map(|&(b, op, st)| ((blob(b), op), (st.to_string(), format!("url{b}"))))
        .collect()
}

#[test]
fn the_diff_lists_changes_and_counts_failures_and_fixes() {
    let before = statuses(&[
        (1, Op::Info, "ok"),              // → crash: new failure
        (1, Op::Text1, "crash"),          // → ok: fixed
        (1, Op::Text2, "timeout"),        // → error: fixed
        (2, Op::Info, "not_implemented"), // unchanged: not listed
        (2, Op::Render1, "crash"),        // → timeout: change, neither count
        (2, Op::Render2, "not_run"),      // → crash: new failure
        (3, Op::Info, "crash"),           // → absent (blob gone): change only
        (4, Op::Info, "missing"),         // → ok: change only
        (5, Op::Info, "crash"),           // → not_run: change only (unknown now)
    ]);
    let after = statuses(&[
        (1, Op::Info, "crash"),
        (1, Op::Text1, "ok"),
        (1, Op::Text2, "error"),
        (2, Op::Info, "not_implemented"),
        (2, Op::Render1, "timeout"),
        (2, Op::Render2, "crash"),
        (4, Op::Info, "ok"),
        (5, Op::Info, "not_run"),
        (6, Op::Text2, "timeout"), // absent → timeout: new failure
        (0, Op::Info, "ok"),       // absent → ok: change only, sorts first
    ]);
    let (text, line) = diff_json("prev.json", &before, &after);
    assert_eq!(
        line,
        "nightly: regress diff: 10 changes, 3 new crash/timeout, 2 fixed"
    );
    let v = json::parse(&text).unwrap();
    assert_eq!(v.get("previous").and_then(Value::as_str), Some("prev.json"));
    assert_eq!(v.get("new_failures"), Some(&Value::Number("3".into())));
    assert_eq!(v.get("fixed"), Some(&Value::Number("2".into())));
    let got: Vec<String> = v
        .get("changes")
        .and_then(Value::as_array)
        .unwrap()
        .iter()
        .map(|c| {
            let s = |k| c.get(k).and_then(Value::as_str).unwrap().to_string();
            format!(
                "{}:{}:{}:{}>{}",
                &s("blob")[38..],
                s("url"),
                s("op"),
                s("before"),
                s("after")
            )
        })
        .collect();
    assert_eq!(
        got,
        [
            "00:url0:info:absent>ok",
            "01:url1:info:ok>crash",
            "01:url1:text1:crash>ok",
            "01:url1:text2:timeout>error",
            "02:url2:render1:crash>timeout",
            "02:url2:render2:not_run>crash",
            "03:url3:info:crash>absent",
            "04:url4:info:missing>ok",
            "05:url5:info:crash>not_run",
            "06:url6:text2:absent>timeout",
        ]
    );
    let (same, line) = diff_json("p", &before, &before);
    assert!(same.contains("\"changes\":[]"), "{same}");
    assert_eq!(
        line,
        "nightly: regress diff: 0 changes, 0 new crash/timeout, 0 fixed"
    );
}

#[test]
fn no_previous_file_means_no_diff_said_so() {
    let d = scratch("diff");
    let (text, line) = diff_for(&load_previous(None).unwrap(), &[]);
    let v = json::parse(&text).unwrap();
    assert_eq!(v.get("previous"), Some(&Value::Null));
    assert!(line.contains("no diff"), "{line}");
    let gone = d.join("gone.json");
    let (text, line) = diff_for(&load_previous(Some(&gone)).unwrap(), &[]);
    assert!(
        json::parse(&text)
            .unwrap()
            .get("note")
            .and_then(Value::as_str)
            .unwrap()
            .contains("no previous results at")
    );
    assert!(line.contains("no diff"), "{line}");
    // A previous file of another schema is no previous, and says which schema it had (#500).
    let other = d.join("other.json");
    std::fs::write(&other, "{\"schema\":2,\"files\":7}").unwrap();
    let shown = other.display().to_string();
    let note = format!("previous results {shown} have schema 2, this build reads schema 1");
    assert_eq!(
        load_previous(Some(&other)),
        Ok(Previous::Nothing(note.clone()))
    );
    let (text, line) = diff_for(&load_previous(Some(&other)).unwrap(), &sample_files());
    let v = json::parse(&text).unwrap();
    assert_eq!(v.get("previous"), Some(&Value::Null));
    assert_eq!(v.get("note").and_then(Value::as_str), Some(note.as_str()));
    assert_eq!(line, format!("nightly: {note}: no diff"));
    // The real `previous` step: `Ok` for another schema, so the night goes on to exit 0 (the
    // driver tests: every step `Ok` exits 0), and `Failed` (exit 1) for an invalid file.
    let root = Path::new("/nonexistent-root");
    let step = |path: &Path| {
        let opts = p(&["--previous", &path.display().to_string()]).unwrap();
        Real {
            root,
            corpus_root: root,
            opts: &opts,
        }
        .previous()
    };
    assert_eq!(step(&other), Ok(Previous::Nothing(note.clone())));
    // A previous file that exists but is invalid fails the diff: a schema that is not an
    // integer, or this build's schema with a bad member.
    let bad = d.join("bad.json");
    for (text, want) in [
        ("{\"schema\":\"2\"}", "schema is not an integer"),
        ("{\"schema\":1}", "no files"),
    ] {
        std::fs::write(&bad, text).unwrap();
        let e = load_previous(Some(&bad)).unwrap_err();
        assert!(
            e.starts_with("previous results ") && e.contains(want),
            "{text}: {e}"
        );
        assert_eq!(step(&bad), Err(Step::Failed(e)), "{text}");
    }
    // A valid one gives a diff against this night.
    let good = d.join("good.json");
    std::fs::write(&good, results_json(&sample_files(), true, 120, true)).unwrap();
    let (text, line) = diff_for(&load_previous(Some(&good)).unwrap(), &sample_files()[..1]);
    assert_eq!(
        line,
        "nightly: regress diff: 5 changes, 0 new crash/timeout, 0 fixed"
    );
    assert!(
        text.contains("\"before\":\"missing\",\"after\":\"absent\""),
        "{text}"
    );
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn only_verified_files_become_runnable_jobs() {
    let d = scratch("jobs");
    let entry = |bytes: &[u8]| manifest::Entry {
        blob: jpdf_corpus::sha1::git_blob_id(bytes),
        size: u64::try_from(bytes.len()).unwrap(),
        url: "https://raw.githubusercontent.com/o/r/c/x.pdf".into(),
        member: None,
    };
    let (good, stale, absent) = (
        entry(b"%PDF good"),
        entry(b"%PDF stale"),
        entry(b"%PDF gone"),
    );
    std::fs::write(d.join(format!("{}.pdf", good.blob)), b"%PDF good").unwrap();
    // Same size, other bytes: a stale or planted file under the right name.
    std::fs::write(d.join(format!("{}.pdf", stale.blob)), b"%PDF STALE").unwrap();
    let jobs = jobs_for(&[good.clone(), stale, absent], &d);
    let paths: Vec<bool> = jobs.iter().map(|j| j.path.is_some()).collect();
    assert_eq!(paths, [true, false, false]);
    assert_eq!(jobs[0].path, Some(d.join(format!("{}.pdf", good.blob))));
    assert_eq!(
        (jobs[0].blob.as_str(), jobs[0].url.as_str()),
        (good.blob.as_str(), good.url.as_str())
    );
    std::fs::remove_dir_all(&d).unwrap();
}

fn row(blob: &str, url: &str) -> manifest::Entry {
    manifest::Entry {
        blob: blob.to_string(),
        size: 1,
        url: url.to_string(),
        member: manifest::check_url(url).unwrap(),
    }
}

const GIT_URL: &str =
    "https://raw.githubusercontent.com/o/r/c/a#zip=x;data=30;csize=1;method=0.pdf";
const ZIP_URL: &str =
    "https://digitalcorpora.s3.amazonaws.com/a.zip#zip=x.pdf;data=30;csize=1;method=0";

/// A 40-digit blob id whose value is `n` (as a 160-bit number).
fn id(n: u64) -> String {
    format!("{n:040x}")
}

#[test]
fn the_night_takes_every_git_row_and_a_seventh_of_the_archive_rows() {
    assert_eq!(ARCHIVE_DIVISOR, 7);
    assert!(row(&id(0), GIT_URL).member.is_none() && row(&id(0), ZIP_URL).member.is_some());
    // A git row is always in, whatever its blob id's remainder.
    for n in [1, 6, 7, 8] {
        assert!(in_night(&row(&id(n), GIT_URL)), "git {n}");
    }
    // An archive row is in exactly when its blob id is divisible by 7: the boundary both ways.
    for (n, want) in [
        (0, true),
        (6, false),
        (7, true),
        (8, false),
        (13, false),
        (14, true),
    ] {
        assert_eq!(in_night(&row(&id(n), ZIP_URL)), want, "archive {n}");
    }
    // The whole 160 bits count, not only the last digits. 2^3 is 1 mod 7, so 2^156 (the top
    // digit's place, 16^39) is 1 and 2^160 is 2: 0x7 then 39 zeros is 0 mod 7 (taken), 0x1
    // then 39 zeros is 1, and 40 f's (2^160 - 1) is 1.
    let top = |d: char| format!("{d}{}", "0".repeat(39));
    for (blob, want) in [(top('7'), true), (top('1'), false), ("f".repeat(40), false)] {
        assert_eq!(in_night(&row(&blob, ZIP_URL)), want, "{blob}");
    }
    // The largest multiple of 7 below 2^160: 2^160 - 2, 39 f's then an e.
    let largest = format!("{}e", "f".repeat(39));
    assert!(in_night(&row(&largest, ZIP_URL)));
    // A blob id that is not 40 hex digits is never taken from the archive rows.
    for blob in ["", "0", &"0".repeat(41), &format!("{}g", "0".repeat(39))] {
        assert!(!in_night(&row(blob, ZIP_URL)), "{blob:?}");
    }
}

#[test]
fn night_rows_select_then_limit_in_blob_order() {
    let rows = vec![
        row(&id(9), GIT_URL),
        row(&id(21), ZIP_URL),
        row(&id(1), ZIP_URL),
        row(&id(7), ZIP_URL),
        row(&id(3), GIT_URL),
    ];
    let blobs = |all, limit| -> Vec<u64> {
        night_rows(rows.clone(), all, limit)
            .iter()
            .map(|e| u64::from_str_radix(&e.blob, 16).unwrap())
            .collect()
    };
    // The fixed part: git 3 and 9, archive 7 and 21 (1 is left out), in blob-id order.
    assert_eq!(blobs(false, None), [3, 7, 9, 21]);
    // `--limit` counts the selected rows, archive rows included.
    assert_eq!(blobs(false, Some(2)), [3, 7]);
    // `--all-regress`: every row, then `--limit` over them.
    assert_eq!(blobs(true, None), [1, 3, 7, 9, 21]);
    assert_eq!(blobs(true, Some(1)), [1]);
}

#[test]
fn the_memory_probe_decides_the_wrapper() {
    assert_eq!(memory_limit_allowed(true, true), Ok(true));
    assert_eq!(memory_limit_allowed(true, false), Ok(true));
    assert_eq!(memory_limit_allowed(false, false), Ok(false));
    assert!(
        memory_limit_allowed(false, true)
            .unwrap_err()
            .contains("not enforced")
    );
}

/// The wrapper's `exec "$0" "$@"` half on every OS (where `ulimit -v` fails, as on macOS,
/// the wrapper never runs, so this is tested with the limit step swapped for `true`).
#[cfg(unix)]
#[test]
fn the_wrapper_passes_the_program_and_its_arguments_unchanged() {
    let d = scratch("argv");
    let step = format!("ulimit -v {MEM_KIB}");
    assert_eq!(MEM_WRAPPER.matches(&step).count(), 1);
    let script = MEM_WRAPPER.replacen(&step, "true", 1);
    let out = d.join("argv");
    let st = Command::new("/bin/sh")
        .args(["-c", &script, "/bin/sh", "-c"])
        .arg(format!("printf '%s|' \"$0\" \"$@\" > '{}'", out.display()))
        .args(["zero", "a", "b c", "-d", "$HOME", "*"])
        .status()
        .unwrap();
    assert!(st.success());
    assert_eq!(
        std::fs::read_to_string(&out).unwrap(),
        "zero|a|b c|-d|$HOME|*|"
    );
    std::fs::remove_dir_all(&d).unwrap();
}

/// R1.1: the previous night is read before this night's `regress.json` replaces it, so a
/// `--previous` naming that same file still diffs against the old night.
#[test]
fn the_previous_night_is_held_before_the_new_results_are_written() {
    let d = scratch("same");
    let f = d.join("regress.json");
    std::fs::write(&f, results_json(&sample_files()[1..], true, 120, true)).unwrap();
    let previous = load_previous(Some(&f)).unwrap();
    std::fs::write(&f, results_json(&sample_files(), true, 120, true)).unwrap();
    let (_, line) = diff_for(&previous, &sample_files());
    assert_eq!(
        line,
        "nightly: regress diff: 5 changes, 2 new crash/timeout, 0 fixed"
    );
    std::fs::remove_dir_all(&d).unwrap();
}

/// R2.1: a `jpdf-cli` that `/bin/sh` could not exec is refused before the runs.
#[cfg(unix)]
#[test]
fn only_an_executable_cli_is_accepted() {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch("exe");
    let f = d.join("jpdf-cli");
    assert!(!is_executable_file(&f), "missing");
    std::fs::write(&f, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o644)).unwrap();
    assert!(!is_executable_file(&f), "no execute bit");
    // What the wrapper would make of it: an exit 126 that looks like a crash.
    let st = Command::new("/bin/sh")
        .args(["-c", "exec \"$0\""])
        .arg(&f)
        .status()
        .unwrap();
    assert_eq!(st.code(), Some(126));
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert!(is_executable_file(&f));
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o100)).unwrap();
    assert!(is_executable_file(&f), "owner execute bit alone");
    assert!(!is_executable_file(&d), "a directory");
    std::fs::remove_dir_all(&d).unwrap();
}

/// #323: the execute bit must be one the runner's class can use. The test owns the file, so
/// the kernel checks only the owner bits: 0o610 (group x) and 0o601 (other x) can't be
/// exec'd, though `mode & 0o111` is set. Root may exec a file with any execute bit, so the
/// oracle is what `/bin/sh` makes of the file, and the fixed answers hold for a non-root run
/// (so a root-only runner checks agreement with exec, not the #323 table). Only the owner
/// class is covered: the test can't create a file owned by another user, so an owner-bit-only
/// check (`mode & 0o100`) would still pass here (R1.1 of PR #364).
#[cfg(unix)]
#[test]
fn only_a_cli_the_runner_can_exec_is_accepted() {
    use std::os::unix::fs::PermissionsExt;
    let d = scratch("exe-class");
    let f = d.join("jpdf-cli");
    std::fs::write(&f, "#!/bin/sh\nexit 0\n").unwrap();
    let uid = Command::new("id").arg("-u").output().unwrap();
    let root = String::from_utf8_lossy(&uid.stdout).trim() == "0";
    for (mode, non_root) in [
        (0o610, false),
        (0o601, false),
        (0o611, false),
        (0o500, true),
        (0o710, true),
        (0o755, true),
    ] {
        std::fs::set_permissions(&f, std::fs::Permissions::from_mode(mode)).unwrap();
        let st = Command::new("/bin/sh")
            .args(["-c", "exec \"$0\""])
            .arg(&f)
            .status()
            .unwrap();
        let execs = st.code() != Some(126);
        assert_eq!(is_executable_file(&f), execs, "mode {mode:o}: matches exec");
        if !root {
            assert_eq!(execs, non_root, "mode {mode:o}: exec as the owner");
            assert_eq!(is_executable_file(&f), non_root, "mode {mode:o}");
        }
    }
    std::fs::remove_dir_all(&d).unwrap();
}

mod driver;

/// ADR 0044 Verification, `cargo xtask nightly`'s manifest load through the corpus step: a
/// symbolic link at the manifest, at `tools/corpus/manifests` and at `tools/corpus`, and a hard
/// link at the manifest, each fail the step before any request; each link leads to a stand-in
/// manifest with no rows, which the step reads when it is the checkout itself.
#[test]
fn corpus_step_refuses_a_linked_manifest() {
    use std::os::unix::fs::symlink;
    let base = scratch("corpus-links").canonicalize().unwrap();
    let rel = &Tier::Regress.manifest_rel();
    let make = |name: &str, bytes: &str| {
        let root = base.join(name);
        std::fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
        std::fs::write(root.join(rel), bytes).unwrap();
        root
    };
    let stand_in = make("stand-in", "# no rows\n");
    let opts = p(&["--cache", &base.join("cache").display().to_string()]).unwrap();
    let step = |corpus_root: &Path| {
        Real {
            root: Path::new("/nonexistent-root"),
            corpus_root,
            opts: &opts,
        }
        .corpus()
    };
    let row = format!(
        "{}\t5\thttps://raw.githubusercontent.com/o/r/c/f.pdf\n",
        blob(1)
    );
    for (i, part) in ["tools/corpus", "tools/corpus/manifests", rel]
        .iter()
        .enumerate()
    {
        let root = make(&format!("link{i}"), &row);
        let at = root.join(part);
        if at.is_dir() {
            std::fs::remove_dir_all(&at).unwrap();
        } else {
            std::fs::remove_file(&at).unwrap();
        }
        symlink(stand_in.join(part), &at).unwrap();
        match step(&root) {
            Err(Step::Failed(m)) => assert!(m.contains("symbolic link"), "{part}: {m}"),
            Err(other) => panic!("{part}: {other:?}"),
            Ok(c) => panic!("{part}: followed the link to {} rows", c.entries.len()),
        }
    }
    let root = make("hard", &row);
    std::fs::hard_link(root.join(rel), base.join("second-name")).unwrap();
    match step(&root) {
        Err(Step::Failed(m)) => assert!(m.contains("2 hard links"), "{m}"),
        Err(other) => panic!("{other:?}"),
        Ok(c) => panic!("read a hard-linked manifest: {} rows", c.entries.len()),
    }
    assert_eq!(step(&stand_in).map(|c| c.entries.len()), Ok(0));
    std::fs::remove_dir_all(&base).unwrap();
}
