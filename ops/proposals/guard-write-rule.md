# Proposal: the guard's Bash write rule under ADR 0047 (#1169, #1103, #1104)

**Declined** by the owner, 2026-12-12: Ops security goes through isolation, not command parsing (#223; design issue #1480). Not to be applied; kept as the record. Its issue depends on #1480.

Status: proposed for #1169 (ADR 0047 task 2; designed in #817, design issue #1117), 2026-12-10;
amended 2026-12-11 for #1296 (audit 0013 AC.106: names that make a reader write, below). One part, one signed owner commit: [`guard-write-rule/guard.diff`](guard-write-rule/guard.diff)
for `.claude/hooks/guard.py`, made against main at 9195be20 **with
[`protected-path-aliases/guard.diff`](protected-path-aliases/guard.diff) (ADR 0047 task 1, #1168)
applied first**: it uses that diff's `fold`. Its gate is
[`guard-write-rule/test-writes.py`](guard-write-rule/test-writes.py), a new
`ops/protected-tests/` entry once applied (ADR 0047 Enforcement 2, ops/PRINCIPLES.md P32);
[`guard-write-rule/mutants.py`](guard-write-rule/mutants.py) is the record of the mutants run
(Tests).

## Problem

On main, `check_bash` splits a command at `;`, `&&`, `||`, `|` and newlines, drops leading
assignments and `sudo`, `env`, `command`, `nohup`, `time`, and judges only the next word, by its
exact spelling; for `cp` it reads only the last non-option word, and `sed` and `perl` count as
writers only with an in-place option at a fixed spelling. ADR 0047's problem table lists what
passes: a writer behind `(`, `{`, `!`, `exec`, `nice`, `xargs`, `timeout`, `then`; `CP` and `Rm`
(the APFS volume runs them); `cp -t ~/.claude x`; a copy or link out of `~/.claude` (`cp -l`,
`cp -s`, `link`, `pax -rwl`; #1103); and any write after a `cd`. For `~/.claude` nothing else
guards it, which is why #1103 and this issue are `ops-sev:high`.

## Proposed change

`check_bash`'s segment loop is replaced by `check_writes`, which follows ADR 0047's clauses:

**Words (clause 1).** The text (or, for one plain tagged gh post, its inert view: ADR 0038
clause 1's exception, the shell never runs that text) with backslash-newlines, quotes and
backslashes removed; `$HOME`, `${HOME}`, `$PWD`, `${PWD}` expanded; then split at whitespace and
`( ) { } & ; | < >` and the backquote (so `$(cp`, `(cp`, `true&cp`, a backquoted `cp` each give
`cp`). A redirection that writes (`>`, `>>`, `&>`, `>|`, `<>`, `2>`) is the word `>`, a writer; a
duplication (`>&1`, `2>&1`, `>&-`) is dropped. In each word `~+` becomes the cwd and `~<user>` (the
user name in any letter case, as macOS resolves it) and `~` the home, wherever they stand.

**Writers (clause 1),** found at any word by the word's casefolded last component:
- `WRITERS`: main's `WRITE_CMDS` less `sed`, `perl` and `patch`, plus `chgrp`, `chflags`,
  `link`, `unlink`, `mkdir`, `rmdir`, `mkfifo`, `shred`, `xattr`, `pax`, `ditto`, `cpio`,
  `tar`, `bsdtar`, `gtar`, `unzip`, `zip`, `curl`, `wget`, `gzip`, `gunzip`, `bzip2`, `bunzip2`,
  `xz`, `unxz`, `zstd`, `split`, `mktemp`, `plutil` and the GNU `g`-prefixed coreutils
  (`gcp`, `gmv`, `grm`, `gln`, `glink`, `gunlink`, `ginstall`, `gtouch`, `gdd`, `gmkdir`,
  `grmdir`, `gtee`, `gtruncate`, `gchmod`, `gchown`, `gshred`).
- `ALWAYS`: `patch`, `gpatch` block wherever they stand (as `patch` did at a command's start).
- `SED_TOOLS` (`sed`, `gsed`): a writer when any later word is an in-place option: a
  single-dash word holding `i` or `I` (`-i`, `-I`, `-i.bak`, `-ni`, `-Ei`), or `--` and a
  non-empty prefix of `in-place` (`--in`, `--in-place=.bak`). `PERL_TOOLS` (`perl`, `ruby`): a
  single-dash word holding `i` (`-pi`, `-0pi`, `-i.bak`). `FIND_TOOLS` (`find`, `gfind`): any
  later word in `FIND_ACTIONS` (`-delete`, `-exec`, `-execdir`, `-ok`, `-okdir`, `-fprint`,
  `-fprint0`, `-fprintf`, `-fls`), so `find ops/judge -exec rm {} +` reads `ops/judge`.
  A pass is earned only by no such word after the tool, wherever words stand.
- `git`, at any word: its subcommand is the first later word, before the next `git` word, that is
  a known git subcommand (`GIT_KNOWN`), skipping the word after each of `GIT_VALUE_OPTS` (`-c`, `-C`,
  `--git-dir`, `--work-tree`, `--namespace`, `--config-env`, `--super-prefix`, `--exec-path`,
  `--attr-source`, `--list-cmds`; the last four take a value only after `=`, and skipping a word
  after them only reads more words as candidates). `GIT_ALWAYS` (`apply`, `am`, `update-index`, `commit-tree`,
  `hash-object`, `read-tree`, `mktree`, `fast-import`, `filter-branch`, `filter-repo`,
  `replace`, `checkout-index`) block, with no option exemption (main let `git apply --check` pass; an exemption
  earned by an option word can be faked by another word, clause 1). `GIT_WRITERS` (`rm`, `mv`,
  `checkout`, `restore`, `reset`, `clean`, `clone`, `init`, `archive`, `format-patch`, `config`,
  `worktree`, `bundle`, `merge-file`, `submodule`) are writers at the subcommand; `clean` also reads the cwd, its default
  operand. A `git` word with a later word `--` and three or more letters of `output` or
  `output-directory` (`git log --output=<path>`) is a writer at that `git` word. `GIT_TREE` (`commit`, `add`, `stash`) run main's worktree check
  (`changed_files`). Reading the subcommand this way keeps `git commit -m "apply the fix"` and
  `git log --grep apply` passing; it is misled only by a global option outside `GIT_VALUE_OPTS`
  whose separate value is a known subcommand's name (residual 6), or by an alias defined outside
  the command (residual 3). An alias defined inside it can rename a writer, so a command holding a
  `git` word and any text holding `alias.`, `include.` or `includeIf.` (any case) or `GIT_CONFIG`
  (`-c alias.co=checkout`, `--config-env=alias.x=V`, `GIT_CONFIG_KEY_0=alias.co`,
  `GIT_CONFIG_GLOBAL=<file>`) blocks.

**Operands (clause 2).** Every word after the first writer, to the end of the command. An option
word (one starting with `-`) is read at every suffix after its dashes (`-dops/judge`,
`-ft<dir>`, `-t.`, `--x=<dir>`; `-rf` reads `rf` and `f`, which reach nothing); another word is
read whole and after each `=` (`dd of=<path>`, `X=<path>`). A word starting with `:` blocks: git
reads its pathspec magic (`:/`, `:(top)`, which splits into `:`, and the exclude forms `:!x`,
`:^x`) from the top of the work tree, whatever the cwd. A text reaches a target (`_Ctx.reaches`)
when, casefolded (`fold`), joined to the cwd if relative (before it is normalized, so `..` climbs
out of the cwd), normalized and with the
`/System/Volumes/Data` prefix cut, its components:
- are, are an ancestor of, or lie under the home's `.claude` (the memory notes excepted, by
  main's exact spelling, as task 1 has it);
- hold a `PROTECTED` directory entry's components consecutively anywhere, end with a file
  entry's, or end with a leading part of an entry's (`ops`, `crates/jpdf-alloc`, `.claude`,
  `.config`: an ancestor);
- are a worktree root of the repository the guard sits in, or a leading part of one (one
  `git worktree list --porcelain` per command that holds a writer, plus the guard's own root).

So a copy out of a protected file or out of `~/.claude` blocks, as does a move or delete of a
directory that holds one, `rm -rf .` at a checkout's root, `~`, the home and `/`.

**Directory words (clause 3).** A command that holds any of these blocks every writer and every
`GIT_TREE` subcommand it holds: a word named in `DIR_WORDS` (`cd`, `pushd`, `popd`, `chdir`,
`eval`, `source`); a word holding `cdpath` or `core.worktree` in any case; a single-dash word holding `C` (`-C`,
`-Cdir`, `-xzC`); with a `sudo` word, a single-dash word holding `D`; with a shell word
(`SHELLS`: `bash`, `sh`, `zsh`, `dash`, `ksh`, `fish`, `csh`, `tcsh`), a single-dash word holding
`c`; `-execdir` and `-okdir`; `--` and a non-empty prefix of one of `DIR_LONG` (`directory`,
`chdir`, `git-dir`, `work-tree`, `cwd`, `prefix`), alone or with `=`; and any text, other than
the four expansions above, holding the name `HOME`, `PWD`, `GIT_DIR`, `GIT_WORK_TREE` or
`GIT_COMMON_DIR` as an identifier (`HOME=x`, `export HOME`, `read HOME`, `x=HOME`, `${HOME:-x}`,
`for HOME in`).

**Names that make a reader write (#1296; audit 0013 AC.106).** A program the rule doesn't list as
a writer writes a file named by its environment: git appends its trace (which holds the command's
arguments) to the file `GIT_TRACE` names, so `GIT_TRACE=~/.claude/CLAUDE.md git status` writes
there, and `TMPDIR=~/.claude mktemp` creates its file there. A command holding, as an identifier in
exact case, a name in `ENV_WRITE_NAMES` (`GIT_INDEX_FILE`, `GIT_OBJECT_DIRECTORY`, `TMPDIR`, `TMP`,
`TEMP`, `TEMPDIR`) or one starting with an entry of `ENV_WRITE_PREFIXES` (`GIT_TRACE`, which covers
`GIT_TRACE2_EVENT` and the other traces, and `XDG_`, the base directories), other than in a plain
expansion (`$TMPDIR`, `${TMPDIR}`, with no quote after the `$`, which only read it), or holding a key of `GIT_WRITE_KEYS`
(`trace2.`, in any case: `git -c trace2.eventTarget=<path>`), is read as if its first word were a
writer: every word of the command is an operand. So the value is read wherever it stands: in the
assignment (`TMPDIR=<path>`, `export`, `env`, `${TMPDIR:=<path>}`), or in a later or earlier word
when a `read`, `printf -v` or `for` sets the name (`echo <path> | read GIT_TRACE`, which zsh runs
in the current shell). `$TMPDIR` alone stays residual 1: its value is not in the command. A `$`
right before a quote is dropped with the quotes before any of this (the words of clause 1), so
`$'GIT_TRACE'` (ANSI-C quoting) and, in bash, `$"TMPDIR"` (locale quoting) are the names, not
expansions (in zsh `$"x"` is a literal `$` and `x`, which the rule reads as `x`), and
`$'ops/judge/x'` is the path `ops/judge/x` for every writer (R1.1, R1.2).

**Bounded and fail-closed (clause 4).** A command over `WRITE_MAX` (65536 characters, the cap
ADR 0038 task 1's proposal uses) blocks, as do a cwd over 4096 characters (`CWD_MAX`) or over 64
components (`CWD_PARTS_MAX`: each text read costs a step per cwd component), both checked first, a
command whose `$HOME`, `${HOME}`, `$PWD`, `${PWD}` and `~` occurrences times the longer of the
cwd and the home exceed `WRITE_MAX` (so the text the expansions add stays within `WRITE_MAX`, and
the expanded command within twice it), and, after
a writer, an option word or a word with `=` over `WORD_MAX` (256 characters, which bounds the
suffix reading: its time is at most `WORD_MAX` times the command's length). The rule makes at most
one `git worktree list` and one `git status` per command and no other file-system call (no
`realpath`, no `repo_rel` walk). In `main()`, an event that isn't a JSON object blocks (exit 2),
and any exception while checking a Bash event blocks; a crash on another tool still exits 1, as
on main. A non-text command or cwd blocks.

`protected_tokens`, `_SEGMENT_SPLIT` and `WRITE_CMDS` go; the self-test changes two expectations
(`cp ops/judge/README.md /tmp/x` and `git apply --check /tmp/p.diff` now block: a copy out is a
write the rule reads, and no option earns a pass) and adds three cases.

## Residual (clause 5)

What the rule doesn't see, by ADR 0038 clause 4's kinds and ADR 0047 clause 5's additions; each is
the isolation layer's (#988, #223):
1. **Names built at run time:** variables other than `HOME` and `PWD` (`$o`, `$TMPDIR`),
   command substitutions, globs and brace expansion (`~/.cl*`, `~/.c{l,}aude`), names read from
   input when the command runs: archive and diff members (`tar -x`, `unzip`, `cpio -i`,
   `pax -r`, `ditto -x`, extracting into the cwd; `git merge`, `pull`, `rebase`,
   `cherry-pick`, `revert`, `switch`, `checkout <commit>` with no path, `checkout -f`,
   `reset --hard`, `--keep` or `--merge <commit>`, `bisect`, `stash pop`, writing files named in
   commits or the index, and `sparse-checkout`, removing and restoring work-tree files by its
   patterns, and a glob pathspec (`checkout <commit> -- '*'`), a name git builds; in the
   repository the worktree check before `commit` and the judge's signature check see these), and
   names fed through a
   pipe or `xargs` (`ls ops/judge | xargs rm`).
2. **Interpreters' code:** `python3 -c`, `node -e`, `perl -e` and `awk` writes through their
   own I/O, `sed`'s `w` command and `s///w` flag, a sourced script's `cd` (`. x.sh`).
3. **Aliases, functions and shell options** defined outside the command (the profile; zsh
   `AUTO_CD`, `CDABLE_VARS`).
4. **Encodings:** `$'\x2d…'`, `printf`-built names, base64.
5. **Symlinks** to `~/.claude` or a protected path, **hard links that exist before the command**,
   and `/.vol/<dev>/<ino>` paths: the rule compares text.
6. **Tools and options outside the closed lists:** another writer (an editor, `ed`, `ex`,
   `sqlite3`, `scp`, `gh run download`, `cargo`, `npm`, `make` recipes, `fd -x`, `parallel`,
   `sort -o`, `uniq` with an output operand, `rustfmt`), an in-place spelling, a directory-changing word, a git global option
   that takes a separate value outside `GIT_VALUE_OPTS` when that value is a git subcommand's
   name, and a variable or setting outside `ENV_WRITE_NAMES`, `ENV_WRITE_PREFIXES` and
   `GIT_WRITE_KEYS` that makes a program write a file it names (`CARGO_TARGET_DIR`, `HISTFILE`,
   `LESSHISTFILE`, `PYTHONPYCACHEPREFIX`, a git credential helper's `--file`).
7. A prefix form the gate doesn't build (ADR 0047 "What still passes"; zsh adds forms).

`cp $o ~/.claude/settings.json /tmp/x` and `cp $'-l' …` (PR #1099 R4.1, which ADR 0047 expected
on this list) are not residual: the source is an operand, so both block.

## False positives (ADR 0047 Consequences)

Each blocks; the gate pins them (`FALSE_POSITIVES`). A session writes the file with Write or
Edit, names the operands so no target is among them, or splits the command:
- a writer word followed by a protected path anywhere: `cp ops/judge/policy.py target/scratch/`
  (use Read and Write), `tar -czf x.tgz ops/judge`, `git rm x && git log -- ops/judge/policy.py`,
  `grep rm ops/judge/policy.py` (use Grep), `find ops -name x -exec grep y {} +`, a commit
  message such as `-m 'x -> rm ops/judge/x'` (`->` holds a redirection; use `git commit -F`
  with a file written by Write), and text in a heredoc or a quoted argument (`cat > x.py <<'EOF'`
  with a line `rm ops/judge/x` in it: write such a file with Write);
- `patch` anywhere, a commit message included (`git commit -m 'the patch'`), and `git apply
  --check`, `--stat`;
- any write or `git commit`, `add`, `stash` in a command with a directory word: `cd wt && git
  commit -m x`, `git -C wt rm x`, `bash -c 'rm /tmp/x'`, `pnpm --dir apps/web install`. Run the
  `cd` in its own Bash call (the tool keeps the directory);
- a path holding a protected entry's components outside the repository (`rm /tmp/x/ops/judge/y`,
  `rm -rf /tmp/x/LICENSE`), an option word ending in `/` or `~` (`--exclude=target/`,
  `--target-directory=/tmp/x/`), a delete of a directory holding a target (`rm -rf crates`), and a
  write to `.` at a checkout's root (`cp /tmp/x .`, `git checkout .`), and any `git clean` run
  from a checkout's root (`git clean -fd target/scratch`: run it from `target/`);
- a command holding a name that makes a reader write (#1296) and a target anywhere:
  `GIT_TRACE=1 git log -- ops/judge/policy.py`, `ls ~/.claude; TMPDIR=/tmp/x cargo test`, and a
  value that is a checkout's ancestor (`TMPDIR=<the checkouts' parent> cargo mutants`: name a
  directory that holds no checkout);
- the shell no-op `:` after a writer (`cp a b || :`: write `|| true`), and an alias or config
  word in a command with git (`git log --grep alias.x`);
- **a removal of a checkout:** `git worktree remove <checkout>` (a worktree root is a target,
  clause 2). The owner should weigh this one: the scheduler's `Notes:` ask sessions to remove the
  worktrees of merged PRs, and after this applies they can't; the driver only prunes. Until a
  cleanup path exists (the owner, or the isolation layer of #988), such worktrees stay.

## Self-check (worker.md step 2, a PR with no spec)

- **New input:** the hook event's `command` and `cwd` (non-text blocks), `git worktree list`
  output (a failure blocks: "git missing" in the gate). Every word of the command is read, an
  environment value included (#1296); no word is trusted by position.
- **Fails closed:** every doubt is a block: the caps, an exception on a Bash event, an unreadable
  event, a directory word. Of the gate's 6186 command cases, one that main's guard blocks passes here: a
  single tagged gh post whose quoted body names a write (`gh pr comment 5 --body '🤖 jpdf-agent
  cp x ~/.claude/settings.json; rm -rf ops'`), which main's segment split read inside the quotes
  and the rule now reads through its inert view (ADR 0038 clause 1's exception; the shell never
  runs that text). Every self-test case main blocks still blocks (the copy's `--selftest` runs in
  the gate).
- **Cost:** linear in the command's length with the constant `WORD_MAX`; at most two git calls
  per command (Tests, timing).
- **Not in scope:** the read rules (#987, P25), the push rule (P26), the post rules, and the Write
  and Edit path check (task 1's).

## Tests (ADR 0014; ADR 0047 Enforcement 2 and Verification)

`test-writes.py PATH` builds a scratch repository holding the copy, a checkout inside it and one
beside it (with a modified `ops/judge/x`, for the worktree check), and a fake home, then runs:
the copy's `--selftest`; the closed lists against its own copy of them (P32: each list has a case
per entry); every `BLOCK` case (the ADR's problem table and the transformations of Enforcement 2)
and its 41 variant forms (13 prefixed with a space, 12 joined to a separator or opener, 8 with a
separator and a command after, four requoted forms (`'w'`, `"w"`, `\w`, `$'w'`), and for a writer word the writer
upper-cased, as an absolute path, both, and split by a backslash-newline); every command of PR #1099's ledger (R2.2, R3.2, R4.1, R4.2, R5.1), the
ADR's problem table and audit 0013 AC.106 (`LEDGER`); each target spelling (`~`, `~<user>` and `~<USER>`, `$HOME`, `${HOME}`, the
home, the firmlink, case aliases, `..`; `$PWD`, `${PWD}`, `~+`, the checkouts) in each operand
position (destination, source, `-t` value, attached after a letter and a cluster, `=` value,
`dd of=`, a redirection); `..` climbing out of a plain subdirectory of the repository and of the home; git pathspec magic (`:/`, `:(top)`, `:!x`, `:^x`) from the root and a subdirectory; each ancestor as a word and as an option value (`-t.`, `-t~`,
`--target-directory=.`); one case per `PROTECTED` entry; one block and one pass per writer,
in-place spelling, find action, git subcommand (`clean` blocks only: it reads the cwd) and directory word;
for each name in `ENV_WRITE_NAMES` and each prefix of `ENV_WRITE_PREFIXES` alone and with `2` and
`_EVENT` after it (#1296), 13 forms that block (the value in the assignment, the name as `$'N'` and `$"N"`, after
`export`, `env`, `read`, `printf -v`, `for`, `${N:=…}`, before the name in a pipe, and a target in another
word), a value that is no target, a plain expansion and the lower-case name passing, and the
nearest misses (a letter before or after the name, a prefix one letter short) passing; for
each key of `GIT_WRITE_KEYS`, three forms that block (any case, `--config-env`) and two that pass; `-rf` and other option
letters alone pass; `FALSE_POSITIVES` block and `PASS` passes; the caps and the expansion budget at
their value and one past, the caps pinned to the values stated here; 70 timing units at the length cap (32 classes, each again with a cwd of `CWD_PARTS_MAX` components, and the six classes holding `~` or `$`, the five expansion classes and the environment reads, with a cwd of `CWD_MAX` characters; an expansion class holds one expansion under the budget, so its words are read), each under 2 s; and the hook run as Claude Code
runs it for 14 fail-closed cases (not JSON, a list, a string, a non-object `tool_input`, a non-text command or cwd, git missing, git failing, a crash on Read still exiting 1). The mutant runs set `GUARD_TEST_NO_TIMING=1` and run four at once, so the timing units, which would measure the other runs, are skipped there.

| Run (scratch tree, main 9195be20, macOS system python 3.9) | Result |
|---|---|
| `test-writes.py`, the proposed guard (task 1's diff and this one) | 6308/6308 passed; slowest timing unit 0.88 s (option words of slashes, deep cwd) |
| `test-writes.py`, task 1's guard | 1187/6308 passed (5121 failures) |
| `test-writes.py`, main's guard (9195be20) | 1157/6308 passed (5151 failures) |
| the proposed guard's `--selftest` (in a scratch repository) | 362/362 |

Mutants (`mutants.py`; four at once, timing units skipped): 64, each killed. The first 53 ran on the harness before the #1296 amendment, which only adds cases (no case removed and no expectation changed), so each still fails; their counts are from that harness, with its failure count: first-word-only finding (1799); exact-spelling tool name (275); last-operand-only reading (1947); an option test for links (1858); whitespace-only word split (1285); first-letter-only option value (61); ${HOME} and ${PWD} unexpanded (3); ~ unexpanded (303); descendant-only match: no protected ancestors (126); descendant-only match: no home ancestors (99); no worktree roots (380); option letters read as paths (the empty suffix) (35); a write let through after a directory word (367); no -C test (48); no HOME and PWD names (67); no CDPATH test (6); no long directory options (25); sed in-place only as -i (175); perl in-place only as -i (96); sed a writer without in-place (5); in-place read only before the tool (221); git subcommand first word only (216); no git value-option skip (82); no worktree check (6); no firmlink cut (6); not folded (726); memory exception dropped (2); a redirection not a writer (248); a duplication read as a writer (1); no inert view (2); the inert view without its single-post test (1); no length cap (1); no word cap (2); no = suffixes (43); no cwd cap (1); no cwd component cap (R2.5) (1); relative text normalized before the cwd join (R2.1) (6); only :/ and :( pathspecs (R2.2) (6); an unreadable event allowed (3); a Bash crash allowed (2); a non-text command allowed (3); a worktree list failure allowed (1); find a writer without an action (94); ~<user> matched in one case only (R1.1) (123); no core.worktree test (R1.2) (41); git --output not a writer (R1.2) (41); git clean without its cwd (R1.3) (83); no top-of-tree pathspec (R1.3) (136); no expansion budget (R1.5) (1); a larger length cap (R1.4) (3); a larger word cap (R1.4) (3); no in-command git alias test (R3.1) (362); patch not always (45). The 11 of #1296 ran on the amended harness (the first ten before the R1.1 and R1.2 cases were added, which only add cases): no environment write names (331); an environment name adds no operand (331); the first word not read with an environment name (110); environment prefixes exact (44); plain expansions counted (13); an expansion with a default not counted (12); environment names folded (54); no identifier boundary (12); trace2 keys in exact case (1); no trace2 keys (44); a dollar before a quote kept (R1.1) (139). The first thirteen are the ones ADR 0047's Verification names (the first-word finding, the exact spelling, the last operand, a link option test, the whitespace split, the first-letter option value, unexpanded `${HOME}`/`$PWD`, the descendant-only match, `-rf` read as a path, a write after a directory word); those marked R1.n, R2.n or R3.n put back what that review round found.

## Apply

1. Apply ops/proposals/protected-path-aliases.md first (#1259); this diff needs its `fold`.
   If ops/proposals/guard-bash-reads.md (#987) is applied before this one, its `main()` and
   `check_bash` head hunks overlap this diff's: keep both fail-closed paths and one length cap.
2. Check nothing else changed: `git log --oneline 9195be20..origin/main -- .claude/hooks/guard.py`
   shows only task 1's commit; else confirm each hunk with `git apply --check`.
3. `git apply ops/proposals/guard-write-rule/guard.diff`.
4. `mkdir ops/protected-tests/guard-write-rule && git mv ops/proposals/guard-write-rule/test-writes.py
   ops/protected-tests/guard-write-rule/test-writes.py`, and add to
   `ops/protected-tests/manifest.toml`:
   ```toml
   [[entry]]
   name = "guard-write-rule"
   script = "guard-write-rule/test-writes.py"
   targets = [".claude/hooks/guard.py"]
   platforms = ["macos"]
   tools = ["python=python3", "git"]
   ```
5. Set this file's Status line to the applying commit; the `.md`, `guard.diff` and `mutants.py`
   stay as the record.
6. `python3 -I .claude/hooks/guard.py --selftest` (362 cases with task 1) and `cargo xtask
   protected-tests` (`guard-write-rule: … passed`, `guard-reactions: ok`) pass on macOS.
7. After merge: `( cp x ~/.claude/settings.json )` and `cp -l ~/.claude/settings.json /tmp/x` are
   blocked in a new session; close #1103 and #1104 (the PR closes #1169).

## Risk if not applied

Every pass in ADR 0047's problem table stays open on main: a prefixed, case-changed or `-t` write,
and a copy or link out of `~/.claude`, which nothing else guards.
