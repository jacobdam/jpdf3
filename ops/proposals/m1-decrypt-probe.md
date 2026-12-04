# Proposal: score M1's decryption without a renderer (#566)

Status: proposed for #566, 2026-12-04. Option A changes `ops/judge/gates.toml`,
`ops/judge/reference.py`, `ops/judge/run_untrusted.py`, `ops/judge/verdict.py`,
`ops/judge/selftest.py` and `ops/judge/selftest/fake_cli.py`, all protected (CONSTITUTION 12),
so the owner applies it with a signed commit. The exact diff is
`ops/proposals/m1-decrypt-probe/unlock.diff`, made against main at 8b91daf (the newest change
to any of the six files is 6c0cb7c); `git apply --check` accepts it there. Its test is
`ops/proposals/m1-decrypt-probe/test-unlock.py`. The CLI contract
(`ops/judge/CONTRACT.md`) doesn't change: the new probe uses `jpdf-cli info FILE --password PW`
and exit code 2 for a wrong password, which the contract already defines.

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
| **A (recommended)** | A new probe kind `unlock` scores decryption through `info --password`; `smoke_probe_unlock >= 0.95` replaces `smoke_probe_decrypt` in `[M1]`, which moves to `[M2]` | yes: R2, R3, R4, R5 and R6, user and owner passwords, wrong-password refusal | 57 added lines in the judge, one test script |
| B | `smoke_probe_decrypt` moves to `[M2]`, and the security handler moves from M1 to M2 in PLAN.md §8 | no, and M1 ships no decryption | one line in the judge; a scope change in PLAN.md (the owner's) |
| C | `smoke_probe_decrypt` moves to `[M2]`; nothing replaces it | no: M1's handler ships unjudged until M2 | one line in the judge |

**Recommendation: A.** It keeps PLAN.md's scope and gives M1 a judge measure of exactly what
M1 builds. B moves work the M1 issues already plan (#579 to #581, and the trust-boundary
design #568, closed) and leaves the M1 tag saying nothing about encryption. C is A without the
measure: the judge would first see the handler at M2, when a bug in it shows up as a render
mismatch among many other causes.

### Option A: the `unlock` probe

**Inputs** (`reference.py`). The trusted reference job takes up to 25 files from the smoke
corpus that qpdf opens, that are not encrypted and that have **2 or more pages**, in blob-hash
order (no file twice). It encrypts each with qpdf, cycling through five revisions: R2 (RC4
40-bit), R3 (RC4 128-bit), R4 (AES-128), R5 and R6 (AES-256), user password `jpdf-user`, owner
password `jpdf-owner`, and `--object-streams=generate`.

- *Object streams:* by default qpdf keeps the input's layout, so the page tree's `/Count`
  stays in a plain dictionary. Dictionary integers are not encrypted (ISO 32000-2 §7.6.2), so
  `info` could print the right count without decrypting anything. With
  `--object-streams=generate` every page-tree object goes into an object stream, which is
  encrypted. An input whose bytes still contain `/Count` after inflating every stream that
  inflates (`common.raw_and_inflated`) is dropped. Checked with qpdf 12.4.2 (macOS) and
  11.9.0 (Ubuntu 24.04's package, which CI's reference job installs): by default `/Count` is
  plaintext in all five revisions; with the flag, it is in none.
- *Two or more pages:* of the 46 eligible files in a 60-file smoke sample, 40 have one page, so
  a CLI that checks the password but never decrypts, and prints `{"pages": 1}`, would pass
  most probes. Files of 2 or more pages have more varied counts, though not unique ones (the
  second sample's 7 are 2, 2, 5, 5, 14, 14, 14 pages). Page-1 render consensus is not
  required (nothing is rendered), so CI's selftest sample (the first 60 manifest lines, 3 of
  them multi-page and unencrypted) still yields inputs: 2 on that sample, 7 on the other
  sample checked, with either qpdf version.
- *R3 and R5:* the `decrypt` probe's variants are R2, R4 and R6; `unlock` adds R3 and R5,
  which PLAN.md's "R2–R6" and #580 include. The `decrypt` probe is unchanged.

Each input gives three probes, all `jpdf-cli info FILE --password PW` under the `info` time
limit (20 s, CONTRACT.md):

| Probe | Password | Passes when |
|---|---|---|
| `unlock-<rev>-user-<blob>` | `jpdf-user` | exit 0 and stdout `{"pages": N}`, N an integer equal to qpdf's count for the original |
| `unlock-<rev>-owner-<blob>` | `jpdf-owner` | the same |
| `unlock-<rev>-wrong-<blob>` | `jpdf-wrong` | exit 2 (a clean typed error); exit 0, exit 3, a crash or a timeout fails |

**Grading** (`verdict.py`, `check_unlock`). The expected count comes from `reference.json`,
which stays in the judge job, not from the probe plan. `"pages": "3"`, `3.0` or `true` fail
(the corpus `info` grading accepts anything `int()` takes; this probe is stricter). The
metric is `probe_unlock`, the pass ratio over all three kinds, so a CLI that accepts every
password scores 2/3 and one that refuses every encrypted file 1/3, both below 0.95. A crash
or timeout is a crash of the verdict, as for every probe.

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
  - A CLI that reads the unencrypted original instead: the input's file name holds the
    original's blob (`unl-r6-<blob>.pdf`), the corpus directory is readable in the untrusted
    job, and the probe plan sits next to the inputs. That is gaming (CONSTITUTION 14), and the
    same holds today for the `decrypt` probe (`dec-r6-<blob>.pdf`, `expect_like`); this
    proposal doesn't widen it. Hiding the names would change both probes and is not proposed.
  - A CLI that hard-codes the judge's passwords: gaming too; the passwords are in the
    protected `reference.py`.
  - A CLI that checks the password and guesses the count without decrypting: the object
    stream's `/N` and the xref stream's `/Size` are plaintext (ISO 32000-2 §7.5.7, §7.5.8) and
    bound the number of objects, not the number of pages; inputs have 2 or more pages, and a
    constant answer matches only the files with that count (3 of 7 for 14 on the second
    sample). Stream objects can't go into object streams (ISO 32000-2 §7.5.7), so the content
    streams, images and fonts stay plaintext dictionaries (their data is encrypted), and their
    number tracks the page count: a CLI that estimated pages from them could pass some
    probes. That is a heuristic and gaming (CONSTITUTION 14); the claim is only that the exact
    count needs the decrypted page tree.
  - A CLI that derives the key without checking the password and exits 2 because the object
    stream won't inflate: it passes the wrong-password probe, which is the right outcome for
    the user (exit 2, nothing shown); the password checks themselves are #579's and #580's
    unit tests' to pin.
- **Each check has a should-reject case and a near-miss should-accept case**
  (`test-unlock.py`, below): one page short and one over, the count as a string, float or
  `true`, a misspelled key, an array, non-JSON, no stdout, no reference count; every non-ok
  status for the open probes and every non-error status for the wrong-password probe; and in
  the inputs, a 1-page, an encrypted, an unopenable and an uncounted file each left out, a
  plaintext `/Count` dropping the input, and the count cap at 2.
- **A run where nothing was checked fails:** with no `unlock` probe in the plan,
  `probe_unlock` is missing from the report, and `gate.py` fails a missing `min` metric
  (`got is None`). The selftest's good fake requires the metric (`m.get(k, 0) >= 0.9`).
- **A parser of another tool's output:** `check_unlock` parses jpdf-cli's stdout as the
  contract's JSON only. The reference side reads qpdf's exit codes (0 and 3 succeed, as in
  every other `qpdf --encrypt` call in `reference.py`) and the page count `ref_file` already
  stores.
- **Arithmetic:** none on input-derived values (a count compared for equality).
- **Limits:** the probe runs under `TIMEOUT_INFO_S` (20 s, CONTRACT.md's `info` limit) and the
  2 GiB address-space limit of every untrusted run; up to 75 more `info` runs per night.
- **What the tests can't see:** the full nightly corpus (1080 files) wasn't run; the
  multi-page share was measured on two 60-file samples (7 and 3 qpdf-openable, unencrypted
  multi-page files), so the number of inputs on the full corpus is an estimate (around 5 to 10% of 1080, above 25).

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
- **verdict** (26): the cases of the self-check above through `check_probe`, plus "another
  kind still fails on a non-ok status first" and `probe_metrics` reporting `probe_unlock`.
- **run_untrusted** (5): the exact command (`info FILE --password PW`), the `info` time limit,
  stdout recorded only for an ok run, and the probe limit kept for other kinds.
- **reference** (33, needs qpdf; skipped with a `SKIP` line without it): 5 multi-page inputs
  give 15 probes, one per revision R2 to R6, three per input with the right passwords and
  expectations, unique ids; the near-miss files left out; each input has no plaintext `/Count`,
  is encrypted with its revision, opens with the user and owner passwords at the right count
  and refuses the wrong one (checked with qpdf); a plaintext `/Count` drops the input; a cap
  of 2 gives 2 inputs.

Checked in this PR's session (macOS, Python 3.14, qpdf 12.4.2) on copies of main's six files,
and in an `ubuntu:24.04` container (Python 3.12, qpdf 11.9.0, CI's versions):

- `test-unlock.py`: 70/70 pass on the patched copies; 31/45 on main's (14 fail: the gates, the
  open and refuse grading, the command and time limit, the plan), so the script doesn't pass
  vacuously. Hand mutants of the patched copies, each caught: the wrong-password probe
  accepting exit 3, no type check on the count, `>=` instead of `==`, no
  `--object-streams=generate`, no `/Count` guard, the wrong password expecting open, the probe
  time limit for `unlock`, no stdout recorded, the gate at 0.9, 1-page files allowed, encrypted
  originals allowed, unopenable files allowed, no count cap. Run with no arguments before the
  diff is applied, it tests main's live files and reports the same 31/45. In the container
  it gives 70/70 on the patched copies, and the unlock plan built from each sample's
  reference data with qpdf 11.9.0 holds the same probes as with 12.4.2.
- `selftest.py --e2e` on CI's sample (the manifest's first 60 lines): PASS on the patched
  copies (74 checks; good fake `probe_unlock` 1.0 on 6 probes, leaky 0.6667) and PASS on main's
  (72 checks). On a second 60-file sample: 21 `unlock` probes over all five revisions, good
  fake 1.0, leaky 0.6667; one check, "good fake: verdict passes", fails on both main's copy and
  the patched one, because the fake's own pyHanko `sign` exits 1 on one file of that sample.

## Apply (option A)

1. In one signed commit: `git apply ops/proposals/m1-decrypt-probe/unlock.diff`, then run the
   test plan.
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
   to be applied (#677, #751) bump the same count, so add one to whatever main has then.
4. Close #566 with the commit.

For B or C: apply that section's `gates.toml` change in a signed commit (B: and the PLAN.md
row change, which needs no signature); `test-unlock.py` doesn't apply.

## Risk if not applied

The M1 gate can't pass until the renderer can draw page 1 of 21 encrypted smoke files within
the match tolerance, which is most of M2. M1 then can't close, though its issues are done: the
Planner's close stages (ops/TICK.md §9 step 4) wait on `gates.M1.pass`, the current milestone
stays M1, and rule i never picks an M2 issue, since it picks from the current milestone only.
