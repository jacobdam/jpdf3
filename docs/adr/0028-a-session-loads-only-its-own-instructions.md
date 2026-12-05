# 0028. A session loads the instructions for its own session type, not every session's

Status: proposed (design issue #821; written in the owner's interactive session of 2026-12-05
at the owner's request, which also asked for the issue and this PR). A design ADR merges 24
hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/TICK.md §8 step 5). Amends
CLAUDE.md's read order, AUTOMATION.md §4, the layout of ops/TICK.md and ops/LESSONS.md, ADR 0011
§3 (where a pending lesson moves to) and the `Load:` lines of specs/tooling/next-session.md, and
records an owner ruling on task size (Tasks). Touches no protected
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
  (task 1's baseline).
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
   the core's fallback names), the files each of those names as `Next:` or `Lessons:`, the lesson
   files for its pick, and a reference a required file names for the case at hand
   (ops/judge/CONTRACT.md when a change touches what the judge calls). Nothing else is required;
   everything else is reference.
2. **A rule lives in one file, one that its readers load.** Each rule an autonomous session must
   follow is stated in exactly one instruction file (the core, an `ops/tick/` file, or a lesson
   file), and every session type that must follow it loads that file under clause 1. Any other
   file that mentions the rule points at it and does not restate it. (CLAUDE.md's rules for
   owner interactive sessions, such as filing an issue on the owner's behalf, are addressed to
   sessions that don't run TICK and are not in this invariant's scope.)
3. **References to moved text name files, not section numbers.** The core keeps §0, §1 and the
   parts of §2 that stay (its exits and rules a, b, c, e, f) under those numbers and letters, so
   references to them (`§2`, `TICK §0`, `ops/TICK.md §1`, `§2 rule a`) stay valid as they are,
   from any file. A live reference to a section that moves (§3 to §11) or to a §2 rule that
   moves (d, g, h, i, j, k) names the file (and a step inside it), e.g.
   `ops/tick/review.md step 6`, never `TICK §4 step 6`, `§2 h` or a bare `§4 step 6` standing
   for one. Other documents' references to their own sections
   (AUTOMATION.md's `§6.1`, say) are not in scope. Steps inside a file are numbered append-only
   (a new step between 2 and 3 is 2a, as TICK already does), so a reference stays valid when
   the file grows. Rule letters a–k stay as names; the core's index says which file holds each.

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
exact), cite TICK's own sections. Those citing §0, §1 or a §2 part that stays are left as they
are (invariant 3). Before any text moves, one pass classifies each reference to §3 to §11 or to
a §2 rule that moves (d, g, h, i, j, k), bare rule letters ("rule d's track test") included:
- **context:** the reader only needs to know the other rule exists ("the Planner readies it,
  §9"). It becomes a file reference in the new form and creates no reading duty.
- **duty:** the reader's session must follow the referenced rule (the Planner filing a design
  ADR's tasks by §8 step 5; §9 cites TICK §8 14 times). The rule moves to a file that every
  session type with the duty loads: the core, a shared file (`review.md`, `record.md`), or a new
  small shared file, never a copy.

Two duty cases are known already: rule d's track test and severity terms, which §0's filing
rule, the audit and the record step apply, and rule i's Ops queue order, which the Planner
gates by. The pass keeps each where all its readers load it (the core, unless it finds a
narrower shared home); if both stay in the core, the core grows by up to 4.7 KB (an `idle`
session's 26 KB becomes about 30 KB) and worker.md shrinks by as much, so a worker's total
doesn't change.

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
  names in place, with no list reordered (`§8 step 5` becomes
  `ops/tick/design-technical.md step 5`; `ops/TICK.md §2 rule a` stays, since rule a stays in
  the core). Picks that name no section today
  get their session type's file added: `worker ready` and the other worker work picks
  `ops/tick/worker.md`; `worker own-pr` and `worker owner-routed` the file of the type of the PR
  or issue they work. A `design`-labeled PR is a Design: product PR when its linked issue is
  labeled `design-product` (`ops/tick/design-product.md`), else a design ADR PR
  (`ops/tick/design-technical.md`); one with no linked issue gets both design files, since
  `next-session` reads no PR's changed files. A worker issue's or PR's is `ops/tick/worker.md`. `worker design-window` keeps its
  design-technical file and `worker owner-repeat` the core's rule a: a `worker` first line
  doesn't always mean a worker session.
  The brief is the routing table; the core doesn't repeat it.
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
| ops/lessons/review.md, record.md | named by the `Lessons:` line of ops/tick/review.md, record.md (most of Process today: rounds, final checks, triage, records) |
| ops/lessons/planner.md, design.md, retro.md | named by the `Lessons:` line of that session type's file (design.md by both design files) |
| ops/lessons/engine.md, apps.md, specs.md, judge-ci.md, tooling.md | by the pick: the picked issue's `area:` label, or for a pick with no issue the fixed set below |

- **Order.** §1 keeps its order: it reads `ops/lessons/all.md` and the pending files where it
  reads ops/LESSONS.md today, before the scheduler runs, so §1's `owner-todo` check is not
  skipped (retro 0003's lesson). The area files and fixed sets are read after the scheduler,
  from the brief's `Load:` list; the type files when the session opens the `ops/tick/` file
  whose first line is `Lessons: ops/lessons/<file>.md`, a line that counts like `Next:`.
- Every type file whose session type has lessons of its own carries its `Lessons:` line:
  review.md (`review`), record.md (`record`), planner.md (`planner`), retro.md (`retro`), and
  both design files (`design`).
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
   runs it, so no `ops/proposals/` file), landing in task 2, after task 1 has rewritten every
   live reference to a moved section, failing on:
   - a `TICK §N` or `TICK.md §N` reference with N from 3 to 11, or to `§2` followed by a moved
     rule (`d`, `g`, `h`, `i`, `j` or `k`, with or without `rule`), in any tracked live file (every
     file that is not a record as the invariant lists them; xtask sources and tests, specs,
     templates, docs/PRINCIPLES.md, docs/PRODUCT.md and ops/QUEUE.md included);
   - in an instruction file (ops/TICK.md, `ops/tick/`, `ops/lessons/` other than `pending/`), a
     bare `§N` with N from 3 to 11, or a bare `§2` followed by a moved rule: one whose run (consecutive `§N` items joined by `,`, `and`,
     `or`, `'s`, as in `PLAN.md §1 and §4` or `ADR 0012 §3's and §4's`) doesn't start with the
     name of another document (ADR NNNN, PLAN, AUTOMATION, CONTRACT, CONSTITUTION or a file
     name). A reference to another document that words break out of its run (`ADR 0011 §5's
     area cycle, §6's`) is rewritten to name the document again (`…, ADR 0011 §6's`) by the task
     that adds the lint. The former-section table is exempt: it sits between
     `<!-- former-sections -->` and `<!-- /former-sections -->` markers in the core;
   - a string literal under `xtask/src/next_session.rs` or `xtask/src/next_session/` that starts
     with `ops/tick/` or `ops/lessons/`, a `Next:` or `Lessons:` path in `ops/tick/`, or a
     `lessons` name in ops/areas.toml, that names no file;
   - a type file in the lint's table of `Lessons:` lines (the list in clause 4) without that
     line, or with it anywhere but on its first line;
   - an `ops/tick/` or `ops/lessons/` file (other than `pending/`) that nothing reaches: no such
     literal, no `Next:` or `Lessons:` line, no `lessons` key and, for `all.md`, not §1 (an
     orphan no session reads).
3. **a measurement:** `cargo xtask metrics` reports instruction bytes per session type (the core
   plus what its brief loads) and, from the logs as retro 0003 did, median tokens per session
   type. The retro reads both; a type whose bytes grow past its post-split size by more than 25%
   gets a retro finding. This is a report, not a gate: a needed rule must not be blocked by size.
4. **reviewer vigilance:** a new `docs/PRINCIPLES.md` entry, P17 (below), for PRs that touch the
   instruction files: a rule's placement is a review question. This PR also adds `ops/tick/` to
   the `Paths:` of P6, P7, P9, P10 and P16, the principles that list `ops/TICK.md`, so a PR on a
   moved section keeps getting them in its brief from the split onward.

The lint can't tell a *duty* reference from a *context* one (clause 2), which is the
classification that matters, so that one rests on review.

## Verification
- **The move is a move.** For each task, the sorted non-blank lines of the files it creates
  plus what remains of the file it splits (ops/TICK.md in task 1, ops/LESSONS.md in task 2)
  equal those of the split file before the move, except for lines listed in the PR body (the
  changes to the index, `Next:` and `Lessons:` lines, the fallback paragraph's file names,
  rewritten references). Task 1 runs it on its split commit (d) against its reference-pass
  commit (c), and counts non-move lines per commit: (d)'s added lines less (d)'s verified
  moves, plus every other commit's added lines in full (the reference pass and the tables it
  adds included). The PR body shows the command, its output and that count (Tasks, owner
  ruling).
- **The brief routes every pick.** `xtask/tests/next_session.rs` already pins the `Load:` list of
  each pick; its expectations change from `ops/TICK.md §N` to the files, and one new test holds
  a table from each pick fixture to the session type file its `Load:` list must contain (not
  start with: today's lists open with `gh pr view` lines, an issue view or the owner items, and
  stay in that order). The table is keyed by the first line's kind and, where the kind doesn't
  decide the type, by the fixture's PR or issue: `worker ready` → worker.md, `worker
  design-window` → design-technical.md, `worker owner-repeat` → the core's rule a, `worker
  own-pr` and `worker owner-routed` one row per type of PR or issue they can work, `planner …` →
  planner.md, `owner-feed` → owner-feed.md, and so on; `idle` → none.
- **Cost moves.** The first retro after task 1 compares median tokens per session type with
  task 1's baseline, reading the logs by hand as retro 0003 did: the `cargo xtask metrics`
  report (Enforcement 3) comes with task 2. Expected, as an estimate to be checked: an `idle` session's prompt drops
  from about 142 KB to 26 KB, roughly half of its 169 k median; a worker's carries 35 KB instead
  of 142 KB until it reaches review.

**What broken implementation still passes:**
- a rule moved into a file that a session type needing it never loads (a *duty* misread as
  *context*). The move check, the lint and the tests all pass. It shows only as a session
  breaking that rule. Two things narrow it: task 1 makes the classification a reviewed table
  in its PR body before anything moves, and the retro's log reading counts, per session type, sessions that
  posted an `ai-review` or a record without a Read of `review.md` or `record.md` (a skipped
  `Next:` line);
- a reference to a TICK section written in words ("TICK's review section"), a bare `§N` in a
  live file other than the instruction files, or a TICK section joined into another document's
  run (`ADR 0011 §2 and §8` meaning TICK §8): the lint matches only `TICK §N`, `TICK.md §N` and,
  in the instruction files, runs that start bare;
- a moved section whose lines are reordered, or split between two files: the move check
  compares sorted lines. The reviewer reads the split commit with `git diff --color-moved`,
  where a moved block that was broken up shows;
- a `Load:` path assembled at run time from pieces (`format!`), which the literal scan doesn't
  see; the routing test catches it only for the picks its table covers;
- a wrong extra file that exists: the routing test checks that the type's file is in the list,
  so an extra line (a lesson file for the wrong area, a second type's file) passes, and so does
  a pick kind with no row in the table;
- a lesson entry in a file whose audience never meets it (a review lesson filed under
  planner.md): every file is reachable, so the orphan check passes; only the retro's curation
  finds it. Likewise a type file missing from the lint's `Lessons:` table (a new session type
  with lessons but no row) passes.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #821 | closed by this ADR's PR | the design issue: its four asks are clauses 1 to 4 |

Related records, not in the group: retro 0003
(PR #538: the idle-session cost and its lesson to measure before changing for cost), #539 (the
driver back-off after `idle`, the other half of the idle cost), ADR 0027 task 2 (#805, #812: the
most recent large TICK edit).

## Tasks
**Owner ruling on size** (the owner's interactive session of 2026-12-05): for this ADR's
tasks, lines that a verified move adds don't count toward ops/TICK.md §0's 1500-added-line
limit. A line is a verified move when the move check (Verification) shows it in the old text:
the PR body gives the command and its output, and counts the added lines it leaves (the
non-move lines, per commit as Verification says), which must stay ≤ 1500. Everything else in §0's sizing rule is unchanged.

| # | Task (one issue, one PR, ≤ 1500 non-move added lines) | Depends on |
|---|---|---|
| 1 | **The instruction split.** In this order, as separate commits: (a) the baseline, by a session on the driver machine (`ops/logs/` is there, git-ignored, as retro 0003 read it): per session type, median tokens, API calls, and Reads of ops/TICK.md, AUTOMATION.md, PLAN.md, CONTRACT.md and ops/LESSONS.md over the last 7 days, committed as `ops/metrics/instruction-baseline.md` with the method and date range; (b) CLAUDE.md's read order and AUTOMATION.md §4 (clause 1), CONTRACT.md named for the cases it binds; (c) the reference pass inside ops/TICK.md (clause 2), its classification table in the PR body, the index of rule letters and the former-section table; (d) the split (clause 3): the `ops/tick/` files, the `Next:` chain, the fallback paragraph, `next-session`'s `Load:` strings and the type files it adds, their tests and the routing test; (e) every remaining live reference to a moved section rewritten (xtask/src and xtask/tests, specs/, AUTOMATION.md, README.md, ops/LESSONS.md, ops/QUEUE.md and the Planner's text that writes its header, docs/PRINCIPLES.md text, docs/PRODUCT.md, the two templates). About 1,700 moved lines and 1,000 to 1,200 non-move lines | #821 |
| 2 | **Lessons by audience and the checks.** Re-sort ops/LESSONS.md into `ops/lessons/<audience>.md` (clause 4), LESSONS.md as the index, bare runs in moved entries rewritten as they move; the pending-line format and its README; `lessons` keys in ops/areas.toml and their issue-lint check; the area files and fixed sets in `next-session`'s `Load:` list; the `Lessons:` lines; §1 reading `all.md`; ops/tick/retro.md's curation step; the lint (Enforcement 2), with the other-document references it misreads rewritten; the metrics report (Enforcement 3). About 470 moved lines and 1,100 to 1,300 non-move lines | 1 |

Task 1 is one PR so no session ever runs on half a split: until it merges every session reads
today's TICK, and after it every moved section is reached through a brief or a `Next:` line,
with every live reference already rewritten. The baseline is its first commit because of
LESSONS' own rule: "a process change justified by a cost → measure the mechanism in the logs
before writing the change." If it shows working sessions already skip AUTOMATION and PLAN,
clause 1 still holds for correctness (CLAUDE.md shouldn't contradict TICK) but its savings
line is dropped. Task 2's lessons move and the narrowing of §1 land together, so no lesson
file goes unread in between; the lint comes last, after the references it forbids are gone,
so task 1 doesn't have to pass it. Both tasks run in the strict lane (CLAUDE.md,
`ops/areas.toml`, the review rules and rule a are on its list). Their estimates are rough; a
task whose non-move lines would pass 1500 splits by §0 as usual (task 1 at its commit
boundaries).

## What reviewers check against
New entry P17 in docs/PRINCIPLES.md, added by this PR and quoted in full:

> ## P17. A session loads its own instructions; each rule lives in one file its readers load
> - **Invariant:** an autonomous session's required reading is the core (`ops/TICK.md`, the
>   driver's prompt), CONSTITUTION.md, its brief's `Load:` list (with no brief, the files the
>   core's fallback names), the files those name as `Next:` or `Lessons:`, the lesson files for
>   its pick, and a reference a required file names for the case at hand; everything else is
>   reference. A rule a session type must follow is stated once, in a file that type loads (the
>   core, its `ops/tick/` file, a shared file it reaches by `Next:`, or a lesson file); other
>   files point at it and never restate it. The core keeps §0, §1 and §2's exits and rules a,
>   b, c, e and f under those numbers; a live reference to a section that moved (TICK §3 to
>   §11) or to a moved §2 rule (d, g, h, i, j, k) names the file and step, never the TICK
>   section number or a bare `§N` standing for one. Other documents' references to
>   their own sections are out of scope. Records (journals, pending lessons, retros, audits,
>   numbered ADRs, `ops/proposals/`) keep theirs and resolve through the core's table of former
>   sections.
> - **Decided in:** ADR 0028 (amending ADR 0011 §3 for where a pending lesson moves).
> - **Enforced by:** a check in `cargo xtask ci` (no `TICK §N` reference in a live file; no run
>   of `§N` that starts bare in ops/TICK.md, `ops/tick/` or `ops/lessons/` outside `pending/`,
>   N from 3 to 11 or `§2` with a moved rule in both, the former-section table aside; every `ops/tick/` and
>   `ops/lessons/` literal in `next-session`, every `Next:` and `Lessons:` path and every
>   `lessons` name is an existing file; each type file with lessons of its own has its
>   `Lessons:` line first; no `ops/tick/` file, and no `ops/lessons/` file outside `pending/`,
>   is unreachable; ADR 0028 task 2); `xtask/tests/next_session.rs`
>   (each pick's `Load:` list contains its session type's file, by a table of pick fixtures);
>   `cargo xtask metrics` reports instruction bytes and median tokens per session type for the
>   retro. Whether a moved rule's readers load it is reviewer vigilance.
> - **Reviewers check:** a new or moved rule is in a file every session type that must follow it
>   loads (the PR names the types); no rule is restated in a second file; a new session type has
>   its own file, a `Load:` line, a row in the routing test's table and, with lessons of its
>   own, a row in the lint's `Lessons:` table; a new `area:` has a `lessons` key.
> - **Paths:** `ops/TICK.md`, `ops/tick/`, `ops/lessons/`, `ops/LESSONS.md`, `CLAUDE.md`,
>   `AUTOMATION.md`, `ops/areas.toml`, `xtask/src/next_session.rs`, `xtask/src/next_session/`,
>   `xtask/tests/next_session.rs`, `xtask/src/issue_lint.rs`, `xtask/src/metrics.rs`,
>   `xtask/src/instructions.rs`, `docs/adr/_TEMPLATE-design.md`.

`xtask/src/instructions.rs` is the lint's module, which task 2 creates.

## Requirements on future callers
- A retro or design ADR that adds a rule names the session types that must follow it and puts
  it in their file (or the core, if all of them).
- A new session type adds `ops/tick/<type>.md`, its `Load:` line in `next-session`, its row in
  the routing test, if it reviews or records its `Next:` line, and if it has lessons of its own
  a `Lessons:` line.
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
