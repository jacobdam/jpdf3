//! specs/tooling/arlington.md item 10, third check (#225): what the compiler reads for the
//! shipped packages, not what their text says. `cargo check` writes a dep-info file per unit
//! listing every source file rustc read (modules, `#[path]` modules, `include_str!`,
//! `include_bytes!`, however the path was built); each must lie inside that unit's own package
//! directory, so no shipped compilation reads `tools/arlington/data` (or any other package's
//! files) by a path the word scan in `model.rs` misses.

use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use jpdf_testgen::json::{self, Value};

/// Largest dep-info file read; the real ones are a few KiB.
const MAX_DEPINFO_BYTES: u64 = 16 * 1024 * 1024;

/// The repository root (two levels above this crate).
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// What [`shipped_reads`] saw: per unit, `<package id> <target kinds>` and the canonical
/// input paths of its dep-info, and the findings.
#[derive(Debug, Default)]
struct Reads {
    units: Vec<(String, BTreeSet<PathBuf>)>,
    findings: Vec<String>,
}

/// Runs `cargo check --all-features --message-format=json` on `packages` of the workspace at
/// `ws` (into `target_dir`) and checks every compiled unit's dep-info:
/// - every input, resolved against `ws` (rustc's working directory) and canonicalized (so a
///   symlink is followed to where it points), lies inside the unit's own package directory,
///   compared by path components; an input that doesn't resolve is a finding;
/// - a build script or a proc-macro anywhere in the graph is a finding: what they read when
///   they run is not in any dep-info;
/// - a unit whose dep-info is missing, unreadable, over [`MAX_DEPINFO_BYTES`] or not in the
///   plain `target: inputs` form (a `\` escape, a line without `:`) is a finding.
///
/// `Err` when cargo fails or prints output of a shape this doesn't know.
fn shipped_reads(
    ws: &Path,
    packages: &[String],
    target_dir: &Path,
    locked: bool,
) -> Result<Reads, String> {
    let mut cmd = Command::new(env!("CARGO"));
    cmd.args([
        "check",
        "--offline",
        "--all-features",
        "--message-format=json",
    ]);
    if locked {
        cmd.arg("--locked");
    }
    cmd.arg("--target-dir").arg(target_dir);
    for p in packages {
        cmd.args(["-p", p]);
    }
    let out = cmd
        .current_dir(ws)
        .output()
        .map_err(|e| format!("running cargo check: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "cargo check failed ({}): {}",
            out.status,
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let text = String::from_utf8(out.stdout).map_err(|e| format!("cargo check output: {e}"))?;
    let ws = ws
        .canonicalize()
        .map_err(|e| format!("{}: {e}", ws.display()))?;
    let shape = |what: &str| format!("unexpected cargo message shape: {what}");
    let mut reads = Reads::default();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let msg = json::parse(line).map_err(|e| format!("cargo message: {e}"))?;
        let reason = msg
            .get("reason")
            .and_then(Value::as_str)
            .ok_or_else(|| shape("no reason"))?;
        let id = msg.get("package_id").and_then(Value::as_str).unwrap_or("");
        if reason == "build-script-executed" {
            reads.findings.push(format!(
                "{id}: runs a build script, whose reads dep-info doesn't list"
            ));
            continue;
        }
        if reason != "compiler-artifact" {
            continue;
        }
        let manifest = msg
            .get("manifest_path")
            .and_then(Value::as_str)
            .ok_or_else(|| shape("artifact without a manifest_path"))?;
        let kinds = msg
            .get("target")
            .and_then(|t| t.get("kind"))
            .and_then(Value::as_array)
            .ok_or_else(|| shape("artifact without a target kind array"))?
            .iter()
            .map(|k| k.as_str().ok_or_else(|| shape("non-string target kind")))
            .collect::<Result<Vec<_>, _>>()?;
        let unit = format!("{id} {}", kinds.join(","));
        if kinds
            .iter()
            .any(|k| *k == "custom-build" || *k == "proc-macro")
        {
            reads.findings.push(format!(
                "{unit}: a build script or proc-macro, whose reads dep-info doesn't list"
            ));
        }
        let first = msg
            .get("filenames")
            .and_then(Value::as_array)
            .and_then(|f| f.first())
            .and_then(Value::as_str)
            .ok_or_else(|| shape("artifact without filenames"))?;
        let mut inputs = BTreeSet::new();
        let pkg_dir = Path::new(manifest).parent().map(Path::canonicalize);
        match (pkg_dir, depinfo_inputs(Path::new(first))) {
            (Some(Ok(dir)), Ok(raw)) => {
                for input in raw {
                    match ws.join(&input).canonicalize() {
                        Ok(p) if p.starts_with(&dir) => {
                            inputs.insert(p);
                        }
                        Ok(p) => reads.findings.push(format!(
                            "{unit}: reads {} outside its package {}",
                            p.display(),
                            dir.display()
                        )),
                        Err(e) => reads.findings.push(format!("{unit}: input {input}: {e}")),
                    }
                }
            }
            (dir, raw) => reads
                .findings
                .push(format!("{unit}: package dir {dir:?}, dep-info {raw:?}")),
        }
        reads.units.push((unit, inputs));
    }
    Ok(reads)
}

/// The dep-info file rustc wrote next to `artifact`: the artifact's name without its extension
/// and, for a library (`.rmeta`, `.rlib`, `.so`, `.dylib`, `.a`), without one `lib` prefix,
/// plus `.d`. Returns every input named in it, once, (the right side of each `target: inputs` rule;
/// `#` comment lines such as `# env-dep:` skipped).
fn depinfo_inputs(artifact: &Path) -> Result<BTreeSet<String>, String> {
    let name = artifact
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("{}: no UTF-8 file name", artifact.display()))?;
    let stem = match name.rsplit_once('.') {
        Some((s, "rmeta" | "rlib" | "so" | "dylib" | "a")) => s.strip_prefix("lib").unwrap_or(s),
        Some((s, _)) => s,
        None => name,
    };
    let d = artifact.with_file_name(format!("{stem}.d"));
    let mut bytes = Vec::new();
    std::fs::File::open(&d)
        .and_then(|f| f.take(MAX_DEPINFO_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("{}: {e}", d.display()))?;
    if u64::try_from(bytes.len()).map_or(true, |n| n > MAX_DEPINFO_BYTES) {
        return Err(format!("{}: over {MAX_DEPINFO_BYTES} bytes", d.display()));
    }
    let text = String::from_utf8(bytes).map_err(|e| format!("{}: {e}", d.display()))?;
    parse_depinfo(&text).map_err(|e| format!("{}: {e}", d.display()))
}

/// The inputs of a dep-info text. Fails closed on what it doesn't read: a `\` (rustc's escape
/// for spaces in paths) and a non-comment line without a `:` that ends the target (`: ` or a
/// line ending in `:`).
fn parse_depinfo(text: &str) -> Result<BTreeSet<String>, String> {
    let mut inputs = BTreeSet::new();
    for (line, n) in text.lines().zip(1u64..) {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if line.contains('\\') {
            return Err(format!("line {n}: an escaped path"));
        }
        let rest = match line.split_once(": ") {
            Some((_, rest)) => rest,
            None if line.ends_with(':') => "",
            None => return Err(format!("line {n}: no `target:`")),
        };
        inputs.extend(rest.split_whitespace().map(str::to_owned));
    }
    Ok(inputs)
}

#[cfg(test)]
/// The workspace packages under `crates/` and `bindings/`, from `cargo metadata --no-deps`.
fn shipped_packages(root: &Path) -> Vec<(String, PathBuf)> {
    let out = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--offline",
        ])
        .args(["--locked"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let meta = json::parse(&String::from_utf8(out.stdout).unwrap()).unwrap();
    let shipped = [root.join("crates"), root.join("bindings")];
    let mut found = Vec::new();
    for p in meta.get("packages").and_then(Value::as_array).unwrap() {
        let name = p.get("name").and_then(Value::as_str).unwrap();
        let manifest = p.get("manifest_path").and_then(Value::as_str).unwrap();
        let dir = Path::new(manifest)
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap();
        if shipped.iter().any(|s| dir.starts_with(s)) {
            found.push((name.to_owned(), dir));
        }
    }
    found
}

#[test]
fn shipped_compilations_read_only_their_own_package() {
    let root = repo_root().canonicalize().unwrap();
    let pkgs = shipped_packages(&root);
    // Positive control: every directory under crates/ with a manifest is a shipped package.
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root.join("crates"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|d| d.join("Cargo.toml").is_file())
        .collect();
    dirs.sort();
    let mut seen: Vec<PathBuf> = pkgs.iter().map(|(_, d)| d.clone()).collect();
    seen.sort();
    assert_eq!(seen, dirs);
    let names: Vec<String> = pkgs.iter().map(|(n, _)| n.clone()).collect();
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shipped-reads");
    let reads = shipped_reads(&root, &names, &target, true).unwrap();
    assert!(reads.findings.is_empty(), "{:#?}", reads.findings);
    // Every shipped package's lib unit read its own lib.rs, so the dep-info was really read.
    for (name, dir) in &pkgs {
        let lib = dir.join("src/lib.rs");
        assert!(
            reads
                .units
                .iter()
                .any(|(u, inputs)| u.ends_with(" lib") && inputs.contains(&lib)),
            "{name}: no lib unit read {}",
            lib.display()
        );
    }
}

#[cfg(test)]
/// A one-package workspace `ws` (package `shipped`) whose `src/lib.rs` is `lib`, plus
/// `outside.txt` and `outside.rs` at the workspace root and `shipped/data/own.txt`.
fn fixture(ws: &Path, lib: &str) {
    let _ = std::fs::remove_dir_all(ws);
    std::fs::create_dir_all(ws.join("shipped/src")).unwrap();
    std::fs::create_dir_all(ws.join("shipped/data")).unwrap();
    std::fs::write(
        ws.join("Cargo.toml"),
        "[workspace]\nmembers = [\"shipped\"]\nresolver = \"3\"\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("shipped/Cargo.toml"),
        "[package]\nname = \"shipped\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(ws.join("outside.txt"), "data").unwrap();
    std::fs::write(ws.join("outside.rs"), "pub const Y: u8 = 1;\n").unwrap();
    std::fs::write(ws.join("shipped/data/own.txt"), "own").unwrap();
    std::fs::write(ws.join("shipped/src/lib.rs"), lib).unwrap();
}

#[cfg(test)]
/// Runs [`shipped_reads`] on the fixture and returns its findings (and the units).
fn fixture_reads(ws: &Path) -> Reads {
    let target = ws.join("target");
    shipped_reads(ws, &["shipped".to_owned()], &target, false).unwrap()
}

#[test]
fn reads_outside_the_package_are_found_however_the_path_is_built() {
    let ws = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shipped-reads-fixture");
    // Clean: the package's own data, through a built path too, is no finding.
    fixture(
        &ws,
        "pub const A: &str = include_str!(concat!(\"../da\", \"ta/own.txt\"));\n",
    );
    let r = fixture_reads(&ws);
    assert!(r.findings.is_empty(), "{:#?}", r.findings);
    let own = ws.canonicalize().unwrap().join("shipped/data/own.txt");
    let [(unit, inputs)] = r.units.as_slice() else {
        panic!("{:#?}", r.units)
    };
    assert!(unit.ends_with(" lib"), "{unit}");
    assert!(inputs.contains(&own), "{inputs:#?}");

    let outside = ws.canonicalize().unwrap().join("outside.txt");
    for lib in [
        "pub const A: &str = include_str!(concat!(\"../../out\", \"side.txt\"));\n",
        "pub const A: &[u8] = include_bytes!(\"../../outside.txt\");\n",
        "#[doc = include_str!(\"../../outside.txt\")]\npub struct S;\n",
        "pub const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../outside.txt\"));\n",
    ] {
        fixture(&ws, lib);
        let r = fixture_reads(&ws);
        let [f] = r.findings.as_slice() else {
            panic!("{lib}: {:#?}", r.findings)
        };
        assert!(
            f.contains(&format!("reads {} outside", outside.display())),
            "{lib}: {f}"
        );
    }

    // A `#[path]` module outside the package.
    fixture(&ws, "#[path = \"../../outside.rs\"]\npub mod m;\n");
    let r = fixture_reads(&ws);
    let [f] = r.findings.as_slice() else {
        panic!("{:#?}", r.findings)
    };
    assert!(f.contains("outside.rs outside"), "{f}");

    // A symlink inside the package to a file outside it is followed.
    fixture(
        &ws,
        "pub const A: &str = include_str!(\"../data/link.txt\");\n",
    );
    std::os::unix::fs::symlink(ws.join("outside.txt"), ws.join("shipped/data/link.txt")).unwrap();
    let r = fixture_reads(&ws);
    let [f] = r.findings.as_slice() else {
        panic!("{:#?}", r.findings)
    };
    assert!(
        f.contains(&format!("reads {} outside", outside.display())),
        "{f}"
    );

    // A build script: its compile and its run are findings, whatever it reads.
    fixture(&ws, "pub const A: u8 = 1;\n");
    std::fs::write(ws.join("shipped/build.rs"), "fn main() {}\n").unwrap();
    let r = fixture_reads(&ws);
    assert_eq!(r.findings.len(), 2, "{:#?}", r.findings);
    assert!(r.findings.iter().any(|f| f.contains("custom-build")));
    assert!(r.findings.iter().any(|f| f.contains("runs a build script")));

    // A proc-macro the package depends on: its compile is a finding (it reads files when it
    // runs inside the shipped compilation).
    fixture(&ws, "pub const A: u8 = 1;\n");
    std::fs::create_dir_all(ws.join("pm/src")).unwrap();
    std::fs::write(
        ws.join("pm/Cargo.toml"),
        "[package]\nname = \"pm\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\
         [lib]\nproc-macro = true\n",
    )
    .unwrap();
    std::fs::write(ws.join("pm/src/lib.rs"), "").unwrap();
    std::fs::write(
        ws.join("Cargo.toml"),
        "[workspace]\nmembers = [\"shipped\", \"pm\"]\nresolver = \"3\"\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("shipped/Cargo.toml"),
        "[package]\nname = \"shipped\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\
         [dependencies]\npm = { path = \"../pm\" }\n",
    )
    .unwrap();
    let r = fixture_reads(&ws);
    let [f] = r.findings.as_slice() else {
        panic!("{:#?}", r.findings)
    };
    assert!(f.contains("pm#0.0.0 proc-macro: a build script"), "{f}");

    // A compile error is an error, not a clean result.
    fixture(&ws, "pub const A: u8 = ;\n");
    assert!(shipped_reads(&ws, &["shipped".to_owned()], &ws.join("target"), false).is_err());
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn depinfo_parsing_fails_closed() {
    let ok = "/t/x.d: src/lib.rs src/a.rs\n\n/t/libx.rmeta: src/lib.rs src/a.rs\n\n\
              src/lib.rs:\nsrc/a.rs:\n\n# env-dep:CARGO_MANIFEST_DIR=/w\n";
    assert_eq!(parse_depinfo(ok).unwrap(), set(&["src/a.rs", "src/lib.rs"]));
    for bad in [
        "/t/x.d: src/my\\ file.rs\n",
        "/t/x.d: src/lib.rs\nsrc/broken line\n",
        "/t/x.d:src/lib.rs\n",
    ] {
        assert!(parse_depinfo(bad).is_err(), "{bad:?}");
    }
}

#[test]
fn depinfo_is_found_next_to_each_artifact_kind() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shipped-reads-names");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    for (artifact, depfile) in [
        ("libfoo-1.rmeta", "foo-1.d"),
        ("liblibfoo-1.rlib", "libfoo-1.d"),
        ("libfoo-1.dylib", "foo-1.d"),
        ("foo-1", "foo-1.d"),
        ("libfoo-1", "libfoo-1.d"),
    ] {
        let _ = std::fs::remove_file(d.join(depfile));
        assert!(depinfo_inputs(&d.join(artifact)).is_err(), "{artifact}");
        std::fs::write(d.join(depfile), "x.d: src/lib.rs\n").unwrap();
        assert_eq!(
            depinfo_inputs(&d.join(artifact)).unwrap(),
            set(&["src/lib.rs"]),
            "{artifact}"
        );
        std::fs::remove_file(d.join(depfile)).unwrap();
    }
    // The size cap: exactly at it is read, one byte past it is refused.
    let at = d.join("big-1.d");
    let mut text = "x.d: a".to_owned();
    let pad = usize::try_from(MAX_DEPINFO_BYTES).unwrap() - text.len();
    text.push_str(&"a".repeat(pad));
    std::fs::write(&at, &text).unwrap();
    assert!(depinfo_inputs(&d.join("big-1")).is_ok());
    text.push('a');
    std::fs::write(&at, &text).unwrap();
    assert!(depinfo_inputs(&d.join("big-1")).is_err());
}
