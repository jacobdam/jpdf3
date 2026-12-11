# Proposal: the reference renders run beside the build, not before it, and stop waiting on timeouts

Status: **applied** by the owner, 2026-12-11, options A and D (owner ruling in the interactive
session: "a+d"): `ci.diff`, `test-records-only.diff` and `reference.diff` as is, in one signed
commit, on main 21b24a55's versions of the three files (unchanged since). Test plan step 0
re-checked before the apply: `text_f1: 0.0` in run 48656855961's baseline. B and C not taken.
Proposed 2026-12-11. Against main 21b24a55. Touches `.github/workflows/ci.yml` and `ops/judge/reference.py` (both protected,
CONSTITUTION 12) and the strict-lane test
`ops/protected-tests/ci-records-fast-path/test-records-only.py`, so the owner applies it with
signed commits. Files, each `git apply` from the repository root:

- [`reference-overlap/ci.diff`](reference-overlap/ci.diff) (93 lines added, 33 removed): option
  A. `actionlint` reports nothing on the result, as on main.
- [`reference-overlap/test-records-only.diff`](reference-overlap/test-records-only.diff) (5
  added, 4 removed): goes with `ci.diff`. The test passes against the patched ci.yml (220 checks,
  0 failed), and fails a mutant that drops `untrusted-run` from the verdict's `needs`.
- [`reference-overlap/reference.diff`](reference-overlap/reference.diff) (18 added, 9 removed):
  option D. Independent of the other two: either part can be applied alone.

A moves the renders off the critical path's front; D makes the renders themselves about half as
long. Neither changes a trusted input. Options B and C cut the time further but each needs more
work, with B adding a new trusted input. They are weighed here with no diff, for the owner to
choose.

## Problem

The median PR run went from 5.6 minutes (Dec 6) to 16.1 (Dec 10). Three causes:

1. **The `untrusted` test step**, 2.5 to 8 minutes, from #1235's per-byte reader in an
   unoptimized test build. Fixed outside the protected paths by #1316 (`opt-level = 3` for the
   reader crates in `profile.dev`): on that PR's run the step took 2:50 and the job 3:39.
