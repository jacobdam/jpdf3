# Proposal: the workspace tests run in two shards beside the CLI build

Status: **applied** by the owner, 2026-12-11, in one signed commit: both diffs as is, on main
after #1390. Proposed by an owner interactive session, 2026-12-11. Against main 8559b3f5. Two diffs,
applied together in one signed commit (`git apply` from the repository root):
- [`ci-test-shards/ci.diff`](ci-test-shards/ci.diff): `.github/workflows/ci.yml` (protected,
  CONSTITUTION 12).
- [`ci-test-shards/test.diff`](ci-test-shards/test.diff): `ops/protected-tests/` (not protected, but
  it must land with `ci.diff`). A new entry, `ci-test-shards` (`ci-test-shards/test-shards.py`,
  targets ci.yml, Linux and macOS), tests the shard hand-off (P24 clause 3: each new failing branch
  has a case CI runs on every PR, through `cargo xtask ci linux` in `project-linux`); and the
  `ci-records-fast-path` test learns the new job. Both fail against main's ci.yml, and main's
  `ci-records-fast-path` fails against the patched ci.yml (`no job this test doesn't know`).

## Problem
A PR's `ci` run takes about 6 min; the `untrusted` job is its longest path. On run
48770375531 (PR branch `t/1215-corpus-resume`, 6.2 min) the jobs took: `untrusted` 4.0 min,
`project-linux` 3.7, `reference` 2.9, `selftest` 1.8, the full verdict 0.7.
`untrusted-run` waits for both `untrusted` and `reference`, so `untrusted` sets the pace.

Inside `untrusted`, the `tests` step is 202 s of the 4.0 min: 64 s compiling the test build
and 137 s running 1711 tests. The run is CPU-bound: the tests' summed time is 544 s, 4.0 times
the wall time, on the 4-vCPU `ubuntu-24.04` runner. The slowest single test is 31.5 s, so the
suite parallelizes across more cores.

#1389 (opt-level 3 for `jpdf-traits`, merged as 774a4f7f) cuts the summed time by about 90 s; it
narrows the gap but leaves `untrusted` the longest path (about 3.5 min estimated).

## The change
- A new job `untrusted-test`, a matrix of two shards beside `untrusted`. Each checks out the
  judge and the PR, pins the protected config as `untrusted` does, and runs the same command
  as before plus `--partition "hash:$SHARD/$SHARDS"`, then uploads its `junit.xml` as
  `untrusted-junit-<shard>`; a shard that wrote no report (its test build failed) fails its
  hand-off step. Each shard compiles the test build itself instead of waiting for a
  shared `cargo nextest archive` from `untrusted`: an archive would put the compile, the
  upload and the download in series before either shard starts.
- `untrusted` keeps fmt, clippy, the release CLI build and the nightly fuzz; it no longer
  installs nextest or runs the tests, and its upload no longer carries `junit.xml`.
- `untrusted-run` also needs `untrusted-test`, downloads both reports by name (no pattern),
  and merges their testcases into `results/smoke/junit.xml`, the file the verdict already
  reads, in a step of its own. A report that is missing or doesn't parse fails its download or
  the merge step, naming the file.
- `verdict` also needs `untrusted-test`, so a shard job that fails, is cancelled or is
  skipped fails the "all upstream jobs" step.

What stays: the JUnit report was untrusted output before and still is (it came from the PR's
own test run); grading still happens only in `verdict` from the base commit's `verdict.py`,
which needs no change (`parse_junit` iterates every `testcase` under the root).

What changes:
- **A lost shard fails by name** (ADR 0036 clause 2). Before, a missing report meant no file:
  `verdict.py` then counts 0 tests, which the ratchet reads as a test-count drop the owner can
  approve, and which passes when there is no baseline. Now a report that is missing, doesn't
  parse or has no JUnit root (`testsuites` or `testsuite`) fails a step by name: the shard's
  hand-off, `untrusted-run`'s download, or the merge; the verdict's "all upstream jobs" step
  then names the job. What a well-formed report holds (a shard that reports fewer testcases than
  it ran) stays the PR's output under test, as before the split (ADR 0036, Not covered).
