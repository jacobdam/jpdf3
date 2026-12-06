# 0038. A guard Bash rule only over-reads, stays bounded and fails closed; isolation, not the guard, closes reads

Status: proposed (design issue #966; escalated from #960 / PR #965). A process decision: it
constrains the session guard (`.claude/hooks/guard.py`, protected), the proposals that change
it (`ops/proposals/`) and their tests in `ops/protected-tests/`, all in the process area
(`ops/areas.toml`). It decides no product rule. Every change it asks for in a protected file is
an `ops/proposals/` file (CONSTITUTION 12). It is about the guard and ops security, so its PR
and its tasks run in the strict lane (ops/tick/review.md Lanes). A design ADR merges 24 hours
after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md
step 5).

## The problem class
The owner's #960 (`ops-security`, `ops-sev:high`) found that Bash commands reach what the
guard's Read and Grep rules block: `cat ~/.ssh/id_ed25519`, `grep x ~/.ssh/config`, `head
~/.config/gh/hosts.yml`, and repo-wide `grep -r WORD .` or `rg WORD`, which read the sealed
manifest `ops/judge/corpus/exam.tsv` (CONSTITUTION 13). It asked for a proposal that measures
what a live session allows and closes what is open, or says why the sandbox (AUTOMATION.md
§6.6) is the right layer.

PR #965 wrote that proposal: a live measurement (its section 1) and a diff that reads each Bash
command with its own model of the shell. Five review rounds (the ledger is on the PR: rounds
[1](https://github.com/jacobdam/jpdf3/pull/965#issuecomment-7461532237),
[2](https://github.com/jacobdam/jpdf3/pull/965#issuecomment-7462038009),
[3](https://github.com/jacobdam/jpdf3/pull/965#issuecomment-7462522217),
[4](https://github.com/jacobdam/jpdf3/pull/965#issuecomment-7462889387) and the
[final check](https://github.com/jacobdam/jpdf3/pull/965#issuecomment-7463500824)) found 31
findings, 5 of them blockers, and the final check escalated it. By kind:

| Kind | Findings | What the guard got wrong |
|---|---|---|
| the working directory | R1.3, R2.3, R2.6, R3.5, R4.5, R5.2, R5.3, R5.4 | it followed `cd` to let a search of `.` pass, and missed subshells, pipelines, `!`, `eval`, `CDPATH` in six spellings, `cd -`, `pushd +1` |
| quotes, separators, comments | R1.2, R1.7, R2.4, R3.2, R4.2, R4.3, R4.4 | it read quoting to let `grep -rn ';' crates` pass, and its quote model differed from bash and zsh on ANSI-C quotes, `$(` in double quotes, comments, heredocs, backquotes and backslash-newlines |
| compound commands | R2.2, R3.4 | a search after `do`, `then`, `{`, `!`, `noglob` or `repeat` was never checked |
| cost or crash, which fail open | R1.1, R2.1, R3.1, R4.1, R5.1 | a `realpath` per followed `cd` (quadratic in a chain of them), a `realpath` per glob word and reachable directory (words × directories × components), a prefix join and regex per `&&` in the coarse split (quadratic); `re.error` and `UnicodeEncodeError` exits |
| word and tool forms | R1.4, R1.5, R1.8, R1.9, R1.10 | `~user`, `~+`, `$PWD`, globs over a credential path, `git -c alias.…`, `find -f`, `xargs` |
| untested limits | R1.6, R2.5, R3.3 | the nesting depth, the path length and the keyword list had no case at the limit |
| a false positive | R3.6 | an ordinary search blocked by a fix |

The same happened before: PR #183 (#162's proposal, closed unmerged after its rounds), which
also blocked Bash reads of `~/.ssh` and `~/.codex` (#162 AS.54), drew a new misread of the
guard's shell tokenizer each round (ops/lessons/tooling.md), and #223 (open,
`ops-sev:medium`) records the owner's direction that pattern matching can't be the boundary.
The class: **a guard Bash rule that earns a pass by modelling shell state (the directory, quote
context, command structure) passes every input on which its model and the shell disagree, and
every slow or crashing path of that model fails open.**

## Why point fixes don't converge
Each round's fixes closed the cases it named and added model: R1.1's cap on followed `cd`s
brought R2.1's per-glob cost; R1.2's quote shield brought R2.4's ANSI-C and `$(` cases; R2.4's
coarse fallback brought R3.2's comments and heredocs and R3.6's false positive; R3.6's `&&`
trust in the coarse split brought R4.2's escaped `&&`, and R4.2's fix brought R5.1's quadratic
split; R1.3's `cd`
tracking brought R2.3 (`eval`), R2.6 (`CDPATH`), R3.5 (`cdpath`), R4.5 (`CDPATH[0]`), R5.2
(`CDPATH[$(…)]`), R5.3 (`!`, `|`) and R5.4 (`+1`). Every one of these models exists to let a
command pass: `cd crates && grep -r x .`, `grep -rn ';' crates`, `rg x` from a subdirectory.
The state space of bash and zsh is larger than any model a hook can keep, so each round finds
the next disagreement, and since a disagreement in the model is a pass, each one is a bypass.

The missing decision is which way the guard errs. Nothing said that a Bash rule may block
ordinary commands to stay complete over what it reads, nor which layer owns what a text rule
can't see. P15 settled the same question for Rust text scans (they only over-read; the compiler
decides); nothing settled it for the shell.

## The invariant
For every guard rule that reads a Bash command to stop a read (of a credential directory or
of the sealed manifest; a "read rule"):

1. **Over-read only.** If the rule blocks a command C, it blocks every command that holds C's
   text with any text before it (S C, for any S: a separator, a keyword, a wrapper such as
   `!`, `noglob` or `sudo`, or any other word, so the rule finds a search tool in any
   position), every command that adds after C a separator and any text, or option words (words
   starting with `-`, such as an exclusion; they add no root word and remove none, so the
   block stays an over-read), and every command that differs from C only in quoting or
   escaping (quotes or backslashes added or removed). A search's roots are every word after
   its tool, to the end of the command, whatever separators or quotes lie between, and a
   search blocks when any one of its roots reaches a target (so
   `grep -r x crates '|' ops` and `grep -r x crates; ls ops` both block). The rule keeps no
   state that turns a block into a pass: no working directory, quote context, compound-command
   structure or credit for an option (an exclusion) another word could fake. The one exception
   is a command the guard reads as a single plain tagged gh post, whose body the shell never
   runs (its inert view).
2. **No directory model.** A relative path word the rule judges is resolved against the hook
   event's `cwd` only when no word of the command, in any view, can change the directory (a
   closed list the rule names: `cd`, `pushd`, `popd`, `eval`, `CDPATH` in any letter case and
   any form, a shell's `-c`, and the like). Otherwise a search with a relative or missing root
   blocks, whatever directory the change names (an absolute one too), and so does a relative
   word that ends in a target's tail (a closed list the rule names, such as `gh/hosts.yml`,
   `hosts.yml`, `id_*`, `auth.json`), so `cd ~/.config && cat gh/hosts.yml` blocks.
3. **Bounded and fail-closed.** The rule's time is linear in the command's length, with a
   constant that no input changes (a fixed number of file-system calls per command, no
   per-word or per-directory `realpath`, no backtracking pattern), a command above a fixed
   length is blocked, and any exception raised while the hook checks a Bash command, or an
   event it can't read, is a block (the hook's whole Bash path, not only the read rule).
4. **Isolation owns the rest.** What a read rule doesn't see is a residual of the isolation
   layer (#223), listed in the rule's proposal, and only these kinds may be on that list: a
   name built at run time (a variable other than `HOME` and `PWD`, a substitution, an
   interpreter's code, an alias or function, an encoding), a symlink, a read by a tool outside
   the rule's closed list. Any other kind needs this ADR amended. A reproduced pass of the rule
   that is not on that list, or that breaks clause 1, 2 or 3, is a defect of the rule.

A reviewer can say "this diff breaks it" for a concrete input: a blocked command whose wrapped,
requoted or prefixed form passes, or a search whose later words reach a target and that passes
(clause 1); a `cd` before a relative search, or before a relative word ending in a target's
tail, that passes (clause 2); an input under the length cap whose time grows faster than its length, or an
exception (clause 3).

## Enforcement
1. **Types:** none. The guard is a Python hook that reads untyped text; there is no API to
   narrow.
2. **A gate:** the guard's self-test, run by an `ops/protected-tests/` entry (P5), gets a
   variant generator: for every self-test case expected to block on a read rule, it builds the
   wrapped forms of clause 1 (each separator, each side, a keyword or wrapper word before it
   with no separator, an appended exclusion option) and the requoted forms (each word
   single-quoted, double-quoted, one character escaped) and asserts that each blocks; base
   cases whose roots come after a quoted or escaped separator (`grep -r x crates '|' ops`,
   `\;`, `';'`); a case with a directory word before each relative search and each relative
   target tail (clause 2, `cd ~/.config && cat gh/hosts.yml`); and timing units at the length
   cap for each input class that takes another path through the hook (clause 3), plus one
   input per exception it can raise and one unreadable event. Task 1 writes it, as part
   of the proposal (protected, CONSTITUTION 12).
3. **A measurement:** task 2 measures what a live session's own layers stop (Claude Code's
   permission rules and its sandbox) for the cases clause 4 leaves to isolation, with canary
   paths only, and turns that into a settings proposal.
4. **Reviewer vigilance:** P25's "Reviewers check" line, for what the generator can't reach:
   a new read rule's closed lists and its residual list.

## Verification
Task 1's proposal replays every command of PR #965's ledger (the 31 findings and the cases its
triage added) against the new rule: each blocks, or its line in the residual list names it. The
variant generator kills the mutants that put back a model: following `cd` (clause 2), a quote
shield or a quote-aware split (the base case `grep -r x crates '|' ops` passes), a
first-word-only command check (a `do`, `!` or `noglob` prefix passes), an exclusion credit (an
appended exclusion passes). The timing units kill a per-directory or per-word `realpath` and a quadratic
split.

What still passes: a rule whose closed lists miss a tool or a directory-changing word (the
generator varies the cases it has, not the tools it doesn't know), a separator or quoting form
the generator doesn't produce (it uses a fixed list; zsh adds forms), a pass on a root that no
case names, and everything clause 4 lists. Those are reviewer vigilance and task 2's layer.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #960 | closed, folded into #966 (its asks are tasks 1 and 2) | the owner's issue; its two asks (measure, then close or name the layer) are this ADR's two tasks |
| PR #965 | closed unmerged; its section 1 measurement and its ledger are task 1's input | escalated at the cap; its diff models the shell, which clauses 1 and 2 rule out |
| #162 | closed earlier; reference only | its AS.54 (Bash reads of `~/.ssh` and `~/.codex`) is this class; PR #183 was its proposal |
| PR #183 | closed earlier; reference only | the same class on the gh post rules and on Bash reads of secrets |
| #223 | kept | the isolation model as a whole (users, tokens, network); task 2 is its read part and links it |
| #853, PR #959 | kept | the owner's apply of guard-dequote, which task 1's diff applies on top of |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Proposal: the guard's Bash read rules under P25. Rewrite `ops/proposals/guard-bash-reads.md` and its diff for `.claude/hooks/guard.py` (on top of PR #959's guard, as PR #965 was): credential directories and the sealed manifest named in any view, recursive searches (the tools PR #965 named) any one of whose roots reaches the corpus or a credential directory, with no directory model and no quote-aware split; the variant generator and timing units of Enforcement 2; every command of PR #965's ledger as a case or a residual line, and the cases of round 1 of PR #967 (`cd ~/.config && cat gh/hosts.yml`, `cd ~/.config; cd gh; cat hosts.yml`); the hook's whole Bash path failing closed (clause 3: an unreadable event, an exception in any check); the false positives it adds, listed. Reuses PR #965's section 1 measurement (branch `t/960-guard-bash-reads`). About 600 lines of diff and tests plus the proposal text. | #966 |
| 2 | Measure and propose read isolation for driver sessions: run the commands PR #965's section 1 found allowed (an interpreter's `open`, `grep -r` from the home, a repo-wide `grep -r`, `rg`, `git grep`) in a Claude Code session with the sandbox on and read denies for `~/.ssh`, `~/.codex`, `~/.config/gh` and `ops/judge/corpus/exam.tsv` in every checkout, with a scratch `HOME` whose credential directories hold canaries and a scratch repository whose manifest path holds a canary (never the real home or a checkout of this repository, so a deny that doesn't hold opens nothing secret or sealed), and a settings file passed with `--settings` (never `.claude/settings.local.json` or `~/.claude/`); record what it stops and what it breaks (`git worktree add` and checkouts of the manifest, `gh`, `cargo`, `xcodebuild`); write `ops/proposals/sandbox-reads.md` with the settings change, or the measured reason it can't be on yet and what would let it. Links #223. | #966 |

Each task issue carries `Designed in: #960` and `Depends on: #966` lines
(ops/tick/design-technical.md step 5), labels `area:process`, `origin:owner`, `ops-security`
and `ops-sev:high` (the gaps of #960 are on main and reachable by agent-made text), and
milestone `Ops`.

## What reviewers check against
P25, added to ops/PRINCIPLES.md:

> **P25. A guard Bash rule only over-reads, stays bounded and fails closed; isolation closes reads**
> - **Invariant:** for every guard rule that reads a Bash command to stop a read (a read
>   rule): (1) if it blocks a command, it blocks that command with any text before it (a
>   separator, a keyword, a wrapper or any word), with a separator and any text, or option
>   words, after it, and with any word requoted or a character escaped; a search's roots are
>   every word after its tool to the end of the command, whatever separators or quotes lie
>   between, and a search blocks when any one of its roots reaches a target; it
>   keeps no working-directory, quote, command-structure or option-credit state that
>   turns a block into a pass (a single plain tagged gh post's inert view aside); (2) a relative path word it judges is resolved against
>   the event's `cwd` only when no word of the command can change the directory, else a search
>   with a relative or missing root blocks, and so does a relative word ending in a target's
>   tail; (3) its time is linear in the command's length with a fixed number of file-system
>   calls, a command over a fixed length is blocked, and any exception while the hook checks a
>   Bash command, or an unreadable event, is a block; (4) what it doesn't read is the isolation
>   layer's residual, listed in its proposal, and only these kinds may be listed: names built at
>   run time, interpreters' code, aliases and functions, encodings, symlinks, tools outside its
>   closed lists.
> - **Decided in:** ADR 0038.
> - **Enforced by:** nothing yet; ADR 0038's task 1 adds the self-test's variant generator and
>   timing units (a gate, through an `ops/proposals/` file), and task 2 measures the isolation
>   layer. The rest is reviewer vigilance.
> - **Reviewers check:** a read rule's proposal names its closed lists (tools, options that
>   recurse, directory-changing words) and its residual list; a pass it adds is earned by the
>   command's words alone, never by a model of the shell; each closed list has a case per entry;
>   each limit has a case at it and one past it; each residual entry is of a kind clause 4
>   lists; a finding that reaches a target through
>   something on the residual list is at most a minor and goes to the isolation work, while a
>   reproduced pass that breaks clause 1, 2 or 3, or isn't on the list, is a defect of the rule;
>   a timing unit covers each input class that takes another path through the rule.
> - **Paths:** `.claude/hooks/guard.py`, `ops/proposals/guard-*`, `ops/proposals/guard-*/**`,
>   `ops/protected-tests/guard-*/**`.

## Requirements on future callers
- A new guard rule on Bash text that stops something other than a read (a write, a post) keeps
  clauses 1 and 3 too: a model of the shell that earns a pass is the same bypass there. The
  existing post and protected-path rules are not changed by this ADR; a proposal that changes
  one meets P25 for what it changes.
- Isolation, once on (task 2's proposal applied), is the boundary for reads; the read rules
  stay as a first layer and their residual list moves to the isolation layer's test plan.
- A session that needs a search the rules block narrows it: names its roots from the event's
  directory (`grep -rn x crates ops/tick`) instead of `cd` and `.`; a session whose directory is
  reset between calls names absolute roots (`grep -rn x /abs/worktree/crates`) instead of
  `cd /abs/worktree && grep -rn x crates`.

## Consequences
Easier: a read rule's review has a stop condition (clauses 1 to 3 and the residual list), so a
round can't keep finding one more shell form; the rule is small enough to review whole.
Harder: ordinary commands block: `cd /abs/worktree && grep -rn x crates` (the most common: a
relative search after any `cd`, an absolute one included), `cd crates && grep -rn x .`,
`grep -rn ';' crates`, `grep -rn x crates; ls ops`, a commit message that holds a recursive
search over the root. Sessions
pay for that by writing roots out. Not covered: reads through anything clause 4 lists, until
task 2's layer is on; writes and posts (unchanged); the `Read` and `Grep` tools (the deny rules
and the guard's own rules for them).
