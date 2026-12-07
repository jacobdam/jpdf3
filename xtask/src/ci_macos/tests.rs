use super::*;
use std::fs;

const STEPS: [&str; 6] = [
    "prepare",
    "xcuitest",
    "release",
    "e2e-json",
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
    fn prepare(&mut self) -> Outcome {
        self.step("prepare")
    }
    fn xcuitest(&mut self) -> Outcome {
        self.step("xcuitest")
    }
    fn release(&mut self) -> Outcome {
        self.step("release")
    }
    fn e2e_json(&mut self) -> Outcome {
        self.step("e2e-json")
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

/// A limits case that fails is a finding: `ci macos` exits 4 when nothing else failed, and 1
/// when a step also failed (specs/tooling/ci-macos.md, Errors).
#[test]
fn a_limits_finding_exits_4_unless_a_step_failed() {
    struct Finds(Option<&'static str>);
    impl Steps for Finds {
        fn prepare(&mut self) -> Outcome {
            self.out("prepare")
        }
        fn xcuitest(&mut self) -> Outcome {
            self.out("xcuitest")
        }
        fn release(&mut self) -> Outcome {
            self.out("release")
        }
        fn e2e_json(&mut self) -> Outcome {
            self.out("e2e-json")
        }
        fn protected_tests(&mut self) -> Outcome {
            self.out("protected-tests")
        }
        fn limits(&mut self) -> Outcome {
            Outcome::Finding
        }
    }
    impl Finds {
        fn out(&self, name: &str) -> Outcome {
            if self.0 == Some(name) {
                Outcome::Failed(name.to_owned())
            } else {
                Outcome::Ok
            }
        }
    }
    let code = |fail| crate::steps::exit_code(&drive(&mut Finds(fail), Log::default()));
    assert_eq!(code(None), 4);
    assert_eq!(code(Some("protected-tests")), 1);
    assert_eq!(code(Some("prepare")), 1);
}

/// One run per failing step: a failed `prepare` skips `xcuitest` and `release` only; any other
/// failing step leaves every later step running, in order. Every such run exits 1.
#[test]
fn a_failed_step_fails_the_run_and_the_rest_still_run() {
    for fail in STEPS {
        let (calls, log) = drive_with(Some(fail));
        let want: Vec<&str> = if fail == "prepare" {
            vec!["prepare", "e2e-json", "protected-tests", "limits"]
        } else {
            STEPS.to_vec()
        };
        assert_eq!(calls, want, "{fail} failing");
        assert_eq!(log.names(), want, "{fail} failing");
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

fn results(pairs: &str) -> BTreeMap<String, Status> {
    // "id=pass id=skip …"
    pairs
        .split_whitespace()
        .filter_map(|p| p.split_once('='))
        .map(|(id, s)| {
            let s = match s {
                "pass" => Status::Pass,
                "skip" => Status::Skip,
                _ => Status::Fail,
            };
            (format!("e2e.macos.{id}"), s)
        })
        .collect()
}

fn known(ids: &str) -> Result<BTreeSet<String>, String> {
    Ok(ids
        .split_whitespace()
        .map(|id| format!("e2e.macos.{id}"))
        .collect())
}

fn errs(list: &[&str]) -> Vec<String> {
    list.iter().map(|e| (*e).to_owned()).collect()
}

#[test]
fn grade_reports_only_its_own_problems() {
    let ok = || Ok(());
    let err = |e: &str| Err(e.to_owned());
    // A clean run: every ID passes, nothing to report.
    let (r, own) = grade(ok(), (results("a=pass b=pass"), vec![]), ok(), known("a b"));
    assert_eq!(r, results("a=pass b=pass"));
    assert!(own.is_empty(), "{own:?}");
    // The earlier steps' errors (test, two read errors, Release) are not repeated; the
    // downgraded first ID is this step's.
    let (r, own) = grade(
        err("test"),
        (results("a=pass b=skip"), errs(&["read 1", "read 2"])),
        err("release"),
        known("a b"),
    );
    assert_eq!(r, results("a=fail b=skip"));
    assert_eq!(own, ["e2e.macos.a: fail"]);
    // Only Release failed: the near miss with one earlier error.
    let (r, own) = grade(
        ok(),
        (results("a=pass"), vec![]),
        err("release"),
        known("a"),
    );
    assert_eq!(r, results("a=fail"));
    assert_eq!(own, ["e2e.macos.a: fail"]);
    // An unknown ID comes first, then the first non-pass it caused.
    let (r, own) = grade(ok(), (results("a=pass z=pass"), vec![]), ok(), known("a"));
    assert_eq!(r, results("a=fail z=fail"));
    assert_eq!(
        own,
        [
            "test ids that no journey lists and that are not harness ids: e2e.macos.z",
            "e2e.macos.a: fail",
        ]
    );
    // With an earlier error too: the earlier one is dropped, the unknown ID kept.
    let (_, own) = grade(err("test"), (results("z=pass"), vec![]), ok(), known("a"));
    assert_eq!(
        own,
        [
            "test ids that no journey lists and that are not harness ids: e2e.macos.z",
            "e2e.macos.z: fail",
        ]
    );
    // Unreadable journeys.
    let (_, own) = grade(ok(), (results("a=pass"), vec![]), ok(), Err("boom".into()));
    assert_eq!(
        own,
        [
            "cannot read the journeys' test ids: boom",
            "e2e.macos.a: fail"
        ]
    );
    // No ID at all, after a test failure (the build broke): reported here.
    let (r, own) = grade(err("test"), (BTreeMap::new(), vec![]), ok(), known("a"));
    assert!(r.is_empty());
    assert_eq!(own, ["XCUITest reported no journey test ids"]);
    // A skip alone fails the step (exit 0 needs every ID `pass`).
    let (_, own) = grade(ok(), (results("a=pass b=skip"), vec![]), ok(), known("a b"));
    assert_eq!(own, ["e2e.macos.b: skip"]);
}

#[test]
fn step_outcomes() {
    assert_eq!(xcuitest_outcome(&Ok(()), &[]), Outcome::Ok);
    assert_eq!(
        xcuitest_outcome(&Err("test".into()), &errs(&["r1", "r2"])),
        Outcome::Failed("test; r1; r2".into())
    );
    assert_eq!(
        xcuitest_outcome(&Ok(()), &errs(&["r1"])),
        Outcome::Failed("r1".into())
    );
    assert_eq!(
        xcuitest_outcome(&Err("test".into()), &[]),
        Outcome::Failed("test".into())
    );
    assert_eq!(protected_tests_outcome(0), Outcome::Ok);
    for code in [1, 2, 4, 75] {
        assert_eq!(
            protected_tests_outcome(code),
            Outcome::Failed("protected-tests failed".into()),
            "exit {code}"
        );
    }
}

/// specs/ui-macos/app-skeleton.md Behavior 5.1 and 5.6 (#76), through the real driver: stale
/// output that can't be removed, then a repository that can't be resolved, each run nothing
/// of the app and still write empty results.
#[test]
fn stale_output_that_cannot_be_removed_still_writes_e2e_json() {
    use crate::web::testutil::{undeletable, unlock};
    let base = std::env::temp_dir().join(format!("xtask-macos-ci-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let out = base.join("out");
    assert!(fs::create_dir_all(&out).is_ok());
    let Some(locked) = undeletable(&out.join("macos.xcresult")) else {
        let _ = fs::remove_dir_all(&base);
        return; // root can remove anything
    };
    assert!(
        fs::write(
            out.join("e2e.json"),
            "{\"results\": {\"e2e.macos.a\": \"pass\"}}\n"
        )
        .is_ok()
    );
    let run = || {
        let mut real = Real::new(&base.join("repo"), &out);
        drive(&mut real, Log::default())
    };
    let first = |log: &Log| log.entries().first().map(|(_, o)| o.clone());
    // The repo doesn't exist either: the app steps don't run, and the stale error is
    // prepare's.
    let log = run();
    assert_eq!(
        log.names(),
        ["prepare", "e2e-json", "protected-tests", "limits"]
    );
    let p = first(&log);
    assert!(
        matches!(&p, Some(Outcome::Failed(why)) if why.starts_with("remove ")),
        "{p:?}"
    );
    assert_eq!(
        log.entries().get(1).map(|(_, o)| o.clone()),
        Some(Outcome::Failed(
            "XCUITest reported no journey test ids".into()
        ))
    );
    assert_eq!(
        fs::read_to_string(out.join("e2e.json")).ok().as_deref(),
        Some("{\"results\": {}}\n")
    );
    assert_eq!(crate::steps::exit_code(&log), 1);
    unlock(&locked);
    // Stale output gone, but the repo can't be resolved: e2e.json is still written.
    let log = run();
    assert_eq!(
        log.names(),
        ["prepare", "e2e-json", "protected-tests", "limits"]
    );
    let p = first(&log);
    assert!(
        matches!(&p, Some(Outcome::Failed(why)) if why.starts_with("resolve ")),
        "{p:?}"
    );
    assert_eq!(
        fs::read_to_string(out.join("e2e.json")).ok().as_deref(),
        Some("{\"results\": {}}\n")
    );
    // The real limits step runs too, and a repository without jpdf-cli is its tool failure.
    let l = log.entries().last().map(|(_, o)| o.clone());
    assert!(
        matches!(&l, Some(Outcome::Failed(why))
            if why.starts_with("limits: ") && why.ends_with("(run from the repository root)")),
        "{l:?}"
    );
    assert_eq!(crate::steps::exit_code(&log), 1);
    let _ = fs::remove_dir_all(&base);
}

/// The real e2e-json adapter writes into the resolved `DIR` what the earlier steps recorded,
/// checked against the prepared repository's journeys: the harness ID and a journey's ID
/// pass; an earlier Release failure downgrades them and fails the step; journeys that can't
/// be read fail it too (R1.1).
#[test]
fn the_real_e2e_json_step_grades_what_the_earlier_steps_recorded() {
    let base = std::env::temp_dir().join(format!("xtask-macos-e2e-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let (repo, out) = (base.join("repo"), base.join("out"));
    let journeys = repo.join("specs/journeys");
    assert!(fs::create_dir_all(&journeys).is_ok());
    let journey = "## J-A-1: a\n- milestone: M1\n- platform: macos\n- test: e2e.macos.a\n";
    assert!(fs::write(journeys.join("a.md"), journey).is_ok());
    let mut real = Real::new(&repo, &out);
    assert_eq!(real.prepare(), Outcome::Ok);
    let harness = || {
        let mut r = BTreeMap::new();
        r.insert("e2e.macos.app_start_empty".to_owned(), Status::Pass);
        r.insert("e2e.macos.a".to_owned(), Status::Pass);
        (r, Vec::new())
    };
    real.read = harness();
    assert_eq!(real.e2e_json(), Outcome::Ok);
    let written = || fs::read_to_string(out.join("e2e.json")).ok();
    assert_eq!(
        written().as_deref(),
        Some(
            "{\"results\": {\n  \"e2e.macos.a\": \"pass\",\n  \"e2e.macos.app_start_empty\": \"pass\"\n}}\n"
        )
    );
    real.read = harness();
    real.shipped = Err("jpdf.app: hardened runtime is off".to_owned());
    assert_eq!(real.e2e_json(), Outcome::Failed("e2e.macos.a: fail".into()));
    assert_eq!(
        written().as_deref(),
        Some(
            "{\"results\": {\n  \"e2e.macos.a\": \"fail\",\n  \"e2e.macos.app_start_empty\": \"fail\"\n}}\n"
        )
    );
    // Journeys that can't be read: named, and no ID passes.
    assert!(fs::write(journeys.join("bad.md"), [0xff_u8]).is_ok());
    real.read = harness();
    let o = real.e2e_json();
    assert!(
        matches!(&o, Outcome::Failed(why)
            if why.starts_with("cannot read the journeys' test ids: ")
                && why.ends_with("; e2e.macos.a: fail")),
        "{o:?}"
    );
    assert!(fs::remove_file(journeys.join("bad.md")).is_ok());
    // The step took the recorded results: a second call sees none.
    assert_eq!(
        real.e2e_json(),
        Outcome::Failed("XCUITest reported no journey test ids".into())
    );
    // A `DIR/e2e.json` that can't be written fails the step, write error first.
    assert!(fs::remove_file(out.join("e2e.json")).is_ok());
    assert!(fs::create_dir_all(out.join("e2e.json")).is_ok());
    real.read = harness();
    let o = real.e2e_json();
    assert!(
        matches!(&o, Outcome::Failed(why) if why.starts_with("write ") && !why.contains("; ")),
        "{o:?}"
    );
    let _ = fs::remove_dir_all(&base);
}

/// The real adapter runs the macOS entries whatever the host: in a fixture repo, a
/// macOS-only entry that writes a marker and a Linux-only entry that exits 1 pass (the marker
/// shows the first ran); with the macOS script made to exit 1, the step fails. On a Linux
/// host, an adapter that ran the host's entries would fail the first run; on macOS, one that
/// ran the Linux entries would.
#[test]
fn the_real_protected_tests_step_runs_the_macos_entries() {
    use std::os::unix::fs::PermissionsExt as _;
    let base = std::env::temp_dir().join(format!("xtask-ci-macos-ptests-{}", std::process::id()));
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
        "[[entry]]\nname = \"on-macos\"\nscript = \"m.sh\"\n\
         targets = [\"ops/driver/d.sh\"]\nplatforms = [\"macos\"]\ntools = []\n\
         [[entry]]\nname = \"on-linux\"\nscript = \"l.sh\"\n\
         targets = [\".github/workflows/w.yml\"]\nplatforms = [\"linux\"]\ntools = []\n",
        false,
    );
    put(
        "ops/protected-tests/m.sh",
        "#!/bin/sh\ntouch ran-macos\n",
        true,
    );
    put("ops/protected-tests/l.sh", "#!/bin/sh\nexit 1\n", true);
    let mut real = Real::new(&base, &base.join("out"));
    assert_eq!(real.protected_tests(), Outcome::Ok);
    assert!(base.join("ran-macos").is_file(), "the macOS entry ran");
    put("ops/protected-tests/m.sh", "#!/bin/sh\nexit 1\n", true);
    assert_eq!(
        real.protected_tests(),
        Outcome::Failed("protected-tests failed".into())
    );
    let _ = fs::remove_dir_all(&base);
}
