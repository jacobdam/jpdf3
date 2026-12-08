# Proposal: the guard's text rules also read the command without quotes; Grep and Glob reach the guard (#182)

Status: **applied** by the owner for #182 (#853), 2026-12-08, in one signed commit: both diffs as
is (patched self-test 312/312 on main at the time; test plan steps 3 and 4 after merge).
Proposed for #182 (`ops-security`, `ops-sev:high`), 2026-12-05. Two diffs, against
main 07fd73b (`guard.diff` refreshed 2026-12-06 against ca6e812: one context line now carries
#949's `cargo vet` message; patched self-test 310/310, protected tests ok):
[`guard-dequote/guard.diff`](guard-dequote/guard.diff) for
`.claude/hooks/guard.py` and [`guard-dequote/settings.diff`](guard-dequote/settings.diff) for
`.claude/settings.json`. Both files are protected (CONSTITUTION 12).

## Problem
1. **A quoted or escaped word dodges the text rules.** `check_bash` runs most of its rules as
   regexes on the command text with only whitespace collapsed: the credential subcommands
   (`gh auth token`, `--show-token`), direct GitHub API hosts, keychain reads, credential
   config, force and delete pushes and pushes to main, admin merges, repository management,
   the `-R`/`--repo` target, `gh api` writes and GraphQL mutations, `cargo vet` records, the
   sealed manifest's name and the settings words. The shell removes quotes and backslashes
   from a word before it runs it, so each of these runs while the guard reads something
   else. Checked against main's guard (`check_bash` on each command, all allowed):
   `"gh" repo delete x --yes`, `g\h repo delete x`, `bash -c '"gh" repo delete x'`,
   `git push origin "main"`, `"git" push --force origin t/x`, `"gh" api -X POST
   repos/other/x/issues -f title=x`, `"gh" pr merge 5 --admin`,
   `g''it config credential.helper x`, `cargo "vet" certify x`. The Codex check doesn't have
   this hole: it reads the command through its own tokenizer, which drops quotes and
   backslashes.
2. **Grep and Glob never reach the guard.** The hook's matcher in `.claude/settings.json` is
   `Edit|Write|MultiEdit|NotebookEdit|Bash|Read`, so the guard's credential rule
   (`~/.ssh`, `~/.config/gh`, `~/.codex`) and its sealed-manifest rule cover Read only. A Grep
   with `path` set to `~/.ssh`, or with `path` set to `ops/judge/corpus`, prints file contents.
   The permission deny rules for Read on those paths may cover Grep and Glob (Claude Code
   applies Read rules to them on a best-effort basis); that was not tested, since a test
   would read the files the rules protect.

Who triggers either: only the agent's own command (a careless or injected session); the judge
and the CONSTITUTION stay the real enforcement. Hence `ops-sev:high` (#182's regrade comment).

## The change
**guard.py, Bash.** The text rules move unchanged into `check_text_rules(c, cmd)`, and
`check_bash` runs it twice: on the raw view (today's `c`) and on a **flat view**,
`flat_view(cmd)`: the command with backslash-newlines, `'`, `"` and `\` removed, whitespace
collapsed (the same quote and backslash removal as the Codex check's prefilter). A command is blocked if either
view matches, so nothing blocked today passes after the change. The cmux rule, the Codex
check, the Rust-source rule and the per-segment rules stay where they are: the cmux and
Rust-source rules read the inert view of a tagged post (stripping post text is their own
design, #130), and the Codex and per-segment rules already read dequoted words (the Codex
tokenizer, `shlex.split`).

**guard.py, Grep and Glob.** A new `check_search(tool, ti, cwd)` takes the search root: the
`path` input (default: the working directory), for Glob joined with the directories its
`pattern` names before the first wildcard (`*`, `?`, `[`, `{`; an absolute or `~` pattern
replaces the path; a non-string input is read through `str()`). Roots are compared in one
form, `_canon`: symlinks resolved and lower-cased (the home and system volumes are
case-insensitive; on a case-sensitive volume this only blocks more). Each protected directory
is also compared at its data-volume path, `/system/volumes/data` plus the path (the macOS
firmlink), so `/System`, `/System/Volumes`, `/System/Volumes/Data` and anything under that
prefix count like `/`, `~` and the directory itself. It blocks:
- a root that is a credential directory, lies inside one, or contains one (`~` and `/` too,
  since a recursive search from there reaches them); the credential directories go through
  `_canon` too, so a symlinked `~/.ssh` is matched at its target;
- for Grep, a root at or inside `ops/judge/corpus` (the directory, the sealed manifest, any
  spelling of their case);
- for Grep, a root that contains a corpus directory when the `glob` input contains `exam` or
  matches the manifest's name or path (Python `fnmatch`). A corpus directory is the working
  tree's (found from the session's directory up to its `.git`; none when no `.git` is above
  it), or an existing directory at `<root>/ops/judge/corpus`, `<root>/judge/corpus` or
  `<root>/corpus` whose path ends in `ops/judge/corpus` (another checkout's root, `ops/` or
  `ops/judge/`, such as the main checkout seen from a worktree). A Grep whose root holds no
  corpus (`crates/`, `tools/`) gets no `glob` test, so `*.tsv` under `tools/arlington/` and `*example*.rs` under `crates/` pass.

A Glob lists names only, so it gets the credential check and not the manifest one.

**settings.json.** The matcher becomes `Edit|Write|MultiEdit|NotebookEdit|Bash|Read|Grep|Glob`.
Hook settings apply to a running session live, so the owner's commit should apply both diffs
together (the guard first is also safe: Grep and Glob events only reach `check_search` once
the matcher sends them).

## What still passes (not a sandbox)
- Bash: a word built at run time (`x=gh; $x repo delete`, `g$()h`, `$'\x67h'`), an alias or a
  function, and a script file that runs the command. These are the same limits the Codex
  check's comment names. The flat view also reads text inside a quoted argument (a commit
  message that ends with the words `git push origin main`, say) and blocks it, as the raw view
  already does for unquoted text: write such a message with other words or with `-F`.
- Grep: a search from an ancestor of the corpus directory (`ops/`, `ops/judge/`, the repo root)
  still reads the sealed manifest when its pattern matches a line in it. Blocking every
  repo-wide Grep would stop ordinary work, so this case stays with the Read deny rule
  (`Read(./ops/judge/corpus/exam.tsv)`, applied to Grep on a best-effort basis). A `glob`
  written with brace or class tricks that avoids `exam` (`{e,x}xam.tsv` contains `xam`,
  not `exam`) also passes. Owner test plan step 4 below checks what the deny rule does. The
  other way round, a `glob` that can select the manifest blocks a Grep from an ancestor of the
  corpus even when the session wanted other files: `*` or `*.tsv` from the repo root or
  `ops/`. Narrow the `path` (`tools/arlington/`) or leave the `glob` out. And a root two or
  more levels above another checkout's root (a parent of several clones, say), when the
  session's own tree isn't under it, gets no `glob` test: the guard looks for a corpus only
  in the session's tree and at the three places right under the root.
- Credential and corpus roots are compared lower-cased: on a case-sensitive volume a directory
  named `~/.SSH` or `OPS/JUDGE/CORPUS` that isn't the real one is blocked too.
- Running time: the `-R`/`--repo` regex (`\bgh\s[^;&|]*?(?:\s-R|--repo)`) is quadratic on a
  long command with many `gh ` words and no separator: on main a 60 000-character
  `echo gh gh gh …` takes 13.7 s, and with the change 28.6 s, since the rule runs on two
  views. The hook fails open on a timeout. This is pre-existing and filed on its own (see the
  PR); this proposal doesn't change the regex.

## Test plan
The owner's signed commit applies both diffs, then:
1. `python3 -I .claude/hooks/guard.py --selftest` prints `guard selftest: 310/310 passed`
   (233 on main today plus 77 new cases: 20 Bash and 57 Grep and Glob, 11 of those in a temp
   tree with symlinks, a clone, a tree with a `.git` and no corpus, and a directory with no
   `.git` above it, where `HOME` points for those cases only). The result doesn't depend on
   whether the checkout has its corpus directory.
2. `cargo xtask protected-tests` passes (its `rust-lexer-strip-guard` and `guard-reactions`
   entries test the guard; the change touches neither the Rust lexer nor the reaction pattern).
3. In a session started after the commit: a Grep with `path` `~/.ssh` and a Glob with pattern
   `~/.ssh/*` are blocked with "reading credentials is not allowed".
4. (Owner only; it reads the sealed manifest.) A Grep from the repo root for a word known to be
   in `ops/judge/corpus/exam.tsv` and in no other file: if it returns a hit, Claude Code's Read
   deny rule doesn't cover Grep, and the residual above is open; say so on #182.

How it was checked before proposing: a scratch copy of the guard in its own `git init` tree
under `target/scratch/`, with `ops/judge/protected.txt` copied and committed (the self-test
resolves protected paths from the git root and refuses commits while a protected file is
modified). Baseline 233/233; patched 310/310 under `/usr/bin/python3` (3.9.6) and
python3.12. `cargo xtask protected-tests --copy .claude/hooks/guard.py=<the copy>` passes
(no entry fails on purpose). Thirty-six hand mutants of the patch, each committed in the
scratch tree before its self-test run, all fail it, in two scratch trees: one without and
one with an `ops/judge/corpus` directory, as the real checkout has (the runner's
`guard-reactions` entry also runs the self-test from its own copy of the guard, which caught
one case that depended on the guard's location; it now lives in the temp tree). The mutants: the raw
view alone; the flat view alone
(the new case `echo a'gh repo delete x'` is matched by the raw view only); the flat view
keeping backslashes, single quotes, double quotes or backslash-newlines (four mutants); no
`check_search` call; `_overlaps` without its "contains" or its "inside" test, or either test
without its `/` boundary (`~/.ss` and `~/.sshx` cases); Glob ignoring its pattern's
directories or not expanding `~`; no `str()` on `path` or on `pattern` (two mutants); the
manifest checks on Glob instead of Grep; `_canon` without `realpath` or without
lower-casing; no data-volume comparison in `_reaches` (the `/System`, `/System/Volumes`,
`/System/Volumes/Data` and lower-case prefix cases), or plain `_overlaps` for the working
tree's corpus (the temp tree's root through the firmlink with a manifest glob); the root or the credential directory compared without
`_canon` (the temp tree's link and symlinked `~/.ssh` cases); no in-corpus root test, or one
that matches only the directory itself (a root below it); the corpus-containment test
without the working tree's corpus, without the corpus under the root, or replaced by
always-true (the `tools/` and `crates/` cases); the places under the root without
`judge/corpus` or without `corpus` (the clone's `ops/judge` and `ops` cases), or without the
`ops/judge/corpus` ending (a `data/corpus` directory); `_git_root` without its walk (a session two
levels below a temp tree's `.git` searching `../..` with glob `e*`) or returning the session's directory when no `.git` is
above it (a `*.tsv` Grep in such a directory, allowed); the `glob` not
lower-cased; and each of the three `glob` tests (`exam` substring, `fnmatch` on the name,
`fnmatch` on the path). A harness bug found on the way: without the commit, every mutant
failed the self-test's three `git commit` cases (the modified guard is an uncommitted
protected file), so four survivors first looked killed; the cases for them were added after.

## Security self-check (ops/tick/worker.md step 2, for a PR with no spec)
- **Owner text (CONSTITUTION 1), tag.** Unchanged: `check_gh_posts` and the inert view are not
  touched; the text rules that now also run on the flat view never allowed anything.
- **Protected paths (CONSTITUTION 12).** Unchanged rules; they now also catch a quoted
  `"git" push --force`, a quoted `main`, and the other quoted forms above.
- **Sealed corpus (CONSTITUTION 13).** Grep at or inside the corpus directory is blocked, and
  a manifest-selecting `glob` from a root that contains it; the repo-wide residual is named
  above.
- **Crash or hang.** `flat_view` is four `str.replace` calls and a split. `check_search` does
  path joins, `realpath`, one walk up to `.git` and `fnmatch` on short inputs, with `str()` on
  each input it reads. A guard exception fails open as today (exit 1). The only slower part is
  the pre-existing quadratic regex, run twice.
- **What broken guard still passes the self-test:** one that blocks more (any extra view, a
  stricter path test) passes. Each of the 36 mutants above, which drop or weaken one test,
  fails it; a weakening that none of them names may still pass.

## Risk if not applied
A session can run any of the commands listed in Problem 1 (a push to main, a force push, a
repository delete, a `gh api` write to another repository) with one pair of quotes, and read a
credential file through Grep, with only CI, branch rules and the CONSTITUTION in the way.
