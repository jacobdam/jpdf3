//! The resolved-graph check and the word and blob-id scans of specs/tooling/arlington.md item
//! 10, callable on any root (ADR 0024, Enforcement 2): `model.rs` runs them on the repository,
//! and `shipped_reads.rs` runs them, with the compiled check, on the coverage fixtures of item
//! 10's "Not seen" clauses.

use std::collections::{BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use jpdf_arlington::sha1;

use crate::shipped_set::{SHIPPED_TOOLS, is_shipped};

/// The path of the package a `cargo tree --prefix none` line names, relative to `root` (`""`
/// for `root` itself), or `None` when the line names no package under `root` (a registry
/// package, or a path under a sibling such as `/rx` for `/r`).
pub fn rel_path<'a>(line: &'a str, root: &str) -> Option<&'a str> {
    line.split_once(&format!("({root}"))
        .and_then(|(_, rest)| rest.split_once(')'))
        .map(|(path, _)| path)
        .and_then(|path| path.strip_prefix('/').or(path.is_empty().then_some("")))
}

/// The workspace members of `cargo tree --workspace --depth 0 --prefix none` output: their
/// paths relative to `root`.
pub fn workspace_members(listing: &str, root: &Path) -> BTreeSet<String> {
    let root = root.display().to_string();
    listing
        .lines()
        .filter_map(|line| rel_path(line, &root))
        .map(str::to_owned)
        .collect()
}

/// The lines of `cargo tree -i jpdf-arlington` output (`--prefix none`) that name a package in the
/// shipped set ([`is_shipped`]): a workspace member (one of `members`, paths relative to `root`)
/// that is under a [`SHIPPED_TOOLS`] directory or not under a `shipped_set::TOOLING_DIRS` one, as
/// the judge classifies members. A directory matches only itself or one below it (`tools/jpdf-cli2`
/// is not `tools/jpdf-cli`). Any other package is not classified: a registry package, or a path
/// package outside the workspace (a shipped member that reaches Arlington through it is printed on
/// its own line).
pub fn shipped_dependents<'a>(
    tree: &'a str,
    root: &Path,
    members: &BTreeSet<String>,
) -> Vec<&'a str> {
    let root = root.display().to_string();
    tree.lines()
        .filter(|line| {
            rel_path(line, &root)
                .filter(|rel| members.contains(*rel))
                .is_some_and(is_shipped)
        })
        .collect()
}

/// What [`graph_check`] read and found.
pub struct Graph {
    /// `cargo tree -i jpdf-arlington` output (`--prefix none`).
    pub tree: String,
    /// The workspace members, by path relative to the root.
    pub members: BTreeSet<String>,
    /// The lines of `tree` that name a package in the shipped set ([`shipped_dependents`]).
    pub found: Vec<String>,
}

/// The resolved-graph check of item 10 on the workspace at `root` (a canonical path, as cargo
/// prints package paths): `cargo tree --workspace --target all --all-features -e normal,build
/// -i jpdf-arlington` and the members from `cargo tree --workspace --depth 0`, both
/// `--offline`, and `--locked` when `locked` (a fixture workspace has no lockfile). `Err` when
/// either run fails or prints something other than UTF-8.
pub fn graph_check(root: &Path, locked: bool) -> Result<Graph, String> {
    let run = |args: &[&str]| -> Result<String, String> {
        let mut cmd = Command::new(env!("CARGO"));
        cmd.args(["tree", "--workspace", "--offline", "--prefix", "none"]);
        if locked {
            cmd.arg("--locked");
        }
        let out = cmd
            .args(args)
            .current_dir(root)
            .output()
            .map_err(|e| format!("running cargo tree: {e}"))?;
        if !out.status.success() {
            return Err(format!("cargo tree {args:?} failed: {out:?}"));
        }
        String::from_utf8(out.stdout).map_err(|e| format!("cargo tree output: {e}"))
    };
    let tree = run(&[
        "--target",
        "all",
        "--all-features",
        "-e",
        "normal,build",
        "-i",
        "jpdf-arlington",
    ])?;
    let members = workspace_members(&run(&["--depth", "0"])?, root);
    let found = shipped_dependents(&tree, root, &members)
        .into_iter()
        .map(str::to_owned)
        .collect();
    Ok(Graph {
        tree,
        members,
        found,
    })
}

