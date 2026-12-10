# Proposal: probe ids stay put when the smoke corpus changes

Status: **proposed** for #753 (`ops-tier:1`; deferred from PR #752 R1.8), 2026-12-10.
Against main d9dd71a7 (`ops/judge/reference.py`, `verdict.py` and `selftest.py` last changed by
the unlock-answers apply, 660630a5). It touches protected files (CONSTITUTION 12):
`ops/judge/reference.py`, `ops/judge/verdict.py` and `ops/judge/selftest.py`. It also adds one
protected-test entry, whose script fails against main's files, so it goes in the same owner
commit.

Files:
- [`probe-ids/judge.diff`](probe-ids/judge.diff): the three protected files (`git apply` from
  the repository root; 121 lines added, 49 removed).
- [`probe-ids/test-probe-ids.py`](probe-ids/test-probe-ids.py): the new protected test, for
  `ops/protected-tests/probe-ids/test-probe-ids.py`.

## Problem

`reference.py` picks the corpus files of each probe kind by position. `take(kind, start)` steps
through the blob-sorted eligible list 7 at a time from `start`, and decrypt gives the `i`-th
pick the variant `i % 3`. A probe id names its file (`annotate-<blob>`,
`decrypt-r4-<blob>`, ...), so when the smoke manifest gains or loses a file that sorts before
others, every later position names another file: most ids of the plan change. `verdict.py`
`ratchet` reads every passing id of the baseline that this run lacks as
`probe regressed: <id>`, so an owner change to the smoke corpus fails the next judge run on
every PR, with regressions no code caused. `take()` also returns the same file twice when the
eligible count is a multiple of 7 (49 files: 7 distinct annotate files for 40 probes).

Measured on the first 60 files of `smoke.tsv` (50 eligible), adding the 3 files of the manifest
that sort first: main's `reference.py` keeps 35 of 186 corpus probe ids (151 change: every
annotate, rewrite, encrypt, decrypt, sign and verify id). The patched one keeps 182 (4 change: 2
annotate, 1 rewrite, 1 decrypt). Fill and redact already walked the list in blob order, so
main changes few of theirs.

The issue also names the `unlock` probe. That part is already gone: since the
m1-decrypt-probe and unlock-answers applies, the unlock inputs are fixtures made in the
reference job, not corpus files, and their ids (`unlock-r4-user-7`) depend only on
`PROBE_COUNTS["unlock"]`. This proposal doesn't change them.

## Proposed change

1. **`reference.py`: each kind picks its files in an order of its own.** `ranked(el, kind)`
   sorts the eligible blobs by `sha256(kind + "\n" + blob)`. A file's place depends on its blob
   and the kind only, never on the other files, so a corpus change moves only the files it adds
   or removes: one added file displaces at most one id per kind (it ranks among the first `n`
   or not), and removing a file no kind picked changes nothing. `first(el, kind, n, make)` takes
   the first `n` files in that order for which `make` returns probes, passing over a file it
   returns none for. All kinds use it:
   - annotate, rewrite, encrypt, sign: as before, one probe per file;
   - decrypt: each variant (`r2`, `r4`, `r6`) ranks on its own key (`decrypt-r2`, ...) and takes
     `PROBE_COUNTS["decrypt"] // 3` = 7 files, so the three shares stay equal and a variant's
     picks don't move when another's do. A file qpdf can't encrypt is passed over (main dropped
     the probe, leaving the variant short);
   - fill, redact: a file with no text field or no word to redact is passed over, as before,
     but in their own orders (redact's `el[5:] + el[:5]` rotation shifted with every file added
     before position 5);
   - verify: two probes per file, `PROBE_COUNTS["verify"] // 2` = 10 files; a file pyHanko
     can't sign is passed over (main dropped the pair: on the sample plus the 3 files above,
     main's plan has 18 verify probes and the patched one 20).

   Id forms are unchanged. Kinds may now share a file (an annotate and a rewrite probe on one
   blob), which main's offsets mostly avoided; each probe still grades its own output.
