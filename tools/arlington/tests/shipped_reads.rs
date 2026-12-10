//! specs/tooling/arlington.md item 10, third check (#225): what the compiler reads for the
//! shipped packages (the shipped set of [`shipped_set`], as the graph check in `model.rs`
//! classifies it), not what their text says. `cargo check` writes a dep-info file per unit
//! listing every source file rustc read (modules, `#[path]` modules, `include_str!`,
//! `include_bytes!`, however the path was built); each must lie inside that unit's own package
//! directory, so no shipped compilation reads `tools/arlington/data` (or any other package's
//! files) by a path the word scan in `model.rs` misses.

use std::collections::BTreeSet;
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::process::Command;

use jpdf_testgen::json::{self, Value};

mod shipped_set;
use shipped_set::{SHIPPED_TOOLS, is_shipped};

/// Largest dep-info file read; the real ones are a few KiB.
const MAX_DEPINFO_BYTES: u64 = 16 * 1024 * 1024;

/// The repository root (two levels above this crate).
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// What [`shipped_reads`] saw: per unit and cell run, `<package id> <target kinds>` and
/// the canonical input paths of its dep-info, and the findings (each once).
#[derive(Debug, Default)]
struct Reads {
    units: Vec<(String, BTreeSet<PathBuf>)>,
    findings: BTreeSet<String>,
}

/// A build profile of a [`Cell`]: a `cfg(debug_assertions)` branch differs between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Profile {
    Dev,
    Release,
}

/// The features of a [`Cell`]: all of them, the default ones, or none of the defaults (a
/// `cfg(not(feature = …))` branch).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum FeatureMode {
    All,
    Default,
    NoDefault,
}

/// The packages one `cargo check` of a [`Cell`] builds: all of them together, or each one
/// alone (one run per package). Cargo unifies a package's features over its dependents, so a
/// package built on its own can compile code the joint build doesn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PackageSet {
    Joint,
    Standalone,
}

/// One configuration cell of the compiled check (ADR 0024 invariant 1): a profile, a feature
/// mode and a package set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cell {
    profile: Profile,
    features: FeatureMode,
    set: PackageSet,
}

impl Cell {
    /// The cells [`shipped_reads`] runs: every combination of the three axes.
    fn all() -> Vec<Cell> {
        let mut cells = Vec::new();
        for profile in [Profile::Dev, Profile::Release] {
            for features in [
                FeatureMode::All,
                FeatureMode::Default,
                FeatureMode::NoDefault,
            ] {
                for set in [PackageSet::Joint, PackageSet::Standalone] {
                    cells.push(Cell {
                        profile,
                        features,
                        set,
                    });
                }
            }
        }
        cells
    }

    /// The `cargo check` flags of this cell's profile and feature mode.
    fn flags(self) -> Vec<&'static str> {
        let mut flags = Vec::new();
        match self.profile {
            Profile::Dev => {}
            Profile::Release => flags.push("--release"),
        }
        match self.features {
            FeatureMode::All => flags.push("--all-features"),
            FeatureMode::Default => {}
            FeatureMode::NoDefault => flags.push("--no-default-features"),
        }
        flags
    }

    /// The package lists of this cell's `cargo check` runs.
    fn runs(self, packages: &[String]) -> Vec<&[String]> {
        match self.set {
            PackageSet::Joint => vec![packages],
            PackageSet::Standalone => packages.chunks(1).collect(),
        }
    }
}

/// Runs [`check_cells`] on every cell of [`Cell::all`].
fn shipped_reads(
    ws: &Path,
    packages: &[String],
    target_dir: &Path,
    locked: bool,
) -> Result<Reads, String> {
    check_cells(ws, packages, target_dir, locked, &Cell::all())
}

