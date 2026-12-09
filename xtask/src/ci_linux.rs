//! `cargo xtask ci linux --out DIR` (specs/tooling/ci-linux.md, ops/judge/CONTRACT.md §2):
//! eight checks, each run even when an earlier one failed, in the order [`drive`] fixes
//! (ADR 0013, docs/PRINCIPLES.md P4). The exit code is `steps::exit_code` of the log.

use crate::steps::{Log, Outcome};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// Largest snapshot `ci linux` copies into the site.
pub const MAX_SNAPSHOT_BYTES: u64 = 1 << 20;
/// The committed snapshot, relative to the repo root.
pub const SNAPSHOT: &str = "ops/metrics/dashboard.json";

/// The checks of `ci linux`, called only by [`drive`]; none decides the order. Each prints
/// its own lines and returns its outcome.
pub trait Steps {
    /// The web build and Playwright run: removes an earlier `DIR/site/`, writes `e2e.json`
    /// and, after a successful build, `DIR/site/`.
    fn web(&mut self) -> Outcome;
    /// The committed snapshot into `DIR/site/dashboard/` (specs/tooling/dashboard.md item 2).
    fn dashboard(&mut self) -> Outcome;
    /// specs/tooling/check-specs.md.
    fn check_specs(&mut self) -> Outcome;
    /// specs/tooling/check-instructions.md.
    fn instructions(&mut self) -> Outcome;
    /// specs/tooling/reader-lint.md (ADR 0045 Enforcement 2).
    fn reader_lint(&mut self) -> Outcome;
    /// specs/tooling/fuzz.md: the short fuzz run and the `fuzz/` format check.
    fn fuzz(&mut self) -> Outcome;
    /// specs/tooling/arlington.md.
    fn arlington(&mut self) -> Outcome;
    /// specs/tooling/protected-tests.md: the manifest checks and the Linux entries (ADR 0014
    /// task 3).
    fn protected_tests(&mut self) -> Outcome;
    /// specs/tooling/limits.md at `--mib 64` against its baseline (ADR 0017 §4): `Finding`
    /// when a case failed.
    fn limits(&mut self) -> Outcome;
}

/// The order (specs/tooling/ci-linux.md): every step runs; `dashboard` after `web`, which
/// removes and rewrites `DIR/site/`; `check-specs` after `web` has written `e2e.json`.
pub fn drive(s: &mut dyn Steps, mut log: Log) -> Log {
    log.push("web", s.web());
    log.push("dashboard", s.dashboard());
    log.push("check-specs", s.check_specs());
    log.push("check-instructions", s.instructions());
    log.push("reader-lint", s.reader_lint());
    log.push("fuzz", s.fuzz());
    log.push("arlington", s.arlington());
    log.push("protected-tests", s.protected_tests());
    log.push("limits", s.limits());
    log
}

/// What [`copy_into_site`] did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Copied {
    Yes,
    /// No `site/dashboard/` (the web build failed or didn't run).
    NoPage,
    /// No committed snapshot.
    NoSnapshot,
}

/// The `ci linux` step: copies the committed snapshot to `site/dashboard/data.json` when the
/// web build wrote `site/dashboard/`.
pub fn copy_into_site(repo: &Path, site: &Path) -> Result<Copied, String> {
    use std::io::Read as _;
    let dir = site.join("dashboard");
    if !dir.is_dir() {
        return Ok(Copied::NoPage);
    }
    let src = repo.join(SNAPSHOT);
    let file = match jpdf_fsio::open_nonblocking(&src) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Copied::NoSnapshot),
        Err(e) => return Err(format!("open {}: {e}", src.display())),
    };
    let meta = file
        .metadata()
        .map_err(|e| format!("open {}: {e}", src.display()))?;
    if !meta.is_file() {
        return Err(format!("{}: not a regular file", src.display()));
    }
    let mut bytes = Vec::new();
    file.take(MAX_SNAPSHOT_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| format!("read {}: {e}", src.display()))?;
    if u64::try_from(bytes.len()).map_or(true, |n| n > MAX_SNAPSHOT_BYTES) {
        return Err(format!(
            "{}: larger than {MAX_SNAPSHOT_BYTES} bytes",
            src.display()
        ));
    }
    let dst = dir.join("data.json");
    fs::write(&dst, bytes).map_err(|e| format!("write {}: {e}", dst.display()))?;
    Ok(Copied::Yes)
}

