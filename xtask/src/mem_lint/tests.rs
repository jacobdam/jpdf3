//! Tests of `cargo xtask mem-lint` (specs/tooling/mem-lint.md, Tests).

use super::*;
use std::collections::BTreeMap;
use std::fs;

fn root() -> PathBuf {
    fs::canonicalize(Path::new(env!("CARGO_MANIFEST_DIR")).join("..")).unwrap()
}

fn strings(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}

/// A scratch directory of its own for test `tag` under the repo's ignored `target/`, emptied.
fn scratch(tag: &str) -> PathBuf {
    let d = root().join("target").join("mem-lint-tests").join(tag);
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    d
}

fn conf() -> String {
    fs::read_to_string(root().join(CONF_DIR).join("clippy.toml")).unwrap()
}

#[test]
fn clippy_args_are_the_whole_command() {
    assert_eq!(
        clippy_args(&strings("jpdf-cli jpdf-engine")),
        strings(
            "clippy --locked --keep-going --message-format=json -p jpdf-cli -p jpdf-engine \
             --lib --bins --no-deps -- -F clippy::disallowed_methods"
        )
    );
}

/// `cargo metadata` JSON with one package per `name=path` pair, paths under `/r`.
fn metadata(pairs: &str) -> String {
    let items: Vec<String> = pairs
        .split_whitespace()
        .map(|p| {
            let (name, path) = p.split_once('=').unwrap();
            format!(r#"{{"name":"{name}","manifest_path":"/r/{path}","id":"x"}}"#)
        })
        .collect();
    format!(
        r#"{{"packages":[{}],"target_directory":"/r/target"}}"#,
        items.join(",")
    )
}

#[test]
fn gated_takes_crates_and_the_cli_and_leaves_the_rest() {
    let m = metadata(
        "jpdf-engine=crates/jpdf-engine/Cargo.toml jpdf-mem=crates/jpdf-mem/Cargo.toml \
         jpdf-alloc=crates/jpdf-alloc/Cargo.toml jpdf-mem-extra=crates/jpdf-mem-extra/Cargo.toml \
         jpdf-cli=tools/jpdf-cli/Cargo.toml jpdf-bench=tools/bench/Cargo.toml \
         xtask=xtask/Cargo.toml near=crates-extra/near/Cargo.toml \
         cli-near=tools/jpdf-cli/sub/Cargo.toml aaa=crates/aaa/Cargo.toml",
    );
    assert_eq!(
        gated(&m, Path::new("/r")),
        Ok(strings("aaa jpdf-cli jpdf-engine jpdf-mem-extra"))
    );
}

#[test]
fn gated_needs_the_cli_and_well_formed_metadata() {
    let no_cli = metadata("jpdf-engine=crates/jpdf-engine/Cargo.toml");
    assert_eq!(
        gated(&no_cli, Path::new("/r")),
        Err("no package at tools/jpdf-cli/Cargo.toml".to_owned())
    );
    // The CLI under another root is not the CLI.
    let cli = metadata("jpdf-cli=tools/jpdf-cli/Cargo.toml");
    assert!(gated(&cli, Path::new("/other")).is_err());
    assert!(gated(&cli, Path::new("/r")).is_ok());
    assert!(gated("{", Path::new("/r")).is_err());
    assert!(gated(r#"{"target_directory":"/r"}"#, Path::new("/r")).is_err());
    let nameless = r#"{"packages":[{"manifest_path":"/r/tools/jpdf-cli/Cargo.toml"}]}"#;
    assert!(gated(nameless, Path::new("/r")).is_err());
}

/// On the real workspace: every directory under `crates/` but the exempt two, by its directory
/// name (so a package named unlike its directory shows here), and `jpdf-cli`.
#[test]
fn gated_on_this_workspace() {
    let repo = root();
    let out = Command::new(cargo())
        .current_dir(&repo)
        .args(["metadata", "--format-version", "1", "--no-deps", "--locked"])
        .output()
        .unwrap();
    assert!(out.status.success());
    let got = gated(&String::from_utf8(out.stdout).unwrap(), &repo).unwrap();
    let mut want: Vec<String> = fs::read_dir(repo.join("crates"))
        .unwrap()
        .map(|e| e.unwrap())
        .filter(|e| e.path().join("Cargo.toml").is_file())
        .map(|e| e.file_name().into_string().unwrap())
        .filter(|n| !EXEMPT.contains(&n.as_str()))
        .collect();
    want.push("jpdf-cli".to_owned());
    want.sort();
    assert_eq!(got, want);
    for n in ["jpdf-engine", "jpdf-cos", "jpdf-traits", "jpdf-backends"] {
        assert!(got.contains(&n.to_owned()), "{n}");
    }
}

#[test]
fn listed_reads_the_array_only() {
    let c = "# \"not this\"\nother = [\n  \"no\",\n]\ndisallowed-methods = [\n  # comment\n  \
             \"a::b\",\n  \"c::d\", # trailing\n]\nafter = [\"no\"]\n";
    assert_eq!(listed(c), strings("a::b c::d"));
    assert_eq!(listed("disallowed-methods = [\n]\n"), Vec::<String>::new());
    assert_eq!(listed(""), Vec::<String>::new());
}

#[test]
fn the_configuration_lists_each_path_once() {
    let l = listed(&conf());
    let mut d = l.clone();
    d.sort();
    d.dedup();
    assert_eq!(d.len(), l.len(), "a duplicate entry");
    // ADR 0017 §3's named families, one entry each (the fixture test checks all of them).
    for m in [
        "std::vec::Vec::with_capacity",
        "std::vec::from_elem",
        "std::vec::Vec::push",
        "std::collections::VecDeque::push_back",
        "std::string::String::push_str",
        "std::collections::HashMap::insert",
        "std::collections::BTreeMap::insert",
        "slice::to_vec",
        "slice::join",
        "str::repeat",
        "std::iter::Iterator::collect",
        "std::boxed::Box::new",
        "std::sync::Arc::new",
        "std::rc::Rc::new",
        "std::fmt::format",
        "std::string::ToString::to_string",
        "std::io::Read::read_to_end",
        "std::io::Read::read_to_string",
    ] {
        assert!(l.contains(&m.to_owned()), "{m}");
    }
}

const FINDING: &str = r#"{"reason":"compiler-message","package_id":"path+file:///w/crates/jpdf-backends#0.0.0","target":{"kind":["lib"],"name":"jpdf_backends"},"message":{"rendered":"error: use of a disallowed method `slice::to_vec`\n","message":"use of a disallowed method `slice::to_vec`","code":{"code":"clippy::disallowed_methods","explanation":null},"level":"error","children":[]}}"#;
const FORBID: &str = r#"{"reason":"compiler-message","package_id":"path+file:///w/p#q@0.1.0","target":{"kind":["bin"],"name":"q"},"message":{"rendered":"error[E0453]: allow(clippy::disallowed_methods) incompatible with previous forbid\n","message":"allow(clippy::disallowed_methods) incompatible with previous forbid","code":{"code":"E0453","explanation":"..."},"level":"error","children":[]}}"#;
const WARNING: &str = r#"{"reason":"compiler-message","package_id":"x","target":{"kind":["lib"]},"message":{"rendered":"warning: unused\n","message":"unused","code":{"code":"dead_code"},"level":"warning","children":[]}}"#;
const NOTE: &str = r#"{"reason":"compiler-message","package_id":"x","target":{"kind":["lib"]},"message":{"rendered":"","message":"aborting due to 1 previous error","code":null,"level":"error","children":[]}}"#;
const ARTIFACT: &str =
    r#"{"reason":"compiler-artifact","package_id":"x","target":{"kind":["lib"]}}"#;
const FINISHED: &str = r#"{"reason":"build-finished","success":false}"#;

#[test]
fn parse_messages_sorts_findings_errors_and_the_rest() {
    let out = [
        FINDING, FORBID, WARNING, NOTE, ARTIFACT, "", "garbage", FINISHED,
    ]
    .join("\n");
    let r = parse_messages(&out);
    assert_eq!(
        r.findings,
        vec![Finding {
            package: "jpdf-backends".to_owned(),
            kind: "lib".to_owned(),
            method: "slice::to_vec".to_owned(),
            rendered: "error: use of a disallowed method `slice::to_vec`\n".to_owned(),
        }]
    );
    assert_eq!(
        r.errors,
        vec![
            "error[E0453]: allow(clippy::disallowed_methods) incompatible with previous forbid\n"
                .to_owned(),
            "aborting due to 1 previous error".to_owned(),
            "not cargo JSON: garbage".to_owned(),
        ]
    );
    assert_eq!(
        parse_messages(&[WARNING, ARTIFACT, FINISHED].join("\n")),
        Report::default()
    );
}

#[test]
fn package_names_from_each_id_form() {
    assert_eq!(
        package_name("path+file:///w/crates/jpdf-cos#0.0.0"),
        "jpdf-cos"
    );
    assert_eq!(
        package_name("path+file:///w/fixture/lib#mem-lint-fixture-lib@0.0.0"),
        "mem-lint-fixture-lib"
    );
    assert_eq!(
        package_name("jpdf-cos 0.0.0 (path+file:///w/crates/jpdf-cos)"),
        "jpdf-cos"
    );
}

#[test]
fn outcomes() {
    let finding = parse_messages(FINDING);
    let error = parse_messages(FORBID);
    assert_eq!(outcome(true, &Report::default()), Outcome::Ok);
    assert_eq!(
        outcome(false, &Report::default()),
        Outcome::Failed("mem-lint: cargo clippy failed (0 error(s))".to_owned())
    );
    assert_eq!(
        outcome(false, &error),
        Outcome::Failed("mem-lint: cargo clippy failed (1 error(s))".to_owned())
    );
    // Not seen from cargo, but neither is let through.
    assert!(matches!(outcome(true, &error), Outcome::Failed(_)));
    assert!(matches!(outcome(true, &finding), Outcome::Failed(_)));
    assert_eq!(
        outcome(false, &finding),
        Outcome::Failed(
            "mem-lint: 1 disallowed call(s); allocate through jpdf-mem (ADR 0017 §2)".to_owned()
        )
    );
}

#[test]
fn the_configuration_must_be_there_and_list_something() {
    assert!(conf_dir(&root()).is_ok());
    let d = scratch("conf");
    assert!(conf_dir(&d).unwrap_err().starts_with("xtask/mem-lint:"));
    fs::create_dir_all(d.join(CONF_DIR).join("clippy.toml")).unwrap();
    assert_eq!(
        conf_dir(&d),
        Err("xtask/mem-lint/clippy.toml: not a regular file".to_owned())
    );
    fs::remove_dir(d.join(CONF_DIR).join("clippy.toml")).unwrap();
    assert_eq!(
        conf_dir(&d),
        Err("xtask/mem-lint/clippy.toml: missing".to_owned())
    );
    fs::write(
        d.join(CONF_DIR).join("clippy.toml"),
        b"disallowed-methods = [\n  \"std::vec::Vec::push\",\n]\n# \xff\n",
    )
    .unwrap();
    assert_eq!(
        conf_dir(&d),
        Err("xtask/mem-lint/clippy.toml: not UTF-8".to_owned())
    );
    fs::write(
        d.join(CONF_DIR).join("clippy.toml"),
        "disallowed-methods = []\n",
    )
    .unwrap();
    assert_eq!(
        conf_dir(&d),
        Err("xtask/mem-lint/clippy.toml: no disallowed-methods entry".to_owned())
    );
    fs::write(
        d.join(CONF_DIR).join("clippy.toml"),
        "disallowed-methods = [\n  \"std::vec::Vec::push\",\n]\n",
    )
    .unwrap();
    assert!(conf_dir(&d).is_ok());
}

/// Runs the gate's command on a workspace at `dir` with the real configuration, building
/// under `target`.
fn lint(dir: &Path, target: &Path, packages: &str) -> (bool, Report) {
    let mut c = clippy_command(dir, &conf_dir(&root()).unwrap(), &strings(packages));
    c.env("CARGO_TARGET_DIR", target);
    run_clippy(c).unwrap()
}

/// The fixture (xtask/tests/fixtures/mem-lint): each configured path is rejected exactly once
/// in the library and once in the binary, and nothing else is (the `allowed` calls pass).
#[test]
fn the_fixture_rejects_every_listed_method_in_lib_and_bin() {
    let fixture = root().join("xtask/tests/fixtures/mem-lint");
    let (success, r) = lint(
        &fixture,
        &scratch("fixture"),
        "mem-lint-fixture-lib mem-lint-fixture-bin",
    );
    assert!(!success);
    assert_eq!(r.errors, Vec::<String>::new());
    let mut by_target: BTreeMap<(String, String), Vec<String>> = BTreeMap::new();
    for f in &r.findings {
        by_target
            .entry((f.package.clone(), f.kind.clone()))
            .or_default()
            .push(f.method.clone());
    }
    let mut want = listed(&conf());
    want.sort();
    assert!(want.len() >= 50, "{}", want.len());
    let keys: Vec<_> = by_target.keys().cloned().collect();
    assert_eq!(
        keys,
        vec![
            ("mem-lint-fixture-bin".to_owned(), "bin".to_owned()),
            ("mem-lint-fixture-lib".to_owned(), "lib".to_owned()),
        ]
    );
    for (k, mut got) in by_target {
        got.sort();
        assert_eq!(got, want, "{k:?}");
    }
}

/// Writes a one-package workspace at `dir` whose library is `lib`.
fn package(dir: &Path, lib: &str) {
    fs::create_dir_all(dir.join("src")).unwrap();
    fs::write(
        dir.join("Cargo.toml"),
        "[package]\nname = \"p\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n[workspace]\n",
    )
    .unwrap();
    fs::write(
        dir.join("Cargo.lock"),
        "version = 4\n\n[[package]]\nname = \"p\"\nversion = \"0.0.0\"\n",
    )
    .unwrap();
    fs::write(dir.join("src/lib.rs"), lib).unwrap();
}

/// An `allow` or `expect` of the lint is a compile error under `-F`, so the gate fails; the
/// same code without the call passes (the nearest miss).
#[test]
fn an_allow_fails_and_clean_code_passes() {
    for attr in [
        "#[allow(clippy::disallowed_methods)]",
        "#[expect(clippy::disallowed_methods)]",
    ] {
        let d = scratch(if attr.contains("allow") {
            "allow"
        } else {
            "expect"
        });
        package(
            &d.join("w"),
            &format!("{attr}\npub fn f() -> Vec<u8> {{ Vec::with_capacity(1) }}\n"),
        );
        let (success, r) = lint(&d.join("w"), &d.join("t"), "p");
        assert!(!success, "{attr}");
        assert_eq!(r.findings, Vec::new(), "{attr}");
        assert!(
            r.errors.iter().any(|e| e.contains("E0453")),
            "{attr}: {:?}",
            r.errors
        );
        assert!(matches!(outcome(success, &r), Outcome::Failed(_)));
    }
    let d = scratch("clean");
    package(&d.join("w"), "pub fn f() -> Vec<u8> { Vec::new() }\n");
    let (success, r) = lint(&d.join("w"), &d.join("t"), "p");
    assert_eq!((success, &r), (true, &Report::default()));
    assert_eq!(outcome(success, &r), Outcome::Ok);
}