/// Runs `cargo check --message-format=json` on `packages` of the workspace at `ws` (into
/// `target_dir`) in each of `cells`, and checks every compiled unit's dep-info
/// ([`unit_inputs`]); a build script or a proc-macro anywhere in the graph is a finding: what
/// they read when they run is not in any dep-info.
///
/// `Err` when cargo fails or prints output of a shape this doesn't know.
fn check_cells(
    ws: &Path,
    packages: &[String],
    target_dir: &Path,
    locked: bool,
    cells: &[Cell],
) -> Result<Reads, String> {
    let ws = ws
        .canonicalize()
        .map_err(|e| format!("{}: {e}", ws.display()))?;
    let mut reads = Reads::default();
    for cell in cells {
        for set in cell.runs(packages) {
            let mut cmd = Command::new(env!("CARGO"));
            cmd.args(["check", "--offline", "--message-format=json"]);
            cmd.args(cell.flags());
            if locked {
                cmd.arg("--locked");
            }
            cmd.arg("--target-dir").arg(target_dir);
            for p in set {
                cmd.args(["-p", p]);
            }
            let out = cmd
                .current_dir(&ws)
                .output()
                .map_err(|e| format!("running cargo check: {e}"))?;
            if !out.status.success() {
                return Err(format!(
                    "cargo check {cell:?} {set:?} failed ({}): {}",
                    out.status,
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
            let text =
                String::from_utf8(out.stdout).map_err(|e| format!("cargo check output: {e}"))?;
            read_messages(&ws, &text, &mut reads)?;
        }
    }
    Ok(reads)
}

/// Adds the units and findings of one `cargo check --message-format=json` output to `reads`.
fn read_messages(ws: &Path, text: &str, reads: &mut Reads) -> Result<(), String> {
    let shape = |what: &str| format!("unexpected cargo message shape: {what}");
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let msg = json::parse(line).map_err(|e| format!("cargo message: {e}"))?;
        let reason = msg
            .get("reason")
            .and_then(Value::as_str)
            .ok_or_else(|| shape("no reason"))?;
        let id = msg.get("package_id").and_then(Value::as_str).unwrap_or("");
        if reason == "build-script-executed" {
            reads.findings.insert(format!(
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
        let src = msg
            .get("target")
            .and_then(|t| t.get("src_path"))
            .and_then(Value::as_str)
            .ok_or_else(|| shape("artifact without a target src_path"))?;
        if kinds
            .iter()
            .any(|k| *k == "custom-build" || *k == "proc-macro")
        {
            reads.findings.insert(format!(
                "{unit}: a build script or proc-macro, whose reads dep-info doesn't list"
            ));
        }
        let first = msg
            .get("filenames")
            .and_then(Value::as_array)
            .and_then(|f| f.first())
            .and_then(Value::as_str)
            .ok_or_else(|| shape("artifact without filenames"))?;
        let inputs = unit_inputs(
            ws,
            &unit,
            Path::new(manifest),
            Path::new(src),
            Path::new(first),
            &mut reads.findings,
        );
        reads.units.push((unit, inputs));
    }
    Ok(())
}

/// The inputs of `unit` (package manifest `manifest`, crate root `src`, first artifact
/// `artifact`) that lie in its package directory. Every other case adds a finding: an input
/// that, resolved against `ws` (rustc's working directory) and canonicalized (so a symlink
/// counts where it points), lies outside the package directory (compared by path components)
/// or doesn't resolve; a package directory that doesn't resolve; a dep-info file that is
/// missing, not a regular file, unreadable, over [`MAX_DEPINFO_BYTES`], not UTF-8 or not in the
/// plain form [`parse_depinfo`] reads; and a dep-info file that doesn't list the crate root
/// (an empty or stale one).
fn unit_inputs(
    ws: &Path,
    unit: &str,
    manifest: &Path,
    src: &Path,
    artifact: &Path,
    findings: &mut BTreeSet<String>,
) -> BTreeSet<PathBuf> {
    let mut inputs = BTreeSet::new();
    let dir = match manifest.parent().map(Path::canonicalize) {
        Some(Ok(dir)) => dir,
        other => {
            findings.insert(format!("{unit}: package directory {other:?}"));
            return inputs;
        }
    };
    let raw = match depinfo_inputs(artifact) {
        Ok(raw) => raw,
        Err(e) => {
            findings.insert(format!("{unit}: dep-info: {e}"));
            return inputs;
        }
    };
    for input in raw {
        match ws.join(&input).canonicalize() {
            Ok(p) if p.starts_with(&dir) => {
                inputs.insert(p);
            }
            Ok(p) => {
                findings.insert(format!(
                    "{unit}: reads {} outside its package {}",
                    p.display(),
                    dir.display()
                ));
            }
            Err(e) => {
                findings.insert(format!("{unit}: input {input} doesn't resolve: {e}"));
            }
        }
    }
    let root = ws.join(src).canonicalize();
    if !root.as_ref().is_ok_and(|r| inputs.contains(r)) {
        findings.insert(format!(
            "{unit}: dep-info doesn't list its crate root {}",
            src.display()
        ));
    }
    inputs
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
    // Non-blocking where `jpdf_fsio::OPEN_FLAGS` is set, so a FIFO doesn't wait for a writer.
    let file = jpdf_fsio::open_nonblocking(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    match file.metadata() {
        Ok(m) if m.is_file() => {}
        Ok(_) => return Err(format!("{}: not a regular file", d.display())),
        Err(e) => return Err(format!("{}: {e}", d.display())),
    }
    let bytes =
        read_capped(file, MAX_DEPINFO_BYTES).map_err(|e| format!("{}: {e}", d.display()))?;
    let text = String::from_utf8(bytes).map_err(|e| format!("{}: {e}", d.display()))?;
    parse_depinfo(&text).map_err(|e| format!("{}: {e}", d.display()))
}

/// Reads `r` to the end, but never more than `max + 1` bytes; more than `max` is an error.
fn read_capped(r: impl std::io::Read, max: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    r.take(max.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if u64::try_from(bytes.len()).map_or(true, |n| n > max) {
        return Err(format!("over {max} bytes"));
    }
    Ok(bytes)
}

/// The inputs of a dep-info text. Fails closed on what it doesn't read: a `\` (rustc's escape
/// for spaces in paths) and a non-comment line with neither a `: ` nor a `:` at its end (so
/// `target:input` fails too). Inputs are split at ASCII spaces only, as rustc writes them, so
/// a name with other whitespace (U+00A0) stays one path.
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
        inputs.extend(rest.split(' ').filter(|i| !i.is_empty()).map(str::to_owned));
    }
    Ok(inputs)
}

#[cfg(test)]
/// The workspace members in the shipped set ([`is_shipped`] of their directory relative to
/// `root`), from `cargo metadata --no-deps`.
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
    let mut found = Vec::new();
    for p in meta.get("packages").and_then(Value::as_array).unwrap() {
        let name = p.get("name").and_then(Value::as_str).unwrap();
        let manifest = p.get("manifest_path").and_then(Value::as_str).unwrap();
        let dir = Path::new(manifest)
            .parent()
            .unwrap()
            .canonicalize()
            .unwrap();
        let rel = dir.strip_prefix(root).ok().and_then(Path::to_str);
        if rel.is_some_and(is_shipped) {
            found.push((name.to_owned(), dir));
        }
    }
    found
}

#[cfg(test)]
/// The `crates/*` and `bindings/*` directories with a `Cargo.toml` that aren't in `members`
/// (`bindings/` may not exist yet). Members nested deeper (`bindings/native/demo`) are
/// allowed: they are shipped packages too.
fn non_members(root: &Path, members: &[PathBuf]) -> Vec<PathBuf> {
    let mut missing: Vec<PathBuf> = ["crates", "bindings"]
        .iter()
        .filter_map(|d| std::fs::read_dir(root.join(d)).ok())
        .flatten()
        .map(|e| e.unwrap().path())
        .filter(|d| d.join("Cargo.toml").is_file() && !members.contains(d))
        .collect();
    missing.sort();
    missing
}

#[test]
fn the_member_control_allows_nested_bindings() {
    let r = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shipped-reads-members");
    let _ = std::fs::remove_dir_all(&r);
    for d in ["crates/a", "bindings/b", "bindings/native/demo"] {
        std::fs::create_dir_all(r.join(d)).unwrap();
        std::fs::write(r.join(d).join("Cargo.toml"), "").unwrap();
    }
    let all: Vec<PathBuf> = ["crates/a", "bindings/b", "bindings/native/demo"]
        .iter()
        .map(|d| r.join(d))
        .collect();
    assert!(non_members(&r, &all).is_empty());
    assert_eq!(non_members(&r, &all[1..]), [r.join("crates/a")]);
    assert_eq!(non_members(&r, &all[..1]), [r.join("bindings/b")]);
}

#[test]
fn shipped_compilations_read_only_their_own_package() {
    let root = repo_root().canonicalize().unwrap();
    let pkgs = shipped_packages(&root);
    // Positive controls: every directory under crates/ or bindings/ with a manifest, and
    // every shipped tool, is a shipped package.
    let seen: Vec<PathBuf> = pkgs.iter().map(|(_, d)| d.clone()).collect();
    assert_eq!(non_members(&root, &seen), Vec::<PathBuf>::new());
    for tool in SHIPPED_TOOLS {
        assert!(seen.contains(&root.join(tool)), "{tool} is not checked");
    }
    let names: Vec<String> = pkgs.iter().map(|(n, _)| n.clone()).collect();
    let target = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shipped-reads");
    let reads = shipped_reads(&root, &names, &target, true).unwrap();
    assert!(reads.findings.is_empty(), "{:#?}", reads.findings);
    // Every shipped package has a unit whose dep-info was read (each unit's crate root is
    // required in it, so a unit with no inputs is already a finding).
    for (name, dir) in &pkgs {
        assert!(
            reads
                .units
                .iter()
                .any(|(_, inputs)| inputs.iter().any(|i| i.starts_with(dir))),
            "{name}: no unit read a file in {}",
            dir.display()
        );
    }
    // And jpdf-engine's lib unit read its own lib.rs.
    let lib = root.join("crates/jpdf-engine/src/lib.rs");
    assert!(
        reads
            .units
            .iter()
            .any(|(u, inputs)| u.contains("jpdf-engine#")
                && u.ends_with(" lib")
                && inputs.contains(&lib))
    );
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
    // One lib unit per cell (in a one-package workspace a standalone cell runs once), each
    // listing the package's own data.
    assert_eq!(r.units.len(), 12, "{:#?}", r.units);
    for (unit, inputs) in &r.units {
        assert!(unit.ends_with(" lib"), "{unit}");
        assert!(inputs.contains(&own), "{inputs:#?}");
    }

    let outside = ws.canonicalize().unwrap().join("outside.txt");
    for lib in [
        "pub const A: &str = include_str!(concat!(\"../../out\", \"side.txt\"));\n",
        "pub const A: &[u8] = include_bytes!(\"../../outside.txt\");\n",
        "#[doc = include_str!(\"../../outside.txt\")]\npub struct S;\n",
        "pub const A: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \"/../outside.txt\"));\n",
    ] {
        fixture(&ws, lib);
        let r = fixture_reads(&ws);
        let f = only(&r.findings);
        assert!(
            f.contains(&format!("reads {} outside", outside.display())),
            "{lib}: {f}"
        );
    }

    // A `#[path]` module outside the package.
    fixture(&ws, "#[path = \"../../outside.rs\"]\npub mod m;\n");
    let r = fixture_reads(&ws);
    let f = only(&r.findings);
    assert!(f.contains("outside.rs outside"), "{f}");

    // A symlink inside the package to a file outside it is followed.
    fixture(
        &ws,
        "pub const A: &str = include_str!(\"../data/link.txt\");\n",
    );
    std::os::unix::fs::symlink(ws.join("outside.txt"), ws.join("shipped/data/link.txt")).unwrap();
    let r = fixture_reads(&ws);
    let f = only(&r.findings);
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
    let f = only(&r.findings);
    assert!(f.contains("pm#0.0.0 proc-macro: a build script"), "{f}");

    // A binary target of the package reading outside it.
    fixture(&ws, "pub const A: u8 = 1;\n");
    std::fs::write(
        ws.join("shipped/src/main.rs"),
        "const B: &[u8] = include_bytes!(\"../../outside.txt\");\nfn main() { let _ = B; }\n",
    )
    .unwrap();
    let f = only(&fixture_reads(&ws).findings);
    assert!(
        f.contains(&format!(" bin: reads {} outside", outside.display())),
        "{f}"
    );

    // An ordinary path dependency of the package reading outside its own directory.
    fixture(&ws, "pub const A: u8 = 1;\n");
    std::fs::create_dir_all(ws.join("dep/src")).unwrap();
    std::fs::write(
        ws.join("dep/Cargo.toml"),
        "[package]\nname = \"dep\"\nversion = \"0.0.0\"\nedition = \"2024\"\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("dep/src/lib.rs"),
        "pub const D: &[u8] = include_bytes!(\"../../outside.txt\");\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("Cargo.toml"),
        "[workspace]\nmembers = [\"shipped\", \"dep\"]\nresolver = \"3\"\n",
    )
    .unwrap();
    std::fs::write(
        ws.join("shipped/Cargo.toml"),
        "[package]\nname = \"shipped\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\
         [dependencies]\ndep = { path = \"../dep\" }\n",
    )
    .unwrap();
    let f = only(&fixture_reads(&ws).findings);
    assert!(
        f.contains(&format!(
            "dep#0.0.0 lib: reads {} outside",
            outside.display()
        )),
        "{f}"
    );

    // A compile error is an error, not a clean result.
    fixture(&ws, "pub const A: u8 = ;\n");
    assert!(shipped_reads(&ws, &["shipped".to_owned()], &ws.join("target"), false).is_err());
}

#[cfg(test)]
/// The fixture read only `cell` compiles in [`cells_fixture`] (ADR 0024, Verification): the
/// package that reads, the file it reads (at the workspace root) and its feature `cfg`.
/// Exhaustive with no wildcard arm, so a new axis value doesn't compile until it has a read.
fn cell_read(cell: Cell) -> (&'static str, &'static str, &'static str) {
    use FeatureMode::{All, Default, NoDefault};
    use PackageSet::{Joint, Standalone};
    use Profile::{Dev, Release};
    // `j` holds the joint reads: only a joint build has both `j/a` and `j/l`.
    let joint_all = r#"feature = "a", feature = "l", feature = "d", feature = "x""#;
    let joint_default = r#"feature = "a", feature = "l", feature = "d", not(feature = "x")"#;
    let joint_none = r#"feature = "a", feature = "l", not(feature = "d"), not(feature = "x")"#;
    // `z` holds the standalone reads: every build with `a` in it turns on `z/zf`.
    let alone_all = r#"feature = "d", feature = "x", not(feature = "zf")"#;
    let alone_default = r#"feature = "d", not(feature = "x"), not(feature = "zf")"#;
    let alone_none = r#"not(feature = "d"), not(feature = "x"), not(feature = "zf")"#;
    match (cell.profile, cell.features, cell.set) {
        (Dev, All, Joint) => ("j", "dev-joint-all.txt", joint_all),
        (Dev, Default, Joint) => ("j", "dev-joint-default.txt", joint_default),
        (Dev, NoDefault, Joint) => ("j", "dev-joint-nodefault.txt", joint_none),
        (Dev, All, Standalone) => ("z", "dev-standalone-all.txt", alone_all),
        (Dev, Default, Standalone) => ("z", "dev-standalone-default.txt", alone_default),
        (Dev, NoDefault, Standalone) => ("z", "dev-standalone-nodefault.txt", alone_none),
        (Release, All, Joint) => ("j", "release-joint-all.txt", joint_all),
        (Release, Default, Joint) => ("j", "release-joint-default.txt", joint_default),
        (Release, NoDefault, Joint) => ("j", "release-joint-nodefault.txt", joint_none),
        (Release, All, Standalone) => ("z", "release-standalone-all.txt", alone_all),
        (Release, Default, Standalone) => ("z", "release-standalone-default.txt", alone_default),
        (Release, NoDefault, Standalone) => ("z", "release-standalone-nodefault.txt", alone_none),
    }
}

#[cfg(test)]
/// ADR 0024's cells workspace at `ws`: shipped packages `a` and `l`, and the dependencies `j`
/// and `z` outside the shipped set, which hold the 12 reads of [`cell_read`]. `a` depends on
/// `j/a` and `z/zf` always, and its default feature `ad` enables `j/d`, its other feature `ax`
/// `j/x`; `l` depends on `j/l` and plain `z` always, and its default feature `ld` enables
/// `z/d`, its other feature `lx` `z/x`.
fn cells_fixture(ws: &Path) {
    let _ = std::fs::remove_dir_all(ws);
    std::fs::create_dir_all(ws).unwrap();
    let package = |name: &str, rest: &str| {
        std::fs::create_dir_all(ws.join(name).join("src")).unwrap();
        std::fs::write(
            ws.join(name).join("Cargo.toml"),
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n{rest}"
            ),
        )
        .unwrap();
    };
    std::fs::write(
        ws.join("Cargo.toml"),
        "[workspace]\nmembers = [\"a\", \"l\", \"j\", \"z\"]\nresolver = \"3\"\n",
    )
    .unwrap();
    package(
        "a",
        "[dependencies]\nj = { path = \"../j\", features = [\"a\"] }\n\
         z = { path = \"../z\", features = [\"zf\"] }\n\
         [features]\ndefault = [\"ad\"]\nad = [\"j/d\"]\nax = [\"j/x\"]\n",
    );
    package(
        "l",
        "[dependencies]\nj = { path = \"../j\", features = [\"l\"] }\nz = { path = \"../z\" }\n\
         [features]\ndefault = [\"ld\"]\nld = [\"z/d\"]\nlx = [\"z/x\"]\n",
    );
    package("j", "[features]\na = []\nl = []\nd = []\nx = []\n");
    package("z", "[features]\nd = []\nx = []\nzf = []\n");
    for name in ["a", "l"] {
        std::fs::write(ws.join(name).join("src/lib.rs"), "").unwrap();
    }
    let mut libs = [String::new(), String::new()];
    for (n, cell) in Cell::all().into_iter().enumerate() {
        let (krate, file, features) = cell_read(cell);
        let profile = match cell.profile {
            Profile::Dev => "debug_assertions",
            Profile::Release => "not(debug_assertions)",
        };
        std::fs::write(ws.join(file), file).unwrap();
        libs[usize::from(krate == "z")].push_str(&format!(
            "#[cfg(all({profile}, {features}))]\n\
             pub const R{n}: &[u8] = include_bytes!(\"../../{file}\");\n"
        ));
    }
    std::fs::write(ws.join("j/src/lib.rs"), &libs[0]).unwrap();
    std::fs::write(ws.join("z/src/lib.rs"), &libs[1]).unwrap();
}

/// ADR 0024 invariant 1: each of the 12 cells compiles exactly its own read, and the whole
/// check reports all 12.
#[test]
fn each_cell_compiles_only_its_own_read() {
    let cells = Cell::all();
    assert_eq!(cells.len(), 12);
    let files: BTreeSet<&str> = cells.iter().map(|c| cell_read(*c).1).collect();
    assert_eq!(files.len(), 12, "two cells share a read: {files:#?}");

    let ws = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shipped-reads-cells");
    cells_fixture(&ws);
    let root = ws.canonicalize().unwrap();
    let finding = |cell: Cell| {
        let (krate, file, _) = cell_read(cell);
        format!(
            "{krate}#0.0.0 lib: reads {} outside its package {}",
            root.join(file).display(),
            root.join(krate).display()
        )
    };
    let shipped = ["a".to_owned(), "l".to_owned()];
    let target = ws.join("target");
    for cell in &cells {
        let r = check_cells(&ws, &shipped, &target, false, &[*cell]).unwrap();
        let f = only(&r.findings);
        assert!(f.ends_with(&finding(*cell)), "{cell:?}: {f}");
    }
    let r = shipped_reads(&ws, &shipped, &target, false).unwrap();
    assert_eq!(r.findings.len(), 12, "{:#?}", r.findings);
    for cell in &cells {
        assert!(
            r.findings.iter().any(|f| f.ends_with(&finding(*cell))),
            "{cell:?}: {:#?}",
            r.findings
        );
    }
}

/// Each failure of one unit's dep-info is a finding of its own.
#[test]
fn unit_failures_are_findings() {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shipped-reads-unit");
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("pkg")).unwrap();
    let manifest = d.join("pkg/Cargo.toml");
    let src = d.join("pkg/lib.rs");
    let artifact = d.join("libu-1.rmeta");
    let run = || {
        let mut f = BTreeSet::new();
        let inputs = unit_inputs(&d, "u lib", &manifest, &src, &artifact, &mut f);
        (inputs, f)
    };
    // No dep-info file.
    let (inputs, f) = run();
    assert!(inputs.is_empty());
    assert!(only(&f).starts_with("u lib: dep-info: "), "{f:?}");
    // Not UTF-8.
    std::fs::write(d.join("u-1.d"), b"x.d: \xff\n").unwrap();
    assert!(only(&run().1).starts_with("u lib: dep-info: "));
    // An input that doesn't resolve, next to one that does.
    std::fs::write(d.join("pkg/lib.rs"), "").unwrap();
    std::fs::write(d.join("u-1.d"), "x.d: pkg/lib.rs pkg/gone.rs\n").unwrap();
    let (inputs, f) = run();
    assert_eq!(
        inputs,
        [d.canonicalize().unwrap().join("pkg/lib.rs")].into()
    );
    assert!(
        only(&f).starts_with("u lib: input pkg/gone.rs doesn't resolve"),
        "{f:?}"
    );
    // A dep-info that doesn't list the crate root: empty, or naming other files only.
    for text in ["# env-dep:X=1\n", "x.d: pkg/other.rs\n"] {
        std::fs::write(d.join("pkg/other.rs"), "").unwrap();
        std::fs::write(d.join("u-1.d"), text).unwrap();
        assert!(
            only(&run().1).starts_with("u lib: dep-info doesn't list its crate root"),
            "{text}"
        );
    }
    // A FIFO in place of the dep-info file is refused without waiting for a writer, where
    // the non-blocking open flags are known (elsewhere the open would wait).
    std::fs::remove_file(d.join("u-1.d")).unwrap();
    if jpdf_fsio::OPEN_FLAGS.is_some() {
        assert!(
            Command::new("mkfifo")
                .arg(d.join("u-1.d"))
                .status()
                .unwrap()
                .success()
        );
        assert!(only(&run().1).ends_with("u-1.d: not a regular file"));
    }
    // A package directory that doesn't resolve.
    let mut f = BTreeSet::new();
    unit_inputs(
        &d,
        "u lib",
        &d.join("nowhere/Cargo.toml"),
        &src,
        &artifact,
        &mut f,
    );
    assert!(only(&f).starts_with("u lib: package directory "), "{f:?}");
}

#[cfg(test)]
/// The one finding of `findings`.
fn only(findings: &BTreeSet<String>) -> String {
    let all: Vec<&String> = findings.iter().collect();
    let [f] = all.as_slice() else {
        panic!("not exactly one finding: {all:#?}")
    };
    (*f).clone()
}

fn set(items: &[&str]) -> BTreeSet<String> {
    items.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn depinfo_parsing_fails_closed() {
    let ok = "/t/x.d: src/lib.rs src/a.rs\n\n/t/libx.rmeta: src/lib.rs src/a.rs\n\n\
              src/lib.rs:\nsrc/a.rs:\n\n# env-dep:CARGO_MANIFEST_DIR=/w\n";
    assert_eq!(parse_depinfo(ok).unwrap(), set(&["src/a.rs", "src/lib.rs"]));
    // A no-break space is part of a name, not a separator.
    assert_eq!(
        parse_depinfo("x.d: src/a\u{a0}b.txt src/lib.rs\n").unwrap(),
        set(&["src/a\u{a0}b.txt", "src/lib.rs"])
    );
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
    // The real cap: 16 MiB.
    assert_eq!(MAX_DEPINFO_BYTES, 16 * 1024 * 1024);
}

/// An endless source is read no further than one byte past the cap.
#[test]
fn depinfo_reads_stop_one_byte_past_the_cap() {
    /// An endless source that counts the bytes it hands out.
    struct Counting(u64);
    impl std::io::Read for Counting {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            buf.fill(b'a');
            self.0 += u64::try_from(buf.len()).unwrap();
            Ok(buf.len())
        }
    }
    let mut src = Counting(0);
    assert_eq!(read_capped(&mut src, 1000).unwrap_err(), "over 1000 bytes");
    assert_eq!(src.0, 1001, "read past max + 1");
    assert_eq!(read_capped(&[7u8; 1000][..], 1000).unwrap().len(), 1000);
}
