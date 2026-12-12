# Proposal: CI's project jobs install qpdf, so the m1-decrypt-probe test runs its reference cases

Status: **applied** by the owner for #1335, 2026-12-12, in one signed commit: `qpdf.diff` as is
(the ci.yml hunks at new offsets after #1439). Proposed for #754 (`ops-tier:1`; deferred from PR #752 R1.2), 2026-12-10, against main
d9dd71a7. It touches one protected file (CONSTITUTION 12), `.github/workflows/ci.yml`, and two
unprotected ones that must change in the same commit: `ops/protected-tests/manifest.toml` and
`ops/protected-tests/m1-decrypt-probe/test-unlock.py`. The manifest change alone would turn CI
red (a missing tool fails its entry, P5), so all three go in one owner commit.

File: [`qpdf-project-jobs/qpdf.diff`](qpdf-project-jobs/qpdf.diff) (`git apply` from the
repository root; 19 lines added, 6 removed in three files).

## Problem

The `m1-decrypt-probe` protected test (`ops/protected-tests/m1-decrypt-probe/test-unlock.py`)
covers `ops/judge/reference.py`, `verdict.py`, `run_untrusted.py` and `gates.toml`. Its
reference cases (what `build_probes` makes for the unlock probe: 25 inputs, R2 to R6, an
encrypted page tree, qpdf reading the drawn count with the user and owner passwords and
refusing the wrong one) and its verdict cases with a real qpdf need qpdf on PATH. Without it they
print a SKIP line and count as neither passed nor failed, and the manifest entry leaves qpdf out
of `tools` because CI's project jobs don't install it.

Evidence, main run 48645410881 (d9dd71a7, 2026-12-10), the `project-linux` and `project-macos`
logs both print:

```
  SKIP verdict cases with a real qpdf: qpdf is not on PATH
  SKIP reference cases: qpdf is not on PATH
test-unlock: 47/47 passed
```

With qpdf (12.4.2, the Mac mini) the same script runs 235 cases. So 188 of them run only when a
session runs `cargo xtask protected-tests` on the Mac mini by hand. A `reference.py` change can
pass CI while breaking the unlock probe that M1's `smoke_probe_unlock` gate scores. The judge
self-test `--e2e` in the `reference` job (which installs qpdf) catches a plan that fails to build,
but not the properties the test pins (no plaintext `/Count`, the plaintext guesses, the per-role
expectations). Checked: a copy of `reference.py` without `--object-streams=generate` passes the
script with no qpdf on PATH (47/47) and fails it with qpdf (`FAIL build_probes runs (it exited
75)`, and the cases after it).

## Proposed change

1. **`ci.yml` `project-linux`:** a step `Install qpdf` after `*pin-config`: `sudo apt-get update
   -q` and `sudo apt-get install -y -q qpdf` (the `reference` job's `*tools` installs the same
   package; its whole step took 11 s in run 48645410881).
2. **`ci.yml` `project-macos`:** the same step with `brew install qpdf`
   (`HOMEBREW_NO_AUTO_UPDATE=1`, `HOMEBREW_NO_INSTALL_CLEANUP=1`). The entry runs on both
   platforms, and it must: the platform table gives `ops/judge/` targets `linux, macos`, and an
   entry lists every platform its targets' rows name (specs/tooling/protected-tests.md). So a
   Linux-only entry for the qpdf cases isn't allowed, and macOS needs qpdf too.
3. **`manifest.toml`:** the `m1-decrypt-probe` entry's `tools` gains `"qpdf"`. The runner then
   resolves qpdf before running the script and fails the entry, naming it, when it is missing;
   the SKIP path can't be reached under the runner.
4. **`test-unlock.py`:** the docstring and the reference-case comment say so: the SKIP lines are
   for a hand run without qpdf only. No case changes.

Not proposed: pinning the qpdf version. The `reference` job installs it unpinned from the same
Ubuntu archive, so both jobs get the same version on `ubuntu-24.04` (11.9.0-1.1ubuntu0.1 in run
48645410881). Homebrew gives a newer one: 12.4.2 on the Mac mini, and `macos-15` gets Homebrew's
current bottle.

**Not checked against qpdf 11.9.0.** The 188 cases ran only with the Mac mini's qpdf 12.4.2.
Some depend on how qpdf behaves: the `R = <n>` line of `--show-encryption`, the exit code for a
refused password, and making the fixtures with `--object-streams=generate`. The `reference` job's
`selftest --e2e` passing on 11.9.0 shows the plan builds there, not that these cases pass. So
test plan step 5 is the first run of these cases on Linux: if one fails there, the difference
is the qpdf version, and the case (unprotected) is fixed before the commit merges.

## Security self-check

- **Trust boundary:** `project-linux` and `project-macos` run PR code already (they are
  untrusted jobs); installing a package from the runner's package manager before that code runs
  adds no input the judge trusts. No trusted job, artifact, token or permission changes.
- **What the grade reads:** unchanged. The verdict reads the project jobs' results as before; the
  only change is that one protected-test entry runs 188 more cases and fails if qpdf is missing.
- **Failure modes:** an apt or brew outage fails the job's install step, so the job fails and
  the run is red for an infra reason (rerun under ops/TICK.md rule b), as a `reference` job
  install failure is today.
- **Machines without qpdf:** `cargo xtask protected-tests` (and `cargo xtask ci macos`, which runs
  the macOS entries) now fail the entry there instead of skipping. The sessions run on the Mac
  mini, which has qpdf from Homebrew.

## Cost

`project-linux` took 3:46 and `project-macos` 7:22 in run 48645410881. Neither is on the
critical path (`reference` 7:05, then `untrusted` 2:38): `project-macos` finished 2:22 before
`untrusted`. The added install (about 11 s on Linux; a Homebrew bottle on macOS, estimated under
a minute, not measured) and the script's run with qpdf (4 s on the Mac mini, against under 1 s
skipped) fit in that slack. The estimate for `brew install` is the one number here not measured;
the first main run after applying shows it.

## Test plan (for the owner)

1. `git apply ops/proposals/qpdf-project-jobs/qpdf.diff` from the repository root, on main.
2. `actionlint .github/workflows/ci.yml`: clean (checked on the patched copy, against d9dd71a7).
3. `python3 ops/protected-tests/ci-records-fast-path/test-records-only.py ops/judge/records_only.py
   .github/workflows/ci.yml`: `212 checks, 0 failed` (checked on the patched copy).
4. `cargo xtask protected-tests` on the Mac mini: `m1-decrypt-probe` prints
   `test-unlock: 235/235 passed` and no SKIP line, and every entry is `ok`. Checked before
   applying: `cargo xtask protected-tests --copy .github/workflows/ci.yml=<patched copy> --test
   m1-decrypt-probe=<patched test-unlock.py>` on the Mac mini exits 0 with every entry `ok` and
   that line; no entry fails on purpose. The runner takes no copy of the manifest, so the
   `"qpdf"` tool line itself runs only once applied (with qpdf missing, the runner's
   `missing tool: qpdf` failure, specs/tooling/protected-tests.md step 4).
5. Commit signed, push, and check the PR's `project-linux` log: `test-unlock: 235/235 passed`, no
   SKIP. `project-macos` shows the same on the first main run after the merge.

## Risk if not applied

A `reference.py` regression in the unlock probe passes CI and is caught only by a hand run on
the Mac mini or, for a plan that no longer builds, by the `reference` job's self-test. The M1
gate `smoke_probe_unlock` could then score a probe that no longer checks decryption.
