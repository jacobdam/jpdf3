# Proposal: the guard reads a Grep `glob` as ripgrep reads it (#1208)

**Declined** by the owner, 2026-12-12: Ops security goes through isolation, not command parsing (#223; design issue #1480). Not to be applied; kept as the record. Its issue depends on #1480.

Status: proposed for #1208 (audit 0011 finding AS.1), 2026-12-11. The diff
[`guard-grep-glob-root/guard.diff`](guard-grep-glob-root/guard.diff) is against main 7156b14
(`.claude/hooks/guard.py` last changed in 1d28625, the guard-push-delete apply). The test is
[`guard-grep-glob-root/test-grep-glob-root.py`](guard-grep-glob-root/test-grep-glob-root.py), with its hand
mutants in [`guard-grep-glob-root/mutants.py`](guard-grep-glob-root/mutants.py).

## Problem
`check_search` in `.claude/hooks/guard.py` blocks a Grep of the sealed corpus when its root holds
a corpus (the working tree's, or one right under the root) and its `glob` can select the
manifest. On main it decides "can select" with three tests on the whole lower-cased `glob`:

```python
if "exam" in g or fnmatch.fnmatch("exam.tsv", g) or fnmatch.fnmatch("ops/judge/corpus/exam.tsv", g):
```

ripgrep reads the glob otherwise, so each of these passes on main and selects the manifest
(checked with the ripgrep inside Claude Code 2.1.330 on a scratch tree with a file at
`repo/ops/judge/corpus/probe.tsv`, a `p` for the manifest's `e`):

- **A leading directory** (#1208): from the checkout's parent, `repo/ops/judge/corpus/e?am.tsv`
  and `*/ops/judge/corpus/e?am.tsv`. A glob with a `/` is anchored to ripgrep's working
  directory, so a root above the checkout needs the directories between; main's fnmatch compares
  only the bare name and the path from the checkout's root. The audit's reviewer reproduced both
  against the guard's `check()` (allowed) and with ripgrep (the file's line printed).
- **Words and commas.** Claude Code's Grep splits `glob` at whitespace (JavaScript's `\s`), then
  splits a word holding no pair of braces at commas, and passes each part as its own `--glob`
  (read from the 2.1.330 binary). Main tests the whole string, so `*.md,e?am.tsv` and
  `*.md e?am.tsv` pass from the checkout's root.
- **ripgrep's syntax** (globset): `{x,e?am}.tsv` (braces, which fnmatch doesn't know), `e\xam.tsv`
  (an escaped letter), `[^x]xam.tsv` (`^` negates in globset, not in fnmatch),
  `{ops/judge,x}/corpus/e?am.tsv` (a `/` inside braces). Each selected the probe file.
- **A crash:** `[z-a]xam.tsv` makes fnmatch raise `re.error` (a reversed range), the guard exits
  1 and the hook allows the call (fail open). ripgrep refuses that glob, so nothing is read, but
  a crash is still a pass.
- **Exclusions only** (found in review round 1 of PR #1437): `!*.rs` passes main from a root
  that holds a corpus. When every glob ripgrep gets is negated, it selects every file none of
  them excludes, as with no glob (the bundled ripgrep with `--glob '!*.rs'` listed the probe).

`*`, `?` and classes stop at `/` in ripgrep, a `**` component spans directories, and
`repo/ops/judge/corpus/` (a trailing `/`) or `ops/judge/corpus` select no file in it (checked).

## The change
The gate (which roots are checked) is unchanged. The glob test becomes `_glob_selects_sealed(g)`:
main's three tests, plus:

1. **Bounds, fail closed:** a `glob` over `GLOB_MAX` (1024) characters, a word with more than
   `GLOB_GROUPS` (16) `{`, or one with more than `GLOB_ALTS` (64) brace alternatives is blocked
   unread, and so is any `re.error` (main's fnmatch included).
2. **Words** (`_glob_words`): `g` itself, its words split at Python's whitespace and U+FEFF (a
   superset of JavaScript's `\s`), and each word's comma parts, also for a word with braces (more
   parts only block more).
3. **Braces** (`_glob_alternatives`): every `{a,b}` group expanded, nested ones too (which
   ripgrep refuses), skipping escaped characters and character classes.
4. **Components** (`_glob_components`, `_glob_component_re`): each alternative split at each `/`
   outside an escape or class; empty and `.` components dropped (ripgrep matches neither, so
   this only blocks more). Each component becomes a regular expression the globset way: `\x` is
   x, `[!…]` and `[^…]` negate, a `]` first in a class is part of it, `*` and `?` stay in the
   component, and a class holding `\` or `[` is read as any one character. A run of `*` becomes
   one `.*` (one `.*` per star made the match backtrack exponentially in the run's length:
   review round 1 of PR #1437, R1.1).
5. **Alignment from the end** (`_glob_may_select`): the components after the last `**` (all of
   them if none) are compared, from the last one back, with `ops`, `judge`, `corpus` and the
   manifest's name; components further left are not compared, since the root and ripgrep's
   working directory may be any depth above the checkout. A `**` last selects everything below,
   so it blocks. The word may select the manifest when every compared pair matches.
6. **Exclusions only** (`_glob_negated_only`): blocked when every part Claude Code passes starts
   with `!`. This split is Claude Code's exactly (JavaScript's `\s`, commas in a word without
   both braces, empty parts dropped), not a superset: a part it doesn't pass could be a positive
   glob that turns the block into a pass.

So `docs/*`, `*.{rs,toml}`, `crates/**/*.rs`, `!*.rs *.md`, `repo/ops/judge/corpus2/e?am.tsv`
and `*/*/ops/judge/corpus/e?am.tsv.md` stay allowed; every case of the Problem section is
blocked. The guard's `--selftest` gains 18 Grep cases (575 on main, 593 with the diff): the issue's two
globs from a root above a temp tree (a `w/repo` tree, so the root holds no credential
directory) and an allowed near miss there; from the checkout's root a comma, a space, braces, a
`/` in braces, an escape, a `^` class, an anchoring `/`, `**` first and last, a run of 200 `*`,
`!*.rs`, and four allowed globs (`*.{rs,toml}`, two words `crates/**/*.rs docs/*`, a wrong
middle directory, `!*.rs *.md`).

### Security self-check (ops/tick/worker.md step 2, for a PR with no spec)
- **Bypass (CONSTITUTION 13).** The test's 57 block cases cover: exclusions only (one word, two
  words from the checkout's root and its parent, a comma, U+3000, a word with braces, a U+001C
  that Claude Code doesn't split at); the issue's globs from the
  checkout's parent and grandparent, with `*`, `**` and `/` first; a worktree session whose root
  is above the main checkout; each splitting character class (space, tab, U+3000, U+FEFF,
  U+2028, U+001C), a comma, a word with braces after a comma or a space; braces holding the name,
  a nested group, a `/` in braces; escapes, `!`, `^`, `]`-first and backslash classes, a class
  holding `/`, a reversed range; an anchoring `/`, `./`, a doubled `/`; `corpus/*`,
  `**/corpus/*`, `ops/judge/corpus/**`, `repo/**`, `repo/*/*/*/*`; upper case; each bound one
  past its value.
- **Over-blocking.** 24 allow cases stay allowed, such as `!*.rs *.md`, `!a,b`, `x<U+001C>!*.rs`
  (one positive word to Claude Code), `*.{rs,toml}`, `crates/**/*.rs`, `docs/*`,
  `*.md,*.rs`, `*.md *.toml`, `{x,y}.tsv`, `[!e]xam.tsv`, `e\{xam.tsv`, the directory globs
  `ops/judge/corpus`, `ops/judge/corpus/` and `**/corpus`, `**/*.md`, a sibling directory
  `corpus2`, a wrong middle component, a longer name, each bound at its value, and a root that
  holds no corpus. What the change blocks that ripgrep wouldn't read: a component pattern that
  matches `corpus` or `judge` anywhere up a tree (`*/*` from the checkout's root, `*/*/*/*` from
  above it), `./` and `//` spellings, and globs past a bound. `*/*` was already blocked on main
  (fnmatch's `*` crosses `/`).
- **Crash.** A guard crash fails open; the test counts any exit other than the expected 0 or 2
  as a failure, and the reversed-range crash of main becomes a block.
- **Time.** The hook fails open on a timeout. Ten timing cases (a 99 000-character glob, 16 groups
  with 970 commas, 64 alternatives with 940 slashes, 1024 `[`, 1024 `\`, 512 words, a run of 200
  `*` before `corpus`, 100 `*?` pairs, 70 components `*c*o*r*p*u*s*`, 60 components
  `*a*b*c*d*e*f*g*h`) each ran in under 0.05 s in-process and are held under 5 s as a hook run.
  The scans (class ends, brace expansion) are at most quadratic in the 1024 characters
  `GLOB_MAX` lets through. The component match is bounded because each component's regular
  expression has at most one `.*` per other glob token: a component with more than 8 tokens of
  width 1 is wider than every compared name (at most 8 characters) and fails on its minimum
  width before any backtracking, and one with at most 8 backtracks over at most 10 `.*` in at
  most 8 characters (a trailing `\` is the only token of width 0, and only one can end a
  component).
- **Not covered, left to isolation (ops/proposals/sandbox-reads.md, #1194):**
  - a root whose corpus the gate doesn't see: another checkout two or more levels below the
    root while the session's own tree is outside it (from `~/other` with a clone at
    `~/other/clone`, say). The gate is main's, unchanged; the issue's case (a root above the
    session's own checkout or worktree) is gated, since the root reaches the tree's corpus;
  - a Grep with no `glob` from a root that holds the manifest: main leaves it to Claude Code's
    own `Read(./ops/judge/corpus/exam.tsv)` deny in `.claude/settings.json`, and so does this
    change;
  - a ripgrep `--type` (the Grep tool's `type`): no type in Claude Code 2.1.330's ripgrep names
    `*.tsv` (`rg --type-list`: `csv` is `*.csv`), and the Grep tool takes no `--type-add`;
  - a Claude Code release that passes `glob` another way: the words are read as 2.1.330 splits
    them, plus a superset of whitespace.
- **Limits:** three named bounds (`GLOB_MAX`, `GLOB_GROUPS`, `GLOB_ALTS`), each pinned by a case
  at it and one past it.

## Tests (ADR 0014)
`ops/proposals/guard-grep-glob-root/test-grep-glob-root.py PATH` copies the guard at `PATH` into a
fresh tree (`w/repo` with a `.git` directory, an empty `ops/judge/corpus` and
`.claude/hooks/guard.py`; a worktree `w/repo/.claude/worktrees/x` with a `.git` file; a sibling
`w/other`; under `$SCRATCH` or the system temp directory), runs it exactly as the PreToolUse hook
does (`python3 -I guard.py`, a Grep event as JSON on stdin, `JPDF_OWNER` removed from the
environment) and checks the exit code of each case, then runs the copy's `--selftest` in that
tree: 57 block cases, 24 allow cases, 10 timing cases, the self-test. No case names the manifest
outright, and the guard never runs ripgrep, so no case reads a file.

Results on 2026-12-11 (macOS, `/usr/bin/python3` 3.9.6):

| Guard | Result |
|---|---|
| main's `.claude/hooks/guard.py` (7156b14) | 43 passed, 49 failed: 47 block cases (every case above but the ones main's fnmatch or `exam` already catches; the reversed range crashes, exit 1) and two timing cases that expect a block (the 99 000-character glob and the run of 200 `*`; allowed, exit 0) |
| the copy with `guard.diff` applied | 92 passed, 0 failed; its `--selftest` 593/593 |

`cargo xtask protected-tests --copy .claude/hooks/guard.py=<the copy>` on the same Mac: every
entry passes (`guard-reactions` 165 passed, `guard-read-case` 98 passed,
`rust-lexer-strip-guard` ok).

Hand mutants of the copy (`mutants.py`, 23 replacements): the whole word dropped from the words,
no comma split, no U+FEFF, no whitespace split, no brace expansion, nested commas read as
top-level, each bound raised by a little (`GLOB_GROUPS`, `GLOB_ALTS`, `GLOB_MAX`), no class skip
in the component split, an escape kept with its backslash, an unread class read as `x`, no
`]`-first rule, no `**` handling, a `**` last allowed, `.` components kept, only the last
component compared, components aligned from the start, one `.*` per star (killed by the timing
case: the hook run passes the test's 120 s timeout), exclusions not read, a word with braces
split at commas for them, Python's whitespace for them, `re.error` not caught. All 23 are
killed. `^` read only as Python reads it is not a mutant: Python negates on a leading `^` too.

**Other guard proposals:** `git apply --check` of guard-write-rule's and guard-selftest-timing's
`guard.diff` (#1274, #1347, both waiting for the owner) with this one passes in either order, so
they apply in any order.

## Apply steps (the owner, one signed commit on main)
1. `git apply ops/proposals/guard-grep-glob-root/guard.diff` (with offsets if another guard proposal
   went first; anything else, ask for a rebased diff).
2. `python3 -I .claude/hooks/guard.py --selftest` passes (593 cases on 7156b14's guard, more
   after the other proposals).
3. `git mv ops/proposals/guard-grep-glob-root/test-grep-glob-root.py ops/protected-tests/guard-grep-glob-root/test-grep-glob-root.py`
   (committed as 100755, which `git mv` keeps) and append to `ops/protected-tests/manifest.toml`:

   ```toml
   [[entry]]
   name = "guard-grep-glob-root"
   script = "guard-grep-glob-root/test-grep-glob-root.py"
   targets = [".claude/hooks/guard.py"]
   platforms = ["macos"]
   tools = ["python=python3"]
   ```

4. In `xtask/src/protected_tests/tests.rs`, `the_committed_manifest_passes_its_checks`: its
   assertion `3 + 18` becomes `3 + 19`, and its doc comment's "eighteen entries" becomes
   nineteen (one more each for an entry another proposal adds first). In
   `specs/tooling/protected-tests.md`, "**The entries on main** are eighteen" becomes nineteen,
   and a paragraph names this entry as the others are named: `guard-grep-glob-root`
   (`guard-grep-glob-root/test-grep-glob-root.py`, on `.claude/hooks/guard.py`) is the test
   written with its proposal, `ops/proposals/guard-grep-glob-root.md`, applied for #1208; it was not
   moved from an applied one.
5. ADR 0014 invariant 5: replace this file's `Status:` line with one naming the applying commit
   and the manifest entry `guard-grep-glob-root`, and point the test link at its new path;
   `guard.diff` and `mutants.py` stay as records.
6. `cargo nextest run -p xtask --locked` passes, then `cargo xtask protected-tests` on the Mac
   mini.

## Risk if it isn't applied
A session's Grep from a directory above its checkout, or with a glob of several words or in
ripgrep's own syntax, reads the sealed manifest past the guard (CONSTITUTION 13). Only
agent-made text triggers it (ops-sev:high, ADR 0027 clause 7). Once the sandbox reads of #1194
are applied, the OS denies the read whatever the glob, and this becomes defence in depth.
