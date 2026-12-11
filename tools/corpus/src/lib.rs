//! Corpus tiers (specs/tooling/corpus.md, issue #22, PLAN §6.1).
//!
//! Builds the agent-owned manifests from pinned git test suites (and plans the sample of pinned
//! archives, whose members are read by range) and fetches tiers into a cache outside the
//! repository, checking every file against its git blob id. Development
//! tool only: it never parses PDF bytes, and PDFs are never committed (CONSTITUTION 18).
//! Tiers are chosen by name from a fixed table, so the sealed tier can't be fetched
//! (CONSTITUTION 13).
#![forbid(unsafe_code)]

use std::fmt;
use std::path::{Path, PathBuf};

pub mod archive;
pub mod build;
pub mod fetch;
pub mod manifest;
pub mod resume;
pub mod sha1;
pub mod sources;
pub mod zip;

/// Every way building, parsing or fetching can fail.
#[derive(Debug)]
pub enum Error {
    /// A manifest breaks the format (`line` is 1-based; 0 for whole-file problems).
    Manifest {
        manifest: String,
        line: usize,
        message: String,
    },
    /// Fetching, verifying or listing a pinned source failed.
    Build(String),
    /// Bad command-line use (exit 2).
    Usage(String),
    Io {
        path: String,
        source: std::io::Error,
    },
    /// A repository input refused or unreadable under P29 (ADR 0044; `jpdf_fsio`).
    Repo(jpdf_fsio::ReadError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Manifest {
                manifest,
                line,
                message,
            } => write!(f, "{manifest}:{line}: {message}"),
            Self::Build(m) => write!(f, "build: {m}"),
            Self::Usage(m) => write!(f, "{m}"),
            Self::Io { path, source } => write!(f, "{path}: {source}"),
            Self::Repo(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Repo(e) => Some(e),
            _ => None,
        }
    }
}

/// A tier this tool may fetch (item 1). There is deliberately no sealed entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Smoke,
    Regress,
    /// Shard `wide-NNNN` (ADR 0023 item 7), `1..=`[`sources::WIDE_SHARDS`].
    Wide(u16),
}

impl Tier {
    /// The tier named `name`: `smoke`, `regress`, or `wide-` and exactly four ASCII digits
    /// naming a shard from 1 to [`sources::WIDE_SHARDS`]. A name is never a path.
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "smoke" => Some(Self::Smoke),
            "regress" => Some(Self::Regress),
            _ => {
                let digits = name.strip_prefix("wide-")?;
                if digits.len() != 4 || !digits.bytes().all(|b| b.is_ascii_digit()) {
                    return None;
                }
                let n: u16 = digits.parse().ok()?;
                (1..=sources::WIDE_SHARDS)
                    .contains(&n)
                    .then_some(Self::Wide(n))
            }
        }
    }

    pub fn name(self) -> String {
        match self {
            Self::Smoke => "smoke".into(),
            Self::Regress => "regress".into(),
            Self::Wide(n) => format!("wide-{n:04}"),
        }
    }

    /// The manifest path relative to the repository root.
    pub fn manifest_rel(self) -> String {
        match self {
            Self::Smoke => "ops/judge/corpus/smoke.tsv".into(),
            Self::Regress => "tools/corpus/manifests/regress.tsv".into(),
            Self::Wide(n) => format!("{WIDE_DIR_REL}/{n:04}.tsv"),
        }
    }

    /// The archive pins `build` checks and `--repin` writes, relative to the repository root
    /// (none for `smoke`, which this tool never builds).
    pub fn pins_rel(self) -> Option<String> {
        match self {
            Self::Smoke => None,
            Self::Regress => Some(archive::PINS_REL.into()),
            Self::Wide(n) => Some(format!("{WIDE_DIR_REL}/{n:04}-pins.tsv")),
        }
    }

    /// Reads the tier's manifest from the checkout at `root` as a repository input (P29:
    /// no link at any component of its path, one hard link, at most
    /// [`manifest::MAX_MANIFEST_BYTES`]) and parses it.
    pub fn load(self, root: &Path) -> Result<manifest::Manifest, Error> {
        let input = jpdf_fsio::read_repo_input(
            root,
            Path::new(&self.manifest_rel()),
            manifest::MAX_MANIFEST_BYTES,
        )
        .map_err(Error::Repo)?;
        manifest::load(&input)
    }
}

/// The directory of the `wide` shards' manifests and pins, relative to the repository root.
pub const WIDE_DIR_REL: &str = "tools/corpus/manifests/wide";

/// The checkout this tool was built from (item 8): this crate's directory with its last two
/// components removed lexically, so a link at `tools/corpus` can't move it (ADR 0044 clause 1).
pub fn repo_root() -> PathBuf {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    // Cargo gives an absolute crate path, which always has two parents. Should it not, the
    // `..` spelling is kept: the repository-input read refuses it (no `..` in a root).
    lexical_root(crate_dir).unwrap_or_else(|| crate_dir.join("../.."))
}

