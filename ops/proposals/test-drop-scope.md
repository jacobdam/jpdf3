# Proposal: an /allow-test-drop approval pays only for its own PR's drop

Status: **applied** by the owner for #1493, 2026-12-12, in one signed commit: the three diffs
and `test_drop.py` as is, `test-test-drop.py` moved to `ops/protected-tests/test-drop-scope/` with
its manifest entry. Proposed for #1362 (`ops-security`, `ops-sev:high`; audit 0014 finding AS.1),
2026-12-12. Against main dd3ce067. Touches `ops/judge/test_drop.py`, `ops/judge/verdict.py`,
`.github/workflows/ci.yml` and `.github/workflows/owner-commands.yml` (all protected,
CONSTITUTION 12), so the owner applies it with signed commits. Files in
[`test-drop-scope/`](test-drop-scope/):

- `test_drop.py`: the whole new `ops/judge/test_drop.py` (it replaces main's copy).
- `verdict.diff`, `ci.diff`, `owner-commands.diff`: `git apply` from the repository root.
  actionlint 1.x reports nothing on the new `ci.yml`, and on `owner-commands.yml` only the
  SC2295 note it reports on main's copy (line 40, outside the hunk).
- `test-test-drop.py`: its test (114 cases), moved to `ops/protected-tests/` on apply.

## Problem

`test_drop.py` sums the owner's `/allow-test-drop N` of every PR merged into main since the
ratchet baseline's commit, on main runs and on pull_request runs alike (`ci.yml` passes
`--baseline-sha` and `--pr` together), and `verdict.py`'s `ratchet()` compares the sum with the
whole drop. So the slack the owner left on one PR can be spent by another PR. The reply
`owner-commands.yml` posts says the opposite ("on this PR ... and nothing else").

The issue's scenario: the baseline is 1000 passing tests. PR A gets `/allow-test-drop 50`, drops
10 tests and merges. Main's run on A is red (a flake) or still running, so the newest successful
main run predates A. PR B has no approval and deletes 40 tests. B's PR run sums A's 50 and
passes; if B merges, B's main run passes too and `merge_best(reset_tests=True)` lowers the
baseline to 950. The audit's reviewer reproduced the verdict part at 2636268; the GitHub part is
argued, not reproduced.

## The change

The allowance gets two parts (`test_drop.py`'s output gains `own` and `merged`; `allowed` is
their sum):

- **own:** this PR's approval (`--pr`, pull_request runs only), in full, as today.
- **merged:** each PR merged into main since the baseline's commit is credited
  `min(its approval, the drop its own PR run used)`, read from a record (below). A PR with an
  approval and no readable record gets no credit, and the lookup error is listed (fails closed).

`verdict.py` checks the drop against `own + merged` as before and writes the split to
`report.json`: `test_drop.own_used = min(own, max(0, approved - merged))`, the part of the
approved drop the merged credit doesn't cover (0 when nothing was approved). It is 0 too when
`test_drop.py` listed any error, or its output has no error list: a merged PR's credit the run
failed to read would otherwise be charged to this PR's own approval and credited twice once this
PR merged (X approved 30 and used 30, its lookup fails in A's run, A approved 50 and drops 10:
A's run passes on its own 50 and must not record 40). A record of 0 can only under-credit, which
fails a later run closed. In the scenario A's run records 10, so B's PR run and B's main run
credit A with 10 and fail B's drop of 50.

**Why not "a PR run counts only its own approval"** (the issue's first suggestion): B's merge
ref also holds A's approved drop of 10 while main's run on A is red, so every PR graded then
would fail until a main run passes, and each would need an approval for A's tests. With each
merged PR credited what it used, both run kinds follow one rule, and no slack moves.

### The record

`verdict` gets a step `This PR's used test-count drop (pull_request)` right after the smoke
verdict: it reads `test_drop.own_used` from the verdict's own `report.json`, requires an int from
0 to 9 999 999 (else the step fails, and with it the verdict), and sets the job output
`own_test_drop`. A `report.json` with no `test_drop` key records 0: that is main's judge copy,
which grades the PR that applies this proposal (the run takes `ci.yml` from the merge ref and
the judge from the base, as the Verdict step's `[ -f judge/ops/judge/test_drop.py ]` guard
already allows for), so that PR's required check passes as it would today. The required check `judge-verdict` (job `verdict-gate`) gets a last step that,
on a pull_request run whose verdict succeeded, checks the output is 1 to 7 ASCII digits and
prints exactly one line, `::notice title=jpdf-test-drop::own-used=<N>`, and nothing else.

`test_drop.py` reads it for a merged PR with an approval: the PR's final head (`pulls/N`,
`head.sha`, 40 lowercase hex); the newest run (highest id) of `ci.yml` at that head with event
`pull_request` and conclusion `success`; in its latest attempt exactly one job named
`judge-verdict`, conclusion `success`, whose `check_run_url` is this repository's
`check-runs/<job id>`; on that check run exactly one annotation titled `jpdf-test-drop`, level
`notice`, message exactly `own-used=` and 1 to 7 ASCII digits. Probed on 2026-12-12 against
PR #1465's run 48936509175: the run's `pull_requests` list is empty once the PR has merged (so
the lookup goes by head sha, not by that list), the job id equals the check-run id, and
annotations carry `annotation_level`, `title` and `message`.

