# 0031. An issue that is no longer wanted is pruned, and only by an authority the close names

Status: proposed (design issue #864, the route of the owner's endorsement of #856,
https://github.com/jacobdam/jpdf3/issues/856#issuecomment-7440866760, made before PR #868
reached main, so it endorses #856's body as it stood then: a design question with a starting
point "to accept, revise or reject", which #864 gives to a Design: technical session). A process
decision: it constrains which session closes an open issue, by what test, and what that close
says. It takes #856's starting point with the revisions below (a per-run cap and cursor, a
reopen that stands, `ops-security` and the other skip labels among the exceptions, dependents
re-pointed before a close), amends ADR 0011 §1's Planner and Audit rows (their outputs gain
prune closes, reframes and questions) and its Retro row, ADR 0012's `Ops` consequence and ADR
0018 clause 3 (the retro's over-40 close uses this test, and closes and comments only: it adds
or removes no label and edits no body, as P7 keeps). Touches no protected
path. Its exceptions restate which issues carry owner text (ADR 0011 §7, ops/TICK.md §2 rule
a) and change none of it, so a review of it and of its task runs in the strict lane
(ops/tick/review.md Lanes). Enforcement 3's search form fails in `gh` (`Invalid search
query`: it re-quotes the phrase; probed 2026-12-12, #909); ops/tick/retro.md step 5 gives the
form that works. A design ADR merges 24 hours after the latest of: its PR marked
ready, its last `ai-review` success, the owner's last `/release`, unless the owner comments
`/hold` (ADR 0011 §7; ops/tick/design-technical.md step 5).

## The problem class
Issues are filed by many sessions (review deferrals, discoveries, audits, follow-ups, design
tasks) and closed by a PR that does their work, by a fold (ops/tick/planner.md step 2c), or by
hand. No step asks of an open issue whether it should still be done (#856):
- **Fold** closes B only when its work is part of an open A; it never closes an issue whose work
  is no longer wanted.
- **Gate into `ready`** (planner.md step 2) says "Close nothing": it removes `ready` from an
  issue that no longer qualifies, and the issue stays open. Milestone moves answer *where*, not
  *whether*.
- **The retro** (ops/tick/retro.md, weekly) closes `Ops` issues "no longer true" only when `Ops`
  holds more than 40 open (ADR 0012, Consequences), with no test and no authority. `Ops` held 17
  at retro 0003, 35 at retro 0007 (2026-12-05) and 71 today (29 `ops-tier:1`, 15
  `ops-tier:2`, 9 `ops-tier:3`, 18 `ops-security`); no record shows a close under that rule.
- **Audit housekeeping** (ops/tick/audit.md) says "reconcile PLAN/issues/labels with reality",
  with no test and no procedure.
- **The Planner reads** the current milestone and the `Ops` queue only. Later milestones (M2 to
  M10: 60 open) and issues with no milestone (5) wait unread until their milestone is current.

The closes that did happen came from a design's group table or from the owner by hand: #645
(superseded by ADR 0026, PR #795), #231 (a memory budget step closed when ADR 0017 replaced the
model), #257 (the owner's interactive session: "keep the Playwright cache", the measured
reason). Each named its authority; none was found by a step that looks.

Four kinds stay open today: **moot** (a later merged change, ADR or design made it unnecessary,
or did its work under another number), **contradicted** (it asks for what a newer ADR,
principle, PRODUCT.md line or owner ruling rules out), **off-goal** (it serves no journey, PLAN
row, principle or `Ops` label definition), **misframed** (the need is real but the body asks for
the wrong change, so a Worker would build it).

The class: **a backlog with an entry test and no exit test.** Every filing rule says when an
issue is born; only "its work merged" and "its work is in another issue" say when it ends.

## Why point fixes don't converge
Each of the steps above was given a close by hand when its case was seen: Fold for overlap
(#238's Planner), the over-40 retro close for `Ops` growth (ADR 0012), a design's "Issues in the
group" table for a group it supersedes (ADR 0011 §6). Each covers one cause and one place, and
none names the authority that decides, so a session that applies "no longer true" either closes
nothing (the retro never has) or closes by judgement that nobody can check. Adding a fifth
special case (say, "close review nits older than 30 days") would close by age, not by reason.
The missing decision: **one test for "no longer wanted", the authority each close must name,
who may run it over which issues, and what it may never touch.**

## The invariant
1. **Test and authority.** An open issue is closed as no longer wanted, or reframed, only by
   **Prune**, and only for one of the four kinds, each with an authority on main or GitHub
   that the close names:
   - **moot:** every item it asks for already holds on main; the authority is the merged PR,
     commit, closed-as-completed issue or merged ADR that made it hold;
   - **contradicted:** it asks for a change that an accepted ADR clause, a principle (by ID), a
     `docs/PRODUCT.md` line, a CONSTITUTION rule or an untagged owner comment (by URL) rules
     out, and it doesn't itself ask to change that authority (an issue proposing to amend an ADR
     is not contradicted by it);
   - **off-goal:** it asks for a non-goal (`docs/PRODUCT.md` §3, PLAN.md §1's explicit
     non-goals), the authority being that line; or, for an agent-filed issue, it serves no
     journey ID, PLAN.md §4 or §8 row, principle or CONSTITUTION rule (a product-area issue), or
     fits none of ops/tick/record.md's four `Ops` label definitions (a process-area issue), the
     authority being the list it was read against, named;
   - **misframed:** the need is real, but an authority of the kinds above (or a merged change
     to the files it names) shows that the change it asks for is the wrong one (wrong layer,
     a superseded approach); a body some of whose items are moot is misframed too.

   No authority to name means no prune. Age, size and tier are not authorities.
2. **Actions.** On an agent-filed issue (tagged body, by `jacobdam`) that no one is working on
   and that no exception below covers:
   - moot, contradicted, off-goal: close as not planned, with a tagged comment whose first line
     is `🤖 jpdf-agent Pruned: <kind> (<authority>)` and that says what would make the work
     wanted again;
   - misframed: edit the body (it has no owner comment, or it would be an exception): a first
     line `Reframed: <authority> (<date>)` under the tag, the asked change rewritten to the one
     the authority calls for, done items struck; remove `ready`, so the next run's step 2 gates
     the new text (Prune runs after step 2, so the same run doesn't).
3. **Exceptions: asked, never closed or edited.** An untagged owner issue; a tagged issue
   labeled `human` or with any untagged owner comment on it; an owner pick (planner.md step 2);
   an issue labeled `owner-todo`, `security`, `crash`, any `sev:*`, `ops-security`, any
   `ops-sev:*`, `design`, `design-pending`, `design-product`, `deferred`, `blocked`,
   `exit-path` (planner.md step 4 reads a not-planned close of one as work left) or `digest`
   (a report, not work); one with an open PR or a live claim (`in-progress` with a worktree or
   PR on its branch). Prune posts a tagged comment whose first line is
   `🤖 jpdf-agent Prune question: <kind> (<authority>)` with the options (close, reframe, keep),
   unless a `Prune question` with the same kind and authority is already on the issue, and
   changes nothing else: no label, no edit. Against owner text (an owner issue, or the parts an
   owner comment adopted), an ADR, principle or PRODUCT.md line is no authority, since owner
   instructions override ADRs (ops/TICK.md §2 rule a): only a newer untagged owner comment or a
   CONSTITUTION rule is. The owner reads the questions where the asking session lists them
   (invariant 7: `ops/QUEUE.md` for the Planner, the audit record, the weekly retro record) and
   in the issue's notifications; a security or crash issue's question is also for the next
   audit's label re-check (ops/tick/audit.md), a deferred one's for step 1a, a design one's for
   its design session. A moot `exit-path` issue no longer qualifies for the label (its closing
   delivers nothing PLAN.md §8's row still lacks), so the Planner's step 2 removes the label
   from it, and a later Prune pass closes it when invariant 4 allows (no dependent that is an
   exception, such as an `exit-path` issue that names it on its `Depends on:` line); otherwise
   it gets only a question, like any other `exit-path` question, and waits for the owner.
4. **Dependents first.** Prune never lets a close unblock a dependent by accident (today any
   close counts as met on a `Depends on:` line; #803 proposes that a not-planned close keeps
   blocking). An issue named on an open issue's `Depends on:` line, or as the fix a deferred
   issue names (planner.md step 1a), is pruned only as moot and only when every such dependent
   is itself open to Prune's edits (agent-filed and outside invariant 3's exceptions, so a
   deferred dependent never is): then each dependent is re-pointed first, its `Depends on:`
   entry removed with a tagged comment naming the authority, since the work it waited for is on
   main. Any other case (another kind, or a dependent that is an exception): a `Prune question`
   on the issue and a tagged comment on each dependent naming it, and nothing is edited or
   closed; Prune tests an agent-filed dependent too, when the cursor reaches it.
5. **Reopen stands.** An issue with a `reopened` event after its newest `Pruned:` comment is
   not pruned again by the same authority; only an authority merged or written after the reopen
   counts. Its reopen is a ruling, as a reopened task is (ops/tick/design-technical.md step 5).
6. **Who runs it, over what, bounded.**
   - The **Planner**, every run, in planner.md step 2c before Fold, over the issues step 2
     gates (the current milestone's open issues and the `Ops` queue: `ops-tier:1`, `ops-tier:2`,
     `ops-sev:high`): at most **15** issues a run, in issue number order from the cursor its
     newest Planner journal record's `Prune:` line names, wrapping; a `planner new-issues` rerun
     tests its new issues instead and leaves the cursor. While a Planner PR is held (planner.md
     step 6: later Planners change labels only), Prune doesn't run.
   - The **audit**, in its housekeeping, over every other open issue (later milestones, no
     milestone, `Ops` issues the queue never picks): at most **25** an audit, with its cursor in
     the audit record (`docs/audits/NNNN.md`, a `Prune:` line). This replaces the "reconcile
     PLAN/issues/labels with reality" clause for issues; labels and PLAN stay as they are.
   - The **retro's** over-40 `Ops` close applies this test (no other close): over 40 open, it
     tests at most 25 `Ops` issues, in issue number order from the cursor of the newest weekly
     retro record's `Prune:` line (`docs/retros/NNNN.md`), wrapping. Its actions are the closes of
     invariant 2 and the questions of invariant 3 only: a misframed issue, or a moot one with a
     dependent, gets a `Prune question`, since the retro adds or removes no label and edits no
     body (ADR 0018 clause 3, P7).
   - No other session prunes. A Worker or reviewer that sees a candidate names it in a tagged
     comment on the issue, which the next run reads with the issue.
7. **Record.** Each pruning session's record has one line
   `- Prune: #A–#B (n tested): pruned <k> (<#N kind>, …), reframed <r> (…), asked <q> (…); cursor #B`
   (`- Prune: none tested` when there were no candidates): the Planner's journal record, the
   audit record, the weekly retro record, each listing its prunes, reframes and questions with
   their issues. The Planner also lists them in `ops/QUEUE.md` next to the folds, so a run
   that prunes, reframes or asks is a reviewed work PR (planner.md step 6), as the audit and
   retro PRs are.

