//! `cargo xtask ci macos --out DIR` (specs/tooling/ci-macos.md, ops/judge/CONTRACT.md §2):
//! the macOS app's checks (specs/ui-macos/app-skeleton.md Behavior 5), the macOS entries of
//! the protected-tests manifest (ADR 0014 task 4) and the limits harness with the macOS
//! footprint (ADR 0017 §4, task 9), in the order [`drive`] fixes (ADR 0013,
//! docs/PRINCIPLES.md P4). The exit code is `steps::exit_code` of the log.

use crate::macos::{check_release, graded, read_results, run_tests};
use crate::steps::{Log, Outcome};
use crate::web::{Status, remove_stale, render_e2e};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// The checks of `ci macos`, called only by [`drive`]; none decides the order. Each prints
/// its own lines and returns its outcome; a later step reads what an earlier one recorded in
/// the adapter.
pub trait Steps {
    /// Creates `DIR`, removes an earlier `DIR/e2e.json` and `DIR/macos.xcresult`, and resolves
    /// the repository root (app-skeleton Behavior 5.1).
    fn prepare(&mut self) -> Outcome;
    /// `xcodebuild test` and the result bundle's test cases (Behavior 5.2 to 5.4).
    fn xcuitest(&mut self) -> Outcome;
    /// The Release build's signatures, hardened runtime and entitlements (Behavior 5.5).
    fn release(&mut self) -> Outcome;
    /// Grades what the steps before it recorded and writes `DIR/e2e.json` (Behavior 5.6).
    fn e2e_json(&mut self) -> Outcome;
    /// specs/tooling/protected-tests.md: the manifest checks and the macOS entries (ADR 0014
    /// task 4).
    fn protected_tests(&mut self) -> Outcome;
    /// specs/tooling/limits.md at `--mib 64` against its baseline, with the footprint rules on
    /// a macOS host (ADR 0017 §4): `Finding` when a case fails, `Failed` on a tool failure.
    fn limits(&mut self) -> Outcome;
}

/// The order (specs/tooling/ci-macos.md): `xcuitest` and `release` run only after `prepare`
/// (they write where it cleared); `release` runs even when `xcuitest` failed; `e2e-json`
/// after both, since their results grade it, and even when `prepare` failed, so `DIR` gets
/// (empty) results; then `protected-tests` and `limits`, whatever failed before.
pub fn drive(s: &mut dyn Steps, mut log: Log) -> Log {
    if log.proceed("prepare", s.prepare()) {
        log.push("xcuitest", s.xcuitest());
        log.push("release", s.release());
    }
    log.push("e2e-json", s.e2e_json());
    log.push("protected-tests", s.protected_tests());
    log.push("limits", s.limits());
    log
}

/// `Failed` with every error joined by `; `, or `Ok` when there is none.
fn failed_with(errors: &[String]) -> Outcome {
    if errors.is_empty() {
        Outcome::Ok
    } else {
        Outcome::Failed(errors.join("; "))
    }
}

/// The xcuitest step's outcome: the `xcodebuild test` error first, then each error reading
/// the result bundle.
fn xcuitest_outcome(tests: &Result<(), String>, read_errors: &[String]) -> Outcome {
    let mut errors: Vec<String> = tests.as_ref().err().into_iter().cloned().collect();
    errors.extend(read_errors.iter().cloned());
    failed_with(&errors)
}

/// What `e2e.json` gets (`macos::graded`: any earlier error downgrades every `pass`) and the
/// e2e-json step's own problems, in order: an ID no journey lists (or unreadable journeys),
/// no ID at all, the first ID that isn't `pass`. The errors of the earlier steps are theirs
/// and are not repeated here.
pub fn grade(
    tests: Result<(), String>,
    read: (BTreeMap<String, Status>, Vec<String>),
    shipped: Result<(), String>,
    known: Result<BTreeSet<String>, String>,
) -> (BTreeMap<String, Status>, Vec<String>) {
    // `final_results` puts exactly these first: the test error, the read errors, the Release
    // error.
    let earlier = usize::from(tests.is_err())
        .saturating_add(read.1.len())
        .saturating_add(usize::from(shipped.is_err()));
    let (results, mut errors) = graded(tests, read, shipped, known);
    let mut own = errors.split_off(earlier.min(errors.len()));
    if results.is_empty() {
        own.push("XCUITest reported no journey test ids".to_owned());
    }
    if let Some((id, s)) = results.iter().find(|(_, s)| **s != Status::Pass) {
        own.push(format!("{id}: {}", s.as_str()));
    }
    (results, own)
}

/// The protected-tests step's outcome from the runner's exit code: it printed every failure
/// itself.
fn protected_tests_outcome(code: u8) -> Outcome {
    if code == 0 {
        Outcome::Ok
    } else {
        Outcome::Failed("protected-tests failed".to_owned())
    }
}