/// The git blob ids of the files in `tsv` (the vendored TSV directory of a root), which the
/// blob-id scan looks for.
#[cfg(test)]
pub fn blob_ids(tsv: &Path) -> HashSet<[u8; 20]> {
    jpdf_arlington::read_dir(tsv)
        .unwrap()
        .iter()
        .map(|(_, bytes)| sha1::object_id("blob", bytes))
        .collect()
}

/// The word and blob-id scans of item 10 under `root`: returns the files
/// scanned and the findings ([`shipped_scan`] without its byte count). Scanned: every file under each `crates/*` directory and each
/// [`SHIPPED_TOOLS`] directory (outside its own top-level `tests` and `target`
/// directories, so `build.rs`, `benches/` and data directories count), and under
/// `bindings/`, `apps/web` and `apps/macos` (outside `tests`, `Tests`,
/// `JPDFUITests`, `e2e`, `scripts`, `node_modules`, `dist` and `target` directories).
/// A finding is a file that contains "arlington" in any case or whose git blob id is one of
/// `ids`, any symlink or other non-regular entry (a link could reach the data from inside a
/// scanned tree), and any directory or file that can't be read. Every root except
/// `bindings/` must exist, and so must `tools` above the shipped tools.
///
/// Not seen: an edited or embedded copy of a TSV (only whole-file blob ids are compared),
/// and a path to the data built outside the word match (`include_str!(concat!(…))` naming
/// `tools/` from a shipped crate); the dependency graph check doesn't see those either. The
/// second is what `tests/shipped_reads.rs` checks, from the compiler's dep-info (#225).
pub fn shipped_hits(
    root: &Path,
    ids: &HashSet<[u8; 20]>,
    max_file_bytes: u64,
) -> (Vec<PathBuf>, Vec<String>) {
    let (files, hits, _) = shipped_scan(root, ids, max_file_bytes);
    (files, hits)
}

