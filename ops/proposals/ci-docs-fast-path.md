# Proposal: the CI docs fast path

Status: proposed 2026-12-06 (owner, interactive session, after PR #900's CI). Against main
ee220dc. Files: [`ci-docs-fast-path/ci.diff`](ci-docs-fast-path/ci.diff),
[`ci-docs-fast-path/records_only.diff`](ci-docs-fast-path/records_only.diff),
[`ci-docs-fast-path/test-records-only.diff`](ci-docs-fast-path/test-records-only.diff) and the
hand mutants [`ci-docs-fast-path/mutants.py`](ci-docs-fast-path/mutants.py).

## Problem
CI has two classes (ADR 0020, `ops/proposals/ci-records-fast-path.md`): a PR whose whole diff is
journal files and new pending lessons skips every job; any other PR takes the full run. A PR
that changes only Markdown instructions or decisions takes the full run too. PR #900 (ADR 0010
and `ops/tick/review.md`, two Markdown files) ran CI from 03:30:41 to 03:37:10 UTC, run
47603624410, with warm caches: `reference` 1m38s, then `untrusted` 3m13s (fmt, clippy, nextest,
the release build, the smoke corpus), `project-linux` 2m45s (web build, Playwright, fuzz build,
arlington, limits), the verdict 1m10s. Of the last 100 merged PRs (2026-11-29 to 2026-12-06),
22 changed only such Markdown (by file path; 14 were records only, 64 full).

None of those jobs reads that Markdown. The readers are `cargo xtask check-instructions`
(ADR 0028; it includes the decisions lint, ADR 0029) and `cargo xtask check-specs`, two of the
eight steps of `cargo xtask ci linux`, and the `policy` job (protected paths, signatures). Rust
tests read the text of committed files only under `specs/` (`include_str!` in
`xtask/src/decisions.rs`, `tools/arlington/tests/model.rs`) and of non-Markdown files
(`ops/areas.toml`, the protected-tests manifest, the limits baselines); one test,
`repository_areas_parse_and_name_existing_paths` (`xtask/src/issue_lint.rs`), checks that the
Markdown paths `ops/areas.toml` names exist, which only a delete or a rename can break, and both
take the full run. The web E2E reads `ops/metrics/dashboard.json`. `next-session`
reads `ops/tick/` files and `docs/milestones/` at run time, never in a test: a rename or a delete
of one takes the full run below.

## The change
### The classifier (`records_only.diff`)
`records_only.py` gets a `--docs` flag (first argument only): it prints `true` when every
changed path is a docs path, else `false`. Without the flag nothing changes. A docs path:
- a top-level `AUTOMATION.md`, `PLAN.md`, `README.md` or `CLAUDE.md` (exact names; not
  `CONSTITUTION.md`, which is protected);
- a path under `docs/` or `ops/` ending in `.md`, every segment one `[A-Za-z0-9._-]` name starting
  with a letter or digit, and not under `ops/judge/`, `ops/driver/`, `ops/rulesets/` or
  `ops/protected-tests/` in any letter case (a case-insensitive checkout would fold `ops/Judge/`
  into `ops/judge/`);
- added (000000 → 100644) or modified (100644 → 100644) only: a delete, a rename (`--no-renames`
  reads it as a delete and an add), a mode change, a symlink or a gitlink is a full run, as is an
  empty diff.

`specs/` is not a docs path, since Rust tests include spec files. Every record path is a docs
path, so `--docs` is a superset of the records rule.

