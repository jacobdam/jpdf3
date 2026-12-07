# Proposal: score M1's decryption without a renderer (#566)

Status: **applied** (option A) by the owner for #566 (#759), 2026-12-07, in one signed commit:
`unlock.diff` as is (its hunks applied on main after d23217d's `selftest.py` change), the test
moved to `ops/protected-tests/m1-decrypt-probe/test-unlock.py` with its manifest entry
(`m1-decrypt-probe`). Proposed 2026-12-04; revised for #782 on 2026-12-05 (audit 0008's CX.7
and AS.7, below). Option A changes `ops/judge/gates.toml`, `ops/judge/reference.py`,
`ops/judge/run_untrusted.py`, `ops/judge/verdict.py`, `ops/judge/selftest.py` and
`ops/judge/selftest/fake_cli.py`, all protected (CONSTITUTION 12), so the owner applies it with
a signed commit. The exact diff is `ops/proposals/m1-decrypt-probe/unlock.diff`, made against
main at 25e3099 (the newest change to any of the six files is 6f80544, #791's selftest case);
each hunk was checked against that commit's files. Its test is
`ops/proposals/m1-decrypt-probe/test-unlock.py`. The CLI contract
(`ops/judge/CONTRACT.md`) doesn't change: the new probe uses `jpdf-cli info FILE --password PW`
and exit code 2 for a wrong password, which the contract already defines.

**Revision for #782.** The first version took its inputs from the smoke corpus and graded the
page count alone. Audit 0008 found two gaps:

- *CX.7, a revision could go unscored:* with four qualifying corpus files the cycle gave R2 to
  R5 and no R6, and an input qpdf failed on was dropped after the cap, so a revision could
  vanish; a CLI that refused every R6 file could still score 1.0.
- *AS.7, the count could be read without decrypting:* stream dictionaries and the xref stream
  stay plaintext, so counting them (one content stream per page) gave the right count on
  several qpdf-encrypted files.

This version makes its own inputs. `reference.py` writes 25 fixtures, five per revision R2 to
R6, each with a page count it draws on that run, every page sharing one content stream, and a
drawn number of page-shaped padding objects; qpdf encrypts each into object streams, and qpdf
then confirms the revision, the count and the wrong password's refusal. An input that fails
any check stops the reference job (`C.infra_fail`, exit 75), so every revision is scored or
nothing is. The counts go to `OUT_DIR/unlock.json`, which stays in the judge job: the plan
names no count. The contract's `info` prints only the page count, and M1 has no `text` command
(PLAN.md §8 puts text in M3), so the decrypted value the probe checks is still the page count;
what changes is that nothing in plaintext determines it.

## Problem

The M1 gate (`ops/judge/gates.toml`, `[M1]`) requires `smoke_probe_decrypt >= 0.95`. A decrypt
probe runs `jpdf-cli render FILE --page 1 --dpi D --out OUT.png --password PW` on a copy that
qpdf encrypted with R2, R4 or R6 (`ops/judge/reference.py`, `build_probes`;
`ops/judge/run_untrusted.py`, kind `decrypt`). It passes only when that PNG matches MuPDF's
render of the unencrypted original within `MATCH_MAX_FRACTION` (`ops/judge/verdict.py`,
`k == "decrypt"`). So the probe needs a page renderer: content interpreter, fonts, images and
colour spaces, which PLAN.md §8 puts in M2.

PLAN.md §8 puts the standard security handler R2–R6 in M1, and M1's exit criteria there
("`wide` corpus: 0 panics/timeouts; opens ≥ 99.5% of what qpdf opens") say nothing about
rendering. The M1 issues follow PLAN: #579 (R2 to R4), #580 (R5 and R6) and #581 (decrypt
strings and streams, `jpdf-cli --password`). Once they merge, M1's own work is done, but
`smoke_probe_decrypt` stays at 0 until most of M2 has merged, so the M1 gate can't pass and the
`m1` tag waits for M2 (ops/TICK.md §9 step 4 reads `gates.M1.pass`).

**Evidence.** `gates.toml` line 13; `run_untrusted.py` lines 70–72; `verdict.py` lines
151–154. On main today, `jpdf-cli render` exits 3 for every page, so `smoke_probe_decrypt` is
0.

## Options

