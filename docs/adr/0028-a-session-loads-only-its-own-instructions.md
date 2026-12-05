# 0028. A session loads the instructions for its own session type, not every session's

Status: proposed (design issue #821; written in the owner's interactive session of 2026-12-05
at the owner's request, which also asked for the issue and this PR). A design ADR merges 24
hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/TICK.md §8 step 5). Amends CLAUDE.md's read order,
AUTOMATION.md §4, the layout of ops/TICK.md and ops/LESSONS.md, ADR 0011 §3 (where a pending
lesson moves to) and the `Load:` lines of specs/tooling/next-session.md. Touches no protected
path: `ops/driver/driver.sh` keeps running `claude -p "$(cat ops/TICK.md)"`, and
`ops/judge/records_only.py` matches only `ops/journal/` and `ops/lessons/pending/`, so new
instruction files get the full CI that ops/TICK.md and ops/LESSONS.md get today.

## The problem class
Every autonomous session carries the instructions of every session type, whatever it was picked
to do. Measured on origin/main at b7b6d0c (bytes; tokens ≈ bytes ÷ 4):

| File | Bytes | ≈ Tokens | How a session gets it |
|---|---|---|---|
| ops/TICK.md | 141,805 | 35 k | the driver's prompt, in full, on every API call of the session |
| ops/LESSONS.md | 61,863 | 15 k | TICK §1 (`cat ops/LESSONS.md ops/lessons/pending/*.md`) |
| AUTOMATION.md | 46,817 | 12 k | CLAUDE.md, "Read, in order" |
| PLAN.md | 26,854 | 7 k | CLAUDE.md, "Read, in order" |
| CONSTITUTION.md, ops/judge/CONTRACT.md | 9,973 | 2.5 k | CLAUDE.md, "Read, in order" |

ops/TICK.md by section, and the session types that need each one:

| Section | Bytes | Needed by |
|---|---|---|
| preamble, §0 ground rules, §1 orient | 16,009 | every session |
| §2 pick: the scheduler's exits (0, `idle`, 2, other) | 3,680 | every session |
| §2 rules b, c, e, f (main red, own PR, ratchets, leftovers) | 2,084 | every session (the broken-scheduler fallback applies b and c by hand) |
| §2 rule a (owner items) | 3,860 | owner picks |
| §2 rules d, i (crash and security, `ready` issues) | 4,666 | worker |
| §3 do the work | 3,911 | worker |
| §4 independent review | 20,005 | every session that opens a reviewed PR |
| §5 merge and record | 12,388 | every session that does work |
| §6 audit (+ rule g) | 4,480 | audit |
| §7 retro (+ rule h) | 9,328 | retro |
| §8 design: technical | 17,426 | design-technical |
| §9 planner (+ rule j) | 34,544 | planner |
| §10 design: product (+ rule k) | 6,561 | design-product |
| §11 owner feed | 2,863 | owner feed |

So a worker session needs about 63 KB of the 142 KB (30 KB when it starts, the rest by the time
it reviews and records), a Planner about 89 KB, and an `idle` session about 22 KB.

What it costs, measured by retro 0003 (docs/retros/0003.md, from the logs' `result` lines of
2026-11-27 and 11-28): 271 `idle` sessions used 60.1 M tokens, a **median 169 k each with only
two tool calls** (107 k at least): "the fixed context is the floor". The 118 that read LESSONS
first used a median 274 k, so reading LESSONS added about 100 k. The 99 working sessions used
406 M tokens, and the TICK prompt is part of every one of their API calls. The cost is not only
tokens: a worker reads 33 KB of Planner rules it never applies, among the rules it does.

Three more facts from the tree:
- **CLAUDE.md contradicts TICK.** CLAUDE.md, which loads in every session (owner sessions
  included), says "Read, in order" CONSTITUTION, TICK, AUTOMATION, PLAN and CONTRACT. TICK's own
  preamble calls AUTOMATION, PLAN and CONTRACT "reference docs". An autonomous session that
  obeys CLAUDE.md reads TICK a second time (it is already its prompt) plus 74 KB of reference.
  Retro 0003's idle sessions made two tool calls, so at least they didn't; whether worker
  sessions do is not measured (task 0).
