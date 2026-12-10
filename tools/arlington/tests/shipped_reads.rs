//! specs/tooling/arlington.md item 10, third check (#225): what the compiler reads for the
//! shipped packages (the shipped set of [`shipped_set`], as the graph check in `model.rs`
//! classifies it), not what their text says. `cargo check` writes a dep-info file per unit
//! listing every source file rustc read (modules, `#[path]` modules, `include_str!`,
//! `include_bytes!`, however the path was built); each must lie inside that unit's own package
//! directory, so no shipped compilation reads `tools/arlington/data` (or any other package's
//! files) by a path the word scan in `model.rs` misses.
//!
//! Helpers only the tests call carry `#[cfg(test)]`, so clippy reads them as test code, which
//! may unwrap and panic; the check's own functions don't, so clippy holds them to the
//! workspace's no-panic lints.

use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Read as _, Seek as _};
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use jpdf_testgen::json::{self, Value};

mod not_shipped;
mod shipped_set;
use shipped_set::{SHIPPED_TOOLS, is_shipped};

/// Largest dep-info file read; the real ones are a few KiB.
const MAX_DEPINFO_BYTES: u64 = 16 * 1024 * 1024;

/// Longest one `cargo check` of [`shipped_reads`] may run before [`run_bounded`] kills it.
/// The limit is per run, not for the whole test: a run that hangs after starting within the
/// test's first 60 s is killed here before the 300 s after which CI's nextest profile ends a
/// test, but a hang in a later run reaches nextest's limit first, and nextest kills only the
/// test's own process group, which [`run_bounded`] moved cargo out of, so that cargo and its
/// blocked rustc keep running. It also bounds a hang where no runner ends the test
/// (nextest's default profile, `cargo test`).
const CARGO_TIMEOUT: Duration = Duration::from_secs(240);

#[cfg(test)]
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
    check_cells(
        ws,
        packages,
        target_dir,
        locked,
        &Cell::all(),
        CARGO_TIMEOUT,
    )
}

/// Runs `cargo check --message-format=json` on `packages` of the workspace at `ws` (into
/// `target_dir`) in each of `cells`, and checks every compiled unit's dep-info
/// ([`unit_inputs`]); a build script or a proc-macro anywhere in the graph is a finding: what
/// they read when they run is not in any dep-info.
///
/// `Err` when cargo fails, runs longer than `timeout` ([`run_bounded`]) or prints output of a
/// shape this doesn't know.
fn check_cells(
    ws: &Path,
    packages: &[String],
    target_dir: &Path,
    locked: bool,
    cells: &[Cell],
    timeout: Duration,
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
            cmd.current_dir(&ws);
            let out = run_bounded(&mut cmd, timeout)
                .map_err(|e| format!("cargo check {cell:?} {set:?}: {e}"))?;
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

/// Runs `cmd` in a process group of its own, stdin closed and stdout and stderr captured, and
/// waits at most `timeout` for it to exit. Past that, the whole group is killed
/// ([`kill_group`]) and the run is an `Err`: cargo and every rustc it started, since a rustc
/// blocked on writing its dep-info file to a FIFO planted in the target directory outlives a
/// kill of cargo alone (`a_cargo_run_that_hangs_is_killed_with_its_group`). Once it has
/// exited, its output is read to the end with no limit: a process it left behind holding
/// the output pipes open would hold that read.
fn run_bounded(cmd: &mut Command, timeout: Duration) -> Result<Output, String> {
    let deadline = Instant::now()
        .checked_add(timeout)
        .ok_or_else(|| format!("timeout {timeout:?} out of range"))?;
    let mut child = cmd
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("running: {e}"))?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            Ok(None) => {
                let killed = kill_group(child.id());
                // cargo itself too, should the group kill have failed: else the wait hangs.
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("still running after {timeout:?}; {killed}"));
            }
            Err(e) => {
                let killed = kill_group(child.id());
                // cargo itself too, should the group kill have failed: else the wait hangs.
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("waiting: {e}; {killed}"));
            }
        }
    };
    Ok(Output {
        status,
        stdout: joined(stdout)?,
        stderr: joined(stderr)?,
    })
}

