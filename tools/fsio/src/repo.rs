//! Repository inputs under P29 (docs/adr/0044-a-tool-opens-its-repository-inputs-without-following-links.md,
//! specs/tooling/fsio.md "Repository inputs"): a file of the checkout a development tool reads
//! is opened with no symbolic link at any component of its absolute path, in one open (macOS)
//! or a walk from `/` of opens each relative to the directory opened before it (Linux), and
//! checked from the opened handle. Nothing is checked by name first.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

/// The per-target values the no-link open needs, from the target's `<fcntl.h>` and
/// `<errno.h>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoLinkFlags {
    /// macOS: one `open(2)` with `O_NOFOLLOW_ANY` fails with `ELOOP` when any component of the
    /// path is a symlink.
    Any {
        nofollow_any: i32,
        eloop: i32,
        enotdir: i32,
    },
    /// Linux: a walk from `/`, each directory opened with `O_PATH | O_DIRECTORY | O_NOFOLLOW`
    /// (search permission is enough, as for a plain open) and the last component with
    /// `O_NOFOLLOW`, each relative to the directory before it through
    /// `/proc/self/fd/<fd>/<name>`. Linux reports a symlink opened with
    /// `O_DIRECTORY | O_NOFOLLOW` as `ENOTDIR`, and one opened with `O_NOFOLLOW` as `ELOOP`.
    Walk {
        path: i32,
        directory: i32,
        nofollow: i32,
        eloop: i32,
        enotdir: i32,
    },
}

/// The no-link open's values for this target, or `None` where they are not known (a read
/// then fails with [`ReadErrorKind::Unsupported`]).
///
/// - macOS: `O_NOFOLLOW_ANY` 0x20000000, `ELOOP` 62, `ENOTDIR` 20.
/// - Linux x86, x86_64, riscv64 and s390x (the generic `<asm-generic/fcntl.h>`):
///   `O_DIRECTORY` 0o200000, `O_NOFOLLOW` 0o400000; arm, aarch64 and powerpc64 (their own
///   `<asm/fcntl.h>`): `O_DIRECTORY` 0o40000, `O_NOFOLLOW` 0o100000; `O_PATH` 0o10000000,
///   `ELOOP` 40 and `ENOTDIR` 20 on all of them. mips, sparc, alpha and parisc differ and get `None`, as in
///   [`crate::OPEN_FLAGS`].
pub const NO_LINK_FLAGS: Option<NoLinkFlags> = if cfg!(target_os = "macos") {
    Some(NoLinkFlags::Any {
        nofollow_any: 0x2000_0000,
        eloop: 62,
        enotdir: 20,
    })
} else if cfg!(all(
    target_os = "linux",
    any(
        target_arch = "x86_64",
        target_arch = "x86",
        target_arch = "riscv64",
        target_arch = "s390x"
    )
)) {
    Some(NoLinkFlags::Walk {
        path: 0o10_000_000,
        directory: 0o200_000,
        nofollow: 0o400_000,
        eloop: 40,
        enotdir: 20,
    })
} else if cfg!(all(
    target_os = "linux",
    any(
        target_arch = "aarch64",
        target_arch = "arm",
        target_arch = "powerpc64"
    )
)) {
    Some(NoLinkFlags::Walk {
        path: 0o10_000_000,
        directory: 0o40_000,
        nofollow: 0o100_000,
        eloop: 40,
        enotdir: 20,
    })
} else {
    None
};

/// The bytes of a repository input and the repository path they came from. The only way to
/// make one is [`read_repo_input`], so code that takes a `RepoInput` parses only bytes read
/// under P29 (ADR 0044 Enforcement 1).
#[derive(Debug)]
pub struct RepoInput {
    rel: PathBuf,
    bytes: Vec<u8>,
}

impl RepoInput {
    /// The path relative to the repository root, as the caller named it.
    pub fn path(&self) -> &Path {
        &self.rel
    }

    /// The file's bytes (at most the cap the caller gave).
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }
}

/// A refused or failed read of a repository input.
#[derive(Debug)]
pub struct ReadError {
    /// The absolute path that was read (root joined with the repository path).
    pub path: PathBuf,
    pub kind: ReadErrorKind,
}

