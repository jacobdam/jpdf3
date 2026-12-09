# Proposal: the verdict takes an earlier run's ratchet baseline and gates report only by recorded id

Status: proposed for #1016 (`ops-security`, `ops-sev:high`), 2026-12-09. Against main dd63d69.
Touches `.github/workflows/ci.yml` and adds `ops/judge/prev_artifacts.py` (both protected,
CONSTITUTION 12), so the owner applies it with signed commits. Files in
[`judge-prev-artifacts/`](judge-prev-artifacts/):

- `ci.diff`: `git apply` from the repository root (69 lines added, 8 removed). actionlint 1.x
  reports nothing on the result, as on main.
- `prev_artifacts.py`: the new judge script, copied to `ops/judge/prev_artifacts.py`.
- `test-prev-artifacts.py`: its test (221 cases), moved to `ops/protected-tests/` on apply.

It is ADR 0036 clause 1's instance for #1016, the input
`ops/proposals/judge-cache-scope.md`'s table left out ("filed as #1016").

## Problem

The verdict job's step `Locate ratchet baseline` takes the newest successful `ci.yml` run on
main (event `push` or `schedule`) and downloads two artifacts from it **by name**:
`ratchet-baseline` (the baseline every PR's ratchet compares against) and `gates-report`
(`gate.py --prev`, whose `fuzz_clean_nights` the milestone gates read). Every job of that
earlier run holds the run's artifact token (`ACTIONS_RUNTIME_TOKEN`, given to every job whatever
its `permissions:`), and on main its `untrusted`, `project-linux`, `project-macos` and, on
nightlies, `project-nightly` jobs run main's code, which is agent-made:

1. **The name is free on a push run.** The verdict uploads `gates-report` only on nightlies. A
   main-code job can upload a `gates-report` with any `fuzz_clean_nights`; when that push run is
   the newest successful main run at the next nightly, `gate.py` starts its count from it.
2. **The name can be taken over during the run.** `upload-artifact`'s `overwrite: true` deletes
   the artifact of that name through the run's own token (actions/toolkit
   `packages/artifact`, `deleteArtifactInternal`, the internal twirp `DeleteArtifact`) and
   uploads a new one. `project-nightly` has no `needs` and runs up to 240 minutes, beside the
   verdict, so on a nightly it can replace `ratchet-baseline` or `gates-report` after the verdict
   uploaded them, and the run still ends successful. Every PR graded afterwards compares against
   the replaced baseline.

The token step is argued, not reproduced, as on #252.

## The record

Downloading by id alone doesn't help: the reader still needs the ids from somewhere no
main-code job can write. Job outputs can't be read through the API, a cache entry and an
artifact are writable by every job of the run, and the repository is read-only to the workflow.
**A check run's annotations** are such a place:

- A job's workflow commands (`::notice::`) annotate only that job's own check run.
- Writing another check run's annotations through the API takes `checks: write`. No job of
  `ci.yml` has it (the workflow's default is `contents: read`; the jobs that set their own add
  `issues`, `actions`, `pages` and `id-token` scopes, and the verdict `checks: read` from this
  proposal), and neither does `owner-commands.yml`
  (`contents: write`, `pull-requests: write`, trusted code only). The test requires the
  workflow-level block to be `contents: read` alone (every non-blank, non-comment line up to
  the next top-level key; blank and comment lines inside it are cases), and every
  `permissions` line of `ci.yml`, and every line under it, in the plain block form
  (`permissions:` or `permissions: {}`, then `<scope>: read|write|none`) with `checks` never
  `write`, and fails on any other line naming `permissions` or `checks`. So a quoted value
  (`checks: "write"`), a flow mapping (`permissions: {checks: write}`), a value on the next line,
  a quoted key or `write-all` fails it too (a case each). YAML escapes inside a quoted key
  (`"\x63hecks"`) are not read: reviewer vigilance.
- A new job, `judge-artifacts`, runs after a successful verdict on main (`push`, `schedule`,
  `workflow_dispatch`), with `permissions: {}`, no checkout and no action. Its one step reads the
  verdict's job outputs (the `artifact-id` outputs of its `ratchet-baseline` and `gates-report`
  uploads, set by the upload action, not by any command a main-code job runs), checks them
  (`ratchet-baseline` a number; `gates-report` a number on a nightly and empty off one) and
  prints exactly one line:
  `::notice title=judge-artifacts::ratchet-baseline=<id> gates-report=<id or none>`.
  It prints nothing else, so nothing it reads can inject another notice.

An artifact id names one upload: a replacement is a new upload with a new id, so the recorded id
of a replaced artifact no longer exists, and its download fails (case 2 fails closed). A push
run records `gates-report=none`, so a `gates-report` uploaded there is never read (case 1).

## The reader: `ops/judge/prev_artifacts.py`

