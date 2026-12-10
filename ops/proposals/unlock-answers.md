# Proposal: the unlock probe's answers are written nowhere; the verdict reads them from the input

Status: **applied** by the owner for #1133 (#1257), 2026-12-10, in one signed commit: `judge.diff`
as is, and `test-unlock.py` copied over `ops/protected-tests/m1-decrypt-probe/test-unlock.py`.
Proposed for #1133 (`ops-security`, `ops-sev:high`; audit 0010 AS.2), 2026-12-09.
Against main bf86b19, after judge-cache-scope was applied (#1132, PR #1151).
It touches protected files (CONSTITUTION 12): `.github/workflows/ci.yml`, `ops/judge/reference.py`,
`ops/judge/verdict.py` and `ops/judge/selftest.py`. It also replaces one unprotected test,
`ops/protected-tests/m1-decrypt-probe/test-unlock.py`. That test checks today's `unlock.json`
and fails against the new files, so it goes in the same owner commit.

Files:
- [`unlock-answers/judge.diff`](unlock-answers/judge.diff): the four protected files (`git apply`
  from the repository root; 84 lines added, 27 removed).
- [`unlock-answers/test-unlock.py`](unlock-answers/test-unlock.py): the new copy of
  `ops/protected-tests/m1-decrypt-probe/test-unlock.py`.

## Problem

The M1 gate's `smoke_probe_unlock >= 0.95` scores decryption. The reference job encrypts 25
fixtures, each with a page count drawn on this run, and the CLI must print each count through
`info FILE --password PW` (ops/proposals/m1-decrypt-probe.md). The drawn counts are the
answers. `reference.py` writes them to `OUT_DIR/unlock.json`, and its docstrings say that file
"stays in the judge job" and is "never handed to the untrusted job".

Since judge-cache-scope, the reference job uploads `OUT_DIR` (`ref/smoke`, `unlock.json`
included) with `probes` as the artifact `judge-reference-smoke`. That upload happens before the
`untrusted` job starts (ci.yml, step `Hand references and probe plan to the verdict job`). Every
job of a run holds the run's runtime token, and PR code in `untrusted` can download the run's
artifacts with it (argued in #252, not reproduced). So a CLI built with a build script that
fetches the artifact could print this run's answers without decrypting anything. The issue
calls this AS.2. It is not new: before #1151, the `ref-smoke-v1` cache could be restored the
same way. judge-cache-scope fixed integrity, not secrecy.

## Proposed change

1. **`reference.py` writes no answer.** `build_unlock` still draws each count, makes the
   fixture, encrypts it and checks with `unlock_problem` that qpdf reads exactly the drawn
   count with the user and owner passwords and refuses the wrong one, as today. It then keeps
   the count nowhere: no `unlock.json`, and nothing in `OUT_DIR` comes from the draw. The
   module and `build_unlock` docstrings now say what `OUT_DIR` is: uploaded before the
   untrusted job runs, so it holds nothing a run draws.
2. **`verdict.py` reads each count from its input.** For an `open` probe, `check_unlock` runs
   `qpdf --password=<the plan's password> --show-npages <input>` on the input from the
   reference job's own upload (downloaded by id, #252) and compares the CLI's count with that.
   The reference job has already checked that qpdf reads the drawn count from these same
   bytes, so the expected value is unchanged. A missing input (for any probe), or a qpdf that
   exits non-zero or prints no integer, is the judge's fault, not the CLI's: the verdict stops
   with `JUDGE-INFRA-FAILURE`, exit 75, as the sha256 mismatch did before. The sha256 check goes
   away: plan, inputs and counts can no longer come from two draws, because the counts come
   from the inputs. The verdict job already installs qpdf (`*tools`).
3. **`ci.yml` `untrusted`: the probe plan arrives after the build.** The `download-artifact`
   step for the probe plan moves from before `fmt` to just before `Run jpdf-cli`. The PR's
   build scripts and tests then run before this run's inputs are on disk. This only raises the
   bar: PR code holding the run's token can download `probe-plan` whenever it runs, and a
   process it leaves behind can wait for `probes/` (see Residual risk). A comment on the
   reference job's upload records the rule: nothing in it is an answer a run draws.
4. **`selftest.py` (`--e2e`, run by the reference job on every full run):** `unlock_unit`
   checks that after a real `reference.py` run the reference dir holds only `reference.json`,
   `png/*` and `txt/*`, that `reference.json` holds only `tools` and `files`, and that the plan
   holds all 75 unlock probes. It also makes its own 7-page R6 fixture with
   `unlock_fixture` and qpdf, so the expected count comes from the test, not from the code
   under test, and grades it through `verdict.check_unlock`:
   - 7 pages passes, with the user password and with the owner password;
   - 8 pages, `true`, `"7"`, `7.0`, non-JSON output, or exit 2 fails;
   - a refused wrong password passes; an accepted wrong password fails;
   - a missing input exits 75, for an `open` probe and for a `refuse` probe;
   - a count qpdf can't read (a plan password it refuses) exits 75.

### Why the reference renders stay in the upload

Issue #1133 also asks to keep the reference renders out of anything uploaded before
`untrusted` finishes. This proposal doesn't, for these reasons:

- The renders are not drawn. They are `mutool`/`pdftoppm`/`pdftotext` output on the public
  smoke corpus, which `untrusted` already fetches. PR code there can `apt-get install
  mupdf-tools poppler-utils` and make the same files itself. Hiding the copy protects nothing
  the job can't recompute.
- Keeping them out costs a second render in the verdict job. The reference step took 5 min 13 s
  in run 48382373261 (19:09:34 to 19:14:47 UTC), and the verdict runs after `untrusted`, so
  every full run gets about 5 minutes longer. The verdict's renders could also drift from the
  ones the reference job planned with (an apt update between jobs, a file near the 60-second
  tool timeout).

The unlock counts are different. They are drawn per run, so this run's answer table exists
only in the judge's files.

If the owner wants the renders out anyway: drop `ref/smoke` from the `judge-reference-smoke`
upload, and add a step to the verdict job before `Verdict (smoke)` that runs
`python3 judge/ops/judge/reference.py judge/ops/judge/corpus/smoke.tsv corpus/smoke ref/smoke 2>/dev/null`
(no `--probes`). Then pass `--ref ref/smoke`. Item 1 is still needed with that variant.

## Every input of the unlock check, before and after

| Input | Used as | Today (after #1151) | After |
|---|---|---|---|
| probe plan, `probes/inputs/unl-*.pdf` | what to grade, the encrypted inputs | the reference job's upload, by id (verdict); by id before the build (untrusted) | same upload, by id (verdict); by id after the build and tests (untrusted) |
| drawn page count | the expected answer | `ref/smoke/unlock.json` in `judge-reference-smoke`, uploaded before `untrusted` starts | written nowhere; qpdf reads it from the input in the verdict job |
| sha256 per input | detects inputs and counts from two draws | in `unlock.json` | not needed: one upload holds the plan and inputs, and the count comes from the input |
| CLI result | output under test | `results-smoke` from `untrusted` | unchanged |

The new deciding input (qpdf's count) is computed in the trusted verdict job, from bytes PR
code can't write (the reference job's upload by id), with the judge's own qpdf (P24 clause 1).

## Cases of the changed check and what each does (P24 clauses 2 and 3)

| Case | Result | Test (CI-run: `selftest --e2e` in the reference job) |
|---|---|---|
| `open`, CLI exit 0 with qpdf's count | pass | `unlock unit: 7 pages with jpdf-user passes`, `... jpdf-owner passes` |
| `open`, another count, `true`, a string, a float, null, no stdout, bad JSON | fail | `8 pages, true, "7" or 7.0 ... fails`, `non-JSON output ... fails`; every listed form in test-unlock.py's `stub:` cases (Linux CI too) |
| `open`, CLI status not `ok` | fail with the status | `exit 2 with ... fails` |
| `refuse`, CLI exit 2 | pass | `wrong password refused passes` |
| `refuse`, any other status | fail | `wrong password accepted fails` |
| input missing (`open` or `refuse`) | exit 75 | `a missing input is an infra failure`, `... for a refuse probe too` |
| qpdf exit non-zero with the plan's password | exit 75 | `a count qpdf can't read is an infra failure` |
| qpdf exit 0 but stdout not an ASCII integer | exit 75 | test-unlock.py `stub: qpdf prints no integer ...`, `stub: qpdf prints nothing ...` (a real qpdf doesn't do it) |
| `unlock.json` left in the reference dir (a decoy) | ignored | test-unlock.py `the count in a reference-dir unlock.json fails` |

On Linux CI (`cargo xtask protected-tests` in `project-linux`) there is no qpdf. There
test-unlock.py runs its verdict count cases with the verdict module's qpdf call stubbed (the
`stub:` cases: every output form and status, the exact qpdf command, and the three ways qpdf
can fail to give a count), and skips, with a SKIP line, only its cases with a real qpdf and its
reference cases. Without qpdf the new copy runs 47 cases, main's copy 42. The selftest cases
above run with qpdf in the reference job on every full run. So each failing branch has a
CI-run case (P24 clause 3). Of the mutant `got = int(got)` in check_unlock, which would pass
`"3"` and `3.0`, the stub cases fail 3 of 47 without qpdf.

## Tests run (session of 2026-12-09, macOS, qpdf 12.4.2, Python 3.12 venv with pillow 12.0.0, numpy and pyhanko 0.38.1)

- `test-unlock.py` (new copy) against the patched files: **235/235 passed**; with qpdf off
  PATH, 47/47 (the rest skip). Against main's files: 217/235. The 18 failures are exactly the
  changed behaviour: the missing-input stops, the counts read with qpdf (stubbed and real), the
  stops when qpdf gives no count, and an empty reference dir.
- The protected-test runner, as P5 asks: `cargo xtask protected-tests --copy
  ops/judge/verdict.py=<copy> --copy ops/judge/reference.py=<copy> --copy
  .github/workflows/ci.yml=<copy> --test m1-decrypt-probe=ops/proposals/unlock-answers/test-unlock.py`
  passes every macOS entry (exit 0; `m1-decrypt-probe` 235/235, `ci-records-fast-path` ok on
  the patched ci.yml). Without `--test`, main's `m1-decrypt-probe` test fails on purpose against
  the patched files: it exits 75 (`JUDGE-INFRA-FAILURE`, its input has no `unlock.json` count
  any more), which is why step 2 of Apply replaces it in the same commit. No entry lists
  `ops/judge/selftest.py`, so it takes no `--copy`.
- `selftest.py`'s `e2e()` from the patched copy on the fetched smoke corpus (60-file sample):
  **PASS, 0 failures**. The 17 new `unlock_unit` checks passed. The good fake still scores
  `probe_unlock` 1.0, and the leaky fake (which accepts a wrong password) 0.6667.
  `unit()` is unchanged by this diff; it needs the repository root, so it was not run on the
  copy.
- `actionlint` on the patched ci.yml: no findings (as on main).
- The diff reproduces the patched copies exactly when applied to copies of main's files (a
  hunk applier with exact context in the session scratch directory; the guard refuses
  `git apply` of a protected diff to agents).

## Apply (owner, one signed commit)

1. `git apply ops/proposals/unlock-answers/judge.diff`
2. Copy `ops/proposals/unlock-answers/test-unlock.py` over
   `ops/protected-tests/m1-decrypt-probe/test-unlock.py` (mode 100755, as today).
3. Run `python3 ops/protected-tests/m1-decrypt-probe/test-unlock.py` (Python 3.11+, qpdf on
   PATH) and `python3 ops/judge/selftest.py --e2e --corpus <smoke corpus>`; both must pass.
4. Set this file's Status line to applied.

The diff doesn't overlap `ops/proposals/judge-prev-artifacts/ci.diff` (#1226). That diff
changes the verdict job from line 420 on; this one changes lines 134 to 255. The two apply in
either order; `git apply` takes the shifted line numbers.

## Residual risk (not fixed here)

- **The CLI under test can run any program.** `run_untrusted.py` runs `jpdf-cli` without a
  sandbox, and PR code earlier in the job can install qpdf. A CLI that shells out to qpdf, or
  a process a build script leaves running that watches for `probes/`, can still answer the
  unlock probe without the product decrypting. So can a build script that downloads
  `probe-plan` with the run's token (the premise of #252) and runs qpdf on its inputs: the
  passwords are in the plan. This proposal removes the ready-made answer table, not the
  ability to compute it. All of these are gaming in code a reviewer reads
  (CONSTITUTION 14, 16). Closing them needs isolating the CLI run (no exec, no network, a clean
  job), which is a bigger change than this issue.
- **The renders stay readable** to `untrusted`, as argued above.

## Risk if not applied

The M1 gate's unlock criterion stays readable by PR code before the CLI runs. The judge's own
comments ("never handed to the untrusted job") stay false.
