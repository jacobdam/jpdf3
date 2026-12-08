# 0048. A rejected scope regrade or dispute is a quick owner question, asked before the finding is built

Status: proposed (design issue #1149; queued by the owner: option 2 of the design question on
#1147, https://github.com/jacobdam/jpdf3/issues/1147#issuecomment-7520183617). A process
decision: it amends ADR 0010 rule 3 and point 7 and adds a case to ADR 0011 §5's state table;
it constrains the review rules (ops/tick/review.md), the design session's rulings
(ops/tick/design-technical.md output 3) and the owner waits (ops/TICK.md §0, AUTOMATION.md
principle 3), all in the process area. It decides no product rule. It changes the review rules,
so its PR and its task run in the strict lane (ops/tick/review.md Lanes). A design ADR merges
24 hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's
last `/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md
step 5).

## The problem class
PR #1127 (#1070, ADR 0044 task 1) read repository inputs through a no-link open. Round 1's
second reviewer found S1.1 (graded blocker): a hard link whose own name is removed between the
open and the handle check reads another file's bytes. The triage regraded it minor as "the
concurrent writer ADR 0044 clause 5 already leaves as residual". In round 2 the first reviewer
answered `S1.1: regrade accepted`; the second answered `S1.1: rejected, stays blocker`,
reading clause 5 ("A link swapped into the checkout during the run, between the output check
and a rename, can move a write") as covering output renames only. A split counts as rejected
(ops/lessons/review.md), and ADR 0010 rule 3 makes a rejection final, so the race was built in
the PR. The build drew S3.1 (the second open came after the read), then R4.1, S4.1, S4.2
and S5.1 on the tests that pin its order and R4.3 on the doc comment that states it, and it is
one of the two threads that took the PR to the owner at the cap (PR #1144's description; the
other was a source scan, which PR #1144 answered with "Fix only what was found" for
checkers).

The two reviewers didn't disagree about the race: both saw it. They disagreed about what ADR
0044 leaves out of scope. That is a decision about the design's scope, and the review loop has
no step that asks it: a reviewer's ruling is final, a design session's ruling (output 3) may
not cover a rejected regrade (ADR 0011 §5), and the route to design opens only at the cap. So
the class is: **a review finding whose regrade or dispute rests on a clause that leaves its case
out of scope, which a reviewer rejects, is built by the loop as if the scope question were
settled, and the build draws findings of its own.**

PR #1144's first draft tried a triage rule ("a rejected scope regrade escalates as step 6 does,
at any K"). Round 1 of that PR (R1.1 to R1.4, split out into #1147) found that it pointed at a
design output that can't rule on a rejected regrade, spent or hit the per-issue design bound,
overrode ADR 0010 rule 3 and ADR 0011 §5 without amending them, left K and the cap undefined
after the escalation, and fired or not depending on how the session worded its regrade. The
owner chose option 2 of #1147's question: keep the loop and add a quick owner question.

## Why point fixes don't converge
Each fix of S1.1's thread in PR #1127 was a correct answer to the finding in front of it, and
each one added code that the next round read: the second open (S3.1), the tests that pin its
order (R4.1, S4.1, S4.2, S5.1) and the doc comment that states it (R4.3). No round could ask whether
the race was in scope, because the rejection in round 2 had already made building it
mandatory, and the cap of 4 rounds bounded the cost only after it was spent. A sharper rubric
doesn't help either: what is out of scope is a reading of an ADR, which the author and a
reviewer can each make in good faith and differently. The missing decision is who settles a
scope reading when the author and a reviewer differ, and when: the owner, once, before the
finding is built.

## The invariant
1. **The scope form.** A regrade or dispute of a blocker or major rests on scope only when its
   triage line says so when it is posted:
   `regraded <grade> (scope: <path> <clause>): "<quote>": <why>` or
   `disputed (scope: <path> <clause>): "<quote>": <why>`, where `<quote>` is a verbatim
   passage of `<path>` on origin/main that leaves the finding's case out of what the PR must
   do (a residual, a non-goal, "not defended", a later milestone's work), and `<path>` is an
   ADR (`docs/adr/`, `ops/adr/`), docs/PRINCIPLES.md or ops/PRINCIPLES.md, a file under
   `specs/`, docs/PRODUCT.md or PLAN.md. An earlier owner answer to a scope question (clause 3)
   counts too, cited by its URL and quoted. The PR's own diff, issue bodies, lessons and
   journals don't. A finding whose grade rests on a CONSTITUTION rule never takes the scope
   form (no answer of this ADR puts a CONSTITUTION rule out of scope; the owner changes the
   CONSTITUTION itself).
2. **A rejected scope-form line is a scope question, not a fix.** When a reviewer rejects a
   regrade or dispute in the scope form (a delta round, or the final check; a missing line
   counts as rejected, ADR 0010 rule 3, and so does a split between two reviewers,
   ops/lessons/review.md), and its quote is still verbatim in the file on origin/main, the
   triage gives the finding the line
   `<ID>: scope question: <path> <clause> (<URL of the question>)` and the session asks the
   owner, instead of building it. The author may instead accept the rejection and fix the
   finding (`fixed in <sha> (rejection accepted)`), which is ADR 0010 rule 3's path. Any other
   rejected regrade or dispute stays final, as ADR 0010 rule 3 says.
3. **The question.** One comment on the PR headed `🤖 jpdf-agent **Scope question**` holds
   every scope question of that round's triage: for each finding, its ID and grade, the
   finding, the regrade or dispute with its quote, each reviewer's ruling line, and two options,
   `1. in scope: fixed in this PR` and `2. out of scope: the regrade or dispute stands`, with
   the review each option leads to (clause 5), and the line `waiting on owner: an answer per
   finding (1 or 2, or your own words)`. Then, in this order: the PR becomes a draft
   (`gh pr ready N --undo`; auto-merge off), `ai-review` failure on its head with the
   question's URL as `target_url`, and `owner-todo` (ops/TICK.md §0) on the issue the PR
   closes (on the PR itself when it closes none). Nothing else on the PR moves: no review round, no `ai-review` success. The other
   findings of the round are fixed and triaged as usual in the same session, before the
   question.
4. **The answer is final.** The owner's answer (an untagged comment, handled as any owner
   comment on an open agent PR: ops/TICK.md §0's replies and Routing) settles each
   finding it names: "out of scope" counts as the reviewer's acceptance of the regrade or
   dispute (dropped, or regraded and then deferred or dropped by its new grade; an
   out-of-scope answer is not a deferral, so ADR 0009's no-deferral rule for `sev:high` is not
   at stake: the owner's answer is an owner instruction, which ops/TICK.md §2 rule a puts above
   ADRs); "in scope" counts as a final rejection (fixed in the PR, never regraded or disputed
   again). The triage line becomes `<ID>: owner answer <URL>: out of scope` or
   `<ID>: owner answer <URL>: in scope, fixed in <sha>`, posted in a triage comment headed
   `AI review triage, round K (owner answer)` with the K of the round whose triage asked. A
   finding the owner answered is out of every later ruling: no design ruling covers it, and no
   reviewer rules on it again (an in-scope fix is still reviewed as a fix).
5. **K and the cap don't move while the PR waits.** The question is not a review round and
   adds no `AI review, round K` header; waiting spends nothing. After the answer, steps 5 and
   6 of ops/tick/review.md run as they would have run after that round's triage with the
   answer as the ruling: before the cap, step 5 (a fixed blocker or major starts round K+1);
   after round 4 (round 2 in the light lane), step 6's post-cap diff and final check. After
   the final check (round 5; round 3 in the light lane), an out-of-scope answer leaves the
   check clean when it reported nothing else, and an in-scope answer is the owner comment ADR
   0010 needs for one more check: the fix gets one final check (round 6; round 4 in the light
   lane) under step 6's size rule, and anything that check reports, or a fix over its size,
   escalates as step 6 says. When the final check also reported other findings, the question
   is asked first, and step 6's escalation runs on the rest after the answer.
6. **Bounds.** At most one open scope question per PR (a round's triage asks all of its scope
   questions in one comment), and at most two `Scope question` comments per issue, counted over
   every PR that closes it. Past that, a rejected scope-form line is final, as ADR 0010 rule 3
   says. A scope question doesn't spend the design step: it is not an `escalated to design:`
   comment, a `Design ruling` or a `Design question` (ops/tick/review.md step 6's Exception).

## Enforcement
1. **Types:** none; the rules are text that sessions follow, not code.
2. **A lint or gate:** none yet. A `cargo xtask` check of triage lines (the scope form's quote
   against origin/main, the one-question and two-per-issue bounds) is possible, but it would be
   a new tool that parses review and triage comments, which no check parses today (the
   scheduler reads PR comments only for owner commands); it is left to the retro's measurement
   (level 3) until a miss shows up. The parking itself needs no new code: the scheduler's failing-own-PR
   test already skips a PR whose issue carries `owner-todo`, and a draft design PR keeps that
   skip (specs/tooling/next-session.md step 3), and an untagged owner comment on the PR is rule
   a's (ops/TICK.md §2).
3. **A measurement:** the journal's `Cost:` line records scope questions asked and answered
   (in or out), and the retro (ADR 0010 Success check) counts them per issue, with the
   regrades overturned. Over 1 question in 5 issues reviewed, or any issue at the bound, the
   retro reads them for regrades that were not about scope.
4. **Reviewer vigilance:** a reviewer ruling on a scope-form line checks that the quote is in
   the cited file and says something about the case (ops/tick/review.md's delta brief), and
   P33's "Reviewers check" line covers changes to the review rules.

## Verification
- **Replay of PR #1127, S1.1.** Round 1's triage in the scope form would read
  `regraded minor (scope: docs/adr/0044-a-tool-opens-its-repository-inputs-without-following-links.md clause 5): "A link swapped into the checkout during the run, between the output check and a rename, can move a write.": …`
  (one line); the quote is
  verbatim in ADR 0044 on main. Round 2's second reviewer rejected it, so its triage would have
  asked one scope question at K = 2 and parked the PR, instead of building the second open; the
  owner's answer would then decide whether rounds 3 and 4 spent anything on it.
- **The five findings of PR #1144's round 1** (#1147): the question goes to the owner, not to
  design output 3 (R1.1's point); it spends no design step (clause 6); ADR 0010 rule 3 and ADR
  0011 §5 are amended here and by the task, not overridden by a triage line; K and the cap are
  defined while waiting and after (clause 5); and the rule fires on the line's form fixed before
  the reviewer rules, not on wording chosen after the rejection (clause 1).
- **What broken use still passes.** A session that quotes a verbatim clause that doesn't really
  bear on the case still asks the owner, once per finding and twice per issue at most; only the
  reviewer's ruling and the retro's count catch it. A session that never uses the scope form
  gets ADR 0010's old behavior (the finding is built), which costs rounds but is safe. A
  session that keeps a PR waiting without `owner-todo` is picked again by rule c, which finds
  the question unanswered: the task's text says to re-add the label.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #1147 | closed by this ADR's PR | its question is answered by the owner's option 2, which this ADR writes down |
| #1149 | closed by this ADR's PR | the owner route that carries option 2 |
| PR #1127 (#1070) | kept (merged) | the instance; nothing in it changes |
| PR #1144 | kept (merged) | its "a finding on a fix stops the patching" rule caps a thread's cost after the fact and stays; this ADR acts before the build |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Write the scope question into the review rules (strict lane; text only, about 150 lines): ops/tick/review.md step 4 (the scope form of a regrade or dispute, the `scope question:` and `owner answer` triage lines, the question comment and its parking order), the delta and final-check briefs (rule on a scope-form line's quote), step 5 and step 6 (K and the cap after the answer, the final check's cases, a row in step 6's state table); ops/tick/design-technical.md output 3 (no ruling covers a finding an owner answer settled); ops/TICK.md §0's `owner-todo` list (a PR waiting on a scope question); ops/tick/record.md's `Cost:` line (scope questions asked and answered); ops/tick/retro.md (the count of clause 6's measurement); AUTOMATION.md principle 3's owner waits; the `Amended by ADR 0048` notes on ADR 0010 (rule 3, point 7) and ADR 0011 (§5) | #1149 |

The task carries `Designed in: #1149` and `Depends on: #1149` (ops/tick/design-technical.md
step 5).