- **AUTOMATION §4 restates TICK §2.** Its opening block (3.7 KB) is a second copy of the pick
  order a–j, including its own wording of rule i's capacity split; two copies of one rule drift.
- **TICK is a conflict point.** 67 commits; on 2026-12-05 the open worktrees under
  `.claude/worktrees/` held three different versions of it. Every retro, every design ADR's
  process task and every promoted lesson edits the same file. ops/LESSONS.md has the same
  problem (its own lesson: "any PR that adds lessons and merges while [a retro curating it] is
  open conflicts with the whole rewrite").

## Why point fixes don't converge
Retros promote lessons into ops/TICK.md (LESSONS' header lists retros 0001, 0002 and 0003 doing
so), and design ADRs add their process rules there (ADR 0027 task 2, #812, on the day of this
draft). With one file there is nowhere else to put a rule that only Planners need, so the
file every session reads grows with every session type's rules. Trimming wording (step 5 of
the brainstorm this ADR comes from) would shrink it once and it would grow back, because nothing
says which session a rule is for. Retro 0003 also shows that reordering inside the file is not
enough: moving the scheduler ahead of LESSONS would have saved at most the LESSONS read, not
the prompt.

## The invariant
1. **Required reading is closed.** An autonomous session reads: its prompt (ops/TICK.md, the
   core), CONSTITUTION.md, the files its brief's `Load:` list names, the file each of those names
   as `Next:`, and the lesson files for its pick. Nothing else is required; everything else is
   reference.
2. **A rule lives in one file, one that its readers load.** Each rule an autonomous session must
   follow is stated in exactly one instruction file (the core, an `ops/tick/` file, or a lesson
   file), and every session type that must follow it loads that file under clause 1. Any other
   file that mentions the rule points at it and does not restate it.
3. **References name files, not section numbers.** A live reference to instruction text names
   the file (and a step inside it), e.g. `ops/tick/review.md step 6`, never `TICK §4 step 6`.
   Steps inside a file are numbered append-only (a new step between 2 and 3 is 2a, as TICK
   already does), so a reference stays valid when the file grows.

Records written before the split (journals, retros, audits, accepted ADRs) keep their `TICK §N`
references; ops/TICK.md carries a table mapping each former section to its new file, so they
still resolve.

### Clause 1: CLAUDE.md's read order (brainstorm step 1)
CLAUDE.md becomes:

```markdown
# CLAUDE.md — jpdf

Always read [CONSTITUTION.md](CONSTITUTION.md): the non-negotiable rules (protected).

**Autonomous session** (started by ops/driver/driver.sh): your prompt is
[ops/TICK.md](ops/TICK.md); don't read it again. It and the brief of `cargo xtask next-session`
say what else to read. Read nothing else up front.

**Owner interactive session:** read what the task needs. Reference, not required reading:
- [ops/TICK.md](ops/TICK.md) and `ops/tick/`: what an autonomous session does, by session type.
- [AUTOMATION.md](AUTOMATION.md): how the autonomous system works.
- [PLAN.md](PLAN.md): scope, architecture, milestones.
- [ops/judge/CONTRACT.md](ops/judge/CONTRACT.md): what the judge expects from `jpdf-cli` and
  `cargo xtask`.
- `ops/lessons/`: lessons by audience; read the files for what you touch.

## Conventions
(unchanged)
```

AUTOMATION.md §4 keeps its heading (so "AUTOMATION §4" references stay valid) and replaces the
restated pick list with a pointer: the pick order is specs/tooling/next-session.md, the rules
for doing each pick are ops/TICK.md and `ops/tick/`. §4.1 (session types, 9.5 KB) is checked
line by line against TICK under invariant 2: a description of the system stays, a restated rule
becomes a pointer. PLAN.md and CONTRACT.md are reached through `Load:` lines where a session type
needs them; the Planner's and Design: product's briefs already load PLAN.md §8 and §1, §4.