/// The directory two components above `crate_dir`, by removing them from the path
/// (`Path::parent`), never by resolving `..` on the disk.
pub fn lexical_root(crate_dir: &Path) -> Option<PathBuf> {
    crate_dir.parent()?.parent().map(Path::to_path_buf)
}

/// Resolves the cache directory (item 7): `--cache`, `$JPDF_CORPUS_CACHE`, or
/// `$HOME/.cache/jpdf-corpus`. Refuses, before creating anything, a cache inside `repo` or
/// inside any git working tree (a worktree's parent checkout too), then creates it.
pub fn resolve_cache(
    flag: Option<PathBuf>,
    env_cache: Option<PathBuf>,
    home: Option<PathBuf>,
    repo: &Path,
) -> Result<PathBuf, Error> {
    let dir = flag
        .or(env_cache)
        .or_else(|| home.map(|h| h.join(".cache/jpdf-corpus")))
        .ok_or_else(|| Error::Usage("no cache dir: pass --cache or set HOME".into()))?;
    let dir = std::path::absolute(&dir).map_err(|source| Error::Io {
        path: dir.display().to_string(),
        source,
    })?;
    let repo = repo.canonicalize().map_err(|source| Error::Io {
        path: repo.display().to_string(),
        source,
    })?;
    // The nearest existing ancestor, canonicalized, plus the components still to create.
    let mut existing = dir.as_path();
    let mut rest = Vec::new();
    while !existing.exists() {
        let (Some(parent), Some(name)) = (existing.parent(), existing.file_name()) else {
            break;
        };
        rest.push(name.to_os_string());
        existing = parent;
    }
    let mut planned = existing.canonicalize().map_err(|source| Error::Io {
        path: existing.display().to_string(),
        source,
    })?;
    planned.extend(rest.iter().rev());
    check_outside(&planned, &repo)?;
    std::fs::create_dir_all(&planned).map_err(|source| Error::Io {
        path: planned.display().to_string(),
        source,
    })?;
    // Re-check what was really created (a link planted meanwhile would resolve elsewhere).
    let made = planned.canonicalize().map_err(|source| Error::Io {
        path: planned.display().to_string(),
        source,
    })?;
    if made != planned {
        return Err(Error::Usage(format!(
            "cache {} resolves to {}",
            planned.display(),
            made.display()
        )));
    }
    Ok(planned)
}

fn check_outside(dir: &Path, repo: &Path) -> Result<(), Error> {
    let inside = |what: &str, root: &Path| {
        Err(Error::Usage(format!(
            "cache {} is inside {what} {} (PDFs are never committed)",
            dir.display(),
            root.display()
        )))
    };
    if dir.starts_with(repo) {
        return inside("the repository", repo);
    }
    if let Some(root) = dir.ancestors().find(|a| a.join(".git").exists()) {
        return inside("the git working tree", root);
    }
    Ok(())
}

