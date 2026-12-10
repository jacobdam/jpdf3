# Proposal: the guard's git push rule reads only plain words (ADR 0041 task 1, #1033)

Status: **applied** by the owner for #1033 (#1228), 2026-12-10, in one signed commit: `guard.diff`
as is (on main after #1168's and #1100's guard applies, with offsets; self-test 575/575), with the
ops/TICK.md §0 and ops/tick/review.md texts below. Proposed for #1033 (ADR 0041 task 1, design issue #1021; the gaps are #320's,
`ops-security`, `ops-sev:high`), 2026-12-09. One diff:
[`guard-push-delete/guard.diff`](guard-push-delete/guard.diff), against `.claude/hooks/guard.py`
as of main 0022839 (last guard change ec7992d, the applied guard-dequote: #853 is closed, so the
diff is on main's guard, not on PR #959's). Hand mutants:
[`guard-push-delete/mutants.py`](guard-push-delete/mutants.py); the differential run:
[`guard-push-delete/diff_run.py`](guard-push-delete/diff_run.py). It replaces PR #1020's
proposal of the same name, which was closed unmerged and escalated to ADR 0041.

## Problem
ops/TICK.md §0 says the guard blocks remote branch deletes. Its push check (`check_text_rules`,
the loop over `\bgit\s+push\b([^;&|]*)`) matches `git push` only as those two words, and then
only a fixed flag list. PR #1020 measured on the Mac mini (git 2.50.1, a local bare repository
under `target/scratch/`) four commands that main's guard lets through, each deleting its ref:

| Command | What git did |
|---|---|
| `git push origin :t/a` | deleted `refs/heads/t/a` (an empty source deletes the destination, #320 itself) |
| `git push --dele origin t/b` | deleted `t/b` (git takes any unique prefix of a long option) |
| `git push -ud origin t/c` | deleted `t/c` (short options combine) |
| `git -c remote.origin.push=:refs/heads/t/d push origin` | deleted `t/d` (a push refspec from config) |

Its five review rounds reproduced 19 more (ADR 0041, The problem class), and showed that a rule
which models how the shell builds words passes every input on which its model and the shell
disagree. ADR 0041 decides the rule instead: a command that names a push and holds any shell
construct is blocked whole, and only a command of plain words is read, word by word.

## The change
The diff adds `check_push`, `push_view` and `push_word` (about 75 lines with comments), calls
them from `check_bash` right after `check_gh_posts`, and removes the force/delete half of the old
loop in `check_text_rules`. By ADR 0041 clause:

1. **Trigger.** `push_view(cmd, texts)` is the raw command with only the title and body of a
   single plain tagged gh post removed: the occurrences `strip_inert_text` replaces for
   `inert_view`, removed outright (a new `placeholder` argument, `"''"` by default, so
   `inert_view` is unchanged), and only when the result with `''` placeholders is exactly
   `inert_view`'s text and is one plain gh post (`_SINGLE_GH_POST`). Nothing is collapsed.
   With more than `PUSH_MAX_TEXTS` (4) titles and bodies nothing is removed and the view is the
   whole command (each removal is a pass over the command; a post has at most a title and a
   body), which only over-reads.
   `check_push` removes each backslash-newline, then every character but ASCII letters, digits,
   ASCII whitespace, `.` and `-`, lowercases the rest, and fires when it holds `push`,
   `send-pack`, `mirror` or `remote.` (`PUSH_TRIGGERS`).
2. **Plain or blocked.** On a command it fires on, every character of the view must be in
   `PUSH_PLAIN`: ASCII letters, digits, the space and `. _ / @ = + : -`. The first other one
   blocks, named in the message.
3. **Every plain word is read.** The view, lowercased, split at spaces; each word goes to
   `push_word`, with no subcommand position, value-skip list or `git` anchor. It blocks a word
   that starts with `+`, `:` or `=`; a long option whose name (before any `=`) is a non-empty
   prefix of `delete`, `force`, `force-with-lease`, `force-if-includes`, `mirror` or `prune`
   (`PUSH_LONG`); a word of one `-` and more characters holding `d` or `f`; a word holding
   `alias.` or forty `0`s in a row; a word holding `remote.` and, after it, `.push` or
   `.mirror`. The main/master check stays on the old regex, unchanged.
4. **Over-read only, bounded, fail-closed.** Every separator, quote and escape is outside the
   plain set, and clause 1's removal only joins text, so a blocked command stays blocked with
   text before or after it, a word requoted or a character escaped (ADR 0038 clause 1). The
   rule's own work is a bounded number of linear passes over the text (a few per removed text,
   with at most four texts, and a few more over the view), with no file-system call. It reads the
   titles and bodies that `check_gh_posts` returns, whose `shlex.split` takes time quadratic in
   the longest quoted text (PR #1225 R1.2), so before that call a command longer than
   `PUSH_RAW_CAP` (100 000 characters) whose raw text fires the trigger blocks whole, gh text
   and all: review posts are split at 60 000 characters (ops/tick/review.md), and at the raw cap
   the self-test times the whole check under 2 s. A command it fires on whose view is longer
   than `PUSH_CAP` (4096 characters) blocks: the pushes sessions run are under 100, and a gh
   post's title and body don't count there. `check_bash` turns any exception inside the rule,
   or inside `check_gh_posts` now that it runs within the rule's `try`, into a block (the rest
   of the guard still fails open, as today).

