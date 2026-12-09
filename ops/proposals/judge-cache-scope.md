# Proposal: the trusted judge jobs restore no cache and take the reference job's uploads by id

Status: **applied** by the owner for #252 (#1132), 2026-12-08, in one signed commit: `ci.diff` as
is. Proposed for #252 (`ops-security`, `ops-sev:high`), 2026-12-07. Against main 44dd2f0.
Touches `.github/workflows/ci.yml` only (protected, CONSTITUTION 12), so the owner applies it with
signed commits. File: [`judge-cache-scope/ci.diff`](judge-cache-scope/ci.diff) (`git apply`
from the repository root; 66 lines added, 57 removed; actionlint 1.x reports nothing on the
result, as on main; the `ci-records-fast-path` protected test, which targets ci.yml (P5), passes
against the result: `test-records-only.py ops/judge/records_only.py <patched ci.yml>`, 201
checks, 0 failed). It is ADR 0036 clause 1's instance for #252, and covers the two inputs
added to #252 in comments (the `e2e-*` pattern, the `probe-plan` artifact).

## Problem

Every job of a run holds the run's runtime token, which writes the run's caches and artifacts.
The `untrusted` and `project-linux` jobs (and on main runs `project-macos` and `project-nightly`)
run the PR's or main's code, which can read that token (it is argued, not reproduced, as on
#252). Two facts about the actions this workflow pins make that token decide the judge's
inputs:

- **A cache entry is first-come and is untarred with `-P`.** `actions/cache` restores the PR's
  scope first, then the base branch's (#252). `@actions/cache` extracts with
  `tar -xf <archive> -P -C <workspace>` (actions/toolkit `packages/cache/src/internal/tar.ts`,
  `getTarArgs`), so absolute names are kept: an entry PR code saved under a judge key, in this run
  or an earlier run of the same PR, can write any file the runner user can write when a trusted
  job restores it, the judge's own scripts in `judge/` included. A hash check after the restore
  comes too late.
- **An artifact name can be taken over.** `upload-artifact`'s `overwrite: true` deletes the
  existing artifact of that name through the run's own token (`deleteArtifactIfExists` →
  `deleteArtifactInternal`, the internal twirp `DeleteArtifact`) and uploads a new one. A
  download by name gets whichever is there; a download by id gets only the upload that returned
  that id (a new upload gets a new id).

### Every input of the trusted jobs, and what this proposal does with it

