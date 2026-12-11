//! `jpdf-corpus build|fetch` (specs/tooling/corpus.md).
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use jpdf_corpus::{
    Error, Tier, archive, build, fetch, manifest, repo_root, resolve_cache, sources, sub_dir,
};

const USAGE: &str = "usage: jpdf-corpus build <regress|wide-NNNN> [--cache DIR] [--jobs J] [--repin] \
     [--deadline MIN]\n       \
     jpdf-corpus fetch <smoke|regress|wide-NNNN> [--cache DIR] [--limit N] [--jobs J]";

/// The judge's infrastructure marker (CONTRACT; `ops/judge/lib/common.py`).
const INFRA_MARKER: &str = "JUDGE-INFRA-FAILURE";

/// The exit status of a `build` run its deadline stopped with an archive still lacking a
/// record (ADR 0050 point 4): distinct from 0, 1, 2 and `fetch`'s 75.
const PARTIAL: u8 = 3;

/// Largest `--deadline`, in minutes (a day; a session's runs take about 50).
const MAX_DEADLINE_MIN: u64 = 24 * 60;

#[derive(Debug, PartialEq)]
struct Args {
    command: String,
    tier: Tier,
    cache: Option<PathBuf>,
    limit: Option<usize>,
    jobs: usize,
    repin: bool,
    /// `--deadline`, in minutes.
    deadline: Option<u64>,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut it = args.iter();
    let command = it.next().ok_or("missing command")?.clone();
    if command != "build" && command != "fetch" {
        return Err(format!("unknown command {command:?}"));
    }
    let tier_name = it.next().ok_or("missing tier")?;
    let tier = Tier::parse(tier_name).ok_or_else(|| format!("unknown tier {tier_name:?}"))?;
    if command == "build" && tier == Tier::Smoke {
        return Err(format!(
            "build supports only regress and wide-NNNN, not {tier_name:?}"
        ));
    }
    let (mut cache, mut limit, mut jobs, mut repin) = (None, None, None, false);
    let mut deadline = None;
    while let Some(flag) = it.next() {
        let mut value = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        let twice = || format!("{flag} given twice");
        match flag.as_str() {
            "--cache" => {
                if cache.replace(PathBuf::from(value()?)).is_some() {
                    return Err(twice());
                }
            }
            "--limit" if command == "fetch" => {
                let v = value()?;
                let n: usize = v.parse().map_err(|_| format!("bad --limit {v:?}"))?;
                if limit.replace(n).is_some() {
                    return Err(twice());
                }
            }
            "--repin" if command == "build" => {
                if std::mem::replace(&mut repin, true) {
                    return Err(twice());
                }
            }
            "--deadline" if command == "build" => {
                let v = value()?;
                let n: u64 = v
                    .parse()
                    .ok()
                    .filter(|n| (1..=MAX_DEADLINE_MIN).contains(n))
                    .ok_or_else(|| {
                        format!("bad --deadline {v:?} (1-{MAX_DEADLINE_MIN} minutes)")
                    })?;
                if deadline.replace(n).is_some() {
                    return Err(twice());
                }
            }
            "--jobs" => {
                let v = value()?;
                let n: usize = v
                    .parse()
                    .ok()
                    .filter(|n| (1..=fetch::MAX_JOBS).contains(n))
                    .ok_or_else(|| format!("bad --jobs {v:?} (1-{})", fetch::MAX_JOBS))?;
                if jobs.replace(n).is_some() {
                    return Err(twice());
                }
            }
            _ => return Err(format!("unknown flag {flag:?}")),
        }
    }
    Ok(Args {
        command,
        tier,
        cache,
        limit,
        jobs: jobs.unwrap_or(8),
        repin,
        deadline,
    })
}

/// Refuses an output of `build` (ADR 0044 clause 3): walking `rel` below `root` one
/// component at a time with `symlink_metadata` (which never follows a link), a symbolic link
/// at any component, a directory component that is not a directory, or an output present that
/// is not a regular file. An output not yet written is checked through its directory.
fn check_output(root: &Path, rel: &str) -> Result<(), Error> {
    let parts: Vec<_> = Path::new(rel).components().collect();
    let last = parts.len().saturating_sub(1);
    let mut at = root.to_path_buf();
    for (i, part) in parts.into_iter().enumerate() {
        let std::path::Component::Normal(name) = part else {
            return Err(Error::Build(format!("{rel}: not a plain relative path")));
        };
        at.push(name);
        let bad = |what: &str| {
            Error::Build(format!(
                "{}: {what}; outputs are written only through plain directories \
                 (ADR 0044 clause 3)",
                at.display()
            ))
        };
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() => return Err(bad("a symbolic link")),
            Ok(m) if i < last && !m.is_dir() => return Err(bad("not a directory")),
            Ok(m) if i == last && !m.is_file() => return Err(bad("not a regular file")),
            Ok(_) => {}
            Err(e) if i == last && e.kind() == std::io::ErrorKind::NotFound => {}
            Err(source) => {
                return Err(Error::Io {
                    path: at.display().to_string(),
                    source,
                });
            }
        }
    }
    Ok(())
}

/// Writes each `(out, bytes)` to a new `.tmp` file next to `out` (`create_new`, a name holding
/// the process id, so a file or symlink planted there is never written through), and only
/// when every one is written renames them all, in order: a failure while staging leaves every
/// output as it was, and any failure removes the staged files not yet renamed.
fn publish(outputs: &[(&Path, &[u8])]) -> Result<(), Error> {
    use std::io::Write;
    let mut staged: Vec<(PathBuf, &Path)> = Vec::new();
    let unstage = |staged: &[(PathBuf, &Path)]| {
        for (tmp, _) in staged {
            let _ = std::fs::remove_file(tmp);
        }
    };
    for &(out, bytes) in outputs {
        let tmp = out.with_extension(format!("tsv.{}.tmp", std::process::id()));
        let io = |source| Error::Io {
            path: out.display().to_string(),
            source,
        };
        let file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp);
        let mut file = match file {
            Ok(f) => f,
            Err(e) => {
                unstage(&staged);
                return Err(io(e));
            }
        };
        staged.push((tmp, out));
        if let Err(e) = file.write_all(bytes).and_then(|()| file.sync_all()) {
            unstage(&staged);
            return Err(io(e));
        }
    }
    for (i, (tmp, out)) in staged.iter().enumerate() {
        if let Err(source) = std::fs::rename(tmp, out) {
            unstage(staged.get(i..).unwrap_or_default());
            return Err(Error::Io {
                path: out.display().to_string(),
                source,
            });
        }
    }
    Ok(())
}