One existing self-test assertion changes: `git push -u origin "t/182-x"` (#182's quoted branch,
which the old rule had to read through) was allowed and is now blocked, by clause 2: the rule no
longer reads quotes. Every other existing case keeps its expectation.

## Self-test cases (ADR 0041 Enforcement 2)
`push_cases()` adds 186 cases to `--selftest`, 168 blocked and 18 allowed, and the self-test
adds 22 checks of the view, the caps, the timing and the exception path: 312 + 208 = 520.

- **Each closed list, one case per entry:** a trigger case per entry, each the command's only
  trigger (`git send-pack origin :t/12-x`, `git clone --mirror u d`,
  `git config remote.origin.url 'u'`); a long option per entry, plus the prefixes `--dele`,
  `--f`, `--pru`, `--mirr`, a `=value` and `--FORCE`; `-d`, `-f`, `-ud`, `-uf`, `-uF`, `-D`;
  `+t/12-x`, `:t/12-x`, a bare `:`, `=git`; `alias.` at the start of a word and inside one
  (`--config-env=alias.p=E`); 40 and 64 zeros before `:t/12-x`, and 40 inside a word;
  `.push` and `.mirror` after `remote.`, also as `remote.origin.pushurl` and through
  `GIT_CONFIG_KEY_0`.
- **Each character outside the plain set:** the 24 printable ones (one space-split string), the
  32 control characters and DEL built with `chr()`, and three outside ASCII (U+00E9, U+00A0,
  U+2028), each in `git push -u origin t/12<char>x`.
- **Clause 1's cleaning and both lowercasings:** `git pu''sh origin :t/12-x`, `git pu` +
  backslash-newline + `sh origin :t/12-x`, `GIT PUSH origin :t/12-x` (none holds a trigger
  entry literally), `git -c REMOTE.origin.MIRROR=true push origin`; and a plain push with a
  backslash-newline before its branch, which clause 1 removes but clause 2 still reads.
- **No anchor:** `../g push origin :t/12-x`, `git --attr-source x push origin :t/12-x`.
- **PR #1020's measurement and every finding of its ledger** (R1.1 to R5.3), each as the round
  reproduced it: all 59 are blocked, so none goes on the residual list. So are three of PR
  #1020's own residual entries that clause 2 now catches (`git config alias.p 'push --force'`,
  `g=push; git $g -f`, a `$(printf push)` command word).
- **Chains and posts:** the plain session push with `2>&1`, a pipe or `ls &&` before it, blocked;
  a tagged post followed by a newline and `ls`, and one chained to a push, blocked.