| | What changes | M1 measures decryption | Cost |
|---|---|---|---|
| **A (recommended)** | A new probe kind `unlock` scores decryption through `info --password` on fixtures the judge makes; `smoke_probe_unlock >= 0.95` replaces `smoke_probe_decrypt` in `[M1]`, which moves to `[M2]` | yes: R2, R3, R4, R5 and R6, user and owner passwords, wrong-password refusal | 133 added lines in the judge, one test script |
| B | `smoke_probe_decrypt` moves to `[M2]`, and the security handler moves from M1 to M2 in PLAN.md §8 | no, and M1 ships no decryption | one line in the judge; a scope change in PLAN.md (the owner's) |
| C | `smoke_probe_decrypt` moves to `[M2]`; nothing replaces it | no: M1's handler ships unjudged until M2 | one line in the judge |

**Recommendation: A.** It keeps PLAN.md's scope and gives M1 a judge measure of exactly what
M1 builds. B moves work the M1 issues already plan (#579 to #581, and the trust-boundary
design #568, closed) and leaves the M1 tag saying nothing about encryption. C is A without the
measure: the judge would first see the handler at M2, when a bug in it shows up as a render
mismatch among many other causes.

### Option A: the `unlock` probe

**Inputs** (`reference.py`, `build_unlock`). The trusted reference job writes
`PROBE_COUNTS["unlock"]` = 25 fixtures and encrypts the i-th with revision `UNLOCK_REVS[i % 5]`:
R2 (RC4 40-bit), R3 (RC4 128-bit), R4 (AES-128), R5 (AES-256, `--force-R5`) and R6 (AES-256),
five of each, with qpdf, user password `jpdf-user`, owner password `jpdf-owner` and
`--object-streams=generate`. Nothing comes from the corpus, so the number of inputs and their
revisions don't depend on it.

- *The fixture* (`unlock_fixture`): a PDF 1.7 file with a catalog, a page tree of n pages
  (n drawn from 2 to 64), one content stream that every page uses, and p padding dictionaries
  (p drawn from 0 to 64), each a page dictionary with `/Type /JPDFPad`, listed in an array
  under the catalog's `/JPDFPad` key so qpdf keeps them. Draws use `random.SystemRandom`, fresh
  each time the reference job builds the plan.
- *What stays in plaintext:* with `--object-streams=generate` every non-stream object, the page
  tree included, goes into an object stream, which is encrypted. Dictionary integers in plain
  objects are not encrypted (ISO 32000-2 §7.6.2), and stream dictionaries can't go into object
  streams (§7.5.7), so each object stream's `/N`, the xref stream's `/Size` and each stream's
  `/Length` stay readable. They give the number of objects, n + p plus a constant, never n
  alone. The number of streams follows n + p too: the content stream, the xref stream and one
  object stream, or two once n + p reaches 98 (qpdf 12.4.2 splits there; the review of PR #831
  measured it on 300 fixtures). The best guess of n from n + p is right for about 3% of inputs.
- *Checked before use* (`unlock_problem`): no `/Count` in the bytes or in any stream that
  inflates (`common.raw_and_inflated`); `qpdf --show-encryption` reports `R = <rev>`; `qpdf
  --show-npages` gives n with the user and the owner password and fails with `jpdf-wrong`.
  Any failure, or qpdf failing to encrypt, stops the job with `JUDGE-INFRA-FAILURE` and exit 75
  (CX.7: "or fail the reference setup when coverage is missing"). CI's "Reference renders +
  probe plan" step runs `reference.py ... 2>/dev/null`, so its log shows only the exit code,
  not the marker or which input and check failed; rerun the step without the redirect (or
  run `reference.py` locally) to see the reason. This proposal leaves the redirect as it is.
- *Where the answers live:* `OUT_DIR/unlock.json` maps each input's file name to n and the
  sha256 of the encrypted input (`{"pages": n, "sha256": ...}`). `OUT_DIR`
  is the reference directory, which stays in the judge job (`reference.py`'s docstring; CI's
  `ref/smoke`). The probe plan and the encrypted inputs, which the untrusted job gets, hold no
  count. CI caches `ref/smoke` and `probes` together (the `ref-cache` step, keyed on the smoke
  manifest, `reference.py` and `lib/common.py`), and a new draw happens when the key changes.
  The verdict job, though, restores `ref/smoke` from the cache and takes `probes` from this
  run's `probe-plan` artifact; when two runs with different events (a push and the nightly)
  both miss the cache, draw their own inputs and only one saves the cache, the other's
  verdict would grade its inputs against the first draw's counts. So `check_unlock` hashes
  each input and, on a sha256 that isn't the recorded one, stops the verdict with
  `JUDGE-INFRA-FAILURE` (exit 75) instead of grading: the fault is the judge's, not the CLI's.
  The next run that hits the cache gets inputs and answers from one draw.
- *R3 and R5:* the `decrypt` probe's variants are R2, R4 and R6; `unlock` adds R3 and R5,
  which PLAN.md's "R2–R6" and #580 include. The `decrypt` probe is unchanged.

Each input gives three probes, all `jpdf-cli info FILE --password PW` under the `info` time
limit (20 s, CONTRACT.md), 75 in all:

| Probe | Password | Passes when |
|---|---|---|
| `unlock-<rev>-user-<i>` | `jpdf-user` | exit 0 and stdout `{"pages": N}`, N an integer equal to the input's drawn count |
| `unlock-<rev>-owner-<i>` | `jpdf-owner` | the same |
| `unlock-<rev>-wrong-<i>` | `jpdf-wrong` | exit 2 (a clean typed error); exit 0, exit 3, a crash or a timeout fails |

**Grading** (`verdict.py`, `check_unlock`). The expected count comes from
`<ref>/unlock.json` (the `--ref` directory), keyed by the input's file name; an input missing
from it, or a missing file, fails the probe, and an input whose sha256 differs from the
recorded one stops the verdict (above). `"pages": "3"`, `3.0` or `true` fail (the corpus
`info` grading accepts anything `int()` takes; this probe is stricter). The metric is
`probe_unlock`, the pass ratio over all three kinds, so a CLI that accepts every password
scores 2/3, one that refuses every encrypted file 1/3, and one that checks passwords but
guesses counts from the plaintext about 1/3 + 2/3 × 3%, all below 0.95. A CLI that fails one
revision completely loses 10 of 75 probes (0.87). A crash or timeout is a crash of the
verdict, as for every probe.

**Gates.** `[M1]` requires `smoke_probe_unlock >= 0.95` instead of `smoke_probe_decrypt`;
`[M2]` requires `smoke_probe_decrypt >= 0.95` next to its render criteria. Gates are
cumulative, so M2 and later still require `smoke_probe_unlock`.

**What M1 must build to pass it:** xref streams (#575) and object streams (#576), since
`--object-streams=generate` writes both; the handler's file key, user and owner password checks
for R2 to R6 (#579, #580); and decryption of streams (#581): an object stream is a stream.
String decryption is not exercised (a page tree holds no strings that `info` needs). The
expectations match ADR 0022 (#568): every revision R2 to R6 is read, R5 included (point 6),
and a wrong password is `IncorrectPassword`, exit 2 (point 10). On main
today, `jpdf-cli info` exits 3 on every `unlock` input ("not implemented: cross-reference
streams"), so `probe_unlock` starts at 0 and the ratchet baseline holds no `unlock` probe
until they pass.

**Selftest.** The good fake (`selftest/fake_cli.py`, `info` through qpdf with the given
password) must score `probe_unlock >= 0.9`. The leaky fake now opens every file with
`jpdf-user` whatever `--password` says, a handler that never checks the password, and must
score below 0.7 (it scores 0.6667: every wrong-password probe fails). The leaky fake's other
commands are unchanged.

### Option B: move the deliverable

`gates.toml`, the same two lines as A's diff with `smoke_probe_decrypt` moved and no
`smoke_probe_unlock`:

```diff
-[M1]   # syntax, filters, encryption
-min = { smoke_open_rate = 0.98, exam_open_rate = 0.97, smoke_probe_decrypt = 0.95 }
+[M1]   # syntax, filters
+min = { smoke_open_rate = 0.98, exam_open_rate = 0.97 }
 
-[M2]   # rendering
-min = { smoke_render_match = 0.95, exam_render_match = 0.90 }
+[M2]   # rendering, encryption
+min = { smoke_render_match = 0.95, exam_render_match = 0.90, smoke_probe_decrypt = 0.95 }
```

and in PLAN.md §8 (not protected, but the scope is the owner's, ADR 0011 §7), "standard
security handler R2–R6" moves from the M1 row's deliverables to the M2 row's; #579 to #581 then
move to M2. PLAN's milestone names ("Syntax & security") would need a new word too.

### Option C: move the probe only

The `gates.toml` part of B with the M1 comment kept (`# syntax, filters, encryption`), and no
PLAN.md change.

## Security self-check (specs/_TEMPLATE.md, the items that apply)

- **What broken implementation still passes?**
  - A CLI that reads the answer instead of decrypting: the counts are only in the reference
    directory, which the untrusted job never gets; the inputs' names (`unl-r6-4.pdf`) and the
    plan carry no count and no corpus blob, so there is no unencrypted original to read (the
    first version's names held the blob; the `decrypt` probe's still do, unchanged).
  - A CLI that hard-codes the judge's passwords: gaming (CONSTITUTION 14); the passwords are in
    the protected `reference.py`.
  - A CLI that checks the password and guesses the count without decrypting (AS.7): the
    plaintext gives n + p plus a constant, with n and p drawn independently; `test-unlock.py`
    runs 30 such guessers (`/N - k`, `/Size - k` for every small k, the number of streams, and
    2) over 25 fresh inputs and requires each to match at most 5; with p = 0 or p up to 3
    instead of 0 to 64 they match 25 and 11 (two of the hand mutants below).
  - A CLI that derives the key without checking the password and exits 2 because the object
    stream won't inflate: it passes the wrong-password probe, which is the right outcome for
    the user (exit 2, nothing shown); the password checks themselves are #579's and #580's
    unit tests' to pin.
  - A CLI that handles four revisions and refuses the fifth (CX.7): each revision has 15 of the
    75 probes, so it scores at most 0.87; the reference job can't produce a plan that lacks a
    revision, since any input it can't confirm stops it.
- **Each check has a should-reject case and a near-miss should-accept case**
  (`test-unlock.py`, below): one page short and one over, the count as a string, float or
  `true`, a misspelled key, an array, non-JSON, `null`, no stdout, an input missing from
  `unlock.json` and no `unlock.json`; every non-ok status for the open probes and every
  non-error status for the wrong-password probe; in the reference, a count one over, the wrong
  revision, a missing file, an unencrypted file and a "wrong" password that opens, each refused
  by `unlock_problem`, which accepts the real input; qpdf failing on R6 and a plaintext
  `/Count` each stop the job.
- **A run where nothing was checked fails:** with no `unlock` probe in the plan,
  `probe_unlock` is missing from the report, and `gate.py` fails a missing `min` metric
  (`got is None`). The reference job can't write a plan with fewer than 25 inputs: it stops
  first. The selftest's good fake requires the metric (`m.get(k, 0) >= 0.9`).
- **A parser of another tool's output:** `check_unlock` parses jpdf-cli's stdout as the
  contract's JSON only. The reference side reads qpdf's exit codes (0 and 3 succeed for
  `--encrypt`, as in every other `qpdf --encrypt` call in `reference.py`), its `R = <n>` line
  and its `--show-npages` count, compared as exact text.
- **Arithmetic:** none on input-derived values (a count compared for equality).
- **Limits:** the probe runs under `TIMEOUT_INFO_S` (20 s, CONTRACT.md's `info` limit) and the
  2 GiB address-space limit of every untrusted run; 75 more `info` runs per run, on files of
  a few KB. The reference side adds 25 qpdf encryptions and 100 qpdf checks, about 1 s on the
  Mac mini.
- **What the tests can't see:** the full CI pipeline (the reference job, the artifact hand-off
  and the cache) wasn't run; `selftest.py --e2e`, which runs the same three scripts in sequence,
  was.

## Test plan

From the repo root of a checkout with the diff applied (Python 3.11+ for `tomllib`; qpdf for
the reference cases):

```sh
python3.12 ops/proposals/m1-decrypt-probe/test-unlock.py   # defaults: the four live files
python3 ops/judge/selftest.py --e2e --corpus corpus/smoke  # in CI's reference job (qpdf, mutool, Pillow, pyHanko)
```

`test-unlock.py` takes the four files under test as arguments (`verdict.py`,
`run_untrusted.py`, `reference.py`, `gates.toml`, in that order), so it can run against a
patched copy, and checks:

- **gates** (6): M1 requires `smoke_probe_unlock = 0.95` and no longer `smoke_probe_decrypt`;
  M2 requires `smoke_probe_decrypt = 0.95`; the other M1 and M2 criteria are unchanged; only M1
  names the new metric.
- **verdict** (31): the grading cases of the self-check above through `check_probe`, an
  input whose sha256 differs from `unlock.json` stopping the verdict (exit 75) for an open and
  a refuse probe and one that matches being graded, plus
  "another kind still fails on a non-ok status first" and `probe_metrics` reporting
  `probe_unlock`.
- **run_untrusted** (5): the exact command (`info FILE --password PW`), the `info` time limit,
  stdout recorded only for an ok run, and the probe limit kept for other kinds.
- **reference** (178, needs qpdf; skipped with a `SKIP` line without it): 25 inputs and 75
  probes, five inputs per revision, three probes per input with the right passwords and
  expectations, exact input names (`unl-<rev>-<i>.pdf`) and ids (`unlock-<rev>-<role>-<i>`),
  no count in the plan, each input's sha256 in `unlock.json`, `unlock.json` in the reference directory
  only with an integer from 2 to 64 per input, counts that vary and change on a second run;
  per input, no plaintext `/Count`, the right revision, and qpdf opening it with the user and
  owner passwords at the count in `unlock.json` and refusing the wrong one; the 30 plaintext
  guessers; `unlock_problem`'s accept and refuse cases; and the job stopping (exit 75) when
  qpdf fails on R6 or `/Count` shows.

Checked in this PR's session (macOS, Python 3.14, qpdf 12.4.2) on copies of main's six files
at 25e3099, and in an `ubuntu:24.04` container (Python 3.12, qpdf 11.9.0, mupdf-tools,
poppler-utils, Pillow 13.0.0, numpy 2.5.5 and pyHanko 0.38.1, CI's versions):

- `test-unlock.py`: 220/220 pass on the patched copies, on both machines; 35/57 on main's (22
  fail: the gates, the open and refuse grading, the command and time limit, and the plan; the
  rest of the reference cases need an R5 and an R6 input and report one failure for that), so
  the script doesn't pass vacuously. Hand mutants of the patched copies, 23, each caught: no
  `--object-streams=generate`; no padding (p = 0) and little padding (p up to 3); a fixed page
  count; no R6; inputs used though a check failed; no revision check; no wrong-password check;
  the count in the plan; `unlock.json` also written to the probe directory; a seeded
  generator; no padding objects in the fixture; a plan cut to 3 probes; the wrong-password
  probe accepting exit 3; no type check on the count; `<` instead of `!=`; a constant
  expected count; the probe time limit for `unlock`; no stdout recorded; the gate at 0.9; no sha256 check in
  the verdict; an empty sha256 in `unlock.json`; the count in the probe ids.
- `selftest.py --e2e` in the container on CI's sample (the smoke manifest's first 60 lines):
  the plan holds 75 `unlock` probes; good fake `probe_unlock` 1.0, leaky 0.6667, and every
  leaky failure is a wrong-password probe. The run reports two failures, "good fake: no
  crashes" and "good fake: verdict passes", on main's copies and the patched ones alike: two
  page-1 renders time out in the container (files a46eb17 and d6e67741), which CI's runner
  doesn't hit (the selftest is green on main).

## Apply (option A)

1. In one signed commit: `git apply ops/proposals/m1-decrypt-probe/unlock.diff`, then run the
   test plan. If any of the six files changed on main after 25e3099, check the hunks still
   apply and rerun the test plan (`git log --oneline 25e3099..origin/main -- ops/judge/`).
2. In the same commit (ADR 0014, P5): move `test-unlock.py` to
   `ops/protected-tests/m1-decrypt-probe/test-unlock.py` (mode 100755, as committed here) and
   add to `ops/protected-tests/manifest.toml`:

   ```toml
   [[entry]]
   name = "m1-decrypt-probe"
   script = "m1-decrypt-probe/test-unlock.py"
   targets = ["ops/judge/verdict.py", "ops/judge/run_untrusted.py", "ops/judge/reference.py", "ops/judge/gates.toml"]
   platforms = ["linux", "macos"]
   tools = ["python=python3.14|python3.13|python3.12|python3.11"]
   ```

   qpdf is not listed as a tool: CI's project jobs don't install it, and a missing tool fails
   the entry. Without qpdf the script skips its reference cases with a `SKIP` line; the
   selftest's e2e run in CI's reference job builds the plan with qpdf, and the Mac mini has it.
   The script reruns itself under `JPDF_TOOL_PYTHON`, as `test-arith-lint.py` does, since the
   runner starts it with `env python3` (3.9 on macOS). The script finds the repo from its own
   path (`parents[3]`: `<root>/ops/<proposals or protected-tests>/<topic>/test-unlock.py`), the
   same from either directory; a `--copy` path with no `lib/` beside it imports the first
   `lib/common.py` already on the path (an earlier target's, else the repo's `ops/judge/lib`).
3. In the same commit, bump the entry count in `the_committed_manifest_passes_its_checks`
   (`xtask/src/protected_tests/tests.rs`, `3 + <n>` and its doc comment) by one, and the
   "entries on main" paragraph of `specs/tooling/protected-tests.md`; other proposals waiting
   to be applied bump the same count, so add one to whatever main has then.
4. Close #566 with the commit.

For B or C: apply that section's `gates.toml` change in a signed commit (B: and the PLAN.md
row change, which needs no signature); `test-unlock.py` doesn't apply.

## Risk if not applied

The M1 gate can't pass until the renderer can draw page 1 of 21 encrypted smoke files within
the match tolerance, which is most of M2. M1 then can't close, though its issues are done: the
Planner's close stages (ops/TICK.md §9 step 4) wait on `gates.M1.pass`, the current milestone
stays M1, and rule i never picks an M2 issue, since it picks from the current milestone only.
