# `cargo xtask ci linux`: the order of its checks

Area: tooling
ISO 32000-2 clauses: none (project tooling)
Journeys: none (it runs the journeys' web E2E tests; ops/judge/CONTRACT.md §2)
Status: implemented

## Behavior
`cargo xtask ci linux --out DIR` (ops/judge/CONTRACT.md §2) runs seven checks, each one even
when an earlier one failed, so one run shows every problem. Since #369 the order is decided by
one driver, `ci_linux::drive` in `xtask/src/ci_linux.rs`, which records each check's result as
a `steps::Outcome` under its name; the exit code is `steps::exit_code` of that log
(docs/PRINCIPLES.md P4, ADR 0013). The order, and why it is fixed:

1. `web`: the web build and the Playwright run (`web::ci`). It removes an earlier `DIR/site/`
   and `DIR/e2e.json` first and writes `DIR/e2e.json`; it writes `DIR/site/` only after a
   successful build.
2. `dashboard`: copies the committed snapshot to `DIR/site/dashboard/data.json`
   (specs/tooling/dashboard.md, item 2). It comes after `web`: run before, its copy would be
   removed with the earlier `DIR/site/`, or find no `site/dashboard/` to copy into.
3. `check-specs`: specs/tooling/check-specs.md, after `web` has written `e2e.json`.
3a. `check-instructions`: the instruction lint (specs/tooling/check-instructions.md, ADR 0028
   Enforcement 2). It needs nothing the other checks write; it sits after `check-specs`, the
   other check of repository text.
4. `fuzz`: the short fuzz run and the `fuzz/` format check (specs/tooling/fuzz.md).
5. `arlington`: the vendored model's pins, parse and compile check (specs/tooling/arlington.md).
6. `protected-tests`: the tests of protected files (specs/tooling/protected-tests.md; ADR 0014
   task 3, #425): the runner's manifest checks for every entry, and the entries listed for
   `linux` run against their targets on the checked-out tree (`protected_tests::run_for` with
   `Platform::Linux`). It runs the Linux entries whatever the host, so a local `ci linux` on
   macOS runs them too, and the macOS-only entries print `not run (not listed for linux)`;
   `cargo xtask protected-tests` on its own runs the host's entries. On main today the one
   Linux entry is `hold-automerge` (`.github/workflows/owner-commands.yml`). It needs nothing
   the earlier checks write, so it comes last.

Each check prints what it printed before #369 (`xtask: web: ok`, `xtask: dashboard: no page,
nothing copied`, `check-specs: ok`, `check-instructions: ok (<n> files)`, `xtask: fuzz: no crash`, `xtask: arlington: …`, or its
error), and the log itself prints nothing. `protected-tests` prints the runner's lines
(`xtask: protected-tests: <entry>: ok`, `… not run (not listed for linux)`, or the failure) and
the scripts' own output; the step adds no line of its own.

## Persistence
None: the checks write only under `DIR` (and the fuzz tool's own work directories).

## Undo
Not applicable.

## Errors
Every check's failure is `Failed` (exit 1; `protected-tests failed` for the protected-tests
step, whose runner exit code is anything but 0); no check of `ci linux` is an infrastructure failure
(75) or a finding (4) today. A failed check doesn't stop the later ones. The dashboard step's
own results (specs/tooling/dashboard.md, Errors): a missing snapshot or a missing
`site/dashboard/` is `Ok` with its note; a snapshot that isn't a regular file, is larger than
1 MiB or can't be copied is `Failed` with `dashboard: <reason>`.

## Limits
No new limit. Each check keeps its own (specs/tooling/dashboard.md: the 1 MiB snapshot copy,
boundary-tested in `xtask/src/ci_linux.rs`, where the copy lives, #433). The driver runs a
fixed seven steps, no loop (the protected-tests runner loops over the manifest's entries,
within its own limits, specs/tooling/protected-tests.md).

## Security
Inputs are the repository's own files; nothing comes from the network beyond what each check
already fetched before #369. The protected-tests step runs the manifest's scripts, which are
repository files reviewed in the strict lane (ADR 0014, Lane), and writes nothing at a
protected path (CONSTITUTION 12; the runner opens no target for writing). Self-check:
- Arithmetic: none in the driver.
- What broken implementation still passes? A driver that skips a step after a failure, or
  swaps two steps, fails the recording-fake tests (the full order with every step `Ok`, and
  with each step failing alone, seven runs). A protected-tests adapter that runs the host's
  entries instead of the Linux ones fails its adapter test on a macOS host (checked by a hand
  mutant); on a Linux host the two are the same run. One that maps a runner failure to `Ok`
  fails the same test's second half and the exit-code mapping test. A dashboard adapter that copies into `DIR` instead
  of `DIR/site/`, or maps an error to `Ok`, fails the adapter test. A `main` that bypasses the
  driver, or a real adapter for `web`, `check-specs`, `check-instructions`, `fuzz` or `arlington` that maps a failure
  to `Ok`, still passes: the real wiring is reviewer vigilance (P4, "Enforced by").
- Filters, gates, parsers, rules: the one rule is "every step runs, in this order"; it has the
  should-run cases above (each failing step alone, with every other step `Ok`). A run where
  nothing was checked can't happen: the driver has no condition.
- What the tests can't see: the real checks' own behavior (their own tests), and that `main`
  calls `drive` with the real adapter (the reviewer). That the CI job finds the Linux entries'
  tools (`bash`, `git`, `jq` on `ubuntu-24.04`) is shown by the PR's `project-linux` log, not a
  test.

## Accessibility
Not applicable (a command-line tool).

## Platforms
Linux CI (`project-linux`) and local runs on macOS; the driver has no platform code.

## Performance
No change: the same checks run once each.

## Tests
`xtask/src/ci_linux.rs` unit tests: the order with every step `Ok` (exit 0); each step failing
alone, the other five `Ok`: all six still run in order, exit 1; the dashboard step's mapping
(copied, no page, no snapshot, an error); and the real dashboard adapter against a scratch
`DIR`, copying into `DIR/site/dashboard/data.json` and failing on a snapshot that is a
directory; the protected-tests step's mapping (runner exit 0 is `Ok`, 1, 2, 4 and 75 are
`Failed`); and the real protected-tests adapter in a fixture repo: a Linux-only entry that
writes a marker and a macOS-only entry that exits 1 give `Ok` with the marker written, and the
Linux script made to exit 1 gives `Failed`.
`xtask/tests/check_specs.rs` also runs the real `ci linux` in fixture trees and checks
exit 1; `ci_linux_runs_the_check_after_writing_e2e` pins the order of its last four checks'
lines (check-specs, fuzz, arlington, protected-tests), which covers part of the real wiring.
