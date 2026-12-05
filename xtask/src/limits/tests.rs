//! specs/tooling/limits.md "Tests".

use super::*;
use jpdf_engine::{Document, Limits};

fn p(args: &[&str]) -> Result<Options, String> {
    parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
}

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("xtask-limits-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn outcome(status: Status, code: Option<i32>, stderr: &str) -> Outcome {
    Outcome {
        status,
        code,
        signal: None,
        took: Duration::from_millis(7),
        stderr: stderr.as_bytes().to_vec(),
    }
}

/// A report line as `jpdf-cli` writes it (specs/core/allocator.md item 5).
const REPORT: &str = "jpdf-cli: memory: peak 5 bytes, cap 1610612736 bytes, VmPeak 4 kB\n";

/// `jpdf-cli info FILE` in-process: the engine on the file, the CLI's exit and stderr shape
/// with a report line. The cap can't be lowered in-process, so `cap` is ignored.
fn engine_exec(f: &Path, _cap: Option<u64>) -> Option<Outcome> {
    let bytes = std::fs::read(f).unwrap();
    Some(match Document::open(&bytes, &Limits::default()) {
        Ok(_) => outcome(Status::Ok, Some(0), REPORT),
        Err(e) => outcome(Status::Error, Some(2), &format!("jpdf-cli: {e}\n{REPORT}")),
    })
}

#[test]
fn parses_flags_and_defaults() {
    assert_eq!(
        p(&[]).unwrap(),
        Options {
            out: PathBuf::from("target/xtask-out"),
            mib: 500,
        }
    );
    assert_eq!(
        p(&["--out", "o", "--mib", "64"]).unwrap(),
        Options {
            out: PathBuf::from("o"),
            mib: 64,
        }
    );
    assert_eq!(p(&["--mib", "511"]).unwrap().mib, 511);
}

#[test]
fn usage_errors() {
    for bad in [
        &["--mib", "63"][..],
        &["--mib", "512"],
        &["--mib", "+100"],
        &["--mib", ""],
        &["--mib"],
        &["--out", "a", "--out", "b"],
        &["--mib", "100", "--mib", "100"],
        &["--limit", "3"],
        &["extra"],
    ] {
        assert!(p(bad).is_err(), "{bad:?}");
    }
}

/// At the smallest target every class's file is what it claims: the engine (the code `jpdf-cli
/// info` runs) refuses each hostile file with the case's own error and opens each valid one.
/// `memory-cap`'s file is valid: without its lowered cap it opens (`wrong_exit` for a case
/// that expects the refusal), so only the cap refuses it.
#[test]
fn every_case_ends_as_expected_on_the_engine() {
    let d = scratch("engine");
    let file = d.join("limits.pdf");
    let results = run_cases(MIN_MIB * MIB, &file, true, &None, &mut engine_exec).unwrap();
    let got: Vec<(&str, &str)> = results.iter().map(|r| (r.id, r.status)).collect();
    let want: Vec<(&str, &str)> = CASES
        .iter()
        .map(|c| {
            let status = if c.cap_mib.is_some() {
                "wrong_exit"
            } else {
                "pass"
            };
            (c.id, status)
        })
        .collect();
    assert_eq!(got, want, "{results:?}");
    assert!(!file.exists(), "the last case's file is removed");
    std::fs::remove_dir_all(&d).unwrap();
}

/// The valid classes open with every page found, not just exit 0 by luck.
#[test]
fn the_valid_classes_have_their_page_counts() {
    let pages = |case: &str, target: u64| {
        let c = CASES.iter().find(|c| c.id == case).unwrap();
        let mut v = Vec::new();
        (c.generate)(&mut Out::new(&mut v), target).unwrap();
        Document::open(&v, &Limits::default()).map(|d| d.page_count())
    };
    assert_eq!(pages("long-comment", 4 * MIB), Ok(1));
    assert_eq!(pages("dense-kids", 4 * MIB), Ok(32_768));
    assert_eq!(pages("max-per-object", 4 * MIB), Ok(2));
    assert_eq!(pages("many-small", 4 * MIB), Ok(19));
    // 16 array pages and the string pages that fit at 64: 1, 2, 4, 8 and 16 MiB.
    assert_eq!(history_strings(MIN_MIB * MIB).len(), 5);
    assert_eq!(
        pages("cache-history", MIN_MIB * MIB),
        Ok(16 + history_strings(MIN_MIB * MIB).len())
    );
}

