//! Tests of `cargo xtask protected-tests` (specs/tooling/protected-tests.md, Tests).

use super::*;
use crate::steps::{Log, Outcome, exit_code};
use std::os::unix::fs::{PermissionsExt as _, symlink};

fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("xtask-ptests-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    fs::canonicalize(d).unwrap()
}

fn write(root: &Path, rel: &str, text: &str) {
    let p = root.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

/// Two entries: `a` (macOS, a driver target, two tools, a helper directory) and `b` (both
/// platforms, a workflow and a driver target, no tools).
const BASE: &str = r#"
# a comment
[[entry]]
name = "a"
script = "a/test.sh"
targets = ["ops/driver/driver.sh"]
platforms = ["macos"]
tools = ["bash", "py=python3.14|python3.12"]
helpers = ["a/fakebin"]

[[entry]]
name = "b"
script = "b/test.sh"
targets = [
  ".github/workflows/w.yml",
  "ops/driver/other.sh",
]
platforms = ["linux", "macos"]
tools = []
"#;

/// A repo root with the protected list, the targets, the two scripts, a helper file and the
/// manifest `manifest`.
fn fixture(tag: &str, manifest: &str) -> PathBuf {
    let root = scratch(tag);
    write(
        &root,
        PROTECTED,
        "# protected\nops/driver/\n.github/\ndeny.toml\n",
    );
    for t in [
        "ops/driver/driver.sh",
        "ops/driver/other.sh",
        ".github/workflows/w.yml",
        "deny.toml",
        "ops/proposals/x/driver.sh",
        "ops/driverx.sh",
    ] {
        write(&root, t, "target\n");
    }
    write(&root, "ops/protected-tests/a/test.sh", "#!/bin/sh\n");
    write(&root, "ops/protected-tests/b/test.sh", "#!/bin/sh\n");
    write(&root, "ops/protected-tests/a/fakebin/gh", "#!/bin/sh\n");
    write(&root, MANIFEST, manifest);
    root
}

/// `BASE` with `from` replaced by `to` (`from` must occur exactly once).
fn base_with(from: &str, to: &str) -> String {
    assert_eq!(BASE.matches(from).count(), 1, "{from}");
    BASE.replacen(from, to, 1)
}

/// One recorded run: the script, its arguments and its extra environment.
type Call = (PathBuf, Vec<PathBuf>, Vec<(String, PathBuf)>);

/// A recording host: `tools` are the program names on its PATH; a script whose path ends
/// with one of `fail` exits 1.
#[derive(Default)]
struct Fake {
    tools: Vec<&'static str>,
    fail: Vec<&'static str>,
    calls: Vec<Call>,
}

impl Host for Fake {
    fn resolve(&self, names: &[String]) -> Option<PathBuf> {
        names
            .iter()
            .find(|n| self.tools.contains(&n.as_str()))
            .map(|n| PathBuf::from("/bin").join(n))
    }

    fn run(
        &mut self,
        script: &Path,
        args: &[PathBuf],
        env: &[(String, PathBuf)],
    ) -> Result<(), String> {
        self.calls
            .push((script.to_path_buf(), args.to_vec(), env.to_vec()));
        if self.fail.iter().any(|f| script.ends_with(f)) {
            Err("exit 1".to_owned())
        } else {
            Ok(())
        }
    }
}

fn all_tools() -> Fake {
    Fake {
        tools: vec!["bash", "python3.14", "python3.12"],
        ..Fake::default()
    }
}

fn go(root: &Path, platform: Platform, opts: &Opts, host: &mut Fake) -> Log {
    drive(root, platform, opts, host, Log::default())
}

/// The outcome of step `name`.
fn step<'a>(log: &'a Log, name: &str) -> &'a Outcome {
    &log.entries()
        .iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("no step {name}: {:?}", log.names()))
        .1
}

/// Step `name` failed with a reason containing `why`.
fn fails_with(log: &Log, name: &str, why: &str) -> bool {
    matches!(step(log, name), Outcome::Failed(r) if r.contains(why))
}

fn opts(copies: &[(&str, &str)], tests: &[(&str, &str)]) -> Opts {
    let pairs = |l: &[(&str, &str)]| {
        l.iter()
            .map(|(k, p)| ((*k).to_owned(), PathBuf::from(p)))
            .collect()
    };
    Opts {
        copies: pairs(copies),
        tests: pairs(tests),
    }
}