2. **`verdict.py`: an id not in this run's plan is not judged.** `ratchet` reports
   `probe regressed` only for a passing baseline id that is in the plan and failed. Every plan
   id is graded (`grade_probes`; no result is a failure), so an id is missing only when the
   reference job's plan left it out: a corpus change, or an input that job couldn't make. A new
   note lists them: `N passing baseline probe(s) not in this run's plan, not judged (#753):`
   with the first 20 ids. `merge_best` is unchanged, so the baseline keeps them (best-ever union)
   and an id that comes back is judged again.
3. **`verdict.py`: no plan, no smoke verdict.** With item 2, a missing plan would judge no
   probe at all; today it reads as every probe regressed. So the smoke verdict stops with
   `JUDGE-INFRA-FAILURE`, exit 75, when `--probes` is not given, or `probe-plan.json` is missing,
   not JSON, not an object, has no `probes` list, an empty one, or a member that is not an
   object. A real plan is never empty: the unlock probes alone are 75. ci.yml always passes
   `--probes judge-ref/probes`, the reference job's upload downloaded by id.
4. **`selftest.py`:** `unit()` checks that a passing baseline id absent from the plan is not
   judged, that one present and failing regresses, and that `not_judged` lists passing ids only.
   `e2e()` (the reference job, every full run) checks on the real 60-file sample that a verdict
   against the good run's baseline plus an id the plan lacks passes with the note naming it, and
   that a missing plan, an empty one and one whose `probes` is not a list each exit 75.
5. **New protected test** `probe-ids` (`test-probe-ids.py VERDICT REFERENCE`, Linux and
   macOS, Python only): it stubs every tool `build_probes` calls and checks counts, determinism,
   order independence, churn under additions and removals, the multiple-of-7 case, the
   pass-over of each failing `make`, `ranked`'s subset order, and the verdict's ratchet, note
   and every stop of item 3 through `main()`. It runs in `cargo xtask ci linux` on every PR.

## Cases of the changed checks (P24 clauses 2 and 3)

| Case | Result | Test (CI-run) |
|---|---|---|
| passing baseline id, in the plan, passes | no regression | selftest `ratchet: identical is clean`; probe-ids `a readable plan with no baseline passes` |
| passing baseline id, in the plan, fails or has no result | `probe regressed` | selftest `ratchet: a probe id in the plan that fails regresses`; probe-ids `... so a passing baseline id with no result regresses`, `a passing baseline id in the plan that fails: the verdict fails` |
| passing baseline id, not in the plan | not judged, noted | selftest `a probe id not in this plan is not judged`, e2e `noted, not regressed`; probe-ids `... and its note names the id` |
| failing baseline id, in the plan or not | nothing (as today) | probe-ids `not_judged lists the passing baseline ids the plan lacks, only those` |
| no `--probes`, no plan file, bad JSON, not an object, no `probes` key, `probes` not a list, empty, a non-object member | exit 75 | probe-ids, one case each; selftest e2e: missing, empty, not a list |
| a decrypt, redact or verify input the reference job can't make | next file in the kind's order | probe-ids `... is passed over ...` (three cases) |

The new deciding input of item 2 (which ids the plan holds) is the plan the reference job wrote,
handed to the verdict job by artifact id; PR code doesn't write it (P24 clause 1). The skip of
item 2 applies only to ids that plan doesn't hold, and every id it holds is graded as before, so
it passes nothing the full check fails for a corpus it judges.

## Self-check

- **What can now pass that failed before:** only a passing baseline probe whose id this run's
  plan lacks. Before, that read as a regression. A real regression of such a probe is hidden
  only if the reference job also fails to make that probe's input on the same run (passed over
  for the next file); the next run judges it again.
- **Fails closed:** a missing or broken plan stops the verdict (item 3) instead of judging no
  probe.