/// A captured output pipe's bytes, read to the end on a thread of their own, so a full pipe
/// never stops the child while [`run_bounded`] waits for it.
type Drained = std::thread::JoinHandle<std::io::Result<Vec<u8>>>;

/// Starts reading `pipe` (`None` reads as empty) to the end.
fn drain<R: std::io::Read + Send + 'static>(pipe: Option<R>) -> Drained {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut p) = pipe {
            p.read_to_end(&mut bytes)?;
        }
        Ok(bytes)
    })
}

/// The bytes of a [`drain`] thread.
fn joined(h: Drained) -> Result<Vec<u8>, String> {
    h.join()
        .map_err(|_| "a pipe reader panicked".to_owned())?
        .map_err(|e| format!("reading output: {e}"))
}

/// Sends SIGKILL to the process group `pgid` with the `kill` program (std has no `killpg`),
/// and says what happened. A `pgid` of 0 or 1 is refused: `kill` reads `-0` as its own group
/// and `-1` as every process it may signal.
fn kill_group(pgid: u32) -> String {
    if pgid <= 1 {
        return format!("refused to kill process group {pgid}");
    }
    match Command::new("kill")
        .args(["-KILL", "--", &format!("-{pgid}")])
        .status()
    {
        Ok(s) if s.success() => format!("killed its process group {pgid}"),
        other => format!("killing its process group {pgid} failed: {other:?}"),
    }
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
    let raw = match depinfo_inputs(
        artifact,
        jpdf_fsio::open_nonblocking,
        MAX_DEPINFO_BYTES,
        &mut 0,
    ) {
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
///
/// The file is opened with `open` ([`unit_inputs`] passes `jpdf_fsio::open_nonblocking`, so a
/// FIFO doesn't wait for a writer where `jpdf_fsio::OPEN_FLAGS` is set), and the opened handle
/// must be a regular file, so a swap after the name was built is refused. A file over `max`
/// bytes is an error, read no further than `max + 1` bytes: `taken` gains how far the handle's
/// offset moved during the read, the bytes the OS handed out, whatever read them.
fn depinfo_inputs(
    artifact: &Path,
    open: impl FnOnce(&Path) -> std::io::Result<File>,
    max: u64,
    taken: &mut u64,
) -> Result<BTreeSet<String>, String> {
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
    let file = open(&d).map_err(|e| format!("{}: {e}", d.display()))?;
    match file.metadata() {
        Ok(m) if m.is_file() => {}
        Ok(_) => return Err(format!("{}: not a regular file", d.display())),
        Err(e) => return Err(format!("{}: {e}", d.display())),
    }
    let got = read_capped(&file, max);
    let at = (&file)
        .stream_position()
        .map_err(|e| format!("{}: {e}", d.display()))?;
    *taken = taken.saturating_add(at);
    let bytes = got.map_err(|e| format!("{}: {e}", d.display()))?;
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
        let r = check_cells(&ws, &shipped, &target, false, &[*cell], CARGO_TIMEOUT).unwrap();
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
    // The size cap, through this path: a dep-info file of exactly 16 MiB (the crate root, then
    // spaces) is read whole, one byte more is refused.
    let mut text = "x.d: pkg/lib.rs".to_owned();
    let pad = usize::try_from(MAX_DEPINFO_BYTES).unwrap() - text.len();
    text.push_str(&" ".repeat(pad));
    std::fs::write(d.join("u-1.d"), &text).unwrap();
    let (inputs, f) = run();
    assert!(f.is_empty(), "{f:?}");
    assert_eq!(inputs.len(), 1);
    text.push(' ');
    std::fs::write(d.join("u-1.d"), &text).unwrap();
    assert!(only(&run().1).ends_with("u-1.d: over 16777216 bytes"));
    // A FIFO in place of the dep-info file is refused without waiting for a writer, where
    // the non-blocking open flags are set (elsewhere the open would wait); where they are
    // known, they must be set.
    std::fs::remove_file(d.join("u-1.d")).unwrap();
    assert!(jpdf_fsio::OPEN_FLAGS.is_some() || !jpdf_fsio::OPEN_FLAGS_KNOWN);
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

#[cfg(test)]
/// The owned set of `items`.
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
        assert!(depinfo(&d.join(artifact)).is_err(), "{artifact}");
        std::fs::write(d.join(depfile), "x.d: src/lib.rs\n").unwrap();
        assert_eq!(
            depinfo(&d.join(artifact)).unwrap(),
            set(&["src/lib.rs"]),
            "{artifact}"
        );
        std::fs::remove_file(d.join(depfile)).unwrap();
    }
    // The real cap: 16 MiB.
    assert_eq!(MAX_DEPINFO_BYTES, 16 * 1024 * 1024);
}

/// [`read_capped`] alone: an endless source is read no further than one byte past the cap.
#[test]
fn an_endless_source_is_read_one_byte_past_the_cap() {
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

// Item 10's coverage text (ADR 0024 invariant 2): the four checks on one fixture tree.

#[cfg(test)]
/// The fixture's vendored TSV, `tools/arlington/data/tsv/T.tsv` (without the scan's word).
const FIXTURE_TSV: &str = "Key\tType\nA\tinteger\n";

#[cfg(test)]
/// A read of the fixture's vendored TSV from a package two directories below the root, by a
/// path the word scan doesn't match (the word split in two).
const OUTSIDE_READ: &str = "include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \
     \"/../../tools/arl\", \"ington/data/tsv/T.tsv\"))";

/// The nearest seen neighbour of a "Not seen" case of item 10: [`coverage_tree`] with that one
/// case changed, so that exactly the findings [`seen_findings`] lists appear.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    /// `crates/a/data/edited.tsv` holds the TSV unedited.
    EditedCopyWhole,
    /// `crates/a/data/embedded.txt` holds the TSV with nothing around it.
    EmbeddedCopyWhole,
    /// `b` also reads `a`'s copy in `crates/a/tests`.
    OwnTestsCopyReadByAnother,
    /// `a`'s copy is in `crates/a/sub/tests`, a `tests` directory below the crate's own.
    NestedTestsCopy,
    /// `helper` depends on `jpdf-arlington` (and still reads its own copy).
    HelperDependsOnArlington,
    /// The read is under `cfg(not(target_os = "redox"))`.
    HostTarget,
    /// The read is under `cfg(feature = "f2")`.
    FeatureInAMode,
    /// `a` enables `helper`'s feature `extra`.
    HelperFeatureEnabled,
    /// The read is under `cfg(panic = "unwind")`.
    PanicUnwind,
    /// The read is under `cfg(not(test))`.
    NotTest,
    /// The example's read is in `src/bin/e.rs`.
    ExampleAsBin,
    /// `crates/a/data/link.txt` is a symlink, not a hard link.
    SymlinkForHardLink,
    /// `helper` has a build script.
    HelperBuildScript,
}

#[cfg(test)]
/// Writes the coverage fixture at `root`, every "Not seen" case of item 10 at once, or with
/// `seen`'s case changed. A workspace of shipped `crates/a` (features `f1`, `f2`, default
/// `f1`) and `crates/b`, and outside the shipped set `tools/arlington` (package
/// `jpdf-arlington`, with `data/tsv/T.tsv`) and `tools/helper` (feature `extra`), which `a`
/// depends on; empty `tools/jpdf-cli`, `apps/web` and `apps/macos`, the scan's other roots.
/// `a` reads an edited and an embedded copy of the TSV in `data/`, a whole copy in its own
/// `tests/` and a hard link to `tools/helper/notes.txt`; `helper` reads a whole copy in its
/// own `data/`; and the TSV itself is read by `a` under `cfg(target_os = "redox")`,
/// `cfg(all(feature = "f2", not(feature = "f1")))`, `cfg(panic = "abort")` and `cfg(test)`,
/// by `a`'s example `examples/e.rs`, and by `helper` under `cfg(feature = "extra")`.
fn coverage_tree(root: &Path, seen: Option<Seen>) {
    use Seen::*;
    let is = |s: Seen| seen == Some(s);
    let _ = std::fs::remove_dir_all(root);
    let write = |f: &str, body: &str| {
        let p = root.join(f);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    };
    for d in ["tools/jpdf-cli", "apps/web", "apps/macos"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    let package = |name: &str| {
        format!("[package]\nname = \"{name}\"\nversion = \"0.0.0\"\nedition = \"2024\"\n")
    };
    write(
        "Cargo.toml",
        "[workspace]\nmembers = [\"crates/a\", \"crates/b\", \"tools/arlington\", \
         \"tools/helper\"]\nresolver = \"3\"\n",
    );
    write("tools/arlington/Cargo.toml", &package("jpdf-arlington"));
    write("tools/arlington/src/lib.rs", "");
    write("tools/arlington/data/tsv/T.tsv", FIXTURE_TSV);

    let helper_deps = if is(HelperDependsOnArlington) {
        "[dependencies]\njpdf-arlington = { path = \"../arlington\" }\n"
    } else {
        ""
    };
    write(
        "tools/helper/Cargo.toml",
        &format!("{}[features]\nextra = []\n{helper_deps}", package("helper")),
    );
    write(
        "tools/helper/src/lib.rs",
        &format!(
            "pub const COPY: &str = include_str!(\"../data/T.tsv\");\n\
             #[cfg(feature = \"extra\")]\npub const EXTRA: &str = {OUTSIDE_READ};\n"
        ),
    );
    write("tools/helper/data/T.tsv", FIXTURE_TSV);
    write("tools/helper/notes.txt", "notes\n");
    if is(HelperBuildScript) {
        write("tools/helper/build.rs", "fn main() {}\n");
    }

    let extra = if is(HelperFeatureEnabled) {
        ", features = [\"extra\"]"
    } else {
        ""
    };
    write(
        "crates/a/Cargo.toml",
        &format!(
            "{}[features]\ndefault = [\"f1\"]\nf1 = []\nf2 = []\n\
             [dependencies]\nhelper = {{ path = \"../../tools/helper\"{extra} }}\n",
            package("a")
        ),
    );
    let edited = if is(EditedCopyWhole) {
        FIXTURE_TSV.to_owned()
    } else {
        format!("{FIXTURE_TSV}B\tboolean\n")
    };
    write("crates/a/data/edited.tsv", &edited);
    let embedded = if is(EmbeddedCopyWhole) {
        FIXTURE_TSV.to_owned()
    } else {
        format!("before\n{FIXTURE_TSV}after\n")
    };
    write("crates/a/data/embedded.txt", &embedded);
    let tests_dir = if is(NestedTestsCopy) {
        "sub/tests"
    } else {
        "tests"
    };
    write(&format!("crates/a/{tests_dir}/T.tsv"), FIXTURE_TSV);
    let link = root.join("crates/a/data/link.txt");
    let notes = root.join("tools/helper/notes.txt");
    if is(SymlinkForHardLink) {
        std::os::unix::fs::symlink(&notes, &link).unwrap();
    } else {
        std::fs::hard_link(&notes, &link).unwrap();
    }
    let cfg = |s: Seen, unseen: &'static str, seen: &'static str| {
        if is(s) { seen } else { unseen }
    };
    let target = cfg(
        HostTarget,
        "target_os = \"redox\"",
        "not(target_os = \"redox\")",
    );
    let features = cfg(
        FeatureInAMode,
        "all(feature = \"f2\", not(feature = \"f1\"))",
        "feature = \"f2\"",
    );
    let panic = cfg(PanicUnwind, "panic = \"abort\"", "panic = \"unwind\"");
    let test = cfg(NotTest, "test", "not(test)");
    write(
        "crates/a/src/lib.rs",
        &format!(
            "pub const EDITED: &str = include_str!(\"../data/edited.tsv\");\n\
             pub const EMBEDDED: &str = include_str!(\"../data/embedded.txt\");\n\
             pub const OWN_TESTS: &str = include_str!(\"../{tests_dir}/T.tsv\");\n\
             pub const LINK: &str = include_str!(\"../data/link.txt\");\n\
             pub use helper::COPY;\n\
             #[cfg({target})]\npub const TARGET: &str = {OUTSIDE_READ};\n\
             #[cfg({features})]\npub const FEATURES: &str = {OUTSIDE_READ};\n\
             #[cfg({panic})]\npub const PROFILE: &str = {OUTSIDE_READ};\n\
             #[cfg({test})]\npub const TEST: &str = {OUTSIDE_READ};\n"
        ),
    );
    let example = if is(ExampleAsBin) {
        "crates/a/src/bin/e.rs"
    } else {
        "crates/a/examples/e.rs"
    };
    write(
        example,
        &format!("fn main() {{\n    let _ = {OUTSIDE_READ};\n}}\n"),
    );

    write("crates/b/Cargo.toml", &package("b"));
    let b = if is(OwnTestsCopyReadByAnother) {
        "pub const B: &str = include_str!(concat!(env!(\"CARGO_MANIFEST_DIR\"), \
         \"/../a/tests/T.tsv\"));\n"
    } else {
        "pub const B: u8 = 1;\n"
    };
    write("crates/b/src/lib.rs", b);

    let out = Command::new(env!("CARGO"))
        .args(["generate-lockfile", "--offline"])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
}

#[cfg(test)]
/// Runs item 10's four checks on the coverage fixture under `name` with `seen`'s case changed:
/// the graph check, the word and blob-id scans (one function) and the compiled check, each on
/// the fixture's own shipped set and vendored TSV. Returns every finding, prefixed with the
/// check that made it and with the fixture's root written `R`, and the compiled check's units.
fn coverage_findings(name: &str, seen: Option<Seen>) -> (Vec<String>, Reads) {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    coverage_tree(&root, seen);
    let root = root.canonicalize().unwrap();
    let r = root.display().to_string();
    let mut all = Vec::new();

    let graph = not_shipped::graph_check(&root, true).unwrap();
    // Positive controls: the graph check reads the fixture's own workspace.
    assert!(
        graph.tree.starts_with("jpdf-arlington v0.0.0"),
        "{}",
        graph.tree
    );
    assert!(
        graph.members.contains("crates/a") && graph.members.contains("tools/helper"),
        "{:?}",
        graph.members
    );
    all.extend(graph.found.iter().map(|f| format!("graph: {f}")));

    let ids = not_shipped::blob_ids(&root.join("tools/arlington/data/tsv"));
    let (files, hits) = not_shipped::shipped_hits(&root, &ids, not_shipped::SCAN_MAX_FILE_BYTES);
    // Positive control: the scan walked the shipped crates.
    assert!(
        files.contains(&root.join("crates/a/src/lib.rs")),
        "{files:#?}"
    );
    all.extend(hits.iter().map(|f| format!("scan: {f}")));

    let packages: Vec<String> = shipped_packages(&root)
        .into_iter()
        .map(|(n, _)| n)
        .collect();
    assert_eq!(packages, ["a", "b"]);
    let reads = shipped_reads(&root, &packages, &root.join("target"), true).unwrap();
    all.extend(reads.findings.iter().map(|f| format!("compiled: {f}")));
    let all = all.iter().map(|f| f.replace(&r, "R")).collect();
    (all, reads)
}

/// Every "Not seen" case of item 10 at once ([`coverage_tree`]): none of the four checks
/// finds anything, while the compiled check saw `a` read each copy and the link in its own
/// directory and `helper` its own copy (so those reads were checked and allowed, not skipped).
#[test]
fn coverage_not_seen_cases_give_no_finding() {
    let (all, reads) = coverage_findings("coverage-not-seen", None);
    assert_eq!(all, Vec::<String>::new());
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("coverage-not-seen")
        .canonicalize()
        .unwrap();
    for f in [
        "crates/a/data/edited.tsv",
        "crates/a/data/embedded.txt",
        "crates/a/tests/T.tsv",
        "crates/a/data/link.txt",
        "tools/helper/data/T.tsv",
    ] {
        let f = root.join(f);
        assert!(
            reads.units.iter().any(|(_, inputs)| inputs.contains(&f)),
            "{} not read",
            f.display()
        );
    }
}

#[cfg(test)]
/// The findings of [`Seen`]'s case, as [`coverage_findings`] writes them. Exhaustive with no
/// wildcard arm, so a new case doesn't compile until its findings are written down.
fn seen_findings(seen: Seen) -> Vec<String> {
    use Seen::*;
    let tsv = "R/tools/arlington/data/tsv/T.tsv";
    let reads = |unit: &str, file: &str, dir: &str| {
        format!(
            "compiled: path+file://R/{dir}#0.0.0 {unit}: reads {file} outside its package R/{dir}"
        )
    };
    let copy = |file: &str| format!("scan: R/{file}: a copy of a vendored TSV");
    let script = "a build script or proc-macro, whose reads dep-info doesn't list";
    match seen {
        EditedCopyWhole => vec![copy("crates/a/data/edited.tsv")],
        EmbeddedCopyWhole => vec![copy("crates/a/data/embedded.txt")],
        OwnTestsCopyReadByAnother => vec![reads("lib", "R/crates/a/tests/T.tsv", "crates/b")],
        NestedTestsCopy => vec![copy("crates/a/sub/tests/T.tsv")],
        HelperDependsOnArlington => vec!["graph: a v0.0.0 (R/crates/a)".to_owned()],
        HostTarget | FeatureInAMode | PanicUnwind | NotTest => vec![reads("lib", tsv, "crates/a")],
        HelperFeatureEnabled => vec![reads("lib", tsv, "tools/helper")],
        ExampleAsBin => vec![reads("bin", tsv, "crates/a")],
        SymlinkForHardLink => vec![
            "scan: R/crates/a/data/link.txt: not a regular file or directory".to_owned(),
            reads("lib", "R/tools/helper/notes.txt", "crates/a"),
        ],
        HelperBuildScript => vec![
            format!("compiled: path+file://R/tools/helper#0.0.0 custom-build: {script}"),
            "compiled: path+file://R/tools/helper#0.0.0: runs a build script, whose reads dep-info \
             doesn't list"
                .to_owned(),
        ],
    }
}

#[cfg(test)]
/// [`coverage_findings`] of `seen`'s neighbour equals [`seen_findings`].
fn assert_seen(seen: Seen) {
    let (all, _) = coverage_findings(&format!("coverage-seen-{seen:?}"), Some(seen));
    assert_eq!(all, seen_findings(seen), "{seen:?}");
}

#[test]
fn coverage_seen_edited_copy_whole() {
    assert_seen(Seen::EditedCopyWhole);
}

#[test]
fn coverage_seen_embedded_copy_whole() {
    assert_seen(Seen::EmbeddedCopyWhole);
}

#[test]
fn coverage_seen_own_tests_copy_read_by_another() {
    assert_seen(Seen::OwnTestsCopyReadByAnother);
}

#[test]
fn coverage_seen_nested_tests_copy() {
    assert_seen(Seen::NestedTestsCopy);
}

#[test]
fn coverage_seen_helper_depends_on_arlington() {
    assert_seen(Seen::HelperDependsOnArlington);
}

#[test]
fn coverage_seen_host_target() {
    assert_seen(Seen::HostTarget);
}

#[test]
fn coverage_seen_feature_in_a_mode() {
    assert_seen(Seen::FeatureInAMode);
}

#[test]
fn coverage_seen_helper_feature_enabled() {
    assert_seen(Seen::HelperFeatureEnabled);
}

#[test]
fn coverage_seen_panic_unwind() {
    assert_seen(Seen::PanicUnwind);
}

#[test]
fn coverage_seen_not_test() {
    assert_seen(Seen::NotTest);
}

#[test]
fn coverage_seen_example_as_bin() {
    assert_seen(Seen::ExampleAsBin);
}

#[test]
fn coverage_seen_symlink_for_hard_link() {
    assert_seen(Seen::SymlinkForHardLink);
}

#[test]
fn coverage_seen_helper_build_script() {
    assert_seen(Seen::HelperBuildScript);
}

#[cfg(test)]
/// [`depinfo_inputs`] as [`unit_inputs`] calls it.
fn depinfo(artifact: &Path) -> Result<BTreeSet<String>, String> {
    depinfo_inputs(
        artifact,
        jpdf_fsio::open_nonblocking,
        MAX_DEPINFO_BYTES,
        &mut 0,
    )
}

#[cfg(test)]
/// A fresh empty directory `name` under `CARGO_TARGET_TMPDIR`.
fn scratch(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The real read path stops one byte past the cap: the handle's offset after the read of a
/// file over it is `max + 1`, so a read of the whole file (`std::fs::read`, a `read_to_end`
/// before the length check) fails here even though it reports the same error.
#[test]
fn depinfo_reads_stop_one_byte_past_the_cap() {
    let d = scratch("shipped-reads-cap");
    let artifact = d.join("libu-1.rmeta");
    std::fs::write(d.join("u-1.d"), format!("x.d: {}", "a".repeat(4995))).unwrap();
    let mut taken = 0;
    let e = depinfo_inputs(&artifact, jpdf_fsio::open_nonblocking, 1000, &mut taken).unwrap_err();
    assert!(e.ends_with("u-1.d: over 1000 bytes"), "{e}");
    assert_eq!(taken, 1001, "read past max + 1");
    // Control: a file of exactly the cap reads whole, through the same path.
    std::fs::write(d.join("u-1.d"), format!("x.d: {}", "a".repeat(995))).unwrap();
    let mut taken = 0;
    let inputs = depinfo_inputs(&artifact, jpdf_fsio::open_nonblocking, 1000, &mut taken).unwrap();
    assert_eq!(inputs, set(&[&"a".repeat(995)]));
    assert_eq!(taken, 1000);
}

/// A FIFO swapped in for the dep-info file after its name was built (here: inside the open)
/// is refused by the check of the opened handle, where the open is non-blocking. A check of
/// the name before the open (`std::fs::metadata`) still sees the regular file and passes.
#[test]
fn a_fifo_swapped_in_before_the_open_is_refused() {
    assert!(jpdf_fsio::OPEN_FLAGS.is_some() || !jpdf_fsio::OPEN_FLAGS_KNOWN);
    if jpdf_fsio::OPEN_FLAGS.is_none() {
        return;
    }
    let d = scratch("shipped-reads-swap");
    let artifact = d.join("libu-1.rmeta");
    let dep = d.join("u-1.d");
    std::fs::write(&dep, "x.d: src/lib.rs\n").unwrap();
    let fifo = d.join("fifo");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    assert!(std::fs::metadata(&dep).unwrap().is_file());
    let mut swapped = false;
    let open = |p: &Path| {
        std::fs::rename(&fifo, p)?;
        swapped = true;
        jpdf_fsio::open_nonblocking(p)
    };
    let e = depinfo_inputs(&artifact, open, MAX_DEPINFO_BYTES, &mut 0).unwrap_err();
    assert!(swapped);
    assert!(e.ends_with("u-1.d: not a regular file"), "{e}");
    // Control: without the swap the same file reads.
    std::fs::remove_file(&dep).unwrap();
    std::fs::write(&dep, "x.d: src/lib.rs\n").unwrap();
    assert_eq!(depinfo(&artifact).unwrap(), set(&["src/lib.rs"]));
}

#[cfg(test)]
/// The files under `dir` (recursively, no symlinks followed) whose name `keep` accepts.
fn files_named(dir: &Path, keep: &dyn Fn(&str) -> bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for e in std::fs::read_dir(dir).unwrap() {
        let e = e.unwrap();
        let ft = e.file_type().unwrap();
        if ft.is_dir() {
            found.extend(files_named(&e.path(), keep));
        } else if e.file_name().to_str().is_some_and(keep) {
            found.push(e.path());
        }
    }
    found
}

#[cfg(test)]
/// The ids of the processes `pgrep` lists for `args` (`-f <pattern>`, `-g <pgid>`).
fn processes(args: &[&str]) -> Vec<u32> {
    let out = Command::new("pgrep").args(args).output().unwrap();
    assert!(
        matches!(out.status.code(), Some(0 | 1)),
        "pgrep failed: {out:?}"
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .split_whitespace()
        .map(|p| p.parse().unwrap())
        .collect()
}

/// A FIFO planted in place of the cached dep-info file of a dirty unit hangs `cargo check`
/// itself: rustc blocks writing its dep-info there, before [`depinfo_inputs`] runs. The
/// check's timeout ends the run with an error and kills cargo's whole process group, rustc
/// included (a kill of cargo alone leaves that rustc blocked).
#[test]
fn a_cargo_run_that_hangs_is_killed_with_its_group() {
    let ws = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shipped-reads-hang");
    fixture(&ws, "pub const A: u8 = 1;\n");
    let target = ws.join("target");
    let shipped = ["shipped".to_owned()];
    let cell = Cell {
        profile: Profile::Dev,
        features: FeatureMode::Default,
        set: PackageSet::Joint,
    };
    check_cells(&ws, &shipped, &target, false, &[cell], CARGO_TIMEOUT).unwrap();
    let cached = files_named(&target, &|n| n.starts_with("shipped-") && n.ends_with(".d"));
    let [d] = cached.as_slice() else {
        panic!("not one cached dep-info file: {cached:#?}")
    };
    std::fs::remove_file(d).unwrap();
    assert!(Command::new("mkfifo").arg(d).status().unwrap().success());
    std::fs::write(ws.join("shipped/src/lib.rs"), "pub const A: u8 = 2;\n").unwrap();

    // The real limit, which only a hang reaches: 240 s.
    assert_eq!(CARGO_TIMEOUT, Duration::from_secs(240));
    let started = Instant::now();
    let timeout = Duration::from_secs(5);
    let r = check_cells(&ws, &shipped, &target, false, &[cell], timeout);
    let elapsed = started.elapsed();
    // Nothing of this run is left, looked at (and killed) before any assertion, so a failing
    // run leaves no blocked rustc behind: no process in the group the error names, and none
    // naming this fixture's own path (its rustc does, in `--out-dir`; another worktree's or
    // target directory's run of this test has another path).
    let pgid = r.as_ref().err().and_then(|e| {
        let n = e.split("process group ").nth(1)?;
        n.split(|c: char| !c.is_ascii_digit())
            .next()?
            .parse::<u32>()
            .ok()
    });
    let path = ws.to_str().unwrap();
    let pattern: String = path
        .chars()
        .flat_map(|c| {
            let meta = !c.is_ascii_alphanumeric() && !"/-_ ".contains(c);
            meta.then_some('\\').into_iter().chain([c])
        })
        .collect();
    let leftovers = || {
        let mut left = processes(&["-f", &pattern]);
        if let Some(g) = pgid {
            left.extend(processes(&["-g", &g.to_string()]));
        }
        left
    };
    let mut left = leftovers();
    for _ in 0..50 {
        if left.is_empty() {
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
        left = leftovers();
    }
    if let Some(g) = pgid.filter(|_| !left.is_empty()) {
        kill_group(g);
    }
    for pid in processes(&["-f", &pattern]).iter().filter(|p| **p > 1) {
        let _ = Command::new("kill")
            .args(["-KILL", &pid.to_string()])
            .status();
    }
    let e = r.unwrap_err();
    assert!(elapsed < Duration::from_secs(60), "{e}");
    assert!(
        e.contains("still running after 5s; killed its process group"),
        "{e}"
    );
    assert!(pgid.is_some_and(|g| g > 1), "{e}");
    assert!(left.is_empty(), "left running: {left:?}");
}
