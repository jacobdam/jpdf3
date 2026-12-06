# 0035. A pull from `Ops` is held by its own term; only an audit's or a retro's ask gets a `Pulled from Ops:` marker

Status: proposed (design issue #813; queued by PR #812's review round 2, R2.3, deferred, and
labelled `design` by the Planner of 2026-12-06, PR #918 R1.3). Constrains the process only.
Amends ADR 0019 clause 4 (how a pull is recorded) as ADR 0027 clause 6 narrowed it, and
ops/PRINCIPLES.md P9. A design ADR merges 24 hours after the latest of: its PR marked ready, its
last `ai-review` success, the owner's last `/release`, unless the owner comments `/hold` (ADR
0011 §7; ops/tick/design-technical.md step 5).

## The problem class
One issue: #813, deferred from PR #812 (ADR 0027 task 2, merged 2026-12-05), review round 2,
finding R2.3 (minor). P9's invariant ends: "An `Ops` issue enters a numbered milestone only by
term 1 starting to hold, an owner pick, or an audit's or a retro's request (…), recorded in a
tagged `jacobdam` comment `🤖 jpdf-agent Pulled from Ops: <Mn> (<why>)` that keeps it there."
Read literally, all three ways get the marker. Since PR #812, ops/tick/planner.md step 2 ("Pulls
from `Ops`") posts the marker only for an audit's or a retro's ask; a term 1 move gets a plain
tagged comment naming the gate or step that needs it, and an owner pick is held by the owner's
own statement (P9's own owner-pick sentences, ADR 0019 clause 3). ops/tick/record.md
Discoveries term (6) and ops/tick/audit.md read the marker the same way.

The class: a principle entry that restates a rule in prose that names the old form after the ADR
that changed the form. ADR 0027 clause 6 said ADR 0019 clause 4's first pull "reduces to term 1"
and kept the third and fourth "unchanged in form", but it didn't say in words that the first
pull loses the marker, and its P9 note (removing terms 2 and 5 and the overlap pull) left the
marker sentence covering all three.

## Why point fixes don't converge
No fix was tried: P9 changes only through a design ADR (ops/PRINCIPLES.md, Who reads it), so a
Worker can't align it. The missing decision is the one this ADR records: what holds each kind
of pull, so that the marker means exactly "an audit or a retro asked". Without it, a reviewer
applying P9's Reviewers check could expect a marker on a term 1 move (#813), and a Planner
following P9 instead of planner.md would post one, which then holds the issue as term 6 after
term 1 stops holding: the opposite of planner.md's "once nothing needs it, it moves back to
`Ops`".

## The invariant
Each way into a numbered milestone is held by its own record, and only those:
1. **Term 1** (the milestone's gate, its last step or the next milestone's first issues need
   it): held by term 1 alone. The Planner's move posts a plain tagged comment naming the gate
   or step, never a `Pulled from Ops:` marker, and the issue goes back to `Ops` once nothing
   needs it.
2. **An owner pick** (term 4): held by the owner's newest statement about the issue's milestone
   (ADR 0019 clause 3, P9), never by a marker.
3. **An audit's or a retro's ask** (term 6): held by the tagged `jacobdam` comment whose first
   line is `🤖 jpdf-agent Pulled from Ops: <Mn> (<the ask and its reason>)`, until the issue
   closes or a newer owner statement moves it.

A `Pulled from Ops:` comment that names no audit or retro ask holds nothing (as planner.md step 2
already says for those from before ADR 0027).

## Enforcement
1. **types:** none; the rule is about GitHub comments a session writes.
2. **a lint or gate:** none. A check would need the comment history of every issue and the
   reason for each move, which only the Planner reads; the audit already lists every issue a
   `Pulled from Ops:` comment holds, with the pull it names (ops/tick/audit.md), so a marker
   without an ask shows up there.
3. **a measurement:** none beyond ADR 0027's success check (no open process-area issue in the
   current milestone is held by no clause 6 term), which this ADR doesn't change.
4. **reviewer vigilance:** P9's amended invariant and Reviewers check (below). This is the
   level that failed in #813, so the amendment makes the text say what planner.md does.

## Verification
The text already in force (ops/tick/planner.md step 2, ops/tick/record.md Discoveries term
(6), ops/tick/audit.md) matches the invariant; only P9 doesn't. After this PR, `grep -n
"Pulled from Ops" ops/PRINCIPLES.md ops/tick/*.md` shows every rule naming the marker for an
audit's or a retro's ask only. What still passes: a Planner that posts a marker on a term 1 move
anyway, or a reviewer who misses it; the audit's list of held issues is where that shows.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #813 | closed by this PR | P9 amended below; no pick, check or TICK text changes |

## Tasks
None. ops/tick/planner.md, ops/tick/record.md and ops/tick/audit.md already follow the
invariant (PR #812); the amendment of P9 is in this PR. ADR 0019's Status line already says
ADR 0027 narrowed term 6 to an audit's or a retro's ask; P9's `Decided in:` line and the
ops/adr/README.md row point to this ADR.

## What reviewers check against
P9, as this PR amends it (the last sentence of its invariant, one added Reviewers check clause,
and its `Decided in:` line):

> An `Ops` issue enters a numbered milestone only by term 1 starting to hold, held by term 1
> alone (the Planner's move posts a plain tagged comment naming the gate or step, and the issue
> goes back to `Ops` once nothing needs it); by an owner pick, held by the owner's statement
> above; or by an audit's or a retro's request (ADR 0027 removed the overlap pull and the term 2
> pull), recorded in a tagged `jacobdam` comment `🤖 jpdf-agent Pulled from Ops: <Mn> (<why>)`
> that keeps it there (ADR 0035).

> Reviewers check: … a rule that records a pull from `Ops` posts the `Pulled from Ops:` marker
> only for an audit's or a retro's ask, never for a term 1 move or an owner pick.

Paths (unchanged): `ops/TICK.md`, `ops/tick/`, `AUTOMATION.md`, `ops/QUEUE.md`.

## Requirements on future callers
A new way into a numbered milestone (a new term, by an ADR, as P9's Reviewers check requires)
names its own holding record; it reuses the `Pulled from Ops:` marker only if it is an ask that
should hold the issue until it closes or the owner moves it.

## Consequences
Easier: P9 and planner.md say the same thing, so a reviewer applying P9 grades a term 1 move
correctly, and the marker keeps one meaning for the audit's list. Harder: nothing. Not covered:
how term 1 is judged (planner.md step 2, unchanged), and ADR 0019's own text, which still
describes the marker for every pull; ADR 0019's Status line points to ADR 0027 for the narrowing,
and P9 to this ADR.