- **Exam tier:** unchanged; it reads no plan.
- **Cost:** a pass-over runs the tool on one more file; with every file failing (pyHanko
  missing), verify tries each eligible file once, as fill already does.
- **No answer drawn per run is written** (unlock-answers): the plan holds what it held.

## Risk if not applied

The next owner change to `ops/judge/corpus/smoke.tsv` that adds or removes a file sorting
before others fails the judge on main and on every PR with a `probe regressed` line for each
passing corpus probe whose position moved (151 of 186 ids moved in the measurement above), for
no code change, and on every run after it: `merge_best` keeps the old ids in the baseline, and
no later plan holds them again. The `smoke_probe_*` gate
ratios (M2's `smoke_probe_decrypt`) also jump with which files a kind happens to land on.

## Apply

1. `git apply ops/proposals/probe-ids/judge.diff` from the repository root.
2. `git mv ops/proposals/probe-ids/test-probe-ids.py ops/protected-tests/probe-ids/test-probe-ids.py`
   (mode 100755, as committed).
3. Add to `ops/protected-tests/manifest.toml`:
   ```toml
   [[entry]]
   name = "probe-ids"
   script = "probe-ids/test-probe-ids.py"
   targets = ["ops/judge/verdict.py", "ops/judge/reference.py"]
   platforms = ["linux", "macos"]
   tools = ["python=python3.14|python3.13|python3.12|python3.11"]
   ```
4. Add 1 to the entry count in `the_committed_manifest_passes_its_checks`
   (`xtask/src/protected_tests/tests.rs`, `3 + 18` on main d9dd71a7; another proposal applied
   first may have raised it) and to "The entries on main are eighteen" in
   `specs/tooling/protected-tests.md`, with a paragraph like the `guard-read-case` one:
   `probe-ids` (`probe-ids/test-probe-ids.py`, on `ops/judge/verdict.py` and
   `ops/judge/reference.py`) is the test written with its proposal, `ops/proposals/probe-ids.md`,
   applied for #753; it was not moved from an applied one.
5. Set this file's Status to applied, and leave only `probe-ids.md` and `probe-ids/judge.diff`
   (P5).

On the first main run after the apply most corpus probe ids change once (the new order), and the
note lists the old passing ids as not judged; no regression is reported. Until that run passes
and writes the baseline, no new-order id is in it, so a PR judged in that window has no corpus
probe ratcheted (the `smoke_probe_*` gate ratios still apply): apply when no PR is in flight,
and let the main run finish before merging others.

## Tests run (session of 2026-12-10, macOS, qpdf 12.4.2, Python 3.14 venv with pillow, numpy and pyhanko)

- `test-probe-ids.py` against the patched copies: **62/62 passed**; against main's files 19/54
  (the failures are the changed behaviour: no `ranked`/`not_judged`, the churn, the repeats, no
  stop on a bad plan, no pass-over).
- Hand mutants of the patched copies, each failing at least one case: the old ratchet line;
  a ratchet that never regresses; the plan check reduced to `isinstance(plan, list)` or to
  `plan is None`; `not_judged` without the `v and`; `ranked` as `sorted(el)`; `ranked`
  without the kind in the key; `first` counting a file `make` refused; decrypt taking 21 per
  variant; verify taking 20 files.
- `selftest.py --e2e` from the patched copy on the 60-file smoke sample: **PASS, 0 failures**
  (unit and e2e, the new checks included).
- `cargo xtask protected-tests --copy ops/judge/verdict.py=<copy> --copy
  ops/judge/reference.py=<copy>`: every macOS entry ok (`m1-decrypt-probe` 235/235). The new
  entry isn't in the manifest until step 3, so it was run by hand as above.
- The diff reproduces the patched copies exactly when applied to copies of main's files (an
  exact-context hunk applier in the session scratch directory; the guard refuses `git apply`
  of a protected diff to agents).
