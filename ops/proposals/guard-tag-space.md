# Proposal: the guard accepts only ASCII space, tab, CR and LF before the tag (#217)

Status: **applied** by the owner for #792 (#217 part 2), 2026-12-05, in the owner's signed commit
that closes #792: the diff [`guard-tag-space/guard.diff`](guard-tag-space/guard.diff) (against
`.claude/hooks/guard.py` as of main 86937c5) is in `.claude/hooks/guard.py`, which stays as a
record. Proposed for #217 (audit 0005 AS.1, audit 0008 AS.2; `security`, `sev:high`),
2026-12-05.

## Problem
`check_gh_posts` lets the agent post a body when `b.lstrip().startswith(TAG)`
(`.claude/hooks/guard.py`, in the `for b in bodies:` loop). Python's `str.lstrip()` strips
every character `str.isspace()` is true for: Unicode `White_Space` **plus U+001C to U+001F**
(CPython 3.9.6, the hook's `/usr/bin/python3`, and 3.14 print the same 29 code points). The
readers that tell agent text from owner text strip less:

| Reader | Strips before the tag | U+001D, then the tag, reads as |
|---|---|---|
| guard (`str.lstrip()`) | `White_Space` + U+001C–U+001F | agent text (post allowed) |
| `ops/driver/owner-issues.sh` (jq `test("^\\s*" + tag)`) | jq's `\s`, which matches U+0085 and U+2028 but not U+001D (checked with jq on the mini) | **owner text** |
| `cargo xtask next-session` `tagged()` before this PR (Rust `trim_start`) | `White_Space` | **owner text** |
| `.github/workflows/owner-commands.yml` (`contains(body, tag)`) | anything | agent text |

So a body the guard accepts, U+001D followed by the tag and a request, would be listed by
`owner-issues.sh` as an owner instruction and picked by the scheduler (CONSTITUTION 1). The
agent would have to put the separator there itself (for example by quoting hostile text at the
start of a post); ADR 0009 grades the class `sev:high` while it is unproven whether GitHub
keeps a leading U+001D in a stored body (#217's regrade comment).

## What PR #217's work PR already changes (not protected)
`xtask/src/tag.rs` strips exactly the guard's set (`str.isspace()`), and every scheduler and
metrics reader of the tag uses it; the scheduler also drops a `feed.jsonl` line whose body is
tagged by that test, so the feed from the unchanged `owner-issues.sh` no longer reaches a pick
(specs/tooling/next-session.md, *Tagged* and Inputs 1). The hand readers in ops/TICK.md
change too: §1's query for closed owner issues (`gh --jq` is gojq, whose `\s` is only ASCII
space, tab, CR, LF and FF) now names the guard's 29 characters, and §5's owner statement points
to the *Tagged* term. What stays open until this proposal is applied: a session reading
`owner-issues.sh`'s output by hand (ops/TICK.md §1) still sees such a line, and any future
reader that strips less than Python would reopen the hole.

## The change
In the guard, strip only ASCII space, tab, CR and LF:

```
-            if not b.lstrip().startswith(TAG):
+            if not b.lstrip(" \t\r\n").startswith(TAG):
```

plus a three-line comment, and ten `--selftest` cases: three allowed (space and tab, LF, CR LF
before the tag) and seven blocked (U+001D, U+001C, space then U+001F, U+001E, U+000B, U+2028
with `--body=`, U+00A0). Every reader above strips at least these four characters (jq's `\s`,
Rust's `White_Space`, Python's `isspace`), so after the change every body the guard lets
through is agent text to every reader, whichever reader strips more. The guard is the one
place to fix, so `owner-issues.sh` needs no change.

Nothing the agent posts today starts with another character: TICK.md §0 has every post start
with the tag, and sessions write `--body "🤖 jpdf-agent ..."`.

## Test plan
The owner's signed commit applies `guard-tag-space/guard.diff` to `.claude/hooks/guard.py`,
then:
1. `python3 -I .claude/hooks/guard.py --selftest` prints `guard selftest: 233/233 passed`
   (223 on main today plus the ten new cases).
2. `cargo xtask protected-tests` passes; its `rust-lexer-strip-guard` and `guard-reactions`
   entries target the guard, and the change touches neither the lexer nor the reaction pattern.

How it was checked before proposing (a scratch copy of the guard in its own `git init` tree
under `target/scratch/`, with `ops/judge/protected.txt` copied and committed, since the guard's
self-test resolves protected paths from the git root and refuses commits while protected files
are modified): baseline 223/223; patched 233/233 under `/usr/bin/python3` (3.9.6) and
python3.14. Hand mutants, each committed in the scratch tree and run: `b.lstrip()` (today's
code) fails the seven blocked cases; `b` (no strip) and `b.lstrip(" ")` each fail the three
allowed cases.

## Security self-check (ops/TICK.md §3 step 2, for a PR with no spec)
- **Owner text (CONSTITUTION 1).** The change narrows what the guard accepts; no body accepted
  after it was rejected before.
- **Crash or hang.** `str.lstrip` with a fixed four-character argument is linear; a guard
  exception fails open as today.
- **What broken guard still passes:** one that allows a different leading character that every
  reader also strips (U+000C, say): harmless, since the readers agree. One that strips U+001C
  to U+001F fails the blocked cases.

## Risk if not applied
The scheduler side is closed by the xtask change, but the guard still lets the agent post a
body that `owner-issues.sh` lists as an owner instruction, and a session reading that list by
hand (ops/TICK.md §1) could act on it.