The record is as trusted as the required check: it is on `judge-verdict`'s own check run, a job
annotates only its own check run, and no job of `ci.yml` has `checks: write` (the test checks
both the step wiring and that no `checks: write` or `write-all` appears outside comments). The
step prints only a validated number, so nothing a PR controls is echoed where a workflow command
could be read. Like `judge-verdict` itself, it runs from the `ci.yml` of the PR's merge ref: the
agent's token has no Workflows permission, so an agent branch can't carry a changed `ci.yml`,
and a PR touching protected paths passes the policy check only with owner-signed commits
(AUTOMATION.md §6.1).

### Cases

| Case | Credit for merged PR P (approval N) | Next step |
|---|---|---|
| P's newest successful PR run recorded `own-used=U` | `min(N, U)` | the ratchet compares the drop with own + credits |
| P has no approval, or its newest is `/allow-test-drop 0` | 0, no record read | as above |
| P's approval came after its last green run (that run used 0) | 0 | the drop P never used is no slack |
| P's run was records-only (verdict skipped, no record) | 0, error listed | records-only PRs drop no tests; nothing to credit |
| P merged before this proposal was applied (no record) | 0, error listed | see Apply: apply on a green main |
| no successful pull_request `ci.yml` run at P's head | 0, error listed | the drop fails the ratchet; the owner approves on the PR being graded |
| several successful runs at P's head | the newest (highest id) | a rerun of the same run reads its latest attempt |
| `judge-verdict` missing, twice, failed, or its check-run URL not this repo's | 0, error listed | as above |
| no `jpdf-test-drop` annotation, two (also over two pages), a warning, or any other message | 0, error listed | as above |
| an API error (comments, pull, runs, jobs, annotations, compare) | 0 for what it covers, error listed | as today: errors are notes, the ratchet applies in full |
| `--pr` P is also in the merged list | counted once, as own | — |
| main run (no `--pr`) | own 0; every merged PR by its record | B's main run fails in the scenario |
| the drop is within the merged credit alone | `own_used` 0 | this PR's record says it used none of its approval |
| this PR's own run listed any lookup error (or `test_drop.json` is the fallback with no lists) | its `own_used` 0 | after the merge it gets no credit: a later run that needs it fails closed, and the owner approves there; a lasting error (an approved merged PR with no record, such as a records-only one, while the baseline predates it) makes every later run record 0 too, so main stays red until a main run passes the drop with no credit needed (a fix that zeroes only on lookup failures, not on a missing record, is #1492) |
| the PR that applies this proposal (main's judge copy writes no `test_drop`) | its `own_used` 0 | its required check passes as today; it drops no tests |

Real day, 2026-12-10: the owner's `/allow-test-drop 10` on PR #1291 (11:53 UTC). Its PR run
48546544510, at the head it merged with, noted `passing test count dropped 1650 -> 1640,
approved by the owner`, so under this proposal it would record `own-used=10`, and main's run
48551308082 on the merge commit (success) would credit #1291 with `min(10, 10) = 10`: the same
outcome as today, with no slack.

### Not in this proposal

#1363's findings (a missing JUnit report under a large allowance, a withdrawal after a green
run, `compare` paging past 250 commits) are left to it. `ops/proposals/judge-prev-artifacts.md`
(#1226) also adds `checks: read` to the verdict's permissions: whichever is applied second keeps
one such line.

## Security self-check

- **Who writes the record:** only `judge-verdict`'s last step, from the verdict job's output,
  which trusted judge code computes; validated twice (int range in Python, digits in bash).
- **Fail closed:** every missing or malformed piece is no credit (more of the ratchet, never
  less): a merged PR's unreadable record credits it 0, and a run whose lookup listed any error
  records `own_used` 0, so no unread credit is charged to the PR being graded; a malformed
  `own_used` fails the verdict.
- **Injection:** comment bodies and annotation messages are only matched; the step prints a
  validated number; `test_drop.py` prints one JSON line (starting `{`).
- **Limits:** the record is at most 7 digits; a PR's credit never exceeds its own approval.

## Apply

In one signed commit, from the repository root, on a main whose newest `ci.yml` run passed
(PRs merged before the apply have no record, so an approved drop merged since the baseline would
get no credit); check nothing in the four files changed since dd3ce067 (`git log --oneline
dd3ce067..origin/main -- ops/judge/test_drop.py ops/judge/verdict.py .github/workflows/ci.yml
.github/workflows/owner-commands.yml`; if it did, check the hunks still apply and rerun the test
plan):

1. `git apply ops/proposals/test-drop-scope/verdict.diff ops/proposals/test-drop-scope/ci.diff
   ops/proposals/test-drop-scope/owner-commands.diff`.
2. Copy `ops/proposals/test-drop-scope/test_drop.py` to `ops/judge/test_drop.py`.
3. `git mv ops/proposals/test-drop-scope/test-test-drop.py
   ops/protected-tests/test-drop-scope/test-test-drop.py` (mode 100755, as committed here) and
   add to `ops/protected-tests/manifest.toml`:

   ```toml
   [[entry]]
   name = "test-drop-scope"
   script = "test-drop-scope/test-test-drop.py"
   targets = ["ops/judge/test_drop.py", "ops/judge/verdict.py", ".github/workflows/ci.yml"]
   platforms = ["linux", "macos"]
   tools = ["bash", "python=python3.14|python3.13|python3.12|python3.11"]
   ```

   then bump the entry count from twenty to twenty-one in `xtask/src/protected_tests/tests.rs`
   (`the_committed_manifest_passes_its_checks`: its doc comment and `3 + 20`) and in
   `specs/tooling/protected-tests.md` ("The entries on main are twenty"), with a paragraph
   there like `require-arithmetic-lint`'s naming `test-drop-scope` (on `ops/judge/test_drop.py`,
   `ops/judge/verdict.py` and `.github/workflows/ci.yml`), written with its proposal, applied
   for #1362. Those two files are not protected; this commit may carry them, or a PR after it.
