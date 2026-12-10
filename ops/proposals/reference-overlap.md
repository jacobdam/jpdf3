# Proposal: the reference renders run beside the build, not before it

Status: **proposed**, 2026-12-11, for the owner's review (security trade-off below). Against main
21b24a55. Touches `.github/workflows/ci.yml` (protected, CONSTITUTION 12) and the protected test
`ops/protected-tests/ci-records-fast-path/test-records-only.py`, so the owner applies it with
signed commits. Files: [`reference-overlap/ci.diff`](reference-overlap/ci.diff) (93 lines added,
33 removed) and [`reference-overlap/test-records-only.diff`](reference-overlap/test-records-only.diff)
(5 added, 4 removed), both `git apply` from the repository root. `actionlint` reports nothing on
the result, as on main. The test with its diff passes against the patched ci.yml (220 checks,
0 failed), and fails a mutant that drops `untrusted-run` from the verdict's `needs`.

The diff implements option A below, plus moving the self-test into its own job. Options B and C
cut the time further but each needs more work, with B adding a new trusted input. They are
weighed here with no diff, for the owner to choose.

## Problem

The median PR run went from 5.6 minutes (Dec 6) to 16.1 (Dec 10). Two causes:

1. **The `untrusted` test step**, 2.5 to 8 minutes, from #1235's per-byte reader in an
   unoptimized test build. Fixed outside the protected paths by #1316 (`opt-level = 3` for the
   reader crates in `profile.dev`): on that PR's run the step took 2:50 and the job 3:39.