2. **The `reference` job renders on every run** since 606c0602 (judge-cache-scope, #252), and
   `untrusted` waits for it (`needs: [classify, reference]`) only to download the probe plan in
   its last minute. The judge-cache-scope proposal measured this cost and named the split this
   proposal makes as its follow-up ("split `untrusted` into a build job that doesn't need
   `reference` and a short run job that does").
3. **Three smoke files time out the reference tools**, and one of them sets the job's wall time
   (option D below).

The run's critical path after #1316 (run 48596434645, PR #1316):

| Job | Took | Of which |
|---|---|---|
| reference | 8:03 | renders + probe plan 6:02, self-test 1:14, setup about 0:37 |
| untrusted (after reference) | 3:39 | tests 2:50 (including the build), CLI build 0:08, smoke run 0:07 |
| judge-verdict (full) | 0:44 | |
| whole run | 12:51 | |

`reference.py` already renders with `min(cpu_count, 4)` threads, so on a 4-vCPU runner more
threads don't help, but less waiting does (D).

## Options

| | Critical path (estimate) | New trusted input | Work |
|---|---|---|---|
| today, after #1316 | 12:51 measured | none | none |
| **D alone** (`reference.diff`) | about 9:50 | none | 27 lines of `reference.py` |
| **A + self-test job** (`ci.diff`) | about 8:30 | none | ci.yml + protected test |
| **A + D** (all three diffs) | about 5:30 | none | both of the above |
| A + D + B (renders reused from a trusted workflow) | about 5:00 | yes: another workflow's artifact | new workflow, `reference.py` reuse mode, a lookup with provenance checks |
| A + D + C (renders split across trusted jobs) | about 5:00 | none | `reference.py` shard and merge modes, 4 shard jobs + a merge job |

Estimates add up the measured CI steps above, with D's render step scaled from a local
measurement (below: 240 s to 119 s, so 6:02 to about 3:00 in CI); job start-up is about 5–15 s on
these runners. None of the estimates has been measured on a CI run. With A + D, the reference job
(about 3:50) and the build (about 3:30) end close together, so B or C would gain little.

### A: split `untrusted` into a build job and a run job (`ci.diff`)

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

### D: give the reference tools the CLI's limit, and skip Poppler when MuPDF failed (`reference.diff`)

**Where the time goes.** `reference.py` profiled on the full smoke corpus (1079 files, fetched and
hash-checked by `fetch_corpus.py`), on a Mac with the CI's 4 workers and the pinned Python
packages, every tool call timed by a wrapper that leaves the repository untouched:

| File | Thread time | What it does |
|---|---|---|
| `bomb_giant.pdf` (bbc7a43a) | 175 s | `pdftoppm` hits its 60 s limit; `pdftotext` takes about 115 s of its 120 |
| `tiling-pattern-tiny-steps-large.pdf` (17c54bc5) | 120 s | `mutool draw` and `pdftoppm` both hit 60 s |
| `tiling-pattern-tiny-steps.pdf` (45d87b5d) | 61 s | `pdftoppm` hits 60 s |
| the other 1076 files | about 190 s | about 0.2 s each |
| `build_probes` | 8 s | the probe plan, after the renders |

The job took 240 s of wall time for about 550 s of tool time (about 137 s per worker): it ends
when `bomb_giant.pdf`, which starts about 70% of the way through the manifest, finishes alone. The
CI artifact of run 48596434645 shows the same three files timing out (MuPDF spent 235 s on all
1137 pages, 180 of them on these three pages).

**The change.** Every reference tool call in `ref_file` gets `C.TIMEOUT_RENDER_S` (30 s), the limit
`run_untrusted.py` gives jpdf-cli for the same page's render and text, instead of 30 to 120 s. A
reference that takes longer than the CLI may have is not one the CLI can be graded against. And
`pdftoppm` runs only when `mutool draw` produced the page: Poppler's render decides only consensus,
which needs both renders. The 60 s limits date from the bootstrap, where one pdf.js file hung
MuPDF (ops/lessons/judge-ci.md); 30 s still stops a hang.

**Measured result**, the patched `reference.py` against the unpatched one on the same corpus and
machine: wall time 240 s to 119 s. In the reference output, every field the verdict grades is the
same on all 1134 pages but one: `qpdf_opens`, `encrypted` and `npages` for every file;
`consensus`, `mu` and `text` for every page. `pp` differs on 12 pages, all pages where MuPDF
failed, and the verdict doesn't read `pp`. The probe plan picks the same 271 probes. The judge's
self-test (`selftest.py --e2e`, which runs `reference.py` on its own sample) passes on an export of
the patched tree, as on the unpatched one.

**The one graded change:** `bomb_giant.pdf` page 1 loses its reference text. Poppler needs about
100 s to extract its 47 bytes ("GIANT JBIG2 BOMB …", it decodes the bomb). The page leaves the
`text_f1` average, 1 of about 1100 text pages, and jpdf-cli is no longer graded on text it would
need more than its own 30 s to beat the reference at. The ratchet compares each page's text score
with the baseline. A baseline page with `text_f1` above 0.02 whose reference text disappears
would read as a drop to 0 and fail every run, including the main run that would publish the new
baseline. Main's baseline (run 48656855961, `ratchet-baseline`) has that page at `text_f1: 0.0`, so
no drop is possible today. The test plan re-checks it right before the apply.

**Security.** No trusted input changes. The same base checkout and hash-checked corpus feed the
same tools; only their limits are shorter. A file that times out the tools still produces a
record (no consensus, no text), as it does today.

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
that builds the probe plan from given renders. The probe plan is a small share (8 s of the
profiled 240 s, D), so B saves nearly all the render time. After D, that is about 3 minutes, and with
A it would come off a stage that no longer sets the run's length.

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

Apply A and D: neither changes a trusted input, and together they take the critical path from
12:51 to about 5:30. D alone is the smaller change if only one is wanted (about 9:50). After both,
B and C would save under half a minute each, so neither is worth its cost for speed. B could
still be chosen later for its other effect, references that don't drift with apt updates.

## Risk if not applied

Nothing is graded wrong. Every PR waits about 7 minutes longer than it has to. At about 70 PR
runs a day, that is about 8 hours a day of sessions waiting on CI. Without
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
- **Clause 3:** A's new branches are workflow steps (filed under #1019, as for judge-cache-scope);
  the test plan reaches them by hand. D adds no failing branch to a check. Its one new branch
  (no `pdftoppm` after a failed `mutool draw`) runs on every CI run, on
  `tiling-pattern-tiny-steps-large.pdf`, and gives that page the record it has today (no
  consensus).

## Test plan (owner, on the apply PR)

0. For D, right before the apply: in the latest successful main run's `ratchet-baseline`
   artifact, `baseline.json`'s `pages["bbc7a43af92adf0a77e698948014e3871e9e595d#1"].text_f1` is
   at most 0.02 (0.0 in run 48656855961). If it is higher, jpdf-cli now extracts that page's
   text, and applying D would make every run report that page's text score dropping, the main
   run included. Don't apply D then. Raise its text limit back to 120 s instead (one line,
   `r3`'s limit), and expect wall time to stay near today's.
1. `git apply ops/proposals/reference-overlap/ci.diff ops/proposals/reference-overlap/test-records-only.diff`
   on main 21b24a55 or later; `actionlint .github/workflows/ci.yml` reports nothing;
   `python3 ops/protected-tests/ci-records-fast-path/test-records-only.py ops/judge/records_only.py .github/workflows/ci.yml`
   passes. `git apply ops/proposals/reference-overlap/reference.diff`.
2. D takes effect only from the run after it merges: a PR's run uses its base commit's
   `ops/judge`. The main push run after the merge: `Reference renders + probe plan` takes about
   half its time before (6:02 in run 48596434645), its log's last line reads `reference: 1079
   files, ... consensus pages` with the same consensus count as the run before, and the verdict
   passes against the old baseline.
3. The apply PR's own run (A): `untrusted` starts with `reference` (both right after `records-only`),
   `selftest` runs beside them, and `untrusted-run` starts when both finish. The run job's upload-id
   step prints nothing and passes, `ls -l` in the build job lists `jpdf-cli` and `junit.xml`, and
   the verdict report matches the previous run's on unchanged code (same smoke, probe and test
   counts). Record the run's total against run 48596434645 (12:51).
4. A `workflow_dispatch` on main after the merge: `untrusted-run` runs the exam step,
   `results-exam` holds `fuzz.json` with the fuzz result, and the gates summary appears as before.
5. Fail-closed, once, in a scratch branch off the apply PR: set `BUILD_ID` to `""` and then to
   `abc` in the run job's env, and see `no build artifact id` fail it; the same for `PLAN_ID`.
   Then make `selftest` fail (`exit 1` before the self-test): the verdict fails on its upstream
   check.

## Self-check (no spec: ops/tick/worker.md step 2)

- **Hostile input:** unchanged for the trusted jobs; the untrusted side's handoff is by id.
- **Fail closed:** missing ids fail; a failed new job fails the verdict; the gate now reads the
  self-test's real result.
- **Limits:** D shortens limits; it adds none and removes none. `selftest` 30 minutes (the step took 1:14), `untrusted-run` 60 (smoke 0:07; the
  nightly exam run took 0:18 on Dec 9's schedule run), `untrusted` keeps 120 for the fuzz budget.
- **Secrets:** none added; the probe plan's signer material lands on one runner fewer.
- **Other pending proposals on ci.yml:** `ci-docs-fast-path` (proposed 2026-12-06) already
  fails `git apply --check` on main 21b24a55 by itself (`ci.yml:64`), so it needs a rebase
  either way. It also edits `test-records-only.py`; whichever is applied second re-runs step 1.
  No pending proposal touches `ops/judge/reference.py`; on main it last changed in 660630a5
  (unlock-answers), which `reference.diff` is based on.
