# 0027. Step 10 splits worker capacity 3 product : 1 Ops, takes the exit path first, and ops security has its own track

Status: proposed (design issue #800; filed in the owner's interactive session of 2026-12-05,
which asked for this design and chose three of its points there: the exit path first in the
product share, owner sessions on process work counted toward the Ops share, the ratio 3:1).
Amends ADR 0009 (its two policy-check rows), ADR 0011 §3 (step 10's below-budget order), ADR
0012 §2 and ADR 0019 clauses 1 and 4 (the milestone terms and the pulls), and ADR 0018 clause 4
(where `stall` issues live). A design ADR merges 24 hours after the latest of: its PR marked
ready, its last `ai-review` success, the owner's last `/release`, unless the owner comments
`/hold` (ADR 0011 §7; ops/TICK.md §8 step 5).

## The problem class
M1 is not closing fast enough, and the sessions show why. #800 counts it from the issue side;
this ADR re-measured it from the journal records on origin/main (every `- Session:` line under
`ops/journal/2026-11-29`, `-11-30`, `-12-04` and `-12-05`; no session ran on 12-01 to 12-03),
119 sessions in all:

| Where the sessions went | Sessions |
|---|---|
| Owner instructions (rule a: `worker owner-comment`, `owner-routed`, `owner-issue`, `owner-done`) | 64 |
| … of which no-change repeat picks of a parked #510 item (record-only PRs) | 32 |
| `worker ready` (step 10) | 24 |
| … on process issues: #424, #425, #426, #480, #526, #531, #547 | 7 |
| … on product issues that are review follow-ups or test strength: #229, #543, #545, #552, #555, #556, #557, #558, #559 | 9 |
| … on product issues on M1's exit path (PLAN.md §8's M1 row): #26, #61, #64, #446, #513, #569, #570 | 7 |
| … the M1 gate's own measurement: #566 | 1 |
| Rule d (`worker crash-security`): #217, #554, #629, each an ops subject graded `sev:high` | 3 |
| Planner, retro, audit, Design: technical, own PR (with `scheduler-bug`), design window, main red, flaky | 28 |
| **Sessions whose merge touched a product path** (`crates/`, `bindings/`, `apps/`, `fuzz/`, `tools/jpdf-cli/`, `tools/fsio/`) | **29** |

Product merges on main: 2, 7, 4 and 2 on the four active days (15, 3.75 a day).