## Enforcement
1. **types:** none; a close is a GitHub action a session takes from text it reads.
2. **a lint or gate:** none. `cargo xtask issue-lint` could check that every not-planned close
   since the merge has a `Folded into`, `Pruned:` or task-close comment, but the account is shared
   with the owner, whose closes need no comment, so the check would flag every owner close;
   rejected. The cursor and the cap need no gate: a run that tests more is only slower.
3. **a measurement:** the weekly retro reports, from the `Pruned:` comments of the last 30 days
   (`gh search issues --repo jacobdam/jpdf3 '"🤖 jpdf-agent Pruned:" in:comments'`): prunes per
   Planner run and per audit, and **false prunes**: a pruned issue reopened (a `reopened` event
   after its `Pruned:` comment), or its work filed again (a new issue asking for the same change,
   by judgement, the new issue named). Bound: false prunes ≤ 10% of the 30 days' prunes, or ≤ 1
   when they are fewer than 10. Over it, the retro files a `design` issue to reopen this ADR
   (ADR 0011 §6, "Close the loop"), naming the false prunes and their kinds, and the kind with
   the most false prunes is asked, not closed, until that design merges (the retro says so on
   the issue and in its record).
4. **reviewer vigilance:** P20 (below), in the brief of the Planner PR (whose diff holds
   `ops/QUEUE.md`), the audit PR (`docs/audits/`) and any PR changing the files it lists.

