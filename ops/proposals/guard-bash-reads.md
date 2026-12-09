# Proposal: the guard's Bash read rules under P25 (ADR 0038 task 1, #987)

Status: proposed for #987 (task 1 of ADR 0038; designed in #960, design issue #966;
`ops-security`, `ops-sev:high`), 2026-12-08. One diff,
[`guard-bash-reads/guard.diff`](guard-bash-reads/guard.diff), for `.claude/hooks/guard.py`
(protected, CONSTITUTION 12), against main 9b4670b (its guard is the same at 25377ac; it already holds PR #959's
guard-dequote, applied in #1150; the issue's "on top of PR #959" is that base). Its test,
[`guard-bash-reads/test-reads.py`](guard-bash-reads/test-reads.py), with the replayed review
ledger [`guard-bash-reads/ledger.tsv`](guard-bash-reads/ledger.tsv), moves to
`ops/protected-tests/guard-bash-reads/` when the diff is applied (section 7).
`.claude/settings.json` needs no change. This replaces PR #965's proposal (closed unmerged at
the review cap), whose diff modelled the shell; ADR 0038 rules that out.

## 1. Problem (measured)
#960: Bash commands reach what the guard's Read and Grep rules block. Main's guard passes
`cat ~/.ssh/id_ed25519`, `grep x ~/.ssh/config`, `head ~/.config/gh/hosts.yml`, `grep -r WORD .`
and `rg WORD` (the last two read the sealed manifest, CONSTITUTION 13). PR #965's section 1
measured a live driver session (branch `t/960-guard-bash-reads`, canary paths only): Claude
Code's deny rules stop the plain credential reads, and these pass: a path inside an
interpreter's code, `grep -r` from the home, a repo-wide `grep -r`, `rg` and `git grep`, and a
search of `ops/judge/corpus`. Main's guard at 9b4670b still has no Bash read rule beyond the
`exam.tsv` text match: it passes all five of #960's commands (base cases of the suite). The suite of section 3, run against main's
guard, passes about 2% of its cases (230 of 12517 at round 2; the count depends on the host's git and
paths, round 1 measured 176 of 10700 on an earlier version).

## 2. The change
One function, `check_bash_reads(cmd, cwd, post_text)`, called by `check_bash` after the gh post
rules, plus the hook's fail-closed path (clause 3). All the code is in the diff's
"Bash reads (ADR 0038, P25)" section.

**The words.** The command (or, for a single plain tagged gh post, the command without its title
and body: the inert view, P25's one exception) with backslash-newlines removed, cut into tokens
at whitespace and the shell's separators (`; & | < >`, backquote, newline), wherever they stand
and whether quoted or not. Each token is read with quotes and backslashes removed (and the `$`
of a `$'…'` or `$"…"` quote with them), lower-cased
(the home and system volumes are case-insensitive), with `~`, `$HOME`, `${HOME}` expanded to the
home, `~user` to `/users/user`, `$PWD`, `${PWD}`, `~+` to the event's `cwd` (or `.` after a
directory word), and `~-`, `$OLDPWD` to `.`; then in two forms: the token with each group
(`(…)`, `[…]`, `{…}` with a closer) made one `*` and zsh's `^ ~` and a non-leading `#` made `*`,
and its fragments, the token cut at `( ) { } [ ] , ! @ + # ^ = : ~` (so `{cat,~/.ssh/id}`,
`--file=~/.ssh/x` and `HEAD:ops/judge` show their parts). Globs are compared component by
component with `*` and `?` only, by a table (`_glob`), never a regex. Rules N and D read a
token after resolving `..` in it.

**Rule N (named targets), every token, every command.** A component matching `.ssh` or `.codex`;
one matching `.config` that is last or is followed by one matching `gh`; a path whose last four
components match `ops/judge/corpus/exam.tsv` (a relative token is joined to `cwd` first). A
component starting with a bare `*` or `?` doesn't match a dot name (bash and zsh don't), unless a
group in it holds a dot or a wildcard, or `dotglob`, `globdots` or `glob_dots` is in the command.
The existing text rule still blocks any command holding `exam.tsv`.