/// The dashboard step's outcome and the note it prints (specs/tooling/dashboard.md, Errors).
fn dashboard_outcome(copied: Result<Copied, String>) -> (Outcome, Option<&'static str>) {
    match copied {
        Ok(Copied::Yes) => (Outcome::Ok, None),
        Ok(Copied::NoPage) => (Outcome::Ok, Some("no page, nothing copied")),
        Ok(Copied::NoSnapshot) => (Outcome::Ok, Some("no snapshot, nothing copied")),
        Err(e) => (Outcome::Failed(format!("dashboard: {e}")), None),
    }
}

/// Prints a `Failed` reason as `xtask: <reason>` (the log is not a printing one: the other
/// checks print their own errors in their own form).
fn print_failed(o: &Outcome) {
    if let Outcome::Failed(why) = o {
        eprintln!("xtask: {why}");
    }
}

/// The protected-tests step's outcome from the runner's exit code: it printed every failure
/// itself (its log is a printing one).
fn protected_tests_outcome(code: u8) -> Outcome {
    if code == 0 {
        Outcome::Ok
    } else {
        Outcome::Failed("protected-tests failed".to_owned())
    }
}

/// The real checks, run in the repository `repo` with output under `out` (`DIR`).
pub struct Real {
    pub repo: PathBuf,
    pub out: PathBuf,
}

impl Steps for Real {
    fn web(&mut self) -> Outcome {
        let o = match crate::web::ci(&self.repo, &self.out) {
            Ok(()) => {
                eprintln!("xtask: web: ok");
                Outcome::Ok
            }
            Err(e) => Outcome::Failed(format!("web: {e}")),
        };
        print_failed(&o);
        o
    }

    fn dashboard(&mut self) -> Outcome {
        let (o, note) = dashboard_outcome(copy_into_site(&self.repo, &self.out.join("site")));
        if let Some(note) = note {
            eprintln!("xtask: dashboard: {note}");
        }
        print_failed(&o);
        o
    }

    fn check_specs(&mut self) -> Outcome {
        // `check_specs` prints its own problems.
        failed_unless_success(crate::check_specs(&self.repo), "check-specs failed")
    }

    fn instructions(&mut self) -> Outcome {
        // `instructions::run` prints its own problems.
        failed_unless_success(
            crate::instructions::run(&self.repo),
            "check-instructions failed",
        )
    }

    fn reader_lint(&mut self) -> Outcome {
        // `reader_lint::run` prints its own findings.
        failed_unless_success(crate::reader_lint::run(&self.repo), "reader-lint failed")
    }

    fn fuzz(&mut self) -> Outcome {
        let o = match crate::fuzz::ci(&self.repo) {
            Ok(()) => {
                eprintln!("xtask: fuzz: no crash");
                Outcome::Ok
            }
            Err(e) => Outcome::Failed(format!("fuzz: {e}")),
        };
        print_failed(&o);
        o
    }

    fn arlington(&mut self) -> Outcome {
        // `arlington_cmd` prints its own summary or error.
        failed_unless_success(crate::arlington_cmd(&self.repo), "arlington failed")
    }

    fn protected_tests(&mut self) -> Outcome {
        // The Linux entries, also on a macOS host: `ci linux` stands for the Linux job.
        protected_tests_outcome(crate::protected_tests::run_for(
            &self.repo,
            crate::protected_tests::Platform::Linux,
            &crate::protected_tests::Opts::default(),
        ))
    }