| Job | Input | Used as | Today | After |
|---|---|---|---|---|
| reference | `corpus-smoke-…` cache | reference corpus | restored, then `fetch_corpus.py` keeps every file whose blob hash matches | not restored: fetched and hash-checked |
| reference | `ref-smoke-v1-…` cache | references and probe plan | restored; on a hit the renders are skipped, so a poisoned entry becomes the run's references | removed: rendered every run |
| reference | exam corpus | exam references | fetched (hash-checked) | moved to the verdict job |
| verdict | `corpus-smoke-…` cache | probe inputs (`verdict.py` reads `corpus/<blob>.pdf`) | restored, never re-checked | not restored: fetched and hash-checked |
| verdict | `ref-smoke-v1-…` cache | references | restored (a miss fails as `JUDGE-INFRA-FAILURE`) | the reference job's `judge-reference-smoke` upload, by id |
| verdict | `probe-plan` artifact | the plan of what to grade | by name, written over the cache's `probes` | the same upload by id, one draw with the references |
| verdict | `e2e-*` artifacts | outputs under test | `pattern: e2e-*`: on `pull_request` an `e2e-macos` would be read though `project-macos` doesn't run | `e2e-linux` by name; `e2e-macos` by name and only when `project-macos` succeeded |
| verdict | `exam-${{ github.run_id }}` cache | exam corpus and references (nightly) | saved by the reference job; `project-linux` runs in parallel and can save the key first (the judge's save then only warns) | not cached: fetched and rendered in the verdict job |
| verdict | `results-smoke`, `results-exam` artifacts | outputs under test | by name from `untrusted` | unchanged: written by PR code by nature (ADR 0036 clause 1), graded against the inputs above |
| verdict | judge checkout (base), PR checkout (journeys), `gh` reads with the judge token | trusted / output under test | unchanged | unchanged |
| verdict | `ratchet-baseline`, `gates-report` from an earlier main run | baseline, gate counter | by name | unchanged here: filed as #1016 (an earlier run's main-code jobs can upload or replace them) |
| untrusted | corpus cache, `probe-plan` | its own inputs | by cache, by name | cache kept (this job runs PR code anyway; `fetch_corpus.py` replaces bad files), plan by id |

The exam can't travel by artifact: a public repository's artifacts can be downloaded by any
signed-in user, and the sealed corpus must not be (CONSTITUTION 13). So it is made where it is
used.

Out of scope: `project-linux`'s own caches (cargo-fuzz, fuzz build, Playwright) and
`project-nightly`'s `nightly-regress-` cache feed only jobs that run the same code that could
poison them; a PR can't write the main scope they read on main.

## Proposed change

[`judge-cache-scope/ci.diff`](judge-cache-scope/ci.diff), in short:

1. **reference:** no cache steps; `Fetch smoke corpus` (anchored `&fetch-smoke`, reused below)
   and `Reference renders + probe plan` on every run. The probe plan is uploaded as before
   (`id: plan`), and `ref/smoke` with `probes` as a second artifact `judge-reference-smoke`
   (`id: refs`, `compression-level: 0` since the renders are PNG). Both are kept 7 days, as
   `results-smoke` is (the probe plan was kept 3). The job outputs both `artifact-id`s. The
   nightly exam steps and the `exam-…` cache save are removed.
2. **untrusted:** keeps the corpus cache (now its own step, as it was the anchor's owner) and
   downloads the probe plan with `artifact-ids:`.
3. **verdict:** no cache steps. It fetches the smoke corpus, fails unless the reference job's
   `ref_id` is a number (an empty `artifact-ids` with no `name` would make download-artifact take
   every artifact of the run), downloads that id into `judge-ref/` and passes
   `judge-ref/ref/smoke` and `judge-ref/probes` to `verdict.py`. It downloads `e2e-linux` by name
   and `e2e-macos` by name only when `needs.project-macos.result == 'success'`: the job is
   skipped on `pull_request`, and off nightlies the upstream check lets it fail, and its upload
   step then never runs. The verdict step's `--e2e` arguments are unchanged; a missing macOS file
   reads as no macOS results, as on PRs and failed macOS push runs today. On nightlies it
   fetches the exam corpus and renders its references itself, with the same
   `if: always() && env.NIGHTLY == 'true'` as the exam steps around it.

`download-artifact` checks each artifact's digest by default (`digest-mismatch: error`), so
the id download also fails on a corrupted transfer.

## Cost

Measured on main's runs, except the smoke renders:

- **Smoke renders every run** (the cache always hits today: none of the 50 sampled runs among
  the last 209 successful `ci` runs rendered). The renders took about 4 minutes in a Linux docker
  container off CI when last timed, at the 2026-11-20 bootstrap (ops/lessons/judge-ci.md), not in
  CI; the nightly exam step, fetch included, takes 3.5 to 3.7 minutes (runs 47647060955,
  47517817046, 47266585820). `untrusted` waits for `reference`, so a full PR run's critical path
  grows by about that: today `reference` takes about 1.5 minutes and the
  whole run 5.5 (run 47766559389: reference 06:48:11–06:49:41, untrusted to 06:52:17, verdict to
  06:53:35). Records-only PRs are unaffected (ADR 0020).
- **Corpus fetch without cache** in two jobs: 83 MB from `raw.githubusercontent.com` with 16
  threads, each time (the cache step took 2 to 4 seconds and the fetch check 0 to 1, in the three
  nightly runs above).
- **The references artifact:** at 72 dpi, two pages per file and two engines, a few thousand
  small PNGs; one upload and one download per full run, kept 7 days. A `gh run rerun --failed`
  of the verdict (TICK rule b) reuses the run's ids, so after 7 days it fails with `None of the
  provided artifact IDs were found` and only a full rerun recovers; `results-smoke` has the same
  limit today. That error, and the id check's, print no `JUDGE-INFRA-FAILURE` marker (the removed
  cache-miss step did), so a rule b session reads the step's own error.
- **Nightly verdict:** about 3.6 minutes more (the exam step moves there); the reference job
  gets as much shorter.

- **References may move with the tools:** the cache froze the references of 2026-11-20; now
  each run renders with the runner's apt `mupdf-tools` and `poppler-utils`, unpinned, under the
  60-second tool timeouts. An Ubuntu update of either, or a file near a timeout (the MuPDF hang in
  ops/lessons/judge-ci.md), can change a PR's references against those its ratchet baseline was
  graded with, which reads as a regression on unchanged code. `reference.json` records the tool
  versions (`tools`, `reference.py` `tool_versions`) and from the apply on it travels in the
  `judge-reference-smoke` artifact, but nothing compares them from run to run: a reader of a
  surprising regression checks them by hand.

If the 4 minutes matter, a follow-up can split `untrusted` into a build job that doesn't need
`reference` and a short run job that does, so the renders run beside the build. This proposal
doesn't do it, to keep the change to the inputs.

## Risk if not applied

PR code that reads the runtime token can choose the references, the probe plan and the probe
inputs the judge grades it against (for example, references that agree with whatever its CLI
renders), or write into the trusted job's files through a restored cache, and on nightlies set the
exam references. On a PR run it can also add macOS journey results. Each of these passes a
`judge-verdict` that should fail.

## ADR 0036

- **Clause 1:** every input of the trusted jobs is now the base checkout, a hash-checked fetch
  against the protected manifests, an upload of the trusted reference job taken by the id it
  returned, an output under test from the job that is expected to make it on this event, or
  GitHub data read with the judge's token; the table above lists each. #1016 is the one input
  left, filed.
- **Clause 2:** an empty or non-numeric `ref_id` fails the verdict job by name before any
  download; a download whose id is not an artifact of this run, or whose digest differs, fails
  its step.
- **Clause 3:** not met by a CI-run test. The change adds no branch to a judge script; its
  failing branches are workflow steps, which no CI-run test reaches (ADR 0036's Verification
  counts lines reached only by a workflow step among what its measurement can't see). Filed as
  #1019. On the apply, the test plan reaches them once by hand: the empty id and a non-numeric
  id (step 4), an id from another run (step 5), and the skipped `e2e-macos` download on a PR
  (step 2), and a missing `e2e-linux` after `project-linux` succeeded (step 5: upload-artifact's
  default `if-no-files-found: warn` lets the job pass with no artifact, and the download then
  fails its step). Not reached by hand: a digest mismatch (download-artifact's own check).

## Test plan (owner, on the apply PR)

1. `git apply ops/proposals/judge-cache-scope/ci.diff` on main 44dd2f0 or later; if
   `ops/proposals/ci-docs-fast-path.md` was applied first, its hunks are elsewhere in the file
   (the classifier, `project-linux`, `pages`) and the diff should still apply; `actionlint` on the
   result reports nothing.
2. The apply PR's own run: `reference` shows `Reference renders + probe plan (every run, #252)`
   ran and both uploads printed an id; the verdict's `References and probe plan (the reference
   job's upload, by id)` step lists `judge-reference-smoke` only; no step in `reference` or the
   verdict mentions a cache; `untrusted` still restores (or saves) `corpus-smoke-…`; the verdict
   report matches the previous run's on unchanged code (same smoke and probe counts); on this
   `pull_request` run the `e2e-macos` step is skipped and the macOS journeys read as unknown.
   No earlier run uploaded a `reference.json` (the smoke one lived in the cache, the exam one
   never leaves its job), so compare the `Setting up mupdf-tools` and `Setting up poppler-utils`
   versions in this run's `Install reference tools` log with the previous run's (Cost).
3. A `workflow_dispatch` run on main after the merge: the verdict's `Exam corpus + references
   (nightly)` step runs, the exam aggregate and gates appear in the summary as before, the
   `e2e-macos` step runs, and the reference job has no exam step. If a main push run has
   `project-macos` failed meanwhile, its verdict skips the `e2e-macos` step and passes as before.
4. Fail-closed checks, once, in a scratch branch off the apply PR: set the verdict's `REF_ID` env
   to `""`, then to `abc`, and see `no reference artifact id: ''` and `...: 'abc'` fail the job.
5. In the same scratch branch, set both the `REF_ID` env and `artifact-ids:` to the
   `judge-reference-smoke` id of an earlier run, and see the download step fail. Then, with the
   ids restored, make `project-linux` remove `e2e-linux` after `cargo xtask ci linux` (a `run:
   rm -rf e2e-linux` step before its upload): the job passes with an upload warning and the
   verdict's `e2e-linux` download fails.
6. Record the measured `reference` duration and the run's total against run 47766559389 in
   #252's apply comment.

## Self-check (no spec: ops/tick/worker.md step 2)

- **Hostile input:** the point of the change; each input's treatment is in the table.
- **Fail closed:** a missing id, a missing artifact, a digest mismatch, a failed fetch
  (`fetch_corpus.py`'s 1% infra limit, as today) each fail the job; nothing is skipped on a miss
  any more (the old `JUDGE-INFRA-FAILURE: reference cache missing` branch is gone with the cache).
- **Limits:** the verdict job's 60-minute timeout covers about 1.5 + 3.6 minutes on nightlies.
- **Secrets:** the probe plan's signer p12 and password were already in the `probe-plan`
  artifact; the second artifact holds the same files. No exam data leaves the verdict job.
- **Other pending proposals on ci.yml:** `ci-docs-fast-path` (pending) touches other hunks;
  `m1-decrypt-probe` (#759) notes that the verdict's references could come from the cache's draw
  and its probe inputs from this run's; after this change both come from the run's one draw.