**Rule D (directory words; clause 2).** The command can change the directory when a fragment
is `cd`, `chdir`, `pushd`, `popd`, `eval` or `source`; a token holds `cdpath`, `autocd`,
`auto_cd`, `oldpwd` or `~-`; a token starts with `--chdir`, `--directory`, `--git-dir` or
`--work-tree`; a token is `-execdir` or `-okdir` (find runs the command elsewhere); a token
starts with `-C` and `git`, `env` or `genv` is in the command; or a single-dash token holds `c`
and `bash`, `sh`, `zsh`, `dash`, `ksh`, `fish`, `csh` or `tcsh` is in it. Then a relative token,
its leading `..` components dropped, is read as a tail of every target: it blocks when it matches the
end of `ops/judge/corpus/exam.tsv` (`exam.tsv`, `corpus/e*`, `*`), when its last component
matches `hosts.yml`, `config.yml`, `state.yml` or `auth.json` or starts with `id_`,
`known_hosts` or `authorized_keys`, or when it has two or more components and the first matches
`gh`. And every relative or missing search root blocks (rule S).

**Rule S (searches).** The tools (closed list): `grep`, `egrep`, `fgrep`, `ggrep`, `gegrep`,
`gfgrep` when a later token is a short-option cluster holding `r`, `R` or a digit (the session's
`grep` is Claude Code's ugrep function, whose `-NUM` recurses), holds `recurs` (`--recursive`,
`-d recurse`), is a prefix of `--recursive` or `--dereference-recursive` longer than `--`
(getopt_long takes abbreviations: `--rec`) or of `--depth` longer than `--d` (ugrep), or the
command names `GREP_OPTIONS`; `rg`, `ag`, `ack`, `ack-grep` always; `git … grep` (a `grep` with
a `git` anywhere in the command, before or after it, separators included, since a separator
may be quoted text and `xargs` puts `git` last) and `git-grep` always; `find`, `gfind` with a
later `-exec`, `-execdir`, `-ok` or `-okdir`, or
with `xargs` anywhere in the command. A tool (or `git`) is found in any position by a fragment's
last path component, with `+`, `=` and one leading `-` removed (`${:-rg}`; not `--grep`), and in
a token starting with one `-`, any name it ends with (an option cluster: `env -Srg`,
`env -vS'grep …'`); or by a token holding a wildcard or group that may expand to the name as its
last component, each character in a brace or parenthesis group droppable and a range or `-` in
one matching any run (`gre?`, `?[r]?[p]`, `{gr{e,}p,x}`, `gre{o..q}`), except a bare `*` or `**`. Roots: every token after the first such tool, to the end of the command, in both
forms (and with `xargs` in the command, every token of it, since `xargs` reads its roots from
its input), plus the search's own directory when it may give no root, plus the prefix of any
recursive glob (`**`, `***`) anywhere in the command. A root token holding `$` and `home` or
`pwd` blocks (`${HOME%/}`, `$PWD:h`, `$PWD[1,-8]`: HOME or PWD, cut or modified); a root that starts with `-`
or holds another `$` (a name built at run time) is skipped, and so is one under `/dev/` once
`..` is resolved (`/dev/null`; `/dev/..` is `/`). Each other root blocks when:
- it is relative and a directory word is in the command (clause 2); else it is joined to `cwd`;
- it lies outside every checkout `git worktree list` names for `cwd` (the home, `/`, the
  credential directories, another tree: none of these can be shown free of a checkout or a
  credential without reading the disk); or
- it is at, inside or above a checkout's `ops/judge/corpus` (any checkout git lists, so
  `.claude` from the main checkout, which holds the worktrees, blocks too).