/// Creates `<cache>/<name>` and checks it really is that directory (not a symlink elsewhere).
pub fn sub_dir(cache: &Path, name: &str) -> Result<PathBuf, Error> {
    let want = cache.join(name);
    let io = |source| Error::Io {
        path: want.display().to_string(),
        source,
    };
    std::fs::create_dir_all(&want).map_err(io)?;
    let got = want.canonicalize().map_err(io)?;
    if got != want {
        return Err(Error::Usage(format!(
            "{} resolves to {}; remove the link",
            want.display(),
            got.display()
        )));
    }
    Ok(want)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tier_table_has_no_sealed_entry() {
        assert_eq!(Tier::parse("smoke"), Some(Tier::Smoke));
        assert_eq!(Tier::parse("regress"), Some(Tier::Regress));
        for other in ["exam", "sealed", "wide", "../x", "", "Smoke"] {
            assert_eq!(Tier::parse(other), None, "{other}");
        }
        for t in [Tier::Smoke, Tier::Regress] {
            let path = repo_root().join(t.manifest_rel());
            assert!(path.is_file(), "{}", path.display());
        }
    }

    /// ADR 0023 item 7: `wide-` and four digits from 0001 to the last shard, nothing else; the
    /// name maps to the shard's paths under `tools/corpus/manifests/wide/` only.
    #[test]
    fn wide_shard_names() {
        let last = format!("wide-{:04}", sources::WIDE_SHARDS);
        assert_eq!(Tier::parse("wide-0001"), Some(Tier::Wide(1)));
        assert_eq!(Tier::parse("wide-0042"), Some(Tier::Wide(42)));
        assert_eq!(Tier::parse(&last), Some(Tier::Wide(sources::WIDE_SHARDS)));
        let past = format!("wide-{:04}", sources::WIDE_SHARDS + 1);
        for bad in "wide-0000 wide-1 wide-001 wide-00001 Wide-0001 wide_0001 wide-+001 \
                    wide-00a1 wide-0001/ wide-9999 wide- -0001 wide-0001.tsv wide-\u{0661}001"
            .split(' ')
            .filter(|s| !s.is_empty())
            .chain([past.as_str(), "wide-0001 ", " wide-0001", "wide--001"])
        {
            assert_eq!(Tier::parse(bad), None, "{bad:?}");
        }
        let t = Tier::Wide(7);
        assert_eq!(t.name(), "wide-0007");
        assert_eq!(t.manifest_rel(), "tools/corpus/manifests/wide/0007.tsv");
        assert_eq!(
            t.pins_rel().as_deref(),
            Some("tools/corpus/manifests/wide/0007-pins.tsv")
        );
        assert_eq!(Tier::Regress.pins_rel().as_deref(), Some(archive::PINS_REL));
        assert_eq!(Tier::Smoke.pins_rel(), None);
        for t in [Tier::Smoke, Tier::Regress, Tier::Wide(1), Tier::Wide(99)] {
            assert_eq!(Tier::parse(&t.name()), Some(t));
        }
    }

    /// ADR 0044 clause 1: a crate directory reached through a link still gives its lexical
    /// grandparent, where resolving `..` on the disk would give the link target's.
    #[test]
    fn the_root_is_the_lexical_grandparent() {
        let base = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("jpdf-corpus-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("other/tools/corpus")).unwrap();
        std::fs::create_dir_all(base.join("checkout/tools")).unwrap();
        let crate_dir = base.join("checkout/tools/corpus");
        std::os::unix::fs::symlink(base.join("other/tools/corpus"), &crate_dir).unwrap();
        assert_eq!(lexical_root(&crate_dir), Some(base.join("checkout")));
        let resolved = crate_dir.join("../..").canonicalize().unwrap();
        assert_eq!(resolved, base.join("other"), "what `..` on the disk gives");
        assert_eq!(lexical_root(Path::new("/corpus")), None);
        let root = repo_root();
        assert!(root.components().all(|c| matches!(
            c,
            std::path::Component::RootDir | std::path::Component::Normal(_)
        )));
        assert!(root.join("tools/corpus/Cargo.toml").is_file());
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn cache_inside_the_repository_is_refused() {
        let root = repo_root();
        let inside = root.join("target/jpdf-corpus-test-cache");
        match resolve_cache(Some(inside.clone()), None, None, &root) {
            Err(Error::Usage(m)) => assert!(m.contains("inside the repository"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert!(!inside.exists(), "nothing is created before the check");
        // Relative and dot-dot spellings resolve to the same place.
        let sneaky = root.join("tools/../target/x/../jpdf-corpus-test-cache");
        assert!(resolve_cache(Some(sneaky), None, None, &root).is_err());
        match resolve_cache(None, None, None, &root) {
            Err(Error::Usage(m)) => assert!(m.contains("--cache"), "{m}"),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn cache_inside_another_git_tree_or_via_symlink_is_refused() {
        let base = std::env::temp_dir().join(format!("jpdf-corpus-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("checkout/.git")).unwrap();
        std::fs::create_dir_all(base.join("elsewhere")).unwrap();
        let root = repo_root();
        match resolve_cache(Some(base.join("checkout/scratch/c")), None, None, &root) {
            Err(Error::Usage(m)) => assert!(m.contains("inside the git working tree"), "{m}"),
            other => panic!("{other:?}"),
        }
        // A symlinked cache root resolves to its target, which is then checked.
        std::os::unix::fs::symlink(base.join("checkout"), base.join("link")).unwrap();
        assert!(resolve_cache(Some(base.join("link/c")), None, None, &root).is_err());
        // A tier directory that is a symlink is refused.
        let cache = resolve_cache(Some(base.join("elsewhere/c")), None, None, &root).unwrap();
        std::os::unix::fs::symlink(base.join("checkout"), cache.join("regress")).unwrap();
        match sub_dir(&cache, "regress") {
            Err(Error::Usage(m)) => assert!(m.contains("remove the link"), "{m}"),
            other => panic!("{other:?}"),
        }
        assert_eq!(sub_dir(&cache, "smoke").unwrap(), cache.join("smoke"));
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn cache_precedence() {
        let base = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("jpdf-corpus-prec-{}", std::process::id()));
        let root = repo_root();
        let (a, b) = (base.join("flag"), base.join("env"));
        let got = resolve_cache(Some(a.clone()), Some(b.clone()), Some(base.clone()), &root);
        assert_eq!(got.unwrap(), a.canonicalize().unwrap());
        let got = resolve_cache(None, Some(b.clone()), Some(base.clone()), &root);
        assert_eq!(got.unwrap(), b.canonicalize().unwrap());
        let got = resolve_cache(None, None, Some(base.clone()), &root).unwrap();
        assert!(got.ends_with(".cache/jpdf-corpus"), "{}", got.display());
        std::fs::remove_dir_all(&base).unwrap();
    }
}