The verdict's `Locate ratchet baseline` step runs it with the verdict's token (which gains
`checks: read`). It picks the run as before (the newest successful `ci.yml` run on main, event
`push` or `schedule`, among the newest 30; it also checks `head_branch`, `conclusion` and
`path` on each entry) and writes `status`, `run_id`, `baseline_id` and `gates_id` to the step's
outputs. Every case (ADR 0036 clause 2):

| Case | `status` | Next step |
|---|---|---|
| no such run among the newest 30 | `none-ever` | `verdict.py` grades with no ratchet, as today |
| the run's own `ci.yml`, read at its `head_sha`, defines no `judge-artifacts` job (it predates the apply) | `legacy` | the `legacy` step downloads by name, as today: `found`, else `missing` |
| the job is defined, and the run's latest attempt has one `judge-artifacts` job that succeeded; the earliest attempt with a `judge-artifacts` job of the same `started_at` (where it ran: `rerun --failed` carries jobs it doesn't rerun into the new attempt as new check runs with the same start and no annotations) has exactly one such job, which succeeded, and its check run has exactly one annotation titled `judge-artifacts`, level `notice`, message exactly `ratchet-baseline=<digits> gates-report=<digits or none>`, and each id is an unexpired artifact of that name in that run | `found` | `ratchet-baseline` downloaded by id into `baseline/`; on a nightly, `gates-report` by id into `prev-gates/` when recorded |
| the job is defined and anything in the row above fails (no such job or two, not `success`, no `started_at`, no attempt with that start or two such jobs in it, a check-run URL that isn't GitHub's, no record or two, a warning, any other message, an artifact that reads 404, is renamed, from another run or expired) | `missing` | `verdict.py` fails with `ratchet baseline missing although main has successful runs (judge alarm)`, as a failed by-name download does today |
| the run list, the run's `ci.yml`, its jobs (of any attempt) or its annotations can't be read, the run's `run_attempt` isn't a number from 1 to 50, or an artifact read fails with any status but 404 (a 5xx, a rate limit) | step fails | `JUDGE-INFRA-FAILURE`: rule b reruns it |
| the by-id download fails (the artifact was deleted after the check, a digest mismatch) | step fails | the verdict fails; a rerun after a newer main run picks that run |

`legacy` exists only for the switch: the apply's own push run reads the run before it, which
has no record. Without it that run would get `missing` and fail, and every later run would read
the same pre-apply run: main would stay red. With `none-ever` instead, PRs graded while the
apply's run is in flight would skip the ratchet. Once a run with the job succeeds, it is the
newest, and a newer run's `ci.yml` keeps the job (the file is protected), so `legacy` is never
reached again; a later owner change may remove the step.

Digits are `[0-9]`, never `\d`, which takes Arabic-Indic digits (the test has both). An empty
`artifact-ids` with no `name` would make download-artifact take every artifact of the run:
both download steps run only on `found`, where the script has checked each id is digits (the
gates one also needs a non-empty id).

`download-artifact` v8.0.2 with `artifact-ids`, `run-id` and `github-token` lists the other
run's artifacts (`latest: true`), keeps the ids asked for, extracts a single one straight into
`path` (`src/download-artifact.ts`: `artifacts.length === 1 ? resolvedPath`), and checks each
digest (`digest-mismatch: error`).

## Proposed change

[`judge-prev-artifacts/ci.diff`](judge-prev-artifacts/ci.diff), in short:

1. **verdict:** `checks: read`; job outputs `baseline_id` and `gates_id` from the upload steps,
   which get `id: publish` and `id: gates`. The `Locate ratchet baseline` step runs
   `prev_artifacts.py`; then `Ratchet baseline (by id)` and, on nightlies, `Previous gates
   report (by id, nightly)` (today the gates report is downloaded on every run and used only on
   nightlies); then the `legacy` step, the old by-name commands, only on `legacy`. The smoke
   verdict reads `steps.legacy.outputs.status || steps.base.outputs.status`.
2. **judge-artifacts:** the new job above, between the verdict and the required check. It isn't
   in `verdict-gate`'s `needs`: on a PR it is skipped, and on main its failure fails the run, so
   that run is never the one a later verdict reads.

## Apply

In one signed commit, from the repository root, after checking nothing in
`.github/workflows/ci.yml` changed since dd63d69 (`git log --oneline dd63d69..origin/main --
.github/workflows/ci.yml`; if it did, check the hunks still apply and rerun the test plan):

1. `git apply ops/proposals/judge-prev-artifacts/ci.diff`.
2. Copy `ops/proposals/judge-prev-artifacts/prev_artifacts.py` to `ops/judge/prev_artifacts.py`.
3. `git mv ops/proposals/judge-prev-artifacts/test-prev-artifacts.py
   ops/protected-tests/judge-prev-artifacts/test-prev-artifacts.py` (mode 100755, as committed
   here) and add to `ops/protected-tests/manifest.toml`:

   ```toml
   [[entry]]
   name = "judge-prev-artifacts"
   script = "judge-prev-artifacts/test-prev-artifacts.py"
   targets = ["ops/judge/prev_artifacts.py", ".github/workflows/ci.yml"]
   platforms = ["linux", "macos"]
   tools = ["python=python3.14|python3.13|python3.12|python3.11"]
   ```

   The script finds the repository from its own path (`parents[2]`), the same from either
   directory, and reruns itself under `JPDF_TOOL_PYTHON`, as `test-arith-lint.py` does.