2. **The `reference` job renders on every run** since 606c0602 (judge-cache-scope, #252), and
   `untrusted` waits for it (`needs: [classify, reference]`) only to download the probe plan in
   its last minute. The judge-cache-scope proposal measured this cost and named the split this
   proposal makes as its follow-up ("split `untrusted` into a build job that doesn't need
   `reference` and a short run job that does").

The run's critical path after #1316 (run 48596434645, PR #1316):

| Job | Took | Of which |
|---|---|---|
| reference | 8:03 | renders + probe plan 6:02, self-test 1:14, setup about 0:37 |
| untrusted (after reference) | 3:39 | tests 2:50 (including the build), CLI build 0:08, smoke run 0:07 |
| judge-verdict (full) | 0:44 | |
| whole run | 12:51 | |

`reference.py` already renders with `min(cpu_count, 4)` threads, so on a 4-vCPU runner nothing
more inside the job helps.

## Options

| | Critical path (estimate) | New trusted input | Work |
|---|---|---|---|
| today, after #1316 | 12:51 measured | none | none |
| **A + self-test job** (this diff) | about 8:30 | none | ci.yml + protected test |
| A + B (renders reused from a trusted workflow) | about 5:00 | yes: another workflow's artifact | new workflow, `reference.py` reuse mode, a lookup with provenance checks |
| A + C (renders split across trusted jobs) | about 5:15 | none | `reference.py` shard and merge modes, 4 shard jobs + a merge job |

Estimates add up the measured steps above; job start-up is about 5–15 s on these runners. None
of the estimates has been measured on a run.

### A: split `untrusted` into a build job and a run job (the diff)

- **`untrusted`** (build) needs only `classify`: it runs fmt, clippy, the tests, the release CLI
  build and, on nightlies, the fuzz step, as today. Then it uploads `untrusted-build` (the CLI if
  the workspace has one, `junit.xml`, nightly `fuzz.json`, kept 1 day) and outputs the upload's
  id. No reference job output reaches this runner.
- **`untrusted-run`** needs `[classify, reference, untrusted]`. It fails unless both ids are
  numbers (an empty `artifact-ids` takes every artifact of the run). It then downloads the build
  and the probe plan by id, sets the CLI's mode bit again (artifacts drop it), and runs
  `run_untrusted.py` over the smoke corpus and probes. On nightlies it also runs the exam corpus.
  It uploads `results-smoke` (and `results-exam`) under the same names as today, so the verdict's
  downloads are unchanged. The smoke-corpus cache moves here with the fetch; no PR code reads
  `corpus/smoke`: a `git grep` of the crates, tools, xtask, web and fuzz trees finds only the
  manifest path `ops/judge/corpus/smoke.tsv`.
- **`selftest`** (trusted) is the reference job's `Judge self-test` step in its own job:
  `selftest.py` makes its own work directory and reads no output of the reference job. That
  takes 1:14 off the reference job, which is still the longest stage.
- **verdict** needs the two new jobs. Its upstream check already fails on any job in `needs`
  that isn't `success`. The nightly gate step now passes `--selftest` from `needs.selftest.result`.
  Before, it passed `--selftest pass` as a fixed value, and that step runs under `always()`, so a
  failed self-test still fed `gate.py` a pass.

**Security.** A changes no trusted input: the reference job, the verdict's downloads and every
hash check stay as they are. What changes is on the untrusted side:

- #1133 (the probe inputs land on disk only after the PR's build scripts and tests ran) holds
  more strongly: the plan now lands on a fresh runner where only the CLI under test runs, so a
  process left behind by a build script or test can't read it. PR code holding the run's token
  (#252) can still download the plan by id while the run is in progress, as today.
- The CLI and JUnit now travel through an artifact from one PR-code job to another. A PR-code job
  of the run (`project-linux`) could replace an artifact by name (#252), but the run job takes it
  by id, and either way the bytes are the PR's own output under test, which is what the verdict
  grades.

**Cost.** One more runner start (about 10 s) and an artifact round trip of the release CLI.
Runner minutes go up by about 1.5 (the self-test job's setup, the run job). A nightly's exam run
moves to `untrusted-run` with its own 60-minute timeout; the build job keeps 120 for the 60-minute
fuzz budget.

### B: reuse the smoke renders from a trusted workflow (no diff)

A new protected workflow, `judge-refs.yml`, checks out only the base `ops/judge` (no PR or main
code runs in it). It renders the smoke references on a weekly schedule, on `workflow_dispatch`,
and on pushes to main that change `ops/judge/**`, and uploads them as an artifact. The reference
job then:

1. looks up the latest successful run of that workflow file with the judge token (`actions:
   read`), and checks provenance: `path` is `.github/workflows/judge-refs.yml` and `head_sha` is
   an ancestor of `JUDGE_REF`. That rejects a dispatch on a branch or tag whose copy of the
   workflow file was changed; a tag named `main` reports `head_branch: main`, so the branch name
   alone is not enough.
2. downloads its artifact by run id and artifact id. No job of that run runs agent code, so
   none of them holds a token that could replace the artifact by name;
3. reuses the renders only when the key matches: the `tools` versions in `reference.json` equal
   this runner's, and a recorded hash of `smoke.tsv`, `reference.py` and `lib/` equals the base's.
   On any mismatch, or a missing or expired artifact, it renders live as today: slower, never
   wrong.
4. **draws the probe plan fresh on every run.** Only the renders are reused: a reused plan
   would let PR code see the probe inputs before the run that grades them (#1133).

What B gives on top of A: about 3.5 more minutes on the critical path, fewer runner minutes,
and references that stay the same between refreshes. That fixes the cost judge-cache-scope
recorded: today, an apt update of `mupdf-tools` or `poppler-utils` changes a PR's references
against its ratchet baseline's, with nothing comparing them.

What B costs: a new class of trusted input under ADR 0036 clause 1 (another run's artifact,
found by an API query), with fail-closed branches (provenance, key, expiry) that each need a test
(clause 3). Artifacts expire after at most 90 days. There is a stale window between a tool update
and the next refresh, during which every run renders live. And `reference.py` needs a reuse mode
that builds the probe plan from given renders. Not measured: how much of the 6:02 is the probe
plan (pyhanko signing, qpdf encryption) rather than the renders. If it is a large share, B saves
less.

### C: split the renders across trusted jobs (no diff)

`reference.py --shard i/4` renders a quarter of the manifest, so four trusted jobs render in
parallel, and a fifth merges them and draws the probe plan. Every job is a trusted job of the
same run, each shard's upload is taken by id, and no other run's state is read, so there is no
new kind of input. Job outputs from a matrix keep only one leg's value, so the four jobs must be
written out (YAML anchors keep it short), each with its own id output. Estimated reference stage:
setup 0:40 + renders 1:30 + merge about 1:00, about 3:10. With A, the build (about 3:30) becomes
the long pole and the run takes about 5:15. Cost: about 4 times the runner minutes for the render
stage, and a shard and merge mode in `reference.py` with tests. It keeps the per-run tool drift
that B removes.

### Recommendation

Apply A now: it changes no trusted input and takes about 4 of the 12.8 minutes. Choose between B
and C for the rest. C keeps the trust model as it is. B adds a trusted input but also fixes the
reference drift. If the drift matters more than the extra input, B; otherwise C.

## Risk if not applied

Nothing is graded wrong. Every PR waits about 4 minutes longer than it has to (8 with B or C).
At about 70 PR runs a day, that is over 4 hours a day of sessions waiting on CI. Without
the gate change, a nightly whose self-test failed still evaluates its gates with
`--selftest pass` (the verdict itself still fails on the upstream check).

## ADR 0036

- **Clause 1:** no new trusted input. The trusted jobs (`reference`, `selftest`, `verdict`)
  read what they read today; `selftest` is the reference job's old step, on the same base
  checkout and hash-checked fetch.
- **Clause 2:** an empty or non-numeric build or plan id fails `untrusted-run` by name before
  any download; a missing build artifact (no `junit.xml` and no CLI: the build failed early) still
  uploads `contents.txt`, so the id exists and the run grades the empty results, as today when the
  CLI is missing. The verdict's upstream check fails on any new job that isn't `success`.
- **Clause 3:** the new branches are workflow steps (filed under #1019, as for judge-cache-scope);
  the test plan reaches them by hand.

## Test plan (owner, on the apply PR)

1. `git apply ops/proposals/reference-overlap/ci.diff ops/proposals/reference-overlap/test-records-only.diff`
   on main 21b24a55 or later; `actionlint .github/workflows/ci.yml` reports nothing;
   `python3 ops/protected-tests/ci-records-fast-path/test-records-only.py ops/judge/records_only.py .github/workflows/ci.yml`
   passes.
2. The apply PR's own run: `untrusted` starts with `reference` (both right after `records-only`),
   `selftest` runs beside them, and `untrusted-run` starts when both finish. The run job's upload-id
   step prints nothing and passes, `ls -l` in the build job lists `jpdf-cli` and `junit.xml`, and
   the verdict report matches the previous run's on unchanged code (same smoke, probe and test
   counts). Record the run's total against run 48596434645 (12:51).
3. A `workflow_dispatch` on main after the merge: `untrusted-run` runs the exam step,
   `results-exam` holds `fuzz.json` with the fuzz result, and the gates summary appears as before.
4. Fail-closed, once, in a scratch branch off the apply PR: set `BUILD_ID` to `""` and then to
   `abc` in the run job's env, and see `no build artifact id` fail it; the same for `PLAN_ID`.
   Then make `selftest` fail (`exit 1` before the self-test): the verdict fails on its upstream
   check.

## Self-check (no spec: ops/tick/worker.md step 2)

- **Hostile input:** unchanged for the trusted jobs; the untrusted side's handoff is by id.
- **Fail closed:** missing ids fail; a failed new job fails the verdict; the gate now reads the
  self-test's real result.
- **Limits:** `selftest` 30 minutes (the step took 1:14), `untrusted-run` 60 (smoke 0:07; the
  nightly exam run took 0:18 on Dec 9's schedule run), `untrusted` keeps 120 for the fuzz budget.
- **Secrets:** none added; the probe plan's signer material lands on one runner fewer.
- **Other pending proposals on ci.yml:** `ci-docs-fast-path` (proposed 2026-12-06) already
  fails `git apply --check` on main 21b24a55 by itself (`ci.yml:64`), so it needs a rebase
  either way. It also edits `test-records-only.py`; whichever is applied second re-runs step 1.