/// The real checks, run in the repository `repo` with output under `out` (`DIR`).
pub struct Real {
    repo: PathBuf,
    out: PathBuf,
    /// The resolved repository root and `DIR`, once `prepare` succeeded.
    ready: Option<(PathBuf, PathBuf)>,
    tests: Result<(), String>,
    read: (BTreeMap<String, Status>, Vec<String>),
    shipped: Result<(), String>,
}

impl Real {
    pub fn new(repo: &Path, out: &Path) -> Real {
        Real {
            repo: repo.to_path_buf(),
            out: out.to_path_buf(),
            ready: None,
            tests: Ok(()),
            read: (BTreeMap::new(), Vec::new()),
            shipped: Ok(()),
        }
    }

    /// Derived data stays out of `DIR` (CI uploads `DIR` as an artifact).
    fn derived(repo: &Path) -> PathBuf {
        repo.join("target").join("xtask-macos")
    }
}

impl Steps for Real {
    fn prepare(&mut self) -> Outcome {
        let ready = fs::create_dir_all(&self.out)
            .map_err(|e| format!("create {}: {e}", self.out.display()))
            .and_then(|()| {
                fs::canonicalize(&self.out)
                    .map_err(|e| format!("resolve {}: {e}", self.out.display()))
            })
            .and_then(|out| {
                // From here on `DIR` is the resolved one, so e2e-json writes there even when
                // the rest fails.
                self.out.clone_from(&out);
                remove_stale(&[&out.join("e2e.json"), &out.join("macos.xcresult")])?;
                let repo = fs::canonicalize(&self.repo)
                    .map_err(|e| format!("resolve {}: {e}", self.repo.display()))?;
                Ok((repo, out))
            });
        match ready {
            Ok(r) => {
                self.ready = Some(r);
                Outcome::Ok
            }
            Err(e) => Outcome::Failed(e),
        }
    }

    fn xcuitest(&mut self) -> Outcome {
        let Some((repo, out)) = &self.ready else {
            return Outcome::Failed("xcuitest: not prepared".to_owned());
        };
        let bundle = out.join("macos.xcresult");
        self.tests = run_tests(repo, &Self::derived(repo), &bundle);
        self.read = read_results(&bundle);
        xcuitest_outcome(&self.tests, &self.read.1)
    }

    fn release(&mut self) -> Outcome {
        let Some((repo, _)) = &self.ready else {
            return Outcome::Failed("release: not prepared".to_owned());
        };
        self.shipped = check_release(repo, &Self::derived(repo));
        let errors: Vec<String> = self.shipped.as_ref().err().into_iter().cloned().collect();
        failed_with(&errors)
    }

    fn e2e_json(&mut self) -> Outcome {
        let known = match &self.ready {
            Some((repo, _)) => crate::specs::journey_test_ids(repo),
            // Not prepared: the app steps didn't run, so there is no ID to check (and any ID
            // would be unknown to an empty set, so it couldn't pass).
            None => Ok(BTreeSet::new()),
        };
        let (results, mut own) = grade(
            std::mem::replace(&mut self.tests, Ok(())),
            std::mem::take(&mut self.read),
            std::mem::replace(&mut self.shipped, Ok(())),
            known,
        );
        let e2e_json = self.out.join("e2e.json");
        match fs::write(&e2e_json, render_e2e(&results)) {
            Ok(()) => eprintln!(
                "xtask: wrote {} ({} macos test ids)",
                e2e_json.display(),
                results.len()
            ),
            Err(e) => own.insert(0, format!("write {}: {e}", e2e_json.display())),
        }
        failed_with(&own)
    }

    fn protected_tests(&mut self) -> Outcome {
        // The macOS entries, also on a Linux host: `ci macos` stands for the macOS job.
        protected_tests_outcome(crate::protected_tests::run_for(
            &self.repo,
            crate::protected_tests::Platform::Macos,
            &crate::protected_tests::Opts::default(),
        ))
    }

    fn limits(&mut self) -> Outcome {
        // `DIR` as given: the harness creates `DIR/limits` itself, so it runs (and fails on
        // its own) when `prepare` couldn't resolve `DIR`. It prints a line per case and a
        // summary; a tool failure prints through the log as `xtask: macos: limits: …`.
        crate::ci_linux::limits_outcome(crate::limits::run_at(
            &self.repo,
            &self.out.join("limits"),
            crate::ci_linux::LIMITS_MIB,
        ))
    }
}

/// Runs `ci macos` in `repo` with output under `out`; prints `xtask: macos: ok` when every
/// step passed. Each `Failed` reason prints as `xtask: macos: <reason>` when its step ends.
pub fn run(repo: &Path, out: &Path) -> u8 {
    let mut real = Real::new(repo, out);
    let code = crate::steps::exit_code(&drive(&mut real, Log::printing("xtask: macos: ")));
    if code == 0 {
        eprintln!("xtask: macos: ok");
    }
    code
}

#[cfg(test)]
mod tests;