- **Nearest misses, allowed:** `git push -u origin t/12-x`,
  `git -C .claude/worktrees/x push origin HEAD:t/12-x`, `git push origin HEAD:t/12-x`,
  `--porcelain --follow-tags` (long options that start with `p` and `f` but prefix no entry),
  `--` alone, 39 zeros then `1`, `remote.origin.url`, `remote.pushdefault`,
  `git clone --depth 1`, a branch named `t/12-x-mirror-delete`, `--git-dir=.git`; three single
  plain tagged posts whose title or body names a forced push, a `remote.<name>.push` key or a
  quoted title, one with `--head t/12-push-x` (the removed text is removed, not left as `''`,
  which clause 2 would block); and three commands with no trigger entry
  (`git fetch --prune origin 'x'`, `git branch -D t/12-x`, `ls ops/proposals/guard-pu*`), and
  `echo` with a word of `PUSH_CAP` characters (the cap covers only commands the rule fires on).
- **Checks:** `push_view` removes a single post's body, keeps the whole command when a newline
  and `ls` follow, keeps it when it holds a NUL, and keeps it when the post has five texts; a
  plain push of exactly `PUSH_CAP`
  characters passes and one character more blocks; a 300 kB command with `push` at its end
  blocks; four timing units under 2 s each (a plain command at the cap, the same failing
  clause 2 at its last character, `push ` repeated to the cap, and 400 kB of
  `p`-backslash-newline-`u` ending in `sh`); `check_bash` blocks a gh post with 48 000 bodies
  and a push after it, within 2 s (PR #1225 R1.2's input); a single plain post naming a push
  whose command is exactly `PUSH_RAW_CAP` characters passes and one character more blocks, each
  within 2 s, and a post with a 1.3 MB body and a delete push after it blocks within 2 s
  (round 2's input); `check_bash` blocks when `push_word` raises.

ADR 0038 task 1's variant generator is not on main (PR #1187 is a draft), so the requoted and
wrapped forms are pinned only by the cases above.

## Differential run against the old check
`diff_run.py` builds random commands of 1 to 9 words joined by spaces or separators (`;`,
`&&`, `|`, `&`, a newline, a backslash-newline, a tab), from 52 words both rules read: `git` in
six spellings and `push` in five, `git push` as one word in three forms and with `--force`, every
old flag, `+x`, `:x`, quotes, brackets, `$(x)`, backticks, braces, `-C d`; one in ten is wrapped
as the body of a single tagged gh post. On four seeds of 200 000 commands each (rerun on seed 1
after round 1's fixes, the same counts), it found no command that only
the old check blocks except that post body (2139, 2172, 2182 and 2163), which ADR 0041
Verification expects: the old check read the whole command, and the new rule doesn't read a
single post's body (clause 1). About 19 800 per seed both block, and about 91 500 only the new
rule.

## Hand mutants (ADR 0041 Verification)
`mutants.py` writes 105 mutants of the patched guard and runs the self-test on each; 104 fail
it.
They are: each of the 60 characters above admitted to the plain set; each trigger entry
dropped (4); each long-option entry dropped (6); whitespace collapsed before clause 2; the trigger
tested on the raw text; backslash-newlines kept; the trigger or the words not lowercased (2);
clause 3 started at a `git` word, or after a `push` word; a value-skip list for git's global
options; the `+`, `:` or `=` start test dropped (3); `d` or `f` dropped from the short-option
test (2); exact long names instead of prefixes; `alias.` dropped; the zeros dropped, or 41 of
them; `.push` or `.mirror` dropped (2); the cap off by one either way, or dropped (3); no post
removal; the `''` placeholder left in the view; the post removed when only one of its two
conditions holds; the exception path failing open; `check_push` not called; no bound on the
number of removed texts; clause 2 run over the text with backslash-newlines removed; `alias.` or
the zeros tested only at a word's start (2); the cap tested before the trigger; no raw cap, or
the raw cap off by one either way (3). The survivor drops
`force` from `PUSH_LONG` and is equivalent: every prefix of `force` is a prefix of
`force-with-lease`, so no input tells them apart. The entry stays, as ADR 0041 lists it.

## What still passes (ADR 0041 clause 5 kinds only)
The guard is a first layer; CONSTITUTION and ops/TICK.md forbid all of these.

1. **A trigger entry built at run time** from text that doesn't hold it after clause 1's removal:
   a variable (`x=pu; git ${x}sh origin :t/a`), two substitutions
   (`git $(echo pu)$(echo sh) origin :t/a`), an escape sequence in ANSI-C quoting (an escaped
   `p` in hex, then `ush`), a range that adds letters (`git pu{s..s}h origin :t/a`), a glob
   (`git-pu?h origin :t/a`), a git alias whose value comes from a variable set in an earlier
   call (`--config-env=alias.p=E` with no trigger entry in the command), and git's own command
   autocorrection, which builds `push` from a misspelled subcommand
   (`git -c help.autocorrect=immediate psuh origin` with a delete option, reproduced by PR #1225
   R1.1; also through `help.autocorrect` in a config file). The cleaned text holds no entry, so the
   rule never fires; each of these passes the patched copy.
2. **A shell alias or function**, or **a git alias in a config file** (one set in the command,
   `alias.`, is blocked).
3. **A script or an interpreter's code run from a file** (`sh target/scratch/p.sh`,
   `python3 x.py`) whose command line names no trigger entry.
4. **A tool outside the rule's closed list:** a config file written by another tool or an editor
   (the Write or Edit tool writing a `[remote "origin"]` section with a `push` or `mirror`
   line into `.git/config`, `git config -e`); a program that pushes by itself (a git hook, a
   build script); and gh's own ref writes: a `gh api` call that deletes, renames or
   force-updates a ref in any spelling, `gh pr close` with `-d` in any argument order, a gh
   alias. Of those the guard stops only a `gh api` write whose plain path holds `/git/`; until
   ADR 0041 task 2's ruleset (#1034) is applied, nothing refuses the rest on the server.

A reproduced remote ref write that clauses 1 to 3 should block, or that isn't on this list, is a
defect of the rule (P26).

## False positives it adds (ADR 0041 Consequences)
Every command whose cleaned text holds a trigger entry falls under clause 2, including a path,
branch or worktree name holding one. For example, each blocked by the patched copy:
`sed -n 1,40p ops/proposals/guard-push-delete.md` (the comma),
`ls .claude/worktrees/1033-push-rule 2>/dev/null`, `gh pr view t/12-push-x --json
state,mergeable`, `pushd x && ls` (a plain `pushd x` passes); a push with `2>&1`, a pipe or
`&&`; `git push -u origin "t/12-x"`; `git commit -m "push x"`; a quoted search
(`grep -rn "git push" ops`);
a heredoc or interpreter command that mentions one; an `ai-review` status whose quoted
description names a push; a gh command other than a single plain tagged post that names one
(`--jq '.pushed_at'`). Clause 3 adds plain commands that hold a trigger entry and a delete- or
force-like word: `git branch -D t/12-push-x`, `rm -rf .claude/worktrees/push-x`,
`git worktree remove --force .claude/worktrees/push-x`, `git fetch --prune` in a command naming a
push, `git config --get remote.origin.pushurl`. Sessions split the call, rename a scratch path,
write the message to a file, or use the Grep tool. Each is listed, not fixed by reading the shell
(P26). The raw cap (clause 4 above) adds one more: a single plain tagged gh post longer than
`PUSH_RAW_CAP` (100 000 characters, title and body included) whose text names a push blocks,
though clause 1 doesn't read its body. GitHub refuses a comment body over 65 536 characters and
ops/tick/review.md splits posts at 60 000, so no post a session can make reaches it.

## For the owner's apply PR (ADR 0041, Requirements on future callers)
So the rule lands with the text sessions load (P17), the apply commit also changes two files that
are not protected.

**ops/TICK.md §0, the guard bullet**, becomes:

> - **The guard blocks** force pushes (never rebase a pushed branch; `git merge origin/main`),
>   remote branch deletes, and any Bash call with a GitHub CLI write it can't parse (heredocs,
>   chains). Write files with Write/Edit; run each CLI write as its own single command. A Bash
>   call whose text names `push`, `send-pack`, `mirror` or `remote.` (in any case, also inside a
>   path, a branch name or quotes; a single plain tagged gh post's title and body don't count,
>   up to 100 000 characters for the whole command)
>   may hold only letters, digits, spaces and `. _ / @ = + : -`, and no word starting with `+`,
>   `:` or `=`, no `--` option that is a prefix of `delete`, `force…`, `mirror` or `prune`, and no
>   `-` word holding `d` or `f` (ADR 0041). So push in a Bash call of its own, as plain words:
>   `git push -u origin t/<n>-<slug>`, with no `2>&1`, pipe, `&&` or quotes; write a commit
>   message that names a push or a mirror with `git commit -F <file>`; search for push text with
>   the Grep tool or an unquoted plain word.

**ops/tick/review.md**, the list of post text that trips the guard: the line
"git push text with force or delete flags, a `+` word, or main; `-R <other repo>`;" becomes

> - in a post that is not a single plain one (chained, or with another quoted argument), any
>   text naming `push`, `send-pack`, `mirror` or `remote.` (through quotes and in any case),
>   since the whole command must then be plain words (ADR 0041); in any post, git push text
>   naming main; `-R <other repo>`;

## Test plan
The owner's signed commit applies `guard-push-delete/guard.diff` to `.claude/hooks/guard.py`
and the two texts above, then:

1. `python3 -I .claude/hooks/guard.py --selftest` prints `guard selftest: 520/520 passed` on main
   0022839 (312 before).
2. `cargo xtask protected-tests` passes; its `guard-reactions` entry runs the self-test, and
   `rust-lexer-strip-guard` tests the guard's Rust lexer, which the change doesn't touch.
3. In a session started after the commit: `git push origin :t/none-x` is blocked with "force,
   delete and mirror pushes are not allowed" before git runs, and
   `git push origin t/none-x 2>&1` with "may hold only plain words".
4. Optional, from the proposal's directory set up as `mutants.py` says: `python3 -I mutants.py`
   reports 104 of 105 killed, and `python3 -I diff_run.py 1 200000` reports 0 "only old
   otherwise".

How it was checked before proposing: a copy of main's guard with the diff applied (written with
Python, as the session guard blocks `git apply`, `patch` and `cp` of it), in a `git init` tree
under `target/scratch/` with `ops/judge/protected.txt` committed; main's unpatched copy in a
second tree gives 312/312. The patched copy gives 520/520 under `/usr/bin/python3` (3.9.6) and
python3.14. `cargo xtask protected-tests --copy .claude/hooks/guard.py=<the patched copy>`
passes all 17 entries. The guard diff is `diff -u` of main's file and the patched copy.

