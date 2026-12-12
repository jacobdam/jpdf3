//! Tests of `cargo xtask protected-tests` (specs/tooling/protected-tests.md, Tests).

use super::*;
use crate::steps::{Log, Outcome, exit_code};
use Platform::{Linux, Macos};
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

fn mode(p: &Path, m: u32) {
    fs::set_permissions(p, fs::Permissions::from_mode(m)).unwrap();
}

/// Space-split words as owned strings.
fn words(s: &str) -> Vec<String> {
    s.split_whitespace().map(str::to_owned).collect()
}

fn paths(s: &str) -> Vec<PathBuf> {
    s.split_whitespace().map(PathBuf::from).collect()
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

/// A repo root with the protected list, the targets (and near-miss files), the two scripts,
/// a helper file and `manifest`.
fn fixture(tag: &str, manifest: &str) -> PathBuf {
    let root = scratch(tag);
    write(
        &root,
        PROTECTED,
        "# protected\nops/driver/\n.github/\ndeny.toml\n",
    );
    let targets = "ops/driver/driver.sh ops/driver/other.sh .github/workflows/w.yml deny.toml \
                   ops/proposals/x/driver.sh ops/driverx.sh";
    for t in targets.split_whitespace() {
        write(&root, t, "target\n");
    }
    for f in ["a/test.sh", "b/test.sh", "a/fakebin/gh"] {
        write(&root.join(DIR), f, "#!/bin/sh\n");
    }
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
        let found = names.iter().find(|n| self.tools.contains(&n.as_str()))?;
        Some(Path::new("/bin").join(found))
    }

    fn run(&mut self, s: &Path, a: &[PathBuf], e: &[(String, PathBuf)]) -> Result<(), String> {
        self.calls.push((s.to_path_buf(), a.to_vec(), e.to_vec()));
        match self.fail.iter().any(|f| s.ends_with(f)) {
            true => Err("exit 1".to_owned()),
            false => Ok(()),
        }
    }
}

fn tools(t: &[&'static str]) -> Fake {
    Fake {
        tools: t.to_vec(),
        ..Fake::default()
    }
}

fn all_tools() -> Fake {
    tools(&["bash", "python3.14", "python3.12"])
}

fn go(root: &Path, platform: Platform, opts: &Opts, host: &mut Fake) -> Log {
    drive(root, platform, opts, host, Log::default())
}

/// A run on `platform` with every tool present and no `--copy` or `--test`.
fn run_all(root: &Path, platform: Platform) -> Log {
    go(root, platform, &Opts::default(), &mut all_tools())
}

/// The outcome of step `name`.
fn step<'a>(log: &'a Log, name: &str) -> &'a Outcome {
    let found = log.entries().iter().find(|(n, _)| n == name);
    &found
        .unwrap_or_else(|| panic!("no step {name}: {:?}", log.names()))
        .1
}

/// Step `name` failed with a reason containing `why`.
fn fails_with(log: &Log, name: &str, why: &str) -> bool {
    matches!(step(log, name), Outcome::Failed(r) if r.contains(why))
}

fn passed(log: &Log, name: &str) -> bool {
    *step(log, name) == Outcome::Ok
}

/// The rows of a case table: one case per line, fields split at `~` and trimmed, `\n` read
/// as a newline.
fn rows(table: &str) -> Vec<Vec<String>> {
    let row = |l: &str| {
        l.split('~')
            .map(|f| f.trim().replace("\\n", "\n"))
            .collect()
    };
    table
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(row)
        .collect()
}

fn opts(copies: &[(&str, &str)], tests: &[(&str, &str)]) -> Opts {
    let pairs = |l: &[(&str, &str)]| l.iter().map(|(k, p)| ((*k).to_owned(), p.into())).collect();
    Opts {
        copies: pairs(copies),
        tests: pairs(tests),
    }
}

// ---------------------------------------------------------------------------------------------
// The manifest

#[test]
fn the_base_manifest_parses_to_its_entries() {
    let tool = |key: &str, names: &str| Tool {
        key: key.to_owned(),
        names: words(names),
    };
    let entry = |line, name: &str, targets, platforms, tools, helpers| Entry {
        line,
        name: name.to_owned(),
        script: format!("{name}/test.sh"),
        targets: words(targets),
        platforms,
        tools,
        helpers: words(helpers),
    };
    let a_tools = vec![tool("bash", "bash"), tool("py", "python3.14 python3.12")];
    let a = entry(
        3,
        "a",
        "ops/driver/driver.sh",
        vec![Macos],
        a_tools,
        "a/fakebin",
    );
    let b_targets = ".github/workflows/w.yml ops/driver/other.sh";
    let b = entry(11, "b", b_targets, vec![Linux, Macos], vec![], "");
    assert_eq!(parse_manifest(BASE).unwrap(), [a, b]);
}

