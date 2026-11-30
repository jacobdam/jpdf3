# Proposal: the CI records fast path (ADR 0020 task 4, #564)

Status: proposed for #564 (ADR 0020 task 4), 2026-11-29. It adds `ops/judge/records_only.py` and
changes `.github/workflows/ci.yml`, both protected (CONSTITUTION 12), so the owner applies it with
a signed commit. The files:
- [`ci-records-fast-path/records_only.py`](ci-records-fast-path/records_only.py): the classifier,
  to be added as `ops/judge/records_only.py`;
- [`ci-records-fast-path/ci.diff`](ci-records-fast-path/ci.diff): the workflow change, against main
  ad7d9b0;
- [`ci-records-fast-path/test-records-only.py`](ci-records-fast-path/test-records-only.py): the test
  (ADR 0014), and [`ci-records-fast-path/mutants.py`](ci-records-fast-path/mutants.py), its hand
  mutants.

## Problem
ADR 0020 ("The records fast path"): a records PR, one whose diff is only journal files and new
pending lessons, runs the whole PR CI: the reference renders, the policy job (`cargo deny`,
`cargo vet`), the untrusted build and tests, `cargo xtask ci linux` with Playwright, and the
verdict. On 2026-11-29, 31 of the 68 commits on main were `Records:` PRs (#668). One of them,
PR #643 (one file, `ops/journal/2026-11-29/0822-main-red-reference-apt.md`), ran CI from
08:26:08 to 08:30:03 UTC (run 46242583795), and each such run takes a Linux runner set from the
work PRs' runs in the same minutes. Nothing in that run can change for a diff of Markdown files
under `ops/journal/`: no job reads them (the policy job's spec check reads `specs/` only), and
the next session reads them as data.

## The change
### The classifier (`ops/judge/records_only.py`)
`records_only.py --repo DIR BASE HEAD` prints `true` when every path that `git diff-tree -r -z
--no-renames BASE HEAD` lists is a record path, else `false`, and explains each path on stderr.
A record path (ADR 0020's definition, a stricter subset of ADR 0011 §3's record commit, applied
to the PR's whole diff):
- `ops/journal/YYYY-MM-DD/<name>.md`, status `A` (mode 000000 → 100644) or `M` (100644 → 100644),
  where `YYYY-MM-DD` is a real calendar date (`datetime.date.fromisoformat`) and `<name>` is one
  path segment of `[A-Za-z0-9._-]` starting with a letter or digit;
- `ops/lessons/pending/<name>.md`, status `A` only (not on the base), `<name>` as above and not
  `README` in any letter case.

Anything else is `false`: any other path, a rename (read as a delete and an add, both refused
by `--no-renames`), a delete, a type change, a mode other than 100644 (100755, a symlink
120000, a gitlink 160000), the legacy `ops/journal/YYYY-MM-DD.md` day files (ADR 0020: they take
the full run), and an empty diff. Bad input (not a 40- or 64-hex commit id, a git error,
unreadable output) exits 2 with nothing on stdout.

It uses plumbing (`git diff-tree`), so the PR's `.gitattributes` and diff drivers don't apply;
raw output carries only modes, ids, status and paths, so no file content is read.

### The workflow (`ci.diff`)
1. A new first job, `classify` (name `records-only`), trusted: on a `pull_request` it checks out
   `ops/judge` at `JUDGE_REF` (the base commit, like every judge checkout) and the merge commit
   under test with its parents (`fetch-depth: 2`). It diffs the merge commit against its own
   first parent, which is exactly what merging adds to the base branch (not against
   `base.sha`, which can lag the commit GitHub merged onto): it requires the merge commit to have
   exactly two parents, the second equal to `pull_request.head.sha`, and runs
   `python3 -I judge/ops/judge/records_only.py --repo pr "$p1" "$GITHUB_SHA"`.
   Its output `records_only` is `true` only when the event is `pull_request`, the PR's base
   branch is the repository's default branch (`base.ref == repository.default_branch`, both
   non-empty), the base commit has the classifier, the parent checks and the classifier succeed,
   and stdout is exactly `true`; everything else (a push, a schedule, `workflow_dispatch`, a PR
   on another base, a failure) is `false`. **Why the default branch only:** a PR stacked on an
   unjudged branch would diff as records only against that branch, and retargeting it to main
   later (`gh pr edit --base main`) starts no new run (the default `pull_request` types leave out
   `edited`), so its green check would carry the other branch's code into main (PR #709 R1.1).
2. `reference`, `policy`, `untrusted`, `project-linux` and `project-macos` get `needs: classify`
   and `if: needs.classify.outputs.records_only != 'true'` (`project-macos` keeps its
   `github.event_name != 'pull_request'`). If `classify` fails, they are skipped by `needs`, and
   the gate below fails.
3. The old `verdict` job keeps its steps and id (so `pages: needs: verdict` is unchanged), is
   renamed `judge-verdict (full)`, needs `classify` too, and runs on `always() &&
   needs.classify.outputs.records_only != 'true'`. Its first step already requires every job it
   needs to succeed, `classify` now included.
4. A new job `verdict-gate`, named **`judge-verdict`** (the required check of
   `ops/rulesets/main.json`, unchanged), `needs: [classify, verdict]`, `if: always()`, one step:
   pass when `classify` succeeded and either its output is exactly `false` and the full verdict
   succeeded, or its output is exactly `true`, the event is `pull_request` into the default
   branch (checked again here) and the full verdict was skipped (it writes `judge-verdict: records only (ADR 0020) …` to the step summary). Every
   other state fails, so a skipped full verdict never passes a full run.

`project-nightly` is unchanged (schedule and dispatch only). Because the diff is the merge
commit against its first parent, a merge GitHub built on a newer main than `base.sha` is graded
by what it adds to that newer main; main's own newer commits are not in the diff, records or not.

**Why a gate job instead of `if:` on the verdict's steps.** The verdict job's first steps are
YAML aliases (`*judge-checkout`, `*tools`, …), and GitHub Actions has no merge keys, so they
can't take an `if:` without being written out again. A second job keeps the verdict's steps
byte for byte and puts the one decision in one place. The full verdict still uploads
`judge-report` and the ratchet baseline under the same artifact names.

### Readers of the job names
- `cargo xtask next-session` (`VERDICT_JOB`, the #638 nightly rule) reads the job named
  `judge-verdict` in a nightly run: the gate, which passes exactly when the full verdict did
  (a nightly is never records only). `judge-verdict (full)` and `records-only` count as other
  jobs there, which must pass or be skipped: the same outcome as today.
- `cargo xtask metrics` counts failing jobs by name: a failed full run now lists both
  `judge-verdict (full)` and `judge-verdict` (one more line in its CI table, no wrong number).
- The Planner's fresh-gate check (ops/TICK.md §9 step 4) downloads `judge-report` from
  scheduled or dispatched runs, which are always full.

### The cases (ops/TICK.md §3 step 2: every case and its next step)
| Event, state | `classify` output | Jobs | `judge-verdict` |
|---|---|---|---|
| PR, every path a record path | `true` | the five jobs and the full verdict skipped | pass, "records only" |
| PR, any other path, or none | `false` | full run | the full verdict's result |
| PR, the base has no classifier (the commit that applies this proposal, a PR based before it) | `false` | full run | the full verdict's result |
| PR into another branch (stacked on a PR branch), then or later retargeted to main | `false` (base ref) | full run | the full verdict's result |
| PR, the commit under test is not a two-parent merge of the PR head, or the classifier fails | `false` | full run | the full verdict's result |
| PR, `classify` job fails or is cancelled | none | the five jobs skipped by `needs`; `judge-verdict (full)` runs and fails its first step | fail; rule c reruns it (infra) |
| push to main, schedule, `workflow_dispatch` | `false` (event) | full run, nightly as today | the full verdict's result |
| PR whose merge commit GitHub built on a newer main than `base.sha` | by what the merge adds to that main (its first parent) | as the rows above | as the rows above |
| PR that adds a journal file and changes the workflow itself | `false` | full run; policy checks the signatures | the full verdict's result |
| a new push to a records PR that adds code | `false` on the new head | full run (cancel-in-progress cancels the old run) | the full verdict's result |
| a `/hold` (the PR turns draft) | unchanged | CI runs as for any draft | unchanged; the hold is the merge's gate |

### Security self-check (ops/TICK.md §3 step 2, for a PR with no spec)
- **Who decides the skip.** The classifier comes from the base commit (`JUDGE_REF`), so a PR
  can't change the rule that grades it (ADR 0020; as the policy job pins config, PR #444 R1.2).
  The workflow file itself is the PR's merge commit's, as for every `pull_request` run today: a
  PR that edits `ci.yml` is not records only, and the policy job's signature check refuses it
  unsigned. That exposure (an unsigned PR could rewrite the jobs that grade it) is not new and
  is not changed here.
- **Which diff is graded.** The merge commit against its own first parent, the main commit it was
  built on, and only for a PR into the default branch: so the green `judge-verdict` on a head
  covers what that head adds to main. A PR on another base always takes the full run, which
  grades its merge into that base (the other branch's code included), as today; retargeting
  doesn't re-run CI either way, which is why the fast path refuses such PRs (PR #709 R1.1).
- **What a records PR can carry unjudged.** Markdown under `ops/journal/<date>/` and new files
  under `ops/lessons/pending/`: nothing executes them, and sessions read them as data
  (CONSTITUTION 1). This is ADR 0020's accepted exposure, the same as record commits after a
  PR's last review (ADR 0011 §3). No other path, mode or file kind passes.
- **Skipped as success.** GitHub counts a skipped job as passing a required check, so the
  required `judge-verdict` is a job that always runs (`if: always()`) and fails unless it sees
  one of the two passing states; the full verdict is not a required check.
- **Input.** Paths come NUL-separated (`-z`); a non-UTF-8 path or a malformed line exits 2
  (full run). The commit ids are checked as full hex ids before git sees them, so no option or
  ref name reaches `git diff-tree`.
- **Crash or hang.** Any classifier failure is a full run; the job has `timeout-minutes: 10`.
- **What broken implementation still passes:** a judge-relevant change hidden in Markdown under
  `ops/journal/` (nothing executes it; ADR 0020 Verification); and a classifier that is right on
  every case here but wrong for a path shape no case names. The test's near misses and the
  hand mutants below bound that.
- **Limits:** none of its own; the path rule is exact, and the date check covers the calendar
  (2028-02-29 passes, 2026-02-29 and 2026-13-01 don't).

## Tests (ADR 0014)
`test-records-only.py CLASSIFIER WORKFLOW` (the targets in that order; scratch under `$SCRATCH`
or the system temp directory; needs git, bash and python3 3.9 or later):
1. **The classifier on real diffs** (a fresh repo with one of each base file): 6 records-only
   diffs print `true` (a new journal file, an edited one, a new pending lesson, both, two days, a
   leap-day dotted name); 42 near misses print `false`, each with a changed path flagged (so none
   passes as an empty commit): every near miss of ADR 0020's Verification (not `.md`, one level
   deeper, undated, renamed, deleted, 100755, 120000, a changed `README.md`, a modified pending
   lesson on the base, `ops/LESSONS.md`, another path next to a record) plus `.MD`, a suffix
   after `.md`, a directory named `a.md`, a journal or lesson path under another directory, a
   bad or short date, a name starting with `.`, `-` or `_` or holding a space, `ops/Journal/` and `ops/lessons/Pending/`
   written straight to the index (APFS folds case), a gitlink, `readme.md` and `Readme.md`
   (index), the legacy day files, a deleted or deeper lesson, `ops/TICK.md` or code next to a
   journal, the empty diff; and 5 bad inputs exit 2 (a short or unknown id, a ref name, an option,
   no `--repo`);
2. **The `Records only?` step** (its `run:` block, run with bash in a tree with a `judge/` copy of
   the classifier and a `pr/` clone holding merge commits built like GitHub's): `true` only for
   a records-only `pull_request` into the default branch (`main`, or `trunk` when that is the
   default), with the classifier given the merge's first parent and the merge; `false` for a
   full PR, a push, a schedule, `pull_request_target`, a PR on another base, an empty base ref
   or default branch, a merge of another head than the PR's, a commit under test that is no
   merge, an octopus merge whose second parent is the PR head, an unknown commit, no classifier
   on the base, and a classifier that prints `true` but exits 1, prints `TRUE`, ` true` or two
   lines;
3. **The gate step** over 19 `needs` states (records only into another base or with an empty
   base ref fails; a full pass on another base passes) (each with the summary line checked) and 2 broken
   `needs` values;
4. **Structure:** `JUDGE_REF` is the base commit; `classify` checks out the judge at it, needs no
   job, fetches the merge's parents and exports the step's output; the step's and the gate's
   `env:` lines read the event, base ref, default branch (and, for the step, head) from the
   event payload; the step runs `judge/ops/judge/records_only.py` and no
   PR copy; each of the five jobs needs `classify` and skips only on its `true` (no `always()`,
   no `||`); the full verdict's name, `if:` and needs; the gate's name, `if:` and needs; exactly
   one job named `judge-verdict`; no job the test doesn't know; `project-nightly` unchanged.

Results on 2026-11-29 (macOS, `/usr/bin/python3` 3.9.6, and Homebrew python 3.14):

| Targets | Result |
|---|---|
| the proposal's classifier, main's `ci.yml` (ad7d9b0) | 142 checks, 32 failed: parts 2 to 4 (no `classify` job, step or gate) |
| the proposal's classifier, `ci.yml` with `ci.diff` | 201 checks, 0 failed (both pythons) |

`mutants.py` (33 hand mutants, one exact replacement each, in the classifier or the patched
workflow): all 33 killed. They cover `match`/`search` for `fullmatch`, looser names, no date
check, any mode for `M` or `A`, an edited lesson passing, a case-sensitive README test, the
empty diff passing, `or` for `and` over the paths, no id check; in the step, any output passed
on, a failing classifier's output kept, pushes allowed, any base branch, an empty base ref,
no head or octopus check, the diff against the head, the PR's classifier; in the gate, a push,
any base, a constant event or a run full verdict passing as records only, a full pass with no classifier output, a failed
classifier, skipped as success; and the jobs' `if:`/`needs`/`name` lines. Three survivors of the
first run (suffix and prefix paths, `readme.md` folding into `README.md` on APFS) became near
misses before this count. Removing `--no-renames` is an equivalent mutant (`diff-tree` detects
no renames without `-M`) and is not listed.

`cargo xtask protected-tests --copy .github/workflows/ci.yml=<the patched copy>` exits with
`no entry lists that target`: no entry tests `ci.yml` today, and `ops/judge/records_only.py` is
new, so no existing protected test runs against either.

## Apply steps (the owner, one signed commit on main)
1. Check that `ci.yml` didn't change since ad7d9b0:
   `git log --oneline ad7d9b0..origin/main -- .github/workflows/ci.yml` prints nothing (else ask
   for a rebased diff).
2. `git apply ops/proposals/ci-records-fast-path/ci.diff`, then
   `git mv ops/proposals/ci-records-fast-path/records_only.py ops/judge/records_only.py`
   (committed as 100755).
3. `git mv ops/proposals/ci-records-fast-path/test-records-only.py ops/protected-tests/ci-records-fast-path/test-records-only.py`
   and append to `ops/protected-tests/manifest.toml`:

   ```toml
   [[entry]]
   name = "ci-records-fast-path"
   script = "ci-records-fast-path/test-records-only.py"
   targets = ["ops/judge/records_only.py", ".github/workflows/ci.yml"]
   platforms = ["linux", "macos"]
   tools = ["bash", "git", "python3"]
   ```

   (both platforms: the runner's table gives `ops/judge/` Linux and macOS and
   `.github/workflows/` Linux.)
4. In `xtask/src/protected_tests/tests.rs`, `the_committed_manifest_passes_its_checks` counts
   the committed entries: its `3 + 8` becomes one more than the entries then on main (`3 + 9` on
   today's main), with its doc comment's count; `specs/tooling/protected-tests.md`, "The entries
   on main", names this entry (written by the proposal, not moved from an applied one).
5. ADR 0014 invariant 5: replace this file's `Status:` line with one naming the applying commit
   and the manifest entry `ci-records-fast-path`, and drop the moved files from the links above;
   `ci.diff` and `mutants.py` stay as records.
6. `ops/protected-tests/ci-records-fast-path/test-records-only.py ops/judge/records_only.py
   .github/workflows/ci.yml` passes, `python3 ops/judge/selftest.py` passes, and
   `cargo nextest run -p xtask --locked` passes.
7. AUTOMATION.md §6.3 (not protected; the same commit, or the agent's follow-up once this is on
   main): its sentence "`judge-verdict` requires every upstream job, except that `project-macos`
   runs only on main and nightly …" becomes "`judge-verdict` requires every upstream job, except
   that `project-macos` runs only on main and nightly (macOS runners are scarce): on PRs its
   journeys are "unknown", never regressions, and the nightly gates require it; and except that a
   PR into main whose whole diff is record files (ADR 0020, the records fast path,
   `ops/judge/records_only.py` run from the base commit) skips every upstream job but
   `records-only`, and `judge-verdict` passes it as records only."
8. The applying PR itself takes the full run (its base has no classifier). The first records
   PR after it shows `records-only` → `true`, the five jobs and `judge-verdict (full)` skipped,
   and `judge-verdict` passed with the "records only" summary line; the first work PR shows the
   full run with `judge-verdict` passing after `judge-verdict (full)`.

No ops/TICK.md change is needed: records PRs are opened, reviewed and merged as today; only
their CI gets shorter. ADR 0020's success check counts `Records:` PRs per day, which this
doesn't change; it makes each one cheap (ADR 0020 Consequences, "Records PRs get cheap, not
rare").

## Risk if it isn't applied
Every records PR keeps running the full PR CI (about 4 minutes and a set of Linux runners per
PR, 31 of them on 2026-11-29), which delays the work PRs' runs behind them. Nothing breaks.