### Clause 2: stable references (brainstorm step 2)
Before any text moves, one pass over ops/TICK.md classifies each of its 279 `§` references:
- **context:** the reader only needs to know the other rule exists ("the Planner readies it,
  §9"). It becomes a file reference in the new form and creates no reading duty.
- **duty:** the reader's session must follow the referenced rule (the Planner filing a design
  ADR's tasks by §8 step 5; §9 refers to §8 22 times). The rule moves to a file that every
  session type with the duty loads: the core, a shared file (`review.md`, `record.md`), or a new
  small shared file, never a copy.

The pass is done inside the single file first, so the split itself is a move.

### Clause 3: the split (brainstorm step 3)

| File | From | ≈ Bytes |
|---|---|---|
| ops/TICK.md (the core, still the driver's prompt) | preamble, §0, §1, §2 exits, rules b, c, e, f; an index of `ops/tick/`; the former-section table | 22 k |
| ops/tick/owner.md | rule a | 4 k |
| ops/tick/worker.md | §3, rules d, i | 9 k |
| ops/tick/review.md | §4 | 20 k |
| ops/tick/record.md | §5 | 12 k |
| ops/tick/audit.md | §6, rule g | 4.5 k |
| ops/tick/retro.md | §7, rule h | 9 k |
| ops/tick/design-technical.md | §8 | 17 k |
| ops/tick/planner.md | §9, rule j | 35 k |
| ops/tick/design-product.md | §10, rule k | 6.5 k |
| ops/tick/owner-feed.md | §11 | 3 k |

Who loads what:
- `cargo xtask next-session` already names the section to read in each brief (`ops/TICK.md §8`,
  `§9`, `§10`, `§11`, `§6`, `§7`, `§8 step 5`, `§2 rule a`). Those strings become the file
  names, and the worker and owner picks, which mostly name no section today, get
  `ops/tick/worker.md` or `ops/tick/owner.md` as their first `Load:` line. The brief is the
  routing table; the core doesn't repeat it. The one session with no brief, the broken-scheduler
  fallback (§2's "any other exit"), works rules a, b, c and f, so the core names
  `ops/tick/owner.md` there for rule a.
- `review.md` and `record.md` are read when the session reaches them, not up front: each type
  file ends with a `Next:` line naming the file to read next (worker → review → record), and
  the core's §1 says so once. Loading them late keeps them out of every earlier API call.
- An `idle` pick reads nothing more: the core holds its exit rule.

Each moved section keeps its step numbers, so a reference `TICK §4 step 6` maps to
`ops/tick/review.md step 6` with no lookup beyond the table.

### Clause 4: lessons by audience (brainstorm step 4)
ops/LESSONS.md's six headings are subjects, not audiences, and four of them are needed by
almost everyone: Tooling 15.7 k, Judge & CI 7.5 k, Process 16.5 k (of 61.9 k). Splitting by
heading alone would save about a third. The entries (68 today, cap 60) are re-sorted by who
needs them instead:

| File | Who loads it |
|---|---|
| ops/lessons/all.md | every session that does work (guard, tags, worktrees, CI basics) |
| ops/lessons/review.md, record.md | with ops/tick/review.md, record.md (most of Process today: rounds, final checks, triage, records) |
| ops/lessons/planner.md, design.md, retro.md | with that session type's file |
| ops/lessons/engine.md, apps.md, specs.md, judge-ci.md, tooling.md | by the picked issue's `area:` label |

- The area → lesson file mapping is a `lessons` key per `[[area]]` in ops/areas.toml (for
  example `syntax`: `["engine", "specs"]`; `ui-web`: `["apps"]`; `judge`: `["judge-ci",
  "tooling"]`), which `cargo xtask issue-lint` checks names existing files. `next-session` adds
  the files to the brief's `Load:` list for the picked issue.
- ops/LESSONS.md stays as a short index (the files, the cap, the format) so the many journal
  links to it still land somewhere useful.
- A pending lesson line (ops/lessons/pending/README.md) starts with its target file
  (`engine: situation → what to do (link)`); the session that moves it puts it in that file. ADR
  0011 §3's records-only rule is unchanged: the pending files are still the only lesson files a
  record commit may add.
- The retro curates all files (≤ 60 entries in all, unchanged) and moves an entry when its
  audience is wrong. A retro that promotes a lesson into instructions puts it in the file for
  that audience, which invariant 2 now names.
- TICK §1's `cat ops/LESSONS.md ops/lessons/pending/*.md` becomes: the lesson files the brief
  names, plus the pending files.

## Enforcement
1. **types:** none; these are documents.
2. **a lint or gate:** a check inside `cargo xtask ci` (xtask is not protected and CI already
   runs it, so no `ops/proposals/` file), failing on:
   - a `TICK §N` or `TICK.md §N` reference in a live file: ops/TICK.md, `ops/tick/`,
     `ops/lessons/`, CLAUDE.md, AUTOMATION.md, `specs/`, `xtask/src/`, README.md (journals,
     retros, audits and ADRs are records and exempt);
   - a `Load:` path in `xtask/src/next_session.rs`, a `Next:` path in `ops/tick/`, or a `lessons`
     name in ops/areas.toml that names no file;
   - an `ops/tick/` file that no `Load:` path or `Next:` line reaches (an orphan no session
     reads).
3. **a measurement:** `cargo xtask metrics` reports instruction bytes per session type (the core
   plus what its brief loads) and, from the logs as retro 0003 did, median tokens per session
   type. The retro reads both; a type whose bytes grow past its post-split size by more than 25%
   gets a retro finding. This is a report, not a gate: a needed rule must not be blocked by size.
4. **reviewer vigilance:** a new `docs/PRINCIPLES.md` entry (below) for PRs that touch the
   instruction files: a rule's placement is a review question.

The lint can't tell a *duty* reference from a *context* one (clause 2), which is the
classification that matters, so that one rests on review.

## Verification
- **The move is a move.** For each split PR, the sorted non-blank lines of the new files plus
  the remaining core equal those of ops/TICK.md before it, except for lines listed in the PR
  body (the index, the former-section table, `Next:` lines, rewritten references). The PR body
  shows the command and its empty diff.
- **The brief routes every pick.** `xtask/tests/next_session.rs` already pins the `Load:` list of
  each pick; its expectations change from `ops/TICK.md §N` to the files, and one new test walks
  every first-line kind and checks its `Load:` list starts with an existing `ops/tick/` file.
- **Cost moves.** The first retro after task 3c compares median tokens per session type with
  task 0's baseline. Expected, as an estimate to be checked: an `idle` session's prompt drops
  from about 142 KB to 22 KB, roughly half of its 169 k median; a worker's carries 30 KB instead
  of 142 KB until it reaches review.

**What broken implementation still passes:** a rule moved into a file that a session type
needing it never loads (a *duty* misread as *context*). The move check, the lint and the tests
all pass. It shows only as a session breaking that rule. Two things narrow it: task 2 makes the
classification a reviewed table before anything moves, and the retro's log reading counts, per
session type, sessions that posted an `ai-review` or a record without a Read of `review.md` or
`record.md` (a skipped `Next:` line).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #821 | closed by this ADR's PR | the design issue: its four asks are clauses 1 to 4 |

Related records, not in the group: retro 0003
(PR #538: the idle-session cost and its lesson to measure before changing for cost), #539 (the
driver back-off after `idle`, the other half of the idle cost), ADR 0027 task 2 (#805, #812: the
most recent large TICK edit).

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines) | Depends on |
|---|---|---|
| 0 | Baseline from the driver machine's `ops/logs/` (the owner's; logs aren't in the repo): per session type, median tokens, API calls, and Reads of ops/TICK.md, AUTOMATION.md, PLAN.md, CONTRACT.md and ops/LESSONS.md, over the last 7 days; recorded in this ADR's PR or the design issue | none |
| 1 | CLAUDE.md read order (clause 1); AUTOMATION.md §4's pick list replaced by a pointer, §4.1 checked under invariant 2 | none |
| 2 | The reference pass (clause 2) inside ops/TICK.md: the classification table in the PR body; each *duty* rule moved to where all its readers will load it; each reference rewritten to the target file name; the former-section table added | 0 |
| 3a | Split out audit, retro, design-product, owner-feed and owner (§6, §7, §10, §11, rule a, rules g, h, k): the files, their `Load:` strings and tests in `next-session`, the lint (Enforcement 2) | 2 |
| 3b | Split out design-technical and planner (§8, §9, rule j), with their `Load:` strings and tests | 3a |
| 3c | Split out worker, review, record (§3, §4, §5, rules d, i) and the `Next:` chain; the worker and owner picks' first `Load:` line; live references in `xtask/src/`, specs/tooling/*.md, README.md, ops/QUEUE.md's header, docs/PRINCIPLES.md `Paths:` (P9, P10); the metrics report (Enforcement 3) | 3b |
| 4a | Re-sort ops/LESSONS.md into `ops/lessons/<audience>.md` (clause 4), LESSONS.md as the index; the pending-line format and its README | 3c |
| 4b | `lessons` keys in ops/areas.toml, their issue-lint check, the lesson files in `next-session`'s `Load:` list, the core's orient line, ops/tick/retro.md's curation step | 4a |

The split is three PRs so each stays under the 1500-added-line limit (a move adds every line it
moves) and each leaves a working tree: a session type whose text has moved loads its file; the
rest still load ops/TICK.md sections. Task 0 comes first because of LESSONS' own rule: "a
process change justified by a cost → measure the mechanism in the logs before writing the
change." If task 0 shows worker sessions already skip AUTOMATION and PLAN, task 1 still holds
for correctness (CLAUDE.md shouldn't contradict TICK) but its savings line is dropped.

## What reviewers check against
New entry P17 in docs/PRINCIPLES.md, added by this PR and quoted in full:

> ## P17. A session loads its own instructions; each rule lives in one file its readers load
> - **Invariant:** an autonomous session's required reading is the core (`ops/TICK.md`, the
>   driver's prompt), CONSTITUTION.md, its brief's `Load:` list, the `Next:` files those name,
>   and the lesson files for its pick; everything else is reference. A rule a session type must
>   follow is stated once, in a file that type loads (the core, its `ops/tick/` file, a shared
>   file it reaches by `Next:`, or a lesson file its brief names); other files point at it and
>   never restate it. A live reference names the file and step, never a TICK section number;
>   records (journals, retros, audits, ADRs) keep theirs and resolve through the core's table of
>   former sections.
> - **Decided in:** ADR 0028 (amending ADR 0011 §3 for where a pending lesson moves).
> - **Enforced by:** a check in `cargo xtask ci` (no `TICK §N` reference in a live file; every
>   `Load:`, `Next:` and `lessons` name is an existing file; no `ops/tick/` file is unreachable;
>   ADR 0028 tasks 3a and 4b); `xtask/tests/next_session.rs` (each pick's `Load:` list starts with
>   its session type's file); `cargo xtask metrics` reports instruction bytes and median tokens
>   per session type for the retro. Whether a moved rule's readers load it is reviewer vigilance.
> - **Reviewers check:** a new or moved rule is in a file every session type that must follow it
>   loads (the PR names the types); no rule is restated in a second file; a new session type has
>   its own file and a `Load:` line; a new `area:` has a `lessons` key.
> - **Paths:** `ops/TICK.md`, `ops/tick/`, `ops/lessons/`, `ops/LESSONS.md`, `CLAUDE.md`,
>   `AUTOMATION.md`, `ops/areas.toml`, `xtask/src/next_session.rs`, `xtask/src/next_session/`.

## Requirements on future callers
- A retro or design ADR that adds a rule names the session types that must follow it and puts
  it in their file (or the core, if all of them).
- A new session type adds `ops/tick/<type>.md`, its `Load:` line in `next-session`, and, if it
  reviews or records, its `Next:` line.
- A new `area:` adds a `lessons` key.

## Consequences
- **Easier:** smaller context for every session (most for `idle` and short sessions); retros and
  design ADRs edit the file for one session type, so fewer conflicts; a reviewer can see which
  sessions a rule reaches; owner interactive sessions stop being told to read about 225 KB.
- **Harder:** a rule needed by several types needs a deliberate home, and the *duty* versus
  *context* call is a judgement (the residual risk in Verification). `git blame` across the
  split needs `git blame -C -C`. Old `TICK §N` references need the former-section table.
- **Not covered:** trimming the wording (provenance like "(owner, #172)" moved to ADRs), turning
  §1's orient checks and §2's restated scheduler terms into `cargo xtask` output, and
  specs/tooling/next-session.md (153 KB, read only by sessions changing the scheduler). Those are
  brainstorm steps 5 and 6, for later ADRs once this one's numbers are in.
