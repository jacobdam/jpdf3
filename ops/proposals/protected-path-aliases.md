# Proposal: what may reach a protected path: the records fast path reads the PR's own diff, and the guard folds case (#817, #963)

Status: **applied** by the owner for #1168 (#1259), 2026-12-10, in one signed commit: both parts,
`ci.diff` and `guard.diff` as is, and `test-records-only.py` moved over
`ops/protected-tests/ci-records-fast-path/test-records-only.py` (manifest entry unchanged);
patched self-test 358/358. Proposed for #1168 (ADR 0047 task 1; #817 parts A and B, audit 0008 Codex findings CX.1
and CX.14, PR #773; split from #778) and #963 (the PR #961 review's S1.10), 2026-12-09. It
re-proposes PR #1099's reviewed head 8c033344 under ADR 0047: the link-copy test is left out
(clause 6) and the guard's write rule reading on main is the residual, with ADR 0047 task 2's
issue #1169. Two independent parts, each a signed owner commit or both in one; each is made
against main at 824bf6e7.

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
`is_protected_rel` folds the path and each `PROTECTED` entry; `is_home_claude` folds `~/.claude`
and the path it checks, also with the `/System/Volumes/Data` firmlink prefix (main's `FIRMLINK`)
removed. Only for the one path of a `Write`, `Edit` or `NotebookEdit` (`check_write_path`, its
new `resolve=True`) does it also fold and check the path's realpath; a Bash operand is compared
as text, with no file-system call per word (ADR 0047 clauses 4 and 6). `is_protected_rel` is the
one check every caller uses (Write, Edit, NotebookEdit, the Bash write commands, the redirect
check, `git rm/mv/checkout/restore`, the `git commit/add/stash` worktree check), so one change
covers every protected entry (#963 asks for every entry, not only the allocator and ABI files),
and `is_home_claude` is the one `~/.claude` check of both the write tools and the Bash operands.
This is a comparison-only change (ADR 0047 clause 6): it changes how paths are compared, not how
the write rule finds its writers or operands, and it adds no tool reading. `fold` is defined
before `is_protected_rel`, not at the top, and imports nothing, so the diff leaves the header and
the `PROTECTED` tuple untouched for other guard proposals.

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
| `~/.Claude/...` in any case, in a write tool or a Bash operand | yes | home folded too |
| a folded alias of a memory note path: `~/.CLAUDE/projects/x/memory/`, `~/.claude/Projects/x/Memory/`, `~/.claude/projectſ/x/memory/` | yes | the memory exception is main's, by exact spelling (the path as written, or with the firmlink prefix, in any case or with `ſ`, cut and the rest as written; a prefix spelled with `ﬆ`, which folds to another length, is not cut, so such a note blocks), so no alias of it is a new directory under `~/.claude` where names are case-sensitive (PR #1255 R1.1); a note at `~/.claude/projects/<p>/memory/`, as written or through the firmlink, stays allowed |
| `~/.claude` through the `/System/Volumes/Data` firmlink (any case or fold, `/Syﬆem/...` included), in a write tool or a Bash operand | yes | `is_home_claude` cuts the folded firmlink prefix from the folded path (PR #1099 R1.3, R2.1); nothing else guards `~/.claude`, since it is outside the repo |
| `~/.claude` through a symlink, in a `Write` or `Edit` path | yes | the write tool's one path is also checked as its folded realpath |
| a repo path through the firmlink | yes | `repo_rel` finds `.git` along that spelling, as before |
| near misses: `OPS/judgement/x.md`, `Crates/jpdf-alloc/src/sys2.rs`, `Constitution.md.txt`, `.Github-notes.md`, `~/.claude-notes/x.md`, `ops/Proposals/y.md` | no | prefix of a name, not of a path segment, as today |
| `ß` or `ẞ` for `ss`, the other ligatures U+FB00 to U+FB05 | yes | casefold maps them as APFS does: from U+0080 to U+2FFFF, APFS takes exactly U+00DF, U+1E9E, U+017F, U+212A and U+FB00 to U+FB06 for ASCII letters (PR #1099 round 3 review, brute force), and casefold maps each to the same letters; no protected name holds `ss` |
| `~/.claude` through a symlink in a Bash operand | no (residual) | a Bash operand is compared as text, with no realpath per word (ADR 0047 clauses 4 and 6); a self-test case pins it |
| a symlink or hard link to a protected repo file, `/.vol/<dev>/<ino>` (repo or home) | no (residual) | the guard compares spellings, not inodes, as before; for repo files the judge's signature check catches the commit |
| any write the guard's write rule on main doesn't read: its first-word finding (a writer behind `(`, `{`, `!`, `exec`, `nice`, `xargs`, `then`, a joined `true&cp`, or in another case, `CP`), its operand positions (a `cp` source, so `cp -l` or `cp -s` of a `~/.claude` file, and `cp -t`), its option tests, tools outside `WRITE_CMDS` (`link`, `pax -rwl`) and its directory resolution | no (residual) | ADR 0047 clause 6: this proposal changes only how paths are compared; each such pass is ADR 0047 task 2's, #1169 (closing #1103 and #1104), not a finding of this proposal (ops/tick/review.md step 4) |

On a case-sensitive volume (Linux) an alias is another file and the guard blocks it too; no
tracked file is one.

### ADR 0047 clause 6

- The fold reaches every operand the rule on main reads: `protected_tokens` calls
  `is_protected_rel` and `is_home_claude` for each, and the redirect check, the `git
  rm/mv/checkout/restore` check and the `WRITE_CMDS` check all go through `protected_tokens`;
  the worktree check calls `is_protected_rel`; `git apply` and `am`, the commit-building
  plumbing and `patch` block without reading a path.
- It adds no per-tool reading (PR #1099's link-copy test, its 11 self-test cases and its 8
  mutants are left out) and no file-system call per Bash operand (the realpath is the write
  tools' only, `resolve=True` in `check_write_path`).
- Replay of PR #1099's reviewed spellings (rounds 1 to 3): R1.3 (the firmlink) and R2.1 (the
  firmlink spelled `/Syﬆem`) block, each a self-test case; R3.1's docstring text is the one
  above; R2.2 and R3.2 (`cp -l` of a `~/.claude` file) are the residual row above, #1169.

## Self-check (worker.md step 2, a PR with no spec)

- New input: A reads `git merge-base --all` output, checked as one hex id (`[ -n "$mb" ]` and no
  character outside `0-9a-f`) before it reaches the classifier, which checks it again as a full
  id. `[ -n "$mb" ]` is defence in depth: `git merge-base --all` already exits 1 when there is no
  merge base, so no test tells it apart. B reads no new input: the same path strings, folded.
- Fails closed: A turns more PRs into full runs, never fewer (the old condition is still
  required); a shallow fetch, a git error or two merge bases is a full run. B blocks more paths,
  never fewer (folding is applied to both sides of each comparison, and the spelling as written
  is still checked).
- Cost: A fetches the whole history of every branch and tag in one 10-minute job (main has
  about 525 commits today); B folds the 17 `PROTECTED` entries and the path for each path it
  checks, and resolves one realpath per write tool call, none per Bash operand.
- Not in scope: symlinked or hard-linked aliases of repo files, `~/.claude` through a symlink in
  a Bash operand, and `/.vol` spellings; the write rule's reading on main (#1169); the full
  check's own net-diff reading (#1101); the guard's read rules (`SECRET_READ`, the sealed exam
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

| Run (main 824bf6e7, macOS `/bin/bash` 3.2) | Result |
|---|---|
| new harness, the proposed workflow | 212 checks, 0 failed |
| new harness, main's workflow | 7 failed: "true on the merge only", "PR repeats a change main has", "no merge base", "two merge bases", and the three part-4 checks |
| old harness, the proposed workflow | 2 failed: the two changed assertions above |
| `cargo xtask protected-tests` with `--copy` of both patched files and `--test ci-records-fast-path=` the new harness (macOS) | every entry ok |

Mutants of the proposed step, each killed (PR #1099's runs; `ci.diff` and the harness are
unchanged since, and ci.yml's `classify` job is unchanged on main since 1a06aae1): `merge-base`
without `--all` (2 failures); the single-base check removed (1); the own diff from the first
parent instead of the merge base (2); the own diff to the merge commit instead of the head (2); the
own result ignored (2); the merge result ignored (1); `fetch-depth: 2` (1). The Linux entry (bash
5) was not run here; CI's `ci linux` runs it once applied.

**B.** 46 new self-test cases: one alias per `PROTECTED` entry (18 Writes, the allocator file in two
spellings) and an `Edit` of `CONSTITUTION.MD`; the U+017F, U+212A and U+FB06 spellings (the last in
`CONSTITUTION.md` and in the firmlink); four near misses in the repo and one plain path
(`ops/proposals/x.md`) that stay allowed; eleven other home cases (three allowed: a memory note
through the firmlink, `~/.claude-notes`, and `/System/Volumes/DataX`, which is not the firmlink;
three folded aliases of a memory note path blocked), among them a `Write` through a symlink to
`~/.claude` the self-test makes in a temp directory and removes at exit; seven Bash cases: five
blocked (`cp` to `~/.CLAUDE` and through the firmlink, `cp`, `rm` and `git checkout` of repo
aliases) and two allowed (a copy to `ops/Proposals/`, and a `cp` through the symlink, the residual
of a Bash operand, pinned so a realpath per operand fails).

| Run (a patched copy in a scratch git repo, main 824bf6e7) | Result |
|---|---|
| `python3 -I .claude/hooks/guard.py --selftest`, patched | 358/358 |
| `is_home_claude`, patched (both `resolve` values) against main's, over 4224 spellings (firmlink prefixes, `.claude` cases, memory path aliases, `..`) | none main blocks passes |
| the same, main's guard | 312/312 |

Mutants of the proposed guard, killed: `fold` the identity (33 failures); `fold` as `lower()`
(3: the U+017F and U+FB06 cases); the path unfolded in `is_protected_rel` (24); the entries
unfolded (6); `~/.claude` unfolded (13); the checked path unfolded (13); no realpath (1);
a realpath for every path, Bash operands included (1); `check_write_path` without
`resolve=True` (1); no firmlink strip (4); the firmlink prefix unfolded (4); the memory
exception dropped (2); the memory exception tested on the folded path (3, PR #1255 R1.1's
loosening); the memory exception without its firmlink cut (1); the firmlink cut taken
from a path that has no firmlink prefix (1). Five survive. Two are equivalent: the folded
prefix cut by `len(FIRMLINK)` instead of the folded prefix's length (both ASCII, so equal; the
cut is taken from the folded string, PR #1099 R2.1), and the `/` after the folded prefix
(without it a cut `/System/Volumes/DataX...` is a relative path, never inside `~/.claude`). Two
differ only when `~/.claude` holds a symlink, which the self-test doesn't make (it writes
nothing there): the memory exception returning allowed at once instead of trying the next
spelling, and the memory exception reading the path as written for the realpath too (PR #1255
R2.1). Either allows a `Write` of `~/.claude/projects/x/memory/settings.json` when that
`memory` directory is a symlink to `~/.claude`, as main does; the proposed guard blocks it. One
only blocks more: the memory exception's firmlink cut matched case-sensitively, which blocks a
note at `/system/volumes/data<HOME>/.claude/projects/x/memory/` that main and the proposed guard
allow (PR #1255 R3.1).

## Risk if not applied

A: an agent PR that copies an owner's protected change, with a journal entry, passes `judge-verdict`
with unsigned protected-path commits in it, which the full check fails. B: an agent's case-alias
write changes a protected file in the working tree; the judge rejects the commit, but the session's
own checks ran against the changed file.

## Apply

1. Check nothing changed since: `git log --oneline 824bf6e7..origin/main --
   .github/workflows/ci.yml .claude/hooks/guard.py ops/protected-tests/ci-records-fast-path/`
   is empty; else confirm each hunk with `git apply --check`.
2. Part A: `git apply ops/proposals/protected-path-aliases/ci.diff`, then
   `git mv -f ops/proposals/protected-path-aliases/test-records-only.py
   ops/protected-tests/ci-records-fast-path/test-records-only.py`.
3. Part B: `git apply ops/proposals/protected-path-aliases/guard.diff`.
4. Set this file's Status line to the applying commit(s); the `.md` and the two `.diff` files
   stay as the record (ADR 0014 invariant 5).
5. `python3 -I .claude/hooks/guard.py --selftest` (358 cases) and `cargo xtask protected-tests`
   (`ci-records-fast-path: ok`, `guard-reactions: ok`) pass on macOS; CI's `ci linux` runs the
   Linux entry.
6. After merge: a new session's `Write` of `Constitution.md` is blocked; the next records-only
   agent PR still shows `judge-verdict: records only` in its summary.
