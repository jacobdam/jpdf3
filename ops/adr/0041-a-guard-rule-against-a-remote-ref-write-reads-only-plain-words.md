# 0041. A guard rule against a remote ref write reads only plain words; any shell construct in a command that names a push blocks it

Status: proposed (design issue #1021; escalated from #320 / PR #1020). A process decision: it
constrains the session guard (`.claude/hooks/guard.py`, protected), the proposals that change
it (`ops/proposals/`) and their tests in `ops/protected-tests/`, all in the process area
(`ops/areas.toml`), and the repository rulesets proposed for `ops/rulesets/` (protected). It
decides no product rule. Every change it asks for in a protected file is an `ops/proposals/`
file (CONSTITUTION 12). It is about the guard and ops security, so its PR and its tasks run in
the strict lane (ops/tick/review.md Lanes). A design ADR merges 24 hours after the latest of:
its PR marked ready, its last `ai-review` success, the owner's last `/release`, unless the owner
comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step 5).

## The problem class
#320 (`ops-security`, `ops-sev:high`, found by PR #318's round 1, R1.3): the guard's push check
(`check_bash`, the loop over `\bgit\s+push\b([^;&|]*)`) matches `git push` only as those two
words and then only a fixed flag list, so a refspec with an empty source (`:t/x`), a long-option
prefix, a short-option cluster, a global option before the subcommand, or a push refspec set
through config deletes a remote ref unblocked. PR #1020's proposal measured four of these on
the Mac mini (git 2.50.1, a local bare repository) and replaced the flag regexes with a word walk
that read the shell's word-building steps to find the real push arguments. Five review rounds
(rounds [1](https://github.com/jacobdam/jpdf3/pull/1020#issuecomment-7476483795),
[2](https://github.com/jacobdam/jpdf3/pull/1020#issuecomment-7477051030),
[3](https://github.com/jacobdam/jpdf3/pull/1020#issuecomment-7477848527),
[4](https://github.com/jacobdam/jpdf3/pull/1020#issuecomment-7478667200) and the
[final check](https://github.com/jacobdam/jpdf3/pull/1020#issuecomment-7479446110); the
escalation comment on #320 lists the triages) found 19 findings, 12 of them majors, most of them
a reproduced remote delete. By kind:

| Kind | Findings | What the walk got wrong |
|---|---|---|
| git's own option grammar, and its cases | R1.1, R1.3, R1.4, R2.3, R2.4 | a global option with a separate value (`--attr-source`) hid the subcommand; `remote add --mirror=push` sets a mirror without the config key; closed-list entries, the brace-part strip and the case of `remote` without a case that pins them |
| quotes and escapes | R1.2, R2.2, R2.5, R4.2, R5.1 | quoted or escaped keys and option words, locale and ANSI-C quoting, an escaped quote inside ANSI-C quoting, and the round-4 fix reading an escaped `$` as ANSI-C quoting (a regression) |
| brace expansion and zsh ranges | R2.1, R3.1, R4.1, R5.2 | comma parts that become flags, a preamble and postscript joined to a part (`--{,}delete`), a range end point of `:`, then every character between the end points (`{9..=}` yields `:t/b`) |
| segment splits | R3.2, R4.3, R5.3 | a quoted or escaped separator, a separator inside `$(…)`, a `case` pattern's `)` closing the nesting early |
| the message and the residual list | R1.5, R1.6 | spellings that passed the old check too (brace expansion, the dashed `git-push`, `GIT push`, `\:t/a`) missing from the residual list; a read blocked with a message about setting |

The same happened before: PR #965 (#960's read rules) drew one new misread of the shell per round
and was escalated to ADR 0038, which settled it for rules that stop a read (P25). Its
"Requirements on future callers" says a rule that stops a write keeps clauses 1 and 3 too, but
nothing said how a rule that must find a *specific word* (a delete flag, an empty-source
refspec) among a push's arguments does that without a model of the shell. The class: **a guard
rule against a remote ref write that finds the push's arguments by modelling how the shell builds
words passes every input on which its model and the shell (zsh, which sessions run, or bash)
disagree.**

## Why point fixes don't converge
Each round closed the constructs it named by reading one more of them: R1.5 made the walk read
brace comma parts, which R2.1 got around with a flag inside a part; R2.1's fix read each part as a
whole word, which R3.1 got around by joining a preamble to a part; R3.1's fix read brace edges,
which R4.1 got around with a zsh range end point and R5.2 with the characters between the end
points. R3.2 made the segment split quote-aware, which R4.2 got around with ANSI-C quoting and
nested `$(…)`; R4.2's fix read those, which brought R5.1 (an escaped `$` read as ANSI-C quoting, a
pass that round 4's code blocked), and R5.3 showed that a `case` pattern's paren still closes the
nesting. Every reading exists to let
a command pass: a push whose arguments hold braces, quotes or separators that do not, in fact,
produce a delete. The word-building rules of zsh and bash are larger than any model a hook keeps,
so each round finds the next disagreement, and a disagreement is a pass.

The missing decision is the same one ADR 0038 made for reads, applied to the one place a write
rule needs it: the rule doesn't decide what an expansion produces. A command that names a push
and holds anything the shell would expand, quote, escape or split is blocked whole; only a command
of plain words, which the shell passes to git unchanged, is read word by word.

## The invariant
For every guard rule that stops a write to a remote ref (a delete, a forced update, a mirror push,
a push refspec or mirror flag set through config, a ref deleted through gh; a "push rule"):

1. **Trigger.** Take the command text as the hook receives it, with only the title and body of a
   single plain tagged gh post removed (the texts the guard's inert view removes, ADR 0038 clause
   1's exception) and no whitespace collapsed. Remove each backslash-newline pair (a line
   continuation, which the shell removes before it reads words), then every character that is not
   an ASCII letter, a digit, whitespace, `.` or `-`, and lowercase the rest. The rule fires when
   that text contains an entry of a closed list: `push`, `send-pack`, `mirror`, `remote.` (task 1),
   and `refs`, `delete-branch`, or the words `gh`, `pr`, `close` in a row (task 3). Removing
   characters only joins text, so a quote, an escape or a continuation inside an entry never hides
   it (`pu''sh`, `pu\sh`, `pu` + backslash-newline + `sh`).
2. **Plain or blocked.** A command the rule fires on passes only if every character of that text
   (with the post's title and body removed, nothing else) is an ASCII letter, a digit, the space
   character, or one of `. _ / @ = + : -`. Any other character blocks it: quotes, backslashes,
   `$`, backticks, braces, brackets, parentheses, globs (`*`, `?`), `~`, `!`, `#`, `%`, `^`, `,`,
   `;`, `&`, `|`, `<`, `>`, a tab, a newline or any other control character, anything outside
   ASCII. The rule reads no quoting, expansion or separator: it never decides what one produces.
3. **Every plain word is read.** On a command that passes clause 2, the words are the runs of
   non-space characters, lowercased, and every word is read: the rule keeps no subcommand
   position, no list of options that take a value, and no anchor at a `git` word (so a git
   started under another name, `../g push origin :t/b`, is read too). It blocks when any word
   - starts with `+` (a forced update), `:` (an empty source deletes; a bare `:` pushes every
     matching branch) or `=` (zsh replaces `=name` with a path at run time);
   - is a long option (`--` and a name, with an optional `=value`) whose name is a non-empty
     prefix of an entry of a closed list: `delete`, `delete-branch`, `force`, `force-with-lease`,
     `force-if-includes`, `mirror`, `prune` (git and gh take a unique prefix);
   - is a short-option word (one `-` and more characters) that holds `d` or `f`;
   - holds `alias.` (a git alias set in the command), or `git/refs` (the REST path that updates
     and deletes refs);
   - holds `remote.` and, later, `.push` or `.mirror` (a key set or read through `git config`,
     `-c`, `--config-env` or the `GIT_CONFIG_KEY_<n>` variables).

   The rule that refuses a push to `main` or `master` is not changed.
4. **Over-read only, bounded, fail-closed.** The rule meets ADR 0038 clauses 1 and 3: if it
   blocks a command, it blocks that command with any text before or after it and with any word
   requoted or a character escaped (clause 2 makes this hold by construction: every separator,
   quote and escape is outside the plain set, and clause 1's removal keeps the trigger); its time
   is linear in the command's length with no file-system call; a command it fires on that is
   longer than a fixed cap blocks (task 1 sets the cap, which covers only these commands: the hook
   has no length cap for Bash commands today, and a long tagged gh post doesn't fire the rule);
   an exception blocks.
5. **Residual.** What the rule doesn't see is listed in its proposal, and only these kinds, a
   subset of ADR 0038 clause 4's, may be listed: an entry of the trigger list built at run time
   from text that doesn't hold it after clause 1's removal (brace expansion or a range, a glob, a
   variable, a substitution, an escape sequence); a shell alias or function, or a git alias in a
   config file; a script or an interpreter's code the command runs from a file; a tool outside the
   rule's closed list (a config file written by another tool or an editor, a program that pushes
   by itself). Any other kind needs this ADR amended. A reproduced remote ref write that clause 1,
   2 or 3 should have blocked, or that is not on the list, is a defect of the rule.

A reviewer can say "this diff breaks it" for a concrete input: a command whose cleaned text holds
a trigger entry and a character outside the plain set, and that passes; a plain command with a word
that clause 3 names, and that passes; a reading of any quote, expansion or separator that turns a
block into a pass.

## Enforcement
1. **Types:** none. The guard is a Python hook over untyped text.
2. **A gate:** the guard's self-test, run by its `ops/protected-tests/` entry (P5), gets for the
   push rule: one blocked case per entry of each closed list (each trigger entry, each long option,
   `d` and `f` in a cluster, `+`, `:`, `=`, `alias.`, `git/refs`, `.push` and `.mirror` after
   `remote.`); one blocked case per ASCII character outside the plain set, each in an otherwise
   plain push of a branch (the printable ones written as one space-split string, ops/TICK.md §0;
   the tab, the newline and the other control characters built with `chr()`); cases that pin clause
   1's cleaning and both lowercasings, each allowed by a rule without that step (the first three
   hold no trigger entry literally): `git pu''sh origin :t/12-x`, `git pu` + backslash-newline +
   `sh origin :t/12-x`, `GIT PUSH origin :t/12-x`, `git -c REMOTE.origin.MIRROR=true push origin`;
   a push through another name, `../g push origin :t/12-x`; the commands of PR #1020's measurement
   and of every finding in its ledger, each blocked or named on the residual list; at the length
   cap, a plain push of exactly the cap that passes and one character longer that blocks, and a
   timing unit at the cap for each input class (a plain command, a command that fails clause 2 at
   its last character); and the nearest misses that stay allowed (the plain pushes sessions use:
   `git push -u origin t/12-x`, `git -C <dir> push origin HEAD:t/12-x`). Task 1 writes it for its
   entries and task 3 for the gh ones, each in its proposal (protected, CONSTITUTION 12). ADR 0038
   task 1's variant generator, once on main, covers the requoted and wrapped forms too.
3. **A measurement:** none: a guard rule has no running property a harness could measure. The
   layer the residual falls to is task 2's ruleset, which comes with a test plan the owner runs
   (the agent doesn't change repository settings).
4. **Reviewer vigilance:** P26's "Reviewers check" line.

## Verification
Task 1's self-test replays every command PR #1020 and its 19 findings reproduced: each one holds a
quote, an escape, a brace, a `$`, a separator or a plain word that clause 3 names, so each blocks.
A differential run of the old push check against the new rule over random commands built from the
words both read (as PR #1020 ran it) finds none that only the old check blocks, except a single
plain tagged gh post whose body names a forced push: the old check reads the whole command, the new
rule doesn't read a post's body (clause 1), and that difference is expected. Mutants that put a
model back, or drop a step, fail a case: admitting one more character to the plain set (its
per-character case), collapsing whitespace before clause 2 (the tab and newline cases), testing
the trigger on the text before clause 1's removal (`git pu''sh`), keeping backslash-newlines (the
continuation case), not lowercasing (`GIT PUSH`, `REMOTE.origin.MIRROR`), starting clause 3 at a
`git` word or after a subcommand word (`../g push`, and `git --attr-source x push origin
:t/12-x`, PR #1020's R1.1), a value-skip list, removing a long-option entry or the `=` start test,
and a cap off by one (the boundary pair).

What still passes: a plain-set character the shell expands in a way no case shows, a git or gh
option that deletes or forces a remote ref under a name no closed list holds (a future release),
and everything clause 5 lists. Those are reviewer vigilance and task 2's layer.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #320 | closed, folded into #1021 (its fix is task 1) | the escalated issue; the gaps it names are on main and stay `ops-sev:high` in task 1 |
| PR #1020 | closed unmerged; its measurement, its cases and its ledger are task 1's input (branch `t/320-colon-push`) | escalated at the cap; its diff models the shell, which clauses 2 and 3 rule out |
| PR #318 | merged earlier; reference only | its round 1 (R1.3) found #320 |
| #960 | closed earlier into #966; reference only | the owner's issue on Bash reads, the same class for read rules |
| PR #965 | closed earlier; reference only | #960's proposal, escalated at the cap to ADR 0038 the same way |
| #966, ADR 0038 | kept | the read-rule design this ADR applies to the push rule; task 1 uses its variant generator if it is on main first |
| #853, PR #959 | kept | the owner's apply of guard-dequote: task 1 writes one diff, on PR #959's guard if #853 is still open when it starts (the owner applies #853 first), else on main's |
| #223 | kept | the isolation model as a whole; task 2 is its part for remote refs and links it |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Proposal: the guard's git push rule under ADR 0041. Rewrite `ops/proposals/guard-push-delete.md` and one diff for `.claude/hooks/guard.py` (on PR #959's guard while #853 is open, else on main's): clauses 1 to 4 for the git entries (`push`, `send-pack`, `mirror`, `remote.`), replacing the old flag regexes and PR #1020's walk and `remote_push_config`; the length cap; the self-test cases of Enforcement 2; the differential run against the old check; the residual list (clause 5 kinds only) and the false positives it adds (Consequences); and, for the owner's apply PR to carry so they land with the rule, the new text of ops/TICK.md §0's guard bullet and of ops/tick/review.md's list of post text that trips the guard (Requirements on future callers). Reuses PR #1020's measurement table and reproductions. About 250 lines of guard code, 450 of cases and 250 of proposal text. Lane: strict. | #1021 |
| 2 | Proposal: a ruleset for the agent's branches. Write `ops/proposals/agent-branch-ruleset.md` with a ruleset file for `ops/rulesets/` that refuses deletion and non-fast-forward updates of `refs/heads/t/*` with no bypass actor (the agent and the owner share one account, so a bypass would cover the agent), and a test plan the owner runs with canary branches: a delete and a forced push through `git` and `gh api` refused; a squash merge of a PR from a `t/` branch with the repository's `delete_branch_on_merge` (on today) recorded either way; what the loop does about merged branches if the head-branch deletion stops (a periodic cleanup by the owner, or none). States what it doesn't cover (other prefixes, tags) and links #223. About 200 lines. Lane: strict. | #1021 |
| 3 | Proposal: the guard's gh ref rule under ADR 0041. Write `ops/proposals/guard-gh-refs.md` and its diff on task 1's guard: clauses 1 to 4 for the gh entries (`refs`, `delete-branch`, the words `gh pr close`), so a requoted `gh api` path to `git/refs` (which main's plain `/(contents|git)/` test misses) and `gh pr close` with `--delete-branch` or a `-d` cluster block; its cases (a case per entry, the requoted forms, `gh pr merge N --squash --delete-branch` blocked as an over-read, `gh pr merge N --auto --squash` and `gh pr close N` allowed); its residual list and false positives. About 300 lines. Lane: strict. | #1021, task 1 |

Each task issue carries `Designed in: #320` and `Depends on:` lines (ops/tick/design-technical.md
step 5), labels `area:process`, `origin:review` (#320's), `ops-security` and `ops-sev:high`
(tasks 1 and 3: the gaps are on main and reachable by agent-made text; task 2: its layer is what
the residual falls to), and milestone `Ops`.

## What reviewers check against
P26, added to ops/PRINCIPLES.md:

> **P26. A guard rule against a remote ref write reads only plain words; a command naming a push that holds any shell construct is blocked**
> - **Invariant:** for every guard rule that stops a remote ref write (a push rule), over the
>   command text with only a single plain tagged gh post's title and body removed: (1) it fires
>   when that text, with backslash-newlines and then every character but ASCII letters, digits,
>   whitespace, `.` and `-` removed and lowercased, holds `push`, `send-pack`, `mirror`,
>   `remote.`, `refs`, `delete-branch` or the words `gh pr close`; (2) a command it fires on
>   passes only if every character of the text is an ASCII letter, a digit, the space or one of
>   `. _ / @ = + : -`; (3) on such a command every word, lowercased, is read with no subcommand
>   position, value-skip list or `git` anchor, and a word starting with `+`, `:` or `=`, a long
>   option whose name is a prefix of `delete`, `delete-branch`, `force`, `force-with-lease`,
>   `force-if-includes`, `mirror` or `prune`, a short-option word holding `d` or `f`, a word
>   holding `alias.` or `git/refs`, or one holding `remote.` and then `.push` or `.mirror`
>   blocks; (4) ADR 0038 clauses 1 and 3 hold, with a length cap on the commands it fires on;
>   (5) its residual list names only the kinds ADR 0041 clause 5 lists.
> - **Decided in:** ADR 0041.
> - **Enforced by:** nothing yet; ADR 0041's tasks 1 and 3 add the self-test cases (a gate,
>   through `ops/proposals/` files), and task 2 proposes the server-side ruleset. The rest is
>   reviewer vigilance.
> - **Reviewers check:** a push rule reads no quote, escape, expansion, substitution or separator
>   (a reading that turns a block into a pass is a defect, whatever it gets right); each closed
>   list has a case per entry, each character outside the plain set has a blocked case, clause
>   1's cleaning and both lowercasings each have a case a rule without them allows, and
>   the cap has a case at it and one past it; a finding that writes a remote ref through
>   something on the residual list is at most a minor and goes to task 2's layer, while a
>   reproduced write that clauses 1 to 3 should block, or that isn't on the list, is a defect of
>   the rule; a false positive is listed, not fixed by reading the shell.
> - **Paths:** `.claude/hooks/guard.py`, `ops/proposals/guard-*`, `ops/proposals/guard-*/**`,
>   `ops/protected-tests/guard-*/**`, `ops/proposals/agent-branch-ruleset*`.

## Requirements on future callers
- A session pushes in a Bash call of its own, as plain words: `git push -u origin t/<n>-<slug>`,
  with no `2>&1`, pipe, `&&` or quotes (the Bash tool already shows stderr). A commit message that
  names a push, a refspec or a mirror is written with `git commit -F <file>`, not `-m "…"`. A PR is
  closed with its comment posted first (`gh pr comment`, then a plain `gh pr close N`). Task 1's
  apply puts these in ops/TICK.md §0 and ops/tick/review.md, the files sessions load (P17).
- A search for push text uses the Grep tool, or an unquoted plain word (`grep -rn push ops`).
- A new guard rule against another remote write (a tag, a release, another gh call) follows
  clauses 2 and 4: it blocks a command that names its target and holds any shell construct, and
  reads plain words only.
- Once task 2's ruleset is applied, it is the boundary for agent branches; the push rule stays as
  the first layer and its residual list moves to the ruleset's test plan.

## Consequences
Easier: the push rule's review has a stop condition (the plain set, the closed lists, the residual
kinds), so a round can't keep finding one more shell construct; the rule is small enough to read
whole and to test per character.
Harder: every command whose cleaned text holds a trigger entry falls under clause 2, and the
commonest case is a path, branch or worktree name that holds one: `sed -n 1,40p
ops/proposals/guard-push-delete.md` (the comma), `ls .claude/worktrees/push-x 2>/dev/null`,
`gh pr view t/12-push-x --json state,mergeable`, `pushd`. Also: a push with `2>&1`, a pipe or
`&&`; `git commit -m "…"` naming a push, a refspec (`refs`) or a mirror; a quoted search such as
`grep -rn "git push" ops`; a heredoc or interpreter command that mentions one; a gh command other
than a single plain tagged post that names one (`--jq '.pushed_at'`); `gh pr close N --comment
"…"`. Through clause 3, which reads every word, plain commands that hold a trigger entry and a
delete- or force-like word block: `git branch -D t/12-push-x`, `rm -rf .claude/worktrees/push-x`,
`git worktree remove --force .claude/worktrees/push-x`, `git fetch --prune` in a command naming a
push, `git config --get remote.origin.pushurl`, `gh pr merge N --squash --delete-branch` (the
merged head's deletion, which `delete_branch_on_merge` does anyway). Sessions pay for that by
splitting the call, renaming a scratch path, or using the tools above.
Not covered: everything clause 5 lists, until task 2's ruleset is applied, and after it, branches
outside `t/` and tags.
