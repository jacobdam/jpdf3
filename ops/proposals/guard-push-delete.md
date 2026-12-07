# Proposal: the guard blocks every spelling of a remote delete or force push (#320)

Status: **proposed** for #320 (found by PR #318's round 1, R1.3; `ops-security`,
`ops-sev:high`), 2026-12-07. Two diffs, one change: apply
[`guard-push-delete/guard.diff`](guard-push-delete/guard.diff) to `.claude/hooks/guard.py` as of
main 44dd2f0 (last guard change d23217d), or
[`guard-push-delete/guard-after-dequote.diff`](guard-push-delete/guard-after-dequote.diff) once
[guard-dequote](guard-dequote.md) (PR #959) is on main, since that change moves the push check
into `check_text_rules`. Both add and remove the same lines.

## Problem
ops/TICK.md §0 says the guard blocks remote branch deletes. Its push check
(`check_bash`, the `for m in re.finditer(r"\bgit\s+push\b([^;&|]*)", c)` loop) matches only
`git push` written as those two words, and then only the exact flags `-f`, `--force`,
`--force-with-lease`, `--force-if-includes`, `--mirror`, `--delete`, `-d` and a word starting
with `+`. git deletes or forces a remote ref in more ways. Each of these was run on the Mac
mini (git 2.50.1) under main's guard, against a local bare repository in `target/scratch/`
with refs `t/a` to `t/e` and tag `v1`; the guard let every one through and each removed its
ref:

| Command | What git did |
|---|---|
| `git push origin :t/a` | deleted `refs/heads/t/a` (an empty source deletes the destination, #320 itself) |
| `git push --dele origin t/b` | deleted `t/b` (git takes any unique prefix of a long option) |
| `git push -ud origin t/c` | deleted `t/c` (short options combine) |
| `git -c remote.origin.push=:refs/heads/t/d push origin` | deleted `t/d` (a push refspec from config) |

Not run, but from the same parts of git's option and refspec rules: `git -C <dir> push
--force ...` (a global option before `push`, so the regex never matches), `git push --prune
origin 'refs/heads/*:refs/heads/*'` (deletes every remote branch the local side lacks),
`git push origin :` (pushes every matching branch), `git config remote.origin.push ...` or
`remote.origin.mirror true` followed by a plain `git push`, and the same keys through
`--config-env` or the `GIT_CONFIG_COUNT`/`GIT_CONFIG_KEY_n` variables.

The agent's own commands reach this: a session cleaning up a branch, or a script it writes,
can type any of these, and nothing behind the guard protects work branches or tags (the
ruleset in `ops/rulesets/` covers the default branch only). A deleted branch is recoverable
from a local clone, but a deleted PR branch closes its PR.

## The change
1. `push_blocked(c)` replaces the flag regexes of the push loop. It reads each command segment
   of the collapsed command (split at `;`, `&`, `|`, as the old `[^;&|]*` did) word by word,
   with brackets `(){}`, backticks and quotes stripped from each word's ends. A word ending
   in `git` (`git`, `/usr/bin/git`, `(git`) starts a git command; the global options after it
   are skipped, with the value of `-C`, `-c`, `--git-dir`, `--work-tree`, `--namespace`,
   `--super-prefix` and `--config-env` when written as a separate word; if the next word
   starts with `push` and a
   non-word character or its end (as the old regex's `push\b` read it: `push-x`, `push)+x`,
   whose rest after `push` is read as an argument too), every later word of the segment is a
   push argument, and it blocks:
   - a long option that is a prefix of `force`, `force-with-lease`, `force-if-includes`,
     `mirror`, `delete` or `prune` (`--dele`, `--mirr`, `--prune`, `--force-with-lease=x`);
     a bare `--` is not;
   - a short-option word holding `f` or `d` (`-f`, `-d`, `-uf`, `-ud`);
   - a word starting with `+` (force) or `:` (an empty source deletes; a bare `:` pushes every
     matching branch).

   The main/master rule stays as it was, on the old regex. Every command the old flag check
   blocked is still blocked: a differential run of the old check against `push_blocked` on
   600 000 random commands built from 43 words (both `git` spellings, the flags, `+x`, `:x`,
   quotes, brackets, separators, backslash-newlines; three seeds) found none that only the old
   one blocks; before the `push\b` reading was added it found 316, all `push-x`-style words.
2. `remote_push_config(inert_c)` blocks a word holding `remote.` followed later in the word by
   `.push` or `.mirror` ending a key, in any case: `git config remote.origin.push ...`,
   `git -c remote.origin.push=...`, `GIT_CONFIG_KEY_0=remote.origin.mirror`. It reads the
   inert view, so a gh post may still name the keys; `remote.origin.pushurl` and
   `remote.pushDefault` pass.
3. 39 `--selftest` cases: 26 blocked (each spelling above, plus `--force-if-includes`,
   `--force-with-lease=`, a quoted `":t/12-x"`, a second refspec, a tag, a subshell (also
   with `--delete)` glued to its bracket), a segment after `;`, a newline between two git
   commands, upper-case config keys, and `git push-x --force` and `(git push)+t/12-x` as the
   old regex read them) and 13
   allowed (the nearest misses: `HEAD:t/12-x`, `src:dst`, an `scp`-style URL with a colon, the
   flags sessions use, `--` before a refspec, `git -C push log -f` and `git log push -f`,
   a `-d` or `:x` after a `;`, `echo git && push --force :x`, `remote.origin.pushurl`,
   `remote.pushdefault`, and the key inside a gh post body); and a timing loop that runs both
   functions on nine 300 kB inputs built from the words they read (0.04 s for the slowest on
   the mini; the limit is 2 s, as for the Codex check).

## What still passes (not a sandbox)
A git alias (`git config alias.p 'push --force'` then `git p`), a variable (`g=push; git $g
-f`), `git send-pack`, and a push refspec written into `.git/config` with an editor or a heredoc
(`[remote "origin"]` then `push = ...`, which isn't the dotted key). Quoting tricks on the
command word (`"git" push`) pass on main and are caught once guard-dequote's flat view is
applied (it runs the push check on both views). CONSTITUTION and TICK still forbid all of
these; the guard is a first layer.

## Side effects on ordinary commands
The push commands sessions run stay allowed, each a self-test case (`git push -u origin
t/12-x`, `git push origin HEAD:t/12-x`, `git -C .claude/worktrees/x push -u origin
t/12-x`). Text that only describes a push is blocked more often, as the old rule already did
for `--force` or `main`: a commit message or gh post body holding `git push` followed in the
same segment by a word starting with `:` or `+`, or a dash word holding `f` or `d`, and a
command (outside gh post
text) holding a `remote.<name>.push` key. ops/tick/review.md's post-trigger list names
"git push text with force or delete flags, a `+` word, or main"; the owner's commit may add
"a `:` word or a `remote.<name>.push` key" to it (that file is not protected; a session
updates it otherwise).

## Test plan
The owner's signed commit applies the diff for the guard on main at that time, then:
1. `python3 -I .claude/hooks/guard.py --selftest` prints `guard selftest: 274/274 passed` on
   today's main (235 plus the 39 new cases), or `351/351 passed` after guard-dequote (312 on
   PR #959 merged with main, plus 39).
2. `cargo xtask protected-tests` passes; its `rust-lexer-strip-guard` and `guard-reactions`
   entries test the guard, and the change touches neither the Rust lexer nor the reaction
   pattern.
3. In a session started after the commit: `git push origin :t/none-x` is blocked with
   "force/delete pushes are not allowed" before git runs.

How it was checked before proposing: scratch copies of the guard, each in its own `git init`
tree under `target/scratch/` with `ops/judge/protected.txt` committed (the self-test resolves
protected paths from the git root). On main's guard: baseline 235/235, patched 274/274 under
`/usr/bin/python3` (3.9.6) and python3.14. On PR #959's head (4d22eb7): baseline 310/310,
patched 349/349; on PR #959 merged with main (`git merge-tree`): baseline 312/312, patched
351/351 under both interpreters, and the diff from that file is line for line the
`guard-after-dequote.diff` change. `cargo xtask protected-tests --copy
.claude/hooks/guard.py=<the patched copy>` passes. Twenty hand mutants, each run on all
three bases, fail the self-test: the `:` or the `+` prefix dropped; `prune` dropped; exact long
names instead of prefixes; `-f`/`-d` only instead of clusters; the bare `--` guard dropped;
no value skip for the global options; global options not skipped; no stripping of word ends;
no segment split; no reset after a non-push git word; `^git$` instead of `\bgit$`; no
`push_blocked` call; `push` read as an exact word, or the rest of a `push…` word not read;
`remote_push_config` on the full command instead of the inert view, or not called; no
lower-casing; no word boundary after the key; `mirror` dropped.

## Security self-check (ops/tick/worker.md step 2, for a PR with no spec)
- **Owner text, tag (CONSTITUTION 1):** unchanged; the change touches no post or tag rule.
- **Protected paths (CONSTITUTION 12):** unchanged.
- **Crash or hang:** both functions read each word a fixed number of times (`str.strip`,
  `str.find`, one regex without nested quantifiers per word), so they are linear; the
  self-test times them. A guard exception fails open, as today.
- **What broken guard still passes the self-test:** one that misses a spelling no case names
  (an abbreviation of `force` or `prune`, such as `--for` or `--pru`, is pinned only through
  the prefix rule's `--dele` and `--mirr` cases), and one that misses the commands under
  "What still passes" above.

## Risk if not applied
A session's own command, or a script it writes, can delete a remote work branch or tag (and
close its PR) with no guard message; ops/TICK.md §0's "the guard blocks remote branch deletes"
stays false for these spellings.
