# Proposal: what may reach a protected path: the records fast path reads the PR's own diff, and the guard folds case (#817, #963)

Status: proposed for #817 (audit 0008 Codex findings CX.1 and CX.14, PR #773; split from #778)
and #963 (the PR #961 review's S1.10), 2026-12-08. Two independent parts, each a signed owner
commit or both in one; each is made against main at 1a06aae1.

- **Part A**, `.github/workflows/ci.yml`:
  [`protected-path-aliases/ci.diff`](protected-path-aliases/ci.diff). Its test replaces
  `ops/protected-tests/ci-records-fast-path/test-records-only.py` (ADR 0014) with
  [`protected-path-aliases/test-records-only.py`](protected-path-aliases/test-records-only.py),
  the old harness plus cases; the manifest entry `ci-records-fast-path` is unchanged.
- **Part B**, `.claude/hooks/guard.py`:
  [`protected-path-aliases/guard.diff`](protected-path-aliases/guard.diff). Its tests are new
  self-test cases in the same diff.

## Problem

**A (CX.1).** The records fast path (ADR 0020, `classify` in ci.yml) skips the build, test and
judge jobs when the merge commit's diff against its first parent is journal files and new
pending lessons only. That diff is what merging adds to main, not what the PR's commits change.
The full check reads another view: `check_protected_signatures` in ops/judge/policy.py takes
the PR's diff against its merge base (`base...head`) and, when it names a protected path,
requires every commit of `base..head` to be signed. A PR whose branch makes the same edit to a
protected file that main already has (say an unsigned copy of an owner's change, plus a journal
entry) has a merge diff of the journal alone, so the fast path passes it, while the full check
would fail it: `judge-verdict` passes over unsigned protected-path commits, against ADR 0036's
rule that a fast path applies only when every view the full check reads qualifies (ops
PRINCIPLES P24 clause 2). Main is not changed by it as the loop merges: agent PRs merge by
squash (ops/TICK.md, AUTOMATION.md; the ruleset forbids merge commits), so only the journal
lands. Reproduced in the new harness: the case "PR repeats a change main has"
gives `records_only=true` on main's workflow.

**B (CX.14, #963).** `is_protected_rel` in the guard compares a path with the protected list by
its exact spelling. The Mac's volumes are case-insensitive APFS, so `Write` or `Edit` of
`crates/jpdf-alloc/src/SYS.RS`, `bindings/jpdf-ffi/src/ABI.rs`, `Constitution.md`,
`.GitHub/workflows/ci.yml` or `OPS/judge/policy.py` writes the protected file and the guard
lets it through; so do a `cp` or `rm` in Bash and `~/.Claude/settings.json`. APFS also takes
U+017F (long s) for `s` and U+212A (Kelvin sign) for `k`: checked on this Mac, `ſys.rs` and
`Ks` open `sys.rs` and `ks`. The judge's signature check still rejects the commit (git records
the tracked spelling), so this is the first layer only; #817 grades it `ops-sev:high` because it
is on main and reachable by agent-made commands.

## Proposed change

**A.** The `classify` job fetches the full history (`fetch-depth: 0` instead of 2) and the
`Records only?` step runs the base commit's classifier on two diffs, both of which must print
`true`: the merge commit against its first parent (as today), and the PR head against its one
merge base with the base branch (`git merge-base --all`). No merge base, several (criss-cross
merges) or any git error is a full run, as every other doubt already is. The classifier itself
(`ops/judge/records_only.py`) is unchanged: the base commit's copy runs, and its CLI is the
same.