4. Delete `ops/proposals/test-drop-scope/test_drop.py` (the directory keeps its `.diff`
   records, P5) and mark this file applied.

## Test plan

1. `cargo xtask protected-tests` (or the script with the three targets): 114 of 114 cases pass.
   Run here against the proposed files: 114/114. Against main's files it fails (main's
   `test_drop.py` has no record reader; main's `verdict.py` no `drop_record`; main's `ci.yml`
   no record steps). Hand mutants, each failing it: crediting the approval (the bug) or the
   record alone, the first of two records, any annotation level, the first run instead of the
   newest, any run event, any job conclusion, a non-int run id kept, a merged PR counted as
   own, `own_used` ignoring the merged credit, ignoring lookup errors, recording the whole own
   approval, reading `allowed` in place of `own + merged`, swapped `own_used` arguments, the
   record step without its default for an old judge or with its limit off by one, the notice
   step without its digit check or on every run. `verdict.py`'s `main()` itself is not run (it
   needs a graded corpus): the test pins `drop_allowance` and `drop_record`, the two calls
   `main()` makes, and review covers the two lines that call them.
2. `python3 ops/judge/selftest.py`: its `test drop:` cases pass unchanged (run here on a copy
   of `ops/judge/` with the two scripts replaced: 20 of 20; the image cases need numpy, which
   CI's selftest job has).
3. The existing protected tests on the changed files still pass: `cargo xtask protected-tests
   --copy .github/workflows/ci.yml=<copy> --copy ops/judge/verdict.py=<copy> --copy
   .github/workflows/owner-commands.yml=<copy>` with the proposed copies ran all twenty macOS
   entries ok (`ci-records-fast-path`, `ci-test-shards`, `m1-decrypt-probe` and
   `hold-automerge` among them), exit 0. No entry fails on purpose.
4. After the apply, on the next PR with `/allow-test-drop`: its `judge-verdict` check run shows
   one `jpdf-test-drop` notice `own-used=<drop>`, and after it merges, the next main run's
   summary notes `credited <drop>`.

## Risk if not applied

Any PR merged while main's newest successful run predates an approved merge can drop up to that
approval's unused slack of passing tests with no approval of its own, and a passing main run on
it lowers the baseline for good (CONSTITUTION 14: the ratchet is the check that tests aren't
quietly lost).