## Verification
- Planner, audit and retro PR reviewers check each listed prune: the issue is not an exception,
  the kind's test holds for the authority named (read on main or GitHub), its dependents were
  re-pointed or it has none, and the record's `Prune:` line matches the comments posted.
- The retro's false-prune count is the measure of whether the test is right.

What still passes: a prune whose authority is real but read wrongly (a merged PR that did only
part of the item) is caught only by a reviewer or a reopen; a reviewer who checks only the
QUEUE.md list against the comments and not each authority passes a wrong prune; off-goal by
"fits no list" is a judgement and is the kind most likely to be a false prune, which the
retro's per-kind count shows first; an issue that should have been pruned and was tested and
kept is never counted (the measure counts false closes, not missed ones).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #856 | superseded (closed by this ADR's PR, with a link) | its starting point is taken, revised as the invariant above says |
| #864 | closed by this ADR's PR (the design issue) | the route of the owner's endorsement of #856 |
| #645 | kept closed (evidence) | a close by a design's group table (ADR 0026), cited as a close that named its authority |
| #231 | kept closed (evidence) | a close by a design's group table (ADR 0017), cited the same way |
| #257 | kept closed (evidence) | a close by the owner's interactive session with its measured reason, cited the same way |
| #803 | kept | its blocked-by links are not decided here; invariant 4 holds under either rule, and "Requirements on future callers" says what changes when #803 lands |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Prune instruction text, strict lane (its exceptions restate which issues carry owner text, ops/tick/review.md Lanes), about 120 lines: ops/tick/planner.md step 1 (load `docs/PRODUCT.md` §2 and §3, PLAN.md §1's non-goals, both ADR indexes and the principle headings), step 2's "Close nothing" naming Prune as an exception and its exit-path test saying a moot issue no longer qualifies, step 2c's **Prune** bullet before Fold (invariants 1 to 6, the Planner's set, cap and cursor), step 5 (QUEUE.md lists prunes, reframes and questions), step 6 (the record's `Prune:` line, invariant 7; no Prune while a Planner PR is held); ops/tick/audit.md's housekeeping (the audit's set, cap and cursor, citing planner.md's Prune, replacing "reconcile PLAN/issues/labels with reality" for issues); ops/tick/retro.md (the over-40 close runs Prune's test with closes and questions only, its cap and cursor; the false-prune measure and its bound, Enforcement 3); ops/tick/record.md (the `Prune:` line in the Planner's, the audit's and the retro's records); AUTOMATION.md (the Planner's and the audit's paragraphs); a Status note on ADR 0011 (§1's Planner, Audit and Retro rows), ADR 0012 (its `Ops` consequence) and ADR 0018 (clause 3: the retro's prune closes and questions, no labels) naming this ADR | #864 |