## What reviewers check against
P33 in ops/PRINCIPLES.md (added by this ADR):

> **P33. A rejected scope regrade is a quick owner question, asked once, before the finding is
> built.** Invariant: a regrade or dispute of a blocker or major rests on scope only when its
> triage line has the scope form with a verbatim quote from an ADR, principles entry, spec,
> docs/PRODUCT.md or PLAN.md on origin/main (or an earlier owner scope answer); a reviewer's
> rejection of such a line becomes one `Scope question` comment per round (PR drafted,
> `ai-review` failure, `owner-todo` on its issue), at most two per issue, never a CONSTITUTION
> finding; the owner's answer is final and counts as the reviewer's acceptance (out of scope)
> or final rejection (in scope); K and the cap don't move while the PR waits, and the design
> step is not spent.

Paths: `ops/tick/review.md`, `ops/tick/design-technical.md`, `ops/adr/0010-*`, `ops/adr/0011-*`,
`ops/adr/0048-*`.

## Requirements on future callers
- A change to the scheduler's failing-own-PR test (specs/tooling/next-session.md step 3) keeps
  a PR whose issue carries `owner-todo` unpicked while it is a draft, or a waiting scope
  question is picked again by rule c with nothing to do.
- A change that adds a new kind of reviewer ruling, or a new reviewer, keeps the rule that a
  split counts as rejected for the scope form too, so one reviewer's acceptance doesn't hide a
  scope disagreement.
- A future lint of triage lines (Enforcement 2) checks the quote against origin/main, not
  against the PR's head, so a PR can't write its own scope clause.
- A new session type that reviews (QC, a user advocate) and rules on regrades follows clauses
  2 to 6 when it rejects a scope-form line.

## Consequences
- Easier: a scope disagreement costs one owner answer instead of the rounds a built finding
  draws; the owner answers a numbered option on a comment that holds everything needed, in the
  PR where the ledger is.
- Harder: the PR waits for the owner, which AUTOMATION.md principle 3 now names as an owner
  wait; the bound of two questions per issue keeps that from becoming the default answer to a
  rejection. Authors must decide at triage time whether a regrade rests on scope and quote the
  clause then; a regrade written loosely can't become a question later.
- Not covered: a scope disagreement over a minor or nit (they are deferred or dropped, not
  built, so nothing is wasted); a scope reading that both reviewers accept but the owner would
  not (the owner reads the triage, as before); and scope questions that arise in a design
  session's final check (ADR 0011 §5 output 4 already asks the owner). An owner answer settles
  one finding; it doesn't amend the ADR it reads, so a later PR that needs the same reading
  cites the answer (clause 1) or a design PR writes it into the ADR.
