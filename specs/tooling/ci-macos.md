# `cargo xtask ci macos`: the order of its checks

Area: tooling
ISO 32000-2 clauses: none (project tooling)
Journeys: none (it runs the journeys' macOS E2E tests; ops/judge/CONTRACT.md §2)
Status: implemented

## Behavior
`cargo xtask ci macos --out DIR` (ops/judge/CONTRACT.md §2) runs the macOS app's checks
(specs/ui-macos/app-skeleton.md Behavior 5), the macOS entries of the protected-tests
manifest (ADR 0014 task 4, #426) and the limits harness with the macOS footprint (ADR 0017 §4,
task 9, #518). Since #426 the order is decided by one driver,
`ci_macos::drive` in `xtask/src/ci_macos.rs`, which records each step's result as a
`steps::Outcome` under its name; the exit code is `steps::exit_code` of that log
(docs/PRINCIPLES.md P4, ADR 0013). The steps, and why the order is fixed:

1. `prepare`: creates `DIR`, removes an earlier `DIR/e2e.json` and `DIR/macos.xcresult`, and
   resolves the repository root (app-skeleton Behavior 5.1). When it fails, steps 2 and 3 don't
   run: they would write where it couldn't clear, or build from a root it couldn't resolve.
2. `xcuitest`: the project and `xcodebuild` checks, `xcodebuild test` into
   `DIR/macos.xcresult`, and reading the bundle's test cases (Behavior 5.2 to 5.4). It fails on
   the `xcodebuild` error and on every error reading the bundle (an unmapped test case, an
   unknown result), joined by `; `.
3. `release`: the Release build and its signature, hardened-runtime and entitlement checks
   (Behavior 5.5). It runs even when `xcuitest` failed, so one run shows both.
4. `e2e-json`: grades what steps 2 and 3 recorded and writes `DIR/e2e.json` (Behavior 5.6). It
   runs even when `prepare` failed, so `DIR` gets (empty) results whenever it can be written,
   and after steps 2 and 3, since any error of theirs turns every `pass` into `fail`. It fails
   on its own problems only, in this order: `DIR/e2e.json` can't be written; an ID that no
   journey lists and that isn't a harness ID, or journeys that can't be read; no ID at all
   (`XCUITest reported no journey test ids`); the first ID that isn't `pass` (`<id>: fail` or
   `<id>: skip`). The errors of steps 2 and 3 are theirs and aren't repeated. When `prepare`
   failed, no journey is read (no ID was reported, so none can be unknown).
5. `protected-tests`: the tests of protected files (specs/tooling/protected-tests.md; ADR 0014
   task 4): the runner's manifest checks for every entry, and the entries listed for `macos`
   run against their targets on the checked-out tree (`protected_tests::run_for` with
   `Platform::Macos`). It runs the macOS entries whatever the host, as `ci linux` runs the
   Linux ones. It needs nothing the app's steps write and runs whatever failed before them
   ("after the app tests", ADR 0014 task 4).
6. `limits`: `cargo xtask limits` at `--mib 64` into `DIR/limits` (specs/tooling/limits.md,
   `limits::run_at`), against the host's `macos-<major>` entry of
   `ops/metrics/limits-peaks.json` (`macos-15` on the hosted runner, limits.md item 6): on a macOS
   host each run goes through `/usr/bin/time -l`, its footprint is checked against the
   2 GiB − 64 MiB ceiling and its baseline, and `re-resolve` (#165) runs (limits.md items 4 to
   6). It is `Finding` when a case fails (exit 4) and `Failed` on a tool failure, as `ci
   linux`'s step 7 (`ci_linux::limits_outcome`). It needs nothing the earlier steps write and
   runs whatever failed before, so it comes last (about 13 s on the Mac mini, writing the
   files included, plus the release build of `jpdf-cli`, and one more run of each case whose
   first run ends `over_footprint`, limits.md item 6). Like the rest of `ci macos` it
   runs on pushes to main, nightly and `workflow_dispatch`, not on pull requests, so a
   macOS-only regression is found after its merge (ADR 0017 §4). On a Linux host it runs the
   Linux rules against the `linux` entry, as `ci linux` does.

Each step's `Failed` reason prints on stderr as `xtask: macos: <reason>` when the step ends
(`Log::printing`), and a run whose every step is `Ok` ends with `xtask: macos: ok`. The limits
step prints the harness's lines (`xtask: limits: <case>: <status> (…, footprint F, baseline
B)` and its summary); a tool failure prints as `xtask: macos: limits: <reason>`. The app's
own lines (`xtask: Xcode …`, the step headers, `xtask: macos: jpdf.app: hardened runtime, …`,
`xtask: wrote DIR/e2e.json (N macos test ids)`) are unchanged. `protected-tests` prints the
runner's lines (`xtask: protected-tests: <entry>: ok`, `… not run (not listed for macos)`, or
the failure) and the scripts' output, then `xtask: macos: protected-tests failed` when it
fails.

Before #426, `macos::ci` ran the same app checks in the same order and returned its first
error, which `main` printed. `e2e.json` is the same for the same app results, and so is the
app's part of the exit code (0 only if every app check passed and every ID is `pass`, else 1);
the new `protected-tests` step can also make it 1. The summary changed from the first error
(and the later ones after it) to one line per failed step. One case differs: when `DIR` can
be created but not resolved, `macos::ci` wrote no `e2e.json`, and `e2e-json` now tries the
unresolved path.

## Persistence
None: the steps write only under `DIR`, `target/xtask-macos/` (derived data) and what the
protected-tests scripts write in their own scratch directories.

## Undo
Not applicable.

## Errors
Every step's failure is `Failed` (exit 1; `protected-tests failed` for the protected-tests
step, whose runner exit code is anything but 0), except a failed limits case, which is a
finding (exit 4, unless another step failed: then 1). No step of `ci macos` is an
infrastructure failure (75). Before #518 no step was a finding. A failed step doesn't stop the later ones, except `prepare`,
which stops `xcuitest` and `release` only. The app's errors are app-skeleton's (Errors).

## Limits
No new limit. The app's steps keep theirs (app-skeleton Limits: the 16 MiB tool-output cap,
boundary-tested in `xtask/src/macos.rs`); the limits step keeps the harness's
(specs/tooling/limits.md Limits). The driver runs at most six steps, no loop (the
protected-tests runner loops over the manifest's entries, within its own limits,
specs/tooling/protected-tests.md).

## Security
Inputs are the repository's own files and the tools' output, as before #426. The
protected-tests step runs the manifest's scripts, which are repository files reviewed in the
strict lane (ADR 0014, Lane), and writes nothing at a protected path (CONSTITUTION 12; the
runner opens no target for writing). Self-check:
- Arithmetic: `grade` adds three counts of earlier errors with `saturating_add` and splits
  at the smaller of that sum and the error count, so no input can make it panic.
- What broken implementation still passes? A driver that skips a step after a failure (other
  than the two `prepare` stops), runs `xcuitest` or `release` after a failed `prepare`, or
  swaps two steps fails the recording-fake tests (the full order with every step `Ok`, and
  each step failing alone, six runs). One that drops the limits step's finding or ranks it over
  a failure fails `a_limits_finding_exits_4_unless_a_step_failed`; a real limits adapter that
  maps a tool failure to `Ok` fails the real driver test (a repository without jpdf-cli). A `grade` that repeats an earlier step's error, drops
  an unknown ID or the first non-pass, or reports nothing for an empty run fails its table
  test. A protected-tests adapter that runs the Linux entries fails its adapter test on any
  host (the fixture's Linux-only script exits 1); one that runs the host's entries fails it
  on a Linux host (on macOS the two are the same run). One that maps a runner failure to `Ok`
  fails the same test's second half and the exit-code mapping test. An e2e-json adapter that
  writes elsewhere than `DIR`, keeps a `pass` after a Release failure, skips the prepared
  repository's journeys (any journey ID would then be unknown) or drops their read error, or
  maps a write error to `Ok` fails its adapter test. A `main` that bypasses the driver, or a
  real `xcuitest` or `release` adapter that maps an error to `Ok`, still passes: the real
  wiring is reviewer vigilance (P4, "Enforced by"), and the PR's hosted runs show it once.
- Filters, gates, parsers, rules: the one rule is "every step runs, in this order, except
  `xcuitest` and `release` after a failed `prepare`"; it has the should-run cases above and
  the near miss (`prepare` failing alone runs `e2e-json`, `protected-tests` and `limits`). The
  limits rules are the harness's (specs/tooling/limits.md Security).
- What the tests can't see: the app's real checks (app-skeleton Tests and the XCUITest
  suite), and that the hosted `macos-15` runner finds every macOS entry's tools (`bash`,
  `git`, `jq`, `perl`, `ps`, a `python3.11` or later), and the limits step's footprints there
  against the Mac mini's baseline: shown by the PR's dispatched run, not a test.

## Accessibility
Not applicable (a command-line tool).

## Platforms
macOS: the hosted `macos-15` runner (`project-macos`, on pushes to main, nightly and
`workflow_dispatch`, not on pull requests) and the Mac mini by hand (its UI tests need an
unlocked console). The driver has no platform code.

## Performance
The app's steps as before; the protected-tests step adds the macOS entries' scripts, about
2.5 minutes on the Mac mini (specs/tooling/protected-tests.md Performance); the limits step
the release build of `jpdf-cli` and about 13 s of cases on the Mac mini.

## Tests
`xtask/src/ci_macos/tests.rs`: the order with every step `Ok` (exit 0); each step failing
alone: a failed `prepare` runs `e2e-json`, `protected-tests` and `limits` only, any other runs
all six in order, each exit 1; a limits finding alone exits 4, and 1 with a failed
`protected-tests` or `prepare`; `grade`'s table (a clean run, earlier errors not repeated, an unknown
ID with and without an earlier error, unreadable journeys, no ID, a skip); the xcuitest and
protected-tests mappings; the real driver and adapter with stale output that can't be
removed and then an unresolvable root (both write empty `e2e.json`, exit 1, the app steps
not run, the real limits step `Failed` for the missing jpdf-cli); the real e2e-json adapter (the harness ID and a fixture journey's ID pass, a
Release failure downgrades them, unreadable journeys fail the step, the recorded results are
taken, an unwritable `e2e.json` fails first); and the real
protected-tests adapter in a fixture repo (a macOS-only entry that writes a marker and a
Linux-only entry that exits 1 give `Ok` with the marker written; the macOS script made to
exit 1 gives `Failed`). `xtask/src/macos.rs` keeps the app's pure checks and their tests.
