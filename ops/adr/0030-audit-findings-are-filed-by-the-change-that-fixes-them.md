# 0030. Audit findings are filed by the change that fixes them; a root-cause group goes to design by the Planner's group test

Status: proposed (design issue #863, the route of the owner's endorsement of #848,
https://github.com/jacobdam/jpdf3/issues/848#issuecomment-7440131043, made before PR #868
reached main, so it endorses #848's body as written: two options and no choice between them,
which #863 gives to a Design: technical session as a process question, ADR 0011 §7). A process
decision: it constrains what an audit session files. Takes #848's option 2 and amends ADR 0011
§1's Audit row. Touches no protected path. It restates, and keeps, where a security finding
goes (ADR 0009: a `sev:*` label, its own `security` issue, medium and low in M10; rule d), and
makes that issue the one exception to "one issue per finding" (invariant 1), so a review of it
and of its task runs in the strict lane (ops/tick/review.md Lanes). A design
ADR merges 24 hours after the latest of: its PR marked ready, its last `ai-review` success, the
owner's last `/release`, unless the owner comments `/hold` (ADR 0011 §7;
ops/tick/design-technical.md step 5).

## The problem class
Two texts tell an audit session what to file, and they disagree (#848):
- ADR 0011 §1, Audit row (owner-approved, PR #239): findings are "grouped by root cause, each
  group one `design` issue with its questions; only `crash`, `sev:critical` and `sev:high`
  findings become plain issues for the queue (`sev:medium`/`sev:low` ones also keep their M10
  issue, ADR 0009)".
- ops/tick/audit.md ("Findings → issues", "weak spots → issues", "Gaps → new journeys + issues",
  and a posted `**Audit findings → issues**` map on the audit PR) and AUTOMATION.md §10, which
  #848 reads as one plain issue per finding. No amending ADR and no ADR 0011 task (§9) covers
  the grouping, so no session was ever told to do it.

What audits do, read from their records: findings go into the issues of the change that fixes
them, and the record names the root-cause groups in a **Main findings** section that cites
those issues. Audit 0008 (docs/audits/0008.md): 47 findings (AS.1–AS.11, AC.1–AC.7,
AC.101–AC.115, CX.1–CX.14) went into 11 new issues (#774 to #784) and comments on 3 open ones
(#217, #514, #751; its comment on #759 holds no finding); its Main findings name 3 groups, each
by its issues. One security finding is in two issues on purpose: CX.4 (sev:medium) is fixed by
#514's migration (M1, not a `security` issue) and also has its own M10 issue #784, so the M10
gate sees its grade. Audits 0005, 0006 and 0007 have Main findings too (docs/audits/0005.md line
80, 0006.md line 85, 0007.md line 101), and audit 0005's PR fixed
the spec sentences behind AC.2, AC.3 and AC.5 itself (AC.2 and AC.3 also stayed in #218 for the
rest of their fix).
None of the four filed a `design` issue.

Groups still reach design by another path: the Planner's step 2a (a follow-up chain of 3 or
more issues, or 5 or more open issues on one subsystem, with no `design` issue or merged design
ADR covering it). Its `design` issue #793 (2026-12-05, from retro 0007's count of forming
groups: the chains #105 → #547 → #747 and #511 → #554 → #645) became ADR 0026. One of its
issues, #554, is also in audit 0007's main finding 1, though #793 doesn't cite the audit.

The class: a rule about where findings go that no session's instructions carry, so the ADR and
practice drift apart and the next reader can't tell which one holds.

## Why point fixes don't converge
Each side can be made true in isolation, and each costs something the other doesn't say:
- **Option 1** (audit.md follows ADR 0011) puts every finding outside `crash`, `sev:critical`
  and `sev:high` behind a design: a `design` issue, the Planner's `ready`, an ADR PR with its
  review rounds, the 24-hour window, the tasks, the Planner again, then a Worker. For a group
  of point fixes (audit 0008's #775: 15 test gaps and stale lines in xtask) that is about five
  sessions and a day before the first fix, where a plain issue takes one Worker session. The
  ADR template asks for an invariant and enforcement; most audit findings are instances of an
  invariant that already exists (a test gap, a stale sentence), so the ADR would have nothing
  to decide. And the grouping would be the audit's judgement at the moment of the audit, while
  the Planner's step 2a test and, once built, #247's area threshold count groups by the same
  issues the audit files.
- **Option 2** as #848 words it ("one issue per finding") is not what audits do either: they
  file per change, not per finding, and the root-cause view lives in the record. Amending ADR
  0011 to "one issue per finding" would replace one drift with another.

The missing decision: **where the root-cause grouping lives**. It is the detection of groups,
which ADR 0011 §4 made mechanical (counts over issues), not a filing format.

## The invariant
1. **Filing.** An audit files every finding where the change that fixes it is: findings that
   one change fixes share an issue, a new one or an open issue that already makes that change
   (a tagged comment naming the finding IDs), or the audit PR itself when it makes the whole
   change; a finding the audit PR fixes in part also goes into the issue of the rest, as audit
   0005's AC.2 and AC.3 did (#218). The audit record maps every finding ID to its issue or to
   the audit PR. A finding the audit PR fixes whole needs no issue, a security one included. **The one exception:** a security finding (ADR 0009's table gives
   it a `sev:*` grade) whose change is in an issue that is not a `security` issue with that
   grade also gets its own `security` issue with its `sev:*` label, in the milestone ADR 0009
   gives it (M10 for medium and low, as ADR 0011 §1's "also keep their M10 issue" said), so the
   release gate sees it; the map names both, as audit 0008 did for CX.4 (#514, #784). The
   other labels, milestones and grades are those ADR 0009, ops/tick/record.md's Discoveries and
   ADR 0011 §4 already give; this ADR changes none of them.
2. **Grouping.** The audit record's Main findings names each root-cause group the audit sees,
   by its issues. A group goes to design only by the Planner's group test (ops/tick/planner.md
   step 2a; #247's area threshold once built): a follow-up chain of 3 or more issues, or 5 or
   more open issues on one subsystem, with no open `design` issue or merged design ADR covering
   it. An audit whose main finding meets that test files the `design` issue itself, without
   `ready` (the Planner gates it, ADR 0011 §1), listing the group; one that doesn't meet it
   stays plain issues. The owner, a review-cap escalation (ADR 0011 §5) and QC escapes (§6)
   still queue designs as before.

## Enforcement
1. **types:** none; this is text a session writes.
2. **a lint or gate:** none. A finding-to-issue map is free text in a record; a parser for it
   would grade the record's format, not whether the grouping is right.
3. **a measurement:** the weekly retro already counts the groups the Planner missed (a chain of
   3 or more follow-ups, or 5 or more open issues on one subsystem, with no `design` issue
   within 7 days of forming; ops/tick/retro.md) and asks for #247 when it finds one. Groups an
   audit names and doesn't file reach that count through the same issues.
4. **reviewer vigilance:** P19 (below) in the brief of the audit PR, whose diff holds
   `docs/audits/`, and of any PR that changes ops/tick/audit.md.

## Verification
- The audit PR's reviewer checks the record: every finding ID of the posted reports appears in
  the findings-to-issues map, each Main finding cites its issues, and a main finding that meets
  the group test has a `design` issue or names the open one covering it.
- The retro's missed-group count stays the measure that groups reach design.

What still passes: an audit that bundles unrelated findings into one issue to keep the count
low (under the group test's counts too), or splits one change's findings across issues; an
audit that files a `design` issue for a group below the test (the retro counts only groups with
too few designs, not too many); a group that meets the test only once the audit's own new
issues are counted and that the audit doesn't see (the Planner's next run catches it by the
same test). All but the last are reviewer vigilance only.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #848 | superseded (closed by this ADR's PR, with a link) | its option 2 is taken, worded as the invariant above |
| #863 | closed by this ADR's PR (the design issue) | the route of the owner's endorsement of #848 |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Audit filing text, strict lane (it restates where security findings go, ADR 0009; ops/tick/review.md Lanes), about 50 lines: ops/tick/audit.md's Reviews bullet and its "weak spots → issues" and "Gaps → … issues" say invariant 1 (one issue per change, or the audit PR; the findings-to-issues map; a security finding whose change is in another issue also gets its own `security` issue with its `sev:*` label and ADR 0009's milestone, the map naming both) and invariant 2 (Main findings by issues; a `design` issue without `ready` only for a group that meets ops/tick/planner.md step 2a's test); its Record bullet names the map and Main findings as parts of `docs/audits/NNNN.md`; AUTOMATION.md §10's list says the same in one line; ADR 0011's header gains `Amended by ADR 0030 (#863): §1's Audit row`, as earlier amendments did | #863 |

Each task issue carries `Designed in: #863` and `Depends on: #863` lines
(ops/tick/design-technical.md step 5).

## What reviewers check against
P19, added to ops/PRINCIPLES.md (its full entry there; invariant and reviewer line quoted):

> **P19. An audit files findings by the change that fixes them; a group goes to design by the
> Planner's group test.** Invariant: every finding an audit's reports list is filed where the
> change that fixes it is (one issue per change: a new one, an open issue making that change, or
> the audit PR when it makes the whole change; a part it leaves goes into the issue of the
> rest), and the audit record maps each finding ID there; a security finding whose change is
> in an issue that is not a `security` issue of its grade also has its own
> `security` issue with its `sev:*` label, in the milestone ADR 0009 gives it (M10 for medium
> and low), and the map names both. The record's Main findings names each root-cause group by
> its issues, and the audit files a `design` issue (without `ready`) only for a group that meets
> ops/tick/planner.md step 2a's test, with no open `design` issue or merged design ADR covering
> it. Other labels, milestones and grades stay as ADR 0009 and ops/tick/record.md give them.
>
> Reviewers check: every finding ID in an audit's posted reports is in the record's map, in
> one issue (or the audit PR), plus its own `security` issue when the exception applies;
> findings in one issue share the change that fixes them; each Main finding cites its issues,
> and one that meets step 2a's test has a `design` issue or names the open one covering it; no
> text files a `design` issue for a group below that test, or holds a plain finding back for a
> design.

Paths: `docs/audits/`, `ops/tick/audit.md`, `AUTOMATION.md`.

## Requirements on future callers
- When #247 builds the area threshold, it replaces step 2a's test for audits too: the audit
  reads the same threshold (by `cargo xtask` output once it exists) instead of judging a chain
  or subsystem count by hand.
- A QC session (ADR 0011 §1, task 5) that files findings follows invariant 1 for its bugs; its
  escape lines (§6) are its own group test and are unchanged.
- A user advocate (ADR 0011 §1, task 8) files `ux` findings the same way.

## Consequences
- Easier: an audit's point fixes reach Workers in one Planner step, as they do now; ADR 0011
  and the audit instructions say the same thing; one group test, applied by whoever sees the
  group first.
- Harder: one thing changes for an audit: a security finding filed in a non-security issue
  now always gets its own `security` issue (audit 0008 left sev:low CX.9, CX.10, CX.11, CX.12,
  CX.13 and AS.6 without one, a gap its record names). The findings-to-issues map is already in
  recent records (docs/audits/0005.md, 0008.md); task 1 makes audit.md ask for it there. The audit PR's reviewer gets one more check (the map and the group
  test).
- Not covered: a root-cause group that the counts never see (two issues with one deep cause
  and no follow-up chain) reaches design only through a reviewer, the owner or a later
  escalation, as before this ADR. ADR 0011 §1's Audit row meant to catch those; this ADR
  trades that for speed and says so.
