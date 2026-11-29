# Proposal: the guard allows one exact reaction write (ADR 0020 task 3, #563)

Status: proposed for #563 (ADR 0020 task 3), 2026-11-29. It changes `.claude/hooks/guard.py`,
which is protected (CONSTITUTION 12), so the owner applies it with a signed commit. The exact
diff is [`guard-reactions/guard.diff`](guard-reactions/guard.diff) (against main c323d13), and
the test is [`guard-reactions/test-reactions.py`](guard-reactions/test-reactions.py) (ADR 0014),
with its hand mutants in [`guard-reactions/mutants.py`](guard-reactions/mutants.py).

## Problem
ADR 0020 invariant 4: a session that routes or handles an owner item adds 👀 (`eyes`) to a routed
item and 🚀 (`rocket`) to a handled one, where GitHub allows a reaction (issues, issue comments,
inline review comments). Reactions are display only: no script reads one, and none replaces a
reply (P10). GitHub's only way to add one from `gh` is a REST write:

```
gh api -X POST repos/jacobdam/jpdf3/issues/<n>/reactions -f content=eyes
gh api -X POST repos/jacobdam/jpdf3/issues/comments/<id>/reactions -f content=eyes
gh api -X POST repos/jacobdam/jpdf3/pulls/comments/<id>/reactions -f content=eyes
```

The guard blocks all three today. `check_bash` treats any `gh api` call with a method or a field
as a write, and blocks every write whose path matches `/(issues|pulls)(/|$)|/comments(/|$)|/reviews(/|$)`
(`write issues/PRs/comments with gh issue|pr ... --body`), so that every text the agent writes on
GitHub goes through `gh issue|pr` with the tag (CONSTITUTION 1, `check_gh_posts`). So sessions
skip reactions (ADR 0020 Tasks, task 3: "Until then sessions skip reactions").

## The change
One compiled pattern, `_GH_REACTION`, matched with `fullmatch` against the **raw** command (not
the whitespace-collapsed one the other rules read), and used at one place: right before that
block, a command that matches it continues instead of raising. Nothing else in `check_bash`
changes, and every earlier check still runs on the command (the repo, security-settings and
contents checks come first and pass for this shape).

```
 *gh api (?:-X POST|--method POST|--method=POST) repos/jacobdam/jpdf3/(?:issues|issues/comments|pulls/comments)/[1-9][0-9]{0,18}/reactions (?:-f|-F|--field|--raw-field) content=(?:eyes|rocket) *
```

So the whole Bash call is one `gh api` call with exactly four words after `gh api`: a POST
method, the path, a field flag, and `content=eyes` or `content=rocket`, separated by single
spaces, with optional spaces around it. Consequences:
- No newline, CR, tab, `;`, `&`, `|`, `#`, quote, `$`, backtick or redirect can appear, so no
  second command runs and the shell passes every word to gh literally.
- No second field, `--input`, `-H`, `--hostname`, `-R`, `--paginate` or `--jq`; no query string,
  `..`, trailing segment, leading slash or full URL; only this repo (`re.escape(REPO)` followed
  by `/`, so `jpdf3x` and `jpdf` fail).
- The number is 1 to 19 digits without a leading zero (an issue number or a comment id; GitHub's
  ids are 64-bit, at most 19 digits).
- `-F content=eyes` sends the string `eyes`, as `-f` does (gh's typed `-F` turns `true`, `false`, `null`, integers and `@file` into other
  values, and fills in the `{owner}`, `{repo}` and `{branch}` placeholders; `eyes` and `rocket`
  are none of those).
- The method must be explicit: `gh api` with a field defaults to POST, but ADR 0020's
  Verification lists the `-X POST` and `--method=POST` forms only; `--method POST` is the same
  flag with a space and is allowed and tested too.

A PR's own reactions live on its issue (`issues/<PR number>/reactions`), so the `pulls/<n>/`
path stays blocked, as the ADR's Verification asks. Review bodies take no reaction (ADR 0020
invariant 4: GitHub allows none through this API on a review), so there is no `pulls/<n>/reviews`
form.

The guard's own `--selftest` gains five cases: the two allowed forms (`-X POST` on an issue,
`--method=POST` on an inline review comment) and three blocks (`content=heart`, a second field
`-f body=x`, a newline and a second command).

### Security self-check (ops/TICK.md §3 step 2, for a PR with no spec)
- **Owner text (CONSTITUTION 1).** A reaction has no text, so it can't pass as an owner
  instruction; P10 says no script reads one and none counts as a reply. `owner-issues.sh` and
  the scheduler don't read reactions, and this change doesn't touch them. The owner's own
  reactions (the shared account) stay as meaningless to the scheduler as before.
- **Repo scope (CONSTITUTION 2).** Only `repos/jacobdam/jpdf3/`, by exact text.
- **Bypass of the tag rule.** The pattern allows no `body`, `title` or other field, and no
  `--input`, so no text reaches GitHub through it. The content values are two fixed words.
- **Chaining or expansion.** Matched against the raw command with a whitespace class of spaces
  only, so the shell sees one simple command of literal words (the `inert_view` argument of
  `ops/proposals/guard-inert-post-text.md`, which is applied).
- **Crash.** The pattern is linear (no nested quantifier), and a guard crash fails open as
  today (exit 1); the test counts any exit other than the expected 0 or 2 as a failure.
- **What broken guard still passes:** a reaction on the wrong item (right shape, wrong number):
  it is display only, and nothing reads it. A guard that allowed any other shape fails one of
  the test's block cases.
- **Limits:** the 19-digit bound is tested at 19 (allowed) and 20 (blocked).