#800's "about half of the 24 `worker ready` sessions" is 7 of 24 by this count (10 of 27 with
the three rule d picks, which #800 names in the same list). The repeat picks were the largest
loss and were fixed by #667, #668 and ADR 0020's owner feed (since #706, a session that changes
nothing writes no record, so the records can no longer count such sessions; the driver's pick
log, ADR 0018, can). What remains is four leaks,
each small alone:
1. **Step 10 has no share for process work and no order inside product work.** It picks the
   lowest-numbered ready issue in the current milestone. Process issues that sit in M1 (by ADR
   0019's terms 2 and 6, or by a filing mistake) compete with product work there, and `Ops` gets
   nothing except through pulls into M1 (ADR 0019 clause 4: the Planner of 2026-12-05 pulled
   #745, a judge-scan variant, on audit 0008's ask). Inside product work, older review follow-ups outrank the exit path
   by number: 9 of the 16 product picks above were follow-ups while #572 to #583 (the filters,
   xref streams, object streams, repair, the security handler, the wide-shard exit run) waited.
2. **The product-first rule never acts.** ADR 0011 §3's "below 70%, the lowest-numbered product
   issue first" needs `area:` labels, and #308, which adds them, has sat in `Ops` without
   `ready` since 2026-11-24. The work mix also counts any milestone session as progress, so a
   process issue filed in M1 raises it.
3. **One `security` label covers two threats.** ADR 0009's rubric grades a hostile PDF against
   the product, and its policy-check rows also grade bypasses of the loop. Rule d then puts every
   loop `sev:high` ahead of all milestone work (all 3 rule d picks of the week), and the loop's
   `sev:medium` issues wait in M10 and hold the release gate (#182, #252, #263, #400, #630, #631,
   #633, #634, #778, #780, …).
4. **Inside `Ops`, nothing orders shipping work before new guardrails.** When a pull brings an
   `Ops` issue in, a judge-scan variant (#745, #793's group) and a scheduler fix (#308, #668)
   look alike.

The class: **the scheduler gives sessions to whatever is ready and lowest-numbered, so the share
each kind of work gets is set by where issues happen to be filed, not by a decision.**

## Why point fixes don't converge
- ADR 0011 §3 (the work-mix budget) orders product first below 70%, but depends on a labelling
  task (#308, filed 2026-11-24, in `Ops` without `ready`) that is itself process work in `Ops`,
  which step 10 never picks. The fix waits for
  the thing it fixes.
- ADR 0012 §2 and ADR 0019 moved process issues out of numbered milestones, then added ways
  back in (terms 2 and 6, four pulls) so that `Ops` work would get done at all. Each way back in
  is a door through which process work lands in M1 again (#745), because `Ops` itself has no
  share.
- ADR 0009 took security medium and low out of the queue but kept "high" for both product and
  loop threats, so every loop finding a reviewer can argue up to high jumps all of M1 (#217,
  #554, #629).
- Moving issues by hand (the owner on 2026-11-28; the planned one-time pass of #800) fixes the
  backlog of today, not the next filing.

The missing decision: **how many worker sessions product and process work each get, and in what
order inside each, as configured numbers and labels the scheduler reads**, with the milestone
deciding only what the milestone must contain.

## The invariant
1. **The split.** Over the newest `window` *work records* (clause 2), step 10 picks from `Ops`
   when `o × (product + ops) < n × ops` (n = the records in the window, at most `window`; o =
   the Ops records among them; `ops`, `product` and `window` are the three values of the
   `[capacity]` table in `ops/areas.toml`, today 1, 3 and 12, so `Ops` is due while fewer than 3
   of the last 12 are Ops), and from the product queue otherwise. When the queue it
   chose has no candidate, it picks from the other one; when neither has, step 11 runs. The
   budget orders, it never blocks (ADR 0011 §3). Step 10's below-budget product-first order is
   replaced by this rule; the work mix keeps making the Planner due.
2. **The window counts every worker session on an issue, owner sessions included.** A work
   record is a journal record whose `Session:` line starts with `worker` or `qc` and names one
   issue or PR: `#N` as its last word, or an owner-comment URL whose path names the issue or PR.
   A PR counts as the issue its first `Closes #N` links. The record is *Ops* when that issue has
   a process `area:` label (`ops/areas.toml`, kind `process`), *product* when it has a product
   one, and left out of the window when it has none or the PR links no issue. So an owner
   instruction on a process issue, a rule d pick of an `ops-sev:critical` issue, or an own-PR
   session on a process PR fills the Ops share, and step 10 adds no `Ops` pick on top of it
   (owner choice in the session, #800). Design, Planner, audit, retro, owner-feed routing and
   the other records stay out, as they do for the work mix.
3. **The product queue takes the exit path first.** It holds the ready product-area issues of
   the current milestone (step 10's filters otherwise unchanged): those labeled `exit-path`
   first, lowest number first, then the rest, lowest number first. An issue is on the exit path
   of milestone `Mn` when closing it delivers part of PLAN.md §8's `Mn` row (its scope or exit
   columns) or moves a criterion of `ops/judge/gates.toml` `[Mn]`, or when such an issue names
   it on its `Depends on:` line, directly or through other such issues. Only the Planner sets or
   removes `exit-path`, on every run (as it alone gates `ready`, P6), and only on issues in the
   current milestone.
4. **The Ops queue takes shipping work first; new guardrails are parked.** It holds the ready
   issues in milestone `Ops` (exact title), step 10's filters otherwise unchanged, in this order:
   `ops-security` with `ops-sev:high`; then `ops-tier:1`; then `ops-tier:2`; lowest number first
   within each. An `Ops` issue with `ops-tier:3`, `ops-sev:medium`, `ops-sev:low` or none of
   these labels is never step 10's. The tiers:
   - **`ops-tier:1`, ship faster:** the change makes more sessions end in merged milestone work,
     or makes them shorter: scheduler and pick quality (a wrong pick, a repeat or no-change
     session, an idle hour with work waiting), issue sizing, the measurement of throughput, and
     the accuracy of a gate's measurement. `stall` issues (ADR 0018 clause 4) are tier 1.
   - **`ops-tier:2`, cleanup:** text, wording, stale fixtures and duplication with no effect on
     what is picked or how fast it merges.
   - **`ops-tier:3`, guardrail hardening:** a new or stricter check in the judge, the guard, the
     driver, the owner feed, the review rules or a protected file's tests, or a closed gap in
     one, that the `ops-security` rubric doesn't grade critical or high.
   A tier never weakens an existing check: tier 3 means a new check waits, not that an existing
   one may be removed or relaxed (CONSTITUTION 4, 12 and 14 unchanged).
5. **Overrides come before the split and count in it.** An owner instruction is rule a's, ahead
   of step 10, as today. Inside step 10, a ready process-area issue in the current milestone is
   picked first (lowest number), before the split is read: by clause 6 it is there only as gate
   work, an owner pick or an audit's or retro's ask, and each of those is a decision someone with
   the authority made. Its record then counts as Ops in the window (clause 2).
6. **A numbered milestone holds only product work and what its exit or the owner needs.** ADR
   0019 clause 1's terms become: term 1 (the milestone's gate, its last step or the next
   milestone's first issues need it), term 3 (`crash` and product `security` as ADR 0009 places
   them), term 4 (an owner pick, ADR 0019 clause 3 unchanged), and term 6 narrowed to an audit's
   or a retro's ask (ADR 0019 clause 4's third and fourth pulls, unchanged in form and bound: one
   issue per audit record). Term 2 (the fix of a wrong pick or a scheduler failure) is gone: such
   an issue is in `Ops` with `ops-tier:1`, first in the Ops queue after `ops-sev:high`. Term 5
   (`stall`) is gone: stall issues are in `Ops` with `ops-tier:1` (amends ADR 0018 clause 4: the
   Planner still gates them the same day). ADR 0019 clause 4's first pull reduces to term 1, and
   its second, the overlap pull when a milestone is planned, is gone. Every other process-area
   issue is in `Ops`.
7. **Ops security is its own track.** `security` and the `sev:*` labels are product-only: a
   threat to a shipped artifact or its user's data, graded by ADR 0009's table, counted by the
   judge's M4 and M10 gates. A threat to the loop's integrity, whose harm doesn't land in a
   shipped artifact, carries `ops-security` and exactly one `ops-sev:*` label, never `security`
   or `sev:*`. The question is: can text or code from anyone other than the owner steer a
   session, get a change past the judge or a command past the guard, or change a protected path
   without the owner's signature?

   | Label | Meaning | Where and when |
   |---|---|---|
   | `ops-sev:critical` | An active bypass that works on main today: a reproduction shows it, triggered by input that someone other than the owner controls (another login's issue, comment, review or PR, PDF content, a dependency or its build output, a web page) or by a session doing its ordinary work. | rule d, at once, in any milestone (it lives in `Ops`) |
   | `ops-sev:high` | The gap is on main and reachable, but its trigger is text or code only the agent produces and no ordinary session does (#217: a leading U+001C before the tag), or one link of the chain is argued, not reproduced. | first in the Ops queue (clause 4) |
   | `ops-sev:medium` | Needs an unusual setup (a local attacker, a non-default configuration, a race, a dependency compromised after admission), or a check's gap with no input shown to reach it. | parked with tier 3 |
   | `ops-sev:low` | Defence in depth: the strength of the judge's, guard's or driver's tests, hardening with no reachable failure. | parked with tier 3 |

   When unsure between two levels, pick the higher one and say why on the issue (ADR 0009's
   rule). A fault that is both (a license-check bypass that ships tool-only licensed code) is
   product `security`: its harm lands in a shipped artifact. An issue that mixes the two is split
   into one of each. Parked ops issues sit in `Ops`, never in M10, and no gate counts them.

## Enforcement
1. **Types:** none: labels and milestones are GitHub data that sessions write.
2. **A lint or gate:** `cargo xtask next-session` applies clauses 1 to 5 and rule d's
   `ops-sev:critical` term mechanically (task 4), from labels, milestones and the records it
   already reads. `cargo xtask issue-lint` (task 5) reports an open `Ops` issue with no tier and
   no `ops-security`, or with more than one; an `ops-security` issue without exactly one
   `ops-sev:*`; an issue that carries both `security` and `ops-security`, or `ops-sev:*` and
   `sev:*`; `exit-path` outside the current milestone or on a process-area issue; and a
   `[capacity]` table that is missing, has a value of 0 or a `window` that is not a multiple of
   `product + ops`. No protected change is needed: the judge's `sev_counts.py` counts only labels
   starting `sev:`, so `ops-sev:*` issues never reach the M4 or M10 gate, and no judge file
   reads `ops-*` labels.
3. **A measurement:** the weekly retro reports the shares and the exit-path order from the pick
   log and the records (Verification, task 2's §7 text).
4. **Reviewer vigilance:** P16 for the parts that are judgement: which tier, which `ops-sev:*`,
   whether an issue is on the exit path, and whether a process issue in a numbered milestone is
   held by a term. The Planner applies clause 6 on every run (§9 step 2), and the audit checks the
   Planner's labels (§6).

## Verification
- **Fixtures (task 4):** for the split, a window at `ops = 2` of 12 picks `Ops` and one at 3 of
  12 doesn't (the near miss); fewer than 12 records (n = 3, ops = 0 picks `Ops`; n = 0 picks
  product); an empty Ops queue falls back to product and an empty product queue to `Ops`; an
  owner-routed record on a process issue counts as Ops and one on a product issue as product; an
  own-PR record counts as its linked issue; a record naming an unlabeled issue is left out. For
  the queues: `exit-path` before a lower-numbered product issue without it; `ops-sev:high`
  before a lower-numbered `ops-tier:1`; `ops-tier:3`, `ops-sev:medium` and an untiered `Ops`
  issue never picked; a process issue in the current milestone picked before the split. Rule d:
  `ops-security` with `ops-sev:critical` picked; with `ops-sev:high` not. **What still passes
  broken:** a scheduler that classifies records right but reads the wrong issue for a PR (its
  second `Closes`) passes unless a fixture has two; task 4 adds one.
- **The first Planner run after task 3** names in its journal every label and move it makes; it
  should find none to make, since task 3 made them.
- **Success check** (the first weekly retro whose period ends 7 or more UTC days after task 4's
  merge day, ADR 0018 clause 6):
  1. Of the period's work records (clause 2), the product share is at least 70% (target 75%),
     on the days when both queues had a candidate (the pick log's `Rule:` lines say which queue
     was chosen and whether the other was empty).
  2. No step 10 pick in the period took a product issue without `exit-path` while one with it
     was ready (from the pick log's `Rule:` lines): 0.
  3. No rule d pick in the period was an ops issue other than `ops-sev:critical`: 0.
  4. No open process-area issue in the current milestone is held by no clause 6 term: 0.
  5. **Outcome, reported, not a gate:** product merges per active day (baseline 3.75, the four
     active days of 2026-11-29 to 12-05) and exit-path issues closed in the period.

  If 1 to 4 fail, the retro files one `stall` issue per failed check for the Planner (a retro
  moves nothing, ADR 0018 clause 3). If 1 to 4 hold but the outcome hasn't risen above the
  baseline at the second weekly retro, the split is not the lever: the retro files a `stall`
  issue saying so, with both periods' numbers, for the Planner to file a `design` issue that
  reopens this ADR (ADR 0012 §3). That is the check of #800's own premise.
- **What broken implementation still passes:** a Planner that labels every product issue
  `exit-path` passes check 2 (the order is then by number again); the audit reads each
  `exit-path` label against PLAN.md §8 and `gates.toml` (task 2, §6). A session that tiers
  everything `ops-tier:1` passes every check; the audit lists the tiers it would change. A
  session that grades a loop finding `security` instead of `ops-security` passes checks 1 to 4;
  the audit re-reads the open `security` issues' subjects (task 2, §6). None of these is
  mechanical: they are the judgement parts of P16.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #800 | closed by this ADR's PR | the design issue |
| #308 | kept; moved to the current milestone (M1) with `ready` by the first Planner run after this ADR merges, and worked first | #800 ask 5: the split, the work mix and issue-lint all read `area:` labels. A one-time exception to clause 6, recorded here: in `Ops` it would never run before task 4, which needs it |
| #745 | kept; moved to `Ops`, `ops-tier:3` (task 3) | a judge-scan variant (#793's group) that M1's gate doesn't need, pulled into M1 on audit 0008's ask; #800 ask 4 names it for `Ops`. Once the owner endorses #800, that is an owner instruction (rule a), which an audit's ask doesn't outrank; it is not an ADR 0019 clause 3 pick (that needs an owner comment naming the issue), so task 3's comment on #745 links it |
| #793 and its tasks | kept; the tasks are `ops-tier:3` when filed | guardrail hardening (#800 ask 2's examples) |
| #783, #747, #645, #195, #648, #775, #719, #693, #397 | kept, `ops-tier:3` (task 3) | #800 ask 2's tier 3 examples; task 3 confirms each against clause 4's test |
| #668, #539, #753, #754, #689, #663, #482 | kept, `ops-tier:1` (task 3) | #800 ask 2's tier 1 examples; task 3 confirms each |
| #700, #701, #702, #703, #705 | kept; moved to `Ops`, `ops-tier:1` (task 3) | `stall` issues, clause 6 |
| #182, #193, #223, #252, #262, #263, #320, #400, #630, #631, #633, #634, #635, #777, #778, #779, #780, and the subject-checked rest of the open `security` list | regraded by task 3 | each is relabeled `ops-security` with an `ops-sev:*`, kept `security`, or split, by clause 7's test; #262, #635 and #777 mix the two and are likely splits |
| #217, #554, #629 | closed already | the three rule d picks of the week; they show leak 3 |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | #308 (kept): the `area:` and `origin:` labels on every open issue, the filing rule, per-area metrics | #246 (its own) |
| 2 | ops/TICK.md and AUTOMATION.md for clauses 1 to 7: §0's filing rule (an `Ops` issue gets a tier or `ops-security` with an `ops-sev:*`; a product security issue `security` with a `sev:*`); §2 rule d (`ops-security` with `ops-sev:critical`); rule i (the override, the split read from `[capacity]`, the two queues, `exit-path` first, the fallback; the old below-budget order removed); §5 Discoveries and §9 step 2 (clause 6's terms; the Planner sets `exit-path` and tiers on every run; the overlap pull of §9 step 3 removed); §6 (the audit reads `exit-path` labels, tiers and the open `security` list's subjects); §7 (the retro reports the shares, the exit-path order and this ADR's success check); Status notes on ADRs 0009, 0011, 0012, 0018 and 0019. Creates the labels `ops-tier:1`, `ops-tier:2`, `ops-tier:3`, `ops-security`, `ops-sev:critical`, `ops-sev:high`, `ops-sev:medium`, `ops-sev:low` and `exit-path`. Strict lane (security severity and rule d's order, ADR 0012 §1). The rule i text says it takes effect with task 4 | #800 |
| 3 | The one-time pass: regrade every open `security` issue by clause 7 (relabel, keep or split, a tagged comment on each saying which and why); move the process issues in the current milestone that clause 6 doesn't hold to `Ops` (the table's rows and any others found); give every open `Ops` issue a tier; label the current milestone's exit path. GitHub changes and one records PR; its journal lists every change | #308, task 2 |
| 4 | `cargo xtask next-session`: the `[capacity]` table in `ops/areas.toml` (`product = 3`, `ops = 1`, `window = 12`), the window of clause 2, the override, the split and the two queues of step 10, rule d's `ops-sev:critical` term, the `Rule:` line naming the queue and why (and when the other was empty), the work mix counting product-area sessions only (ADR 0011 §3's rule after #308); specs/tooling/next-session.md; the fixtures of Verification | #308, task 2 |
| 5 | `cargo xtask issue-lint`: the label checks of Enforcement 2 and the `[capacity]` table's shape; specs/tooling/issue-lint.md; a fixture and a near miss per check | #308, task 2 |

Each task issue carries `Designed in: #800` and `Depends on:` lines (ops/TICK.md §8 step 5).
Tasks 2 to 5 are filed in the current milestone, a one-time exception to clause 6 like #308's:
until task 4 lands, step 10 never picks `Ops`, so filed there they would never run. Once task 4
lands they are process issues in the current milestone, so step 10 picks them first (clause 5).
Until then step 10 orders by number, and the owner can bring them forward with an untagged
comment on each (rule a).

## What reviewers check against
P16, added to `docs/PRINCIPLES.md` by this ADR, quoted in full:

> ## P16. Worker capacity is split by configured shares; the exit path and shipping work go first; ops security is its own track
> - **Invariant:** step 10 picks from `Ops` exactly when the Ops records among the newest
>   `window` work records are fewer than `ops / (product + ops)` of them (the `[capacity]` table
>   of `ops/areas.toml`, the only place these numbers live), else from the product queue, and
>   from the other queue when the chosen one is empty. A work record is a `worker` or `qc`
>   record naming an issue or PR (owner sessions included), classed by its issue's `area:` kind.
>   A ready process-area issue in the current milestone is picked before the split and counts
>   as Ops. The product queue takes `exit-path` issues first; only the Planner sets `exit-path`,
>   on the current milestone's issues, by PLAN.md §8's row and `gates.toml`. The Ops queue takes
>   `ops-sev:high`, then `ops-tier:1`, then `ops-tier:2`; `ops-tier:3`, `ops-sev:medium`,
>   `ops-sev:low` and untiered issues are never step 10's. A numbered milestone holds a
>   process-area issue only by its gate or last step (term 1), an owner pick (term 4) or an
>   audit's or retro's ask (term 6). `security` and `sev:*` are for threats to a shipped
>   artifact or its user's data; a threat to the loop's integrity alone carries `ops-security`
>   and one `ops-sev:*`, never both kinds, and only `ops-sev:critical` is rule d's.
> - **Decided in:** ADR 0027 (amending ADRs 0009, 0011 §3, 0012 §2, 0018 clause 4 and 0019).
> - **Enforced by:** `cargo xtask next-session` (the split, the queues, rule d; ADR 0027 task 4)
>   and `cargo xtask issue-lint` (the label shapes, task 5); the tier, the `ops-sev:*` level and
>   the exit path are reviewer vigilance and the audit's (§6).
> - **Reviewers check:** a scheduler change keeps the split's numbers in `[capacity]` and
>   nowhere else, and every work record kind in the window; a filing or moving passage gives an
>   `Ops` issue a tier or `ops-security` and never files a loop threat as `security`; no text
>   adds a way for a process issue into a numbered milestone beyond terms 1, 4 and 6 without an
>   ADR; no tier or severity text relaxes an existing check (it only orders new work); a session
>   other than the Planner never sets `exit-path`.
> - **Paths:** `ops/TICK.md`, `AUTOMATION.md`, `ops/areas.toml`, `xtask/src/next_session.rs`,
>   `xtask/src/next_session/`, `xtask/src/issue_lint.rs`, `specs/tooling/next-session.md`,
>   `specs/tooling/issue-lint.md`, `docs/adr/0009-security-severity-and-release-gates.md`.

## Requirements on future callers
- A new session type or pick that works on an issue writes a `Session:` line that names it
  (`#N` last, or the owner comment's URL), so the window can class it; one that can't is left
  out of the window, and its PR says so.
- Code that reads ops severity reads only `ops-sev:*` labels; no judge or gate code counts them.
  Changing the M4 or M10 gates to count ops issues needs an ADR and an `ops/proposals/` file.
- A new label that parks or orders `Ops` work is a fourth tier in an ADR amending this one, not
  a skip label.
- The ratio is changed only in `[capacity]`, by a PR that cites the retro numbers that justify
  it; it stays on the strict list (`ops/areas.toml`, ADR 0012 §1).
- When a milestone becomes current, the Planner labels its exit path in that run, before step
  10 takes its first issue.

## Consequences
- **Easier:** about 3 of every 4 worker sessions on issues go to product work whenever product
  work is ready, and inside it to the work that closes the milestone. `Ops` gets a steady share
  for scheduler and throughput fixes instead of none, so pulls into M1 are no longer needed.
  Loop findings stop jumping M1 unless they are an active bypass, and the release gate counts
  only product security.
- **Harder:** new guardrails (tier 3, `ops-sev:medium` and `ops-sev:low`) wait until the owner,
  an audit or a retro asks for one; the audit's list of them keeps them visible. Review
  follow-ups on product code wait behind the exit path, so M1's backlog holds them until the
  path is done, and its close still needs them done or moved (ADR 0019 clause 1).
- **Not covered:** the 54% of sessions spent on owner instructions, which stay the owner's
  choice (they now count toward the share, not against the queue); days with no sessions at all
  (12-01 to 12-03 had none: the loop wasn't running, which no pick rule fixes); and whether a
  product issue is worth doing at all, which stays the Planner's and the owner's.
