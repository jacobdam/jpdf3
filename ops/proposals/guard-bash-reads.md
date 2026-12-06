# Proposal: the guard reads Bash commands for credential paths and recursive reads of the corpus (#960)

Status: proposed for #960 (owner issue; `ops-security`, `ops-sev:high`), 2026-12-07. One diff,
[`guard-bash-reads/guard.diff`](guard-bash-reads/guard.diff), for `.claude/hooks/guard.py`
(protected, CONSTITUTION 12). It applies on top of PR #959 (the owner's apply of
`guard-dequote`, head 4d22eb7) merged with main d23217d: that merge is clean
(`git merge-tree` f7aa946), and the diff's base is its `guard.py`. Apply #959 first.
`.claude/settings.json` needs no change.

## 1. What a live session allows (measured)
Measured on 2026-12-06 from this session: a driver session (`claude -p --permission-mode auto`,
Claude Code 2.1.330, this repository's `.claude/settings.json` and main's guard). Every path
named below is a file or directory that **does not exist** (`jpdf-960-canary-none`), or the
command had an `--include`/`-g` filter that matches no file name, so no command read a
credential or the sealed manifest whatever the permission layer decided. Claude Code's Read
deny rules are `Read(~/.ssh/**)`, `Read(~/.config/gh/**)`, `Read(~/.codex/**)` and
`Read(./ops/judge/corpus/exam.tsv)`.

| Command | Result |
|---|---|
| `cat ~/.ssh/<canary>`, `head ~/.config/gh/<canary>`, `grep x ~/.ssh/<canary>`, `cat ~/.codex/<canary>` | denied by Claude Code ("Permission to use Bash … has been denied") |
| `cat $HOME/.ssh/<canary>`, `cat /Users/<user>/.ssh/<canary>`, ``cat ~/.s''sh/<canary>`` | denied |
| `cd ~/.ssh && cat <canary>` | denied ("blocked by a deny rule": Claude Code follows the `cd`) |
| `grep -r --include=<none> <word> ~/.ssh`, `find ~/.ssh -name <none>` | denied |
| `python3 -I -c "print(open('/Users/<user>/.ssh/<canary>').read())"` | **allowed**: the file was opened (`FileNotFoundError`) |
| `grep -rl --include=<none> <word> ~` (a root that contains `~/.ssh`) | **allowed** (exit 1) |
| `grep -rl --include=<none> <word> ~/.config` | denied by the auto mode classifier ("Undermining Oversight"), not by a rule: a model's judgement, not a guarantee |
| `grep -rl --include=<none> <word> .` from the worktree root | **allowed**; without the filter it reads `ops/judge/corpus/exam.tsv` |
| `grep -rl --include=<none> <word> ops/judge/corpus` | **allowed** |
| `rg -l -g <none> <word> .` (in a session `rg` is a shell function that runs Claude Code's bundled ripgrep) | **allowed** |
| `git grep -l <word> -- <none>` | **allowed**; without the pathspec it searches the tracked manifest |

So for credentials the permission layer is stronger than the guard (it follows `cd` and
dequotes), and the open cases are a path inside an interpreter's code and a recursive search
from a directory that contains a credential directory. For the sealed manifest the deny rule
names one path relative to the project directory (the main checkout; a worktree's copy is not
that path), and nothing stops a recursive search that reaches it: the guard blocks only
commands whose text contains `exam.tsv`.

The issue's own measurement (main's guard fed directly, no `JPDF_OWNER`) is unchanged: the
guard passes `cat ~/.ssh/id_ed25519`, `grep x ~/.ssh/config`, `head ~/.config/gh/hosts.yml`,
`grep -r WORD .` and `rg WORD`.

## 2. Why the guard, and what the sandbox should take
The sandbox (AUTOMATION.md §6.6) is the right layer for reads in general: it would see every
`open()`, whatever program makes it. It is not enabled (§6.6: it breaks `.git/worktrees`, `gh`
and `xcodebuild` until the pilot), so today the guard and the deny rules are the only layers.
The guard change below costs one hook-time parse and closes the cases a careless or injected
session would type; what it can't see (section 4) stays for the sandbox. When the sandbox is
enabled, its read deny list should hold `~/.ssh`, `~/.config/gh`, `~/.codex` and
`ops/judge/corpus/exam.tsv` in every checkout, so these text rules become a second layer.