- **The reports go by artifact name, not id.** The build still goes by id (#252), but a matrix
  job has one set of outputs, so its legs can't each hand over an id. This opens nothing: the
  report was the PR's own output before the split too, so a PR job that replaces an
  `untrusted-junit-*` upload forges nothing it couldn't forge then. The trusted inputs
  (references, probe plan) still go by id. A comment in ci.yml says so.
- The shard count lives in three places that change together (the matrix list, `SHARDS`, one
  download step per shard); a comment in ci.yml names them.

## Evidence
- The partition is exact: `cargo nextest list --workspace --partition hash:1/2` and `hash:2/2`
  list 847 and 862 tests, no test in both, and their union is the 1709 of the unpartitioned list.
- The merge keeps every count: `parse_junit` on a full local report and on the merge of its two
  halves both give 1709 passed, 0 failed, 0 flaky.
- The new `ci-test-shards` entry (64 checks) runs the hand-off and merge steps' own `run:` blocks,
  taken from the workflow under test, with bash: a present report is handed on, a missing one exits
  non-zero naming the shard; two good reports (or a `testsuite` root) merge with every testcase and
  the failure kept; a truncated, missing, empty or non-JUnit report exits non-zero, names its file
  and writes no report. It also checks the wiring: each leg's `SHARD` in the tests and hand-off
  steps is `${{ matrix.shard }}` (so every test runs in exactly one shard); no `continue-on-error`
  or `|| true` on the hand-off; no `continue-on-error` or `if:` on the upload or the downloads; no
  `continue-on-error`, `if:` or `|| true` on the merge; `if-no-files-found: error`; the shard count
  agreeing across the matrix, `SHARDS`, the downloads and the merge's arguments; the merge before
  the `results-smoke` upload; untrusted-run and the verdict needing untrusted-test. It passes on the
  patched ci.yml and fails on main's. Each of these one-change mutants of the patched ci.yml fails
  it: `|| true` after the merge (5 failed), `continue-on-error` on shard 2's download (1),
  `if-no-files-found: ignore` (1), the hand-off as `[ -f … ] && cp … || true` (3), no root check
  (3), `SHARDS: 3` (1), a merge that reads one shard (9), `continue-on-error` on the merge step (1),
  `SHARD: 1` in the tests step (1). Not checked: an `if:` on the hand-off (the upload's
  `if-no-files-found: error` then fails the shard anyway), and a later step that rewrites
  `results/smoke/junit.xml` after the merge (a text scan would miss spellings of such a write;
  review covers it).
- Balance, from per-test times: run 48770375531's report split by the partition gives 232 s and
  312 s summed; a local report with #1389 gives 180 s and 221 s.
- `actionlint` reports nothing on the patched ci.yml, as on main.
- `cargo xtask protected-tests --copy .github/workflows/ci.yml=<patched>` with `test.diff`
  applied: all 19 entries ok, `ci-records-fast-path` 224 checks, 0 failed, `ci-test-shards` 64
  checks, 0 failed. A mutant whose `verdict` does not need `untrusted-test` fails both.

## Expected effect, and its limit
Estimated per shard with #1389 (merged): about 25 s setup, 64 s compile, 50 to 60 s of tests, so
about 2.5 min. The 64 s is the test build measured in `untrusted` after clippy; a shard runs no
clippy first. Little of a check build is reused by a test build here (the workspace has no build
script and no proc-macro crate; its only outside crates are `adler2` and `miniz_oxide`), but a cold
shard's compile is unmeasured: the test plan's first run gives it. `untrusted` without tests: about
1 min. `untrusted-run` then starts when `reference` ends (2.9 min) instead of when `untrusted` ends
(about 3.5 min with #1389, 4.0 today): about 0.6 min off each PR run on top of #1389, about 1.1 min
against today. `reference` becomes the longest path, so a third shard gains nothing until it is
shorter. The cost: one more runner per full run, about 2.5 runner-minutes, most of it the second
compile.

## Risk if it isn't applied
None to correctness: PR runs stay about 0.6 min slower each (with #1389), across the 47 to 60
successful PR runs a day (2026-12-08 to 12-10).

## Test plan
1. The owner's signed commit applies both diffs; its own PR's `ci` run shows two
   `untrusted-test (1)`, `untrusted-test (2)` jobs, both success.
2. The `judge-verdict (full)` summary of that run reports the same passed-test count as the
   latest main run (about 1709, plus any tests the PR adds), and no test-count drop.
3. `untrusted-run`'s log shows it started after `reference` ended, not after a shard. If a
   shard ends after `reference`, the saving is smaller than estimated; the run's job times say
   by how much.