/// [`shipped_hits`], plus the bytes the scan took from the scanned files' handles, summed over
/// every file (see [`read_scanned`]); `scanned_files_are_read_through_the_cap` checks it.
pub fn shipped_scan(
    root: &Path,
    ids: &HashSet<[u8; 20]>,
    max_file_bytes: u64,
) -> (Vec<PathBuf>, Vec<String>, u64) {
    /// Visits `p` without following symlinks; directories for which `skip` holds aren't
    /// entered.
    fn visit(
        p: &Path,
        skip: &dyn Fn(&Path) -> bool,
        files: &mut Vec<PathBuf>,
        hits: &mut Vec<String>,
    ) {
        let ft = match std::fs::symlink_metadata(p) {
            Ok(m) => m.file_type(),
            Err(e) => return hits.push(format!("{}: {e}", p.display())),
        };
        if ft.is_file() {
            return files.push(p.to_path_buf());
        }
        if !ft.is_dir() {
            return hits.push(format!("{}: not a regular file or directory", p.display()));
        }
        if skip(p) {
            return;
        }
        let entries = match std::fs::read_dir(p) {
            Ok(e) => e,
            Err(e) => return hits.push(format!("{}: {e}", p.display())),
        };
        for e in entries {
            match e {
                Ok(e) => visit(&e.path(), skip, files, hits),
                Err(e) => hits.push(format!("{}: {e}", p.display())),
            }
        }
    }
    let crates = root.join("crates");
    // Only a crate's own top-level `tests` and `target` (a `src/tests/` module ships).
    let crate_skip = |d: &Path| {
        d.parent().and_then(Path::parent) == Some(crates.as_path())
            && d.file_name().is_some_and(|n| n == "tests" || n == "target")
    };
    let tools: Vec<PathBuf> = SHIPPED_TOOLS.iter().map(|t| root.join(t)).collect();
    // The same for a shipped tool, whose own directory is the crate.
    let tool_skip = |d: &Path| {
        d.parent().is_some_and(|p| tools.iter().any(|t| t == p))
            && d.file_name().is_some_and(|n| n == "tests" || n == "target")
    };
    // Playwright's output directories (apps/web/.gitignore), at exactly these paths: a
    // `src/test-results/` module ships.
    let web_output = [
        root.join("apps/web/test-results"),
        root.join("apps/web/playwright-report"),
    ];
    let other_skip = |d: &Path| {
        d.file_name().is_some_and(|n| {
            [
                "tests",
                "Tests",
                "JPDFUITests",
                "e2e",
                "scripts",
                "node_modules",
                "dist",
                "target",
            ]
            .iter()
            .any(|s| n == *s)
        }) || d == web_output[0]
            || d == web_output[1]
    };
    let (mut files, mut hits) = (Vec::new(), Vec::new());
    // Every root, and `apps` above two of them, must be a real directory (not a file, not a
    // symlink), so nothing on the way to a root is followed. A metadata error is reported
    // with the OS error, not as "not a directory".
    let real_dir = |p: &Path, hits: &mut Vec<String>| match std::fs::symlink_metadata(p) {
        Ok(m) if m.is_dir() => true,
        Ok(_) => {
            hits.push(format!(
                "{}: not a directory (symlinks are refused)",
                p.display()
            ));
            false
        }
        Err(e) => {
            hits.push(format!("{}: {e}", p.display()));
            false
        }
    };
    if real_dir(&crates, &mut hits) {
        visit(&crates, &crate_skip, &mut files, &mut hits);
    }
    let bindings = root.join("bindings");
    // Absent is fine; any other metadata error is a finding (through `real_dir`).
    let absent = std::fs::symlink_metadata(&bindings)
        .is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if !absent && real_dir(&bindings, &mut hits) {
        visit(&bindings, &other_skip, &mut files, &mut hits);
    }
    if real_dir(&root.join("tools"), &mut hits) {
        for dir in &tools {
            if real_dir(dir, &mut hits) {
                visit(dir, &tool_skip, &mut files, &mut hits);
            }
        }
    }
    if real_dir(&root.join("apps"), &mut hits) {
        for d in ["apps/web", "apps/macos"] {
            let dir = root.join(d);
            if real_dir(&dir, &mut hits) {
                visit(&dir, &other_skip, &mut files, &mut hits);
            }
        }
    }
    let mut taken = 0;
    for f in &files {
        match read_scanned(f, max_file_bytes, &mut taken) {
            Ok(b) => {
                if String::from_utf8_lossy(&b)
                    .to_lowercase()
                    .contains("arlington")
                {
                    hits.push(format!("{}: names Arlington", f.display()));
                }
                if ids.contains(&sha1::object_id("blob", &b)) {
                    hits.push(format!("{}: a copy of a vendored TSV", f.display()));
                }
            }
            Err(e) => hits.push(format!("{}: {e}", f.display())),
        }
    }
    (files, hits, taken)
}

/// Reads a scanned file: a non-blocking open where `jpdf_fsio::OPEN_FLAGS` is set (there a
/// FIFO swapped in after the walk can't block it), the opened handle must be a regular file,
/// and a file over `max` bytes is an error, read no further than `max + 1` bytes. Adds to
/// `taken` how far the handle's offset moved during the read: the bytes the OS handed out,
/// whatever reads or buffers above the handle took them, so a read ahead past the cap shows.
pub fn read_scanned(f: &Path, max: u64, taken: &mut u64) -> std::io::Result<Vec<u8>> {
    use std::io::Seek as _;
    let file = jpdf_fsio::open_nonblocking(f)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::Error::other("not a regular file"));
    }
    let got = read_capped(&file, max);
    *taken = taken.saturating_add((&file).stream_position()?);
    got
}

/// Reads `r` to the end, but never more than `max + 1` bytes; more than `max` is an error.
pub fn read_capped(r: impl std::io::Read, max: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read as _;
    let mut b = Vec::new();
    r.take(max.saturating_add(1)).read_to_end(&mut b)?;
    if u64::try_from(b.len()).unwrap_or(u64::MAX) > max {
        return Err(std::io::Error::other(format!("over {max} bytes")));
    }
    Ok(b)
}

/// The per-file read cap of the real scan (no shipped file comes near it).
pub const SCAN_MAX_FILE_BYTES: u64 = 64 << 20;