    fn limits(&mut self) -> Outcome {
        // The harness prints a line per case and a summary; a tool failure is printed here.
        let o = limits_outcome(crate::limits::run_at(
            &self.repo,
            &self.out.join("limits"),
            LIMITS_MIB,
        ));
        print_failed(&o);
        o
    }
}

/// The limits step's outcome from the harness's result (specs/tooling/limits.md item 8).
pub(crate) fn limits_outcome(r: Result<bool, String>) -> Outcome {
    match r {
        Ok(true) => Outcome::Ok,
        Ok(false) => Outcome::Finding,
        Err(e) => Outcome::Failed(format!("limits: {e}")),
    }
}

/// `--mib` of the limits step: the smallest, so the step stays short (ADR 0017 §4).
pub const LIMITS_MIB: u64 = 64;

/// `Ok` for a successful exit code, else `Failed(why)`.
fn failed_unless_success(code: ExitCode, why: &str) -> Outcome {
    if code == ExitCode::SUCCESS {
        Outcome::Ok
    } else {
        Outcome::Failed(why.to_owned())
    }
}

/// Runs `ci linux` in `repo` with output under `out`.
pub fn run(repo: &Path, out: &Path) -> ExitCode {
    let mut real = Real {
        repo: repo.to_path_buf(),
        out: out.to_path_buf(),
    };
    ExitCode::from(crate::steps::exit_code(&drive(&mut real, Log::default())))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    const STEPS: [&str; 9] = [
        "web",
        "dashboard",
        "check-specs",
        "check-instructions",
        "reader-lint",
        "fuzz",
        "arlington",
        "protected-tests",
        "limits",
    ];

    /// A fake that records each call and fails the step named `fail`, if any.
    struct Fake {
        calls: Vec<&'static str>,
        fail: Option<&'static str>,
    }

    impl Fake {
        fn step(&mut self, name: &'static str) -> Outcome {
            self.calls.push(name);
            if self.fail == Some(name) {
                Outcome::Failed(format!("{name} broke"))
            } else {
                Outcome::Ok
            }
        }
    }

    impl Steps for Fake {
        fn web(&mut self) -> Outcome {
            self.step("web")
        }
        fn dashboard(&mut self) -> Outcome {
            self.step("dashboard")
        }
        fn check_specs(&mut self) -> Outcome {
            self.step("check-specs")
        }
        fn instructions(&mut self) -> Outcome {
            self.step("check-instructions")
        }
        fn reader_lint(&mut self) -> Outcome {
            self.step("reader-lint")
        }
        fn fuzz(&mut self) -> Outcome {
            self.step("fuzz")
        }
        fn arlington(&mut self) -> Outcome {
            self.step("arlington")
        }
        fn protected_tests(&mut self) -> Outcome {
            self.step("protected-tests")
        }
        fn limits(&mut self) -> Outcome {
            self.step("limits")
        }
    }

    fn drive_with(fail: Option<&'static str>) -> (Vec<&'static str>, Log) {
        let mut fake = Fake {
            calls: Vec::new(),
            fail,
        };
        let log = drive(&mut fake, Log::default());
        (fake.calls, log)
    }

    #[test]
    fn every_step_runs_in_order() {
        let (calls, log) = drive_with(None);
        assert_eq!(calls, STEPS);
        assert_eq!(log.names(), STEPS);
        assert!(log.entries().iter().all(|(_, o)| *o == Outcome::Ok));
        assert_eq!(crate::steps::exit_code(&log), 0);
    }

    /// One run per failing step: the later steps still run, in order, and the run fails.
    #[test]
    fn a_failed_step_fails_the_run_and_the_rest_still_run() {
        for fail in STEPS {
            let (calls, log) = drive_with(Some(fail));
            assert_eq!(calls, STEPS, "{fail} failing");
            assert_eq!(log.names(), STEPS, "{fail} failing");
            for (name, o) in log.entries() {
                let want = if *name == fail {
                    Outcome::Failed(format!("{fail} broke"))
                } else {
                    Outcome::Ok
                };
                assert_eq!(*o, want, "{name} when {fail} fails");
            }
            assert_eq!(crate::steps::exit_code(&log), 1, "{fail} failing");
        }
    }

    #[test]
    fn dashboard_outcomes() {
        assert_eq!(dashboard_outcome(Ok(Copied::Yes)), (Outcome::Ok, None));
        assert_eq!(
            dashboard_outcome(Ok(Copied::NoPage)),
            (Outcome::Ok, Some("no page, nothing copied"))
        );
        assert_eq!(
            dashboard_outcome(Ok(Copied::NoSnapshot)),
            (Outcome::Ok, Some("no snapshot, nothing copied"))
        );
        assert_eq!(
            dashboard_outcome(Err("x: not a regular file".into())),
            (
                Outcome::Failed("dashboard: x: not a regular file".into()),
                None
            )
        );
    }

    /// The real adapter copies into `DIR/site/dashboard/`, and its error is `Failed`.
    #[test]
    fn the_real_dashboard_step_copies_into_out_site() {
        let base =
            std::env::temp_dir().join(format!("xtask-ci-linux-dashboard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (repo, out) = (base.join("repo"), base.join("out"));
        assert!(fs::create_dir_all(repo.join("ops/metrics")).is_ok());
        let snap = repo.join("ops/metrics/dashboard.json");
        assert!(fs::write(&snap, r#"{"version": 1}"#).is_ok());
        // A `dashboard/` directly under DIR (not DIR/site) is not the page.
        assert!(fs::create_dir_all(out.join("dashboard")).is_ok());
        let mut real = Real {
            repo: repo.clone(),
            out: out.clone(),
        };
        assert_eq!(real.dashboard(), Outcome::Ok, "no page yet");
        assert!(!out.join("dashboard/data.json").exists());
        assert!(fs::create_dir_all(out.join("site/dashboard")).is_ok());
        assert_eq!(real.dashboard(), Outcome::Ok);
        assert_eq!(
            fs::read_to_string(out.join("site/dashboard/data.json")).ok(),
            Some(r#"{"version": 1}"#.to_owned())
        );
        assert!(fs::remove_file(&snap).is_ok() && fs::create_dir_all(&snap).is_ok());
        let o = real.dashboard();
        assert!(
            matches!(&o, Outcome::Failed(why) if why.starts_with("dashboard: ") && why.ends_with("not a regular file")),
            "{o:?}"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn copies_the_snapshot_up_to_one_mib() {
        let base =
            std::env::temp_dir().join(format!("xtask-dashboard-copy-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (repo, site) = (base.join("repo"), base.join("site"));
        assert!(fs::create_dir_all(repo.join("ops/metrics")).is_ok());
        let snap = repo.join(SNAPSHOT);
        assert!(fs::write(&snap, "{}").is_ok());
        assert_eq!(
            copy_into_site(&repo, &site),
            Ok(Copied::NoPage),
            "no page: nothing copied"
        );
        assert!(fs::create_dir_all(site.join("dashboard")).is_ok());
        let data = site.join("dashboard/data.json");
        let limit = usize::try_from(MAX_SNAPSHOT_BYTES).unwrap_or(0);
        assert!(fs::write(&snap, vec![b' '; limit]).is_ok());
        assert_eq!(copy_into_site(&repo, &site), Ok(Copied::Yes));
        assert_eq!(
            fs::metadata(&data).map(|m| m.len()).ok(),
            Some(MAX_SNAPSHOT_BYTES)
        );
        assert!(fs::write(&snap, vec![b' '; limit + 1]).is_ok());
        let r = copy_into_site(&repo, &site);
        assert!(
            r.as_ref()
                .is_err_and(|e| e.contains("larger than 1048576 bytes")),
            "{r:?}"
        );
        assert!(fs::remove_file(&snap).is_ok() && fs::create_dir_all(&snap).is_ok());
        let r = copy_into_site(&repo, &site);
        assert!(
            r.as_ref().is_err_and(|e| e.contains("not a regular file")),
            "{r:?}"
        );
        assert!(fs::remove_dir_all(&snap).is_ok());
        assert_eq!(
            copy_into_site(&repo, &site),
            Ok(Copied::NoSnapshot),
            "no snapshot: nothing copied"
        );
        let _ = fs::remove_dir_all(&base);
    }

    /// The real adapter runs the Linux entries whatever the host: in a fixture repo, a
    /// Linux-only entry that writes a marker and a macOS-only entry that exits 1 pass (the
    /// marker shows the first ran); with the Linux script made to exit 1, the step fails. On a
    /// macOS host, an adapter that ran the host's entries would fail the first run.
    #[test]
    fn the_real_protected_tests_step_runs_the_linux_entries() {
        use std::os::unix::fs::PermissionsExt as _;
        let base =
            std::env::temp_dir().join(format!("xtask-ci-linux-ptests-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let put = |rel: &str, text: &str, exec: bool| {
            let p = base.join(rel);
            assert!(p.parent().is_some_and(|d| fs::create_dir_all(d).is_ok()));
            assert!(fs::write(&p, text).is_ok());
            if exec {
                assert!(fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).is_ok());
            }
        };
        put("ops/judge/protected.txt", "ops/driver/\n.github/\n", false);
        put("ops/driver/d.sh", "target\n", false);
        put(".github/workflows/w.yml", "target\n", false);
        put(
            "ops/protected-tests/manifest.toml",
            "[[entry]]\nname = \"on-linux\"\nscript = \"l.sh\"\n\
             targets = [\".github/workflows/w.yml\"]\nplatforms = [\"linux\"]\ntools = []\n\
             [[entry]]\nname = \"on-macos\"\nscript = \"m.sh\"\n\
             targets = [\"ops/driver/d.sh\"]\nplatforms = [\"macos\"]\ntools = []\n",
            false,
        );
        put(
            "ops/protected-tests/l.sh",
            "#!/bin/sh\ntouch ran-linux\n",
            true,
        );
        put("ops/protected-tests/m.sh", "#!/bin/sh\nexit 1\n", true);
        let mut real = Real {
            repo: base.clone(),
            out: base.join("out"),
        };
        assert_eq!(real.protected_tests(), Outcome::Ok);
        assert!(base.join("ran-linux").is_file(), "the Linux entry ran");
        put("ops/protected-tests/l.sh", "#!/bin/sh\nexit 1\n", true);
        assert_eq!(
            real.protected_tests(),
            Outcome::Failed("protected-tests failed".into())
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn protected_tests_outcomes() {
        assert_eq!(protected_tests_outcome(0), Outcome::Ok);
        for code in [1, 2, 4, 75] {
            assert_eq!(
                protected_tests_outcome(code),
                Outcome::Failed("protected-tests failed".into()),
                "exit {code}"
            );
        }
    }

    #[test]
    fn exit_codes_map_to_outcomes() {
        assert_eq!(failed_unless_success(ExitCode::SUCCESS, "x"), Outcome::Ok);
        assert_eq!(
            failed_unless_success(ExitCode::from(1), "x"),
            Outcome::Failed("x".into())
        );
    }

    /// A failed case is a finding (exit 4), a tool failure exit 1 (specs/tooling/ci-linux.md).
    #[test]
    fn limits_outcomes() {
        assert_eq!(limits_outcome(Ok(true)), Outcome::Ok);
        assert_eq!(limits_outcome(Ok(false)), Outcome::Finding);
        assert_eq!(
            limits_outcome(Err("x".into())),
            Outcome::Failed("limits: x".into())
        );
        assert_eq!(LIMITS_MIB, 64);
    }
}