Each task issue carries `Designed in: #864` and `Depends on: #864` lines
(ops/tick/design-technical.md step 5).

## What reviewers check against
P20, added to ops/PRINCIPLES.md (its entry there, quoted whole):

> **P20. An issue no longer wanted is pruned only by a named authority, never past owner text or a dependent**
>
> - **Invariant:** an open issue is closed as no longer wanted, or its body reframed, only by
>   Prune (ops/tick/planner.md step 2c; the audit's housekeeping and the retro's over-40 close run
>   the same test), only as moot, contradicted, off-goal or misframed, and only with the authority
>   the kind requires named in a `🤖 jpdf-agent Pruned: <kind> (<authority>)` comment or a
>   `Reframed:` line; no authority, no prune, and age, size or tier is no authority. Against owner
>   text only a newer untagged owner comment or a CONSTITUTION rule is an authority. Prune never
>   closes or edits an owner issue, a `human` issue, an issue with an untagged owner comment, an
>   owner pick, an issue labeled `owner-todo`, `blocked`, `deferred`, `design`, `design-pending`,
>   `design-product`, `security`, `crash`, `sev:*`, `ops-security`, `ops-sev:*`, `exit-path` or
>   `digest`, or one with an open PR or a live claim: it asks there with one
>   `🤖 jpdf-agent Prune question:` comment per kind and authority, and adds no label. It closes
>   an issue that an open issue's `Depends on:` line or a deferral names only as moot and only
>   after re-pointing each dependent, every one of which is open to its edits; a reopen after a
>   prune stands against the same authority. The retro's prunes are closes and questions only.
>   The Planner tests at most 15 issues a run, the audit and the retro at most 25 each, each from
>   a cursor in its record's `Prune:` line.
> - **Decided in:** ADR 0031.
> - **Enforced by:** reviewer vigilance in the Planner, audit and retro PRs; the weekly retro's
>   false-prune count (a pruned issue reopened or its work filed again within 30 days: at most
>   10% of the prunes, or 1 when fewer than 10), over which it files a `design` issue to reopen
>   ADR 0031 (ADR 0031, Enforcement 3).
> - **Reviewers check:** each prune names an authority of its kind that holds on main or GitHub;
>   no exception was closed, edited or labeled; dependents were re-pointed first; the record's
>   `Prune:` line matches the comments posted; no text closes an issue as no longer wanted by
>   age, size or tier.
> - **Paths:** `ops/tick/planner.md`, `ops/tick/audit.md`, `ops/tick/retro.md`,
>   `ops/tick/record.md`, `ops/QUEUE.md`, `docs/audits/`, `docs/retros/`, `AUTOMATION.md`.