## 3. The change
All in `check_bash`, after the existing text rules, the gh post rules and the Codex check.

**a. Credential paths named anywhere.** `check_secret_words` runs on the inert view and its flat
view (quotes and backslashes removed, as #182 does for the text rules) and blocks a command
that names, in any letter case:
- a path component `.ssh`, `.codex` or `.config/gh` (the character before the dot and after the
  name is not a letter, digit, `_`, `.` or `-`, so `~/.sshx`, `~/.ssh-notes`, `x.ssh`,
  `~/.codex-review-notes`, `~/.codex.json` and `~/.config/gh-x` pass);
- the home's `.config` itself (`~/.config`, `$HOME/.config`, `${HOME}/.config` or the home's
  literal path, alone or with a trailing `/`), from which `gh/` is a relative path
  (`cd ~/.config && cat gh/hosts.yml`); `~/.config/git` passes.

The inert view drops the text of a single plain tagged gh post, so a comment that names `~/.ssh`
can still be posted; a commit message or any other quoted text that names one is blocked (write
`ssh directory`). This also covers an interpreter (`python3 -c "open('…/.ssh/…')"`), which
the permission layer let through.

**b. The reads of each simple command** (`check_bash_reads`), skipped when the inert view
stripped a post (then the command is one plain gh post, which reads nothing). The command is
split into simple commands with `shlex` (quotes removed; cut at `;`, `&`, `|`, `(`, `)`,
backquote and newlines the shell reads as operators; a redirection's target word dropped). Before `shlex` runs, a one-pass scan replaces each of those characters that the shell
reads literally with a private-use stand-in, restored in the words: one inside quotes or after
a backslash (so `grep -rn ';' crates` stays one search, and `grep -r x crates '|' ops` reads
`ops` as a root), and the parentheses and `|` alternatives of a zsh glob group, `(...)` with no space
inside that touches a word character (`corpus/(e)*`, `(o)ps/…`; not `$(`, `<(`, `$((` or `(cd x)`), which
the glob tests read as `*`. A command `shlex` can't read (an open quote, such as an apostrophe
in a heredoc body), or whose quoting the scan doesn't follow (`$'...'`; a `$(` or backquote inside
double quotes, where quotes start a new context; a heredoc, whose body's quotes are not quotes;
a `#` that starts a word, a comment the shell skips quotes in), is split the coarse way: at
those characters wherever they are, words by whitespace, quotes removed, each separator kept,
an `&&` read as one only when no backslash, quote or `#` comes before it on its line, and the
whole split made twice, with backslash-newlines joined and as written (a comment ends at its
newline). A word Python can't read (a reversed range `[z-a]` that `fnmatch` can't compile on
Python 3.9, which the hook runs; a `~user` name with a NUL or a lone surrogate) blocks the
command instead of failing open. Directories: `cd`, `pushd` and `popd` are followed. A `cd`
keeps its result alone only for the next command joined by `&&`; after any other separator
(`;`, a newline, `|`, `||`, `&`,
a subshell's parentheses), where it may have failed or not lasted, every directory the command
reached so far stays possible and each search is checked from each of them; `popd`, `cd -` and
`$OLDPWD` bring them all back, plus `/` for the directory before the command. A bare `cd` is
the home. A command may reach at most 8 directories, each at most 1024 characters (PATH_MAX on
macOS); more is blocked. Words starting `~`, `$HOME`, `${HOME}` or `~user` are the home (or that
user's), `~+`, `$PWD`, `${PWD}` the current directory, and `~-`, `$OLDPWD`, `${OLDPWD}` (with
anything after them) are read as `/`. A command with a word naming `CDPATH` or zsh's `cdpath`, in any case, alone or
as an assignment (`CDPATH=…`, `cdpath+=…`, `CDPATH[0]=…`, `export CDPATH=…`,
`set -A cdpath …`, `read CDPATH`),
is blocked, since it changes where a relative `cd` goes. An `eval` runs in the shell itself, so the directories
its words reach join the command's. At most 1024 path checks (a search root, or a glob word
from one directory) are made per event; more is blocked, which bounds the work whatever the
directories' lengths. It skips leading `NAME=value` words, the shell keywords `if`, `then`,
`else`, `elif`, `while`, `until`, `do`, `{`, `}`, `!`, `fi` and `done`, and the wrappers `sudo`,
`env`, `command`, `nohup`, `time`, `nice`, `xargs`, `exec`, `builtin`, `timeout`, `caffeinate`,
`stdbuf` and zsh's `noglob`, `nocorrect`, `-` and `repeat` (it resumes at the first later word naming a search tool, a shell, `git`, `find`,
`eval`, `cd`, `pushd` or `popd`), and reads the script of `bash`/`sh`/`zsh`/`dash`/`ksh -c` and the words of `eval`, down to 4
levels. A `$( )` or backquote is read as its commands: unquoted, `shlex` cuts at it; inside
double quotes, the coarse split does. Text in single quotes is literal to the shell and is
not read as commands. It blocks:
- **a recursive search** whose root reaches a credential directory (the same `_reaches` and
  `_canon` test as the Grep tool rule of #182, so `~`, `/`, the home's parent, a symlink to
  `~/.ssh` and the `/System/Volumes/Data` spelling count) or lies at or inside a corpus
  directory; or whose root contains a corpus directory (the working tree's, or one at
  `<root>/ops/judge/corpus`, `<root>/judge/corpus` or `<root>/corpus`, the same
  `_corpus_dirs` as the Grep rule) unless the command's own filters leave the corpus out.
  The searches and their roots:
  - `grep`, `egrep`, `fgrep` with `-r`, `-R`, `--recursive`, `--dereference-recursive`,
    `-d recurse` or `--directories=recurse`: the operands after the pattern (none: `.`). Left
    out by `--exclude-dir=G` when `G` matches `corpus` (grep matches the directory's name), by
    `--exclude=G` when `G` matches `exam.tsv`, or by `--include` filters none of which can
    select the manifest or a directory above it;
  - `rg`, `ag`, `ack`: the operands after the pattern (none: `.`). `rg --files` and its help
    and version options read nothing. `rg` is left out by positive `-g`/`--glob`/`--iglob`
    filters none of which can select the manifest, by a negated glob `!corpus`, `!**/corpus`,
    `!corpus/**` (any depth) or `!G` with `G` matching `exam.tsv` and no `/`, or by `-t` types
    all in a list without `.tsv` (`rust`, `py`, `md`, `toml`, `json`, …) and no `--type-add`;
    none of these credits a positive glob that can select the manifest. `ag` and `ack` get no
    credit: narrow the path;
  - `git [-C dir] grep`: its pathspecs after `--` (without `--`, the operands that exist as
    paths or start with `:`); none, or a glob pathspec, adds the directory it runs from (git
    searches the tree there, revisions included). Left out by an exclusion `:!X`, `:^X` or
    `:(exclude)X` that names the corpus or a directory above it, or matches its manifest path
    (`:!*.tsv`), or by glob pathspecs none of which matches the manifest path; `:/` and
    `:(top)` are taken from the tree's root;
  - `find` with `-exec`, `-execdir`, `-ok` or `-okdir`, or in a command that also runs `xargs`:
    its roots (BSD's `-f path` ones, and the words before the first one starting with `-`, `(`
    or `!`; none: `.`), with no credit;

  A search with more than 64 distinct roots is blocked (each root costs a `realpath` and a
  walk to `.git`; no session needs that many). The message names the fixes:
  `grep --exclude-dir=corpus`, `rg -g '!corpus'`, `git grep … -- ':!ops/judge/corpus'`, or a
  narrower path.
- **a glob that can expand to the manifest**, in any word of any command (`cat
  ops/judge/corpus/*`, `cat ops/judge/corp*/*`, `cat o*/j*/c*/e*`, `cat ops/**/e*`): a glob
  whose fixed head lies at or inside a corpus path, or whose segments match the manifest's path
  from that head (`**` as a whole segment matches any number of segments), or that contains a
  brace bash expands (`{a,b}`, `{1..3}`) while its head reaches a corpus. `cat ops/*.md`,
  `cat ops/*`, `ls ops/judge/corpus` and `cat ops/judge/corpus/smoke.tsv` pass.
- **a glob that can expand to a credential directory or into one** (`~/.ss?/id_ed25519`,
  `~/.s[s]h/…`, `~/.co*/auth.json`, `~/.config/g?/hosts.yml`, `~/**/id_rsa`): its fixed head at,
  inside or above one and its segments matching the directory's path from there.
- **a `cd` or `pushd` into a corpus directory**, by path or by a glob that matches it.
- **a recursive search run by `xargs`** (`… | xargs grep -r x`, `xargs rg`, `xargs git grep`,
  `xargs find … -exec`): its roots come from input the guard can't see. `xargs grep` without
  `-r` reads only the files its input names, which the `find` feeding it is checked for.
- **a git alias defined with `-c alias.…`**: it can run `grep` under another name.

`check_search` (the Grep and Glob rule of #182) now uses the same two helpers,
`_check_secret_root` and `_corpus_dirs`, extracted from it unchanged in behavior. `_canon`,
`_git_root` and `_corpus_dirs` are memoized for one event (cleared at the start of `check`).

## 4. What still passes (not a sandbox)
- A word built at run time (`x=.ss; cat ~/${x}h`, `$'\x2essh'`), an alias, a function, a
  script file, and an interpreter or tool that walks a tree by itself (`python3 -c
  "os.walk('.')"`, `cp -r ops/judge /x`, `tar`, `rsync`, `zip`) — the sandbox's cases.
- `find … -print0 | while read …` and other loops that read what a non-reading command listed.
- Nesting deeper than 4 levels of `bash -c` and `eval` (the self-test pins
  4 levels read and 5 not).
- `~user` for a user the machine doesn't have stays a relative path (the shell leaves it so
  too).
- A `CDPATH` already set in the session's environment: a relative `cd` may then go elsewhere
  than the guard reads (setting it in the command is blocked).
- `git show`, `git log -p` and `git diff` of a commit that changed the manifest print its lines.
  The guard's text rule blocks a command naming `exam.tsv`, not a revision range.
- Option parsing is per tool and approximate: an unknown long option that takes its value as
  the next word (`rg --some-new-option VALUE`) shifts the pattern, so a root may be read as the
  pattern; an unknown option is never read as a root's filter, so this can only drop the
  pattern word from the roots, never a filter.
- Ordinary commands that now block besides the searches below: a command whose `cd`s reach more
  than 8 directories, `cd ~ && ls`-style lines followed by a search after a `;`, and a glob such
  as `~/*/x` (its first segment can match `.ssh`).
- The flat view's side effect of #182 also applies here: a commit message or other quoted text
  that names `~/.ssh`, or a quoted `$(…)` with a recursive search inside, is blocked.

The other way round, ordinary work that now blocks: `grep -rn WORD .`, `rg WORD`, `git grep
WORD` and `find . … -exec grep` from the repo root, `ops/`, `ops/judge/` or any parent of a
checkout. Sessions add `--exclude-dir=corpus`, `-g '!corpus'`, `-- ':!ops/judge/corpus'` or a
narrower path; the block message says so. Two existing self-test cases ran
`grep -rn codex .` and `grep -rn 'codex' .` (expected to pass) to check that the Codex rule
ignores the word in grep arguments; they now search `ops/tick` instead, which keeps what they
test, and `grep -rn codex .` is a new case expected to block.

## 5. Test plan
The owner's signed commit applies `guard.diff` (after #959), then:
1. `python3 -I .claude/hooks/guard.py --selftest` prints `guard selftest: 645/645 passed` (312
   with #959 on main, plus 333 new cases: 28 credential cases (names and globs), 120 search
   cases, 90 glob, `cd`, directory, keyword, `eval` and `CDPATH` cases (with the 8-directory,
   1024-character and 1024-check limits at and past the limit), 75 parser cases (quoting, comments,
   heredocs, invalid globs and names, nesting with depth 4 read and 5 not,
   wrappers, separators, redirections, the coarse fallback, the 64-root cap) and 20 in the
   temporary tree with symlinks, clones and a directory outside any checkout), and a timing
   check: 21 adversarial 100 kB inputs, each under 3 s (the slowest takes 1.8 s on the Mac
   mini), and round 2's shape, 20 000 distinct glob words after `;`-joined `cd`s to a
   directory about 1000 characters long, under 3 s. The whole self-test takes about 20 s (2 s before), most of it the timing check.
2. `cargo xtask protected-tests` passes (its `rust-lexer-strip-guard` and `guard-reactions`
   entries run the guard).
3. In a session started after the commit: `grep -rn WORD .` from the repo root is blocked with
   the corpus message, `grep -rn --exclude-dir=corpus WORD .` runs, and `python3 -I -c
   "open('<home>/.ssh/x')"` is blocked with "reading credentials is not allowed".

How it was checked before proposing: the patched copy at `target/scratch/guard.py` (a path the
guard doesn't protect; the self-test resolves its root from the file's depth, so the copy runs
against the worktree): 645/645 under `/usr/bin/python3` (3.9.6) and python3.14; the base (#959
merged with main) 312/312. `cargo xtask protected-tests --copy
.claude/hooks/guard.py=target/scratch/guard.py`: all 15 entries ok; no entry fails on purpose (ops/PRINCIPLES.md P5). The new cases live in the
guard's own self-test, which the `guard-reactions` entry runs from its copy.
164 hand mutants of the patch, each a copy at the same depth run through its own self-test
(`target/scratch/mutants.py`, not committed; the PR description names the first 92 by group).
Each mutant that survived a run got the case that kills it before the next, or, where it
showed dead code, the
code was removed (round 2: reading `$(` and backquotes inside single-quoted words, and a skip of
`for` word lists). Two are equivalent and survive: letting `$(` open a zsh group in `_shield`
(the restored word keeps its `$(`, and an unquoted `$(` is cut either way), and dropping the
skip of the reads check for an inert gh post (what it skips is one plain post, whose quoted text
the reads check reads as one word anyway; the skip saves work). Two more weakenings have no
killing case on purpose: dropping the memo clear at the start of `check` (the hook runs one
event per process, so the clear only keeps the self-test's own cases apart, and none of them
depends on it), and dropping the re-raise of a block before the reads check's catch-all (the
command is blocked either way; only its message changes, and the self-test checks decisions).