// ---------------------------------------------------------------------------------------------
// The manifest

#[test]
fn the_base_manifest_parses_to_its_entries() {
    let s = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    let got = parse_manifest(BASE).unwrap();
    assert_eq!(
        got,
        [
            Entry {
                line: 3,
                name: "a".into(),
                script: "a/test.sh".into(),
                targets: s(&["ops/driver/driver.sh"]),
                platforms: vec![Platform::Macos],
                tools: vec![
                    Tool {
                        key: "bash".into(),
                        names: s(&["bash"]),
                    },
                    Tool {
                        key: "py".into(),
                        names: s(&["python3.14", "python3.12"]),
                    },
                ],
                helpers: s(&["a/fakebin"]),
            },
            Entry {
                line: 11,
                name: "b".into(),
                script: "b/test.sh".into(),
                targets: s(&[".github/workflows/w.yml", "ops/driver/other.sh"]),
                platforms: vec![Platform::Linux, Platform::Macos],
                tools: vec![],
                helpers: vec![],
            },
        ]
    );
}

/// Each malformed manifest, as (BASE text, replacement, error text); every other key stays
/// valid, so the error is the one under test.
#[test]
fn malformed_manifests_are_rejected() {
    let cases: &[(&str, &str, &str)] = &[
        ("name = \"a\"\n", "", "no name"),
        ("script = \"a/test.sh\"\n", "", "no script"),
        ("targets = [\"ops/driver/driver.sh\"]\n", "", "no targets"),
        ("platforms = [\"macos\"]\n", "", "no platforms"),
        ("tools = []\n", "", "no tools"),
        (
            "name = \"a\"\n",
            "name = \"a\"\nname = \"c\"\n",
            "name repeated",
        ),
        ("tools = []\n", "tools = []\ntools = []\n", "tools repeated"),
        ("tools = []\n", "colour = \"red\"\n", "unknown key"),
        ("tools = []\n", "tools\n", "expected [[entry]]"),
        (
            "# a comment\n",
            "name = \"x\"\n",
            "before the first [[entry]]",
        ),
        ("tools = []\n", "tools = [\n", "tools array not closed"),
        ("tools = []\n", "tools = [bash]\n", "expected [\"string\""),
        ("name = \"b\"", "name = \"a\"", "name \"a\" repeated"),
        ("name = \"a\"", "name = \"A\"", "is not [a-z]"),
        ("name = \"a\"", "name = \"-a\"", "is not [a-z]"),
        ("name = \"a\"", "name = 'a'", "expected one \"string\""),
        (
            "\"a/test.sh\"",
            "\"../a/test.sh\"",
            "not a clean relative path",
        ),
        (
            "\"a/test.sh\"",
            "\"/a/test.sh\"",
            "not a clean relative path",
        ),
        (
            "\"a/test.sh\"",
            "\"a//test.sh\"",
            "not a clean relative path",
        ),
        (
            "\"a/test.sh\"",
            "\"./a/test.sh\"",
            "not a clean relative path",
        ),
        (
            "\"a/test.sh\"",
            "\"a/test.sh/\"",
            "not a clean relative path",
        ),
        (
            "\"a/fakebin\"",
            "\"a/fake bin\"",
            "not a clean relative path",
        ),
        ("\"ops/driver/driver.sh\"]", "]", "targets is empty"),
        (
            "\"ops/driver/driver.sh\"]",
            "\"ops/driver/driver.sh\", \"ops/driver/driver.sh\"]",
            "a path listed twice",
        ),
        ("[\"macos\"]", "[\"windows\"]", "is not linux or macos"),
        ("[\"macos\"]", "[\"macOS\"]", "is not linux or macos"),
        ("[\"macos\"]", "[]", "platforms is empty"),
        ("[\"macos\"]", "[\"macos\", \"macos\"]", "lists one twice"),
        ("\"bash\", \"py", "\"Bash\", \"py", "tool \"Bash\""),
        (
            "\"bash\", \"py",
            "\"/bin/bash\", \"py",
            "tool \"/bin/bash\"",
        ),
        ("\"bash\", \"py", "\"py=\", \"py", "tool \"py=\""),
        ("\"bash\", \"py", "\"py=a||b\", \"py", "tool \"py=a||b\""),
        ("\"bash\", \"py", "\"py=.x\", \"py", "tool \"py=.x\""),
        ("\"bash\", \"py", "\"=bash\", \"py", "tool \"=bash\""),
        (
            "\"bash\", \"py",
            "\"py=bash\", \"py",
            "a tool key listed twice",
        ),
    ];
    for (from, to, want) in cases {
        let text = base_with(from, to);
        let err = parse_manifest(&text).expect_err(want);
        assert!(err.contains(want), "{from:?} -> {to:?}: {err}");
    }
    assert!(
        parse_manifest("# nothing\n")
            .unwrap_err()
            .contains("no [[entry]]")
    );
    assert!(parse_manifest("").unwrap_err().contains("no [[entry]]"));
}