## Tests (ADR 0014)
`ops/proposals/guard-reactions/test-reactions.py PATH` copies the guard at `PATH` into a fresh
tree (a `.git` directory and `.claude/hooks/guard.py`, under `$SCRATCH` or the system temp
directory), runs it exactly as the PreToolUse hook does (`python3 -I guard.py`, the event as JSON
on stdin, `JPDF_OWNER` removed from the environment) and checks the exit code of each case, then
runs the copy's `--selftest` in that tree:
- **allow (74):** each of the three paths × the three method spellings × the four field flags ×
  `eyes` and `rocket` (72), a 19-digit number, and leading and trailing spaces;
- **block (90):** every near miss of ADR 0020's Verification (another repo, another content
  value, a second field, the field under another name with each flag, `--input <file>` and
  `--input -`, `--method=PATCH` and `DELETE`, an extra `-H`, `--hostname`, a query string, `..`
  and a trailing segment, `pulls/<n>/`), plus a repo-name prefix and suffix, case changes
  (`Eyes`, `-X post`), `-XPOST`, no method, the words reordered, `--field=content=`, `@file`, `--input`, `-H`, `-q` or `--jq` in place of the field flag,
  number 0, a leading zero, 20 digits, a leading slash, a full URL, and every chained, quoted,
  expanded or prefixed form (`;`, `&&`, `||`, `|`, a newline before, after or between commands, CR, tab, `&`, `>`, `#`, quotes,
  `$(...)`, backticks, `$N`, `GH_HOST=`, `env`, `bash -c`, a command before it, two reactions in
  one call); and the existing comment write (`issues/5/comments -f body=x`) stays blocked;
- the guard's `--selftest` passes.

Results on 2026-11-29 (macOS, `/usr/bin/python3` 3.9.6):

| Guard | Result |
|---|---|
| main's `.claude/hooks/guard.py` (c323d13) | 91 passed, 74 failed: every allow case fails (exit 2), every block case and the self-test pass |
| the copy with `guard.diff` applied | 165 passed, 0 failed; its `--selftest` 222/222 in the test's tree |

Hand mutants of the copy's pattern (`mutants.py`, 14 replacements, each a line of its
`MUTANTS` list): `match` or `search` for `fullmatch`, the collapsed
command for the raw one, any number with a leading zero or of any length, any content word, any text after it,
`pulls/<n>` added, `-X DELETE` added, any flag before `content=`, any field, `\s*` for the
leading or the trailing ` *`. 13 are killed; one survives: any `owner/repo` for
`re.escape(REPO)`. It is masked, not missed: the guard's write check above it already blocks a
write whose target doesn't start with `repos/jacobdam/jpdf3/`, so the test's other-repo cases
stay blocked. The pattern names the repo anyway, so it stays correct on its own.

`cargo xtask protected-tests --copy .claude/hooks/guard.py=<the copy>`, the run ADR 0014 asks of a
new proposal, exits with `no entry lists that target`: main's manifest has no entry for
`.claude/hooks/guard.py` yet (#677 adds `rust-lexer-strip-guard`). So the one existing guard
test, `ops/proposals/rust-lexer-strip/test-strip.py` (the one #677 moves), was run by hand
against the copy: `0 failure(s), 112 table checks`, with and without `--skip-time`.

## Apply steps (the owner, one signed commit on main)
1. Before applying, check that the guard didn't change since c323d13:
   `git log --oneline c323d13..origin/main -- .claude/hooks/guard.py` prints nothing (else ask
   for a rebased diff).
2. `git apply ops/proposals/guard-reactions/guard.diff` (the guard blocks `git apply` in agent
   sessions only).
3. `python3 -I .claude/hooks/guard.py --selftest` passes.
4. `git mv ops/proposals/guard-reactions/test-reactions.py ops/protected-tests/guard-reactions/test-reactions.py`
   (the file is committed as 100755, which `git mv` keeps: the runner starts each script
   directly) and append to `ops/protected-tests/manifest.toml`:

   ```toml
   [[entry]]
   name = "guard-reactions"
   script = "guard-reactions/test-reactions.py"
   targets = [".claude/hooks/guard.py"]
   platforms = ["macos"]
   tools = ["python=python3"]
   ```

   (`python=python3`, the form of #677's `rust-lexer-strip-guard` entry: the hook in
   `.claude/settings.json` runs `python3`.)
5. In `xtask/src/protected_tests/tests.rs`, `the_committed_manifest_passes_its_checks` counts the
   committed entries: its assertion `3 + 8` (line 719) becomes `3 + 9` on today's main (`3 + 12` if
   #677's three entries are applied first), and its doc comment's "eight entries" becomes nine
   (or twelve). In
   `specs/tooling/protected-tests.md`, "The entries on main" counts this entry too and names it
   (written by the proposal, not moved from an applied one).
6. ADR 0014 invariant 5: replace this file's `Status:` line with one naming the applying commit
   and the manifest entry `guard-reactions`, and remove `guard-reactions/test-reactions.py` from
   the links above (it moved); `guard.diff` and `mutants.py` stay as records.
7. `cargo nextest run -p xtask --locked` passes, then `cargo xtask protected-tests` on the Mac
   mini (the new entry passes with the rest).

Then the agent's part of #563, filed as #708 (it gets `owner-todo` once this merges, ops/TICK.md §0): the
ops/TICK.md §0 text that tells sessions to add 👀 to a routed item and 🚀 to a handled one with
exactly these commands, and that "picked up" replies stay only for review bodies, which take no
reaction (ADR 0020 Tasks, task 3).

## Risk if it isn't applied
Sessions keep skipping reactions, as today: the owner sees no 👀 on a routed comment and no 🚀
on a handled one, and reads the "picked up" and "done:" replies instead. Nothing breaks; ADR
0020's display layer stays missing.
