# `cargo xtask protected-tests`: the tests of protected files, from one manifest

Area: tooling
ISO 32000-2 clauses: none (process tooling)
Journeys: none
Status: implemented

Decided in ADR 0014 (task 2, #424; principle P5 in ops/PRINCIPLES.md). The runner is a
multi-step tool (ADR 0013, P4): it runs every entry after an earlier one failed.

## Behavior
`cargo xtask protected-tests [--copy TARGET=PATH]... [--test ENTRY=PATH]...`, run from the repo
root. It reads `ops/protected-tests/manifest.toml` and `ops/judge/protected.txt`, checks the
manifest against the tree, and runs each entry listed for the host platform (macOS or Linux,
from the build target) with its targets' paths as the script's arguments.

**The manifest** is a strict TOML subset, parsed like `ops/areas.toml`
(specs/tooling/issue-lint.md): comments, `[[entry]]` tables, and `key = value` lines whose value
is one `"string"` or an array of strings (an array may span lines). A string holds no `\`, `"`
or control character, and a string in an array no `,`. Each entry has:

| Key | Value | Required |
|---|---|---|
| `name` | `[a-z][a-z0-9-]*`, at most 64 bytes, unique in the manifest | yes |
| `script` | path relative to `ops/protected-tests/` | yes |
| `targets` | protected paths relative to the repo root, at least one, none twice; passed to the script in this order | yes |
| `platforms` | `linux`, `macos`; at least one, none twice | yes |
| `tools` | each `KEY` or `KEY=NAME\|NAME…` (below); may be empty | yes |
| `helpers` | paths relative to `ops/protected-tests/` (files or directories), none twice | no |

A path is clean and relative: non-empty `/`-separated components, none `.` or `..`, no
leading or trailing `/`, no `\`, whitespace or control character. Any other key, a repeated
key, a key before the first `[[entry]]`, an unclosed array or a manifest with no entry is a
parse error.

**A tool** is a key and the program names tried in order: `jq` means key `jq`, name `jq` (so
the bare form must be a valid key too: `python3.14` or `g++` alone is rejected);
`python=python3.14|python3.13` means key `python`, names `python3.14` then `python3.13`. A key is
`[a-z][a-z0-9]*` (at most 64 bytes, unique in the entry); a name is `[A-Za-z0-9._+-]+` and
doesn't start with `.`, so it is looked up on `PATH`, never as a path. The runner exports the
first name found, as an absolute path, in `JPDF_TOOL_<KEY>` (the key upper-cased). A script
that needs a particular interpreter (Python with `tomllib`) reads that variable; run by hand,
the moved scripts fall back to the plain name (`python3`).

**Steps**, in this order (the step log of `xtask/src/steps.rs`; `drive` in
`xtask/src/protected_tests.rs` fixes the order):
1. `manifest`: reads `ops/judge/protected.txt` (its non-comment, non-empty lines are the
   patterns) and parses the manifest. A failure stops the run: nothing else can be checked.
2. `arguments`: each `--copy TARGET=PATH` names a target that some entry lists, and each
   `--test ENTRY=PATH` names an entry; each `PATH` (relative to the repo root, or absolute) is
   a file. A failure stops the run, so no entry runs against the file it was meant not to test.
3. `files`: every file under `ops/protected-tests/` is `manifest.toml`, an entry's `script`, a
   `helpers` path or inside a helper directory. A symlink is listed as a file and not followed.
4. One step per entry, named after it, in manifest order; each runs whatever the earlier ones
   did. It checks, in order: the script is a regular file (not a symlink) under
   `ops/protected-tests/`; each helper exists; each target is a regular file, matches a
   pattern of `ops/judge/protected.txt` (a pattern ending in `/` matches every path under it,
   any other only itself) and matches a row of the platform table; `platforms` lists every
   platform the targets' rows name. These checks run on every host, for every entry. Then,
   when the entry lists the host platform, it resolves every tool (all of them; a missing one
   fails the entry, naming each, and the script doesn't run) and runs the script (the
   `--test` path when one names this entry) from the repo root with the targets as arguments,
   each replaced by its `--copy` path when one names it, and the `JPDF_TOOL_*` variables added
   to the environment. Exit 0 passes; anything else fails the entry (`exit N`, or killed by a
   signal). An entry not listed for the host passes its checks and prints `not run`.

**The platform table** (`PLATFORM_TABLE`, ADR 0014 invariant 3):

| Target prefix | Platforms | Why |
|---|---|---|
| `ops/driver/` | macos | the driver runs on the Mac mini (AUTOMATION.md) |
| `.github/workflows/` | linux | the workflows' jobs run on `ubuntu-*` |
| `ops/judge/` | linux, macos | the judge's scripts run in `ci.yml`'s jobs on `ubuntu-*`, and `cargo xtask admit` imports `policy.py` on the session machines (specs/tooling/admit.md) |
| `.claude/hooks/` | macos | the guard hook runs in the sessions on the Mac mini |

No row's prefix starts another's (a test checks), so at most one row matches a target. A
target that no row matches (another protected path, such as `deny.toml` or
`.claude/settings.json`) fails its entry: a test of such a file needs a row first. The
`ops/judge/` and `.claude/hooks/` rows came with #674, for the tests of the applied proposals
`dep-scan-every-file` (#649, `ops/judge/policy.py`) and `rust-lexer-strip` (#646, `policy.py` and
`.claude/hooks/guard.py`). Their scripts, still in `ops/proposals/<topic>/` until the owner's
move, take the targets as plain arguments (`test-strip.py` tells `policy.py` from `guard.py` by
the file name, so a `--copy` path must keep that name: any other name exits 2) and rerun
themselves once under `JPDF_TOOL_PYTHON` when it is set, since the runner starts a
`#!/usr/bin/env python3` script directly and macOS's `python3` is 3.9. The `policy.py` entries
list both platforms, so on macOS they fail without that rerun (no `tomllib`, and
`test-dep-scan.py`'s annotations need 3.10).

**Output and exit code:** each entry prints `xtask: protected-tests: <name>: ok`, `… not run
(not listed for <platform>)` or, on failure, `xtask: protected-tests: <name>: <why>`; a script's
own output goes to the same stdout and stderr. The exit code is `steps::exit_code` of the log:
1 when any step failed, else 0. A bad command line (an unknown argument, a flag without
`KEY=PATH`, the same key twice under one flag) exits 2 with the usage line. A host that is
neither macOS nor Linux exits 1.

**The runner writes nothing.** It reads the two files and the directory listing and starts
the scripts; it never opens a target for writing, moves or replaces it (CONSTITUTION 12, ADR
0014 invariant 2). What a script writes is the script's: the moved tests work in temp
directories or `target/scratch/`.

**The entries on main** are twenty-one: the eight tests of ADR 0014's table, moved with `git mv` from the
applied proposals' directories (the manifest lists their targets, platforms and tools). Changes to the scripts in the move: the defaults of the scripts that had one
(`driver-keep-open-worktrees`, `driver-portable-df`, `hold-automerge`, `owner-comment-tracking`)
are the live targets instead of the proposals' copies; `test-codex.sh` and `test-policy.sh` take
Python from `JPDF_TOOL_PYTHON` instead of `/opt/homebrew/bin/python3.14`; the usage comments
name the new paths; two scripts got the executable bit the runner needs. No case or assertion
changed.

Three more entries hold the tests of two proposals applied after the move (#677), moved with
`git mv` from their proposals' directories: `dep-scan-every-file`
(`dep-scan-every-file/test-dep-scan.py`, on `ops/judge/policy.py`), and `rust-lexer-strip-policy`
and `rust-lexer-strip-guard` (`rust-lexer-strip/test-strip.py`, on `ops/judge/policy.py` and
`.claude/hooks/guard.py`).

`guard-reactions` (`guard-reactions/test-reactions.py`, on `.claude/hooks/guard.py`) is the test
written with its proposal, `ops/proposals/guard-reactions.md`, applied for #708; it was not moved
from an applied one.

`ci-records-fast-path` (`ci-records-fast-path/test-records-only.py`, on
`ops/judge/records_only.py` and `.github/workflows/ci.yml`) is the test written with its proposal,
`ops/proposals/ci-records-fast-path.md`, applied for #714; it was not moved from an applied one.

`require-arithmetic-lint` (`require-arithmetic-lint/test-arith-lint.py`, on `ops/judge/policy.py`)
is the test written with its proposal, `ops/proposals/require-arithmetic-lint.md`, applied for
#751; it was not moved from an applied one.

`tooling-deps` (`tooling-deps/test-tooling-deps.py`, on `ops/judge/policy.py`) is the test
written with its proposal, `ops/proposals/tooling-deps.md`, applied for #944; it was not moved
from an applied one.

`codex-fetch-sources` (`codex-fetch-sources/test.sh`, on `ops/driver/codex-review.sh`) is the test
written with its proposal, `ops/proposals/launcher-hardening-4.md`, applied for #193 (#1010); it
was not moved from an applied one.

`m1-decrypt-probe` (`m1-decrypt-probe/test-unlock.py`, on `ops/judge/verdict.py`,
`ops/judge/run_untrusted.py`, `ops/judge/reference.py` and `ops/judge/gates.toml`) is the test
written with its proposal, `ops/proposals/m1-decrypt-probe.md`, applied (option A) for #566
(#759); it was not moved from an applied one.

`guard-read-case` (`guard-read-case/test-read-case.py`, on `.claude/hooks/guard.py`) is the test
written with its proposal, `ops/proposals/guard-read-case.md`, applied for #1100 (#1256); it was
not moved from an applied one.

`ci-test-shards` (`ci-test-shards/test-shards.py`, on `.github/workflows/ci.yml`) is the test
written with its proposal, `ops/proposals/ci-test-shards.md`, applied after #1390; it was not
moved from an applied one.

`driver-idle-backoff` (`driver-idle-backoff/test.sh`, on `ops/driver/driver.sh`) is the test
written with its proposal, `ops/proposals/driver-idle-backoff.md`, applied for #539 (#1307); it
was not moved from an applied one.

`test-drop-scope` (`test-drop-scope/test-test-drop.py`, on `ops/judge/test_drop.py`,
`ops/judge/verdict.py` and `.github/workflows/ci.yml`) is the test written with its proposal,
`ops/proposals/test-drop-scope.md`, applied for #1362 (#1493); it was not moved from an applied
one.

**Using it for a proposal** (ADR 0014, Proposals from now on; task 5 writes the life cycle into
`ops/proposals/README.md`): `--copy ops/driver/driver.sh=ops/proposals/<topic>/driver.sh` runs
every entry that tests `driver.sh` against the proposal's copy, and `--test <entry>=<path>` runs
a proposal's replacement test in place of the entry's script, without changing
`ops/protected-tests/`.

**In CI:** `cargo xtask ci linux` runs the Linux entries as its last step (task 3, #425;
specs/tooling/ci-linux.md), through `run_for` with the `linux` platform whatever the host, so
every PR's `project-linux` job runs them. `cargo xtask ci macos` runs the macOS entries as
its last step, after the app's checks (task 4, #426; specs/tooling/ci-macos.md), through
`run_for` with the `macos` platform whatever the host, so `project-macos` runs them on pushes
to main, nightly and `workflow_dispatch` (not on pull requests). Not yet: the proposal life
cycle, Status lines and the deletion of the applied proposals' whole-file copies (task 5).

## Persistence
None: the runner keeps no state.

## Undo
Not applicable.

## Errors
Each failure names its step and, for an entry, the entry: an unreadable or malformed manifest
or protected list (with the line), a bad `--copy`/`--test`, unlisted files (each named), a
script or helper that is missing, a target that is missing, unprotected or in no platform row,
a platform the targets need but `platforms` doesn't list, the missing tools, and a script that
can't be started or exits non-zero.

## Limits
- The manifest and `ops/judge/protected.txt` are read as regular files only (a symlink, FIFO
  or device is refused) of at most 1 MiB (`specs::read_text`, shared with check-specs).
- The `files` listing reads at most `MAX_LISTED` = 4096 files and directories in total and
  holds files down to level `MAX_DEPTH` = 8 and directories down to level 7
  (`ops/protected-tests/`'s own files are level 1); a directory at level 8, even an empty one,
  fails the step, and so does one item past `MAX_LISTED`. Tests: 4096 entries pass and 4097
  fail (files, and an empty directory counting as one); a file at level 8 passes and a
  directory at level 8 fails.
- Entry names and tool keys are at most 64 bytes (test: 64 passes, 65 fails).
- No time limit per script: a hung script hangs the run. The scripts are ours and reviewed,
  the whole run takes about 2.5 minutes on the Mac mini, and CI bounds the job (tasks 3 and 4);
  a per-entry limit is a later change if a hang is ever seen.

## Security
The runner's inputs are the repo's own files, which reviews and the strict lane cover; it runs
the scripts they name with the developer's or CI's permissions, as running a test does.
- **Arithmetic:** the listing counter uses `saturating_add`; there is no other arithmetic on
  read values.
- **What broken implementation still passes?**
  - A script that ignores its target argument and tests something else (P5: the reviewer reads
    each script's default and argument handling); a script whose cases pass vacuously (each
    script's own self-checks and its review). ADR 0014 Verification lists both.
  - A runner that passes the wrong file: the tests pin the exact arguments, script path and
    environment of each call with a recording host, and the real-host test shows a substituted
    copy is what the script saw (it appended to the copy) while the target's bytes stayed the
    same.
  - A runner that writes a target: the real-host test checks the target's bytes after a run
    with a copy; nothing in the runner opens a file for writing.
- **Each check, its should-reject case and its near miss** (`xtask/src/protected_tests/tests.rs`):

  | Check | Rejected | Near miss, accepted |
  |---|---|---|
  | target matches a protected pattern | `ops/proposals/x/driver.sh` (a proposal's copy), `ops/driverx.sh` (prefix of `ops/driver/` without the `/`), `deny.toml.bak` | `ops/driver/other.sh` (under a directory pattern), `deny.toml` (exact) |
  | target exists | `ops/driver/gone.sh`; a symlink to a target | `ops/driver/driver.sh` |
  | platform row | `deny.toml` (protected, no row), `.github/CODEOWNERS` | `.github/workflows/w.yml` |
  | platforms cover the rows | a driver target with `linux` only; a workflow target with `macos` only | `linux, macos` |
  | entry listed for the host | not run on Linux, checks still fail a missing target there | run on macOS |
  | script is a regular file | missing; a symlink | the file |
  | helper exists | `a/fakebin/gone` | `a/fakebin`, `a/fakebin/gh` (a file helper) |
  | files are listed | `stray.sh`, `a/old-test.sh`, `b/sub/x`, `a/fakebin2` (shares the helper's name prefix), a symlink | files inside `a/fakebin/` |
  | tools | none of the names on `PATH` (no run) | only the second name present (it is exported) |
  | `--copy`/`--test` | unknown target or entry; a missing path; a directory | a target two entries list (replaced in both); the same key under both flags |
  | manifest syntax | each key missing, repeated or unknown; bad names, paths, platforms and tools (`tests.rs`, `malformed_manifests_are_rejected`) | `near_misses_parse` |

  Hand mutants (25, listed in the PR: each check above replaced with `true` or `false`, `>`
  with `>=` at each limit, the copy substitution dropped) each fail a test; the only survivor, "the longest prefix
  decides" (unobservable while no row nests), was replaced by the first match and the
  no-nesting test.
- **A run where nothing was checked fails:** a manifest with no `[[entry]]` is a parse error,
  and `the_committed_manifest_passes_its_checks` asserts the committed manifest has its eight
  entries and passes every check on both platforms.
- **What the tests can't see:** whether a real script tests what it claims (its review, P5),
  and macOS-only scripts on Linux CI (`ci macos` runs them on the hosted macOS runner since
  task 4, but not on pull requests, so a PR that breaks one shows on main).

## Accessibility
Not applicable (a command-line tool).

## Platforms
macOS (the Mac mini and the hosted `macos-15` runner) and Linux (`ubuntu-*`). An entry's
scripts find their tools through `PATH` and `JPDF_TOOL_*`, not hard-coded host paths (ADR 0014
invariant 3). Some scripts use BSD-only commands (`stat -f` in `test-codex.sh`); they are
listed for macOS only.

## Performance
The checks take milliseconds; the scripts take about 2.5 minutes in all on the Mac mini,
`driver-session-exit` most of it.

## Tests
- `xtask/src/protected_tests/tests.rs`: the parser (the base manifest field by field, every
  malformed case with its near miss, the 64-byte boundary), the command line, the step order
  and that every entry runs after a failure, each entry check and its near miss, the listing
  and its limits, the stops after `manifest` and `arguments`, the copy and test substitution,
  the real host (tool lookup, exit codes, environment, a copy seen by the script and the target
  unchanged), and the committed manifest's checks on both platforms.
- `xtask/src/steps.rs`: the step log takes `String` names too (its tests are unchanged).
- The first real run (ADR 0014 Verification), main at the PR's base: every entry passes on
  macOS on the Mac mini, and `hold-automerge` (the one Linux entry) passes in a Linux
  container; the PR lists the results.