/// The case list the spec's item 4 names, in run order, and the one lowered cap.
#[test]
fn the_cases_are_the_spec_list() {
    let ids: Vec<&str> = CASES.iter().map(|c| c.id).collect();
    assert_eq!(
        ids.join(" "),
        "nested-strings shared-body stacked-prev xref-entries max-per-object dense-kids \
         long-comment memory-cap cache-history many-small"
    );
    let capped: Vec<(&str, Option<u64>)> = CASES
        .iter()
        .filter(|c| c.cap_mib.is_some())
        .map(|c| (c.id, c.cap_mib))
        .collect();
    assert_eq!(capped, [("memory-cap", Some(129))]);
    let memory = CASES.iter().find(|c| c.id == "memory-cap").unwrap();
    assert_eq!(memory.expect, Expect::Refused("limit exceeded: memory"));
}

/// cache-history and many-small stay under the object limits that would otherwise fire first:
/// 2^20 objects per parse (an array's items plus the page dictionary's few objects) and
/// 20 M objects per document (the sum over all pages).
#[test]
fn the_small_object_classes_sit_under_the_object_limits() {
    let l = Limits::default();
    let per_parse = u64::try_from(l.max_objects_per_parse).unwrap();
    let per_doc = u64::try_from(l.max_objects_per_document).unwrap();
    assert!(MAX_ITEMS + 16 < per_parse);
    let arrays: u64 = (0..ARRAY_PAGES).map(array_items).sum();
    assert_eq!(array_items(0), 1024);
    assert_eq!(array_items(9), 1024 << 9);
    assert_eq!(array_items(10), MAX_ITEMS);
    assert_eq!(array_items(ARRAY_PAGES - 1), MAX_ITEMS);
    assert!(arrays + 64 * 16 < per_doc, "{arrays}");
    // many-small: the most whole pages of names under the document limit, with room for
    // the other objects of the run (the page dictionaries, the tree, the catalog).
    assert!(SMALL_PAGES * (MAX_ITEMS + 16) + 1024 < per_doc);
    assert!((SMALL_PAGES + 1) * MAX_ITEMS > per_doc);
    // The strings stay under the 32 MiB string limit and double from 1 MiB.
    let s = history_strings(DEFAULT_MIB * MIB);
    assert_eq!(
        s.get(..6),
        Some(&[MIB, 2 * MIB, 4 * MIB, 8 * MIB, 16 * MIB, MAX_STRING][..])
    );
    assert!(s.iter().all(|&n| n <= MAX_STRING));
}

/// The counts the classes are built from, at the default size: each stays under the limit
/// that would otherwise fire first, or (xref-entries) far over the one it targets.
#[test]
fn default_size_parameters_sit_where_the_spec_says() {
    let t = DEFAULT_MIB * MIB;
    let mut sink = io::sink();
    let mut o = Out::new(&mut sink);
    xref_entries(&mut o, t).unwrap();
    assert!(o.pos <= t && o.pos > t - 200, "{}", o.pos);
    let entries = (t - 200) / 20;
    // The issue's "10 M entries", and so far over the 2^21-entry limit.
    assert!(entries > 10_000_000, "{entries}");
    // dense-kids: exactly the 1 000 000-page limit, and under the 512 MiB file limit.
    let mut sink = io::sink();
    let mut o = Out::new(&mut sink);
    dense_kids(&mut o, t).unwrap();
    assert!(o.pos <= t && o.pos >= t / 2, "{}", o.pos);
    assert_eq!(dense_pages(t), 1_000_000);
    // nested-strings: the first kid's string (every later header and close) under 32 MiB.
    assert_eq!(nested_pages(t), 600_000);
    let header = len(format!("{:07} 0 obj << /Type /Page /S (", 3).as_bytes());
    assert!(nested_pages(t) * (header + len(b") >> endobj ")) < 32 * MIB);
    assert_eq!(shared_kids(t), 100_000);
    assert_eq!(STACKED_SECTIONS, 1000);
    // max-per-object: just under the string and per-parse object limits, 13 pairs.
    assert_eq!(
        (MAX_STRING, MAX_ENTRIES),
        (32 * MIB - 4096, (1 << 19) - 1024)
    );
    const { assert!(2 * MAX_ENTRIES + 8 < 1 << 20) };
    assert_eq!(max_pairs(t), 13);
}