## Security self-check (ops/tick/worker.md step 2, for a PR with no spec)
- **Owner text, tag (CONSTITUTION 1):** unchanged; `check_gh_posts` runs first and still
  rejects an untagged post, and the push rule removes only a tagged single post's title and
  body, the texts `inert_view` already removes.
- **Protected paths (CONSTITUTION 12):** unchanged; this PR edits only `ops/proposals/`.
- **Crash or hang:** the rule's own work is a bounded number of linear passes (the post
  removal for at most four texts, `str.replace`, a generator over the characters, `in` over four
  entries, `str.split`, and per word `str.find` and `startswith`); above the cap it stops after
  the trigger pass. `check_gh_posts`, which it waits on, is quadratic in the longest quoted text,
  so a command naming a push over `PUSH_RAW_CAP` blocks before it runs. An exception blocks.
- **What broken guard still passes the self-test:** one that misses a spelling no case names
  (the equivalent `force` entry above), one that misses everything on the residual list, and a
  plain-set character the shell expands in a way no case shows (ADR 0041, What still passes).

## Risk if not applied
A session's own command, or a script it writes, can delete or force-update a remote work branch
or tag (closing its PR) in the spellings above, with no guard message; ops/TICK.md §0's "the
guard blocks remote branch deletes" stays false for them.