/// The near misses of the cases above parse.
#[test]
fn near_misses_parse() {
    let ok = [
        ("helpers = [\"a/fakebin\"]\n", ""),
        ("name = \"a\"", "name = \"a-1\""),
        ("\"bash\", \"py", "\"jq\", \"py"),
        ("\"bash\", \"py", "\"pyx=python3.14\", \"py"),
        ("\"bash\", \"py", "\"tool9=g++|c_c.1-x\", \"py"),
        ("\"a/test.sh\"", "\"a/.hidden/test.sh\""),
        ("[\"macos\"]", "[\"macos\", \"linux\"]"),
    ];
    for (from, to) in ok {
        let text = base_with(from, to);
        assert!(parse_manifest(&text).is_ok(), "{from:?} -> {to:?}");
    }
}

/// Exact boundary of the name and tool-key length: 64 bytes pass, 65 fail.
#[test]
fn names_and_keys_are_at_most_64_bytes() {
    for (n, ok) in [(MAX_NAME, true), (MAX_NAME + 1, false)] {
        let name = "a".repeat(n);
        let text = base_with("name = \"a\"", &format!("name = \"{name}\""));
        assert_eq!(parse_manifest(&text).is_ok(), ok, "name of {n}");
        let text = base_with("\"bash\", \"py", &format!("\"{name}=bash\", \"py"));
        assert_eq!(parse_manifest(&text).is_ok(), ok, "key of {n}");
    }
}

// ---------------------------------------------------------------------------------------------
// The command line

#[test]
fn arguments_parse() {
    let a = |s: &str| s.split(' ').map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(parse(&[]).unwrap(), Opts::default());
    assert_eq!(
        parse(&a(
            "--copy ops/driver/driver.sh=x/d.sh --test a=y/t.sh --copy t=p=q"
        ))
        .unwrap(),
        opts(
            &[("ops/driver/driver.sh", "x/d.sh"), ("t", "p=q")],
            &[("a", "y/t.sh")]
        )
    );
    for (bad, why) in [
        ("--copy", "needs KEY=PATH"),
        ("--copy t", "expected KEY=PATH"),
        ("--copy =p", "expected KEY=PATH"),
        ("--copy t=", "expected KEY=PATH"),
        ("--copy t=a --copy t=b", "given twice"),
        ("--test a=x --test a=y", "given twice"),
        ("--entry a", "unknown argument"),
        ("protected-tests", "unknown argument"),
    ] {
        let err = parse(&a(bad)).expect_err(bad);
        assert!(err.contains(why), "{bad}: {err}");
    }
    // The same key under the two flags is not a repeat.
    assert!(parse(&a("--copy a=x --test a=y")).is_ok());
}

// ---------------------------------------------------------------------------------------------
// The run

#[test]
fn every_step_runs_in_order_and_passes() {
    let root = fixture("pass", BASE);
    let mut h = all_tools();
    let log = go(&root, Platform::Macos, &Opts::default(), &mut h);
    assert_eq!(log.names(), ["manifest", "arguments", "files", "a", "b"]);
    assert!(log.entries().iter().all(|(_, o)| *o == Outcome::Ok));
    assert_eq!(exit_code(&log), 0);
    let dir = root.join(DIR);
    assert_eq!(
        h.calls,
        [
            (
                dir.join("a/test.sh"),
                vec![PathBuf::from("ops/driver/driver.sh")],
                vec![
                    ("JPDF_TOOL_BASH".to_owned(), PathBuf::from("/bin/bash")),
                    ("JPDF_TOOL_PY".to_owned(), PathBuf::from("/bin/python3.14")),
                ],
            ),
            (
                dir.join("b/test.sh"),
                vec![
                    PathBuf::from(".github/workflows/w.yml"),
                    PathBuf::from("ops/driver/other.sh"),
                ],
                vec![],
            ),
        ]
    );
}

