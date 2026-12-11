# Proposal: the workspace tests run in two shards beside the CLI build

Status: proposed by an owner interactive session, 2026-12-11. Against main 8559b3f5. Two diffs,
applied together in one signed commit (`git apply` from the repository root):
- [`ci-test-shards/ci.diff`](ci-test-shards/ci.diff): `.github/workflows/ci.yml` (protected,
  CONSTITUTION 12).
- [`ci-test-shards/test.diff`](ci-test-shards/test.diff): the `ci-records-fast-path` protected
  test learns the new job. Not a protected path, but it must land with `ci.diff`: the test
  fails against main's ci.yml once patched (`verdict needs untrusted-test`), and main's test
  fails against the patched ci.yml (`no job this test doesn't know`).

## Problem
A PR's `ci` run takes about 6 min; the `untrusted` job is its longest path. On run
48770375531 (PR branch `t/1215-corpus-resume`, 6.2 min) the jobs took: `untrusted` 4.0 min,
`project-linux` 3.7, `reference` 2.9, `selftest` 1.8, the full verdict 0.7.
`untrusted-run` waits for both `untrusted` and `reference`, so `untrusted` sets the pace.

Inside `untrusted`, the `tests` step is 202 s of the 4.0 min: 64 s compiling the test build
and 137 s running 1711 tests. The run is CPU-bound: the tests' summed time is 544 s, 4.0 times
the wall time, on the 4-vCPU `ubuntu-24.04` runner. The slowest single test is 31.5 s, so the
suite parallelizes across more cores.

#1389 (opt-level 3 for `jpdf-traits`, a normal PR) cuts the summed time by about 90 s; it
narrows the gap but leaves `untrusted` the longest path (about 3.5 min estimated).

## The change
- A new job `untrusted-test`, a matrix of two shards beside `untrusted`. Each checks out the
  judge and the PR, pins the protected config as `untrusted` does, and runs the same command
  as before plus `--partition "hash:$SHARD/2"`, then uploads its `junit.xml` as
  `untrusted-junit-<shard>`. Each shard compiles the test build itself instead of waiting for a
  shared `cargo nextest archive` from `untrusted`: an archive would put the compile, the
  upload and the download in series before either shard starts.
- `untrusted` keeps fmt, clippy, the release CLI build and the nightly fuzz; it no longer
  installs nextest or runs the tests, and its upload no longer carries `junit.xml`.
- `untrusted-run` also needs `untrusted-test`, downloads both reports by name (no pattern),
  and merges their testcases into `results/smoke/junit.xml`, the file the verdict already
  reads. No report written means no file, as before when the tests step wrote none.
- `verdict` also needs `untrusted-test`, so a shard job that fails, is cancelled or is
  skipped fails the "all upstream jobs" step.

What stays: the JUnit report was untrusted output before and still is (it came from the PR's
own test run); grading still happens only in `verdict` from the base commit's `verdict.py`,
which needs no change (`parse_junit` iterates every `testcase` under the root). A shard whose
report goes missing drops its tests from the count, and the ratchet's test-count check fails
the verdict unless the owner approves the drop (`/allow-test-drop`).

## Evidence
- The partition is exact: `cargo nextest list --workspace --partition hash:1/2` and `hash:2/2`
  list 847 and 862 tests, no test in both, and their union is the 1709 of the unpartitioned list.
- The merge keeps every count: `parse_junit` on a full local report and on the merge of its two
  halves both give 1709 passed, 0 failed, 0 flaky.
- Balance, from per-test times: run 48770375531's report split by the partition gives 232 s and
  312 s summed; a local report with #1389 gives 180 s and 221 s.
- `actionlint` reports nothing on the patched ci.yml, as on main.
- `cargo xtask protected-tests --copy .github/workflows/ci.yml=<patched>` with `test.diff`
  applied: every entry ok, `ci-records-fast-path` 224 checks, 0 failed. A mutant whose
  `verdict` does not need `untrusted-test` fails it (`verdict needs untrusted-test`).

## Expected effect, and its limit
Estimated per shard with #1389: about 25 s setup, 64 s compile, 50 to 60 s of tests, so about
2.5 min. `untrusted` without tests: about 1 min. `untrusted-run` then starts when
`reference` ends (2.9 min) instead of when `untrusted` ends (about 3.5 min with #1389, 4.0
today): about 0.6 min off each PR run on top of #1389, about 1.1 min against today.
`reference` becomes the longest path, so a third shard gains nothing until it is shorter.
The cost: one more runner per full run, about 2.5 runner-minutes, most of it the second compile.

## Risk if it isn't applied
None to correctness: PR runs stay about 0.6 min slower each (with #1389), across the 47 to 60
successful PR runs a day (2026-12-08 to 12-10).

## Test plan
1. The owner's signed commit applies both diffs; its own PR's `ci` run shows two
   `untrusted-test (1)`, `untrusted-test (2)` jobs, both success.
2. The `judge-verdict (full)` summary of that run reports the same passed-test count as the
   latest main run (about 1709, plus any tests the PR adds), and no test-count drop.
3. `untrusted-run`'s log shows it started after `reference` ended, not after a shard.
