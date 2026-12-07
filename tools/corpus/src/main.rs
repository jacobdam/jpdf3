//! `jpdf-corpus build|fetch` (specs/tooling/corpus.md).
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use jpdf_corpus::{
    Error, Tier, archive, build, fetch, manifest, repo_root, resolve_cache, sources, sub_dir,
};

const USAGE: &str = "usage: jpdf-corpus build regress [--cache DIR] [--jobs J] [--repin]\n       \
     jpdf-corpus fetch <smoke|regress> [--cache DIR] [--limit N] [--jobs J]";

/// The judge's infrastructure marker (CONTRACT; `ops/judge/lib/common.py`).
const INFRA_MARKER: &str = "JUDGE-INFRA-FAILURE";

#[derive(Debug, PartialEq)]
struct Args {
    command: String,
    tier: Tier,
    cache: Option<PathBuf>,
    limit: Option<usize>,
    jobs: usize,
    repin: bool,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut it = args.iter();
    let command = it.next().ok_or("missing command")?.clone();
    if command != "build" && command != "fetch" {
        return Err(format!("unknown command {command:?}"));
    }
    let tier_name = it.next().ok_or("missing tier")?;
    let tier = Tier::parse(tier_name).ok_or_else(|| format!("unknown tier {tier_name:?}"))?;
    if command == "build" && tier != Tier::Regress {
        return Err(format!("build supports only regress, not {tier_name:?}"));
    }
    let (mut cache, mut limit, mut jobs, mut repin) = (None, None, None, false);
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
    })
}

/// Writes each `(out, text)` to a new `.tmp` file next to `out` (`create_new`, a name holding
/// the process id, so a file or symlink planted there is never written through), and only
/// when every one is written renames them all, in order: a failure while staging leaves every
/// output as it was, and any failure removes the staged files not yet renamed.
fn publish(outputs: &[(&Path, &str)]) -> Result<(), Error> {
    use std::io::Write;
    let mut staged: Vec<(PathBuf, &Path)> = Vec::new();
    let unstage = |staged: &[(PathBuf, &Path)]| {
        for (tmp, _) in staged {
            let _ = std::fs::remove_file(tmp);
        }
    };
    for &(out, text) in outputs {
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
        if let Err(e) = file
            .write_all(text.as_bytes())
            .and_then(|()| file.sync_all())
        {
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

/// `build regress` (items 5 and 10): the git sources, then the archive sample against the
/// pins (recorded instead with `--repin`).
fn build_regress(a: &Args, cache: &Path, root: &Path) -> Result<ExitCode, Error> {
    // Both outputs go to the real manifests directory, checked before any work (no symlink
    // on its path, so a build never writes elsewhere in the repository).
    let dir = archive::repo_path(root, archive::MANIFESTS_REL)?;
    let out_pins = dir.join("archive-pins.tsv");
    let manifest_path = dir.join("regress.tsv");
    let mut groups = Vec::new();
    for src in sources::REGRESS {
        let files = build::list_source(cache, &src)?;
        eprintln!("{}: {} PDFs", src.name, files.len());
        groups.push(build::Group::git(&src, &files));
    }
    let pins = if a.repin {
        None
    } else {
        Some(archive::load_repo_pins(root)?)
    };
    let reader = archive::Curl(fetch::Options {
        jobs: a.jobs,
        ..fetch::Options::default()
    });
    let (archive_groups, read) =
        archive::sample(&reader, &sources::REGRESS_ARCHIVES, pins.as_deref(), a.jobs)?;
    groups.extend(archive_groups);
    let m = build::merge(a.tier.name(), &groups)?;
    // Checked before either file is written: a manifest fetch would refuse is never written.
    let text = build::render(&m)?;
    let pins_text = archive::write_pins(&read);
    // The manifest is renamed first: if the pins' rename then fails, the old pins stay, and
    // the next build fails on each archive they no longer match.
    let mut outputs = vec![(manifest_path.as_path(), text.as_str())];
    if a.repin {
        outputs.push((out_pins.as_path(), pins_text.as_str()));
    }
    publish(&outputs)?;
    let bytes: u64 = m
        .entries
        .iter()
        .map(|e| e.size)
        .fold(0, u64::saturating_add);
    eprintln!(
        "{}: {} files, {bytes} bytes",
        a.tier.manifest_rel(),
        m.entries.len()
    );
    Ok(ExitCode::SUCCESS)
}

fn run(a: Args) -> Result<ExitCode, Error> {
    let root = repo_root();
    let cache = resolve_cache(
        a.cache.clone(),
        std::env::var_os("JPDF_CORPUS_CACHE").map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
        &root,
    )?;
    if a.command == "build" {
        return build_regress(&a, &cache, &root);
    }
    let m = manifest::load(&a.tier.manifest())?;
    let entries = fetch::select(m.entries, a.limit);
    let dir = sub_dir(&cache, a.tier.name())?;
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
    match run(parsed) {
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

    #[test]
    fn publish_stages_every_output_before_renaming_any() {
        let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/publish-test");
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let (a, b) = (d.join("pins.tsv"), d.join("regress.tsv"));
        std::fs::write(&a, "old pins").unwrap();
        std::fs::write(&b, "old manifest").unwrap();
        // The manifest's staging name is taken: nothing is renamed, the pins' staged file is
        // removed, the planted file is left alone.
        let planted = b.with_extension(format!("tsv.{}.tmp", std::process::id()));
        std::fs::write(&planted, "planted").unwrap();
        assert!(publish(&[(&a, "new pins"), (&b, "new manifest")]).is_err());
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "old pins");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "old manifest");
        assert_eq!(std::fs::read_to_string(&planted).unwrap(), "planted");
        let mut left: Vec<_> = std::fs::read_dir(&d)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        left.sort();
        assert_eq!(left.len(), 3, "{left:?}");
        // The second rename fails (its target is a directory): the first output is renamed,
        // the second's staged file removed.
        std::fs::remove_file(&planted).unwrap();
        let c = d.join("dir.tsv");
        std::fs::create_dir(&c).unwrap();
        std::fs::write(c.join("x"), "x").unwrap();
        assert!(publish(&[(&a, "pins 2"), (&c, "manifest 2")]).is_err());
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "pins 2");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 3);
        std::fs::remove_dir_all(&c).unwrap();
        std::fs::write(&planted, "planted").unwrap();
        // Free: both are written.
        std::fs::remove_file(&planted).unwrap();
        publish(&[(&a, "new pins"), (&b, "new manifest")]).unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "new pins");
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "new manifest");
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 2);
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
            }
        );
        let a = p(&["build", "regress"]).unwrap();
        assert_eq!(
            (a.tier, a.cache, a.jobs, a.repin),
            (Tier::Regress, None, 8, false)
        );
        let a = p(&["build", "regress", "--repin", "--jobs", "32"]).unwrap();
        assert_eq!((a.jobs, a.repin), (32, true));
    }

    #[test]
    fn usage_errors() {
        for (args, want) in [
            (&[][..], "missing command"),
            (&["get"][..], "unknown command"),
            (&["fetch"][..], "missing tier"),
            (&["fetch", "exam"][..], "unknown tier"),
            (&["fetch", "ops/judge/corpus/smoke.tsv"][..], "unknown tier"),
            (&["build", "smoke"][..], "only regress"),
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
        ] {
            let e = p(args).unwrap_err();
            assert!(e.contains(want), "{args:?}: {e}");
        }
    }
}