*When a search may give no root* (it then also searches its directory): `ag`, `ack`, `ack-grep`
always; `git grep` unless a `--` is followed by a plain token before any separator; `find`
unless its first token after its options (`-H -L -P -E -X -d -s -x`; BSD's `-f path` gives one) is
a plain word; `grep` and `rg` unless, before the first separator or comment, at least two plain
tokens are left (one, when `-e`, `-f`, `--regexp` or `--file` gives the pattern) after: every
token holding a quote, backslash, `$`, group or wildcard is uncounted and, unless it is an
option with its value attached (`--include=*.rs`), uncounts the next plain token too; every
option outside the tool's no-argument list (`GREP_NOARG`, `GREP_LONG_NOARG`, `RG_NOARG`,
`RG_LONG_NOARG`) uncounts the next one; a file-descriptor number right before `<` or `>` is
uncounted. Each step only uncounts, so an error in it adds a root and never removes one.
`git grep` with a later token starting `:` (`:/`, `:(top)`, `:!x`) or holding a glob character
(`*`, `?`, `[`: git's `*` crosses `/`, so `'*.tsv'` reaches the corpus) blocks outright.

**zsh modifiers.** A command with a token holding `(:` or a parenthesis group with a colon
followed by a letter (`a(:h)`, `ops/tick(:s@tick@judge@)`, `x(.:a)`), or a `P` in a parenthesis
group (`a(P%..%)`), blocks: a modifier or the `P` qualifier rewrites the path after the guard reads it.

**Clause 3.** A command over 65536 characters, or not text, blocks (in `check_bash`, before
any rule). The work is one pass per token with a constant per token: no `realpath`, no regex
built from input, glob tables against names of at most a checkout component's length, and one
`git worktree list` per command (cached for the process; only when a search or recursive glob
is in the command). More than 16 search tools in one command, or more than 256 checkouts, block.
In `main()`, an event that is not a JSON object with an object `tool_input` exits 2, and any
exception while checking a `Bash` event exits 2; for other tools a crash still exits 1, as
today. The module docstring says so.

**Self-test.** `grep -rn codex .` and `grep -rn 'codex' .` were pass cases for the Codex rule;
from the repo root `.` now reaches the corpus (ADR 0038's intended block), so they become
`grep -rn codex crates` and `grep -rn crates -e 'codex'` (the same Codex check), and
`grep -rn codex .` is a new block case, with ten other read cases. No other assertion changes.

## 3. Tests ([`test-reads.py`](guard-bash-reads/test-reads.py), ADR 0038 Enforcement 2)
`test-reads.py PATH` builds a scratch tree (a git repository with an empty `ops/judge/corpus`,
a checkout inside it and one beside it, a fake home; no credential and no manifest anywhere),
runs the copy's `--selftest`, then every case in-process (a crash is a failure), then the hook
as Claude Code runs it for the fail-closed cases. On the proposed guard: 15440/15440; on main's,
about 2% pass (section 1).
- **Variant generator:** each of the 213 block cases also runs behind 33 prefixes (each
  separator, `(`, `$(`, backquote, `{`, `!`, `noglob`, `do`, `then`, `else`, `sudo`, `time`,
  `command`, `nice`, `nohup`, `exec`, `xargs`, a plain word, `if true; then`, `while`,
  `repeat 2`, `-`, `nocorrect`, `env A=1`, `A=1`, `builtin`, `timeout 5`, `caffeinate -i`),
  with 15 suffixes (each separator and newline, `)`, a comment, `--exclude-dir=ops`, `-v`,
  `--exclude=*.tsv`, `-g !corpus`, `--`, `2>/dev/null`, `> out.txt`), and with each word
  single-quoted, double-quoted and escaped at its first and last character and split by `''`.
- **Clause 2:** seven directory words (`cd crates &&`, `cd <abs> &&`, `cd / ;`, `pushd`,
  `CDPATH=x`, `eval x;`, `cd - ;`) before each of ten relative searches and tails.
- **Base cases** include the ADR's: `grep -r x crates '|' ops`, `\;`, `';'`,
  `grep -rn x crates; ls ops`, `cd ~/.config && cat gh/hosts.yml`,
  `cd ~/.config; cd gh; cat hosts.yml`, and every input of round 1 of this PR.
- **Closed lists** (`closed_lists()`, 133 cases written out in the test, not read from the
  guard): one case per entry of each list (the tools, the find reads, the recursion spellings,
  the directory words, parts and options, the `-C` tools, the shells, the tails, find's options,
  the pattern options, the arg-taking grep letters, the dot targets), each with a nearest miss
  that passes.
- **Limits** (`limits()`): a command of exactly 65536 characters passes and one of 65537 blocks;
  16 searches in one command pass and 17 block; with the checkout limit set to the tree's three
  checkouts a search passes, and at two it blocks (the test sets the limit; 256 itself is a
  constant).
- **Timing units:** 43 inputs at the 65536-character cap, one per input class that takes
  another path (plain words, separators, one long word, open groups, braces, brackets, group
  pairs, `*a` and `?` globs, glob components, recursive globs, home and `$PWD` words, relative
  and absolute roots, option words, unknown options, quoted words, pattern options, tools at and
  past the cap, fd redirections, `--`, directory words, git words, find options, dot names,
  tails, expansions, repeated `find`, `-exec find`, `git grep` and `git` words, `$'…'` quotes,
  `..` words, brace alternatives, nested braces, one brace word, star words, glob words naming tools, option clusters, modifier-like groups), each under 2 s (the slowest about 1.3 s on the Mac mini).
- **Fail closed:** not JSON, a JSON list, `tool_input` a string, a command that isn't text, a
  `cwd` that isn't text, and `git` missing from `PATH` all exit 2; `ls` and a narrowed search
  exit 0; a crash on a `Read` still exits 1.
- **Pass cases** (41) and the **listed false positives** (section 5) are asserted too, so a
  change that blocks less or more shows.

What the generator kills (ADR 0038 Verification): following `cd` (the clause-2 cases and
`cd crates && grep -rn x .`), a quote-aware split (`grep -r x crates '|' ops`), a first-word
command check (the `do`, `!`, `noglob` prefixes), an exclusion credit (the `--exclude-dir=ops`
and `-g !corpus` suffixes); the timing units kill a per-root `realpath` and a quadratic scan.

## 4. Residual (isolation's, #223; ADR 0038 clause 4)
Only the kinds clause 4 lists:
- **Names built at run time:** a variable other than `HOME`, `PWD`, `OLDPWD` (`x=.ss; cat
  ~/${x}h`, a root holding `$`), a command substitution's output, a loop over a listing
  (`find . -print0 | while read …; do cat "$f"; done`), `ls … | xargs cat` (a non-search tool).
- **Encodings:** `$'\x2essh'`, `printf`-built names.
- **Interpreters' code:** `python3 -c "os.walk('.')"`, a script or a sourced file (`. x.sh`;
  `source` counts as a directory word), zsh glob qualifiers that run code.
- **Aliases, functions and shell configuration** the session's startup files define
  (`git -c alias.g=grep g`, zsh `AUTO_CD` set outside the command, `nullglob`).
- **Symlinks:** a link inside a checkout to a credential directory or to another tree.
- **Tools outside the closed lists:** `cp -r`, `tar`, `rsync`, `zip`, `git show`, `git log -p`
  and `git diff` of a commit that changed the manifest, `parallel`, `ugrep`, any other
  recursive reader.

The ledger lines marked `residual` are these 11 commands.

## 5. False positives it adds
Ordinary commands that block (all asserted in `FALSE_POSITIVES` or the ledger's `fp` lines):
- a quoted or option-led pattern from the checkout root: `grep -rn 'fn main' crates`,
  `grep -rn "foo" crates`, `grep -rn -e 'fn main' crates`. Way around: name the roots first
  and give the pattern with `-e` last: `grep -rn crates -e 'fn main'`, or use the Grep tool;
- a pattern word that is a path reaching a target (#968, ADR 0038 clause 1 reads it as a root):
  `grep -rn ops crates`, `grep -rn . crates`, `grep -rn '~' crates`, and any later word in the
  command: `grep -rn x crates ops`, `grep -rn x crates; ls ops`. `-e PATTERN` doesn't help (the
  word is still read); name the pattern in a form that is not a path (`'op[s]'`), or search
  named subtrees;
- any search after a directory word with a relative word anywhere after it:
  `cd <abs> && grep -rn x crates`, `cd crates && grep -rn x .`, `cd crates && ls */src`; and the
  directory words themselves can be text (`git commit -m "cd into x"` before a search);
- searches outside every checkout: `grep -rn x /usr/include`, `rg x ~/.cargo/registry`; a glob word that may name a tool (`ls ??` matches `rg`); a one-dash word ending in a tool name (`echo -flag` reads `ag`); a parenthesis group with a colon or a `P` in it (`echo (a:b)`, `git log --format=(%P)`);
- a `grep` word with a `git` word anywhere in the command is read as git grep: from the checkout root
  `grep -n foo README.md && git status`, `git log --oneline | grep fix` and `git commit -m "fix grep usage"` block (way around:
  `git log --grep=fix`, or `rg fix -` for a pipe); a glob pathspec in a git grep (`git grep x -- '*.rs'`);
  a non-recursive grep with a context number (`grep -5 x file`) is read as recursive (the
  session's ugrep), so it blocks only when its words don't give a root;
- searches whose root the rules can't prove given: `rg --files`, `rg -g '*.rs' x`,
  `rg -t rust x`, `git grep -n x crates` (without `--`), `ag x crates`, exclusions such as
  `--exclude-dir=corpus` and `':!ops/judge/corpus'` (no exclusion credit, clause 1);
- naming the home's `.config` or a bare `.config` (`ls ~/.config`, `ls .config`), a dot name
  through a glob (`ls -d .*`), and a commit message or other text (not a single tagged gh post)
  that names `~/.ssh` or a recursive search of the root.

## 6. The review ledgers (ADR 0038 Verification)
[`ledger.tsv`](guard-bash-reads/ledger.tsv) holds 239 commands from PR #965's rounds 1 to 5
and final check, PR #967's rounds 1 to 4 and PR #965's proposal text, each with its expected
outcome, all replayed by the suite: 172 block, 28 are listed false positives (section 5), 11
are on the residual list (section 4), and 28 pass by design, each with its reason in the file:
commands that read nothing (`cd ops/judge/corpus` alone, `cdpath+=ops` alone: with a read or
search later in the command they block), names that only look like targets (`~/.sshx`,
`~/.config/git`), narrowed searches (`grep -rn x crates ops/tick`), `cat ~/*/x` (a bare `*`
matches no dot name), and the timing stand-ins of R1.1, R2.1 and R5.1 (the timing units cover
them at the cap). PR #967 round 1's two cases (`cd ~/.config && cat gh/hosts.yml`,
`cd ~/.config; cd gh; cat hosts.yml`) block.

## 7. Applying it (owner)
1. Apply `guard.diff` to `.claude/hooks/guard.py` (against main 9b4670b; `git apply
   ops/proposals/guard-bash-reads/guard.diff` from the root, signed commit).
2. `git mv ops/proposals/guard-bash-reads/test-reads.py ops/proposals/guard-bash-reads/ledger.tsv
   ops/protected-tests/guard-bash-reads/` and add to `ops/protected-tests/manifest.toml`:
   ```toml
   [[entry]]
   name = "guard-bash-reads"
   script = "guard-bash-reads/test-reads.py"
   targets = [".claude/hooks/guard.py"]
   platforms = ["macos"]
   tools = ["git", "python=python3"]
   helpers = ["guard-bash-reads/ledger.tsv"]
   ```
3. Test plan: `python3 -I .claude/hooks/guard.py --selftest` (all pass);
   `cargo xtask protected-tests` (the new entry: `guard-bash-reads: 15440/15440 passed`, about
   15 s); in a live session, `grep -rn WORD .` and `rg WORD` from the root and
   `cd ~/.config && cat gh/hosts.yml` are blocked, `grep -rn WORD crates` passes.
4. Set this file's Status to applied.

## 8. Risk if not applied
#960's gaps stay open on main: a session (or text injected into one) reads the sealed manifest
with `grep -r`/`rg`/`git grep` from the root, and reaches the credential directories wherever
Claude Code's deny rules don't follow (a search from the home, an interpreter's path). Task 2
(read isolation) is the layer that closes the residual; this is the first layer.