## Requirements on future callers
- **#803's blocked-by links**, if they replace `Depends on:` lines: invariant 4 re-points the
  link (removes the blocked-by link on a moot prune, with the same comment) instead of the line,
  and a prune close stays "not planned", never "duplicate" (a fold's close under #803), so the
  two stay apart in the graph. Under #803's rule a not-planned close keeps blocking until the
  link is re-pointed, which is what invariant 4 already requires.
- **#247's area threshold and the Gardener** (ADR 0011 §1, #238): a stale-issue sweep they add
  reports candidates; it closes nothing except by Prune's test, with its comment.
- **A QC or user-advocate session** (ADR 0011 §1) that finds an issue made moot by its tests
  comments on it as a Worker does (invariant 6); it doesn't prune.

## Consequences
- Easier: the backlog shrinks by reasons anyone can check; a Worker no longer picks an issue
  whose work is done or ruled out; `Ops` past 40 has a procedure; later milestones are read
  before they become current.
- Harder: each Planner run reads up to 15 issues against the goal documents (bounded by the
  cap), and its reviewer checks each prune; the audit and, over 40 `Ops` issues, the retro
  read up to 25 more each.
- Not covered: a whole later milestone that no longer fits the plan (that is a PLAN.md change,
  the owner's); contradictions between instruction files, ADRs and docs (#856's "Not in scope",
  as #845 and #846 did by hand); an issue tested and kept wrongly, which no count sees.
