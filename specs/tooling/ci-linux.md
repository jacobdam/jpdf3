# `cargo xtask ci linux`: the order of its checks

Area: tooling
ISO 32000-2 clauses: none (project tooling)
Journeys: none (it runs the journeys' web E2E tests; ops/judge/CONTRACT.md §2)
Status: implemented

## Behavior
`cargo xtask ci linux --out DIR` (ops/judge/CONTRACT.md §2) runs ten checks, each one even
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
3b. `reader-lint`: the lint of ADR 0045 Enforcement 2 (specs/tooling/reader-lint.md, #1158):
   arms that catch `NeedData`, catch-all error arms and `Cell`s outside `DocState`. It reads
   only source files and needs nothing the other checks write; it sits after
   `check-instructions`, the other lint of repository text.
4. `fuzz`: the short fuzz run and the `fuzz/` format check (specs/tooling/fuzz.md).
5. `arlington`: the vendored model's pins, parse and compile check (specs/tooling/arlington.md).
6. `protected-tests`: the tests of protected files (specs/tooling/protected-tests.md; ADR 0014
   task 3, #425): the runner's manifest checks for every entry, and the entries listed for
   `linux` run against their targets on the checked-out tree (`protected_tests::run_for` with
   `Platform::Linux`). It runs the Linux entries whatever the host, so a local `ci linux` on
   macOS runs them too, and the macOS-only entries print `not run (not listed for linux)`;
   `cargo xtask protected-tests` on its own runs the host's entries. On main today the one
   Linux entry is `hold-automerge` (`.github/workflows/owner-commands.yml`). It needs nothing
   the earlier checks write.
6a. `mem-lint`: clippy's `disallowed_methods` over the non-test code of the gated crates
   (specs/tooling/mem-lint.md, ADR 0017 §3, #515). It needs nothing the other checks write and
   is short (a check build of the gated packages); it sits before `limits`, the longest.
7. `limits`: the limits harness (specs/tooling/limits.md, ADR 0017 §4, #517) at `--mib 64`,
   writing `DIR/limits/limits.json`: it builds the release `jpdf-cli`, runs the fourteen Linux cases under
   the Linux `ulimit -v 2097152` (on another host without it, as `cargo xtask limits` does)
   and checks each run's counted peak against the committed baseline
   `ops/metrics/limits-peaks.json` for the host's platform at 64, and on Linux its OS peak
   against 2 GiB − 64 MiB, so a PR that worsens a case fails before it merges. It needs
   nothing the earlier checks write and is the longest of the Rust checks (a release build,
   then about 5 s of runs), so it comes last. Without `tools/jpdf-cli/Cargo.toml` under the
   working directory it fails at once, before cargo (which would find an enclosing
   workspace).

Each check prints what it printed before #369 (`xtask: web: ok`, `xtask: dashboard: no page,
nothing copied`, `check-specs: ok`, `check-instructions: ok (<n> files)`, `reader-lint: ok (<n> files, <m> matches)`, `xtask: fuzz: no crash`, `xtask: arlington: …`, the limits harness's line per case and
summary, or its error), and the log itself prints nothing. `protected-tests` prints the runner's lines
(`xtask: protected-tests: <entry>: ok`, `… not run (not listed for linux)`, or the failure) and
the scripts' own output; the step adds no line of its own. `mem-lint` prints each rejected
call as clippy rendered it, then `xtask: mem-lint: ok (<n> packages)` or `xtask: mem-lint:
<reason>`.

## Persistence
None: the checks write only under `DIR` (and the fuzz tool's own work directories).

## Undo
Not applicable.

## Errors
Every check's failure is `Failed` (exit 1; `protected-tests failed` for the protected-tests
step, whose runner exit code is anything but 0; `mem-lint: <reason>` for a disallowed call or a
failed clippy run; `limits: <reason>` for a limits tool failure).
A limits case that did not pass is a `Finding` (exit 4, unless a `Failed` check makes it 1);
no check is an infrastructure failure (75). A failed check doesn't stop the later ones. The dashboard step's
own results (specs/tooling/dashboard.md, Errors): a missing snapshot or a missing
`site/dashboard/` is `Ok` with its note; a snapshot that isn't a regular file, is larger than
1 MiB or can't be copied is `Failed` with `dashboard: <reason>`.

## Limits
No new limit. Each check keeps its own (specs/tooling/dashboard.md: the 1 MiB snapshot copy,
boundary-tested in `xtask/src/ci_linux.rs`, where the copy lives, #433). The driver runs a
fixed ten steps, no loop (the protected-tests runner loops over the manifest's entries,
within its own limits, specs/tooling/protected-tests.md).

## Security
Inputs are the repository's own files; nothing comes from the network beyond what each check
already fetched before #369. The protected-tests step runs the manifest's scripts, which are
repository files reviewed in the strict lane (ADR 0014, Lane), and writes nothing at a
protected path (CONSTITUTION 12; the runner opens no target for writing). Self-check:
- Arithmetic: none in the driver.
- What broken implementation still passes? A driver that skips a step after a failure, or
  swaps two steps, fails the recording-fake tests (the full order with every step `Ok`, and
  with each step failing alone, ten runs). A limits adapter that maps a failed case to `Ok`
  or a tool failure to a finding fails `limits_outcomes`; one that runs another `--mib` than
  64 is reviewer vigilance (`LIMITS_MIB` is pinned, the call is not). A protected-tests adapter that runs the host's
  entries instead of the Linux ones fails its adapter test on a macOS host (checked by a hand
  mutant); on a Linux host the two are the same run. One that maps a runner failure to `Ok`
  fails the same test's second half and the exit-code mapping test. A dashboard adapter that copies into `DIR` instead
  of `DIR/site/`, or maps an error to `Ok`, fails the adapter test. A `main` that bypasses the
  driver, or a real adapter for `web`, `check-specs`, `check-instructions`, `reader-lint`, `fuzz`, `arlington`, `mem-lint` or `limits` that maps a
  failure to `Ok`, still passes: the real wiring is reviewer vigilance (P4, "Enforced by").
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
The limits step adds a release build of `jpdf-cli` and about 5 s of runs (ten files of 64 MiB,
written and removed one at a time).

## Tests
`xtask/src/ci_linux.rs` unit tests: the order with every step `Ok` (exit 0); each step failing
alone, the other nine `Ok`: all ten still run in order, exit 1; `limits_outcomes` (every case
passed `Ok`, a failed case `Finding`, a tool failure `Failed`); the dashboard step's mapping
(copied, no page, no snapshot, an error); and the real dashboard adapter against a scratch
`DIR`, copying into `DIR/site/dashboard/data.json` and failing on a snapshot that is a
directory; the protected-tests step's mapping (runner exit 0 is `Ok`, 1, 2, 4 and 75 are
`Failed`); and the real protected-tests adapter in a fixture repo: a Linux-only entry that
writes a marker and a macOS-only entry that exits 1 give `Ok` with the marker written, and the
Linux script made to exit 1 gives `Failed`.
`xtask/tests/check_specs.rs` also runs the real `ci linux` in fixture trees and checks
exit 1; `ci_linux_runs_the_check_after_writing_e2e` pins the order of its last six checks'
lines (check-specs, fuzz, arlington, protected-tests, mem-lint, limits), which covers part of the
real wiring.