/// An entry not listed for the host passes its checks and doesn't run.
#[test]
fn an_entry_for_another_platform_is_checked_not_run() {
    let root = fixture("linux", BASE);
    let mut h = Fake::default();
    let log = go(&root, Platform::Linux, &Opts::default(), &mut h);
    assert_eq!(exit_code(&log), 0, "{:?}", log.entries());
    assert_eq!(h.calls.len(), 1);
    assert!(h.calls[0].0.ends_with("b/test.sh"));
    // Its checks still run there: a missing target fails `a` on Linux too.
    fs::remove_file(root.join("ops/driver/driver.sh")).unwrap();
    let log = go(
        &root,
        Platform::Linux,
        &Opts::default(),
        &mut Fake::default(),
    );
    assert!(fails_with(
        &log,
        "a",
        "target ops/driver/driver.sh is not a regular file"
    ));
}

/// A failing entry fails the run, and the entries after it still run.
#[test]
fn a_failing_entry_fails_the_run_and_the_rest_still_run() {
    let root = fixture("fail", BASE);
    let mut h = Fake {
        fail: vec!["a/test.sh"],
        ..all_tools()
    };
    let log = go(&root, Platform::Macos, &Opts::default(), &mut h);
    assert_eq!(log.names(), ["manifest", "arguments", "files", "a", "b"]);
    assert_eq!(*step(&log, "a"), Outcome::Failed("a: exit 1".to_owned()));
    assert_eq!(*step(&log, "b"), Outcome::Ok);
    assert_eq!(h.calls.len(), 2);
    assert_eq!(exit_code(&log), 1);
}

/// A tool none of whose names is on PATH fails the entry without running it; the first name
/// found is the one exported.
#[test]
fn a_missing_tool_fails_and_the_first_found_name_is_exported() {
    let root = fixture("tools", BASE);
    let mut h = Fake {
        tools: vec!["bash"],
        ..Fake::default()
    };
    let log = go(&root, Platform::Macos, &Opts::default(), &mut h);
    assert!(fails_with(&log, "a", "missing tool: python3.14|python3.12"));
    assert!(h.calls.iter().all(|c| !c.0.ends_with("a/test.sh")));
    assert_eq!(*step(&log, "b"), Outcome::Ok);
    // The near miss: only the second name is there.
    let mut h = Fake {
        tools: vec!["bash", "python3.12"],
        ..Fake::default()
    };
    let log = go(&root, Platform::Macos, &Opts::default(), &mut h);
    assert_eq!(*step(&log, "a"), Outcome::Ok);
    assert_eq!(h.calls[0].2[1].1, PathBuf::from("/bin/python3.12"));
}

/// Each target, script and helper check, with the failing change and its reason; the other
/// entry still passes.
#[test]
fn entry_checks_fail_their_entry() {
    let cases: &[(&str, &str, &str)] = &[
        // A proposal's copy: it exists, but no protected pattern matches it.
        (
            "\"ops/driver/driver.sh\"]",
            "\"ops/proposals/x/driver.sh\"]",
            "matches no pattern of ops/judge/protected.txt",
        ),
        // A prefix of a directory pattern without its `/`.
        (
            "\"ops/driver/driver.sh\"]",
            "\"ops/driverx.sh\"]",
            "matches no pattern",
        ),
        (
            "\"ops/driver/driver.sh\"]",
            "\"ops/driver/gone.sh\"]",
            "is not a regular file",
        ),
        // Protected, but no platform row: the judge's list file.
        (
            "\"ops/driver/driver.sh\"]",
            "\"deny.toml\"]",
            "no platform row matches",
        ),
        // A driver target listed for Linux only.
        ("[\"macos\"]", "[\"linux\"]", "its targets run on macos"),
        (
            "\"a/test.sh\"",
            "\"a/gone.sh\"",
            "script ops/protected-tests/a/gone.sh is not",
        ),
        (
            "\"a/fakebin\"",
            "\"a/fakebin/gone\"",
            "helper ops/protected-tests/a/fakebin/gone",
        ),
    ];
    for (from, to, want) in cases {
        let root = fixture("checks", &base_with(from, to));
        let mut h = all_tools();
        let log = go(&root, Platform::Linux, &Opts::default(), &mut h);
        assert!(
            fails_with(&log, "a", want),
            "{from:?} -> {to:?}: {:?}",
            log.entries()
        );
        assert_eq!(*step(&log, "b"), Outcome::Ok, "{from:?} -> {to:?}");
        assert_eq!(exit_code(&log), 1);
    }
}