/// Creates the directory `rel` below `root` if it is missing ([`walk_dir`] with `create`).
fn make_dir(root: &Path, rel: &str) -> Result<(), Error> {
    walk_dir(root, rel, true).map(|_| ())
}

/// Walks the directory `rel` below `root` one component at a time with `symlink_metadata`, like
/// [`check_output`]: a link or a non-directory at a component fails. A missing component is
/// made with `create_dir` when `create` (which never follows a link: one planted there
/// meanwhile fails it), else the walk stops there. Returns whether the whole path was there
/// (`false` only without `create`). The `wide` directory is the only one made.
fn walk_dir(root: &Path, rel: &str, create: bool) -> Result<bool, Error> {
    let mut at = root.to_path_buf();
    for part in Path::new(rel).components() {
        let std::path::Component::Normal(name) = part else {
            return Err(Error::Build(format!("{rel}: not a plain relative path")));
        };
        at.push(name);
        let io = |source| Error::Io {
            path: at.display().to_string(),
            source,
        };
        match std::fs::symlink_metadata(&at) {
            Ok(m) if m.file_type().is_symlink() || !m.is_dir() => {
                return Err(Error::Build(format!(
                    "{}: not a plain directory; outputs are written only through plain \
                     directories (ADR 0044 clause 3)",
                    at.display()
                )));
            }
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound && !create => return Ok(false),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                std::fs::create_dir(&at).map_err(io)?;
            }
            Err(e) => return Err(io(e)),
        }
    }
    Ok(true)
}

/// Where `build <tier>` writes (ADR 0044 clause 3): the tier's manifest and pins under `root`.
/// The only constructor, [`Outputs::check`], checks both paths before any work, and writes go
/// only through the paths it checked. A `wide` shard's directory, when missing, is made by
/// [`Outputs::publish`] (ADR 0050 point 4), so a build that stops before it publishes, refused,
/// failed or partial, leaves nothing in the checkout.
struct Outputs {
    root: PathBuf,
    /// The directory to make before publishing (the `wide` directory, when missing).
    missing_dir: Option<&'static str>,
    manifest_rel: String,
    pins_rel: String,
    manifest: PathBuf,
    pins: PathBuf,
}

impl Outputs {
    fn check(root: &Path, tier: Tier) -> Result<Self, Error> {
        let manifest_rel = tier.manifest_rel();
        let pins_rel = tier
            .pins_rel()
            .ok_or_else(|| Error::Usage(format!("{} is not built", tier.name())))?;
        let wide = jpdf_corpus::WIDE_DIR_REL;
        // Under a missing `wide` directory neither output exists yet: nothing more to check.
        let missing_dir =
            (matches!(tier, Tier::Wide(_)) && !walk_dir(root, wide, false)?).then_some(wide);
        if missing_dir.is_none() {
            check_output(root, &manifest_rel)?;
            check_output(root, &pins_rel)?;
        }
        Ok(Self {
            root: root.to_path_buf(),
            missing_dir,
            manifest: root.join(&manifest_rel),
            pins: root.join(&pins_rel),
            manifest_rel,
            pins_rel,
        })
    }

    /// Makes the missing `wide` directory, checked again as it is made ([`make_dir`]).
    fn make_dirs(&self) -> Result<(), Error> {
        match self.missing_dir {
            Some(rel) => make_dir(&self.root, rel),
            None => Ok(()),
        }
    }

    /// Makes the missing `wide` directory ([`Outputs::make_dirs`]), then publishes the manifest
    /// and, when repinning, the pins, the manifest first. If the pins
    /// can't be published, the previous manifest (read before, as a repository input) is
    /// written back, so the old pair stays; when it can't be read that way (none yet, a link, a
    /// second hard link, over the cap) or written back, the error says so after the pins'.
    fn publish(&self, manifest: &str, pins: Option<&str>) -> Result<(), Error> {
        self.make_dirs()?;
        let Some(p) = pins else {
            return publish(&[(&self.manifest, manifest.as_bytes())]);
        };
        let old = jpdf_fsio::read_repo_input(
            &self.root,
            Path::new(&self.manifest_rel),
            manifest::MAX_MANIFEST_BYTES,
        );
        let done = publish(&[
            (&self.manifest, manifest.as_bytes()),
            (&self.pins, p.as_bytes()),
        ]);
        let Err(e) = done else { return Ok(()) };
        let left = "the new manifest stays with the old pins";
        match old {
            Ok(old) => match publish(&[(&self.manifest, old.bytes())]) {
                Ok(()) => Err(e),
                Err(back) => Err(Error::Build(format!(
                    "{e}; writing the previous manifest back failed too ({back}): {left}"
                ))),
            },
            Err(read) => Err(Error::Build(format!(
                "{e}; the previous manifest was not written back (reading it: {read}): {left}"
            ))),
        }
    }
}