### The workflow (`ci.diff`)
1. The `Records only?` step (job `classify`, still trusted, still the base commit's classifier)
   runs the classifier with `--docs` too, after the parent checks and only when the records
   result is not `true`. It exports `docs_only`, `true` only for a clean `true` on a
   `pull_request` into the default branch, as `records_only`. So the two are never both
   `true`. A base without the flag (the commit that applies this, a PR based before it) exits 2,
   so `docs_only` is `false` and the run is full.
2. `reference`, `untrusted`, `project-linux`, `project-macos` and `judge-verdict (full)` add
   `&& needs.classify.outputs.docs_only != 'true'` to their `if:`. `policy` doesn't: it runs on a
   docs-only PR (protected paths, signatures, `cargo deny`, `cargo vet`).
3. A new untrusted job `docs-checks`, `needs: classify`, `if: docs_only == 'true'`: the judge and
   PR checkouts, the pinned config, then `cargo xtask check-instructions` and `cargo xtask
   check-specs` in the PR checkout.
4. The gate (`judge-verdict`, the required check, unchanged name) needs `[classify, verdict,
   policy, docs-checks]` and passes in exactly three states:
   - records only: `records_only` `true`, `docs_only` `false`, a `pull_request` into the default
     branch, the full verdict skipped (as today, now also requiring `docs_only` to be `false`);
   - docs only: `records_only` `false`, `docs_only` `true`, a `pull_request` into the default
     branch, the full verdict skipped, `policy` and `docs-checks` both `success`; it writes
     `judge-verdict: docs only …` to the step summary;
   - full: both outputs `false` and the full verdict `success`.
   Every other state fails (`classify` not successful, a missing or odd output, a docs-only
   push, a docs-only PR on another base, a failed or skipped `policy` or `docs-checks`).

Expected docs-only run: `classify`, then `policy` (about 30 s on PR #900) beside `docs-checks`
(a cold `xtask` build and two checks), then the gate. The first applied run measures it.

### Readers of the job names
`cargo xtask next-session` reads the job named `judge-verdict` in a nightly run (#638), which is
never docs only; `docs-checks` is skipped there, which that rule accepts. `cargo xtask metrics`
counts failing jobs by name, so a failed `docs-checks` shows up under its own name.

### The cases
| Event, state | `records_only` | `docs_only` | Jobs | `judge-verdict` |
|---|---|---|---|---|
| PR into main, only record paths | `true` | `false` | as today | pass, "records only" |
| PR into main, only docs paths, at least one not a record | `false` | `true` | `classify`, `policy`, `docs-checks` | pass when both passed, "docs only" |
| the same, `policy` or `docs-checks` fails | `false` | `true` | the same | fail |
| PR into main, any other path, a delete or a rename | `false` | `false` | full run | the full verdict's result |
| PR on another base, push, schedule, dispatch | `false` | `false` | full run | the full verdict's result |
| the base has no `--docs` (the applying PR) | by the records rule | `false` | records or full | as today |
| `classify` fails | none | none | all skipped by `needs` but the full verdict, which fails | fail |

### Security self-check
- **Who decides the skip.** The base commit's classifier, as for records; a PR can't widen the
  rule that grades it, and a PR changing `ci.yml` is not docs only and needs owner signatures.
- **What a docs PR carries untested by the build.** Markdown under `docs/`, `ops/` (minus the
  protected and test directories) and four top-level files. No build, test or judge job reads
  it; sessions read instructions as data (CONSTITUTION 1), and the PR review (ADR 0010) still
  reviews them. Pushes to main and the nightly keep the full run, so anything this misses shows
  on main within one run.
- **What still runs.** `policy` (the protected-path and signature checks, dependency policy) and
  the two xtask checks that read these files. `docs-checks` runs PR code, like `project-linux`,
  in an untrusted job with no token.
- **Skipped as success.** The gate always runs and passes a skipped full verdict only in the
  records or docs state above; a skipped `docs-checks` or `policy` fails the docs state.
- **What broken implementation still passes:** a future Rust test or tool that reads a docs-path
  file at build or test time (none today; the Problem section lists the readers). Such a change
  would take the full run itself (it touches code); only a later docs-only edit of that file
  would skip it, and main's full run then catches it.

## Tests (ADR 0014)
The existing protected test `ci-records-fast-path` (`test-records-only.py CLASSIFIER WORKFLOW`)
grows to cover the docs path (`test-records-only.diff`); its manifest entry, targets and the
committed-entry count stay as they are:
1. the classifier: every records case in `--docs` mode prints `true`; 14 docs diffs print `true`
   with `--docs` and `false` without; 34 docs near misses print `false` (code, a spec,
   `CONSTITUTION.md`, `constitution.md` and `claude.md` through the index, another top-level
   file, Markdown under each excluded `ops/` directory and `ops/Judge/`, `Docs/`, `Ops/`, `apps/`,
   `xtask/`, `.github/`, `.claude/`, `ops-x/` and `docsx/`, non-Markdown under `ops/`, `.MD`, a
   suffix, a space or a leading dot in a segment, a delete, a rename, 100755 new or changed, a
   symlink, a gitlink, the empty diff); 4 more bad inputs exit 2;
2. the step: 16 new cases (a PR with code next to a journal file gives `false`/`false`; a docs PR into main or `trunk` gives `docs_only=true`; a push, a
   schedule, another base, an unknown default, another head, no merge give `false`; a records PR
   gives `true`/`false`; an old classifier without `--docs`, one printing `true` in both modes, a
   `--docs` run exiting 1 or printing `TRUE`, a failing records run, and the argument order).
   One old case keeps its input and its `records_only=false` but gains `docs_only=true`: "full
   PR" (a journal file and `ops/TICK.md`) is a docs-only PR now; "full PR with code" takes its
   old role (CONSTITUTION 14);
3. the gate: 37 `needs` states (the 19 old ones with `docs_only` added, and 18 new ones: the
   docs states, and records or full states with `docs_only` missing or `true`), each with both
   summary lines checked;
4. structure: `classify` exports `docs_only` and runs the base classifier with `--docs`; the four
   build jobs and the full verdict skip on `docs_only`, `policy` doesn't; `docs-checks` needs
   `classify`, runs only on `docs_only`, pins the config, runs both checks in `pr` and has no
   `continue-on-error` (which would leave it green over a failed check); the gate
   needs all four jobs; `docs-checks` is a known job.

Results on 2026-12-06 (macOS, `/usr/bin/python3` 3.9.6 and Homebrew python3):

| Targets | Result |
|---|---|
| the old test, main's classifier and `ci.yml` | 201 checks, 0 failed |
| the new test, main's classifier and `ci.yml` | 298 checks, 138 failed |
| the new test, the proposal's classifier, main's `ci.yml` | 298 checks, 51 failed |
| the new test, the proposal's classifier and `ci.yml` | 411 checks, 0 failed (both pythons) |

`actionlint` reports nothing on main's `ci.yml` or the patched one.

`mutants.py TEST CLASSIFIER WORKFLOW` (33 hand mutants in the new code, one exact replacement
each): all killed. The full run covered the first 32; the 33rd (`continue-on-error` on a
`docs-checks` step, PR #904 R1.2) was added with its check and run on its own (411 checks, 1
failed), and the test change around it only adds checks. The first run of 34 found one gap (an `ops`/`docs` prefix without the slash
passed `ops-x/` and `docsx/`; now two near misses) and two equivalent mutants (the classifier
first checked the records rule, which every docs path already covers, so that branch was removed;
`--docs` read anywhere, which the usage check refuses either way).

## Apply steps (the owner, one signed commit on main)
1. Check that nothing moved since ee220dc: `git log --oneline ee220dc..origin/main --
   .github/workflows/ci.yml ops/judge/records_only.py
   ops/protected-tests/ci-records-fast-path/test-records-only.py` prints nothing (else ask for
   rebased diffs).
2. `git apply ops/proposals/ci-docs-fast-path/ci.diff ops/proposals/ci-docs-fast-path/records_only.diff ops/proposals/ci-docs-fast-path/test-records-only.diff`.
3. `ops/protected-tests/ci-records-fast-path/test-records-only.py ops/judge/records_only.py
   .github/workflows/ci.yml` prints `411 checks, 0 failed`, and `python3
   ops/judge/selftest.py` passes.
4. AUTOMATION.md §6.3 (not protected; the same commit or the agent's follow-up): after "…and
   `judge-verdict` passes it as records only" add "; a PR into main whose whole diff is Markdown
   under `docs/` or `ops/` (not the protected or test directories) or one of four top-level
   files (`ops/judge/records_only.py --docs`) skips them too but `policy`, runs `docs-checks`
   (check-instructions, check-specs), and `judge-verdict` passes it as docs only when both
   passed". ADR 0020 "The records fast path" gets a one-line note pointing here.
5. Replace this file's `Status:` line with the applying commit; the diffs and `mutants.py` stay as
   records.
6. The applying PR takes the full run (its base has no `--docs`). The first docs-only PR after it
   shows `docs_only: true`, `policy` and `docs-checks` passed, the five jobs skipped and
   `judge-verdict` passed with the "docs only" line; the first records PR and the first work PR
   show today's runs.

## Risk if it isn't applied
Every docs-only PR keeps the full run (about 6.5 minutes warm on PR #900, more cold), about one
PR in five, holding Linux runners the work PRs wait for. Nothing breaks.
