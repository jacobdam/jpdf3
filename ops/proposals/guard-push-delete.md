# Proposal: the guard blocks every spelling of a remote delete or force push (#320)

Status: **proposed** for #320 (found by PR #318's round 1, R1.3; `ops-security`,
`ops-sev:high`), 2026-12-07. Two diffs, one change: apply
[`guard-push-delete/guard.diff`](guard-push-delete/guard.diff) to `.claude/hooks/guard.py` as of
main b2ad437 (last guard change d23217d), or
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

Round 1's reviewer (PR #1020) ran more against a local bare repository, each deleting a ref
under main's guard and under round 1's patch: `git --attr-source HEAD push origin :t/a` (a
global option with a separate value the patch did not skip), a quoted config key
(`git config remote.origin.'push' ...`) then a plain `git push origin`, `git remote add
--mirror=push m <url>` then a plain `git push m`, a brace expansion (`{t/z,:t/b}` as the
refspec), the dashed `"$(git --exec-path)/git-push" origin :t/e`, `GIT push origin :t/d` on
the case-insensitive volume, and on main `\:t/a` as the refspec.

The agent's own commands reach this: a session cleaning up a branch, or a script it writes,
can type any of these, and nothing behind the guard protects work branches or tags (the
ruleset in `ops/rulesets/` covers the default branch only). A deleted branch is recoverable
from a local clone, but a deleted PR branch closes its PR.