/// Each malformed manifest, as `BASE text ~ replacement ~ error text`; every other key stays
/// valid, so the error is the one under test.
const MALFORMED: &str = r#"
name = "a"\n ~  ~ no name
script = "a/test.sh"\n ~  ~ no script
targets = ["ops/driver/driver.sh"]\n ~  ~ no targets
platforms = ["macos"]\n ~  ~ no platforms
tools = []\n ~  ~ no tools
name = "a"\n ~ name = "a"\nname = "c"\n ~ name repeated
tools = []\n ~ tools = []\ntools = []\n ~ tools repeated
tools = []\n ~ colour = "red"\n ~ unknown key
tools = []\n ~ tools\n ~ expected [[entry]]
# a comment\n ~ name = "x"\n ~ before the first [[entry]]
tools = []\n ~ tools = [\n ~ tools array not closed
tools = []\n ~ tools = [bash]\n ~ expected ["string"
name = "b" ~ name = "a" ~ name "a" repeated
name = "a" ~ name = "A" ~ is not [a-z]
name = "a" ~ name = "-a" ~ is not [a-z]
name = "a" ~ name = 'a' ~ expected one "string"
"a/test.sh" ~ "../a/test.sh" ~ not a clean relative path
"a/test.sh" ~ "/a/test.sh" ~ not a clean relative path
"a/test.sh" ~ "a//test.sh" ~ not a clean relative path
"a/test.sh" ~ "./a/test.sh" ~ not a clean relative path
"a/test.sh" ~ "a/test.sh/" ~ not a clean relative path
"a/fakebin" ~ "a/fake bin" ~ not a clean relative path
"ops/driver/driver.sh"] ~ ] ~ targets is empty
"ops/driver/driver.sh"] ~ "ops/driver/driver.sh", "ops/driver/driver.sh"] ~ a path listed twice
"a/fakebin"] ~ "a/fakebin", "a/fakebin"] ~ a path listed twice
["macos"] ~ ["windows"] ~ is not linux or macos
["macos"] ~ ["macOS"] ~ is not linux or macos
["macos"] ~ [] ~ platforms is empty
["macos"] ~ ["macos", "macos"] ~ lists one twice
"bash", "py ~ "Bash", "py ~ tool "Bash"
"bash", "py ~ "/bin/bash", "py ~ tool "/bin/bash"
"bash", "py ~ "py=", "py ~ tool "py="
"bash", "py ~ "py=a||b", "py ~ tool "py=a||b"
"bash", "py ~ "py=.x", "py ~ tool "py=.x"
"bash", "py ~ "=bash", "py ~ tool "=bash"
"bash", "py ~ "py=bash", "py ~ a tool key listed twice
"#;

#[test]
fn malformed_manifests_are_rejected() {
    let cases = rows(MALFORMED);
    assert_eq!(cases.len(), 36);
    for c in &cases {
        let err = parse_manifest(&base_with(&c[0], &c[1])).expect_err(&c[2]);
        assert!(err.contains(&c[2]), "{c:?}: {err}");
    }
    for text in ["# nothing\n", ""] {
        assert!(parse_manifest(text).unwrap_err().contains("no [[entry]]"));
    }
}

/// The near misses of the cases above parse.
const NEAR_MISSES: &str = r#"
helpers = ["a/fakebin"]\n ~
name = "a" ~ name = "a-1"
"bash", "py ~ "jq", "py
"bash", "py ~ "pyx=python3.14", "py
"bash", "py ~ "tool9=g++|c_c.1-x", "py
"a/test.sh" ~ "a/.hidden/test.sh"
["macos"] ~ ["macos", "linux"]
"#;