/// `build <tier>` (items 5, 10 and 11): the outputs checked and every repository input read
/// (the pins unless `--repin`; for a `wide` shard, `regress.tsv` and each earlier shard's
/// manifest) and the tier's lock taken before any request, then the tier's sources, archives
/// read through `reader` ([`archive::Curl`] in [`run`]; tests pass one that records each
/// request) under `--deadline`, timed by `now` (seconds since the run started). A run its
/// deadline stops exits with [`PARTIAL`] and writes nothing in the checkout.
fn build_tier(
    a: &Args,
    cache: &Path,
    root: &Path,
    reader: &dyn archive::Ranges,
    now: &(dyn Fn() -> u64 + Sync),
) -> Result<ExitCode, Error> {
    let out = Outputs::check(root, a.tier)?;
    let pins = if a.repin {
        None
    } else {
        Some(archive::load_pins_at(root, &out.pins_rel)?)
    };
    let tier = a.tier.name();
    let deadline = a.deadline.map(|min| archive::Deadline {
        at: min.saturating_mul(60),
        now,
    });
    let partial = |done: usize, planned: usize| {
        eprintln!("{tier}: {done} of {planned} archives done; run it again to go on");
        Ok(ExitCode::from(PARTIAL))
    };
    let (m, served) = match a.tier {
        Tier::Wide(n) => {
            let prior = wide_prior(root, n)?;
            let src =
                sources::wide_source(n).ok_or_else(|| Error::Usage(format!("no shard {tier}")))?;
            let store = jpdf_corpus::resume::Store::open(cache, &tier)?;
            let (groups, served) = match archive::sample_at(
                reader,
                &[src],
                pins.as_deref(),
                &out.pins_rel,
                a.jobs,
                &store,
                deadline.as_ref(),
            )? {
                archive::Sampled::Done(g, s) => (g, s),
                archive::Sampled::Partial { done, planned } => return partial(done, planned),
            };
            let named: Vec<(&str, &manifest::Manifest)> =
                prior.iter().map(|(rel, m)| (rel.as_str(), m)).collect();
            (build::merge_after(&tier, &named, &groups)?, served)
        }
        _ => {
            let store = jpdf_corpus::resume::Store::open(cache, &tier)?;
            let mut groups = Vec::new();
            for src in sources::REGRESS {
                let files = build::list_source(cache, &src)?;
                eprintln!("{}: {} PDFs", src.name, files.len());
                groups.push(build::Group::git(&src, &files));
            }
            let (archive_groups, served) = match archive::sample(
                reader,
                &sources::REGRESS_ARCHIVES,
                pins.as_deref(),
                a.jobs,
                &store,
                deadline.as_ref(),
            )? {
                archive::Sampled::Done(g, s) => (g, s),
                archive::Sampled::Partial { done, planned } => return partial(done, planned),
            };
            groups.extend(archive_groups);
            (build::merge(&tier, &groups)?, served)
        }
    };
    // Checked before either file is written: a manifest `fetch` would refuse is never written.
    let text = build::render(&m)?;
    let pins_text = archive::write_pins_for(&served, &tier);
    out.publish(&text, a.repin.then_some(pins_text.as_str()))?;
    let bytes: u64 = m
        .entries
        .iter()
        .map(|e| e.size)
        .fold(0, u64::saturating_add);
    eprintln!(
        "{}: {} files, {bytes} bytes",
        out.manifest_rel,
        m.entries.len()
    );
    Ok(ExitCode::SUCCESS)
}

/// The manifests shard `wide-<n>` leaves out (ADR 0023 item 7): `regress.tsv`, then each
/// earlier shard's, every one read as a repository input and required (a missing earlier
/// shard fails the build, so a shard never repeats a file an earlier one holds).
fn wide_prior(root: &Path, n: u16) -> Result<Vec<(String, manifest::Manifest)>, Error> {
    let mut prior = vec![(Tier::Regress.manifest_rel(), Tier::Regress.load(root)?)];
    for k in 1..n {
        let t = Tier::Wide(k);
        prior.push((t.manifest_rel(), t.load(root)?));
    }
    Ok(prior)
}