/// The workflow row asks for Linux: `b` listed for macOS only fails; a driver target in a
/// directory pattern (`ops/driver/other.sh` under `ops/driver/`) and an exact pattern both
/// match.
#[test]
fn platform_rows_and_patterns() {
    let root = fixture("rows", &base_with("[\"linux\", \"macos\"]", "[\"macos\"]"));
    let log = go(&root, Platform::Macos, &Opts::default(), &mut all_tools());
    assert!(fails_with(&log, "b", "its targets run on linux"));
    assert!(is_protected("deny.toml", "deny.toml"));
    assert!(!is_protected("deny.toml.bak", "deny.toml"));
    assert!(is_protected("ops/driver/x", "ops/driver/"));
    assert!(!is_protected("ops/driverx", "ops/driver/"));
    assert_eq!(
        platforms_of("ops/driver/driver.sh"),
        Some(&[Platform::Macos][..])
    );
    assert_eq!(
        platforms_of(".github/workflows/ci.yml"),
        Some(&[Platform::Linux][..])
    );
    assert_eq!(platforms_of(".github/CODEOWNERS"), None);
    assert_eq!(platforms_of("ops/driverx.sh"), None);
    // No row nests in another, so the first match is the only one.
    for (a, _) in PLATFORM_TABLE {
        for (b, _) in PLATFORM_TABLE {
            assert!(a == b || !b.starts_with(a), "{a} nests {b}");
        }
    }
}

/// A script that is a symlink is not a regular file.
#[test]
fn a_symlinked_script_fails() {
    let root = fixture(
        "symlink-script",
        &base_with("\"a/test.sh\"", "\"a/link.sh\""),
    );
    symlink(
        root.join(DIR).join("a/test.sh"),
        root.join(DIR).join("a/link.sh"),
    )
    .unwrap();
    let log = go(&root, Platform::Macos, &Opts::default(), &mut all_tools());
    assert!(fails_with(
        &log,
        "a",
        "script ops/protected-tests/a/link.sh is not"
    ));
}

/// Every file under the directory needs an entry; files inside a helper directory are
/// covered, a name that only starts with the helper's is not.
#[test]
fn unlisted_files_fail() {
    let root = fixture("files", BASE);
    let log = go(&root, Platform::Macos, &Opts::default(), &mut all_tools());
    assert_eq!(*step(&log, "files"), Outcome::Ok);
    for stray in ["a/fakebin2", "stray.sh", "a/old-test.sh", "b/sub/x"] {
        let root = fixture("files", BASE);
        write(&root.join(DIR), stray, "x");
        let log = go(&root, Platform::Macos, &Opts::default(), &mut all_tools());
        assert!(
            fails_with(&log, "files", stray),
            "{stray}: {:?}",
            log.entries()
        );
        // The entries still run.
        assert_eq!(*step(&log, "a"), Outcome::Ok);
    }
    // A symlink is listed as a file, not followed.
    let root = fixture("files-link", BASE);
    symlink(root.join("ops/driver"), root.join(DIR).join("b/link")).unwrap();
    let log = go(&root, Platform::Macos, &Opts::default(), &mut all_tools());
    assert!(fails_with(&log, "files", "b/link"));
    // A helper that names a file covers that file.
    let root = fixture(
        "files-helper",
        &base_with("\"a/fakebin\"", "\"a/fakebin/gh\""),
    );
    let log = go(&root, Platform::Macos, &Opts::default(), &mut all_tools());
    assert_eq!(*step(&log, "files"), Outcome::Ok);
}