**B.** A `fold` function (Python's `str.casefold`) and both checks compare folded paths:
`is_protected_rel` folds the path and each `PROTECTED` entry, `is_home_claude` folds `~/.claude` and
each spelling of the path it checks: as written and its realpath, each also with the
`/System/Volumes/Data` firmlink prefix (`HOME_FIRMLINK`) removed. A `cp` that links rather than
copies (`-l`, `-s` in any option cluster, `--link`, `--symbolic-link`, abbreviated) has every
operand checked, not only the last, as `ln` already has (PR #1099 R2.2, R3.2). `is_protected_rel` is
the one check every caller uses (Write, Edit, NotebookEdit, the Bash write commands, `git
rm/mv/checkout/restore`, the `git commit/add/stash` worktree check), so one change covers every
protected entry (#963 asks for every entry, not only the allocator and ABI files). `fold` is defined
after `repo_rel`, not at the top, and imports nothing, so the diff leaves the header and the
`PROTECTED` tuple untouched for other guard proposals (guard-dequote's PR #959 changes both).

### Cases (A: every PR the step meets; next step)

| PR | merge diff | own diff (merge base..head) | output | next step |
|---|---|---|---|---|
| records only, cut from main or merged main in | records | records | `true` | fast path, as today |
| repeats a change main has, plus a journal | records | the change and the journal | `false` | full run: the signature check sees the protected path and requires signed commits |
| repeats a change main has, then merges main in (or reverts it in a later commit), plus a journal | records | records | `true` | fast path; the full check passes it too, since its signature check reads the same net diff: residual of the full check, #1101 |
| merged main in, then edited code | code | code | `false` | full run |
| any non-record path | not records | (not records) | `false` | full run, as today |
| head on an unrelated root (no merge base) | records | none | `false` | full run |
| criss-cross: two merge bases | records | each base alone records | `false` | full run |
| a classifier that prints `true` for only one of the two diffs | | | `false` | full run |
| push, schedule, another base, not a two-parent merge of the head | | | `false` | full run, as today |

### Cases (B: spellings; next step)

| Spelling | Blocked | Why |
|---|---|---|
| any letter case of any `PROTECTED` entry, file or directory prefix | yes | one self-test case per entry, the allocator file in two spellings |
| `ſ` for `s`, `K` (U+212A) for `k`, the ligature `ﬆ` (U+FB06) for `st` | yes | casefold maps each; APFS opens them as the ASCII name |
| `~/.Claude/...` except `~/.claude/projects/*/memory/` in any case | yes | home folded too; the memory exception folds the same way |
| `~/.claude` through the `/System/Volumes/Data` firmlink (any case or fold, `/Syﬆem/...` included), or through a symlink | yes | `is_home_claude` folds the path and its realpath, then also checks each with the folded firmlink prefix cut off (PR #1099 R1.3, R2.1); nothing else guards `~/.claude`, since it is outside the repo |
| a repo path through the firmlink | yes | `repo_rel` finds `.git` along that spelling, as before |
| near misses: `OPS/judgement/x.md`, `Crates/jpdf-alloc/src/sys2.rs`, `Constitution.md.txt`, `.Github-notes.md`, `~/.claude-notes/x.md`, `ops/Proposals/y.md` | no | prefix of a name, not of a path segment, as today |
| `ß` or `ẞ` for `ss`, the other ligatures U+FB00 to U+FB05 | yes | casefold maps them as APFS does: from U+0080 to U+2FFFF, APFS takes exactly U+00DF, U+1E9E, U+017F, U+212A and U+FB00 to U+FB06 for ASCII letters (round 3 review, brute force), and casefold maps each to the same letters; no protected name holds `ss` |
| a symlink or hard link to a protected repo file, `/.vol/<dev>/<ino>` (repo or home) | no (residual) | the guard compares spellings, not inodes, as before; for repo files the judge's signature check catches the commit |
| a hard or symbolic link to a file under `~/.claude` made by `cp -l`, `cp -s`, `cp --link` (any abbreviation or cluster) | yes | the link `cp` has every operand checked, as `ln` (PR #1099 R2.2, R3.2; part of #1103) |
| a link to a file under `~/.claude` made by a tool outside `WRITE_CMDS` (`link`, `pax -rwl`), by a `cp` whose link option is built at run time or encoded (`cp $o`, `cp $'-l'`), or by an interpreter | no (residual) | the guard reads neither these tools nor shell expansions nor interpreters' code (PR #1099 R4.1); left in #1103 |

On a case-sensitive volume (Linux) an alias is another file and the guard blocks it too; no
tracked file is one.

## Self-check (worker.md step 2, a PR with no spec)

- New input: A reads `git merge-base --all` output, checked as one hex id (`[ -n "$mb" ]` and no
  character outside `0-9a-f`) before it reaches the classifier, which checks it again as a full
  id. B reads no new input: the same path strings, folded.
- Fails closed: A turns more PRs into full runs, never fewer (the old condition is still
  required); a shallow fetch, a git error or two merge bases is a full run. B blocks more paths,
  never fewer (folding is applied to both sides of each comparison).
- Cost: A fetches the whole history of every branch and tag in one 10-minute job (main has
  about 460 commits today); B folds 17 short strings and resolves one realpath per path checked.
- Not in scope: symlinked or hard-linked aliases of repo files, the links to files under
  `~/.claude` the table's residual row lists (#1103), and `/.vol` spellings; the full check's
  own net-diff reading (#1101); the guard's read rules (`SECRET_READ`, the sealed exam
  manifest), which compare spellings the same way but guard reads, not protected paths (#1100);
  the guard's Rust and `Cargo.toml` content checks, which pick files by exact spelling (#1102;
  the judge's policy checks the committed files); and AS.5 (policy.py's `build/` pruning), which
  stays in #778.

## Tests (ADR 0014)

**A.** The new harness is the old one with these changes; no other assertion is removed or
weakened.
- Changed: part 2's "classifier diffs against the first parent" asserted one classifier call
  with the merge's parents; it is now three cases ("classifier diffs the merge and the PR head"
  `true`; "true on the merge only" and "true on the PR head only" `false`), since the step now
  calls it twice. Part 4's "fetch-depth: 2" check is now "fetch-depth: 0".
- Added: part 2 "PR repeats a change main has" (`false`), "PR merged main in, own diff records"
  (`true`), "PR merged main in, then edited code" (`false`), "no merge base" (`false`), "two
  merge bases" (`false`, with a classifier that always prints `true`, so only the single-base
  check decides) and a fixture check that the criss-cross has two bases; part 4 checks that the
  step runs `merge-base --all` and classifies both diffs.

| Run | Result |
|---|---|
| new harness, the proposed workflow, macOS `/bin/bash` 3.2 | 212 checks, 0 failed |
| new harness, main's workflow | 7 failed: "true on the merge only", "PR repeats a change main has", "no merge base", "two merge bases", and the three part-4 checks |
| old harness, the proposed workflow | 2 failed: the two changed assertions above |
| `cargo xtask protected-tests` with `--copy` of both patched files and `--test ci-records-fast-path=` the new harness (macOS) | every entry ok |

Mutants of the proposed step, each killed: `merge-base` without `--all` (2 failures); the
single-base check removed (1); the own diff from the first parent instead of the merge base (2);
the own diff to the merge commit instead of the head (2); the own result ignored (2); the merge
result ignored (1); `fetch-depth: 2` (1). The Linux entry (bash 5) was not run here (no Linux
host or Docker daemon this session); CI's `ci linux` runs it once applied.

**B.** 53 new self-test cases: one alias per `PROTECTED` entry (18 Writes, the allocator file in two
spellings) and an `Edit` of `CONSTITUTION.MD`; the U+017F, U+212A and U+FB06 spellings (the last in
`CONSTITUTION.md` and in the firmlink); five near misses in the repo that stay allowed; nine other
home cases (four allowed: a memory note in any case and through the firmlink, `~/.claude-notes`, and
`/System/Volumes/DataX`, which is not the firmlink), among them a symlink to `~/.claude` the
self-test makes in a temp directory and removes at exit; five Bash cases (one allowed); eleven `cp`
cases (seven link copies blocked, of `~/.claude` files and of `CONSTITUTION.md`; four allowed:
plain, `-p` and `--preserve=mode` copies of a `~/.claude` file and a link copy of a scratch file).

| Run | Result |
|---|---|
| `python3 -I .claude/hooks/guard.py --selftest`, patched copy in a scratch git repo | 288/288 |
| the same, main's guard | 235/235 |
| the edit applied to PR #959's guard (guard-dequote) | 361/363: the two ABI-file aliases fail because that branch predates the ABI entries in `PROTECTED` (PR #961); rebased on main they pass |

Mutants of the proposed guard, killed: `fold` the identity (29 failures); `fold` as `lower()` (3:
the U+017F and U+FB06 cases); the path unfolded in `is_protected_rel` (25); the entries unfolded
(7); the realpath unfolded (1); `~/.claude` unfolded (15); no realpath (1); no firmlink strip (4);
the firmlink prefix unfolded (4); the memory exception dropped (3); for `cp`: `l` not read (3), `s`
not read (1), long options not read (3), long options matched only in full (1), `--symbolic-link`
not read (1), the link test ignored (7), short options matched only as `-l` or `-s` alone (1), every
operand checked always (4). Four survive. Two are equivalent: the prefix cut by `len(HOME_FIRMLINK)`
instead of the folded prefix's length (both ASCII, so equal; the cut is taken from the folded
string, R2.1), and the `/` after the prefix (without it a cut `/System/Volumes/DataX...` is a
relative path, never inside `~/.claude`). Two differ only through a symlink inside `~/.claude`,
which the self-test can't make since it writes nothing there: the path as written left unfolded (its
folded realpath decides unless a component under `~/.claude` links out), and the memory exception
returning allowed instead of trying the next spelling (a memory-directory symlink to elsewhere in
`~/.claude`).

## Risk if not applied

A: an agent PR that copies an owner's protected change, with a journal entry, passes `judge-verdict`
with unsigned protected-path commits in it, which the full check fails. B: an agent's case-alias
write changes a protected file in the working tree; the judge rejects the commit, but the session's
own checks ran against the changed file.

## Apply

1. Check nothing changed since: `git log --oneline 1a06aae1..origin/main --
   .github/workflows/ci.yml .claude/hooks/guard.py ops/protected-tests/ci-records-fast-path/`
   is empty. If guard-dequote (PR #959) lands first, part B still applies: each of its hunks'
   old lines (two lines of context) is present unchanged in #959's guard.py (checked by text,
   since the guard blocks `git apply` of a guard diff for agents); confirm with
   `git apply --check`.
2. Part A: `git apply ops/proposals/protected-path-aliases/ci.diff`, then
   `git mv -f ops/proposals/protected-path-aliases/test-records-only.py
   ops/protected-tests/ci-records-fast-path/test-records-only.py`.
3. Part B: `git apply ops/proposals/protected-path-aliases/guard.diff`.
4. Set this file's Status line to the applying commit(s); the `.md` and the two `.diff` files
   stay as the record (ADR 0014 invariant 5).
5. `python3 -I .claude/hooks/guard.py --selftest` (288 cases) and `cargo xtask protected-tests`
   (`ci-records-fast-path: ok`, `guard-reactions: ok`) pass on macOS; CI's `ci linux` runs the
   Linux entry.
6. After merge: a new session's `Write` of `Constitution.md` is blocked; the next records-only
   agent PR still shows `judge-verdict: records only` in its summary.
