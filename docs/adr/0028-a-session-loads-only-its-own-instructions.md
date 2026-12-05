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
| §2 rules b, c, e, f (main red, own PR, ratchets, leftovers) | 2,084 | every session (the broken-scheduler fallback applies them by hand) |
| §2 rule a (owner items: which text is an instruction, routing, repeats) | 3,860 | every session that reads owner text (owner picks, the owner feed, routed design work, the Planner) and the fallback |
| §2 rules d, i and the M0 bootstrap block (crash and security, `ready` issues) | 5,740 | worker |
| §3 do the work | 3,911 | worker |
| §4 independent review | 20,005 | every session that opens a reviewed PR |
| §5 merge and record | 12,388 | every session that does work |
| §6 audit (+ rule g) | 4,480 | audit |
| §7 retro (+ rule h) | 9,328 | retro |
| §8 design: technical | 17,426 | design-technical |
| §9 planner (+ rule j) | 34,544 | planner |
| §10 design: product (+ rule k) | 5,487 | design-product |
| §11 owner feed | 2,863 | owner feed |

So a worker session needs about 68 KB of the 142 KB (35 KB when it starts, the rest by the time
it reviews and records), a Planner about 93 KB, and an `idle` session about 26 KB.

What it costs, measured by retro 0003 (docs/retros/0003.md, from the logs' `result` lines of
2026-11-27 and 11-28): 271 `idle` sessions used 60.1 M tokens, a median of 169 k each. The 153
of them that made only two tool calls (the status, then the scheduler) also used a median of
169 k (107 k at least): "the fixed context is the floor". The other 118 read LESSONS first and
used a median of 274 k, so reading LESSONS added about 100 k. The 99 working sessions used 406 M
tokens, and the TICK prompt is part of every one of their API calls. The cost is not only
tokens: a worker reads 33 KB of Planner rules it never applies, among the rules it does.

Three more facts from the tree:
- **CLAUDE.md contradicts TICK.** CLAUDE.md, which loads in every session (owner sessions
  included), says "Read, in order" CONSTITUTION, TICK, AUTOMATION, PLAN and CONTRACT. TICK's own
  preamble calls AUTOMATION, PLAN and CONTRACT "reference docs". An autonomous session that
  obeys CLAUDE.md reads TICK a second time (it is already its prompt) plus 78 KB of reference
  (77,770 bytes). Retro 0003's 153 two-call idle sessions read none of them; whether the other
  118, or any working session, read AUTOMATION.md, PLAN.md or CONTRACT.md was not measured
  (task 0).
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
the prompt, and would have skipped §1's `owner-todo` check (PR #538 R1.1, R1.2).

## The invariant
1. **Required reading is closed.** An autonomous session reads: its prompt (ops/TICK.md, the
   core), CONSTITUTION.md, the files its brief's `Load:` list names (with no brief, the files
   the core's fallback names), the file each of those names as `Next:`, the lesson files for its
   pick, and a reference a required file names for the case at hand (ops/judge/CONTRACT.md when
   a change touches what the judge calls). Nothing else is required; everything else is
   reference.
2. **A rule lives in one file, one that its readers load.** Each rule an autonomous session must
   follow is stated in exactly one instruction file (the core, an `ops/tick/` file, or a lesson
   file), and every session type that must follow it loads that file under clause 1. Any other
   file that mentions the rule points at it and does not restate it. (CLAUDE.md's rules for
   owner interactive sessions, such as filing an issue on the owner's behalf, are addressed to
   sessions that don't run TICK and are not in this invariant's scope.)
3. **References name files, not section numbers.** A live reference to instruction text names
   the file (and a step inside it), e.g. `ops/tick/review.md step 6`, never `TICK §4 step 6` or
   a bare `§4 step 6`. Steps inside a file are numbered append-only (a new step between 2 and 3
   is 2a, as TICK already does), so a reference stays valid when the file grows. Rule letters
   a–k stay as names; the core's index says which file holds each.