/// Why a read failed. None of them holds bytes of the file.
#[derive(Debug)]
pub enum ReadErrorKind {
    /// The root is not absolute and plain (only `/` and names), or the repository path is not
    /// relative and plain (only names, at least one).
    BadPath(&'static str),
    /// A component of the absolute path is a symbolic link (or not a directory). `real_root` is
    /// the root's canonical path when it differs from the root (a checkout reached through a
    /// linked directory).
    Link { real_root: Option<PathBuf> },
    /// The opened file is not a regular file (a directory, a FIFO, a device).
    NotRegular,
    /// The opened file has this many hard links; a checkout's files have one.
    HardLinked(u64),
    /// The file holds more than this many bytes (the caller's cap).
    TooLarge(u64),
    /// This target has no no-link open (no flag values, or no `/proc/self/fd`).
    Unsupported(&'static str),
    /// Any other open or read error, unchanged.
    Io(io::Error),
}

impl fmt::Display for ReadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: ", self.path.display())?;
        match &self.kind {
            ReadErrorKind::BadPath(why) => write!(f, "{why}"),
            ReadErrorKind::Link { real_root } => {
                write!(
                    f,
                    "a component of the path is a symbolic link or not a directory \
                     (repository inputs are read with no link on their path, ADR 0044)"
                )?;
                match real_root {
                    Some(real) => write!(
                        f,
                        "; the checkout is reached through a link: use its real path {}",
                        real.display()
                    ),
                    None => Ok(()),
                }
            }
            ReadErrorKind::NotRegular => write!(f, "not a regular file"),
            ReadErrorKind::HardLinked(n) => {
                write!(f, "has {n} hard links (a repository input has one)")
            }
            ReadErrorKind::TooLarge(cap) => write!(f, "file is larger than {cap} bytes"),
            ReadErrorKind::Unsupported(why) => write!(f, "{why}"),
            ReadErrorKind::Io(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for ReadError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match &self.kind {
            ReadErrorKind::Io(e) => Some(e),
            _ => None,
        }
    }
}

/// Reads the repository input `root/rel` under P29: opened with no symbolic link at any
/// component of its absolute path (the root and the directories above it included), with
/// [`crate::OPEN_FLAGS`], then refused from the opened handle unless it is a regular file with
/// exactly one link, and read up to `cap` bytes (`cap + 1` refuses it).
///
/// `root` must be absolute with no `.` or `..` component (take it lexically from the crate
/// path); `rel` must be relative with only plain names.
pub fn read_repo_input(root: &Path, rel: &Path, cap: u64) -> Result<RepoInput, ReadError> {
    read_with(root, rel, cap, &mut |_| {})
}

/// [`read_repo_input`], calling `after_dir` with each directory's absolute path right after
/// the Linux walk opened it (the swap test's hook; never called on macOS).
pub(crate) fn read_with(
    root: &Path,
    rel: &Path,
    cap: u64,
    after_dir: &mut dyn FnMut(&Path),
) -> Result<RepoInput, ReadError> {
    let path = root.join(rel);
    let fail = |kind| ReadError {
        path: path.clone(),
        kind,
    };
    if !root.is_absolute() || !root.components().all(plain_or_root) || has_dot_segment(root) {
        return Err(fail(ReadErrorKind::BadPath(
            "the repository root must be absolute with no . or .. component",
        )));
    }
    if rel.as_os_str().is_empty()
        || !rel.components().all(|c| matches!(c, Component::Normal(_)))
        || has_dot_segment(rel)
    {
        return Err(fail(ReadErrorKind::BadPath(
            "a repository path must be relative, with only names",
        )));
    }
    let file = open_no_links(&path, after_dir).map_err(|e| {
        fail(match e {
            Open::Link => ReadErrorKind::Link {
                real_root: root.canonicalize().ok().filter(|r| r != root),
            },
            Open::Unsupported(why) => ReadErrorKind::Unsupported(why),
            Open::Io(e) => ReadErrorKind::Io(e),
        })
    })?;
    let meta = file.metadata().map_err(|e| fail(ReadErrorKind::Io(e)))?;
    if !meta.is_file() {
        return Err(fail(ReadErrorKind::NotRegular));
    }
    let links = link_count(&meta);
    if links != 1 {
        return Err(fail(ReadErrorKind::HardLinked(links)));
    }
    let bytes = read_capped(file, cap)
        .map_err(|e| fail(ReadErrorKind::Io(e)))?
        .ok_or_else(|| fail(ReadErrorKind::TooLarge(cap)))?;
    Ok(RepoInput {
        rel: rel.to_path_buf(),
        bytes,
    })
}

/// Reads at most `cap + 1` bytes from `r`: `None` when it holds more than `cap`.
fn read_capped(r: impl Read, cap: u64) -> io::Result<Option<Vec<u8>>> {
    let mut bytes = Vec::new();
    r.take(cap.saturating_add(1)).read_to_end(&mut bytes)?;
    Ok((u64::try_from(bytes.len()).unwrap_or(u64::MAX) <= cap).then_some(bytes))
}

/// Whether a `/`-separated segment of the path's own bytes is `.` or `..`: `Path::components`
/// drops a `.` after the first component (`a/./b`, a trailing `/.`), so the check reads the
/// bytes too.
fn has_dot_segment(path: &Path) -> bool {
    path.as_os_str()
        .as_encoded_bytes()
        .split(|&b| b == b'/')
        .any(|seg| seg == b"." || seg == b"..")
}

fn plain_or_root(c: Component<'_>) -> bool {
    matches!(c, Component::RootDir | Component::Normal(_))
}

#[cfg(unix)]
fn link_count(meta: &std::fs::Metadata) -> u64 {
    std::os::unix::fs::MetadataExt::nlink(meta)
}

#[cfg(not(unix))]
fn link_count(_: &std::fs::Metadata) -> u64 {
    1
}

enum Open {
    Link,
    Unsupported(&'static str),
    Io(io::Error),
}

#[cfg(unix)]
fn open_no_links(path: &Path, after_dir: &mut dyn FnMut(&Path)) -> Result<File, Open> {
    use std::fs::OpenOptions;
    use std::os::unix::fs::OpenOptionsExt;
    let (Some(no_link), Some(nonblock)) = (NO_LINK_FLAGS, crate::OPEN_FLAGS) else {
        return Err(Open::Unsupported(
            "this target has no no-link open (ADR 0044: macOS and the listed Linux architectures)",
        ));
    };
    let classify = |e: io::Error, link_errors: &[i32]| match e.raw_os_error() {
        Some(code) if link_errors.contains(&code) => Open::Link,
        _ => Open::Io(e),
    };
    match no_link {
        NoLinkFlags::Any {
            nofollow_any,
            eloop,
            enotdir,
        } => OpenOptions::new()
            .read(true)
            .custom_flags(nofollow_any | nonblock)
            .open(path)
            .map_err(|e| classify(e, &[eloop, enotdir])),
        NoLinkFlags::Walk {
            path: o_path,
            directory,
            nofollow,
            eloop,
            enotdir,
        } => {
            use std::os::fd::AsRawFd;
            let fds = Path::new("/proc/self/fd");
            let names: Vec<&std::ffi::OsStr> = path
                .components()
                .filter_map(|c| match c {
                    Component::Normal(n) => Some(n),
                    _ => None,
                })
                .collect();
            let Some((last, dirs)) = names.split_last() else {
                return Err(Open::Io(io::Error::other("no file name")));
            };
            let mut dir = OpenOptions::new()
                .read(true)
                .custom_flags(o_path | directory)
                .open("/")
                .map_err(Open::Io)?;
            if !fds.join(dir.as_raw_fd().to_string()).is_dir() {
                return Err(Open::Unsupported(
                    "/proc/self/fd is not available (ADR 0044's Linux walk needs it)",
                ));
            }
            let mut prefix = PathBuf::from("/");
            for name in dirs {
                let at = fds.join(dir.as_raw_fd().to_string()).join(name);
                dir = OpenOptions::new()
                    .read(true)
                    .custom_flags(o_path | directory | nofollow)
                    .open(&at)
                    .map_err(|e| classify(e, &[eloop, enotdir]))?;
                prefix.push(name);
                after_dir(&prefix);
            }
            let at = fds.join(dir.as_raw_fd().to_string()).join(last);
            OpenOptions::new()
                .read(true)
                .custom_flags(nofollow | nonblock)
                .open(&at)
                .map_err(|e| classify(e, &[eloop]))
        }
    }
}

#[cfg(not(unix))]
fn open_no_links(_: &Path, _: &mut dyn FnMut(&Path)) -> Result<File, Open> {
    Err(Open::Unsupported(
        "this target has no no-link open (ADR 0044: macOS and the listed Linux architectures)",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A reader of `left` bytes that counts what it hands out. Finite, so a read with no
    /// bound (the mutant) ends at once and fails the count instead of growing without end.
    struct Counted {
        left: u64,
        given: u64,
    }

    impl Read for Counted {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = buf
                .len()
                .min(usize::try_from(self.left).unwrap_or(usize::MAX));
            buf.iter_mut().take(n).for_each(|b| *b = b'x');
            let n64 = u64::try_from(n).unwrap_or(u64::MAX);
            self.left = self.left.saturating_sub(n64);
            self.given = self.given.saturating_add(n64);
            Ok(n)
        }
    }

    /// The read stops at `cap + 1` bytes of a longer input, never reading the rest (the bound, not only the
    /// final length check); exactly `cap` bytes are kept.
    #[test]
    fn the_read_stops_one_byte_past_the_cap() {
        for cap in [0, 1, 10, 100_000] {
            let mut src = Counted {
                left: cap + 4096,
                given: 0,
            };
            assert_eq!(read_capped(&mut src, cap).unwrap(), None, "{cap}");
            assert_eq!(src.given, cap + 1, "{cap}");
            let exact = vec![b'y'; usize::try_from(cap).unwrap()];
            assert_eq!(read_capped(&exact[..], cap).unwrap(), Some(exact.clone()));
        }
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_tests {
    use super::*;
    use std::fs;

    /// ADR 0044 Verification: each directory the walk has already opened is replaced, right
    /// after its open, by a link to a stand-in tree holding other bytes; the walk then goes on
    /// relative to the directory it opened, so the read returns the original bytes.
    #[test]
    fn a_directory_swapped_after_its_open_is_not_followed() {
        let base = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("fsio-swap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let rel = Path::new("tools/corpus/manifests/regress.tsv");
        let chain = ["", "tools", "tools/corpus", "tools/corpus/manifests"];
        for (i, swapped) in chain.iter().enumerate() {
            let root = base.join(format!("t{i}/root"));
            let stand_in = base.join(format!("t{i}/stand-in"));
            for (dir, bytes) in [(&root, b"original"), (&stand_in, b"stand-in")] {
                fs::create_dir_all(dir.join("tools/corpus/manifests")).unwrap();
                fs::write(dir.join(rel), bytes).unwrap();
            }
            // `join("")` would add a trailing `/`, which `symlink` refuses.
            let under = |dir: &Path| match *swapped {
                "" => dir.to_path_buf(),
                s => dir.join(s),
            };
            let (target, replacement) = (under(&root), under(&stand_in));
            let moved = base.join(format!("t{i}/moved"));
            let mut seen = Vec::new();
            let got = read_with(&root, rel, 100, &mut |p| {
                seen.push(p.to_path_buf());
                if p == target {
                    fs::rename(&target, &moved).unwrap();
                    std::os::unix::fs::symlink(&replacement, &target).unwrap();
                }
            });
            assert!(seen.contains(&target), "{swapped:?}: {seen:?}");
            assert!(
                fs::symlink_metadata(&target).unwrap().is_symlink(),
                "{swapped:?}: the swap happened"
            );
            match got {
                Ok(input) => assert_eq!(input.bytes(), b"original", "{swapped:?}"),
                Err(e) => panic!("{swapped:?}: {e}"),
            }
        }
        fs::remove_dir_all(&base).unwrap();
    }
}
