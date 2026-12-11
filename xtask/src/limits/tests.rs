//! specs/tooling/limits.md "Tests".

use super::*;
use jpdf_engine::{Document, Limits, RebuildCause};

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
    Some(match Document::open_slice(&bytes, &Limits::default()) {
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
    let results = run_cases(MIN_MIB * MIB, &file, Host::Linux, &None, &mut engine_exec).unwrap();
    let got: Vec<(&str, &str)> = results.iter().map(|r| (r.id, r.status)).collect();
    // re-resolve runs on macOS only (its own engine test is
    // `re_resolve_parses_its_object_once_per_page`).
    let want: Vec<(&str, &str)> = CASES
        .iter()
        .filter(|c| !c.macos_only)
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
        Document::open_slice(&v, &Limits::default()).map(|d| d.page_count())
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

/// AC.115 (audit 0007): `dense-kids` at the page limit (spec item 4) opens with every page,
/// so the verdict the spec claims at the limit holds, not only at the smallest target's
/// 524 288 pages. 128 000 000 bytes is the smallest target with 1 000 000 pages (one byte
/// less has 999 999), so this is the cheapest file at the limit.
#[test]
fn dense_kids_opens_at_the_page_limit() {
    let at_limit = 128_000_000;
    assert_eq!(Limits::default().max_pages, 1_000_000);
    assert_eq!(dense_pages(at_limit), 1_000_000);
    assert_eq!(dense_pages(at_limit - 1), 999_999);
    let c = CASES.iter().find(|c| c.id == "dense-kids").unwrap();
    let mut v = Vec::new();
    (c.generate)(&mut Out::new(&mut v), at_limit).unwrap();
    let pages = Document::open_slice(&v, &Limits::default()).map(|d| d.page_count());
    assert_eq!(pages, Ok(1_000_000));
}

/// The rebuild classes reach the scan by the trigger each is built for, and open with their one
/// page; the near misses differ only by that trigger or by the fake header's string.
#[test]
fn the_rebuild_classes_take_their_trigger() {
    let generated = |case: &str, target: u64| {
        let c = CASES.iter().find(|c| c.id == case).unwrap();
        let mut v = Vec::new();
        (c.generate)(&mut Out::new(&mut v), target).unwrap();
        v
    };
    let open = |v: &[u8]| {
        Document::open_slice(v, &Limits::default())
            .map(|d| (d.page_count(), d.recovery().rebuild()))
    };
    let t = 4 * MIB;
    // Exactly the limit's headers, and no startxref, open rebuilt; one more is refused.
    assert_eq!(
        Ok(REBUILD_ENTRIES),
        u64::try_from(Limits::default().max_xref_entries)
    );
    for (case, headers) in [
        ("rebuild-entries", REBUILD_ENTRIES),
        ("rebuild-entries-over", REBUILD_ENTRIES + 1),
    ] {
        let v = generated(case, t);
        assert_eq!(
            v.windows(5).filter(|w| *w == b" obj ").count(),
            usize::try_from(headers).unwrap(),
            "{case}"
        );
        assert!(!v.windows(9).any(|w| w == b"startxref"), "{case}");
    }
    assert_eq!(
        open(&generated("rebuild-entries", t)),
        Ok((1, Some(RebuildCause::NoStartxref)))
    );
    // rebuild-entries-over's refusal is `every_case_ends_as_expected_on_the_engine`'s.
    let strings = generated("rebuild-strings", t);
    assert_eq!(open(&strings), Ok((1, Some(RebuildCause::NoStartxref))));
    // One string at this size, holding nested fake headers, and no startxref.
    assert!(strings.windows(11).any(|w| w == b"\n4 0 obj (3"));
    assert!(!strings.windows(8).any(|w| w == b"\n5 0 obj"));
    assert!(strings.windows(9).filter(|w| *w == FAKE_HEADER).count() > 100_000);
    assert!(!strings.windows(9).any(|w| w == b"startxref"));
    // Near miss: the first fake header out of its string (the opening parenthesis before it
    // removed, and one close with it so the rest stays balanced) is found, and is the last
    // definition of object 3, a string.
    let at = strings
        .windows(10)
        .position(|w| w == b"(3 0 obj (")
        .unwrap();
    let mut found = strings.clone();
    found.remove(at);
    let close = found.iter().rposition(|&b| b == b')').unwrap();
    found.remove(close);
    let e = open(&found).unwrap_err().to_string();
    assert_eq!(e, "malformed PDF: page tree kid is not a dictionary");
    let used = generated("rebuild-used", t);
    assert_eq!(open(&used), Ok((1, Some(RebuildCause::UsedEntry))));
    // Near miss: the page's entry holding its own offset opens without a rebuild.
    let page = used.windows(7).position(|w| w == b"3 0 obj").unwrap();
    let pages = used.windows(7).position(|w| w == b"2 0 obj").unwrap();
    let (bad, good) = (
        format!("{pages:010} 00000 n"),
        format!("{page:010} 00000 n"),
    );
    let entries = used
        .windows(bad.len())
        .filter(|w| *w == bad.as_bytes())
        .count();
    assert_eq!(entries, 2, "the page tree's entry and the page's");
    let text = String::from_utf8_lossy(&used).into_owned();
    let fixed = text.replacen(&format!("{bad}\r\n{bad}"), &format!("{bad}\r\n{good}"), 1);
    assert_ne!(fixed, text);
    assert_eq!(open(fixed.as_bytes()), Ok((1, None)));
}

/// The case list the spec's item 4 names, in run order, and the one lowered cap.
#[test]
fn the_cases_are_the_spec_list() {
    let ids: Vec<&str> = CASES.iter().map(|c| c.id).collect();
    assert_eq!(
        ids.join(" "),
        "nested-strings shared-body stacked-prev xref-entries max-per-object dense-kids \
         long-comment memory-cap cache-history many-small rebuild-entries rebuild-entries-over \
         rebuild-strings rebuild-used re-resolve"
    );
    let macos: Vec<&str> = CASES
        .iter()
        .filter(|c| c.macos_only)
        .map(|c| c.id)
        .collect();
    assert_eq!(macos, ["re-resolve"]);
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
/// 20 M objects per job (the sum over all pages).
#[test]
fn the_small_object_classes_sit_under_the_object_limits() {
    let l = Limits::default();
    let per_parse = u64::try_from(l.max_objects_per_parse).unwrap();
    let per_doc = u64::try_from(l.max_objects_per_job).unwrap();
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

/// AC.119 (audit 0007): the closed form counts what formatting each entry counts, at every
/// digit-count boundary and at `MAX_ENTRIES` (the sum `pair_bytes` formerly made per call).
#[test]
fn entry_bytes_matches_the_formatted_entries() {
    let formatted = |n: u64| -> u64 { (0..n).map(|k| len(format!(" /k{k} 0").as_bytes())).sum() };
    for n in [
        0, 1, 9, 10, 11, 99, 100, 101, 999, 1000, 1001, 99_999, 100_000, 100_001,
    ] {
        assert_eq!(entry_bytes(n), formatted(n), "{n}");
    }
    assert_eq!(entry_bytes(MAX_ENTRIES), formatted(MAX_ENTRIES));
    assert_eq!(PAIR_BYTES, MAX_STRING + formatted(MAX_ENTRIES));
}

/// R1.1 (PR #349): the max-per-object pair count reaches half the target and stays under
/// 512 MiB at every `--mib` (the payloads plus at most 4 KiB per pair of headers and xref).
#[test]
fn max_per_object_fits_at_every_size() {
    let pair = PAIR_BYTES;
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
    let results = run_cases(MIN_MIB * MIB, &file, Host::Other, &None, &mut |f, _| {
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
        Host::Other,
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
            footprint: Some(3),
            footprint_baseline: Some(2),
            footprint_first: Some(9),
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
            footprint: None,
            footprint_baseline: None,
            footprint_first: None,
            stderr: Some("boom \"x\"\n".into()),
        },
    ];
    assert_eq!(
        results_json(&results, 500, true, "linux", true),
        "{\"schema\":4,\"target_bytes\":500,\"memory_limit_kib\":2097152,\"time_limit_ms\":20000,\"platform\":\"linux\",\"baseline\":true,\"failed\":1,\"cases\":[\
         {\"id\":\"a\",\"bytes\":10,\"status\":\"pass\",\"exit\":2,\"signal\":null,\"ms\":5,\"counted_peak\":7,\"os_peak\":4096,\"baseline\":6,\"footprint\":3,\"footprint_baseline\":2,\"footprint_first\":9},\
         {\"id\":\"b\",\"bytes\":11,\"status\":\"crash\",\"exit\":null,\"signal\":6,\"ms\":9,\"counted_peak\":null,\"os_peak\":null,\"baseline\":null,\"footprint\":null,\"footprint_baseline\":null,\"footprint_first\":null,\"stderr\":\"boom \\\"x\\\"\\n\"}]}\n"
    );
    let empty = results_json(&[], 1, false, "macos-26", false);
    assert!(empty.contains("\"memory_limit_kib\":null,"), "{empty}");
    assert!(
        empty.contains("\"platform\":\"macos-26\",\"baseline\":false,"),
        "{empty}"
    );
}

/// End to end through the memory wrapper (on macOS, `/usr/bin/time -l`) with a fake `jpdf-cli` that
/// checks the variables the harness sets, writes a report line and refuses every file with
/// `nested-strings`' message (or, under `JPDF_MEM_CAP_MIB=129`, as over the memory limit, after
/// Perl holds 64 MB), against a baseline under a scratch root: `nested-strings` is within its
/// baseline, `shared-body` is missing from the platform's entry, `memory-cap` passes its baseline,
/// and the rest fail their verdicts; on macOS `memory-cap`'s footprint then fails a baseline of 1.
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
           exec perl -e '$x = \"a\" x 64000000; exit 2'\n\
         fi\n\
         [ \"${JPDF_MEM_CAP_MIB-unset}\" = unset ] || exit 9\n\
         echo 'jpdf-cli: malformed PDF: page tree kid is not a dictionary' >&2\n\
         echo 'jpdf-cli: memory: peak 5 bytes, cap 1610612736 bytes, VmPeak 4 kB' >&2\n\
         exit 2\n",
    )
    .unwrap();
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&cli, std::fs::Permissions::from_mode(0o755)).unwrap();
    let root = d.join("root");
    std::fs::create_dir_all(root.join("ops/metrics")).unwrap();
    // memory-cap's peak (2 MiB) is exactly its limit for a baseline of 953 251:
    // 953 251 + 95 325 + 1 MiB = 2 097 152. On macOS each entry also has a footprint, here
    // 1 GB (the fake's runs stay far under its limit) unless `footprint` says otherwise.
    let macos = Host::current() == Host::Macos;
    let entry = |counted: u64, footprint: u64| {
        if macos {
            format!("{{\"counted\":{counted},\"footprint\":{footprint}}}")
        } else {
            format!("{{\"counted\":{counted}}}")
        }
    };
    let write_base = |cases: &str| {
        std::fs::write(
            root.join(BASELINE),
            format!(
                "{{\"schema\":3,\"{}\":{{\"64\":{{{cases}}}}}}}",
                platform().unwrap()
            ),
        )
        .unwrap();
    };
    write_base(&format!(
        "\"nested-strings\":{},\"memory-cap\":{}",
        entry(5, 1_000_000_000),
        entry(953_251, 1_000_000_000)
    ));
    assert_eq!(counted_limit(953_251), 2_097_152);
    let mem = crate::nightly::memory_limit_applies();
    let out = d.join("out");
    assert_eq!(run_with(&root, &cli, mem, &out, MIN_MIB), Ok(false));
    let text = std::fs::read_to_string(out.join("limits.json")).unwrap();
    let v = jpdf_testgen::json::parse(&text).unwrap();
    use jpdf_testgen::json::Value;
    let failed = if macos { "13" } else { "12" };
    assert_eq!(v.get("failed"), Some(&Value::Number(failed.into())));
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
    let mut want = "nested-strings:pass:5:5 shared-body:no_baseline:5:null \
         stacked-prev:wrong_error:5:null xref-entries:wrong_error:5:null \
         max-per-object:wrong_exit:5:null dense-kids:wrong_exit:5:null \
         long-comment:wrong_exit:5:null memory-cap:pass:2097152:953251 \
         cache-history:wrong_exit:5:null many-small:wrong_exit:5:null \
         rebuild-entries:wrong_exit:5:null rebuild-entries-over:wrong_error:5:null \
         rebuild-strings:wrong_exit:5:null rebuild-used:wrong_exit:5:null"
        .to_owned();
    if macos {
        want.push_str(" re-resolve:wrong_exit:5:null");
    }
    assert_eq!(got.join(" "), want);
    assert!(cases.iter().all(|c| field(c, "os_peak") == "4096"));
    // On macOS every run has `time`'s footprint, and the entry's footprint is reported.
    for c in cases {
        let (f, fb) = (field(c, "footprint"), field(c, "footprint_baseline"));
        if macos {
            assert!(f.parse::<u64>().is_ok_and(|n| n > 0), "{f}");
            let id = field(c, "id");
            let base = ["nested-strings", "memory-cap"].contains(&id.as_str());
            assert_eq!(fb, if base { "1000000000" } else { "null" }, "{id}");
        } else {
            assert_eq!((f.as_str(), fb.as_str()), ("null", "null"));
        }
    }
    assert!(!out.join("work/limits.pdf").exists());
    // One byte lower, memory-cap's limit is under its peak.
    write_base(&format!("\"memory-cap\":{}", entry(953_250, 1_000_000_000)));
    assert_eq!(counted_limit(953_250), 2_097_151);
    let results = run_results(&root, &cli, mem, &out, MIN_MIB).unwrap();
    let memory = results.iter().find(|r| r.id == "memory-cap").unwrap();
    assert_eq!(memory.status, "over_baseline");
    if macos {
        // The counted peak within its baseline, the footprint (Perl's 64 MB) over a baseline
        // of 1, whose limit is 16 MiB + 1.
        write_base(&format!("\"memory-cap\":{}", entry(953_251, 1)));
        let results = run_results(&root, &cli, mem, &out, MIN_MIB).unwrap();
        let memory = results.iter().find(|r| r.id == "memory-cap").unwrap();
        assert_eq!(memory.status, "over_footprint", "{memory:?}");
        assert!(memory.footprint > Some(footprint_limit(1)), "{memory:?}");
        // Over on its first run too, so it ran again, with that footprint kept.
        assert!(
            memory.footprint_first > Some(footprint_limit(1)),
            "{memory:?}"
        );
        let json = std::fs::read_to_string(out.join("limits.json")).unwrap();
        let first = memory.footprint_first.unwrap();
        assert!(
            json.contains(&format!(",\"footprint_first\":{first},\"stderr\"")),
            "{json}"
        );
    }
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
    let counted = |b| {
        Some(Peaks {
            counted: b,
            footprint: None,
        })
    };
    let st = |r: &Report, host, present, base| memory_status(Some(r), None, 1, host, present, base);
    // Counted peak against its baseline, with baselines not divisible by 10: 19 + 1 + 1 MiB.
    assert_eq!(counted_limit(19), 20 + MIB);
    assert_eq!(counted_limit(1_000_000_009), 1_100_000_009 + MIB);
    for b in [19, 1_000_000_009] {
        let at = counted_limit(b);
        assert_eq!(st(&rep(at, None), Host::Other, true, counted(b)), None);
        assert_eq!(
            st(&rep(at + 1, None), Host::Other, true, counted(b)),
            Some("over_baseline"),
            "{b}"
        );
    }
    // The Linux OS peak: exactly 2 GiB − 64 MiB passes, one byte more fails; on another host
    // it is not checked.
    assert_eq!(OS_CEILING, 2_080_374_784);
    let ok = Some(Some(OS_CEILING));
    let over = Some(Some(OS_CEILING + 1));
    assert_eq!(st(&rep(5, ok), Host::Linux, false, None), None);
    assert_eq!(
        st(&rep(5, over), Host::Linux, false, None),
        Some("over_ceiling")
    );
    assert_eq!(st(&rep(5, over), Host::Other, false, None), None);
    // A counted peak of 0 fails, 1 byte passes.
    assert_eq!(
        st(&rep(0, ok), Host::Linux, false, None),
        Some("no_allocator")
    );
    assert_eq!(st(&rep(1, ok), Host::Linux, false, None), None);
    // No report, or on Linux no VmPeak.
    assert_eq!(
        memory_status(None, Some(1), 1, Host::Macos, false, None),
        Some("no_report")
    );
    // The reported cap must be the one the case runs at: one byte either way is `wrong_cap`,
    // which comes before the peaks and after a missing report.
    let r = rep(5, ok);
    let capped = |r: &Report, cap| memory_status(Some(r), None, cap, Host::Linux, false, None);
    assert_eq!(capped(&r, 1), None);
    assert_eq!(capped(&r, 0), Some("wrong_cap"));
    assert_eq!(capped(&r, 2), Some("wrong_cap"));
    assert_eq!(capped(&rep(0, over), 2), Some("wrong_cap"));
    assert_eq!(capped(&rep(5, None), 2), Some("no_report"));
    assert_eq!(
        st(&rep(5, None), Host::Linux, false, None),
        Some("no_report")
    );
    assert_eq!(
        st(&rep(5, Some(None)), Host::Linux, false, None),
        Some("no_report")
    );
    assert_eq!(st(&rep(5, Some(None)), Host::Other, false, None), None);
    // A platform entry without the case; no entry at all checks nothing.
    assert_eq!(
        st(&rep(5, None), Host::Other, true, None),
        Some("no_baseline")
    );
    assert_eq!(st(&rep(u64::MAX, None), Host::Other, false, None), None);
    // The order: no_allocator before over_ceiling before the baseline.
    assert_eq!(
        st(&rep(0, over), Host::Linux, true, None),
        Some("no_allocator")
    );
    assert_eq!(
        st(&rep(5, over), Host::Linux, true, None),
        Some("over_ceiling")
    );
}

/// The macOS rules (ADR 0017 §4, task 9): the footprint is required, has the 2 GiB − 64 MiB
/// ceiling and its own baseline at `b + b / 4 + 16 MiB`; neither is read on another host.
#[test]
fn macos_footprint_rules_hold_at_their_exact_boundaries() {
    let r = Report {
        peak: 5,
        cap: 1,
        vm_peak: None,
    };
    let mac = |f, present, base| memory_status(Some(&r), f, 1, Host::Macos, present, base);
    let peaks = |c, f| {
        Some(Peaks {
            counted: c,
            footprint: Some(f),
        })
    };
    // The ceiling: exactly passes, one byte more fails; on Linux a footprint is not read.
    assert_eq!(mac(Some(OS_CEILING), false, None), None);
    assert_eq!(mac(Some(OS_CEILING + 1), false, None), Some("over_ceiling"));
    let linux = Report {
        vm_peak: Some(Some(5)),
        ..r
    };
    assert_eq!(
        memory_status(
            Some(&linux),
            Some(OS_CEILING + 1),
            1,
            Host::Linux,
            true,
            peaks(5, 0)
        ),
        None
    );
    // No footprint on macOS is `no_report`, whatever else the line has.
    assert_eq!(mac(None, false, None), Some("no_report"));
    assert_eq!(
        memory_status(Some(&linux), None, 1, Host::Macos, false, None),
        Some("no_report")
    );
    // The footprint baseline, with baselines not divisible by 4: 19 + 4 + 16 MiB.
    assert_eq!(footprint_limit(19), 23 + 16 * MIB);
    assert_eq!(footprint_limit(1_000_000_003), 1_250_000_003 + 16 * MIB);
    for b in [19, 1_000_000_003] {
        let at = footprint_limit(b);
        assert_eq!(mac(Some(at), true, peaks(5, b)), None, "{b}");
        assert_eq!(
            mac(Some(at + 1), true, peaks(5, b)),
            Some("over_footprint"),
            "{b}"
        );
    }
    // The order: over_ceiling before the baselines, the counted baseline before the
    // footprint's; a missing case is `no_baseline`; without the platform's entry nothing is
    // checked against a baseline.
    assert_eq!(
        mac(Some(OS_CEILING + 1), true, peaks(5, 0)),
        Some("over_ceiling")
    );
    let big = Report { peak: MIB + 1, ..r };
    assert_eq!(
        memory_status(
            Some(&big),
            Some(17 * MIB),
            1,
            Host::Macos,
            true,
            peaks(0, 0)
        ),
        Some("over_baseline")
    );
    assert_eq!(
        memory_status(
            Some(&big),
            Some(16 * MIB),
            1,
            Host::Macos,
            true,
            peaks(0, 0)
        ),
        Some("over_baseline")
    );
    assert_eq!(
        mac(Some(17 * MIB), true, peaks(0, 0)),
        Some("over_footprint")
    );
    assert_eq!(mac(Some(17 * MIB), true, None), Some("no_baseline"));
    assert_eq!(mac(Some(17 * MIB), false, None), None);
}

/// A case that opens, measured on macOS against a baseline of `counted` and footprint 0 (so
/// the footprint limit is 16 MiB), its runs reporting the counted peak `peak` and the
/// footprints and exit codes of `seq` in turn (then 0 and 0), run `n` (from 1) taking `n` ms:
/// its result and how many times it ran.
fn opens_with_footprints(peak: u64, counted: u64, seq: &[(u64, i32)]) -> (CaseResult, usize) {
    let case = CASES
        .iter()
        .copied()
        .find(|c| matches!(c.expect, Expect::Opens) && c.cap_mib.is_none())
        .unwrap();
    let base: Baselines = Some(
        [(
            case.id.to_string(),
            Peaks {
                counted,
                footprint: Some(0),
            },
        )]
        .into(),
    );
    let mut calls = 0;
    let r = measure(case, 9, Host::Macos, &base, &mut || {
        let (f, code) = seq.get(calls).copied().unwrap_or((0, 0));
        calls = calls.saturating_add(1);
        Some(Outcome {
            took: Duration::from_millis(calls as u64),
            ..outcome(
                if code == 0 { Status::Ok } else { Status::Error },
                Some(code),
                &format!(
                    "jpdf-cli: memory: peak {peak} bytes, cap 1610612736 bytes\n  {f}  peak memory footprint\n"
                ),
            )
        })
    });
    (r, calls)
}

/// A case whose only failure is `over_footprint` runs once more, and the second run is its
/// result, with the first run's footprint kept (#1452, spec item 6); any other result, a pass
/// or `over_baseline` included, runs once.
#[test]
fn an_over_footprint_case_runs_again_once() {
    let over = 16 * MIB + 1;
    // Over, then within: passes on the second run, whose time is the case's.
    let (r, calls) = opens_with_footprints(5, 1 << 40, &[(over, 0), (16 * MIB, 0)]);
    assert_eq!(
        (r.status, r.footprint, r.footprint_first, r.ms, calls),
        ("pass", Some(16 * MIB), Some(over), Some(2), 2),
        "{r:?}"
    );
    assert_eq!(r.stderr, None);
    // Over twice: fails with both footprints, and no third run.
    let (r, calls) = opens_with_footprints(5, 1 << 40, &[(over, 0), (over + 7, 0)]);
    assert_eq!(
        (r.status, r.footprint, r.footprint_first, r.ms, calls),
        ("over_footprint", Some(over + 7), Some(over), Some(2), 2),
        "{r:?}"
    );
    assert!(r.stderr.is_some());
    // Over, then a wrong exit: the second run's verdict, exit and stderr are the case's.
    let (r, calls) = opens_with_footprints(5, 1 << 40, &[(over, 0), (16 * MIB, 3)]);
    assert_eq!(
        (r.status, r.exit, r.footprint_first, r.ms, calls),
        ("wrong_exit", Some(3), Some(over), Some(2), 2),
        "{r:?}"
    );
    assert!(
        r.stderr
            .is_some_and(|e| e.contains(&format!("  {}  peak", 16 * MIB)))
    );
    // Within the first time: one run, no first footprint.
    let (r, calls) = opens_with_footprints(5, 1 << 40, &[(16 * MIB, 0)]);
    assert_eq!(
        (r.status, r.footprint, r.footprint_first, r.ms, calls),
        ("pass", Some(16 * MIB), None, Some(1), 1),
        "{r:?}"
    );
    // Over the counted baseline (checked before the footprint): one run, even with the
    // footprint over too.
    let (r, calls) = opens_with_footprints(MIB + 1, 0, &[(over, 0), (0, 0)]);
    assert_eq!(
        (r.status, r.footprint, r.footprint_first, calls),
        ("over_baseline", Some(over), None, 1),
        "{r:?}"
    );
}

/// The footprint line of macOS `/usr/bin/time -l` (spec item 6), parsed exactly; the last one
/// wins.
#[test]
fn the_footprint_line_is_parsed_exactly() {
    let f = |s: &str| parse_footprint(s.as_bytes());
    let real = "jpdf-cli: memory: peak 5 bytes, cap 9 bytes\n\
        \x20       0.00 real         0.00 user         0.00 sys\n\
        \x20            1998848  maximum resident set size\n\
        \x20            1212728  peak memory footprint\n";
    assert_eq!(f(real), Some(1_212_728));
    assert_eq!(f("1  peak memory footprint"), Some(1));
    assert_eq!(
        f("  7  peak memory footprint\n  8  peak memory footprint\n"),
        Some(8)
    );
    for bad in [
        "",
        "  1998848  maximum resident set size\n",
        "  1212728 peak memory footprint",
        "  1212728  peak memory footprint ",
        "  1212728  peak memory footprint kB",
        "  -5  peak memory footprint",
        "  +5  peak memory footprint",
        "  1 212 728  peak memory footprint",
        "\t5  peak memory footprint",
        "x 5  peak memory footprint",
        "  peak memory footprint",
        "  18446744073709551616  peak memory footprint",
    ] {
        assert_eq!(f(bad), None, "{bad:?}");
    }
}

/// On macOS each run goes through `/usr/bin/time -l`; elsewhere `jpdf-cli` runs directly.
#[test]
fn runs_go_through_time_on_macos_only() {
    let (cli, file) = (Path::new("/c/jpdf-cli"), Path::new("/w/limits.pdf"));
    let shown = |(p, a): (PathBuf, Vec<std::ffi::OsString>)| {
        let mut v = vec![p.display().to_string()];
        v.extend(a.iter().map(|s| s.to_string_lossy().into_owned()));
        v.join(" ")
    };
    assert_eq!(
        shown(command(Host::Macos, cli, file)),
        "/usr/bin/time -l /c/jpdf-cli info /w/limits.pdf"
    );
    for host in [Host::Linux, Host::Other] {
        assert_eq!(
            shown(command(host, cli, file)),
            "/c/jpdf-cli info /w/limits.pdf"
        );
    }
}

/// The re-resolve structure on the engine, scaled down with the retained budget (the release
/// sizes are too slow for an unoptimized engine; their arithmetic is
/// `re_resolve_sizes_sit_where_the_spec_says`): the file opens with every page, the object
/// pages read as untyped, and the object is parsed once per page. The proof is the lexing
/// budget: every other object is resolved once (the walk resolves each kid once, and the
/// padding comment is never lexed), so with `k` parses the open lexes at most
/// `L − n + k × (n + 4096)` bytes (`L` the unpadded file, `n` the object's string, 4096 a
/// bound on its header and `endobj`). A budget of `L + (resolves − 2) × n + resolves × 4096`
/// is enough for `resolves − 1` parses, so an open that passes it parsed at least `resolves`.
#[test]
fn re_resolve_parses_its_object_once_per_page() {
    let small = Resolve {
        fillers: 72,
        filler_len: 64 * 1024 - 4096,
        resolves: RE_RESOLVE.resolves,
        resolved_len: MIB + 4096,
        min_size: 0,
    };
    let retained = 4 * MIB;
    let generate = |target| {
        let mut v = Vec::new();
        resolve_file(&mut Out::new(&mut v), target, small).unwrap();
        v
    };
    let unpadded = len(&generate(0));
    let (n, k) = (small.resolved_len, small.resolves);
    let budget = unpadded + (k - 2) * n + k * 4096;
    // A file whose default factor of 4 leaves about 512 KiB of slack under `budget`; the
    // header comment is the only thing that grows with the target, so one more pass makes
    // the length exact.
    let want = (budget - 512 * 1024) / 4;
    let first = len(&generate(want));
    let file = generate(want + (want - first));
    assert_eq!(len(&file), want);
    let limits = |slack: u64| Limits {
        max_retained_bytes_per_document: retained,
        lex_budget_factor: 4,
        lex_budget_slack: usize::try_from(slack).unwrap(),
        ..Limits::default()
    };
    // Under `budget`: refused for the bytes it lexed, so the object was parsed `k` times.
    let at = |slack| Document::open_slice(&file, &limits(slack)).map(|d| d.page_count());
    let slack = budget - 4 * want;
    assert!(slack <= MIB, "{slack}");
    assert_eq!(
        at(slack).map_err(|e| e.to_string()),
        Err("limit exceeded: bytes lexed per job".into())
    );
    // In a file 1 MiB longer (4 MiB more budget, and `k` parses lex about `k` × 4 KiB more than
    // `budget`) it opens: every page, the object pages untyped.
    let pages = usize::try_from(small.fillers + k).unwrap();
    let longer = generate(want + (want - first) + MIB);
    let doc = Document::open_slice(&longer, &limits(slack)).unwrap();
    assert_eq!(doc.page_count(), pages);
    let kinds: Vec<_> = doc.recovery().tolerances().iter().collect();
    assert_eq!(kinds, [jpdf_engine::Tolerance::UntypedPage]);
    // The control: with room in the cache for the object, it is parsed once and the same
    // budget is enough.
    let roomy = Limits {
        max_retained_bytes_per_document: 64 * MIB,
        ..limits(slack)
    };
    assert_eq!(
        Document::open_slice(&file, &roomy).map(|d| d.page_count()),
        Ok(pages)
    );
}

/// The release sizes of re-resolve (spec item 4): the fillers fill the 128 MiB retained budget
/// leaving less than one filler of room, under the object's 32 MiB buffer; the object grows to
/// 32 MiB; what it lexes fits the budget of its smallest file, and every size stays under the
/// 512 MiB file limit and the object limits.
#[test]
fn re_resolve_sizes_sit_where_the_spec_says() {
    let l = Limits::default();
    let r = RE_RESOLVE;
    let retained = l.max_retained_bytes_per_document;
    assert_eq!(retained, 128 * MIB);
    assert!(r.fillers * r.filler_len > retained);
    // One filler's buffer (1 MiB) plus its page is the most room left, far under the object.
    assert!(r.filler_len < MIB && r.filler_len + 4096 <= MIB);
    assert!(r.resolved_len > 16 * MIB && r.resolved_len < 32 * MIB);
    assert_eq!(r.resolves, 64);
    // Lexed: the fillers once and the object `resolves` times, plus 4 KiB per object for
    // headers, under 4 × the smallest file + 1 MiB, the default budget.
    let lexed = r.fillers * (r.filler_len + 4096) + r.resolves * (r.resolved_len + 4096);
    let factor = u64::try_from(l.lex_budget_factor).unwrap();
    let slack = u64::try_from(l.lex_budget_slack).unwrap();
    assert!(lexed <= factor * r.min_size + slack, "{lexed}");
    // ...and the minimum is not far above what that needs (within 10 %).
    assert!(r.min_size * 9 / 10 <= lexed / factor, "{lexed}");
    // Objects: each page dictionary and the object, far under the per-document limit even
    // counted once per resolve.
    let objects = 8 * (r.fillers + r.resolves) + r.resolves;
    assert!(objects < u64::try_from(l.max_objects_per_job).unwrap() / 1000);
    // Size: at least the minimum at the smallest target, the target itself past it.
    for mib in [MIN_MIB, 319, 320, 321, DEFAULT_MIB, MAX_MIB] {
        let t = mib * MIB;
        let mut sink = io::sink();
        let mut o = Out::new(&mut sink);
        re_resolve(&mut o, t).unwrap();
        let want = t.max(r.min_size);
        assert!(o.pos <= want && o.pos + MIB > want, "{mib}: {}", o.pos);
        assert!(size_ok(o.pos, t), "{mib}");
    }
}

/// The baseline lookup takes the platform and `--mib` keys it is given, and nothing else.
#[test]
fn baselines_are_keyed_by_platform_and_target() {
    let text = "{\"schema\":3,\
        \"linux\":{\"64\":{\"a\":{\"counted\":100}},\"500\":{\"a\":{\"counted\":200}}},\
        \"macos-26\":{\"64\":{\"a\":{\"counted\":300,\"footprint\":30},\
                              \"b\":{\"counted\":7,\"footprint\":8}}},\
        \"macos-15\":{\"64\":{\"a\":{\"counted\":301,\"footprint\":9}}}}";
    let get = |p: &str, m: u64| {
        baselines(text, p, m).unwrap().map(|b| {
            b.into_iter()
                .map(|(id, p)| (id, p.counted, p.footprint))
                .collect::<Vec<_>>()
        })
    };
    let one = |id: &str, n: u64| Some(vec![(id.to_owned(), n, None)]);
    assert_eq!(get("linux", 64), one("a", 100));
    assert_eq!(get("linux", 500), one("a", 200));
    assert_eq!(
        get("macos-26", 64),
        Some(vec![
            ("a".to_owned(), 300, Some(30)),
            ("b".to_owned(), 7, Some(8))
        ])
    );
    assert_eq!(
        get("macos-15", 64),
        Some(vec![("a".to_owned(), 301, Some(9))])
    );
    assert_eq!(get("linux", 65), None);
    assert_eq!(get("macos-26", 500), None);
    // Another macOS version, or the bare platform name schema 2 used, has no entry.
    for p in "macos-14 macos-27 macos-1 macos other".split(' ') {
        assert_eq!(get(p, 64), None, "{p}");
    }
    assert_eq!(baselines("{\"schema\":3}", "linux", 64), Ok(None));
    // A lone `0` is a value with one spelling; `00` and `064` are refused below.
    assert_eq!(
        baselines("{\"schema\":3,\"linux\":{\"0\":{}}}", "linux", 64),
        Ok(None)
    );
    assert_eq!(
        baselines("{\"schema\":3,\"macos-9\":{\"64\":{}}}", "macos-9", 64),
        Ok(Some(std::collections::BTreeMap::new()))
    );
    let mut bad: Vec<String> = "_ [] {} {\"schema\":1} {\"schema\":2} {\"schema\":4}"
        .split(' ')
        .map(|s| {
            if s == "_" {
                String::new()
            } else {
                s.to_owned()
            }
        })
        .collect();
    let linux = [
        "[]",
        "{\"64\":[]}",
        "{\"64\":{\"a\":5}}",
        "{\"64\":{\"a\":{\"counted\":\"5\"}}}",
        "{\"64\":{\"a\":{\"counted\":-5}}}",
        "{\"64\":{\"a\":{\"counted\":5.5}}}",
        "{\"64\":{\"a\":{\"counted\":5,\"x\":1}}}",
        "{\"64\":{\"a\":{\"peak\":5}}}",
        "{\"64\":{\"a\":{\"counted\":5,\"footprint\":6}}}",
        "{\"sixty-four\":{}}",
        "{\" 64\":{}}",
        "{\"\":{}}",
        "{\"64\":{},\"064\":{}}",
        "{\"0\":{},\"00\":{}}",
    ];
    bad.extend(linux.map(|v| format!("{{\"schema\":3,\"linux\":{v}}}")));
    let macos = [
        "{\"64\":{\"a\":{\"counted\":5}}}",
        "{\"64\":{\"a\":{\"footprint\":6,\"counted\":5}}}",
        "{\"64\":{\"a\":{\"counted\":5,\"footprint\":\"6\"}}}",
        "{\"64\":{\"a\":{\"counted\":5,\"footprint\":-6}}}",
        "{\"64\":{\"a\":{\"counted\":5,\"footprint\":6,\"x\":1}}}",
        "{\"64\":{\"a\":{\"counted\":5,\"os\":6}}}",
    ];
    bad.extend(macos.map(|v| format!("{{\"schema\":3,\"macos-26\":{v}}}")));
    // Every platform key but `linux` and `macos-<major>` (digits, no leading zero, not 0).
    let keys = "macos windows Linux linux- macos- macos-0 macos-015 macos-26.5 macos-x macos-+26 \
        Macos-26 macos_26 macos--26 macos-26- macos-99999999999999999999 macos-\u{662}\u{666}";
    let spaced = [" macos-26", "macos-26 ", "macos- 26"];
    for k in keys.split(' ').chain(spaced) {
        bad.extend([format!("{{\"schema\":3,\"{k}\":{{\"64\":{{}}}}}}")]);
    }
    for b in &bad {
        assert!(baselines(b, "linux", 64).is_err(), "{b:?}");
    }
    // A bad entry under another key still fails: the whole file is checked.
    assert!(
        baselines(
            "{\"schema\":3,\"macos-15\":{\"64\":{\"a\":{\"counted\":5}}},\"linux\":{\"64\":{}}}",
            "linux",
            64
        )
        .is_err()
    );
}

/// The host's baseline key: `linux`, `other`, or `macos-` and the major version that
/// `sw_vers -productVersion` printed, read exactly.
#[test]
fn the_macos_version_gives_the_platform_key() {
    let good = "15:15 15.0:15 15.7.4:15 26.5.1:26 26.0.1:26 26.10:26 9.0.0:9 26\n:26 15.0\n:15";
    for case in good.split(' ') {
        let (text, want) = case.rsplit_once(':').unwrap();
        assert_eq!(macos_major(text), Some(want.parse().unwrap()), "{text:?}");
        let key = platform_key(Host::Macos, Some(text));
        assert_eq!(key, Ok(format!("macos-{want}")), "{text:?}");
    }
    let bad = "0 0.1 015.0 15.01 15.0.01 15. .15 15..0 15.0.0.0 15.0.0. v15 15a 15,0 -15 +15 \
        \u{661}\u{665} 99999999999999999999.0";
    let mut bad: Vec<&str> = bad.split(' ').collect();
    bad.extend(["", "\n", " 15", "15 ", "15\n\n", "\n15", "15\r\n", "15.0\t"]);
    for text in bad {
        assert_eq!(macos_major(text), None, "{text:?}");
        let e = platform_key(Host::Macos, Some(text)).unwrap_err();
        assert!(e.ends_with("is not a macOS version"), "{e}");
    }
    assert_eq!(
        platform_key(Host::Macos, None),
        Err("cannot read the macOS version".into())
    );
    // Off macOS the version is not read.
    for v in [None, Some("26.5.1"), Some("junk")] {
        assert_eq!(platform_key(Host::Linux, v), Ok("linux".into()));
        assert_eq!(platform_key(Host::Other, v), Ok("other".into()));
    }
    // This host's key: on macOS from the real `sw_vers`.
    let key = platform().unwrap();
    match Host::current() {
        Host::Linux => assert_eq!(key, "linux"),
        Host::Other => assert_eq!(key, "other"),
        Host::Macos => {
            let major = key
                .strip_prefix("macos-")
                .and_then(|m| m.parse::<u64>().ok());
            assert!(major.is_some_and(|m| m >= 11), "{key}");
        }
    }
}

/// The committed baseline holds every case for the runs that check it: `ci linux` (64) and the
/// nightly (500) on Linux; `ci macos` (64) on the hosted `macos-15` runner; and 64 and 500 on
/// macOS 26 (the Mac mini), with the macOS-only cases under the `macos-` keys alone and a
/// footprint for every case there.
#[test]
fn the_committed_baseline_covers_every_case() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let entries = [
        ("linux", MIN_MIB),
        ("linux", DEFAULT_MIB),
        ("macos-15", MIN_MIB),
        ("macos-26", MIN_MIB),
        ("macos-26", DEFAULT_MIB),
    ];
    for (platform, mib) in entries {
        let macos = platform.starts_with("macos-");
        let base = read_baselines(&root, platform, mib)
            .unwrap()
            .unwrap_or_else(|| panic!("{BASELINE}: no entry for {platform} at {mib}"));
        let ids: Vec<&str> = base.keys().map(String::as_str).collect();
        let mut want: Vec<&str> = CASES
            .iter()
            .filter(|c| macos || !c.macos_only)
            .map(|c| c.id)
            .collect();
        want.sort_unstable();
        assert_eq!(ids, want, "{platform} {mib}");
        for (id, p) in &base {
            assert!(p.counted > 0, "{platform} {mib} {id}");
            if macos {
                assert!(p.footprint > Some(0), "{platform} {mib} {id}");
            } else {
                assert_eq!(p.footprint, None, "{platform} {mib} {id}");
            }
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
    let body = "{\"schema\":3,\"linux\":{\"64\":{\"a\":{\"counted\":5}}}}";
    let mib = usize::try_from(MIB).unwrap();
    let padded = |n: usize| format!("{body}{}", " ".repeat(n - body.len()));
    std::fs::write(root.join(BASELINE), padded(mib)).unwrap();
    let got = read_baselines(&root, "linux", 64).unwrap().unwrap();
    assert_eq!(got.get("a").map(|p| p.counted), Some(5));
    std::fs::write(root.join(BASELINE), padded(mib + 1)).unwrap();
    let e = read_baselines(&root, "linux", 64).unwrap_err();
    assert!(e.ends_with("larger than 1 MiB"), "{e}");
    std::fs::remove_dir_all(&d).unwrap();
}
