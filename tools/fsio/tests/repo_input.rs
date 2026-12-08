//! specs/tooling/fsio.md "Tests", repository inputs (ADR 0044 Verification): every tree is a
//! scratch tree of harmless stand-ins. Unix only; on a unix target without a no-link open
//! (`NO_LINK_FLAGS` or `OPEN_FLAGS` is `None`) the tests that read return at once, and the
//! portable `unsupported_targets_refuse` in `src/repo.rs` checks the refusal there.
#![forbid(unsafe_code)]
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;
use std::time::Duration;

use jpdf_fsio::{NoLinkFlags, ReadError, ReadErrorKind, read_repo_input};

const REL: &str = "tools/corpus/manifests/regress.tsv";

/// A scratch directory under the canonical temporary directory (on macOS `/tmp` and
/// `/var/folders` are reached through links, which the read refuses by design).
fn scratch(name: &str) -> std::io::Result<PathBuf> {
    let dir = std::env::temp_dir()
        .canonicalize()?
        .join(format!("fsio-repo-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

/// A checkout stand-in at `<dir>/<name>` holding `REL` with `bytes`.
fn tree(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let root = dir.join(name);
    fs::create_dir_all(root.join("tools/corpus/manifests"))?;
    fs::write(root.join(REL), bytes)?;
    Ok(root)
}

fn read(root: &Path, rel: &str) -> Result<Vec<u8>, ReadError> {
    read_repo_input(root, Path::new(rel), 1 << 20).map(|i| i.bytes().to_vec())
}

fn is_link(r: &Result<Vec<u8>, ReadError>) -> bool {
    matches!(
        r,
        Err(ReadError {
            kind: ReadErrorKind::Link { .. },
            ..
        })
    )
}

/// Whether this target has the no-link open; the tests that read return early where it hasn't.
fn supported() -> bool {
    jpdf_fsio::NO_LINK_FLAGS.is_some() && jpdf_fsio::OPEN_FLAGS.is_some()
}

/// A directory on the path with search but no read permission (mode 0311) doesn't stop the
/// read, as it doesn't stop a plain open (on Linux the walk opens directories with `O_PATH`).
/// Root ignores the mode, so there the test can't fail.
#[test]
fn a_search_only_directory_is_passed() {
    if !supported() {
        return;
    }
    use std::os::unix::fs::PermissionsExt;
    let d = scratch("search-only").unwrap();
    let root = tree(&d, "root", b"original").unwrap();
    let dir = root.join("tools/corpus");
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o311)).unwrap();
    let got = read(&root, REL);
    // A link below the search-only directory is still refused.
    fs::remove_file(root.join(REL)).unwrap();
    symlink("other.tsv", root.join(REL)).unwrap();
    let linked = read(&root, REL);
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(got.unwrap(), b"original");
    assert!(is_link(&linked), "{linked:?}");
    fs::remove_dir_all(&d).unwrap();
}

/// The values are known on the targets CI and the owner's machine run, and are the ones of
/// their `<fcntl.h>` and `<errno.h>` (ADR 0044: reviewed against the headers).
#[test]
fn no_link_flags_are_known_on_ci_targets() {
    let want = if cfg!(target_os = "macos") {
        Some(NoLinkFlags::Any {
            nofollow_any: 0x2000_0000,
            eloop: 62,
            enotdir: 20,
        })
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some(NoLinkFlags::Walk {
            path: 0o10_000_000,
            directory: 0x10000,
            nofollow: 0x20000,
            eloop: 40,
            enotdir: 20,
        })
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some(NoLinkFlags::Walk {
            path: 0o10_000_000,
            directory: 0x4000,
            nofollow: 0x8000,
            eloop: 40,
            enotdir: 20,
        })
    } else {
        return;
    };
    assert_eq!(jpdf_fsio::NO_LINK_FLAGS, want);
    assert!(jpdf_fsio::OPEN_FLAGS.is_some());
}

/// A plain tree reads; its path and bytes come back; the cap is inclusive.
#[test]
fn a_tree_without_links_reads() {
    if !supported() {
        return;
    }
    let d = scratch("plain").unwrap();
    let root = tree(&d, "root", b"0123456789").unwrap();
    let input = read_repo_input(&root, Path::new(REL), 10).unwrap();
    assert_eq!(input.bytes(), b"0123456789");
    assert_eq!(input.path(), Path::new(REL));
    match read_repo_input(&root, Path::new(REL), 9) {
        Err(ReadError {
            kind: ReadErrorKind::TooLarge(9),
            path,
        }) => assert_eq!(path, root.join(REL)),
        other => panic!("{other:?}"),
    }
    // Names that start with a dot are plain names: only `.` and `..` themselves are refused.
    fs::create_dir_all(root.join("tools/.hidden")).unwrap();
    fs::write(root.join("tools/.hidden/..x.tsv"), b"dotted").unwrap();
    assert_eq!(read(&root, "tools/.hidden/..x.tsv").unwrap(), b"dotted");
    // The same in the root: a checkout under a directory whose name starts with dots.
    let dotted = tree(&d.join(".checkout"), "..root", b"under dots").unwrap();
    assert_eq!(read(&dotted, REL).unwrap(), b"under dots");
    let e = read(&root, "tools/corpus/manifests/missing.tsv").unwrap_err();
    assert!(
        matches!(&e.kind, ReadErrorKind::Io(io) if io.kind() == std::io::ErrorKind::NotFound),
        "{e}"
    );
    fs::remove_dir_all(&d).unwrap();
}

/// A symbolic link at each component of the path, below the root and at the root, makes the
/// read fail even though the link leads to a tree of the same shape; the error names the path
/// and holds none of the bytes.
#[test]
fn a_link_at_any_component_is_refused() {
    if !supported() {
        return;
    }
    let d = scratch("links").unwrap();
    let elsewhere = tree(&d, "elsewhere", b"STAND-IN BYTES").unwrap();
    let parts = ["tools", "tools/corpus", "tools/corpus/manifests", REL];
    for (i, part) in parts.iter().enumerate() {
        let root = tree(&d, &format!("root{i}"), b"original").unwrap();
        let at = root.join(part);
        if at.is_dir() {
            fs::remove_dir_all(&at).unwrap();
        } else {
            fs::remove_file(&at).unwrap();
        }
        symlink(elsewhere.join(part), &at).unwrap();
        let got = read(&root, REL);
        assert!(is_link(&got), "{part}: {got:?}");
        let msg = got.unwrap_err().to_string();
        assert!(
            msg.starts_with(&root.join(REL).display().to_string()),
            "{msg}"
        );
        assert!(!msg.contains("STAND-IN"), "{msg}");
        assert!(!msg.contains("real path"), "the root itself is real: {msg}");
    }
    // A link at the last component that names a file of the same directory.
    let root = tree(&d, "sibling", b"original").unwrap();
    let dir = root.join("tools/corpus/manifests");
    fs::write(dir.join("other.tsv"), b"other").unwrap();
    fs::remove_file(root.join(REL)).unwrap();
    symlink("other.tsv", root.join(REL)).unwrap();
    assert!(is_link(&read(&root, REL)));
    fs::remove_dir_all(&d).unwrap();
}

/// A checkout reached through a linked directory is refused, and the error names its real
/// path; the same tree under that real path reads.
#[test]
fn a_tree_under_a_linked_directory_is_refused() {
    if !supported() {
        return;
    }
    let d = scratch("under").unwrap();
    let real = tree(&d, "real", b"original").unwrap();
    symlink(&d, d.join("via")).unwrap();
    let through = d.join("via/real");
    let got = read(&through, REL);
    match &got {
        Err(ReadError {
            kind: ReadErrorKind::Link { real_root: Some(r) },
            ..
        }) => assert_eq!(r, &real),
        other => panic!("{other:?}"),
    }
    let msg = got.unwrap_err().to_string();
    assert!(
        msg.contains(&format!("use its real path {}", real.display())),
        "{msg}"
    );
    assert_eq!(read(&real, REL).unwrap(), b"original");
    fs::remove_dir_all(&d).unwrap();
}

/// A hard link (a second name for the file) is refused from the handle, whichever name is
/// read; with the second name removed the file reads again.
#[test]
fn a_hard_link_is_refused() {
    if !supported() {
        return;
    }
    let d = scratch("hard").unwrap();
    let root = tree(&d, "root", b"original").unwrap();
    fs::hard_link(root.join(REL), d.join("second-name")).unwrap();
    match read(&root, REL) {
        Err(ReadError {
            kind: ReadErrorKind::HardLinked(2),
            ..
        }) => {}
        other => panic!("{other:?}"),
    }
    fs::remove_file(d.join("second-name")).unwrap();
    assert_eq!(read(&root, REL).unwrap(), b"original");
    fs::remove_dir_all(&d).unwrap();
}

/// A directory and a FIFO at the input are refused from the opened handle; the FIFO, with no
/// writer, doesn't block the open.
#[test]
fn a_directory_or_a_fifo_is_refused() {
    if !supported() {
        return;
    }
    let d = scratch("types").unwrap();
    let root = tree(&d, "root", b"original").unwrap();
    fs::create_dir(root.join("tools/corpus/manifests/dir.tsv")).unwrap();
    let fifo = root.join("tools/corpus/manifests/fifo.tsv");
    assert!(
        Command::new("mkfifo")
            .arg(&fifo)
            .status()
            .unwrap()
            .success()
    );
    for rel in [
        "tools/corpus/manifests/dir.tsv",
        "tools/corpus/manifests/fifo.tsv",
    ] {
        let (tx, rx) = mpsc::channel();
        let r = root.clone();
        std::thread::spawn(move || {
            let _ = tx.send(read(&r, rel).map_err(|e| e.kind));
        });
        let got = rx
            .recv_timeout(Duration::from_secs(30))
            .unwrap_or_else(|_| panic!("{rel}: the read blocked"));
        assert!(
            matches!(got, Err(ReadErrorKind::NotRegular)),
            "{rel}: {got:?}"
        );
    }
    fs::remove_dir_all(&d).unwrap();
}

/// The root must be absolute and plain, the repository path relative and plain: no `..` can
/// move either, whatever the disk holds.
#[test]
fn paths_with_dots_are_refused() {
    if !supported() {
        return;
    }
    let d = scratch("dots").unwrap();
    let root = tree(&d, "root", b"original").unwrap();
    let cases = [
        (PathBuf::from("relative/root"), REL),
        (root.join("tools/.."), REL),
        (root.join("tools/../tools"), "corpus/manifests/regress.tsv"),
        (root.clone(), "tools/../tools/corpus/manifests/regress.tsv"),
        (root.clone(), "./tools/corpus/manifests/regress.tsv"),
        (root.join("tools/./corpus"), "manifests/regress.tsv"),
        (root.join("."), REL),
        (root.clone(), "tools/./corpus/manifests/regress.tsv"),
        (root.clone(), "tools/corpus/manifests/regress.tsv/."),
        (root.clone(), "/etc/hosts"),
        (root.clone(), ""),
    ];
    for (r, rel) in cases {
        let got = read(&r, rel);
        assert!(
            matches!(
                got,
                Err(ReadError {
                    kind: ReadErrorKind::BadPath(_),
                    ..
                })
            ),
            "{} {rel:?}: {got:?}",
            r.display()
        );
    }
    fs::remove_dir_all(&d).unwrap();
}

/// ADR 0044 Enforcement 1: `read_repo_input` is the only constructor of `RepoInput`. Its fields
/// are private, so only code in this crate can build one, and a caller outside it reaches only
/// what the crate exports: the public lines of `lib.rs`, the inherent methods and associated
/// items of the exported types, and their trait impls. This over-read of `src/` (P15) pins
/// every line of `lib.rs` that starts with `pub`, every line in `src/` that declares a function,
/// a `const` or a `static`, by its exact text; refuses type aliases, macros and trait impls for
/// the type; and counts the struct literals (one, in `read_with`, and no `Self {`). A new or
/// changed item fails it until the list here is updated, which a reviewer then checks.
#[test]
fn repo_input_has_one_constructor() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut got = Vec::new();
    let mut names: Vec<_> = fs::read_dir(&src)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, ["lib.rs", "repo.rs"], "no other source file");
    for name in &names {
        let text = fs::read_to_string(src.join(name)).unwrap();
        for line in text.lines().map(str::trim) {
            if line.starts_with("//") {
                continue;
            }
            assert!(
                !line.contains("macro_rules") && !line.contains("include!"),
                "{line}"
            );
            // `'static` is a lifetime, not an item.
            let plain = line.replace("'static", "");
            let words = plain.split(|c: char| !(c.is_alphanumeric() || c == '_'));
            if words
                .clone()
                .any(|w| ["fn", "const", "static"].contains(&w))
                || (*name == "lib.rs" && line.starts_with("pub"))
            {
                got.push(format!("{name}: {line}"));
            }
            if words.clone().any(|w| w == "type") {
                panic!("no type alias in {name}: {line}");
            }
        }
    }
    let want = [
        "lib.rs: pub use repo::{NO_LINK_FLAGS, NoLinkFlags, ReadError, ReadErrorKind, RepoInput, read_repo_input};",
        "lib.rs: pub const OPEN_FLAGS: Option<i32> = if cfg!(target_os = \"macos\") {",
        "lib.rs: pub fn open_nonblocking(path: &Path) -> io::Result<File> {",
        "repo.rs: pub const NO_LINK_FLAGS: Option<NoLinkFlags> = if cfg!(target_os = \"macos\") {",
        "repo.rs: pub fn path(&self) -> &Path {",
        "repo.rs: pub fn bytes(&self) -> &[u8] {",
        "repo.rs: fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {",
        "repo.rs: fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {",
        "repo.rs: pub fn read_repo_input(root: &Path, rel: &Path, cap: u64) -> Result<RepoInput, ReadError> {",
        "repo.rs: pub(crate) fn read_with(",
        "repo.rs: fn read_capped(r: impl Read, cap: u64) -> io::Result<Option<Vec<u8>>> {",
        "repo.rs: fn has_dot_segment(path: &Path) -> bool {",
        "repo.rs: fn plain_or_root(c: Component<'_>) -> bool {",
        "repo.rs: fn link_count(meta: &std::fs::Metadata) -> u64 {",
        "repo.rs: fn link_count(_: &std::fs::Metadata) -> u64 {",
        "repo.rs: fn file_id(meta: &std::fs::Metadata) -> (u64, u64) {",
        "repo.rs: fn file_id(_: &std::fs::Metadata) -> (u64, u64) {",
        "repo.rs: const UNSUPPORTED: &str =",
        "repo.rs: fn open_no_links(path: &Path, after_dir: &mut dyn FnMut(&Path)) -> Result<File, Open> {",
        "repo.rs: fn open_no_links(_: &Path, _: &mut dyn FnMut(&Path)) -> Result<File, Open> {",
        "repo.rs: fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {",
        "repo.rs: fn the_read_stops_one_byte_past_the_cap() {",
        "repo.rs: fn unsupported_targets_refuse() {",
        "repo.rs: fn tree(name: &str) -> io::Result<PathBuf> {",
        "repo.rs: fn read(root: &Path, opened: &dyn Fn(), checked: &dyn Fn()) -> (String, bool) {",
        "repo.rs: fn a_name_changed_before_the_second_open_is_refused_unread() {",
        "repo.rs: fn a_directory_swapped_after_its_open_is_not_followed() {",
    ];
    assert_eq!(got, want, "the functions of tools/fsio/src");
    let code = fs::read_to_string(src.join("repo.rs")).unwrap();
    let def = code.split("pub struct RepoInput {").nth(1).unwrap();
    let fields = def.split('}').next().unwrap();
    assert!(!fields.contains("pub"), "private fields: {fields}");
    let before = code.split("pub struct RepoInput {").next().unwrap();
    // Every attribute line right above the struct: exactly the one derive.
    let attrs: Vec<&str> = before
        .lines()
        .rev()
        .map(str::trim)
        .skip_while(|l| l.is_empty())
        .take_while(|l| l.starts_with("#[") || l.starts_with("///"))
        .filter(|l| l.starts_with("#["))
        .collect();
    assert_eq!(attrs, ["#[derive(Debug)]"], "the attributes of RepoInput");
    assert!(!code.contains("cfg_attr"), "no cfg_attr in src/repo.rs");
    let derive = before
        .lines()
        .rev()
        .find(|l| l.contains("#[derive"))
        .unwrap();
    assert_eq!(derive.trim(), "#[derive(Debug)]");
    assert!(
        !code.contains("for RepoInput"),
        "no trait impl for RepoInput"
    );
    let code: String = code
        .lines()
        .filter(|l| !l.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(code.matches("pub struct RepoInput {").count(), 1);
    assert_eq!(code.matches("impl RepoInput {").count(), 1);
    assert_eq!(
        code.matches("Ok(RepoInput {").count(),
        1,
        "the literal in read_with"
    );
    assert_eq!(code.matches("RepoInput {").count(), 3, "no other literal");
    assert!(!code.contains("Self {"), "no literal through Self");
}