/// R1.1 (PR #349): the max-per-object pair count reaches half the target and stays under
/// 512 MiB at every `--mib` (the payloads plus at most 4 KiB per pair of headers and xref).
#[test]
fn max_per_object_fits_at_every_size() {
    let pair = pair_bytes();
    for mib in MIN_MIB..=MAX_MIB {
        let t = mib * MIB;
        let pairs = max_pairs(t);
        assert!(pairs * pair >= t / 2, "{mib} MiB");
        assert!(pairs * (pair + 4096) <= 512 * MIB - 4096, "{mib} MiB");
    }
}

#[test]
fn every_case_reaches_its_size_at_the_bounds() {
    for mib in [MIN_MIB, 75, 76, 79, DEFAULT_MIB, MAX_MIB] {
        let t = mib * MIB;
        for c in CASES {
            let mut sink = io::sink();
            let mut o = Out::new(&mut sink);
            (c.generate)(&mut o, t).unwrap();
            assert!(size_ok(o.pos, t), "{} at {mib} MiB: {} bytes", c.id, o.pos);
        }
    }
}

#[test]
fn the_size_check_is_exact_at_both_ends() {
    let t = 100 * MIB;
    assert!(size_ok(t / 2, t));
    assert!(!size_ok(t / 2 - 1, t));
    assert!(size_ok(512 * MIB, t));
    assert!(!size_ok(512 * MIB + 1, t));
}

#[test]
fn verdicts_follow_the_spec() {
    let refused = Expect::Refused("limit exceeded: cross-reference entries");
    let msg = "jpdf-cli: limit exceeded: cross-reference entries\n";
    let cases = [
        (Expect::Opens, outcome(Status::Ok, Some(0), ""), "pass"),
        (refused, outcome(Status::Error, Some(2), msg), "pass"),
        (
            refused,
            outcome(Status::Error, Some(2), "jpdf-cli: limit exceeded: pages\n"),
            "wrong_error",
        ),
        // The text must follow the CLI's prefix, not just appear somewhere.
        (
            refused,
            outcome(
                Status::Error,
                Some(2),
                "limit exceeded: cross-reference entries\n",
            ),
            "wrong_error",
        ),
        (refused, outcome(Status::Ok, Some(0), ""), "wrong_exit"),
        (
            refused,
            outcome(Status::NotImplemented, Some(3), msg),
            "wrong_exit",
        ),
        (
            Expect::Opens,
            outcome(Status::Error, Some(2), msg),
            "wrong_exit",
        ),
        (refused, outcome(Status::Crash, Some(101), msg), "crash"),
        (Expect::Opens, outcome(Status::Crash, None, ""), "crash"),
        (refused, outcome(Status::Timeout, None, msg), "timeout"),
        (Expect::Opens, outcome(Status::Timeout, None, ""), "timeout"),
    ];
    for (expect, o, want) in cases {
        assert_eq!(verdict(expect, Some(&o)), want, "{expect:?} {o:?}");
    }
    assert_eq!(verdict(Expect::Opens, None), "crash");
}