/// Exact boundaries of the listing: 4096 files and directories pass, 4097 fail; a file at
/// level 8 passes, at level 9 fails.
#[test]
fn listing_limits() {
    let root = scratch("limits");
    let many = root.join("many");
    fs::create_dir_all(&many).unwrap();
    for i in 0..MAX_LISTED {
        fs::write(many.join(format!("f{i}")), "").unwrap();
    }
    let mut out = Vec::new();
    assert!(list(&many, "", 1, &mut 0, &mut out).is_ok());
    assert_eq!(out.len(), MAX_LISTED);
    fs::write(many.join("one-more"), "").unwrap();
    let err = list(&many, "", 1, &mut 0, &mut Vec::new()).unwrap_err();
    assert!(err.contains("more than 4096"), "{err}");
    // Directories count too: 4095 files and one empty directory pass, a second fails.
    fs::remove_file(many.join("one-more")).unwrap();
    fs::remove_file(many.join("f0")).unwrap();
    fs::create_dir(many.join("d1")).unwrap();
    assert!(list(&many, "", 1, &mut 0, &mut Vec::new()).is_ok());
    fs::create_dir(many.join("d2")).unwrap();
    assert!(list(&many, "", 1, &mut 0, &mut Vec::new()).is_err());

    let deep = root.join("deep");
    let level8: PathBuf = (2..=MAX_DEPTH).map(|i| format!("d{i}")).collect();
    fs::create_dir_all(deep.join(&level8)).unwrap();
    fs::write(deep.join(&level8).join("f"), "").unwrap();
    let mut out = Vec::new();
    assert!(list(&deep, "", 1, &mut 0, &mut out).is_ok());
    assert_eq!(out, ["d2/d3/d4/d5/d6/d7/d8/f"]);
    fs::create_dir(deep.join(&level8).join("d9")).unwrap();
    let err = list(&deep, "", 1, &mut 0, &mut Vec::new()).unwrap_err();
    assert!(err.contains("deeper than 8"), "{err}");
}

/// A missing or unreadable manifest or protected list stops the run after `manifest`.
#[test]
fn a_missing_manifest_stops_the_run() {
    let root = fixture("nomanifest", BASE);
    fs::remove_file(root.join(MANIFEST)).unwrap();
    let mut h = all_tools();
    let log = go(&root, Platform::Macos, &Opts::default(), &mut h);
    assert_eq!(log.names(), ["manifest"]);
    assert!(fails_with(&log, "manifest", MANIFEST));
    assert_eq!(exit_code(&log), 1);
    assert!(h.calls.is_empty());
    let root = fixture("noprotected", BASE);
    fs::remove_file(root.join(PROTECTED)).unwrap();
    let log = go(&root, Platform::Macos, &Opts::default(), &mut all_tools());
    assert!(fails_with(&log, "manifest", PROTECTED));
    let root = fixture("badmanifest", "[[entry]]\nname = \"a\"\n");
    let log = go(&root, Platform::Macos, &Opts::default(), &mut all_tools());
    assert!(fails_with(&log, "manifest", "no script"));
}

/// `--copy` replaces the target in every entry that lists it, and only there; `--test`
/// replaces the entry's script.
#[test]
fn copies_and_tests_replace_targets_and_scripts() {
    let root = fixture("copy", BASE);
    write(&root, "target/scratch/other.sh", "copy\n");
    write(&root, "target/scratch/t.sh", "#!/bin/sh\n");
    let o = opts(
        &[("ops/driver/other.sh", "target/scratch/other.sh")],
        &[("a", "target/scratch/t.sh")],
    );
    let mut h = all_tools();
    let log = go(&root, Platform::Macos, &o, &mut h);
    assert_eq!(exit_code(&log), 0, "{:?}", log.entries());
    assert_eq!(h.calls[0].0, root.join("target/scratch/t.sh"));
    assert_eq!(h.calls[0].1, [PathBuf::from("ops/driver/driver.sh")]);
    assert_eq!(h.calls[1].0, root.join(DIR).join("b/test.sh"));
    assert_eq!(
        h.calls[1].1,
        [
            PathBuf::from(".github/workflows/w.yml"),
            PathBuf::from("target/scratch/other.sh"),
        ]
    );
}

/// A bad `--copy` or `--test` stops the run before any entry runs.
#[test]
fn bad_arguments_stop_the_run() {
    let root = fixture("badargs", BASE);
    write(&root, "target/scratch/c.sh", "copy\n");
    for (o, why) in [
        (
            opts(&[("ops/driver/gone.sh", "target/scratch/c.sh")], &[]),
            "no entry lists that target",
        ),
        (
            opts(&[("ops/driver/driver.sh", "target/scratch/gone.sh")], &[]),
            "is not a file",
        ),
        (
            opts(&[("ops/driver/driver.sh", "target/scratch")], &[]),
            "is not a file",
        ),
        (opts(&[], &[("c", "target/scratch/c.sh")]), "no such entry"),
        (
            opts(&[], &[("a", "target/scratch/gone.sh")]),
            "is not a file",
        ),
    ] {
        let mut h = all_tools();
        let log = go(&root, Platform::Macos, &o, &mut h);
        assert_eq!(log.names(), ["manifest", "arguments"], "{why}");
        assert!(
            fails_with(&log, "arguments", why),
            "{why}: {:?}",
            log.entries()
        );
        assert!(h.calls.is_empty());
    }
}

