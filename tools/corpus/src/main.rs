//! `jpdf-corpus build|fetch` (specs/tooling/corpus.md).
#![forbid(unsafe_code)]

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use jpdf_corpus::{
    Error, Tier, build, fetch, manifest, repo_root, resolve_cache, sources, sub_dir,
};

const USAGE: &str = "usage: jpdf-corpus build regress [--cache DIR]\n       \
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
    let (mut cache, mut limit, mut jobs) = (None, None, None);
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
            "--jobs" if command == "fetch" => {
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
    })
}

/// The command on the checkout at `root` (in `main`, [`repo_root`]; ADR 0044 Enforcement 1:
/// a test runs it on a scratch tree).
fn run(a: Args, root: &Path) -> Result<ExitCode, Error> {
    let cache = resolve_cache(
        a.cache,
        std::env::var_os("JPDF_CORPUS_CACHE").map(PathBuf::from),
        std::env::var_os("HOME").map(PathBuf::from),
        root,
    )?;
    if a.command == "build" {
        let mut lists = Vec::new();
        for src in sources::REGRESS {
            let files = build::list_source(&cache, &src)?;
            eprintln!("{}: {} PDFs", src.name, files.len());
            lists.push((src, files));
        }
        let m = build::merge(a.tier.name(), &lists)?;
        let out = root.join(a.tier.manifest_rel());
        let tmp = out.with_extension("tsv.tmp");
        let io = |source| Error::Io {
            path: out.display().to_string(),
            source,
        };
        std::fs::write(&tmp, manifest::write(&m)).map_err(io)?;
        std::fs::rename(&tmp, &out).map_err(io)?;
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
        return Ok(ExitCode::SUCCESS);
    }
    let m = a.tier.load(root)?;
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
        let rel = Tier::Regress.manifest_rel();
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
                jobs: 2
            }
        );
        let a = p(&["build", "regress"]).unwrap();
        assert_eq!((a.tier, a.cache, a.jobs), (Tier::Regress, None, 8));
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
        ] {
            let e = p(args).unwrap_err();
            assert!(e.contains(want), "{args:?}: {e}");
        }
    }
}