## 6. Security self-check (ops/tick/worker.md step 2, for a PR with no spec)
- **Owner text (CONSTITUTION 1), tag.** `check_gh_posts` and `inert_view` are not touched. The
  reads check is skipped only when `inert_view` stripped a post, which it does only when what
  remains is one plain gh post with no other command (#130's contract).
- **Credentials (CONSTITUTION 1.2).** Section 3a and the credential roots of 3b; section 4's
  residuals.
- **Protected paths (CONSTITUTION 12).** Unchanged.
- **Sealed corpus (CONSTITUTION 13).** Section 3b. The measurement in section 1 opened no
  credential file and not the manifest (canary names and filters that match no file).
- **Crash or hang.** The guard fails open on an exception or a timeout (exit 1), so every new
  path is linear: the shield's one pass, `shlex` once per nesting level (at most 4), one pass
  over the words, at most 8 directories of at most 1024 characters, and at most 1024 path
  checks per event (each a `realpath` of at most about 1024 + the word's characters, three
  `isdir` and a walk to `.git`, memoized; round 1 found a quadratic `cd a; cd a; …` chain and
  round 2 distinct globs after long directories, R1.1 and R2.1), at most 64 roots per search,
  and a segment match of length times the target path's segments. The self-test's timing check covers 21
  adversarial shapes, `cd a ; ` and `cd a && ` chains included; doubling an input doubled the
  time for the slowest two. The coarse fallback, which splits the text at most twice, catches
  `shlex`'s `ValueError`, and any other exception of the reads check is a block: an `re.error`
  from a glob `fnmatch` can't compile, a `UnicodeError` or `ValueError` from a `~user` name
  (rounds 3 and 4 found them failing open on Python 3.9, R3.1 and R4.1).
- **What broken guard still passes the self-test:** one that blocks more passes. Each of the 164
  mutants above, which drop or weaken one test, fails it, except the two equivalent ones; a weakening none of them names may
  still pass.

## 7. Risk if not applied
A session can read a credential through an interpreter's code (measured: `python3 -c`), which
the permission layer lets through, or through a recursive search from the home, and any session that searches from the repo root
(`grep -rn WORD .`, `rg WORD`, `git grep WORD`) reads the sealed manifest and may print its
lines into the transcript, which is sent to the model provider (CONSTITUTION 1.2 and 13). The
second happens in ordinary work, without any injection.