#[test]
fn near_misses_parse() {
    for c in rows(NEAR_MISSES) {
        let to = c.get(1).map_or("", String::as_str);
        assert!(parse_manifest(&base_with(&c[0], to)).is_ok(), "{c:?}");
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

/// Bad command lines, as `arguments ~ error text`.
const BAD_ARGS: &str = "
--copy ~ needs KEY=PATH
--copy t ~ expected KEY=PATH
--copy =p ~ expected KEY=PATH
--copy t= ~ expected KEY=PATH
--copy t=a --copy t=b ~ given twice
--test a=x --test a=y ~ given twice
--entry a ~ unknown argument
protected-tests ~ unknown argument
";

#[test]
fn arguments_parse() {
    assert_eq!(parse(&[]).unwrap(), Opts::default());
    let got = parse(&words(
        "--copy ops/driver/driver.sh=x/d.sh --test a=y/t.sh --copy t=p=q",
    ));
    let want = opts(
        &[("ops/driver/driver.sh", "x/d.sh"), ("t", "p=q")],
        &[("a", "y/t.sh")],
    );
    assert_eq!(got.unwrap(), want);
    for c in rows(BAD_ARGS) {
        let err = parse(&words(&c[0])).expect_err(&c[0]);
        assert!(err.contains(&c[1]), "{c:?}: {err}");
    }
    // The same key under the two flags is not a repeat.
    assert!(parse(&words("--copy a=x --test a=y")).is_ok());
}

// ---------------------------------------------------------------------------------------------
// The run

#[test]
fn every_step_runs_in_order_and_passes() {
    let root = fixture("pass", BASE);
    let mut h = all_tools();
    let log = go(&root, Macos, &Opts::default(), &mut h);
    assert_eq!(log.names(), ["manifest", "arguments", "files", "a", "b"]);
    assert!(log.entries().iter().all(|(_, o)| *o == Outcome::Ok));
    assert_eq!(exit_code(&log), 0);
    let env = |k: &str, p: &str| (k.to_owned(), PathBuf::from(p));
    let a_env = vec![
        env("JPDF_TOOL_BASH", "/bin/bash"),
        env("JPDF_TOOL_PY", "/bin/python3.14"),
    ];
    let a = (
        root.join(DIR).join("a/test.sh"),
        paths("ops/driver/driver.sh"),
        a_env,
    );
    let b_args = paths(".github/workflows/w.yml ops/driver/other.sh");
    let b = (root.join(DIR).join("b/test.sh"), b_args, vec![]);
    assert_eq!(h.calls, [a, b]);
}

/// An entry not listed for the host passes its checks and doesn't run; its checks still run.
#[test]
fn an_entry_for_another_platform_is_checked_not_run() {
    let root = fixture("linux", BASE);
    let mut h = Fake::default();
    let log = go(&root, Linux, &Opts::default(), &mut h);
    assert_eq!(exit_code(&log), 0, "{:?}", log.entries());
    assert_eq!(h.calls.len(), 1);
    assert!(h.calls[0].0.ends_with("b/test.sh"));
    fs::remove_file(root.join("ops/driver/driver.sh")).unwrap();
    let log = go(&root, Linux, &Opts::default(), &mut Fake::default());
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
    let log = go(&root, Macos, &Opts::default(), &mut h);
    assert_eq!(log.names(), ["manifest", "arguments", "files", "a", "b"]);
    assert_eq!(*step(&log, "a"), Outcome::Failed("a: exit 1".to_owned()));
    assert!(passed(&log, "b"));
    assert_eq!((h.calls.len(), exit_code(&log)), (2, 1));
}

/// A tool none of whose names is on PATH fails the entry without running it; the first name
/// found is the one exported (the near miss: only the second name is there).
#[test]
fn a_missing_tool_fails_and_the_first_found_name_is_exported() {
    let root = fixture("tools", BASE);
    let mut h = tools(&["bash"]);
    let log = go(&root, Macos, &Opts::default(), &mut h);
    assert!(fails_with(&log, "a", "missing tool: python3.14|python3.12"));
    assert!(h.calls.iter().all(|c| !c.0.ends_with("a/test.sh")));
    assert!(passed(&log, "b"));
    let mut h = tools(&["bash", "python3.12"]);
    let log = go(&root, Macos, &Opts::default(), &mut h);
    assert!(passed(&log, "a"));
    assert_eq!(h.calls[0].2[1].1, PathBuf::from("/bin/python3.12"));
}

/// Each target, script and helper check, as `BASE text ~ replacement ~ reason`: a proposal's
/// copy (exists, no protected pattern), a prefix of `ops/driver/` without its `/`, a missing
/// target, a protected path with no platform row, a driver target listed for Linux only, a
/// missing script and a missing helper.
const ENTRY_CHECKS: &str = r#"
"ops/driver/driver.sh"] ~ "ops/proposals/x/driver.sh"] ~ matches no pattern of ops/judge/protected.txt
"ops/driver/driver.sh"] ~ "ops/driverx.sh"] ~ matches no pattern
"ops/driver/driver.sh"] ~ "ops/driver/gone.sh"] ~ is not a regular file
"ops/driver/driver.sh"] ~ "deny.toml"] ~ no platform row matches
["macos"] ~ ["linux"] ~ its targets run on macos
"a/test.sh" ~ "a/gone.sh" ~ script ops/protected-tests/a/gone.sh is not
"a/fakebin" ~ "a/fakebin/gone" ~ helper ops/protected-tests/a/fakebin/gone
"#;