Records written before the split keep their `TICK §N` references; ops/TICK.md carries a table
mapping each former section to its new file, so they still resolve. Records are: `ops/journal/`,
`ops/lessons/pending/`, `docs/retros/`, `docs/audits/`, numbered ADRs (`docs/adr/NNNN-*.md`) and
`ops/proposals/` (designs for protected files, applied by the owner as written). Everything else
is live, templates included (`docs/adr/_TEMPLATE-design.md`, `docs/milestones/_TEMPLATE.md`).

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
becomes a pointer. PLAN.md is reached through `Load:` lines where a session type needs it; the
Planner's and Design: product's briefs already load PLAN.md §8 and §1, §4. ops/judge/CONTRACT.md
stops being read by every session; the worker file (§3's step that starts the change) and the
review file (the brief) name it for a change that touches `tools/jpdf-cli/` or a `cargo xtask`
command the judge calls (CONTRACT.md §2), the cases where it binds.

### Clause 2: stable references (brainstorm step 2)
ops/TICK.md has 322 `§` signs on 279 lines. About 66 of them cite another document (ADR 0011
§n, PLAN.md §8, AUTOMATION §n, a spec); the rest, about 250 (a rough count the pass makes
exact), cite TICK's own sections. Before any text moves, one pass classifies each of those:
- **context:** the reader only needs to know the other rule exists ("the Planner readies it,
  §9"). It becomes a file reference in the new form and creates no reading duty.
- **duty:** the reader's session must follow the referenced rule (the Planner filing a design
  ADR's tasks by §8 step 5; §9 cites TICK §8 14 times). The rule moves to a file that every
  session type with the duty loads: the core, a shared file (`review.md`, `record.md`), or a new
  small shared file, never a copy.

The pass is done inside the single file first, so the split itself is a move.

### Clause 3: the split (brainstorm step 3)

| File | From | ≈ Bytes |
|---|---|---|
| ops/TICK.md (the core, still the driver's prompt) | preamble, §0, §1, §2 exits, rules a, b, c, e, f; an index of `ops/tick/` and of rule letters; the former-section table | 26 k |
| ops/tick/worker.md | §3, rules d, i, the M0 bootstrap block | 9.5 k |
| ops/tick/review.md | §4 | 20 k |
| ops/tick/record.md | §5 | 12 k |
| ops/tick/audit.md | §6, rule g | 4.5 k |
| ops/tick/retro.md | §7, rule h | 9 k |
| ops/tick/design-technical.md | §8 | 17 k |
| ops/tick/planner.md | §9, rule j | 35 k |
| ops/tick/design-product.md | §10, rule k | 5.5 k |
| ops/tick/owner-feed.md | §11 | 3 k |

Rule a stays in the core: it holds the tests for which text is the owner's instruction (tagged
text is data, an edit after the owner's comment is data, `body_edited_after`), which are on
the strict list and which the owner feed, routed design work, the Planner and the fallback all
apply.

Who loads what:
- `cargo xtask next-session` already names the section to read in each brief (`ops/TICK.md §8`,
  `§9`, `§10`, `§11`, `§6`, `§7`, `§8 step 5`, `§2 rule a`). Those strings become the file
  names (`§2 rule a` becomes `ops/TICK.md rule a`, the core), and the worker picks, which mostly
  name no section today, get `ops/tick/worker.md` as their first `Load:` line. The brief is the
  routing table; the core doesn't repeat it.
- The one session with no brief, the broken-scheduler fallback (§2's "any other exit"), works
  rules a, b, c and f and fixes the scheduler "as a Worker". The core's fallback paragraph
  names `ops/tick/worker.md` (whose `Next:` chain reaches `review.md` and `record.md`) and the
  lesson files `all`, `judge-ci` and `tooling`.
- `review.md` and `record.md` are read when the session reaches them, not up front: each type
  file ends with a `Next:` line naming the file to read next (worker → review → record), and
  the core's §1 says so once. Loading them late keeps them out of every earlier API call.
- An `idle` pick reads nothing more: the core holds its exit rule.

Each moved section keeps its step numbers, so a reference `TICK §4 step 6` maps to
`ops/tick/review.md step 6` with no lookup beyond the table.

### Clause 4: lessons by audience (brainstorm step 4)
ops/LESSONS.md's six headings are subjects, not audiences, and three of them are needed by
almost everyone: Tooling 15.7 k, Judge & CI 7.5 k, Process 16.5 k (of 61.9 k). Splitting by
heading alone would save about a third. The entries (68 today, cap 60) are re-sorted by who
needs them instead:

| File | Who loads it |
|---|---|
| ops/lessons/all.md | every session, in §1 (guard, tags, worktrees, CI basics) |
| ops/lessons/review.md, record.md | with ops/tick/review.md, record.md (most of Process today: rounds, final checks, triage, records) |
| ops/lessons/planner.md, design.md, retro.md | with that session type's file |
| ops/lessons/engine.md, apps.md, specs.md, judge-ci.md, tooling.md | by the pick: the picked issue's `area:` label, or for a pick with no issue the fixed set below |

- **Order.** §1 keeps its order: it reads `ops/lessons/all.md` and the pending files where it
  reads ops/LESSONS.md today, before the scheduler runs, so §1's `owner-todo` check is not
  skipped (retro 0003's lesson). The type and area files are read after the scheduler, from the
  brief's `Load:` list.
- The area → lesson file mapping is a `lessons` key per `[[area]]` in ops/areas.toml (for
  example `syntax`: `["engine", "specs"]`; `ui-web`: `["apps"]`; `judge`: `["judge-ci",
  "tooling"]`), which `cargo xtask issue-lint` checks names existing files. `next-session` adds
  the files to the brief's `Load:` list for the picked issue (an own PR: the issue it closes).
- A pick with no issue gets a fixed set: rules b and e (main red, ratchets and nightly
  findings) `judge-ci` and `tooling`; rule f (a leftover branch) `tooling`; the fallback the
  set its core paragraph names (clause 3).
- ops/LESSONS.md stays as a short index (the files, the cap, the format) so the many journal
  links to it still land somewhere useful.
- A pending lesson line (ops/lessons/pending/README.md) starts with its target file
  (`engine: situation → what to do (link)`); the session that moves it puts it in that file. ADR
  0011 §3's records-only rule is unchanged: the pending files are still the only lesson files a
  record commit may add.
- The retro curates all files (≤ 60 entries in all, unchanged) and moves an entry when its
  audience is wrong. A retro that promotes a lesson into instructions puts it in the file for
  that audience, which invariant 2 now names.

## Enforcement
1. **types:** none; these are documents.
2. **a lint or gate:** a check inside `cargo xtask ci` (xtask is not protected and CI already
   runs it, so no `ops/proposals/` file), landing in task 3d once every live reference is
   rewritten, failing on:
   - a `TICK §N` or `TICK.md §N` reference in any tracked live file (every file that is not a
     record as the invariant lists them; xtask sources and tests, specs, templates,
     docs/PRINCIPLES.md, docs/PRODUCT.md and ops/QUEUE.md included);
   - in ops/TICK.md and `ops/tick/`, a bare `§N` (a `§` not preceded by the name of another
     document: ADR NNNN, PLAN, AUTOMATION, CONTRACT, CONSTITUTION or a file name);
   - a string literal under `xtask/src/next_session.rs` or `xtask/src/next_session/` that starts
     with `ops/tick/` or `ops/lessons/`, a `Next:` path in `ops/tick/`, or a `lessons` name in
     ops/areas.toml, that names no file;
   - an `ops/tick/` file that no such literal or `Next:` line reaches (an orphan no session
     reads).
3. **a measurement:** `cargo xtask metrics` reports instruction bytes per session type (the core
   plus what its brief loads) and, from the logs as retro 0003 did, median tokens per session
   type. The retro reads both; a type whose bytes grow past its post-split size by more than 25%
   gets a retro finding. This is a report, not a gate: a needed rule must not be blocked by size.
4. **reviewer vigilance:** a new `docs/PRINCIPLES.md` entry, P17 (below), for PRs that touch the
   instruction files: a rule's placement is a review question. This PR also adds `ops/tick/` to
   the `Paths:` of P6, P7, P9, P10 and P16, the principles that list `ops/TICK.md`, so a PR on a
   moved section keeps getting them in its brief from the first split onward.

The lint can't tell a *duty* reference from a *context* one (clause 2), which is the
classification that matters, so that one rests on review.

## Verification
- **The move is a move.** For each split PR, the sorted non-blank lines of the new files plus
  the remaining core equal those of ops/TICK.md before it, except for lines listed in the PR
  body (the index, the former-section table, `Next:` lines, rewritten references). The PR body
  shows the command and its empty diff.
- **The brief routes every pick.** `xtask/tests/next_session.rs` already pins the `Load:` list of
  each pick; its expectations change from `ops/TICK.md §N` to the files, and one new test holds
  a table from each first-line kind to its session type's file (`worker …` → worker.md,
  `planner …` → planner.md, `owner-feed` → owner-feed.md, and so on; `idle` → none) and checks
  that each pick's `Load:` list starts with that file.
- **Cost moves.** The first retro after task 3c compares median tokens per session type with
  task 0's baseline. Expected, as an estimate to be checked: an `idle` session's prompt drops
  from about 142 KB to 26 KB, roughly half of its 169 k median; a worker's carries 35 KB instead
  of 142 KB until it reaches review.

**What broken implementation still passes:**
- a rule moved into a file that a session type needing it never loads (a *duty* misread as
  *context*). The move check, the lint and the tests all pass. It shows only as a session
  breaking that rule. Two things narrow it: task 2 makes the classification a reviewed table
  before anything moves, and the retro's log reading counts, per session type, sessions that
  posted an `ai-review` or a record without a Read of `review.md` or `record.md` (a skipped
  `Next:` line);
- a reference to a TICK section written in words ("TICK's review section"), or a bare `§N` in a
  live file other than the instruction files: the lint matches only `TICK §N`, `TICK.md §N` and,
  in the instruction files, bare `§N`;
- a `Load:` path assembled at run time from pieces (`format!`), which the literal scan doesn't
  see; the routing test catches it only for the picks its table covers;
- a file in the wrong place that exists: the routing test checks the first `Load:` line only,
  so a wrong second line (a lesson file for the wrong area) passes.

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
| 0 | The baseline, by a session on the driver machine (`ops/logs/` is there, git-ignored, as retro 0003 read it): per session type, median tokens, API calls, and Reads of ops/TICK.md, AUTOMATION.md, PLAN.md, CONTRACT.md and ops/LESSONS.md over the last 7 days, committed as `ops/metrics/instruction-baseline.md` with the method and date range | #821 |
| 1 | CLAUDE.md read order (clause 1); AUTOMATION.md §4's pick list replaced by a pointer, §4.1 checked under invariant 2; CONTRACT.md named in §3 and §4 for the cases it binds | #821 |
| 2 | The reference pass (clause 2) inside ops/TICK.md: the classification table in the PR body; each *duty* rule moved to where all its readers will load it; each TICK-section reference rewritten to the target file name; the index of rule letters and the former-section table added | 0 |
| 3a | Split out audit, retro, design-product and owner-feed (§6, §7, §10, §11, rules g, h, k): the files, their `Load:` strings and tests in `next-session` | 2 |
| 3b | Split out design-technical and planner (§8, §9, rule j), with their `Load:` strings and tests | 3a |
| 3c | Split out worker, review, record (§3, §4, §5, rules d, i, the M0 bootstrap block), the `Next:` chain and the fallback paragraph; the worker picks' first `Load:` line; the routing test; the metrics report (Enforcement 3) | 3b |
| 3d | Rewrite every live `TICK §N` reference outside the instruction files (xtask/src and xtask/tests, specs/, AUTOMATION.md, README.md, ops/QUEUE.md and the Planner's text that writes its header, docs/PRINCIPLES.md text, docs/PRODUCT.md, the two templates), then the lint (Enforcement 2) | 3c |
| 4a | Re-sort ops/LESSONS.md into `ops/lessons/<audience>.md` (clause 4), LESSONS.md as the index; the pending-line format and its README; §1 reads `all.md` | 3d |
| 4b | `lessons` keys in ops/areas.toml, their issue-lint check, the lesson files in `next-session`'s `Load:` list (by area, and the fixed sets), ops/tick/retro.md's curation step, the lint's `lessons` check | 4a |

The split is three PRs so each stays under the 1500-added-line limit (a move adds every line it
moves) and each leaves a working tree: a session type whose text has moved loads its file; the
rest still load ops/TICK.md sections, and references not yet rewritten resolve through the
former-section table. The lint comes last (3d), after the references it forbids are gone, so
no earlier task has to pass it. Task 0 comes first because of LESSONS' own rule: "a process
change justified by a cost → measure the mechanism in the logs before writing the change." If
task 0 shows working sessions already skip AUTOMATION and PLAN, task 1 still holds for
correctness (CLAUDE.md shouldn't contradict TICK) but its savings line is dropped.

## What reviewers check against
New entry P17 in docs/PRINCIPLES.md, added by this PR and quoted in full:

> ## P17. A session loads its own instructions; each rule lives in one file its readers load
> - **Invariant:** an autonomous session's required reading is the core (`ops/TICK.md`, the
>   driver's prompt), CONSTITUTION.md, its brief's `Load:` list (with no brief, the files the
>   core's fallback names), the `Next:` files those name, the lesson files for its pick, and a
>   reference a required file names for the case at hand; everything else is reference. A rule
>   a session type must follow is stated once, in a file that type loads (the core, its
>   `ops/tick/` file, a shared file it reaches by `Next:`, or a lesson file); other files point
>   at it and never restate it. A live reference names the file and step, never a TICK section
>   number or a bare `§N`; records (journals, pending lessons, retros, audits, numbered ADRs,
>   `ops/proposals/`) keep theirs and resolve through the core's table of former sections.
> - **Decided in:** ADR 0028 (amending ADR 0011 §3 for where a pending lesson moves).
> - **Enforced by:** a check in `cargo xtask ci` (no `TICK §N` reference in a live file and no
>   bare `§N` in an instruction file; every `ops/tick/` and `ops/lessons/` literal in
>   `next-session`, every `Next:` path and every `lessons` name is an existing file; no
>   `ops/tick/` file is unreachable; ADR 0028 tasks 3d and 4b); `xtask/tests/next_session.rs`
>   (each pick's `Load:` list starts with its session type's file, by a table of first-line
>   kinds); `cargo xtask metrics` reports instruction bytes and median tokens per session type
>   for the retro. Whether a moved rule's readers load it is reviewer vigilance.
> - **Reviewers check:** a new or moved rule is in a file every session type that must follow it
>   loads (the PR names the types); no rule is restated in a second file; a new session type has
>   its own file, a `Load:` line and a row in the routing test's table; a new `area:` has a
>   `lessons` key.
> - **Paths:** `ops/TICK.md`, `ops/tick/`, `ops/lessons/`, `ops/LESSONS.md`, `CLAUDE.md`,
>   `AUTOMATION.md`, `ops/areas.toml`, `xtask/src/next_session.rs`, `xtask/src/next_session/`,
>   `xtask/tests/next_session.rs`, `xtask/src/issue_lint.rs`, `xtask/src/metrics.rs`,
>   `xtask/src/instructions.rs`, `docs/adr/_TEMPLATE-design.md`.

`xtask/src/instructions.rs` is the lint's module, which task 3d creates.

## Requirements on future callers
- A retro or design ADR that adds a rule names the session types that must follow it and puts
  it in their file (or the core, if all of them).
- A new session type adds `ops/tick/<type>.md`, its `Load:` line in `next-session`, its row in
  the routing test, and, if it reviews or records, its `Next:` line.
- A new `area:` adds a `lessons` key.
- A new pick kind with no issue gets a fixed lesson set in `next-session`.

## Consequences
- **Easier:** smaller context for every session (most for `idle` and short sessions); retros and
  design ADRs edit the file for one session type, so fewer conflicts; a reviewer can see which
  sessions a rule reaches; owner interactive sessions stop being told to read about 225 KB.
- **Harder:** a rule needed by several types needs a deliberate home, and the *duty* versus
  *context* call is a judgement (the residual risk in Verification). `git blame` across the
  split needs `git blame -C -C`. Old `TICK §N` references need the former-section table. P6,
  P7, P9, P10 and P16 reach every `ops/tick/` file, so a reviewer brief can carry a principle
  the changed file doesn't touch; narrowing their `Paths:` to the moved files is a later edit.
- **Not covered:** trimming the wording (provenance like "(owner, #172)" moved to ADRs), turning
  §1's orient checks and §2's restated scheduler terms into `cargo xtask` output, and
  specs/tooling/next-session.md (153 KB, read only by sessions changing the scheduler). Those are
  brainstorm steps 5 and 6, for later ADRs once this one's numbers are in.
