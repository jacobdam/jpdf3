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
   passage of `<path>` that leaves the finding's case out of what the PR must do (a residual, a
   non-goal, "not defended", a later milestone's work), and `<path>` is an ADR (`docs/adr/`,
   `ops/adr/`), docs/PRINCIPLES.md or ops/PRINCIPLES.md, a file under `specs/`,
   docs/PRODUCT.md or PLAN.md. The quote must be in that file both on origin/main and at the
   last origin/main commit before the issue's first PR was opened
   (`git rev-list -1 --before=<that PR's createdAt> origin/main`), so neither the PR nor an
   earlier PR for the same issue can write the clause it quotes (PR #1127 added a "Not defended
   (repository inputs)" line to specs/tooling/fsio.md in its own round 1 fix). Issue bodies,
   owner answers to earlier scope questions, lessons and journals are not sources.
   **The CONSTITUTION exclusion** is read from the reviewers' text, not the author's: a finding
   takes no scope form when the finding, or any reviewer's line about it in an earlier round,
   names a CONSTITUTION rule by number (`CONSTITUTION 13`, "rule 13 of the CONSTITUTION"). A
   regrade already in the scope form whose finding a later reviewer line ties to a CONSTITUTION
   rule leaves the form: its rejection is final, as ADR 0010 rule 3 says. The author can't
   dodge the exclusion by wording, since the words are the reviewers'; a reviewer who sees a
   CONSTITUTION rule at stake names it. The owner changes the CONSTITUTION itself; a scope
   question never asks it.
2. **A rejected scope-form line is a scope question, not a fix.** When a reviewer rejects a
   regrade or dispute in the scope form (a delta round, or the final check; a missing line
   counts as rejected, ADR 0010 rule 3, and so does a split between two reviewers,
   ops/lessons/review.md), and its quote still meets clause 1, the triage gives the finding the
   line `<ID>: scope question: <path> <clause> (<URL of the question>)` and the session asks
   the owner, instead of building it. The author may instead accept the rejection and fix the
   finding (`fixed in <sha> (rejection accepted)`), which is ADR 0010 rule 3's path. Any other
   rejected regrade or dispute stays final, as ADR 0010 rule 3 says.
3. **The question.** One comment on the PR headed `🤖 jpdf-agent **Scope question**` holds
   every scope question of that round's triage: for each finding, its ID and grade, the
   finding, the regrade or dispute with its quote, each reviewer's ruling line, and two options,
   `1. in scope: fixed in this PR` and `2. out of scope: the regrade or dispute stands`, with
   the review each option leads to (clause 5), and the line `waiting on owner: an answer per
   finding (1 or 2, or your own words)`. The other findings of the round are fixed and triaged
   as usual in the same session, before the question. Then, in this order: the PR becomes a
   draft (`gh pr ready N --undo`; auto-merge off), `ai-review` failure on its head with the
   question's URL as `target_url`, and `owner-todo` (ops/TICK.md §0) on the issue the PR
   closes (on the PR itself when it closes none). Nothing else on the PR moves: no review
   round, no `ai-review` success.
4. **The answer is final.** The owner's answer is an untagged comment, handled as any owner
   comment on an open agent PR (ops/TICK.md §0's replies and Routing; an owner instruction,
   which §2 rule a puts above ADRs). For each finding it names:
   - "out of scope" (option 2) counts as the reviewer's acceptance of the regrade or dispute
     (dropped, or regraded and then deferred or dropped by its new grade); it is the owner's
     ruling, not a deferral, so ADR 0009's no-deferral rule for `sev:high` is not at stake;
   - "in scope" (option 1) counts as a final rejection: fixed in the PR, never regraded or
     disputed again;
   - any other answer (defer it, narrow the claim, split the PR) is carried out as the owner's
     instruction, and the finding's triage line says what was done.

   Triage lines: `<ID>: owner answer <URL>: out of scope`, `<ID>: owner answer <URL>: in scope,
   fixed in <sha>` or `<ID>: owner answer <URL>: <what was done>`, in one triage comment headed
   `AI review triage, round K (owner answer)` with the K of the round whose triage asked. An
   answer that leaves a finding of the question unanswered gets a tagged reply naming the
   findings still open and `waiting on owner: an answer for <IDs>`, and the PR stays parked
   (`owner-todo` re-added); that reply is not a new `Scope question` comment. A finding the
   owner answered is out of every later ruling: no design ruling covers it, and no reviewer
   rules on it again (a fix made for it is still reviewed as a fix).
5. **K and the cap don't move while the PR waits; the answer unparks it.** The question is not
   a review round and adds no `AI review, round K` header; waiting spends nothing. Once every
   finding of the question has an answer, the session that applies it, in this order: posts
   the owner-answer triage, removes `owner-todo` if it is still on, marks the PR ready
   (`gh pr ready N`), then runs ops/tick/review.md steps 5 and 6 as they would have run after
   that round's triage with the answer as the ruling (step 5's own test before the cap; after
   round 4, round 2 in the light lane, step 6's post-cap diff and final check). A session that
   dies midway leaves the step it reached: before `owner-todo` comes off, the PR is parked
   as it was before the answer, and the label comes off as ops/TICK.md §0 says once the owner's
   part is done (the answer it waited for), as for any parked PR; after that, rule c picks the
   PR, a draft or a ready PR with `ai-review` failure and no skip label. After the final
   check (round 5; round 3 in the light lane), an out-of-scope answer leaves the check clean
   when it reported nothing else, and an in-scope answer is the owner comment ADR 0010 needs
   for one more check: the fix gets one final check, headed
   `AI review, round K (final check)` with K the next number (6; 4 in the light lane), under
   step 6's size rule, and anything that check reports, or a fix over its size, escalates as
   step 6 says. When the final check also reported other findings, the question is asked
   first, and step 6's escalation runs on the rest after the answer.
6. **Bounds.** At most one open scope question per PR (a round's triage asks all of its scope
   questions in one comment), and at most two `Scope question` comments per issue, counted over
   every PR that closes it. Past that, a rejected scope-form line is final, as ADR 0010 rule 3
   says. A scope question doesn't spend the design step: it is not an `escalated to design:`
   comment, a `Design ruling` or a `Design question` (ops/tick/review.md step 6's Exception).

## Enforcement
1. **Types:** none; the rules are text that sessions follow, not code.
2. **A lint or gate:** none. A `cargo xtask` check of the scope form (the quote against both
   commits of clause 1, the exclusion, the bounds) is possible: `cargo xtask metrics` already
   parses review and triage comments (xtask/src/metrics.rs). But a gate on triage text would
   fail a PR after its author posted the line, when the fix is a new triage line, and nothing
   has missed yet; the retro's count (level 3) comes first, and a gate is filed if it shows a
   miss. The parking needs no new code: the scheduler's failing-own-PR test already skips a PR
   whose issue carries `owner-todo`, and a draft design PR keeps that skip
   (specs/tooling/next-session.md step 3), and an untagged owner comment on the PR is rule a's
   (ops/TICK.md §2).
3. **A measurement:** task 2 makes `cargo xtask metrics` count `scope question:` and
   `owner answer` triage lines per issue, and count a `(final check)` header at any K ≥ 5 as a
   final check (today only K = 5 counts, so the owner-directed round 6 of PR #1127 already
   counts as an ordinary round). The journal's `Cost:` line records the questions asked and
   answered, and the retro (ADR 0010 Success check) reads the counts with the regrades
   overturned: over 1 question in 5 issues reviewed, or any issue at the bound, it reads the
   questions for regrades that were not about scope.
4. **Reviewer vigilance:** a reviewer ruling on a scope-form line checks that the quote is in
   the cited file and says something about the case (ops/tick/review.md's delta brief), and
   P33's "Reviewers check" line covers changes to the review rules.

## Verification
- **Replay of PR #1127, S1.1.** Round 1's triage in the scope form would read
  `regraded minor (scope: docs/adr/0044-a-tool-opens-its-repository-inputs-without-following-links.md clause 5): "A link swapped into the checkout during the run, between the output check and a rename, can move a write.": …`
  (one line). The quote is verbatim in ADR 0044, which reached main in 23c96b7d, before PR
  #1127 (#1070's first PR) was opened; neither S1.1 nor any reviewer line about it in rounds 1
  and 2 names a CONSTITUTION rule (S3.1, a round later, does, so a regrade of S3.1 would have
  had no scope form). Round 2's second reviewer rejected it, so its triage would have asked one
  scope question at K = 2 and parked the PR, instead of building the second open; the owner's
  answer would then decide whether rounds 3 and 4 spent anything on it.
- **The five findings of PR #1144's round 1** (#1147): the question goes to the owner, not to
  design output 3 (R1.1's point); it spends no design step (clause 6); ADR 0010 rule 3 and ADR
  0011 §5 are amended here and by the task, not overridden by a triage line; K and the cap are
  defined while waiting and after (clause 5); and the rule fires on the line's form fixed before
  the reviewer rules, not on wording chosen after the rejection (clause 1).
- **What broken use still passes.** A session that quotes a verbatim clause that doesn't really
  bear on the case still asks the owner, once per finding and twice per issue at most; only the
  reviewer's ruling and the retro's count catch it. A reviewer who rejects a scope regrade on a
  finding with a CONSTITUTION rule at stake but doesn't name the rule lets a question reach the
  owner, who sees the finding in it. A session that never uses the scope form gets ADR 0010's
  old behavior (the finding is built), which costs rounds but is safe. A session that keeps a PR
  waiting without `owner-todo` is picked again by rule c, which finds the question unanswered:
  task 1's text says to re-add the label. A session that applies an answer and forgets `gh pr
  ready` leaves a draft with `ai-review` success that rule c never picks; clause 5's order puts
  the ready step before the review steps, so a session that dies after it leaves a failing ready
  PR instead.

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
| 1 | Write the scope question into the review rules (strict lane; text only, about 150 lines): ops/tick/review.md step 4 (the scope form of a regrade or dispute, the `scope question:` and `owner answer` triage lines, the question comment and its parking order), the delta and final-check briefs (rule on a scope-form line's quote), step 5 and step 6 (K and the cap after the answer, the final check's cases, a row in step 6's state table); ops/tick/design-technical.md output 3 (no ruling covers a finding an owner answer settled); ops/TICK.md §0's `owner-todo` list (a PR waiting on a scope question); ops/tick/record.md's `Cost:` line (scope questions asked and answered); ops/tick/retro.md (Enforcement 3's reading of the counts); AUTOMATION.md principle 3's owner waits; the `Amended by ADR 0048` notes on ADR 0010 (rule 3, point 7) and ADR 0011 (§5) | #1149 |
| 2 | `cargo xtask metrics` counts the scope question (strict lane; xtask/src/metrics.rs and its spec, about 300 lines with tests): `scope question:` and `owner answer` triage lines per issue and per PR, and a `(final check)` header at any K ≥ 5 counted as a final check (today only K = 5 counts) | #1149 |

Each task carries `Designed in: #1149` and `Depends on: #1149` (ops/tick/design-technical.md
step 5); they don't depend on each other.

## What reviewers check against
P33 in ops/PRINCIPLES.md (added by this ADR), quoted as it stands there:

> **P33. A rejected scope regrade is a quick owner question, asked once, before the finding is
> built.** **Invariant:** a regrade or dispute of a blocker or major rests on scope only when
> its triage line, as posted, has the scope form (`regraded <grade> (scope: <path> <clause>):
> "<quote>":` or `disputed (scope: <path> <clause>): "<quote>":`) with a quote verbatim in an
> ADR, a principles entry, a file under `specs/`, docs/PRODUCT.md or PLAN.md, both on
> origin/main and at the last main commit before the issue's first PR was opened; never for a
> finding that it, or a reviewer's line about it, ties to a CONSTITUTION rule by number. A
> reviewer's rejection of such a line (a missing line or a split between two reviewers included)
> becomes a `scope question:` triage line and one `Scope question` comment per round on the PR,
> after which the PR is a draft with `ai-review` failure and its issue carries `owner-todo`,
> unless the author accepts the rejection and fixes the finding. At most one open question per
> PR and two per issue; past that, a rejection is final. The owner's answer is final: out of
> scope counts as an accepted regrade or dispute, in scope as a final rejection, any other
> answer is carried out as an instruction, and no later ruling covers the finding. K and the cap
> don't move while the PR waits; once every finding is answered, the session posts the answer's
> triage, removes `owner-todo`, marks the PR ready, then runs ops/tick/review.md steps 5 and 6
> as for that ruling, and an in-scope answer after the final check allows one more check of its
> fix. A scope question doesn't spend the design step. **Decided in:** ADR 0048. **Enforced
> by:** nothing yet; ADR 0048's task 1 writes the rules into ops/tick/review.md and the files
> that cite them, and task 2 makes `cargo xtask metrics` count the questions per issue for the
> retro (ADR 0010 Success check). The parking reuses the scheduler's skip of a PR whose issue
> carries `owner-todo`. The rest is reviewer vigilance. **Reviewers check:** a change to the
> review rules keeps the scope form fixed at triage time (a regrade can't become a question
> after its rejection), the quote checked at both commits (never a PR's head), the CONSTITUTION
> exclusion read from the reviewers' text, the unparking order, both bounds, and K unchanged
> while the PR waits; a reviewer ruling on a scope-form line checks that the quote is in the
> cited file and bears on the finding's case.

Paths: `ops/tick/review.md`, `ops/tick/design-technical.md`, `ops/tick/record.md`,
`ops/TICK.md`, `AUTOMATION.md`, `specs/tooling/next-session.md`, `xtask/src/metrics.rs`,
`ops/adr/0010-*`, `ops/adr/0011-*`, `ops/adr/0048-*`.

## Requirements on future callers
- A change to the scheduler's failing-own-PR test (specs/tooling/next-session.md step 3) keeps
  a PR whose issue carries `owner-todo` unpicked while it is a draft, or a waiting scope
  question is picked again by rule c with nothing to do.
- A change that adds a new kind of reviewer ruling, or a new reviewer, keeps the rule that a
  split counts as rejected for the scope form too, so one reviewer's acceptance doesn't hide a
  scope disagreement.
- A future lint of triage lines (Enforcement 2) checks the quote at both commits of clause 1,
  never at a PR's head, so no PR for the issue can write the clause it quotes.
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
  one finding; it doesn't amend the ADR it reads and is no source for a later scope form
  (clause 1), so a later issue that needs the same reading needs a design PR that writes it
  into the ADR first.