/// Each check fails its entry; the other entry still passes.
#[test]
fn entry_checks_fail_their_entry() {
    for c in rows(ENTRY_CHECKS) {
        let log = run_all(&fixture("checks", &base_with(&c[0], &c[1])), Linux);
        assert!(fails_with(&log, "a", &c[2]), "{c:?}: {:?}", log.entries());
        assert!(passed(&log, "b"), "{c:?}");
        assert_eq!(exit_code(&log), 1);
    }
    // A script that is a symlink is not a regular file.
    let root = fixture(
        "symlink-script",
        &base_with("\"a/test.sh\"", "\"a/link.sh\""),
    );
    symlink(
        root.join(DIR).join("a/test.sh"),
        root.join(DIR).join("a/link.sh"),
    )
    .unwrap();
    let log = run_all(&root, Macos);
    assert!(fails_with(
        &log,
        "a",
        "script ops/protected-tests/a/link.sh is not"
    ));
    // So is a target that is a symlink to a protected file.
    let root = fixture(
        "symlink-target",
        &base_with("\"ops/driver/driver.sh\"]", "\"ops/driver/link.sh\"]"),
    );
    symlink(
        root.join("ops/driver/driver.sh"),
        root.join("ops/driver/link.sh"),
    )
    .unwrap();
    let log = run_all(&root, Macos);
    assert!(fails_with(
        &log,
        "a",
        "target ops/driver/link.sh is not a regular file"
    ));
}

/// The workflow row asks for Linux: `b` listed for macOS only fails. Patterns: exact, or
/// everything under one ending in `/`; no row nests in another, so the first match is the
/// only one.
#[test]
fn platform_rows_and_patterns() {
    let root = fixture("rows", &base_with("[\"linux\", \"macos\"]", "[\"macos\"]"));
    assert!(fails_with(
        &run_all(&root, Macos),
        "b",
        "its targets run on linux"
    ));
    assert!(is_protected("deny.toml", "deny.toml"));
    assert!(!is_protected("deny.toml.bak", "deny.toml"));
    assert!(is_protected("ops/driver/x", "ops/driver/"));
    assert!(!is_protected("ops/driverx", "ops/driver/"));
    assert_eq!(platforms_of("ops/driver/driver.sh"), Some(&[Macos][..]));
    assert_eq!(platforms_of(".github/workflows/ci.yml"), Some(&[Linux][..]));
    assert_eq!(platforms_of(".github/CODEOWNERS"), None);
    assert_eq!(platforms_of("ops/driverx.sh"), None);
    assert_eq!(
        platforms_of("ops/judge/policy.py"),
        Some(&[Linux, Macos][..])
    );
    assert_eq!(platforms_of("ops/judgex/policy.py"), None);
    assert_eq!(platforms_of(".claude/hooks/guard.py"), Some(&[Macos][..]));
    assert_eq!(platforms_of(".claude/settings.json"), None);
    assert_eq!(platforms_of(".claude/hooksx/guard.py"), None);
    for (a, _) in PLATFORM_TABLE {
        for (b, _) in PLATFORM_TABLE {
            assert!(a == b || !b.starts_with(a), "{a} nests {b}");
        }
    }
}