/// The command on the checkout at `root` (in `main`, [`repo_root`]; ADR 0044 Enforcement 1:
/// a test runs it on a scratch tree).
fn run(a: Args, root: &Path) -> Result<ExitCode, Error> {
    let cache = resolve_cache(
        a.cache.clone(),
        std::env::var_os("JPDF_CORPUS_CACHE").map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
        root,
    )?;
    if a.command == "build" {
        let reader = archive::Curl(fetch::Options {
            jobs: a.jobs,
            ..fetch::Options::default()
        });
        let start = std::time::Instant::now();
        let now = move || start.elapsed().as_secs();
        return build_tier(&a, &cache, root, &reader, &now);
    }
    let m = a.tier.load(root)?;
    let entries = fetch::select(m.entries, a.limit);
    let dir = sub_dir(&cache, &a.tier.name())?;
    let opts = fetch::Options {
        jobs: a.jobs,
        ..fetch::Options::default()
    };
    let r = fetch::fetch(&entries, &dir, &opts);
    for line in r.integrity.iter().chain(&r.failed) {
        eprintln!("{line}");
    }
    eprintln!("{}: {}", dir.display(), r.summary());
    let code = r.exit_code();
    if code == 75 {
        eprintln!(
            "{INFRA_MARKER}: {} corpus files could not be fetched",
            r.failed.len()
        );
    }
    Ok(ExitCode::from(code))
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let parsed = match parse(&args) {
        Ok(a) => a,
        Err(m) => {
            eprintln!("{m}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(parsed, &repo_root()) {
        Ok(code) => code,
        Err(Error::Usage(m)) => {
            eprintln!("{m}\n{USAGE}");
            ExitCode::from(2)
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Args, String> {
        parse(&args.iter().map(|s| s.to_string()).collect::<Vec<_>>())
    }

    /// ADR 0044 Verification, `fetch` through its entry function: a symbolic link at the
    /// manifest, at `tools/corpus/manifests` and at `tools/corpus`, and a hard link at the
    /// manifest, each make the command fail before any request. Each link leads to a stand-in
    /// manifest with no rows, which a command that followed it would fetch with exit 0; the
    /// same tree without links does exactly that.
    #[test]
    fn fetch_refuses_a_linked_manifest() {
        use std::os::unix::fs::symlink;
        let base = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("jpdf-corpus-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let rel = &Tier::Regress.manifest_rel();
        let make = |name: &str, bytes: &str| {
            let root = base.join(name);
            std::fs::create_dir_all(root.join(rel).parent().unwrap()).unwrap();
            std::fs::write(root.join(rel), bytes).unwrap();
            root
        };
        let stand_in = make("stand-in", "# no rows\n");
        let fetch = |root: &Path| {
            let cache = base.join("cache").display().to_string();
            run(p(&["fetch", "regress", "--cache", &cache]).unwrap(), root)
        };
        // A row that would need a request: never reached when the read is refused.
        let row = "76e8430a4975ba221883c16a075a4e9fd28c66d0\t5\thttps://raw.githubusercontent.com/o/r/c/f.pdf\n";
        for (i, part) in ["tools/corpus", "tools/corpus/manifests", rel]
            .iter()
            .enumerate()
        {
            let root = make(&format!("link{i}"), row);
            let at = root.join(part);
            if at.is_dir() {
                std::fs::remove_dir_all(&at).unwrap();
            } else {
                std::fs::remove_file(&at).unwrap();
            }
            symlink(stand_in.join(part), &at).unwrap();
            match fetch(&root) {
                Err(Error::Repo(e)) => {
                    assert!(
                        matches!(e.kind, jpdf_fsio::ReadErrorKind::Link { .. }),
                        "{e}"
                    )
                }
                other => panic!("{part}: {other:?}"),
            }
        }
        let root = make("hard", row);
        std::fs::hard_link(root.join(rel), base.join("second-name")).unwrap();
        match fetch(&root) {
            Err(Error::Repo(e)) => {
                assert!(
                    matches!(e.kind, jpdf_fsio::ReadErrorKind::HardLinked(2)),
                    "{e}"
                )
            }
            other => panic!("{other:?}"),
        }
        assert_eq!(fetch(&stand_in).unwrap(), ExitCode::SUCCESS);
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// A scratch directory under the canonical temporary directory (no link above it).
    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir()
            .canonicalize()
            .unwrap()
            .join(format!("jpdf-corpus-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// ADR 0044 Verification, `build regress` through its entry function: a symbolic link at
    /// `tools/corpus`, `tools/corpus/manifests`, the manifest or the pins (clause 3's output
    /// check), and a hard link at the pins (the P29 read), each make the command fail before
    /// any request: no `<cache>/git`, which the first git source makes before its fetch. Each
    /// symbolic link leads to a stand-in tree of plain files. The tree without links passes both
    /// checks.
    #[test]
    fn build_refuses_links_before_any_request() {
        use std::os::unix::fs::symlink;
        let base = scratch("build-links");
        let (manifest_rel, pins_rel) = (&Tier::Regress.manifest_rel(), archive::PINS_REL);
        let make = |name: &str| {
            let root = base.join(name);
            std::fs::create_dir_all(root.join("tools/corpus/manifests")).unwrap();
            std::fs::write(root.join(manifest_rel), "# manifest\n").unwrap();
            std::fs::write(root.join(pins_rel), "# pins\n").unwrap();
            root
        };
        let stand_in = make("stand-in");
        let cache = base.join("cache");
        let build = |root: &Path| {
            let c = cache.display().to_string();
            let e = run(p(&["build", "regress", "--cache", &c]).unwrap(), root).unwrap_err();
            // `build::list_source` makes `<cache>/git` before the first git source's fetch.
            assert!(!cache.join("git").exists(), "a request was made: {e}");
            e
        };
        for (i, part) in [
            "tools/corpus",
            "tools/corpus/manifests",
            manifest_rel,
            pins_rel,
        ]
        .iter()
        .enumerate()
        {
            let root = make(&format!("link{i}"));
            let at = root.join(part);
            if at.is_dir() {
                std::fs::remove_dir_all(&at).unwrap();
            } else {
                std::fs::remove_file(&at).unwrap();
            }
            symlink(stand_in.join(part), &at).unwrap();
            let e = build(&root).to_string();
            let want = format!("{}: a symbolic link; outputs are written", at.display());
            assert!(e.contains(&want), "{part}: {e}");
            assert!(e.contains("(ADR 0044 clause 3)"), "{part}: {e}");
        }
        // A directory where an output goes, and a file where a directory goes.
        let root = make("dir-output");
        std::fs::remove_file(root.join(manifest_rel)).unwrap();
        std::fs::create_dir(root.join(manifest_rel)).unwrap();
        assert!(build(&root).to_string().contains(": not a regular file;"));
        let root = make("file-dir");
        std::fs::remove_dir_all(root.join("tools/corpus/manifests")).unwrap();
        std::fs::write(root.join("tools/corpus/manifests"), "x").unwrap();
        assert!(build(&root).to_string().contains(": not a directory;"));
        let root = make("hard");
        std::fs::hard_link(root.join(pins_rel), base.join("second-name")).unwrap();
        match build(&root) {
            Error::Repo(e) => {
                assert!(
                    matches!(e.kind, jpdf_fsio::ReadErrorKind::HardLinked(2)),
                    "{e}"
                )
            }
            other => panic!("{other:?}"),
        }
        // Without links: both outputs pass the check (and missing ones too), the pins are read.
        assert!(Outputs::check(&stand_in, Tier::Regress).is_ok());
        assert_eq!(archive::load_pins(&stand_in).unwrap(), []);
        let empty = base.join("empty");
        std::fs::create_dir_all(empty.join("tools/corpus/manifests")).unwrap();
        assert!(Outputs::check(&empty, Tier::Regress).is_ok());
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// An archive host that answers nothing and counts the requests made to it.
    #[derive(Default)]
    struct NoHost(std::sync::atomic::AtomicUsize);

    impl NoHost {
        fn refuse(&self, url: &str) -> String {
            self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            format!("no host: {url}")
        }

        fn requests(&self) -> usize {
            self.0.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl archive::Ranges for NoHost {
        fn length(&self, url: &str) -> Result<u64, String> {
            Err(self.refuse(url))
        }

        fn read(&self, url: &str, _: u64, _: u64) -> Result<Vec<u8>, String> {
            Err(self.refuse(url))
        }
    }

    /// ADR 0044 Verification for `build wide-NNNN` through its entry function, and ADR 0023
    /// item 7's inputs: a symbolic link at `regress.tsv`, at an earlier shard's manifest, at
    /// the shard's pins or manifest, or at the `wide` directory, a hard link at an input, and a
    /// missing earlier shard or pins file, each fail the build with no request made (each link
    /// leads to a stand-in tree of plain files). The same tree without them passes every check
    /// and makes its first request: the length of the shard's first archive.
    #[test]
    fn build_wide_reads_every_input_before_any_request() {
        use std::os::unix::fs::symlink;
        let base = scratch("build-wide");
        let regress = &Tier::Regress.manifest_rel();
        let (earlier, out, pins) = (
            &Tier::Wide(1).manifest_rel(),
            &Tier::Wide(2).manifest_rel(),
            &Tier::Wide(2).pins_rel().unwrap(),
        );
        let make = |name: &str| {
            let root = base.join(name);
            std::fs::create_dir_all(root.join(jpdf_corpus::WIDE_DIR_REL)).unwrap();
            for (rel, text) in [(regress, "# r\n"), (earlier, "# w1\n"), (pins, "# p\n")] {
                std::fs::write(root.join(rel), text).unwrap();
            }
            root
        };
        let stand_in = make("stand-in");
        std::fs::write(stand_in.join(out), "# out\n").unwrap();
        let cache = base.join("cache").display().to_string();
        let build = |root: &Path, extra: &[&str]| {
            let mut args = vec!["build", "wide-0002", "--cache", &cache];
            args.extend(extra);
            let host = NoHost::default();
            let a = p(&args).unwrap();
            let c = resolve_cache(a.cache.clone(), None, None, root).unwrap();
            let got = build_tier(&a, &c, root, &host, &|| 0);
            (got, host.requests())
        };
        let refused = |root: &Path, extra: &[&str]| {
            let (got, requests) = build(root, extra);
            let e = got.unwrap_err();
            assert_eq!(requests, 0, "a request was made: {e}");
            e
        };
        let link_kind = |e: Error| match e {
            Error::Repo(r) => r.kind,
            other => panic!("{other:?}"),
        };
        for (i, part) in [regress, earlier].into_iter().enumerate() {
            for extra in [&[][..], &["--repin"][..]] {
                let root = make(&format!("input{i}{}", extra.len()));
                std::fs::remove_file(root.join(part)).unwrap();
                symlink(stand_in.join(part), root.join(part)).unwrap();
                let k = link_kind(refused(&root, extra));
                assert!(matches!(k, jpdf_fsio::ReadErrorKind::Link { .. }), "{k:?}");
            }
        }
        // The pins are an input without --repin and an output with it; the manifest an output.
        for (i, (part, extra)) in [(pins, &[][..]), (pins, &["--repin"][..]), (out, &[][..])]
            .into_iter()
            .enumerate()
        {
            let root = make(&format!("output{i}"));
            let _ = std::fs::remove_file(root.join(part));
            symlink(stand_in.join(part), root.join(part)).unwrap();
            let e = refused(&root, extra).to_string();
            assert!(
                e.contains(": a symbolic link; outputs are written"),
                "{part}: {e}"
            );
        }
        let root = make("dir");
        std::fs::rename(root.join(jpdf_corpus::WIDE_DIR_REL), base.join("moved")).unwrap();
        symlink(base.join("moved"), root.join(jpdf_corpus::WIDE_DIR_REL)).unwrap();
        let e = refused(&root, &["--repin"]).to_string();
        assert!(e.contains("wide: not a plain directory;"), "{e}");
        // Refused by the output check itself, before any input is read.
        match Outputs::check(&root, Tier::Wide(2)) {
            Err(e) => assert!(
                e.to_string().contains("wide: not a plain directory;"),
                "{e}"
            ),
            Ok(_) => panic!("a linked wide directory passed the output check"),
        }
        for (i, part) in [regress, earlier, pins].into_iter().enumerate() {
            let root = make(&format!("hard{i}"));
            std::fs::hard_link(root.join(part), base.join(format!("second{i}"))).unwrap();
            let k = link_kind(refused(&root, &[]));
            assert!(
                matches!(k, jpdf_fsio::ReadErrorKind::HardLinked(2)),
                "{k:?}"
            );
        }
        // A missing earlier shard (even with --repin), and missing pins without --repin.
        for (i, (part, extra)) in [(earlier, &["--repin"][..]), (pins, &[][..])]
            .into_iter()
            .enumerate()
        {
            let root = make(&format!("missing{i}"));
            std::fs::remove_file(root.join(part)).unwrap();
            let k = link_kind(refused(&root, extra));
            assert!(
                matches!(k, jpdf_fsio::ReadErrorKind::Io(_)),
                "{part}: {k:?}"
            );
        }
        // Pins without the shard's archives: refused by the plan, still before any request.
        let e = refused(&make("unpinned"), &[]).to_string();
        assert!(
            e.contains("0064.zip: not pinned (--repin records it)"),
            "{e}"
        );
        // The tree without links, one job: its one request is the shard's first archive's
        // length.
        let (got, requests) = build(&make("clean"), &["--repin", "--jobs", "1"]);
        let e = got.unwrap_err().to_string();
        assert_eq!(requests, 1, "{e}");
        let first = "https://digitalcorpora.s3.amazonaws.com/corpora/files/\
                     CC-MAIN-2021-31-PDF-UNTRUNCATED/zipfiles/0000-0999/0064.zip";
        assert!(e.ends_with(&format!("{first}: no host: {first}")), "{e}");
        // Any shard: every earlier shard is read. `wide-0003` with shard 0001 missing or
        // linked, then with both earlier shards in place.
        let shard = |name: &str, n: u16, extra: &[&str]| {
            let root = make(name);
            std::fs::write(root.join(Tier::Wide(2).manifest_rel()), "# w2\n").unwrap();
            let mut args = vec!["build".to_string(), format!("wide-{n:04}")];
            args.extend(["--cache", &cache, "--jobs", "1"].map(String::from));
            args.extend(extra.iter().map(|s| s.to_string()));
            let a = parse(&args).unwrap();
            let host = NoHost::default();
            let c = resolve_cache(a.cache.clone(), None, None, &root).unwrap();
            let got = build_tier(&a, &c, &root, &host, &|| 0);
            (root, got, host.requests())
        };
        let (root, _, _) = shard("three-missing", 3, &[]);
        std::fs::remove_file(root.join(earlier)).unwrap();
        let a = p(&["build", "wide-0003", "--repin", "--cache", &cache]).unwrap();
        let c = resolve_cache(a.cache.clone(), None, None, &root).unwrap();
        let host = NoHost::default();
        let k = link_kind(build_tier(&a, &c, &root, &host, &|| 0).unwrap_err());
        assert!(matches!(k, jpdf_fsio::ReadErrorKind::Io(_)), "{k:?}");
        assert_eq!(host.requests(), 0);
        std::fs::remove_file(root.join(Tier::Wide(2).manifest_rel())).unwrap();
        symlink(stand_in.join(earlier), root.join(earlier)).unwrap();
        std::fs::write(root.join(Tier::Wide(2).manifest_rel()), "# w2\n").unwrap();
        let host = NoHost::default();
        let k = link_kind(build_tier(&a, &c, &root, &host, &|| 0).unwrap_err());
        assert!(matches!(k, jpdf_fsio::ReadErrorKind::Link { .. }), "{k:?}");
        assert_eq!(host.requests(), 0);
        let (_, got, requests) = shard("three", 3, &["--repin"]);
        let e = got.unwrap_err().to_string();
        assert_eq!(requests, 1, "{e}");
        assert!(e.contains("/0000-0999/0128.zip: no host: "), "{e}");
        // Shard 0002 missing fails too, and `wide_prior` gives regress then every earlier
        // shard, in order, each with its own rows (not only the first or the last shard).
        let (root, _, _) = shard("three-no-two", 3, &[]);
        std::fs::remove_file(root.join(Tier::Wide(2).manifest_rel())).unwrap();
        let host = NoHost::default();
        let k = link_kind(build_tier(&a, &c, &root, &host, &|| 0).unwrap_err());
        assert!(matches!(k, jpdf_fsio::ReadErrorKind::Io(_)), "{k:?}");
        assert_eq!(host.requests(), 0);
        let (root, _, _) = shard("prior", 3, &[]);
        let row = |b: char| {
            format!(
                "{}\t5\thttps://raw.githubusercontent.com/o/r/c/{b}.pdf\n",
                b.to_string().repeat(40)
            )
        };
        std::fs::write(root.join(regress), row('a')).unwrap();
        std::fs::write(root.join(earlier), format!("{}{}", row('b'), row('c'))).unwrap();
        std::fs::write(root.join(Tier::Wide(2).manifest_rel()), row('d')).unwrap();
        let prior = wide_prior(&root, 3).unwrap();
        let got: Vec<(&str, Vec<&str>)> = prior
            .iter()
            .map(|(rel, m)| {
                (
                    rel.as_str(),
                    m.entries.iter().map(|e| &e.blob[..1]).collect(),
                )
            })
            .collect();
        let two = Tier::Wide(2).manifest_rel();
        let want = [
            (regress.as_str(), vec!["a"]),
            (earlier.as_str(), vec!["b", "c"]),
            (two.as_str(), vec!["d"]),
        ];
        assert_eq!(got, want);
        let one: Vec<String> = wide_prior(&root, 1)
            .unwrap()
            .into_iter()
            .map(|(rel, _)| rel)
            .collect();
        assert_eq!(one, std::slice::from_ref(regress), "shard 1: regress only");
        // Shard 1 needs no earlier shard. With no `wide` directory, a build refused for a missing
        // input leaves none behind, and so does one that fails after its first request.
        let root = base.join("first");
        std::fs::create_dir_all(root.join("tools/corpus/manifests")).unwrap();
        let wide_dir = root.join(jpdf_corpus::WIDE_DIR_REL);
        let first_build = |extra: &[&str]| {
            let mut args = vec!["build", "wide-0001", "--cache", &cache];
            args.extend(extra);
            let a = p(&args).unwrap();
            let c = resolve_cache(a.cache.clone(), None, None, &root).unwrap();
            let host = NoHost::default();
            let got = build_tier(&a, &c, &root, &host, &|| 0);
            (got, host.requests())
        };
        for extra in [&["--repin"][..], &[][..]] {
            let (got, requests) = first_build(extra);
            assert!(got.is_err() && requests == 0, "{extra:?}");
            assert!(
                !wide_dir.exists(),
                "{extra:?}: a refused build made the directory"
            );
        }
        std::fs::write(root.join(regress), "# r\n").unwrap();
        let (got, requests) = first_build(&[]);
        let k = link_kind(got.unwrap_err());
        assert!(
            matches!(k, jpdf_fsio::ReadErrorKind::Io(_)),
            "no pins: {k:?}"
        );
        assert_eq!(requests, 0);
        assert!(!wide_dir.exists());
        // A build that passes every input and then fails on a request leaves none either: the
        // directory is made only when the build publishes (ADR 0050 point 4).
        let (got, requests) = first_build(&["--repin"]);
        let e = got.unwrap_err().to_string();
        assert!(requests >= 1, "{e}");
        assert!(!wide_dir.exists(), "a failed build made the directory");
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// One stored member `name` holding `data`, as a zip archive.
    fn zip1(name: &str, data: &[u8]) -> Vec<u8> {
        let w16 = |b: &mut Vec<u8>, v: usize| {
            b.extend_from_slice(&u16::try_from(v).unwrap().to_le_bytes());
        };
        let w32 = |b: &mut Vec<u8>, v: usize| {
            b.extend_from_slice(&u32::try_from(v).unwrap().to_le_bytes());
        };
        let crc = usize::try_from(archive::crc32(data)).unwrap();
        // version, flags, method, time, date, CRC-32, sizes, name and extra lengths
        let shared = |b: &mut Vec<u8>| {
            for v in [20, 0, 0, 0, 0] {
                w16(b, v);
            }
            for v in [crc, data.len(), data.len()] {
                w32(b, v);
            }
            w16(b, name.len());
            w16(b, 0);
        };
        let mut b = b"PK\x03\x04".to_vec();
        shared(&mut b);
        b.extend_from_slice(name.as_bytes());
        b.extend_from_slice(data);
        let cd = b.len();
        b.extend_from_slice(b"PK\x01\x02");
        w16(&mut b, 20);
        shared(&mut b);
        for v in [0, 0, 0] {
            w16(&mut b, v); // comment length, disk, internal attributes
        }
        w32(&mut b, 0); // external attributes
        w32(&mut b, 0); // local header offset
        b.extend_from_slice(name.as_bytes());
        let end = b.len();
        b.extend_from_slice(b"PK\x05\x06");
        for v in [0, 0, 1, 1] {
            w16(&mut b, v);
        }
        w32(&mut b, end.checked_sub(cd).unwrap());
        w32(&mut b, cd);
        w16(&mut b, 0);
        b
    }

    /// Shard `wide-0001`'s archives from memory, one member each; counts the data reads.
    #[derive(Default)]
    struct Shard {
        files: std::collections::HashMap<String, Vec<u8>>,
        data_reads: std::sync::atomic::AtomicUsize,
        requests: std::sync::atomic::AtomicUsize,
    }

    /// Every member's bytes are this long (a header read is 41 bytes, a tail the archive).
    const MEMBER_LEN: u64 = 11;

    impl Shard {
        fn new() -> Self {
            let src = sources::wide_source(1).unwrap();
            let mut s = Self::default();
            for k in src.sampled() {
                let data = format!("%PDF wide{k:02}");
                let zip = zip1(
                    &format!("{:07}.pdf", k.checked_add(1000).unwrap()),
                    data.as_bytes(),
                );
                s.files.insert(src.archive_url(k), zip);
            }
            s
        }

        fn count(&self, c: &std::sync::atomic::AtomicUsize) -> usize {
            c.load(std::sync::atomic::Ordering::SeqCst)
        }
    }

    impl archive::Ranges for Shard {
        fn length(&self, url: &str) -> Result<u64, String> {
            self.requests
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let f = self.files.get(url).ok_or("HTTP 404")?;
            Ok(u64::try_from(f.len()).unwrap())
        }

        fn read(&self, url: &str, start: u64, len: u64) -> Result<Vec<u8>, String> {
            self.requests
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if len == MEMBER_LEN {
                self.data_reads
                    .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            }
            let f = self.files.get(url).ok_or("HTTP 404")?;
            let s = usize::try_from(start).unwrap();
            let e = s.checked_add(usize::try_from(len).unwrap()).unwrap();
            f.get(s..e).map(<[u8]>::to_vec).ok_or("HTTP 416".into())
        }
    }

    /// ADR 0050 (a) and (b) through `build wide-0001`'s entry: a run its deadline stops after
    /// 5 of the 63 archives exits with the partial status and leaves the checkout as it was (no
    /// `wide` directory, no manifest, no pins); the next run reads only the other 58 and
    /// publishes the files one uninterrupted run writes on another cache. While a store holds
    /// the tier's lock, a build is refused with no request.
    #[test]
    fn a_wide_build_stopped_by_its_deadline_writes_nothing_and_resumes() {
        let base = scratch("build-resume");
        let make = |name: &str| {
            let root = base.join(name);
            std::fs::create_dir_all(root.join("tools/corpus/manifests")).unwrap();
            std::fs::write(root.join(Tier::Regress.manifest_rel()), "# r\n").unwrap();
            root
        };
        let build = |root: &Path, cache: &str, extra: &[&str], host: &Shard| {
            let mut args = vec![
                "build",
                "wide-0001",
                "--repin",
                "--jobs",
                "1",
                "--cache",
                cache,
            ];
            args.extend(extra);
            let a = p(&args).unwrap();
            let c = resolve_cache(a.cache.clone(), None, None, root).unwrap();
            // The clock passes the 1-minute deadline once 5 members are read.
            let now = || {
                if host.count(&host.data_reads) >= 5 {
                    60
                } else {
                    0
                }
            };
            build_tier(&a, &c, root, host, &now)
        };
        let files = |root: &Path| {
            [
                Tier::Wide(1).manifest_rel(),
                Tier::Wide(1).pins_rel().unwrap(),
            ]
            .map(|rel| std::fs::read(root.join(rel)).unwrap())
        };
        let one = make("one");
        let cache_one = base.join("cache-one").display().to_string();
        let host = Shard::new();
        assert_eq!(
            build(&one, &cache_one, &[], &host).unwrap(),
            ExitCode::SUCCESS
        );
        assert_eq!(host.count(&host.data_reads), 63);
        let want = files(&one);
        let two = make("two");
        let cache = base.join("cache-two").display().to_string();
        let host = Shard::new();
        let got = build(&two, &cache, &["--deadline", "1"], &host).unwrap();
        assert_eq!(got, ExitCode::from(PARTIAL));
        assert_eq!(host.count(&host.data_reads), 5);
        assert!(
            !two.join(jpdf_corpus::WIDE_DIR_REL).exists(),
            "the checkout changed"
        );
        let host = Shard::new();
        assert_eq!(build(&two, &cache, &[], &host).unwrap(), ExitCode::SUCCESS);
        assert_eq!(host.count(&host.data_reads), 58);
        assert_eq!(files(&two), want);
        // The lock: held by a store of the same cache and tier, the build makes no request.
        let c = resolve_cache(Some(PathBuf::from(&cache)), None, None, &two).unwrap();
        let held = jpdf_corpus::resume::Store::open(&c, "wide-0001").unwrap();
        let host = Shard::new();
        let e = build(&two, &cache, &[], &host).unwrap_err();
        assert!(matches!(e, Error::Usage(_)), "{e:?}");
        assert_eq!(host.count(&host.requests), 0);
        drop(held);
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// `make_dir` makes a missing directory and refuses a link or a file at a component.
    #[test]
    fn make_dir_refuses_links_and_files() {
        let d = scratch("make-dir");
        make_dir(&d, "a/b").unwrap();
        assert!(d.join("a/b").is_dir());
        make_dir(&d, "a/b").unwrap();
        std::os::unix::fs::symlink(d.join("a"), d.join("l")).unwrap();
        assert!(make_dir(&d, "l/b").is_err());
        assert!(!d.join("a/b/b").exists());
        std::fs::write(d.join("f"), "x").unwrap();
        assert!(make_dir(&d, "f/b").is_err());
        assert!(make_dir(&d, "../x").is_err());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn publish_stages_every_output_before_renaming_any() {
        let d = scratch("publish");
        let (a, b) = (d.join("pins.tsv"), d.join("regress.tsv"));
        std::fs::write(&a, "old pins").unwrap();
        std::fs::write(&b, "old manifest").unwrap();
        // The manifest's staging name is taken: nothing is renamed, the pins' staged file is
        // removed, the planted file is left alone.
        let planted = b.with_extension(format!("tsv.{}.tmp", std::process::id()));
        std::fs::write(&planted, "planted").unwrap();
        assert!(publish(&[(&a, b"new pins"), (&b, b"new manifest")]).is_err());
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "old pins");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "old manifest");
        assert_eq!(std::fs::read_to_string(&planted).unwrap(), "planted");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
        // The second rename fails (its target is a non-empty directory): the first output is
        // renamed, the second's staged file removed.
        std::fs::remove_file(&planted).unwrap();
        let c = d.join("dir.tsv");
        std::fs::create_dir(&c).unwrap();
        std::fs::write(c.join("x"), "x").unwrap();
        assert!(publish(&[(&a, b"pins 2"), (&c, b"manifest 2")]).is_err());
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "pins 2");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
        std::fs::remove_dir_all(&c).unwrap();
        // Free: both are written, nothing staged is left.
        publish(&[(&a, b"new pins"), (&b, b"new manifest")]).unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "new pins");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "new manifest");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_failed_pins_publish_writes_the_old_manifest_back() {
        let root = scratch("outputs");
        std::fs::create_dir_all(root.join("tools/corpus/manifests")).unwrap();
        let out = Outputs::check(&root, Tier::Regress).unwrap();
        // The pins' target is a directory, so its rename fails after the manifest's: the
        // previous manifest is written back.
        std::fs::write(&out.manifest, "old manifest").unwrap();
        std::fs::create_dir(&out.pins).unwrap();
        std::fs::write(out.pins.join("x"), "x").unwrap();
        assert!(out.publish("new manifest", Some("new pins")).is_err());
        assert_eq!(
            std::fs::read_to_string(&out.manifest).unwrap(),
            "old manifest"
        );
        // The manifest swapped for a link after the check: the previous manifest is read as a
        // repository input, so the link is refused and the stand-in's bytes are never written
        // back; the error says the old pair was not restored.
        let stand_in = root.join("stand-in.tsv");
        std::fs::write(&stand_in, "stand-in bytes").unwrap();
        std::fs::remove_file(&out.manifest).unwrap();
        std::os::unix::fs::symlink(&stand_in, &out.manifest).unwrap();
        let e = out
            .publish("new manifest", Some("new pins"))
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("the previous manifest was not written back (reading it: "),
            "{e}"
        );
        assert!(
            e.ends_with(": the new manifest stays with the old pins"),
            "{e}"
        );
        assert_eq!(
            std::fs::read_to_string(&out.manifest).unwrap(),
            "new manifest"
        );
        assert_eq!(
            std::fs::read_to_string(&stand_in).unwrap(),
            "stand-in bytes"
        );
        // Without pins only the manifest is written.
        std::fs::remove_dir_all(&out.pins).unwrap();
        out.publish("manifest 2", None).unwrap();
        assert!(!out.pins.exists());
        assert_eq!(
            std::fs::read_to_string(&out.manifest).unwrap(),
            "manifest 2"
        );
        // With pins, both are written.
        out.publish("manifest 3", Some("pins 3")).unwrap();
        assert_eq!(std::fs::read_to_string(&out.pins).unwrap(), "pins 3");
        assert_eq!(
            std::fs::read_to_string(&out.manifest).unwrap(),
            "manifest 3"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn parses_commands() {
        let a = p(&[
            "fetch", "smoke", "--limit", "3", "--jobs", "2", "--cache", "/c",
        ])
        .unwrap();
        assert_eq!(
            a,
            Args {
                command: "fetch".into(),
                tier: Tier::Smoke,
                cache: Some("/c".into()),
                limit: Some(3),
                jobs: 2,
                repin: false,
                deadline: None,
            }
        );
        let a = p(&["build", "regress"]).unwrap();
        assert_eq!(
            (a.tier, a.cache, a.jobs, a.repin),
            (Tier::Regress, None, 8, false)
        );
        let a = p(&["build", "regress", "--repin", "--jobs", "32"]).unwrap();
        assert_eq!((a.jobs, a.repin), (32, true));
        // --deadline takes 1 to 1440 minutes; none by default.
        assert_eq!(p(&["build", "regress"]).unwrap().deadline, None);
        for n in [1, 50, 1440] {
            let a = p(&["build", "regress", "--deadline", &n.to_string()]).unwrap();
            assert_eq!(a.deadline, Some(n));
        }
        // Every value of --jobs's 1..=MAX_JOBS range is accepted, by both commands (#937).
        for (cmd, tier) in [("fetch", "smoke"), ("build", "regress")] {
            for n in 1..=fetch::MAX_JOBS {
                let a = p(&[cmd, tier, "--jobs", &n.to_string()]).unwrap();
                assert_eq!(a.jobs, n, "{cmd} --jobs {n}");
            }
        }
        let a = p(&["build", "wide-0001", "--repin"]).unwrap();
        assert_eq!(
            (a.command.as_str(), a.tier, a.repin),
            ("build", Tier::Wide(1), true)
        );
        let a = p(&["fetch", "wide-0124", "--limit", "5"]).unwrap();
        assert_eq!((a.tier, a.limit), (Tier::Wide(124), Some(5)));
    }

    #[test]
    fn usage_errors() {
        for (args, want) in [
            (&[][..], "missing command"),
            (&["get"][..], "unknown command"),
            (&["fetch"][..], "missing tier"),
            (&["fetch", "exam"][..], "unknown tier"),
            (&["fetch", "ops/judge/corpus/smoke.tsv"][..], "unknown tier"),
            (&["build", "smoke"][..], "only regress and wide-NNNN"),
            (&["build", "wide-0000"][..], "unknown tier"),
            (&["fetch", "wide-0125"][..], "unknown tier"),
            (&["fetch", "wide-1"][..], "unknown tier"),
            (&["fetch", "wide-0001", "--repin"][..], "unknown flag"),
            (&["build", "regress", "--limit", "3"][..], "unknown flag"),
            (&["fetch", "smoke", "--jobs", "0"][..], "bad --jobs"),
            (&["fetch", "smoke", "--jobs", "33"][..], "bad --jobs"),
            (&["fetch", "smoke", "--limit", "-1"][..], "bad --limit"),
            (&["fetch", "smoke", "--limit"][..], "needs a value"),
            (
                &["fetch", "smoke", "--cache", "a", "--cache", "b"][..],
                "given twice",
            ),
            (&["fetch", "smoke", "--manifest", "x"][..], "unknown flag"),
            (&["fetch", "regress", "--repin"][..], "unknown flag"),
            (
                &["build", "regress", "--repin", "--repin"][..],
                "given twice",
            ),
            (&["build", "regress", "--jobs", "0"][..], "bad --jobs"),
            (&["build", "regress", "--jobs", "33"][..], "bad --jobs"),
            (
                &["build", "regress", "--jobs", "1", "--jobs", "2"][..],
                "given twice",
            ),
            (
                &["build", "regress", "--deadline", "0"][..],
                "bad --deadline",
            ),
            (
                &["build", "regress", "--deadline", "1441"][..],
                "bad --deadline",
            ),
            (
                &["build", "regress", "--deadline", "-1"][..],
                "bad --deadline",
            ),
            (&["build", "regress", "--deadline"][..], "needs a value"),
            (
                &["build", "regress", "--deadline", "5", "--deadline", "5"][..],
                "given twice",
            ),
            (&["fetch", "regress", "--deadline", "5"][..], "unknown flag"),
        ] {
            let e = p(args).unwrap_err();
            assert!(e.contains(want), "{args:?}: {e}");
        }
    }
}