4. In the same commit, so main stays green: `3 + 17` becomes `3 + 18` in
   `the_committed_manifest_passes_its_checks` (`xtask/src/protected_tests/tests.rs`, and
   "seventeen" becomes "eighteen" in its doc comment), "The entries on main are seventeen"
   becomes "eighteen" in `specs/tooling/protected-tests.md`, and that file gets a paragraph like
   the others: `judge-prev-artifacts` (`judge-prev-artifacts/test-prev-artifacts.py`, on
   `ops/judge/prev_artifacts.py` and `.github/workflows/ci.yml`) is the test written with its
   proposal, applied for #1016.
5. Set this file's status line to applied.

## Test plan

1. Before the apply, on this PR's tree:
   `python3 -I ops/proposals/judge-prev-artifacts/test-prev-artifacts.py
   ops/proposals/judge-prev-artifacts/prev_artifacts.py <ci.yml with ci.diff applied>`:
   `221/221 passed`. Against main's `ci.yml` it fails 22 of 209 (no recorder job, so its
   twelve script cases don't run and the grant cases have no `permissions: {}` to replace;
   by-name downloads), which is how the test tells the two apart. Run under Python 3.12 and 3.14 here.
2. After the apply: `cargo xtask protected-tests` runs the entry on both platforms;
   `cargo nextest run -p xtask protected_tests` passes with the new count.
3. The live script against the repository, before the apply (no run has the job yet):
   `python3 -I ops/judge/prev_artifacts.py --repo jacobdam/jpdf3 --out /dev/stdout` prints
   `run <id>: its ci.yml defines no judge-artifacts job, so it predates the record` and
   `status=legacy`.
4. On main after the apply: the apply's push run logs `legacy` in `Locate ratchet baseline` and
   `found` in the legacy step, its `judge-artifacts` job shows the notice in the run's
   annotations, and the next run's (or a PR's) `Locate ratchet baseline` logs
   `run <apply run>: ratchet-baseline <id>, gates-report none` and downloads by id.
5. The first nightly after the apply records `gates-report=<id>`; a nightly whose newest
   successful main run is that nightly downloads it by id.

What the test covers: `resolve()` against a fake API in every row of the table above (each
missing branch beside its nearest valid input, each infra read failing, reruns with the job
carried into attempts 2 and 3 or rerun in attempt 2), `main()` with a fake `gh` (the four output
lines, the infra exit with its marker and no outputs, gh's own `(HTTP 404)` on an artifact read
as `missing`, a 502 or a failure with no status there as infra, a bad `--repo` refused before any read), and the workflow: the recorder's script,
cut from `ci.yml`, run on valid and invalid ids for both events, its output read back by the
reader's pattern, and the wiring (every permission in the plain form with no `checks: write`,
each grant spelling above refused; `permissions: {}`, no `uses:`, `needs: verdict` only and no
expression but the verdict's two outputs on the recorder; the verdict's outputs taken from the
two uploads; both downloads by recorded id and run; by-name downloads only in the `legacy`
step). Twenty-three hand mutations of the script's checks (each filter, each count, each pattern
anchor, the attempt walk, the 404 test, the infra exit, the `--repo` check) each fail at least
one case.

## Cost

- One small job per main run (an `ubuntu-24.04` runner start and one Python line), and five or
  six extra API reads in each verdict (run list as before, then `ci.yml` at a commit, the jobs,
  the jobs of each attempt up to the one that ran the record job (one for a run never rerun),
  the annotations, one or two artifacts).
- A main run whose `judge-artifacts` job fails is a failed run: main is red until the cause is
  fixed, which rule b sees as a real failure.
- A main-code job can still make a run's record unusable (replace the artifact, so the id is
  gone): every PR then fails with the judge alarm until a newer main run succeeds. That is
  failing closed; today the same action passes PRs against a forged baseline.

## Not in this proposal

- **The gates counter never exceeds 1.** `gate.py` gets `--prev` from the newest successful
  main run, which is nearly always a push run with no gates report, so `fuzz_clean_nights`
  restarts every night (the last three nightly reports all hold 1: runs 47832902709,
  47647060955, 47517817046; the newest nightly, run 48083000827, uploaded none). This proposal keeps that run choice
  and only changes how its artifacts are read. Taking the newest nightly instead needs a
  decision on failed nights (a nightly with a fuzz crash fails, and its report holds the reset
  count), so it is a separate issue.
- **The dashboard** reads nightly runs' `gates-report` by name (specs/tooling/dashboard.md) to
  show a trend; it grades nothing.

## Risk if not applied

Agent-made code on main can set the baseline every PR's ratchet is graded against (removing the
regressions it would catch) and the fuzz counter the milestone gates read, with no failing check.
