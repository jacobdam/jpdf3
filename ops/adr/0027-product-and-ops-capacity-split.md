# 0027. Step 10 splits worker capacity 3 product : 1 Ops, takes the exit path first, and ops security has its own track

Status: proposed (design issue #800; decided in the owner's interactive session of 2026-12-05,
as ADR 0009 was in the session of 2026-11-22. The loop was halted for that session, whose
purpose was to fix it. The owner asked for this design there (#800's five asks) and chose three
of its points after seeing the measured numbers: the exit path first in the product share,
owner sessions on process issues counted toward the Ops share, the ratio 3:1).
Amends ADR 0009 (clause 7 below: the `sev:high` row for a CONSTITUTION 1 bypass and the guard
example of the `sev:medium` row leave it), ADR 0011 §3 (the work-mix budget and step 10's
below-budget order), ADR 0012 §2 and ADR 0019 clauses 1 and 4 (the milestone terms and the
pulls), and ADR 0018 clauses 3 and 4 (where `stall` issues are filed). Clause 7 reverses part of
an owner decision (ADR 0009's CONSTITUTION 1 row, #402 part 2) at the owner's request (#800 ask
3, confirmed in the session). With the loop halted no design window runs: this PR merges on the
owner's go in that session, after its review, and its tasks are worked in the same session
before the loop resumes (Tasks, Bootstrap).
Amended 2026-12-06 (#944, #946): neither of clause 7's lists names CONSTITUTION 9, which now has
a product part (`safe-to-deploy`, required by CI's `cargo vet`) and a tooling part (`safe-to-run`,
owner-recorded trust). Which track a rule 9 bypass takes is #955.
Amended 2026-12-06 (the owner's ruling on #955, option 1): clause 7 splits CONSTITUTION 9 the
way #946 split rules 8 and 11. A check of rule 9's product part (`safe-to-deploy` for what
ships: CI's `cargo vet`, `check_vet_policy`) is on the product `security` list; a check of its
tooling part (`safe-to-run`, the owner-only trust entries, no own audits or exemptions for
tooling) is on the `ops-security` list, since it decides what code the agent runs on the Mac
mini and in CI. An issue whose fix touches both is split, as clause 7 says.

## The problem class
M1 is not closing fast enough, and the sessions show why. #800 counts it from the issue side;
this ADR re-measured it from the journal records on origin/main at f81f164 (2026-12-05 03:57Z):
every `- Session:` line under `ops/journal/2026-11-29`, `-11-30`, `-12-04` and `-12-05` (no
session ran on 12-01 to 12-03), 119 sessions in all. Which product picks are on M1's exit path
is a judgement by clause 3's definition (PLAN.md §8's M1 row and `gates.toml` `[M1]`):

| Where the sessions went | Sessions |
|---|---|
| Owner instructions (rule a: `worker owner-comment`, `owner-routed`, `owner-issue`, `owner-done`) | 64 |
| … of which on #510's parked owner item (`…/issues/510#issuecomment-7249177002`), 25 of them with `- Result: no change` | 31 |
| `worker ready` (step 10) | 24 |
| … on process issues: #424, #425, #426, #480, #526, #531, #547 | 7 |
| … on product issues on M1's exit path: #26, #64, #446, #555, #558, #569, #570 | 7 |
| … on product issues off it (follow-ups, test strength, tools, memory): #61, #229, #513, #543, #545, #552, #556, #557, #559 | 9 |
| … the M1 gate's own measurement: #566 | 1 |
| Rule d (`worker crash-security`): #217, #554, #629, each graded `sev:high` | 3 |
| Planner, retro, audit, Design: technical, own PR (with `scheduler-bug`), design window, main red, flaky | 28 |
| **Sessions whose merge touched a product path** (`crates/`, `bindings/`, `apps/`, `fuzz/`, `tools/jpdf-cli/`, `tools/fsio/`) | **29** |

Merges on main touching a product path, on the whole active days: 2 (11-29), 7 (11-30) and 4
(12-04), 13 in 3 days, **4.33 a day** (the baseline below; 12-05 was still running at f81f164).

#800's "about half of the 24 `worker ready` sessions" is 7 of 24 by this count (10 of 27 with
the three rule d picks, which #800 names in the same list). The repeat picks on #510 were the
largest loss; #667 (closed 2026-11-29) and ADR 0020's owner feed fixed them, and #668, which
finishes that work, is open. Since #706 a session that changes nothing writes no record, so the
records can no longer count such sessions; the driver's pick log (ADR 0018) can. What remains
is four leaks, each small alone:
1. **Step 10 has no share for process work and no order inside product work.** It picks the
   lowest-numbered ready issue in the current milestone. Process issues that sit in M1 (by ADR
   0019's terms, or by a filing mistake) compete with product work there, and `Ops` gets nothing
   except through pulls into M1 (ADR 0019 clause 4: the Planner of 2026-12-05 pulled #745, a
   judge lint-policy gap, on audit 0008's ask). Inside product work, older follow-ups outrank the
   exit path by number: 9 of the 16 product picks above were off it while #572 to #583 (the
   filters, xref streams, object streams, repair, the security handler, the wide-shard exit
   run) waited.
2. **The work-mix budget can't act, and when it can it misfires.** ADR 0011 §3's "below 70%,
   the lowest-numbered product issue first" needs `area:` labels, and #308, which adds them, has
   never had `ready` (in M1 from 2026-11-24, in `Ops` since 2026-11-29, where step 10 never
   picks). Its window is the newest 20 session records, Planner, retro and audit records
   included as "other" (specs/tooling/next-session.md, *Work mix*), so even a window of only
   product and Ops work at the 3:1 target reads below 70% (2 retro, 2 Planner, 12 product and 4
   Ops records: 12 of 20, 60%; ops/QUEUE.md reads 55% today). Below 70%, ops/TICK.md §9 step 4a
   lets the Planner label process issues `deferred` until `work mix ≥ 70%`, which then never
   comes, so it would empty any share given to process work.
3. **One `security` label covers two threats.** ADR 0009's table grades a hostile input against
   the product, and its policy-check rows also grade bypasses of the loop: a CONSTITUTION 1
   bypass is `sev:high`, so rule d puts it ahead of all milestone work (#217, a filter and the
   guard reading a leading U+001C differently, was one of the week's 3 rule d picks), and the
   loop's `sev:medium` issues wait in M10 and hold the release gate (#182, #252, #263, #400,
   #630, #631, #633, #634, #778, #780, …). The other two picks, #554 and #629, are gaps in the
   judge's `unsafe` scans; clause 7 keeps such checks of what ships in product `security`.
4. **Inside `Ops`, nothing orders shipping work before new guardrails.** When a pull brings an
   `Ops` issue in, a judge-scan variant (#745, #793's group) and a scheduler fix (#308, #668)
   look alike.

The class: **the scheduler gives sessions to whatever is ready and lowest-numbered, so the share
each kind of work gets is set by where issues happen to be filed, not by a decision.**

## Why point fixes don't converge
- ADR 0011 §3 (the work-mix budget) orders product first below 70%, but depends on a labelling
  task (#308) that is itself process work in `Ops`, which step 10 never picks, and its window
  counts records that are neither kind of work. The fix waits for the thing it fixes.
- ADR 0012 §2 and ADR 0019 moved process issues out of numbered milestones, then added ways
  back in (terms 2 and 6, four pulls) so that `Ops` work would get done at all. Each way back in
  is a door through which process work lands in M1 again (#745), because `Ops` itself has no
  share.
- ADR 0009 took security medium and low out of the queue but kept one table for product and
  loop threats, so a loop finding graded high jumps all of M1, and a loop medium holds the
  release.
- Moving issues by hand (the owner on 2026-11-28; the one-time pass #800 asks for) fixes the
  backlog of today, not the next filing.

The missing decision: **how many worker sessions product and process work each get, and in what
order inside each, as configured numbers and labels the scheduler reads**, with the milestone
deciding only what the milestone must contain.

## The invariant
1. **The split.** Over the newest `window` *work records* (clause 2), step 10 picks from `Ops`
   when `o × (product + ops) < n × ops` (n = the work records in the window, at most `window`;
   o = the Ops records among them; `ops`, `product` and `window` are the three values of the
   `[capacity]` table in `ops/areas.toml`, today 1, 3 and 12, so `Ops` is due while 2 or fewer
   of the last 12 are Ops, and not at 3), and from the product queue otherwise. When the queue
   it chose has no candidate, it picks from the other one; when neither has, step 11 runs. The
   split orders, it never blocks (ADR 0011 §3). It replaces step 10's below-budget
   product-first order.
2. **The window counts every worker session on an issue, owner sessions included.** A work
   record is a journal record (`records.txt`, as the scheduler reads it today) whose `Session:`
   line has `worker` or `qc` as its first word and names one issue or PR: `#N` as its last word,
   or an issue or PR comment URL of this repository, whose path gives N. Left out:
   `worker design-window #N` (a merge step), records naming nothing (`main-red`,
   `leftover-worktree`), and every other kind (Design, Planner, audit, retro, owner-feed
   routing, and the owner's interactive sessions, which write `- Session: none (…)`: the
   owner's own time, not the loop's capacity). N is a PR when the scheduler's PR list (any
   state) has it; the record then counts as the issue the PR's first `Closes #N` links. The
   record is *Ops* when that issue has a process `area:` label (`ops/areas.toml`, kind
   `process`), *product* when it has a product one, read from the issue's labels whether it is
   open or closed (most records name issues that closed when their PR merged; task 4 adds labels
   to the scheduler's all-issues input). An issue with no `area:` label, or a PR that links
   none, leaves the record out. So an owner instruction on a process issue, a rule d pick of an
   ops issue, or an own-PR session on a process PR fills the Ops share, and step 10 adds no
   `Ops` pick on top of it (owner choice in the session, #800).
3. **The product queue takes the exit path first.** It holds the ready product-area issues of
   the current milestone (step 10's filters otherwise unchanged): those labeled `exit-path`
   first, lowest number first, then the rest, lowest number first. A product-area issue is on
   the exit path of milestone `Mn` when closing it delivers part of PLAN.md §8's `Mn` row (its
   scope or exit columns) or moves a criterion of `ops/judge/gates.toml` `[Mn]`, or when such an
   issue names it on its `Depends on:` line, directly or through other such issues. A
   process-area issue that a gate needs (#782, the decrypt-probe proposal) is held by term 1 and
   picked by clause 5 instead (when it carries no skip label), and never carries `exit-path`. Only the Planner sets or removes `exit-path`, on every run (as
   it alone gates `ready`, P6), and only on issues in the current milestone.
4. **The Ops queue takes shipping work first; new guardrails are parked.** Every open issue in
   milestone `Ops` (exact title) carries exactly one of `ops-tier:1`, `ops-tier:2`,
   `ops-tier:3` and `ops-security`, and an `ops-security` issue exactly one `ops-sev:*`. The
   queue holds the ready ones, step 10's filters otherwise unchanged, in this order:
   `ops-security` with `ops-sev:high`; then `ops-tier:1`; then `ops-tier:2`; lowest number first
   within each. `ops-tier:3`, `ops-sev:medium`, `ops-sev:low`, or a label set that breaks the
   rule above (no tier, two of them, a tier with `ops-security`), is never step 10's; issue-lint
   reports the broken sets. The Planner gates `ready` for the Ops queue's issues on every run,
   by the same tests as for the current milestone's (§9 step 2: a clear scope, dependencies
   closed, sized), so the queue has candidates; ADR 0015's reruns stay for new issues in the
   current milestone only. The tiers:
   - **`ops-tier:1`, ship faster:** the change makes more sessions end in merged milestone work,
     or makes them shorter: scheduler and pick quality (a wrong pick, a repeat or no-change
     session, an idle hour with work waiting), issue sizing, the measurement of throughput, and
     the accuracy of a gate's measurement. `stall` issues (ADR 0018 clause 4) are tier 1.
   - **`ops-tier:2`, cleanup:** text, wording, stale fixtures and duplication with no effect on
     what is picked or how fast it merges.
   - **`ops-tier:3`, guardrail hardening:** a new or stricter check in the judge, the guard, the
     driver, the owner feed, the review rules or a protected file's tests, or a closed gap in
     one, that clause 7 grades as neither product `security` nor `ops-sev:critical` or
     `ops-sev:high`.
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
   an issue is in `Ops` with `ops-tier:1`. Term 5 (`stall`) is gone: a retro files a stall issue
   in `Ops` with `ops-tier:1` (amends ADR 0018 clause 3's "the current milestone" and clause 4).
   The Planner gates it on its next run: ADR 0015's same-day rerun counts only new issues in the
   current milestone, so a stall filed after the day's runs waits for the next UTC day. ADR 0019 clause 4's first pull reduces to term 1,
   and its second, the overlap pull when a milestone is planned, is gone. Every other
   process-area issue is in `Ops`. ADR 0009's placement still wins over a pull (ADR 0019).
7. **Ops security is its own track.** Which track an issue is on follows what the failing check
   protects:
   - **Product `security`** (ADR 0009's table and gates, unchanged for these): a hostile input
     harms the shipped product or its user's data, or a check that enforces a CONSTITUTION rule
     about what ships (3, 4, 5, 6, 7, 8, 10, 11, 16, 18) lets a violation of that rule through,
     wherever the check runs, the judge included (ADR 0009's policy-check rows, kept for such
     checks: #554 and #629, the judge's `unsafe` scans in `ops/judge/policy.py`; a
     license-check bypass; a lint-policy gap such as #745's once reproduced).
   - **`ops-security`**: a check that decides who instructs the agent, what it may do or send,
     or whether the grade is honest (CONSTITUTION 1, 2, 12, 13, 14, 15, 19: the tag, the owner
     feed, the guard's command rules, the protected-path and signature checks, the judge's own
     integrity, such as how its verdict is assembled and what PR code can write into it, the
     journey check, CI's isolation of PR code) can be got past. An issue whose fix touches both
     kinds of check is split into one of each.

   An `ops-security` issue carries exactly one `ops-sev:*` label, never `security` or `sev:*`:

   | Label | Meaning | Where and when |
   |---|---|---|
   | `ops-sev:critical` | An active bypass that works on main today: a reproduction shows it, triggered by input that someone other than the owner controls (another login's issue, comment, review or PR, PDF content, a dependency or its build output, a web page) or by a session doing its ordinary work. | rule d, at once, in any milestone (it lives in `Ops`) |
   | `ops-sev:high` | The gap is on main and reachable, but its trigger is text or code only the agent produces and no ordinary session does (#217: a leading U+001C before the tag), or one link of the chain is argued, not reproduced. | first in the Ops queue (clause 4) |
   | `ops-sev:medium` | Needs an unusual setup (a local attacker, a non-default configuration, a race, a dependency compromised after admission), or a check's gap with no input shown to reach it. | parked with tier 3 |
   | `ops-sev:low` | Defence in depth: the strength of the judge's, guard's or driver's tests, hardening with no reachable failure. | parked with tier 3 |

   When unsure between two levels, pick the higher one and say why on the issue (ADR 0009's
   rule). Rule d also takes, until it is graded, an `ops-security` issue with no or several
   `ops-sev:*` labels and an issue with an `ops-sev:*` label but no `ops-security`, as it takes
   an unlabeled `security` issue today. Parked ops issues sit in `Ops`, never in M10, and no
   gate counts them: the judge's `sev_counts.py` counts labels starting `sev:` only.

   **What this reverses.** ADR 0009's `sev:high` row "a proven bypass of a CONSTITUTION policy
   check that lets agent text pass as the owner's" (the owner's decision on #402 part 2) leaves
   ADR 0009: such a bypass is `ops-sev:critical` when input from someone other than the owner, or
   an ordinary session, triggers it today, and `ops-sev:high` otherwise. So an agent-only
   CONSTITUTION 1 bypass is no longer rule d's and no longer counts at M4's "no open
   `sev:critical`/`sev:high`". The guard example of ADR 0009's `sev:medium` row moves the same
   way; its license-check example stays (a check of what ships).
8. **The work-mix budget is read over the same window.** ADR 0011 §3's budget becomes: of the
   newest 20 work records (clause 2's records, so Planner, retro and audit records are no longer
   in it), at least 70% are *milestone work*: on a product-area issue in the current milestone.
   Below the budget means `c × 100 < 70 × 20` (13 or fewer of 20; 14 meets it); fewer than 20
   work records is *not measured*. It still makes the Planner due once a day (step 8), and
   orders nothing in step 10 (the split does). §9 step 4a's deferral of process issues for the
   budget (`Undefer when: work mix ≥ 70%`) is gone: the split bounds process work, and
   deferring it would empty the Ops queue. Owner sessions on process issues count against the
   budget, so a week of owner-driven process work can make the Planner due without a scheduler
   fault; the Planner's record says so.

## Enforcement
1. **Types:** none: labels and milestones are GitHub data that sessions write.
2. **A lint or gate:** `cargo xtask next-session` applies clauses 1 to 5, 8 and rule d's ops
   terms mechanically (task 4), from labels, milestones and records, with one new input: the
   labels of closed issues (clause 2). It writes the numbers each step 10 pick used into the pick
   log (`ops/state/picks.tsv`, ADR 0018): n, o, the queue chosen, each queue's candidate count
   and the count of `exit-path` candidates (after step 10's filters, so a ready issue with an open
  dependency is not one); a clause 5 pick logs the queue `override`. `cargo xtask issue-lint` (task 5) reports an open
   `Ops` issue whose labels break clause 4's set rule; an issue carrying both `security` and
   `ops-security`, or both an `ops-sev:*` and a `sev:*` label; `exit-path` outside the current
   milestone or on a process-area issue; and a `[capacity]` table that is missing, has a value of
   0, or a `window` that is not a multiple of `product + ops`. No protected change is needed:
   `ops/judge/sev_counts.py` counts only labels starting `sev:`, and no judge file reads `ops-*`
   labels.
3. **A measurement:** the weekly retro checks the pick log against clauses 1 and 3 and reports
   the shares (Verification; task 2's §7 text).
4. **Reviewer vigilance:** P16 for the parts that are judgement: which tier, which track and
   level, whether an issue is on the exit path, and whether a process issue in a numbered
   milestone is held by a term. The Planner applies clause 6 on every run (§9 step 2), and the
   audit checks the Planner's labels (§6).

## Verification
- **Fixtures (task 4):** for the split, a window of 12 with o = 2 picks `Ops` and o = 3 doesn't
  (the near miss); n = 3, o = 0 picks `Ops`; n = 0 picks product; an empty Ops queue falls back
  to product and an empty product queue to `Ops`. For the window: an owner-routed record on a
  process issue counts as Ops and one on a product issue as product; `worker owner-routed #N`
  where N is a PR counts as its linked issue; a PR with two `Closes` lines counts as the first;
  an own-PR record counts as its linked issue; a record naming a **closed** issue counts by that
  issue's label; `worker design-window #N` and an interactive `none (…)` record are left out; a
  record naming an unlabeled issue is left out. For the queues: `exit-path` before a
  lower-numbered product issue without it; `ops-sev:high` before a lower-numbered `ops-tier:1`;
  `ops-tier:3`, `ops-sev:medium`, `ops-tier:1` with `ops-security` and an untiered `Ops` issue
  never picked; a process issue in the current milestone picked before the split. Rule d:
  `ops-security` with `ops-sev:critical` picked, with `ops-sev:high` not; `ops-security` with no
  `ops-sev:*` picked; `ops-sev:critical` without `ops-security` picked. The work mix: 14 of 20
  meets it, 13 doesn't; 19 work records is not measured.
- **What still passes broken:** an empty Ops queue because the Planner never gated it passes the
  fallback fixture, and step 10 then gives product every pick; success check 2 below catches it.
  A scheduler that reads only open issues' labels leaves most records out and passes every
  fixture but the closed-issue one, which is why it is listed.
- **The first Planner run after task 3** names in its journal every label and move it makes,
  including the first `exit-path` labels of the current milestone (task 3 doesn't set them:
  only the Planner does).
- **Success check** (the first weekly retro whose period ends 7 or more UTC days after task 4's
  merge day, ADR 0018 clause 6):
  1. Every step 10 pick in the period's pick log that is not an `override` follows clause 1 on
     its logged n and o, falls back only when the logged candidate count of the chosen queue was
     0, and, when it took a product issue without `exit-path`, logged 0 `exit-path` candidates;
     every `override` pick took a process-area issue in the current milestone: 0 mismatches.
  2. After each Planner run in the period, no open `Ops` issue with `ops-tier:1`, `ops-tier:2`
     or `ops-sev:high`, no skip label and its dependencies closed is left without `ready`
     unless that run's record says why: 0 unexplained.
  3. No rule d pick in the period was an ops issue other than `ops-sev:critical` or ungraded: 0.
  4. No open process-area issue in the current milestone is held by no clause 6 term: 0.
  5. **Reported, not gates:** the product share of the period's work records (owner sessions
     included, so it can fall below 75% with a correct scheduler); product merges per active
     day (a day with at least one session; baseline 4.33, from 2026-11-29, 11-30 and 12-04);
     exit-path issues closed in the period.

  If 1 to 4 fail, the retro files one `stall` issue per failed check for the Planner (a retro
  moves nothing, ADR 0018 clause 3). If 1 to 4 hold but product merges per active day haven't
  risen above the baseline at the second weekly retro, the split is not the lever: the retro
  files a `stall` issue saying so, with both periods' numbers, for the Planner to file a `design`
  issue that reopens this ADR (ADR 0012 §3). That is the check of #800's own premise.
- **What broken implementation still passes the success check:** a Planner that labels every
  product issue `exit-path` passes check 1 (the order is then by number again); the audit reads
  each `exit-path` label against PLAN.md §8 and `gates.toml` (task 2, §6). A session that tiers
  everything `ops-tier:1` passes every check; the audit lists the tiers it would change. A
  session that files a loop threat as `security`, or a product-rule check's gap as
  `ops-security`, passes checks 1 to 4; the audit re-reads the open security issues' subjects
  (task 2, §6). These are the judgement parts of P16.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #800 | closed by this ADR's PR | the design issue |
| #308 | kept; task 1; in M1 by the bootstrap (Tasks) | #800 ask 5: the split, the work mix and issue-lint all read `area:` labels |
| #745 | kept; task 3 grades it by clause 7 | its body reproduces a lint-policy gap (an `allow(clippy::restriction)` silences denied lints), a check of CONSTITUTION 5: product `security`, `sev:medium` by ADR 0009's policy-check row, M10 (term 3, which outranks audit 0008's pull). If task 3 finds the reproduction doesn't hold, it is `ops-tier:3` in `Ops`: #800 ask 4 names it, and the owner's decision in the session outranks audit 0008's ask |
| #793 and its tasks; #747, #645 | kept; graded by clause 7 when filed or by task 3 | judge and guard scan variants: product `security` when a reproduced gap in a check of what ships, else `ops-tier:3` (#800 ask 2's examples) |
| #783, #195, #648, #775, #719, #693, #397 | kept, `ops-tier:3` (task 3) | #800 ask 2's tier 3 examples; task 3 confirms each against clauses 4 and 7 |
| #668, #539, #753, #754, #689, #663, #482 | kept, `ops-tier:1` (task 3) | #800 ask 2's tier 1 examples (#668 finishes the repeat-pick fix); task 3 confirms each |
| #700, #701, #702, #703, #705 | kept; moved to `Ops`, `ops-tier:1` (task 3) | `stall` issues, clause 6 |
| #182, #193, #223, #252, #262, #263, #320, #400, #630, #631, #633, #634, #635, #777, #778, #779, #780, and the subject-checked rest of the open `security` list | regraded by task 3 | each is relabeled `ops-security` with an `ops-sev:*`, kept `security`, or split, by clause 7; #262, #635 and #777 mix the two and are likely splits |
| #217 | closed already | a CONSTITUTION 1 bypass graded `sev:high`: under clause 7, `ops-sev:high`, not rule d's |
| #554, #629 | closed already | gaps in the judge's `unsafe` scans (CONSTITUTION 3, 8): product `security` under clause 7 too |
| #510, #667, #706 | closed already; evidence | the repeat picks and the record rule that hides no-change sessions; no change by this ADR |
| #566, #759, #782 | kept | the M1 gate's measurement (term 1); #759 is the owner's part (`owner-todo`, so no pick takes it); #782 is the proposal's follow-up, clause 5's example |
| #572 to #581, #583 | kept | M1's exit path: the Planner labels them `exit-path` (clause 3). #582 is a merged PR, not an issue |
| #26, #61, #64, #229, #424, #425, #426, #446, #480, #513, #526, #531, #543, #545, #547, #552, #555 to #559, #569, #570 | evidence only | the week's `worker ready` picks counted in the table; this ADR changes none of them |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | #308 (kept): the `area:` and `origin:` labels on every open issue, the filing rule, per-area metrics | #246 (its own) |
| 2 | ops/TICK.md and AUTOMATION.md for clauses 1 to 8: §0's filing rule (an `Ops` issue gets one tier or `ops-security` with one `ops-sev:*`; clause 7's track test); §2 rule d (the ops terms of clause 7); rule i (the override, the split read from `[capacity]`, the two queues, `exit-path` first, the fallback; the old below-budget order removed); §5 Discoveries and §9 step 2 (clause 6's terms; the Planner sets `exit-path` and gates `ready` for the Ops queue on every run; the overlap pull of §9 step 3 removed; step 4a's process deferral removed); §7 (the retro files stall issues in `Ops` with `ops-tier:1`, lists each open `ops-sev:high` issue with its age, and runs this ADR's success check); §6 (the audit reads `exit-path` labels, tiers and the open security issues' tracks); Status notes on ADRs 0009, 0011, 0012, 0018 and 0019. Creates the labels `ops-tier:1`, `ops-tier:2`, `ops-tier:3`, `ops-security`, `ops-sev:critical`, `ops-sev:high`, `ops-sev:medium`, `ops-sev:low` and `exit-path`. Strict lane (security severity and rule d's order, ADR 0012 §1). The rule i text says it takes effect with task 4 | #800 |
| 3 | The one-time pass: regrade every open `security` issue, #745 and #747 by clause 7 (relabel, keep or split, a tagged comment on each saying which and why); move the process issues in the current milestone that clause 6 doesn't hold to `Ops` (the table's rows and any others found), except this ADR's own tasks (Bootstrap); give every open `Ops` issue its clause 4 label; lift every `deferred` whose condition is `work mix ≥ 70%` on a process issue (clause 8). No `exit-path` labels (the Planner's, clause 3). GitHub changes and one records PR; its journal lists every change | #308, task 2 |
| 4 | `cargo xtask next-session`: the `[capacity]` table in `ops/areas.toml` (`product = 3`, `ops = 1`, `window = 12`), closed issues' labels as an input, the window of clause 2, the override, the split and the two queues of step 10, rule d's ops terms, the work mix of clause 8, the `Rule:` line naming the queue and why, and the pick log's new fields (Enforcement 2); specs/tooling/next-session.md; the fixtures of Verification | #308, task 2, task 3 |
| 5 | `cargo xtask issue-lint`: the label checks of Enforcement 2 and the `[capacity]` table's shape; specs/tooling/issue-lint.md; a fixture and a near miss per check | #308, task 2 |

Each task issue carries `Designed in: #800` and `Depends on:` lines (ops/TICK.md §8 step 5).
**Bootstrap.** #308 and tasks 2 to 5 change the scheduler, so until task 4 lands nothing in
today's rules gets them done: in `Ops` step 10 never picks them, and in M1 today's rule i, once
#308's labels exist, puts every ready product issue ahead of them. The owner halted the loop for
the interactive session of 2026-12-05 to fix this, so they are worked in that session, in the
order of the table (#308, 2, 3, 4, 5), each as its own PR with its own review, and the loop
resumes after task 4 merges. The tasks are filed in the current milestone; while the loop is
halted no Planner runs, and task 3's pass leaves this ADR's own tasks where they are (they are
not among the process issues it moves), so they need no milestone term while the session
lasts. Clause 7's filing rule and clause 6's terms take effect with task 2's merge (it creates
the labels); step 10's parts with task 4's; both land before the loop resumes, so no session
runs under half of them. If the session ends before task 4 merges, the loop stays halted until
another owner session finishes them. If the owner restarts it anyway, sessions run under half
of this ADR until task 4 merges (`Ops` gets no step 10 picks, and stall and wrong-pick issues
already filed there wait), and the tasks still open get done only if the owner posts one
untagged comment on each, naming M1 and asking for it to be worked: an owner pick (ADR 0019
clause 3, so the Planner keeps it in M1) and an owner instruction (rule a, so it runs ahead of
step 10). A tagged task body is data and is neither.

## What reviewers check against
P16, added to `docs/PRINCIPLES.md` by this ADR, quoted in full:

> ## P16. Worker capacity is split by configured shares; the exit path and shipping work go first; ops security is its own track
> - **Invariant:** step 10 picks from `Ops` exactly when `o × (product + ops) < n × ops` over
>   the newest `window` work records (n of them, o Ops; the numbers are the `[capacity]` table
>   of `ops/areas.toml`, the only place they live), else from the product queue, and from the
>   other queue when the chosen one is empty. A work record is a `worker` or `qc` record naming
>   an issue or PR (owner sessions included; `design-window` and interactive `none (…)` records
>   left out), classed by its issue's `area:` kind, open or closed, a PR by its first `Closes`.
>   A ready process-area issue in the current milestone is picked before the split and counts
>   as Ops. The product queue takes `exit-path` issues first; only the Planner sets `exit-path`,
>   on the current milestone's product-area issues, by PLAN.md §8's row and `gates.toml`. Every
>   open `Ops` issue has exactly one of `ops-tier:1`, `ops-tier:2`, `ops-tier:3`,
>   `ops-security` (with one `ops-sev:*`); the Ops queue takes `ops-sev:high`, then
>   `ops-tier:1`, then `ops-tier:2`, and the Planner gates `ready` for them. A numbered
>   milestone holds a process-area issue only by its gate or last step (term 1), an owner pick
>   (term 4) or an audit's or retro's ask (term 6). `security` and `sev:*` cover hostile input
>   against what ships and any check of a CONSTITUTION rule about what ships, wherever it runs
>   (the judge's `unsafe` and lint scans included); a bypass of a check of who instructs the
>   agent, what it may do or send, or whether the grade is honest (the tag, the owner feed, the
>   guard, protected paths, the judge's own integrity) carries `ops-security` and one
>   `ops-sev:*`, never both kinds; rule d takes
>   `ops-sev:critical` and ungraded ops issues only. The work mix is read over the newest 20
>   work records and orders nothing in step 10.
> - **Decided in:** ADR 0027 (amending ADRs 0009, 0011 §3, 0012 §2, 0018 clauses 3 and 4, and
>   0019).
> - **Enforced by:** `cargo xtask next-session` (the split, the queues, rule d, the work mix,
>   the pick log's numbers; ADR 0027 task 4) and `cargo xtask issue-lint` (the label sets, task
>   5); the weekly retro's check of the pick log; the tier, the track and level, and the exit
>   path are reviewer vigilance and the audit's (§6).
> - **Reviewers check:** a scheduler change keeps the split's numbers in `[capacity]` and
>   nowhere else, and classes every work record kind as clause 2 says; a filing or moving
>   passage gives an `Ops` issue one clause 4 label and puts a threat on the track of the check
>   it bypasses; no text adds a way for a process issue into a numbered milestone beyond terms
>   1, 4 and 6 without an ADR; no tier or severity text relaxes an existing check (it only
>   orders new work); a session other than the Planner never sets `exit-path`; no text defers
>   process issues for the work mix.
> - **Paths:** `ops/TICK.md`, `AUTOMATION.md`, `ops/areas.toml`, `xtask/src/next_session.rs`,
>   `xtask/src/next_session/`, `xtask/src/issue_lint.rs`, `specs/tooling/next-session.md`,
>   `specs/tooling/issue-lint.md`, `docs/adr/0009-security-severity-and-release-gates.md`.

This PR also amends P9 (terms 2 and 5 and the overlap pull removed, clause 6) and P7 (stall
issues filed in `Ops` with `ops-tier:1`), each with a note naming this ADR.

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
- **Easier:** whenever both kinds of work are ready, about 3 of every 4 worker sessions on
  issues go to product work, and inside it to the work that closes the milestone. `Ops` gets a
  steady share for scheduler and throughput fixes instead of none, so pulls into M1 are no
  longer needed. Loop findings stop jumping M1 unless they are an active bypass, and the release
  gate counts only product security.
- **Harder:** new guardrails (tier 3, `ops-sev:medium` and `ops-sev:low`) wait until the owner,
  an audit or a retro asks for one; the audit's list of them keeps them visible. An agent-only
  CONSTITUTION 1 bypass (`ops-sev:high`) waits for the next Ops slot instead of jumping the
  queue, and no longer blocks M4. Its wait has no bound: it is picked once the window holds 2
  or fewer Ops records, and other Ops records (owner sessions on process issues, clause 5
  overrides, rule d picks of ops issues) can keep it at 3 or more for as long as they keep
  coming. Those sessions are themselves process work that the owner, an audit, a retro, the
  Planner (gate work, term 1) or rule d chose.
  The weekly retro lists each open `ops-sev:high` issue with its age (task 2's §7 text), and the
  owner can make one an instruction (rule a). Product follow-ups wait
  behind the exit path, so M1's backlog holds them until the path is done, and its close still
  needs them done or moved (ADR 0019 clause 1).
- **Not covered:** the 54% of sessions spent on owner instructions, which stay the owner's
  choice (they now count toward the shares, never against the queue); days with no sessions at
  all (12-01 to 12-03 had none: the loop wasn't running, which no pick rule fixes); and whether a
  product issue is worth doing at all, which stays the Planner's and the owner's.