// ---------------------------------------------------------------------------------------------
// The real host

/// With the real host: a copy that fails the fixture test turns the run red, the script saw
/// the copy (it appended to it), and the target's bytes are unchanged; without the copy the
/// same entry passes against the target.
#[test]
fn a_substituted_copy_is_seen_and_the_target_is_unchanged() {
    let manifest = "[[entry]]\nname = \"a\"\nscript = \"a/test.sh\"\ntargets = [\"ops/driver/driver.sh\"]\nplatforms = [\"linux\", \"macos\"]\ntools = [\"sh\"]\n";
    let root = fixture("real", manifest);
    fs::remove_dir_all(root.join(DIR).join("b")).unwrap();
    fs::remove_dir_all(root.join(DIR).join("a/fakebin")).unwrap();
    let script = root.join(DIR).join("a/test.sh");
    fs::write(
        &script,
        "#!/bin/sh\n[ -x \"$JPDF_TOOL_SH\" ] || exit 7\necho seen >> \"$1\"\ngrep -q '^good$' \"$1\"\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let target = root.join("ops/driver/driver.sh");
    fs::write(&target, "good\n").unwrap();
    write(&root, "target/scratch/copy.sh", "bad\n");
    let platform = Platform::host().unwrap();
    let mut host = System { root: root.clone() };
    let o = opts(&[("ops/driver/driver.sh", "target/scratch/copy.sh")], &[]);
    let log = drive(&root, platform, &o, &mut host, Log::default());
    assert_eq!(*step(&log, "a"), Outcome::Failed("a: exit 1".to_owned()));
    assert_eq!(fs::read(&target).unwrap(), b"good\n");
    assert_eq!(
        fs::read(root.join("target/scratch/copy.sh")).unwrap(),
        b"bad\nseen\n"
    );
    let log = drive(&root, platform, &Opts::default(), &mut host, Log::default());
    assert_eq!(exit_code(&log), 0, "{:?}", log.entries());
    assert_eq!(fs::read(&target).unwrap(), b"good\nseen\n");
}

#[test]
fn the_real_host_resolves_on_path_and_reports_exit_codes() {
    let root = scratch("host");
    let mut host = System { root: root.clone() };
    let n = |v: &[&str]| v.iter().map(|x| (*x).to_owned()).collect::<Vec<_>>();
    let sh = host.resolve(&n(&["no-such-tool-xtask", "sh"])).unwrap();
    assert!(sh.is_absolute() && sh.ends_with("sh"), "{}", sh.display());
    assert_eq!(host.resolve(&n(&["no-such-tool-xtask"])), None);
    let script = root.join("t.sh");
    fs::write(
        &script,
        "#!/bin/sh\n[ \"$X\" = /y ] || exit 9\nexit \"$1\"\n",
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let env = [("X".to_owned(), PathBuf::from("/y"))];
    assert_eq!(host.run(&script, &[PathBuf::from("0")], &env), Ok(()));
    assert_eq!(
        host.run(&script, &[PathBuf::from("3")], &env),
        Err("exit 3".to_owned())
    );
    assert_eq!(
        host.run(&script, &[PathBuf::from("0")], &[]),
        Err("exit 9".to_owned())
    );
    // A script without the executable bit can't be run.
    fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).unwrap();
    let err = host.run(&script, &[], &env).unwrap_err();
    assert!(err.starts_with("cannot run"), "{err}");
}

/// The committed manifest parses, and its checks pass on this tree for every entry (whatever
/// the host): the gate the real run applies before it runs anything.
#[test]
fn the_committed_manifest_passes_its_checks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for platform in [Platform::Linux, Platform::Macos] {
        // A host with no tools: entries for `platform` fail with "missing tool" only after
        // every check passed, and the others are checked and not run.
        let mut h = Fake::default();
        let log = go(root, platform, &Opts::default(), &mut h);
        for (name, o) in log.entries() {
            let ok = *o == Outcome::Ok
                || matches!(o, Outcome::Failed(r) if r.contains(": missing tool: "));
            assert!(ok, "{platform:?} {name}: {o:?}");
        }
        assert_eq!(log.names().len(), 3 + 8, "{:?}", log.names());
    }
}