/// Every file under the directory needs an entry; files inside a helper directory are
/// covered, a name that only starts with the helper's is not, and a symlink is a file.
#[test]
fn unlisted_files_fail() {
    assert!(passed(&run_all(&fixture("files", BASE), Macos), "files"));
    for stray in words("a/fakebin2 stray.sh a/old-test.sh b/sub/x") {
        let root = fixture("files", BASE);
        write(&root.join(DIR), &stray, "x");
        let log = run_all(&root, Macos);
        assert!(
            fails_with(&log, "files", &stray),
            "{stray}: {:?}",
            log.entries()
        );
        assert!(passed(&log, "a"), "the entries still run");
    }
    let root = fixture("files-link", BASE);
    symlink(root.join("ops/driver"), root.join(DIR).join("b/link")).unwrap();
    assert!(fails_with(&run_all(&root, Macos), "files", "b/link"));
    // A helper that names a file covers that file.
    let root = fixture(
        "files-helper",
        &base_with("\"a/fakebin\"", "\"a/fakebin/gh\""),
    );
    let log = run_all(&root, Macos);
    assert!(passed(&log, "files") && passed(&log, "a"));
}

/// Exact boundaries of the listing: 4096 files and directories pass, 4097 fail; a file at
/// level 8 passes, a directory at level 8 (even empty) fails.
#[test]
fn listing_limits() {
    let ls = |d: &Path| {
        let mut out = Vec::new();
        list(d, "", 1, &mut 0, &mut out).map(|()| out)
    };
    let many = scratch("limits").join("many");
    fs::create_dir_all(&many).unwrap();
    for i in 0..MAX_LISTED {
        fs::write(many.join(format!("f{i}")), "").unwrap();
    }
    assert_eq!(ls(&many).unwrap().len(), MAX_LISTED);
    fs::write(many.join("one-more"), "").unwrap();
    assert!(ls(&many).unwrap_err().contains("more than 4096"));
    // Directories count too: 4095 files and one empty directory pass, a second fails.
    fs::remove_file(many.join("one-more")).unwrap();
    fs::remove_file(many.join("f0")).unwrap();
    fs::create_dir(many.join("d1")).unwrap();
    assert!(ls(&many).is_ok());
    fs::create_dir(many.join("d2")).unwrap();
    assert!(ls(&many).is_err());

    let deep = scratch("limits").join("deep");
    let level8: PathBuf = (2..=MAX_DEPTH).map(|i| format!("d{i}")).collect();
    fs::create_dir_all(deep.join(&level8)).unwrap();
    fs::write(deep.join(&level8).join("f"), "").unwrap();
    assert_eq!(ls(&deep).unwrap(), ["d2/d3/d4/d5/d6/d7/d8/f"]);
    // `d9` is a directory at level 8: its contents would be level 9.
    fs::create_dir(deep.join(&level8).join("d9")).unwrap();
    assert!(ls(&deep).unwrap_err().contains("deeper than 8"));
}

/// A missing manifest or protected list, or a malformed manifest, stops the run after
/// `manifest`.
#[test]
fn a_missing_manifest_stops_the_run() {
    for (gone, why) in [
        (MANIFEST, MANIFEST),
        (PROTECTED, PROTECTED),
        ("", "no script"),
    ] {
        let root = fixture("nomanifest", BASE);
        match gone {
            "" => write(&root, MANIFEST, "[[entry]]\nname = \"a\"\n"),
            _ => fs::remove_file(root.join(gone)).unwrap(),
        }
        let mut h = all_tools();
        let log = go(&root, Macos, &Opts::default(), &mut h);
        assert_eq!(log.names(), ["manifest"]);
        assert!(fails_with(&log, "manifest", why), "{why}");
        assert_eq!((exit_code(&log), h.calls.len()), (1, 0));
    }
}

/// `--copy` replaces the target in every entry that lists it, and only there; `--test`
/// replaces the entry's script.
#[test]
fn copies_and_tests_replace_targets_and_scripts() {
    let root = fixture("copy", BASE);
    write(&root, "target/scratch/other.sh", "copy\n");
    write(&root, "target/scratch/t.sh", "#!/bin/sh\n");
    let copies = [("ops/driver/other.sh", "target/scratch/other.sh")];
    let o = opts(&copies, &[("a", "target/scratch/t.sh")]);
    let mut h = all_tools();
    let log = go(&root, Macos, &o, &mut h);
    assert_eq!(exit_code(&log), 0, "{:?}", log.entries());
    assert_eq!(h.calls[0].0, root.join("target/scratch/t.sh"));
    assert_eq!(h.calls[0].1, paths("ops/driver/driver.sh"));
    assert_eq!(h.calls[1].0, root.join(DIR).join("b/test.sh"));
    assert_eq!(
        h.calls[1].1,
        paths(".github/workflows/w.yml target/scratch/other.sh")
    );
    // A target both entries list is replaced in both calls.
    let both = base_with("\"ops/driver/other.sh\",", "\"ops/driver/driver.sh\",");
    let root = fixture("copy-both", &both);
    write(&root, "target/scratch/d.sh", "copy\n");
    let mut h = all_tools();
    let o = opts(&[("ops/driver/driver.sh", "target/scratch/d.sh")], &[]);
    assert_eq!(exit_code(&go(&root, Macos, &o, &mut h)), 0);
    assert_eq!(h.calls[0].1, paths("target/scratch/d.sh"));
    assert_eq!(
        h.calls[1].1,
        paths(".github/workflows/w.yml target/scratch/d.sh")
    );
}