## The change
1. `push_blocked(c)` replaces the flag regexes of the push loop. It reads each command segment
   of the collapsed command (split at `;`, `&`, `|` as the old `[^;&|]*` did, but not inside
   quotes (`'…'`, `"…"`, backticks, and `$'…'`, in which a backslash escapes), not after a
   backslash and not inside `$(…)`, whose quotes nest, so a refspec such as
   `HEAD:'refs/heads/a;b'`, a ref name git takes, or `HEAD:$(echo a;echo b)` doesn't cut the
   push off from the words after it) word by word,
   with every quote and backslash removed from each word, as the shell removes them, and a `$`
   right before a quote too (locale and ANSI-C quoting: `$":t/a"` and `$':t/a'` run as `:t/a`),
   then brackets `(){}` and backticks stripped from its ends. A word ending in `git`, in any case
   (`git`, `/usr/bin/git`, `(git`, `"g"it`, `GIT`: git-push runs from `GIT push` on the
   case-insensitive volume), starts a git command, and so does one that ends in `git` once only
   its ends are stripped of quotes, as round 1 and the old regex read it (`'+x'git`); the global options after
   it are skipped, with the value of every option git takes as a separate word: `-C`, `-c`,
   `--git-dir`, `--work-tree`, `--namespace`, `--config-env` and `--attr-source` (git 2.50.1's
   usage and `--attr-source`, checked one by one with `git <option> zz version`), and
   `--super-prefix` (older git; 2.50.1 rejects it). If the next word, in any case, starts with
   `push` and a non-word character or its end (as the old regex's `push\b` read it: `push-x`,
   `push)+x`, whose rest after `push` is read as an argument too), or a word anywhere ends in
   `git-push` (the dashed form, also as an option's value: `"$(git --exec-path)/git-push"`),
   every later word of the segment is a push argument, and it blocks:
   - a long option that is a prefix of `force`, `force-with-lease`, `force-if-includes`,
     `mirror`, `delete` or `prune` (`--dele`, `--mirr`, `--prune`, `--force-with-lease=x`);
     a bare `--` is not;
   - a short-option word holding `f` or `d` (`-f`, `-d`, `-uf`, `-ud`);
   - a word starting with `+` (force) or `:` (an empty source deletes; a bare `:` pushes every
     matching branch).

   A push argument that brace expansion can turn into such a word is blocked too: one holding
   `{` and a `,` or `..` that starts with `-`, `:` or `+`, or in which `{`, `,`, `}` or `..` is
   followed by one of them (zsh, the shell sessions run, expands a range over any characters:
   `{9..:}t/a` runs as `9t/a :t/a`). Brace expansion builds each word from a preamble, one alternative and a
   postscript, so these are the only ways a result can start so: `{t/a,--delete}`,
   `{--prune,origin}`, `{a,{:b,c}}`, `--{,}delete` (runs as `--delete --delete`), `-{,}d`,
   `--de{lete,lete}`, `--de{l..l}ete`, `{a,}:b`, `{Z..+}b`. This over-reads: `t/{a,b}-x` is blocked too.
   A word that still holds `;`, `&` or `|` (after an unclosed quote) is also read piece by
   piece, as the old check read the text before the separator (`--force&&`).

   If the subcommand is `remote` or `clone` (or the word ends in `git-remote` or `git-clone`),
   a later long option that is a prefix of `mirror` (`--mirror`, `--mirror=push`, `--mirr`,
   with quotes inside: `--mi''rror`), or a brace word as above (`{x,--mirror=push}`,
   `--{,}mirror`, `--mi{rror,rror}`), is
   blocked with "a mirror remote or clone is not allowed": `git remote add --mirror=push`
   writes `remote.<name>.mirror` without the dotted key in the command, and a plain `git push`
   to a mirror remote deletes every remote ref the local side lacks. A later word ending in
   `git` starts a new git command there, as after any other subcommand.

   The main/master rule stays as it was, on the old regex, so a global option before `push`
   still passes it (`git -C d push origin x:main`), as on main today; the ruleset on the
   default branch refuses that push. Every command the old flag check
   blocked is still blocked: a differential run of the old check against `push_blocked` on
   600 000 random commands built from 43 words (both `git` spellings, the flags, `+x`, `:x`,
   quotes, brackets, separators, backslash-newlines; three seeds) found none that only the old
   one blocks, on round 1's code and again on this one; before the `push\b` reading was added
   it found 316, all `push-x`-style words.
2. `remote_push_config(inert_c)` blocks a word holding `remote.` followed later in the word by
   `.push` or `.mirror` ending a key, in any case, once quotes and backslashes are removed from
   the word: `git config remote.origin.push ...`, `git config remote.origin.'push' ...`,
   `remote.origin.pu\sh`, `git -c remote.origin.push=...`,
   `GIT_CONFIG_KEY_0=remote.origin.mirror`. Reads are blocked too (`git config --get
   remote.origin.push`), with "reading or setting a remote's push refspec or mirror flag is
   not allowed". It reads the inert view, so a gh post may still name the keys;
   `remote.origin.pushurl` and `remote.pushDefault` pass.
3. 104 `--selftest` cases: 81 blocked (each spelling above, plus `--force-if-includes`,
   `--force-with-lease=`, a quoted `":t/12-x"`, a second refspec, a tag, a subshell (also
   with `--delete)` glued to its bracket), a segment after `;`, a newline between two git
   commands (also after `git remote -v`), upper-case config keys, `git push-x --force` and
   `(git push)+t/12-x` as the old regex read them, one case per entry of the value-option
   set, each with a value that is not git-like (`-c x=y`, `--git-dir d`, `--work-tree d`,
   `--namespace n`, `--super-prefix p/`, `--config-env x=Y`, `--attr-source HEAD`, and `-C
   .claude/worktrees/x`), a brace expansion, `\:t/12-x`, the dashed `git-push` and
   `git-remote`, `GIT push` and `Git Push -f`, `remote add --mirror=push`, `--mirr` and
   `clone --mirror`, a quoted, an escaped and a split-quoted config key, a config read, a flag
   or a `:` part inside a brace word (`{t/12-a,--delete}`, `{t/12-a,-d}`, `{--prune,origin}`,
   `{a,{:t/12-x,b}}`, `remote add {x,--mirror=push}`), quotes or a backslash inside an option
   word (`--mi''rror=push`, `--mirr\or`, `--del''ete`, `--fo""rce`) and inside the command words
   (`"g"it p''ush`), locale and ANSI-C quoting of a `:` refspec, the dashed `git-clone`, `git
   REMOTE`, `'+x'git push` as round 1 and the old regex read it, the brace words `--{,}delete`,
   `-{,}d`, `--de{lete,lete}`, `--de{l..l}ete`, `{t/12-a,}:t/12-x`, `({a,{-d,b}})`,
   `--{,}mirror=push` and `--mi{rror,rror}`, a quoted or escaped `;` or `|` in an earlier
   refspec, a backslash inside single quotes before a quoted `;`, and a force option glued to
   `&&` or `|` after an unclosed quote, two zsh ranges, and a hidden `;` for each new quote form)
   and 23 allowed (the nearest misses: `HEAD:t/12-x`, `src:dst`, an `scp`-style URL with a
   colon, the flags sessions use, `--` before a refspec, `git -C push log -f` and `git log
   push -f`, a `-d` or `:x` after a `;`, `echo git && push --force :x`,
   `remote.origin.pushurl`, `remote.pushdefault`, the key inside a gh post body, a comma
   refspec with no `:` or `+` part, `cat docs/git-push.md :x -f`, `git remote add` and `git
   clone --depth 1` without `--mirror`, `--mirror` after a `;`, the brace words
   `{t/12-a,t/12-b}`, `t/12-{a..c}` and `t/12-x{a,b}`, and `-d :x` after a `;` that follows a
   quoted word or a `$(…)` word); and a timing loop that runs
   both functions on twenty-four 300 kB inputs built from the words they read (0.18 s for the
   slowest on the mini; the limit is 2 s, as for the Codex check).

## What still passes (not a sandbox)
A git alias (`git config alias.p 'push --force'` then `git p`), a variable (`g=push; git $g
-f`, `remote.origin.$k`), any other name or word built at run time (`"$(printf push)"`, an
escape inside ANSI-C quoting such as `$'\x3a'` or `$'\x70ush'`, brace expansion of the command
word or of a global option, a glob that matches `git-push`), `git send-pack` and other tools
outside the words read here, and a push refspec or mirror flag written into `.git/config` with
an editor or a heredoc (`[remote "origin"]` then `push = ...`, which isn't the dotted key).
CONSTITUTION and TICK still forbid all of these; the guard is a first layer.

## Side effects on ordinary commands
The push commands sessions run stay allowed, each a self-test case (`git push -u origin
t/12-x`, `git push origin HEAD:t/12-x`, `git -C .claude/worktrees/x push -u origin
t/12-x`). Text that only describes a push is blocked more often, as the old rule already did
for `--force` or `main`: a commit message or gh post body holding `git push` followed in the
same segment by a word starting with `:` or `+` (or with such a comma part), or a dash word
holding `f` or `d`; a command (outside gh post text) holding a `remote.<name>.push` or
`.mirror` key, read or written; and `git remote` or `git clone` with any `--mirror`, including
the harmless `--mirror=fetch` and a bare mirror clone made only to read. ops/tick/review.md's
post-trigger list names "git push text with force or delete flags, a `+` word, or main"; the
owner's commit may add "a `:` word, a `remote.<name>.push` key, or a mirror remote or clone"
to it (that file is not protected; a session updates it otherwise).

## Test plan
The owner's signed commit applies the diff for the guard on main at that time, then:
1. `python3 -I .claude/hooks/guard.py --selftest` prints `guard selftest: 339/339 passed` on
   today's main (235 plus the 104 new cases), or `416/416 passed` after guard-dequote (312 on
   PR #959 merged with main, plus 104).
2. `cargo xtask protected-tests` passes; its `rust-lexer-strip-guard` and `guard-reactions`
   entries test the guard, and the change touches neither the Rust lexer nor the reaction
   pattern.
3. In a session started after the commit: `git push origin :t/none-x` is blocked with
   "force/delete pushes are not allowed" before git runs.

How it was checked before proposing: scratch copies of the guard, each in its own `git init`
tree under `target/scratch/` with `ops/judge/protected.txt` committed (the self-test resolves
protected paths from the git root). Round 1 (code d659c43): on main's guard, baseline 235/235
and patched 274/274; on PR #959's head (4d22eb7), 310/310 and 349/349; on PR #959 merged with
main, 312/312 and 351/351. Round 2 (code f917928) and round 3 (code 50ed295) ran the same way.
Round 4 (this code), on main b2ad437 (last guard change d23217d) and on PR #959 merged with it
(`git merge-tree`), under `/usr/bin/python3` (3.9.6) and python3.14: patched 336/339 and
413/416; the three failing cases are Codex commit-message cases (`git commit -m 'journal: Codex
ok; ...'` and two more) that fail the same way on the unpatched copy in these trees (232/235,
309/312), so they come from the scratch tree, not the change. Each diff is `diff -u` of its base
and its patched copy. `cargo xtask protected-tests --copy .claude/hooks/guard.py=<the patched
main copy>` passes all 15 entries, `guard-reactions` included.

Hand mutants. Round 1's twenty failed the self-test on all three bases (the `:` or the `+`
prefix dropped; `prune` dropped; exact long names instead of prefixes; `-f`/`-d` only instead
of clusters; the bare `--` guard dropped; no value skip for the global options; global options
not skipped; no stripping of word ends; no segment split; no reset after a non-push git word;
`^git$` instead of `\bgit$`; no `push_blocked` call; `push` read as an exact word, or the rest
of a `push…` word not read; `remote_push_config` on the full command instead of the inert view,
or not called; no lower-casing; no word boundary after the key; `mirror` dropped). On this code,
the twelve of them whose text is unchanged still fail on both bases. "No stripping of word ends"
is now equivalent (quotes are removed from every word, a word's pieces are stripped of
brackets, and the brace test reads the unstripped word) and is replaced by two mutants of the
git-word test. Fifty mutants of this code fail on main's base: each of the value options
dropped from the set but `-C` (seven); no brace test in push words, or in mirror words; the
brace test without its leading-character test, without its edge test, without `}` in the edge, without the range end point (`..`) in the edge,
without sequence expressions (`..`), or without its `{` precondition (five); separators split
inside single quotes, inside double quotes, or after a backslash; a backslash read as an escape
inside single quotes; no reading of a word's pieces; the old plain split; no backslash removal;
no `$` removal; quotes stripped only at word ends; words, or `remote`/`clone`, read
case-sensitively (two); no dashed `git-push`, `git-remote` or `git-clone` (three); no `remote`;
no `clone`; no mirror check; `--mirror` matched exactly instead of as a prefix; the mirror state
swallowing the rest of the segment; the dashed check skipped for option words
(`--exec-path)/git-push`); no quote removal in config keys; the git word read only on the
unquoted word or only on the end-stripped one (two); no `$'…'` quote; no `$(` nesting; no
return to the outer quote at `)`; a split inside `$(…)`; no backtick quote; and seven of round 1's twenty, rewritten
for this code (the `+` or the `:` prefix dropped, exact long names, `^git$`, no `push_blocked`
call, `push` as an exact word, the rest of a `push…` word not read). On the guard-dequote base,
forty-eight fail; two pass there because the flat view already covers them: the git word read
only on the end-stripped word (`"g"it p''ush`) and no reading of a word's pieces (`--force&&`
after an unclosed quote). A differential run of the old check against this code (The change,
point 1) found none that only the old one blocks.

## Security self-check (ops/tick/worker.md step 2, for a PR with no spec)
- **Owner text, tag (CONSTITUTION 1):** unchanged; the change touches no post or tag rule.
- **Protected paths (CONSTITUTION 12):** unchanged.
- **Crash or hang:** both functions read each word a fixed number of times (`str.strip`,
  `str.lower`, `str.split(",")` and `str.find`, and at most four regex calls without nested
  quantifiers per word), so they are linear; the
  self-test times them. A guard exception fails open, as today.
- **What broken guard still passes the self-test:** one that misses a spelling no case names
  (an abbreviation of `force` or `prune`, such as `--for` or `--pru`, is pinned only through
  the prefix rule's `--dele` and `--mirr` cases), one that misses the commands under
  "What still passes" above, and, after guard-dequote, one that reads the git word only on the
  end-stripped word or doesn't read a word's pieces (the flat view covers both there).

## Risk if not applied
A session's own command, or a script it writes, can delete a remote work branch or tag (and
close its PR) with no guard message; ops/TICK.md §0's "the guard blocks remote branch deletes"
stays false for these spellings.