#[test]
fn each_file_is_fresh_and_removed_after_its_run() {
    let d = scratch("fresh");
    let file = d.join("limits.pdf");
    let mut seen = Vec::new();
    let results = run_cases(MIN_MIB * MIB, &file, false, &None, &mut |f, _| {
        seen.push(std::fs::metadata(f).unwrap().len());
        None
    })
    .unwrap();
    assert!(!file.exists());
    let sizes: Vec<u64> = results.iter().map(|r| r.bytes).collect();
    assert_eq!(seen, sizes);
    // A run that couldn't start is a crash, with the reason kept.
    for r in &results {
        assert_eq!(
            (r.status, r.exit, r.ms, r.stderr.as_deref()),
            ("crash", None, None, Some("cannot start jpdf-cli"))
        );
    }
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn an_unwritable_file_is_a_tool_failure() {
    let d = scratch("unwritable");
    let e = run_cases(
        MIN_MIB * MIB,
        &d.join("no/such/dir/x.pdf"),
        false,
        &None,
        &mut |_, _| None,
    )
    .unwrap_err();
    assert!(e.starts_with("case nested-strings: cannot write"), "{e}");
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn results_json_has_the_spec_shape() {
    let results = [
        CaseResult {
            id: "a",
            bytes: 10,
            status: "pass",
            exit: Some(2),
            signal: None,
            ms: Some(5),
            report: Some(Report {
                peak: 7,
                cap: 8,
                vm_peak: Some(Some(4096)),
            }),
            baseline: Some(6),
            stderr: None,
        },
        CaseResult {
            id: "b",
            bytes: 11,
            status: "crash",
            exit: None,
            signal: Some(6),
            ms: Some(9),
            report: None,
            baseline: None,
            stderr: Some("boom \"x\"\n".into()),
        },
    ];
    assert_eq!(
        results_json(&results, 500, true, "linux", true),
        "{\"schema\":2,\"target_bytes\":500,\"memory_limit_kib\":2097152,\"time_limit_ms\":20000,\"platform\":\"linux\",\"baseline\":true,\"failed\":1,\"cases\":[\
         {\"id\":\"a\",\"bytes\":10,\"status\":\"pass\",\"exit\":2,\"signal\":null,\"ms\":5,\"counted_peak\":7,\"os_peak\":4096,\"baseline\":6},\
         {\"id\":\"b\",\"bytes\":11,\"status\":\"crash\",\"exit\":null,\"signal\":6,\"ms\":9,\"counted_peak\":null,\"os_peak\":null,\"baseline\":null,\"stderr\":\"boom \\\"x\\\"\\n\"}]}\n"
    );
    let empty = results_json(&[], 1, false, "macos", false);
    assert!(empty.contains("\"memory_limit_kib\":null,"), "{empty}");
    assert!(
        empty.contains("\"platform\":\"macos\",\"baseline\":false,"),
        "{empty}"
    );
}

/// End to end through the memory wrapper with a fake `jpdf-cli` that checks the variables the
/// harness sets, writes a report line and refuses every file as overlapping (or, under
/// `JPDF_MEM_CAP_MIB=129`, as over the memory limit), against a baseline under a scratch root:
/// `nested-strings` is within its baseline, `shared-body` is missing from the platform's entry,
/// `memory-cap` passes its baseline, and the rest fail their verdicts.
#[cfg(unix)]
#[test]
fn run_with_a_fake_cli_writes_the_results() {
    jpdf_bench::engine::start_watchdog().unwrap();
    let d = scratch("fake");
    let cli = d.join("jpdf-cli");
    std::fs::write(
        &cli,
        "#!/bin/sh\n\
         [ \"$1\" = info ] && [ -f \"$2\" ] && [ \"$JPDF_MEM_REPORT\" = 1 ] || exit 9\n\
         if [ \"${JPDF_MEM_CAP_MIB-unset}\" = 129 ]; then\n\
           echo 'jpdf-cli: limit exceeded: memory' >&2\n\
           echo 'jpdf-cli: memory: peak 2097152 bytes, cap 135266304 bytes, VmPeak 4 kB' >&2\n\
           exit 2\n\
         fi\n\
         [ \"${JPDF_MEM_CAP_MIB-unset}\" = unset ] || exit 9\n\
         echo 'jpdf-cli: malformed PDF: indirect objects overlap at byte 1' >&2\n\
         echo 'jpdf-cli: memory: peak 5 bytes, cap 1610612736 bytes, VmPeak 4 kB' >&2\n\
         exit 2\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
    let root = d.join("root");
    std::fs::create_dir_all(root.join("ops/metrics")).unwrap();
    // memory-cap's peak (2 MiB) is exactly its limit for a baseline of 953 251:
    // 953 251 + 95 325 + 1 MiB = 2 097 152.
    std::fs::write(
        root.join(BASELINE),
        format!(
            "{{\"schema\":1,\"{}\":{{\"64\":{{\"nested-strings\":{{\"counted\":5}},\
             \"memory-cap\":{{\"counted\":953251}}}}}}}}",
            platform()
        ),
    )
    .unwrap();
    assert_eq!(counted_limit(953_251), 2_097_152);
    let mem = crate::nightly::memory_limit_applies();
    let out = d.join("out");
    assert_eq!(run_with(&root, &cli, mem, &out, MIN_MIB), Ok(false));
    let text = std::fs::read_to_string(out.join("limits.json")).unwrap();
    let v = jpdf_testgen::json::parse(&text).unwrap();
    use jpdf_testgen::json::Value;
    assert_eq!(v.get("failed"), Some(&Value::Number("8".into())));
    assert_eq!(v.get("baseline"), Some(&Value::Bool(true)));
    let cases = v.get("cases").and_then(|c| c.as_array()).unwrap();
    let field = |c: &Value, k: &str| match c.get(k).unwrap() {
        Value::String(s) | Value::Number(s) => s.clone(),
        Value::Null => "null".into(),
        other => format!("{other:?}"),
    };
    let got: Vec<String> = cases
        .iter()
        .map(|c| {
            format!(
                "{}:{}:{}:{}",
                field(c, "id"),
                field(c, "status"),
                field(c, "counted_peak"),
                field(c, "baseline")
            )
        })
        .collect();
    assert_eq!(
        got.join(" "),
        "nested-strings:pass:5:5 shared-body:no_baseline:5:null \
         stacked-prev:wrong_error:5:null xref-entries:wrong_error:5:null \
         max-per-object:wrong_exit:5:null dense-kids:wrong_exit:5:null \
         long-comment:wrong_exit:5:null memory-cap:pass:2097152:953251 \
         cache-history:wrong_exit:5:null many-small:wrong_exit:5:null"
    );
    assert!(cases.iter().all(|c| field(c, "os_peak") == "4096"));
    assert!(!out.join("work/limits.pdf").exists());
    // One byte lower, memory-cap's limit is under its peak.
    std::fs::write(
        root.join(BASELINE),
        format!(
            "{{\"schema\":1,\"{}\":{{\"64\":{{\"memory-cap\":{{\"counted\":953250}}}}}}}}",
            platform()
        ),
    )
    .unwrap();
    assert_eq!(counted_limit(953_250), 2_097_151);
    let results = run_results(&root, &cli, mem, &out, MIN_MIB).unwrap();
    let memory = results.iter().find(|r| r.id == "memory-cap").unwrap();
    assert_eq!(memory.status, "over_baseline");
    // With no entry for the platform at this target, nothing is checked against a baseline.
    let results = run_results(&root, &cli, mem, &out, MIN_MIB + 1).unwrap();
    let statuses: Vec<&str> = results.iter().map(|r| r.status).collect();
    assert_eq!(statuses.first().copied(), Some("pass"));
    assert_eq!(statuses.get(1).copied(), Some("pass"));
    assert_eq!(statuses.get(7).copied(), Some("pass"));
    std::fs::remove_dir_all(&d).unwrap();
}

#[test]
fn the_report_line_is_parsed_exactly() {
    let r = |s: &str| parse_report(s.as_bytes());
    let full = |peak, cap, vm| {
        Some(Report {
            peak,
            cap,
            vm_peak: vm,
        })
    };
    assert_eq!(
        r("jpdf-cli: memory: peak 5 bytes, cap 9 bytes\n"),
        full(5, 9, None)
    );
    assert_eq!(
        r("jpdf-cli: memory: peak 5 bytes, cap 9 bytes, VmPeak 3 kB"),
        full(5, 9, Some(Some(3072)))
    );
    assert_eq!(
        r("jpdf-cli: memory: peak 5 bytes, cap 9 bytes, VmPeak unknown\n"),
        full(5, 9, Some(None))
    );
    // After a failure line, and the last report line wins.
    assert_eq!(
        r("jpdf-cli: limit exceeded: memory\n\
           jpdf-cli: memory: peak 1 bytes, cap 2 bytes\n\
           jpdf-cli: memory: peak 0 bytes, cap 3 bytes\n"),
        full(0, 3, None)
    );
    for bad in [
        "",
        "jpdf-cli: limit exceeded: memory\n",
        "jpdf-cli: memory: peak  5 bytes, cap 9 bytes",
        "jpdf-cli: memory: peak +5 bytes, cap 9 bytes",
        "jpdf-cli: memory: peak 5 bytes, cap 9",
        "jpdf-cli: memory: peak 5 bytes, cap 9 bytes, VmPeak 3",
        "jpdf-cli: memory: peak 5 bytes, cap 9 bytes, VmPeak 3 kB extra",
        "jpdf-cli: memory: peak 5 bytes, cap 9 bytes.",
        "jpdf-cli: memory: peak 18446744073709551616 bytes, cap 9 bytes",
        "jpdf-cli: memory: peak 5 bytes, cap 9 bytes, VmPeak 18014398509481984 kB",
        " jpdf-cli: memory: peak 5 bytes, cap 9 bytes",
    ] {
        assert_eq!(r(bad), None, "{bad:?}");
    }
}

/// ADR 0017 Verification: each failure rule at its exact boundary.
#[test]
fn memory_rules_hold_at_their_exact_boundaries() {
    let rep = |peak, vm| Report {
        peak,
        cap: 1,
        vm_peak: vm,
    };
    let st = |r: &Report, linux, present, base| memory_status(Some(r), 1, linux, present, base);
    // Counted peak against its baseline, with baselines not divisible by 10: 19 + 1 + 1 MiB.
    assert_eq!(counted_limit(19), 20 + MIB);
    assert_eq!(counted_limit(1_000_000_009), 1_100_000_009 + MIB);
    for b in [19, 1_000_000_009] {
        let at = counted_limit(b);
        assert_eq!(st(&rep(at, None), false, true, Some(b)), None, "{b}");
        assert_eq!(
            st(&rep(at + 1, None), false, true, Some(b)),
            Some("over_baseline"),
            "{b}"
        );
    }
    // The Linux OS peak: exactly 2 GiB − 64 MiB passes, one byte more fails; off Linux it is
    // not checked.
    assert_eq!(OS_CEILING, 2_080_374_784);
    let ok = Some(Some(OS_CEILING));
    let over = Some(Some(OS_CEILING + 1));
    assert_eq!(st(&rep(5, ok), true, false, None), None);
    assert_eq!(st(&rep(5, over), true, false, None), Some("over_ceiling"));
    assert_eq!(st(&rep(5, over), false, false, None), None);
    // A counted peak of 0 fails, 1 byte passes.
    assert_eq!(st(&rep(0, ok), true, false, None), Some("no_allocator"));
    assert_eq!(st(&rep(1, ok), true, false, None), None);
    // No report, or on Linux no VmPeak.
    assert_eq!(
        memory_status(None, 1, false, false, None),
        Some("no_report")
    );
    // The reported cap must be the one the case runs at: one byte either way is `wrong_cap`,
    // which comes before the peaks and after a missing report.
    let r = rep(5, ok);
    assert_eq!(memory_status(Some(&r), 1, true, false, None), None);
    assert_eq!(
        memory_status(Some(&r), 0, true, false, None),
        Some("wrong_cap")
    );
    assert_eq!(
        memory_status(Some(&r), 2, true, false, None),
        Some("wrong_cap")
    );
    let zero = rep(0, over);
    assert_eq!(
        memory_status(Some(&zero), 2, true, false, None),
        Some("wrong_cap")
    );
    assert_eq!(
        memory_status(Some(&rep(5, None)), 2, true, false, None),
        Some("no_report")
    );
    assert_eq!(st(&rep(5, None), true, false, None), Some("no_report"));
    assert_eq!(
        st(&rep(5, Some(None)), true, false, None),
        Some("no_report")
    );
    assert_eq!(st(&rep(5, Some(None)), false, false, None), None);
    // A platform entry without the case; no entry at all checks nothing.
    assert_eq!(st(&rep(5, None), false, true, None), Some("no_baseline"));
    assert_eq!(st(&rep(u64::MAX, None), false, false, None), None);
    // The order: no_allocator before over_ceiling before the baseline.
    assert_eq!(st(&rep(0, over), true, true, None), Some("no_allocator"));
    assert_eq!(st(&rep(5, over), true, true, None), Some("over_ceiling"));
}

/// The baseline lookup takes the platform and `--mib` keys it is given, and nothing else.
#[test]
fn baselines_are_keyed_by_platform_and_target() {
    let text = "{\"schema\":1,\
        \"linux\":{\"64\":{\"a\":{\"counted\":100}},\"500\":{\"a\":{\"counted\":200}}},\
        \"macos\":{\"64\":{\"a\":{\"counted\":300},\"b\":{\"counted\":7}}}}";
    let get = |p: &str, m: u64| {
        baselines(text, p, m)
            .unwrap()
            .map(|b| b.into_iter().collect::<Vec<_>>())
    };
    let one = |id: &str, n: u64| Some(vec![(id.to_owned(), n)]);
    assert_eq!(get("linux", 64), one("a", 100));
    assert_eq!(get("linux", 500), one("a", 200));
    assert_eq!(
        get("macos", 64),
        Some(vec![("a".to_owned(), 300), ("b".to_owned(), 7)])
    );
    assert_eq!(get("linux", 65), None);
    assert_eq!(get("macos", 500), None);
    assert_eq!(get("other", 64), None);
    assert_eq!(baselines("{\"schema\":1}", "linux", 64), Ok(None));
    // A lone `0` is a value with one spelling; `00` and `064` are refused below.
    assert_eq!(
        baselines("{\"schema\":1,\"linux\":{\"0\":{}}}", "linux", 64),
        Ok(None)
    );
    for bad in [
        "",
        "[]",
        "{}",
        "{\"schema\":2}",
        "{\"schema\":1,\"linux\":[]}",
        "{\"schema\":1,\"linux\":{\"64\":[]}}",
        "{\"schema\":1,\"linux\":{\"64\":{\"a\":5}}}",
        "{\"schema\":1,\"linux\":{\"64\":{\"a\":{\"counted\":\"5\"}}}}",
        "{\"schema\":1,\"linux\":{\"64\":{\"a\":{\"counted\":-5}}}}",
        "{\"schema\":1,\"linux\":{\"64\":{\"a\":{\"counted\":5.5}}}}",
        "{\"schema\":1,\"linux\":{\"64\":{\"a\":{\"counted\":5,\"x\":1}}}}",
        "{\"schema\":1,\"linux\":{\"64\":{\"a\":{\"peak\":5}}}}",
        "{\"schema\":1,\"windows\":{\"64\":{}}}",
        "{\"schema\":1,\"Linux\":{\"64\":{}}}",
        "{\"schema\":1,\"linux\":{\"sixty-four\":{}}}",
        "{\"schema\":1,\"linux\":{\" 64\":{}}}",
        "{\"schema\":1,\"linux\":{\"\":{}}}",
        "{\"schema\":1,\"linux\":{\"64\":{},\"064\":{}}}",
        "{\"schema\":1,\"linux\":{\"0\":{},\"00\":{}}}",
    ] {
        assert!(baselines(bad, "linux", 64).is_err(), "{bad:?}");
    }
    // A bad entry under another key still fails: the whole file is checked.
    assert!(
        baselines(
            "{\"schema\":1,\"macos\":{\"64\":{\"a\":{\"counted\":\"x\"}}},\"linux\":{\"64\":{}}}",
            "linux",
            64
        )
        .is_err()
    );
}

/// The committed baseline holds every case for the runs that check it: `ci linux` (64) and the
/// nightly (500) on Linux, and the same on macOS.
#[test]
fn the_committed_baseline_covers_every_case() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    for platform in ["linux", "macos"] {
        for mib in [MIN_MIB, DEFAULT_MIB] {
            let base = read_baselines(&root, platform, mib)
                .unwrap()
                .unwrap_or_else(|| panic!("{BASELINE}: no entry for {platform} at {mib}"));
            let ids: Vec<&str> = base.keys().map(String::as_str).collect();
            let mut want: Vec<&str> = CASES.iter().map(|c| c.id).collect();
            want.sort_unstable();
            assert_eq!(ids, want, "{platform} {mib}");
            assert!(base.values().all(|&n| n > 0), "{platform} {mib}");
        }
    }
}

/// The baseline file is read up to exactly 1 MiB; one byte more, or no file, is a tool failure.
#[test]
fn the_baseline_file_is_capped_at_one_mib_and_required() {
    let d = scratch("cap");
    let root = d.join("root");
    std::fs::create_dir_all(root.join("ops/metrics")).unwrap();
    let e = read_baselines(&root, "linux", 64).unwrap_err();
    assert!(e.starts_with("cannot read "), "{e}");
    let body = "{\"schema\":1,\"linux\":{\"64\":{\"a\":{\"counted\":5}}}}";
    let mib = usize::try_from(MIB).unwrap();
    let padded = |n: usize| format!("{body}{}", " ".repeat(n - body.len()));
    std::fs::write(root.join(BASELINE), padded(mib)).unwrap();
    let got = read_baselines(&root, "linux", 64).unwrap().unwrap();
    assert_eq!(got.get("a"), Some(&5));
    std::fs::write(root.join(BASELINE), padded(mib + 1)).unwrap();
    let e = read_baselines(&root, "linux", 64).unwrap_err();
    assert!(e.ends_with("larger than 1 MiB"), "{e}");
    std::fs::remove_dir_all(&d).unwrap();
}