/// Bad `--copy` and `--test` values, as `flag key path ~ error text`.
const BAD_SUBSTITUTIONS: &str = "
copy ops/driver/gone.sh target/scratch/c.sh ~ no entry lists that target
copy ops/driver/driver.sh target/scratch/gone.sh ~ is not a file
copy ops/driver/driver.sh target/scratch ~ is not a file
test c target/scratch/c.sh ~ no such entry
test a target/scratch/gone.sh ~ is not a file
";

/// A bad `--copy` or `--test` stops the run before any entry runs.
#[test]
fn bad_arguments_stop_the_run() {
    let root = fixture("badargs", BASE);
    write(&root, "target/scratch/c.sh", "copy\n");
    for c in rows(BAD_SUBSTITUTIONS) {
        let w = words(&c[0]);
        let pair = [(w[1].as_str(), w[2].as_str())];
        let o = if w[0] == "copy" {
            opts(&pair, &[])
        } else {
            opts(&[], &pair)
        };
        let mut h = all_tools();
        let log = go(&root, Macos, &o, &mut h);
        assert_eq!(log.names(), ["manifest", "arguments"], "{c:?}");
        assert!(
            fails_with(&log, "arguments", &c[1]),
            "{c:?}: {:?}",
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
    let manifest = "[[entry]]\nname = \"a\"\nscript = \"a/test.sh\"\n\
                    targets = [\"ops/driver/driver.sh\"]\nplatforms = [\"linux\", \"macos\"]\n\
                    tools = [\"sh\"]\n";
    let root = fixture("real", manifest);
    fs::remove_dir_all(root.join(DIR).join("b")).unwrap();
    fs::remove_dir_all(root.join(DIR).join("a/fakebin")).unwrap();
    let script = root.join(DIR).join("a/test.sh");
    let body = "#!/bin/sh\n[ -x \"$JPDF_TOOL_SH\" ] || exit 7\necho seen >> \"$1\"\n\
                grep -q '^good$' \"$1\"\n";
    fs::write(&script, body).unwrap();
    mode(&script, 0o755);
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
    let sh = host.resolve(&words("no-such-tool-xtask sh")).unwrap();
    assert!(sh.is_absolute() && sh.ends_with("sh"), "{}", sh.display());
    assert_eq!(host.resolve(&words("no-such-tool-xtask")), None);
    let script = root.join("t.sh");
    fs::write(
        &script,
        "#!/bin/sh\n[ \"$X\" = /y ] || exit 9\nexit \"$1\"\n",
    )
    .unwrap();
    mode(&script, 0o755);
    let env = [("X".to_owned(), PathBuf::from("/y"))];
    assert_eq!(host.run(&script, &paths("0"), &env), Ok(()));
    assert_eq!(
        host.run(&script, &paths("3"), &env),
        Err("exit 3".to_owned())
    );
    assert_eq!(
        host.run(&script, &paths("0"), &[]),
        Err("exit 9".to_owned())
    );
    // A script without the executable bit can't be run.
    mode(&script, 0o644);
    let err = host.run(&script, &[], &env).unwrap_err();
    assert!(err.starts_with("cannot run"), "{err}");
}

/// The committed manifest has its twenty-one entries, and their checks pass on this tree on both
/// platforms: with no tools, an entry listed for the platform fails with "missing tool" only
/// after every check passed, and the others are checked and not run.
#[test]
fn the_committed_manifest_passes_its_checks() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    for platform in [Linux, Macos] {
        let log = go(root, platform, &Opts::default(), &mut Fake::default());
        for (name, o) in log.entries() {
            let ok = *o == Outcome::Ok
                || matches!(o, Outcome::Failed(r) if r.contains(": missing tool: "));
            assert!(ok, "{platform:?} {name}: {o:?}");
        }
        assert_eq!(log.names().len(), 3 + 21, "{:?}", log.names());
    }
}
