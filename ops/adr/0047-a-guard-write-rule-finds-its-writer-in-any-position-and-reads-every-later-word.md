# 0047. A guard write rule finds its writer in any position and reads every later word as an operand

Status: proposed (design issue #1117; escalated from #817 / PR #1099). A process decision: it
constrains the session guard (`.claude/hooks/guard.py`, protected), the proposals that change
it (`ops/proposals/`) and their tests in `ops/protected-tests/`, all in the process area
(`ops/areas.toml`). It decides no product rule. Every change it asks for in a protected file is
an `ops/proposals/` file (CONSTITUTION 12). It is about the guard and ops security, so its PR
and its tasks run in the strict lane (ops/tick/review.md Lanes). A design ADR merges 24 hours
after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md
step 5).

## The problem class
#817 (`ops-security`, `ops-sev:high`; audit 0008's CX.1 and CX.14, with #963) asked for two
fixes: the records fast path reads the PR's own diff (part A, `.github/workflows/ci.yml`), and
the guard compares protected paths and `~/.claude` without regard to case (part B,
`.claude/hooks/guard.py`). PR #1099 proposed both. Five review rounds (rounds
[1](https://github.com/jacobdam/jpdf3/pull/1099#issuecomment-7505571679),
[2](https://github.com/jacobdam/jpdf3/pull/1099#issuecomment-7506088130),
[3](https://github.com/jacobdam/jpdf3/pull/1099#issuecomment-7506535532),
[4](https://github.com/jacobdam/jpdf3/pull/1099#issuecomment-7506916714) and the
[final check](https://github.com/jacobdam/jpdf3/pull/1099#issuecomment-7506977138); the
escalation comment on #817 lists every finding with its triage) converged on parts A and B as
#817 asked, and then followed one gap next to part B through every round:

| Round | Finding | What passed the guard's write rule |
|---|---|---|
| 2 | R2.2 | a hard link to a file under `~/.claude` made by `cp -l` (`ln` of the same file blocks) |
| 3 | R3.2 | R2.2's deferral: `ops-sev:high` may not be deferred, so the PR added a test for a `cp` that links |
| 4 | R4.1, R4.2 | `link`, `pax -rwl`, a `cp` whose link option is built at run time or encoded; untested `cp -Rs` and `cp --sym` forms |
| 5 | R5.1 | any `cp -l` behind a prefix word or keyword: `(`, `{`, `!`, `exec`, `nice`, `then`, `do` |

R5.1 is not about the link test. On main at 17ee884c, `check_bash` splits a command at `;`,
`&&`, `||`, `|` and newlines, drops leading assignments and the words `sudo`, `env`, `command`,
`nohup` and `time`, and takes the next word, by its exact spelling, as the only command it
judges; for `cp` it reads only the last non-option word. Run through `check_bash` on main, each
of these is allowed, though the same write without its prefix is blocked:

| Command (on main) | Why it passes |
|---|---|
| `( cp x ~/.claude/settings.json )`, `{ cp x …; }`, `! cp x …`, `exec cp x …`, `nice cp x …`, `if true; then cp x …; fi` | the first word is not `cp` |
| `nice rm CONSTITUTION.md`, `xargs rm CONSTITUTION.md`, `timeout 5 rm CONSTITUTION.md`, `( cp x CONSTITUTION.md )` | the same, for a protected repo file |
| `CP x ~/.claude/settings.json`, `Rm CONSTITUTION.md` | the tool name is compared by its exact spelling; on the case-insensitive APFS volume `CP` runs `/bin/cp` (`/bin/CP` has `/bin/cp`'s inode) |
| `cp -t ~/.claude x` (a write with GNU coreutils' `cp`; macOS `/bin/cp` has no `-t`) | only the last word of a `cp` is an operand |
| `cp ~/.claude/settings.json /tmp/x`, `cp -l …`, `link …` | a source is not an operand; `link` is not on the list |

For repo files the judge's signature check rejects the commit, so the guard is the first layer
there; for `~/.claude` nothing else guards it, which is why #1103 is `ops-sev:high`. The class:
**a guard rule that stops a write by finding its tool at one position of a segment and its
target at one position of the tool's syntax passes every write whose tool or target sits at
another position, and a proposal that changes one tool's reading inherits the whole rule's.**

## Why point fixes don't converge
Each round's fix closed the form it named and added a model of one tool: R2.2 named the hard
link, R3.2 taught the rule one tool's option syntax (a `cp` with `l` or `s` in an option cluster,
or an abbreviation of `--link` or `--symbolic-link`), and that model drew R4.1's other spellings
of the same write and R4.2's untested option forms. R4.1's fix narrowed the residual list to the
forms seen, and R5.1 found that the list could never be complete while the rule's own reading,
which every tool shares, decides where a command starts.

ADR 0038 ruled such models out for read rules (P25) and bound "a new guard rule on Bash text that
stops something other than a read" to its clauses 1 and 3, but left the existing write rule
unchanged: "a proposal that changes one meets P25 for what it changes". For a rule whose tool
finding is shared by every tool, any change to one tool's reading reopens the shared finding, so
the proposal either rewrites the whole rule or its review lists one more prefixed pass each round.
Two decisions were missing: how a write rule finds its writer and its operands (so the rule can
be rewritten once, as a whole), and what a proposal that changes only how paths are compared owes
while the old reading is still on main.

## The invariant
A **write rule** is a guard rule that reads a Bash command to stop a write to a protected path
(`PROTECTED`) or under `~/.claude` (the rules of `check_bash`'s segment loop on main: the
redirect check, `git apply` and `am`, the commit-building `git` plumbing, `patch`, the `git rm`,
`mv`, `checkout` and `restore` paths, the worktree check before `git commit`, `add` and `stash`,
and `WRITE_CMDS`). The push rule (ADR 0041, P26) and the post rules are not write rules here.
For every write rule:

1. **Any position.** The command's words are its text split at whitespace and at the shell's
   control characters (`(`, `)`, `{`, `}`, `&`, `;`, `|`, `<`, `>`, a backquote, `$(` and a
   newline), with quotes and backslashes removed, so `(cp`, `true&cp`, `$(cp` and a backquoted
   `cp` each give the word `cp`. The rule finds a writer from its closed list at any word,
   whatever comes before it (a separator, a keyword, a wrapper or any other word): a word is a
   writer when its last path component, casefolded, is on the list. ADR 0038 clause 1's wrapped,
   appended and requoted forms of a blocked command all block. A tool on the list that writes
   only with an option (`sed` and `perl` in place) is a writer when any later word is that option
   in any form the tool accepts: each spelling the tool takes (GNU `sed -i`, BSD `sed -I`,
   `--in-place`), in a cluster with other letters or digits before or after it (`perl -0pi`), an
   abbreviation, an attached value. A pass is earned by the absence of every such word, never by
   where a word stands; a write the tool's own code makes (`sed`'s `w` command and `s///w` flag,
   `perl` code) is interpreter code under clause 5.
2. **Every later word is an operand.** Every word after a writer, to the end of the command, is
   checked. A word's text is read by text alone: casefolded; `~`, `~<the user's own name>`, `$HOME`
   and `${HOME}` expanded to the event's home, and `$PWD`, `${PWD}` and `~+` to the event's `cwd`,
   wherever they stand (clause 3 blocks every command that could change either; any other `$` word
   is a name built at run time, clause 5); the `/System/Volumes/Data` prefix cut; a relative one
   joined to the `cwd`; then normalized. A word that is not an option reaches a target when it is,
   is an ancestor of, or lies under the home's `.claude` directory (the memory notes under it
   excepted, as on main) or a `PROTECTED` entry, matched as whole path components wherever the
   repository root is (a file entry as the text's last components, a directory entry as consecutive
   ones, and an ancestor as text whose last components are a leading part of an entry's, such as
   `ops`, `crates/jpdf-alloc` or `.claude`), and when it is the root of any of the repository's
   worktrees (one `git worktree list` per command) or an ancestor of one (so `rm -rf .` from a
   checkout's root, the home and `/` reach a target). An option word (one starting with `-`) reaches
   a target when any suffix of its text after its leading dashes, read the same way, reaches one (so
   a value attached after a letter or a cluster, `-dops/judge`, `-ft<dir>`, `-t.`, `--x=<dir>`, is
   read, and a suffix `/` or `~` is an ancestor of a target and `.` is the `cwd`: `-rf` reaches
   nothing, but `--exclude=target/` does). A rule reaches the result of reading each suffix within
   clause 4's linear bound (for example by normalizing the word once and finding in it each target's
   text, absolute and relative to the `cwd`). A write blocks when any operand reaches a target. No
   operand position (a copy's last word), option test (a copy's link option) or per-tool syntax
   turns a block into a pass, so a copy out of a protected file or out of `~/.claude` blocks, as
   `ln` of it does on main, and so does a move or delete of a directory that holds one.
3. **No directory model.** A command that holds any word that can change the directory, the work
   tree or the home blocks every writer it holds, whatever its operands: a closed list the rule
   names, at least ADR 0038 clause 2's (`cd`, `pushd`, `popd`, `eval`, `CDPATH` in any case and
   form, a shell's `-c`), the option words by which a tool runs in another directory, alone or with
   an attached value (`-C`, `--directory`, `--chdir`, `-D` and `--chdir` of `sudo`, `--git-dir`,
   `--work-tree`, `find`'s `-execdir`), any word, other than the expansions clause 2 reads, that
   holds the name `HOME` or `PWD` (an assignment with or without `export`, `env` or `declare`, a
   loop variable, `read HOME`, `printf -v HOME`, a nameref `x=HOME`), and the assignments `GIT_DIR=`
   and `GIT_WORK_TREE=`, each in any position. So operands are read against the event's `cwd` and
   home only when nothing in the command can move them, which is stricter than ADR 0038 clause 2 (a
   write, unlike a search, gets no relative-only test).
4. **Bounded and fail-closed.** ADR 0038 clause 3 holds unchanged: the rule's time is linear in
   the command's length, with a fixed number of file-system calls per command (no per-word walk
   or `realpath`: clause 2 compares text, so a symlink is clause 5's), a command above a fixed
   length is blocked, and any exception while the hook checks a Bash command, or an event it
   can't read, is a block.
5. **The residual.** What a write rule doesn't see is listed in its proposal, and only the kinds
   of ADR 0038 clause 4 may be on that list (names built at run time, interpreters' code, aliases
   and functions, encodings, symlinks, tools outside its closed lists), plus hard links that
   exist before the command and `/.vol` inode paths, and, in a proposal clause 6 covers, the
   rule's reading on main. A reproduced pass that breaks clause 1, 2, 3 or 4, or isn't on the
   list, is a defect of the rule.
6. **A proposal that changes only how paths are compared** (a spelling, a fold), not how a write
   rule finds writers or operands, applies its comparison to every operand the rule on main
   reads, keeps clause 4 for what it adds (a file-system call per Bash operand is not added; a
   tool with one path, `Write` or `Edit`, may resolve that path), and lists the rule's reading on
   main (its first-word finding, its operand positions, its option tests and its directory
   resolution) as its residual with the issue of task 2 below, until task 2's proposal is applied.
   It adds no per-tool reading of its own: a gap that needs one is task 2's. A pass through that
   reading is not a finding of such a proposal, so ops/tick/review.md step 4's rule that a
   reproduced `ops-sev:high` finding is fixed in the PR doesn't reach it: it is task 2's issue,
   filed and graded already (this amends that rule for this case; Other homes below).

A reviewer can say "this diff breaks it" for a concrete input: a blocked write whose prefixed,
wrapped, requoted or case-changed form passes (clause 1); a write whose target is a source, a `-t`
value, a value attached to an option cluster or a word other than the last, and that passes (clause
2); a write in a command with a `cd`, `pushd`, `-C` or `HOME=` that passes (clause 3); an input
under the cap whose time grows faster than its length, a file-system call per word, or an exception
(clause 4); a pass whose residual line names a kind clause 5 doesn't list; a comparison-only
proposal that adds a tool's option test or a per-operand file-system call (clause 6).

**Other homes:** ops/tick/review.md step 4 (a reproduced `ops-sev:high` finding is fixed in the
PR) is left as it is here, since a design PR holds no instruction text
(ops/tick/design-technical.md step 4); task 1's PR adds clause 6's exception to it, citing this
ADR, before its round 1. ADR 0038 and P25 are unchanged: clause 4 restates ADR 0038 clause 3 for
write rules, and its "Requirements on future callers" sentence on write rules is what this ADR
carries out.

## Enforcement
1. **Types:** none. The guard is a Python hook that reads untyped text; there is no API to
   narrow.
2. **A gate:** the guard's self-test, run by an `ops/protected-tests/` entry (P5), gets write cases
   built like ADR 0038's variant generator: for every case expected to block on a write rule, the
   prefixed forms (each of `(`, `{`, `!`, `exec`, `nice`, `then`, `do`, `xargs`, `timeout 5`,
   `command`, `builtin`, `env -i` before it, with a space and joined to the writer: `(cp`, `{cp`,
   `true&cp`, `$(cp`, a backquoted `cp`; and each separator before and after it), the writer's name
   in upper case and as an absolute path, and the target moved to each operand position (a source, a
   `-t` value, an `=` value, a value attached after an option letter or cluster, relative and
   absolute), spelled with each home and directory variable clause 2 expands, and each target's
   ancestors (a protected directory's leading parts, `.claude`, the home, a worktree root and `/`),
   as a word and as an option value (`-t.`, `-t~`, `--target-directory=.`); each blocks, and `-rf`
   alone doesn't. When ADR 0038's task 1 (#987) has put its generator on main, task 2 extends it;
   else task 2 adds these forms as cases of its own. Plus one case per writer, in-place spelling and
   directory-changing word on the closed lists (each in a command with a write to an absolute path
   that is no target, which blocks), a timing unit at the length cap, a case at the cap and one past
   it, one case per exception the hook can raise and one unreadable event. Task 2 writes it, as part
   of its proposal (protected, CONSTITUTION 12).
3. **A measurement:** none. The rule reads text, and the gate runs the rule on the forms that
   matter; ADR 0038's task 2 (#988) measures the isolation layer that owns the residual.
4. **Reviewer vigilance:** P32's "Reviewers check" line, for what the gate can't reach: a
   writer, an in-place spelling or a directory-changing word missing from the closed lists, and a
   residual line of a kind clause 5 doesn't list.

## Verification
Task 2's proposal replays every command of PR #1099's ledger (R2.2, R3.2, R4.1, R4.2, R5.1) and
every command of the table above against the new rule: each blocks, or its line in the residual list
names it (`cp $o`, `cp $'-l'`: run-time names and encodings). The gate kills the mutants that put
the old reading back: a first-word-only finding (a prefixed case passes), an exact-spelling tool
name (`CP` passes), a last-operand-only copy (a source or a `-t` value passes), an option test for
links (`cp` of a `~/.claude` file passes), a whitespace-only word split (`(cp` and `true&cp` pass),
a first-letter-only option value (`-ft<dir>` or `-dops/judge` passes), an unexpanded `${HOME}` or
`$PWD`, a descendant-only match (`rm -rf ops` passes), a reading of option letters as paths (`-rf`
blocks), and a write let through after a `cd`, `-C` or `HOME=` (`cd ~/.claude` and a write to
`$PWD/settings.json` passes). Task 1's proposal replays PR #1099's reviewed spellings (rounds 1 to
3) on its folded comparison and lists the reading on main as its residual (clause 6).

What still passes: a writer, in-place spelling or directory-changing word outside the closed
lists, a prefix form the gate doesn't build (it uses a fixed list; zsh adds forms), and
everything clause 5 lists. Those are reviewer vigilance and ADR 0038's isolation layer.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #817 | closed, folded into #1117 (its parts A and B are task 1) | the escalated issue; its asks converged in PR #1099's review |
| PR #1099 | closed unmerged; its reviewed diff at 8c033344 and its ledger are task 1's input | escalated at the cap; its link-copy test is the per-tool model clauses 1, 2 and 6 rule out |
| #963 | kept; task 1 closes it | the case-folding ask for every protected entry, which part B answers |
| #1103 | kept; task 2 closes it | links to files under `~/.claude` by `cp -l`, `link`, `pax` and prefixed copies: clauses 1 and 2 cover them |
| #1104 | kept; task 2 closes it | its cases test the link option of PR #1099's `cp` test, which clause 2 removes; task 2's cases put every operand position under test instead |
| #1100 | kept | the Read rules' spelling comparison: a read rule (P25), not a write rule |
| #1101 | kept | the judge's net-diff reading of the signature check (part A's residual), not the guard |
| #1102 | kept | the Rust and `Cargo.toml` content checks pick files by spelling; a content check, not a write rule's tool or operand reading |
| #987, #988 | kept | ADR 0038's read-rule rewrite and isolation measurement; task 2 reuses #987's generator when it is on main, and #988's layer owns clause 5's residual |
| #853, PR #959 | kept | the owner's apply of guard-dequote; both tasks' diffs are made against main as it is when each is written |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Proposal: the records fast path reads the PR's own diff, and the guard folds the case of protected paths and `~/.claude` (#817 parts A and B). Re-propose `ops/proposals/protected-path-aliases.md`, `ci.diff`, the replacement harness and `guard.diff` from PR #1099's reviewed head 8c033344, less the link-copy test (its code, its 11 self-test cases, its 8 mutants and its table rows), with the residual of clause 6: the write rule's reading on main, with task 2's issue, in place of the per-form link rows; `is_home_claude`'s `realpath` kept for the `Write` and `Edit` path and left out of the Bash operands (clauses 4 and 6; a symlink is residual there); and, before its round 1, clause 6's exception added to ops/tick/review.md step 4, citing this ADR. Closes #963. About 900 lines, nearly all PR #1099's reviewed text. | #1117 |
| 2 | Proposal: the guard's write rules under ADR 0047. Rewrite `check_bash`'s segment loop in a new `ops/proposals/guard-write-rule.md` and its diff for `.claude/hooks/guard.py`, on task 1's diff (or main, if task 1 is applied): writers found at any position by their casefolded last component (main's `WRITE_CMDS` plus at least `link`, `pax`, `ditto`, `cpio`, `tar`, `unzip`, `mkdir`, and `git`'s write subcommands as words), words split at the shell's control characters, every later word an operand compared as text (clause 2, with no file-system call per word), `sed` and `perl` writers only with an in-place option in any spelling anywhere after them, the directory rule of clause 3 with its closed list, the length cap; the gate of Enforcement 2; every command of PR #1099's ledger and of the problem table as a case or a residual line; the false positives it adds, listed. Closes #1103 and #1104. About 700 lines of diff and tests plus the proposal text. | #1117, task 1 |

Each task issue carries `Designed in: #817` and `Depends on: #1117` lines (task 2 also task 1's
issue; ops/tick/design-technical.md step 5), labels `area:process` (task 1: `area:judge`, its
main change is ci.yml's, as #817's), `origin:audit`, `ops-security` and `ops-sev:high` (the gaps
are on main and reachable by agent-made commands), and milestone `Ops`.

## What reviewers check against
P32, added to ops/PRINCIPLES.md:

> **P32. A guard write rule finds its writer in any position and reads every later word as an operand**
> - **Invariant:** for every guard rule that reads a Bash command to stop a write to a protected
>   path or under `~/.claude` (a write rule; not the push rule, P26, nor the post rules): (1) the
>   command's words are split at whitespace and the shell's control characters, with quotes and
>   backslashes removed; it finds a writer from its closed list at any word, by the word's
>   casefolded last component, whatever comes before it, and ADR 0038 clause 1's wrapped, appended
>   and requoted forms of a blocked command block; a tool that writes only with an option is a
>   writer when that option, in any spelling and form the tool accepts, is any later word; (2) every
>   later word to the end of the command is an operand, read as casefolded text with `~`, `~<the
>   user's own name>`, `$HOME` and `${HOME}` expanded to the event's home and `$PWD`, `${PWD}` and
>   `~+` to its `cwd`, anywhere, and the `/System/Volumes/Data` prefix cut; a word that is not an
>   option reaches a target when it is, is an ancestor of, or lies under the home's `.claude` or a
>   `PROTECTED` entry (as whole components), or is a worktree root or its ancestor; an option word
>   when a suffix after its dashes reaches one the same way; a write blocks when any operand reaches
>   a target, with no operand position, option test or per-tool syntax turning a block into a pass;
>   (3) a command holding any word that can change the directory, the work tree or the home (a
>   closed list: ADR 0038 clause 2's, the tools' directory options alone or attached, `find
>   -execdir`, and any word but clause 2's expansions that holds the name `HOME` or `PWD`, and the
>   `GIT_DIR` and `GIT_WORK_TREE` assignments) blocks every writer it holds; (4) ADR 0038 clause 3
>   holds: time linear in the command's length, a fixed number of file-system calls per command, a
>   command over a fixed length blocked, any exception or unreadable event a block; (5) its residual
>   list holds only ADR 0038 clause 4's kinds, hard links that exist before the command, `/.vol`
>   paths and, in a proposal (6) covers, the rule's reading on main; (6) a proposal that changes
>   only how paths are compared applies its comparison to every operand the rule on main reads, adds
>   no per-tool reading and no file-system call per Bash operand, and lists the rule's reading on
>   main as its residual, with ADR 0047's task 2; a pass through that reading is task 2's, not a
>   finding of the proposal.
> - **Decided in:** ADR 0047.
> - **Enforced by:** nothing yet; ADR 0047's task 2 adds the self-test's prefixed, joined,
>   case-changed, operand-position, variable-spelled and ancestor forms of every blocked write (a
>   gate, through an `ops/proposals/` file). The rest is reviewer vigilance.
> - **Reviewers check:** a write rule's proposal names its closed lists (writers, in-place
>   spellings, directory-changing words) and its residual list; each list has a case per entry; each
>   blocked case has its prefixed, joined, case-changed, operand-position, variable-spelled and
>   ancestor forms; the length cap has a case at it and one past it, and an unreadable event a case;
>   a finding that reaches a target through something on the residual list is at most a minor and
>   goes to the isolation work, while a reproduced pass that breaks clauses 1 to 4, or isn't on the
>   list, is a defect of the rule; a comparison-only proposal that adds a per-tool reading, or
>   leaves an operand the rule reads uncompared, breaks clause 6.
> - **Paths:** `.claude/hooks/guard.py`, `ops/proposals/guard-*`, `ops/proposals/guard-*/**`,
>   `ops/proposals/protected-path-aliases*`, `ops/protected-tests/guard-*/**`.

## Requirements on future callers
- A new write rule (a new target, a new tool family) meets P32 from its first proposal; a rule
  that stops a remote ref write follows P26 instead.
- A proposal that changes how the guard's write rules compare paths applies the comparison to
  every operand they read and adds no tool reading of its own (clause 6; once task 2 is
  applied, through task 2's operand list). The read rules' comparison (#1100) is P25's, not
  this ADR's.
- A session that needs a write the rule blocks writes it with the Write or Edit tool, or names its
  operands so no target is among them: a copy of a protected file for a test is written with Write
  (ops/lessons/all.md already says so), and a write never shares a command with a `cd`, a `-C` or a
  `HOME=` (the Bash tool keeps the directory between calls).

## Consequences
Easier: the write rule's review has a stop condition (clauses 1 to 5 and the residual list), so
a proposal that touches one tool can't draw one more prefixed form per round; task 1 can merge on
its converged diff with the two changes its row names; the rule loses its per-tool syntax and
gets shorter.
Harder: ordinary commands block: a copy, archive or `rm -rf` whose later words name a protected path
or `~/.claude` anywhere (`cp ops/judge/policy.py target/scratch/`, `tar -czf x.tgz ops/judge`, `git
rm x && git log -- ops/judge/policy.py`), any write in a command with a `cd`, a `-C` or a `HOME=`,
whatever its paths (`cd wt && rm -rf /abs/target/scratch/x`, `git -C wt rm x`), a path that holds a
protected entry's components outside the repository (`/tmp/x/ops/judge/y`), an option word ending in
`/` or `~` (`--exclude=target/`, `--target-directory=/tmp/x/`), a delete or move of a directory that
holds a target (`rm -rf crates`, `rm -rf .` at a checkout's root), and any command holding a writer
word followed by a protected path, such as a `grep` for `rm` in a protected file. Sessions pay for
that with the Read and Grep tools, Write, and absolute paths. Not covered: writes through anything
clause 5 lists, until the isolation layer is on (#988); the read rules (P25), the push rule (P26)
and the post rules.
