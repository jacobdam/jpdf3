Lessons: ops/lessons/retro.md

## 7. RETRO session (process, not product; daily, ADR 0018)

h. **RETRO session due** (daily, ADR 0018 clause 2: no retro record, a `docs/retros/NNNN.md`
   added on main, is dated today (UTC, its commit's `%ct` day), or an incident since the newest
   one, on a day that has one too: a revert on main, a judge alarm, a milestone tag `mN` (a gate
   passed), ≥ 3 issues labeled `blocked` (that still carry it); main red
   > 2 sessions ends in a revert) → this file.

The retro's target is R13 (PLAN.md's opening: people step in only at milestone checkpoints);
quality is its floor (ADR 0018 clause 1). It runs daily (rule h, above) and has a weekly part.
Its record is `docs/retros/NNNN.md`: line 1 its title, line 2 `Kind: daily`, `Kind: weekly` or
`Kind: incident`, line 3 `Period: YYYY-MM-DD..YYYY-MM-DD` (UTC days, both inclusive) or
`Period: none` (ADR 0018 clause 6).
- **The period** ends yesterday (UTC). A daily retro's starts the day after the newest dated
  `Period:` end of any kind. The retro is **weekly** when its period's last day is 7 or more UTC
  days after the last day of the newest weekly record's period; a weekly period starts the day
  after that record's `Period:` end (it overlaps the daily periods on purpose). A record with no
  `Kind:` line (retros 0001–0003) counts as weekly, with its period's last day the UTC day
  before its commit. An incident retro on a day that already has a retro (its period would start
  after yesterday) writes `Kind: incident` and `Period: none`, reports today so far for the
  incident only, and is skipped by both lookups; an incident retro whose period is not empty is
  an ordinary daily or weekly one.
- **Every rule that counts retros** (ADR 0011 §5's area cycle, ADR 0011 §6's "two retros in a row", the
  Success checks of ADR 0011 and ADR 0012) counts weekly records only.

0. File the retro's issue (title `Retro NNNN: …`, label `retro`), claim it (ops/TICK.md §2, Claim) and draft
   its PR with `Closes #<issue>` early: while that PR is open, `cargo xtask next-session` doesn't
   pick `retro due` again (#282).
1. **Every daily or weekly retro** (an incident record with `Period: none` reports today so far
   for the incident only) answers, with numbers for its period (and, for trends, each of the 7 UTC days
   ending on its last day), ADR 0018's three questions, defined in its "The three questions"
   section:
   - *is the product moving:* the current milestone's open count at the end of each day, the
     issues filed into, moved into, moved out of and closed in it, the forecast finish date, the
     product share of merges;
   - *where did sessions go:* every `ops/logs/index.tsv` row in its class (unknown, idle,
     rework, records, product, process), idle hours, and idle hours with work waiting;
   - *where did the owner step in:* the owner interventions by kind, the exempt kinds (a rule
     leaves them to the owner, or a milestone checkpoint) counted apart; the target for the rest
     is 0;
   - the **skip-label table:** for `deferred`, `blocked` and `owner-todo`, the open count and
     each issue's age; each deferral's `Undefer when:` condition (ops/tick/record.md), whether it holds, and
     whether it is stale (it holds now and already held at the newest Planner record);
   - the **floor:** the judge verdict on main, audit findings `sev:high` or worse since the last
     retro, and reverts. No action item may lower it (relax a gate, a review rule or a limit);
   - the **open `ops-sev:high` issues**, each with its age in days (ADR 0027 clause 7: the split
     can keep one waiting while other Ops records fill the window).

   `git fetch`, then `cargo xtask metrics --index <main checkout>/ops/logs/index.tsv` (add
   `--weekly` for a weekly retro's period; an incident record with `Period: none` gives
   `--since` and `--until` today) prints the numbers it has for the period above
   (specs/tooling/metrics.md); count the rest by hand from `index.tsv`, the
   journals and the issue list, and say which were counted by hand (ADR 0018 tasks 3–5 add them
   to `metrics`).
2. **Stalls are issues** (ADR 0018 clause 4). Each stall found (idle hours with work waiting, a
   stale skip label, an owner intervention that isn't exempt) gets one `discovery` issue labeled
   `stall`, in milestone `Ops` with `ops-tier:1` (ADR 0027 clause 6), without `ready`, holding the
   diagnosis only: the numbers and the rule that was missing or wrong, no fix. One open `stall`
   issue per cause: a retro that sees a cause again comments on its open issue instead of filing
   a second.
3. **The retro never gates or orders work** (ADR 0018 clause 3, P7). On any issue or PR other
   than its own (its `retro` issue and PR with the `retro`, `in-progress` and parking
   `owner-todo` labels, and the issues it files, labeled and placed when filed), it adds or
   removes no label, moves no issue between milestones, doesn't edit `ops/QUEUE.md` and doesn't
   reorder PLAN.md's tasks. A label change or an order it wants goes into a `stall` issue or an
   action item addressed to the Planner (ADR 0012 §2: "a retro asks for it"). For each issue under
   `## Deferred without a condition` in `ops/QUEUE.md` (ops/tick/planner.md step 1a), post its `Undefer when:`
   line (ops/tick/record.md) in a tagged comment; if its reason no longer holds, say so in a `stall` issue for
   the Planner, and leave the label.
4. **Action items** (ADR 0018 clause 5): an action item is one merged process change with a
   success check on a named number. Its window is the 7 UTC days after its merge day (the merge
   day is not in it); the first retro whose period ends on or after the window's last day gives
   its verdict (**keep / revert / extend**) from the window's numbers, and a revert is that
   retro's change. At most **3 items are under measurement** at any time, and no two share a
   success number; a retro may land new items on any day within that. An item is extended at
   most once (a new 7-day window, the same slot); at its second verdict it is kept or reverted.
   The record lists every item under measurement with its window and number.
   **Allowed changes:** ops/TICK.md and `ops/tick/` (this file included), task sizing, xtask tooling, templates,
   reviewer/worker prompt wording, and the AUTOMATION.md lines that light-lane PRs since the
   last retro listed as `AUTOMATION.md now false:` (ADR 0012 §1); **rewrite every such line**.
   Protected files → `ops/proposals/` only.
5. **Weekly part** (only a weekly retro; ADR 0018 clause 6), in the same record:
   - **ADR 0027's success check** (its Verification), in the first weekly retro whose period
     ends 7 or more UTC days after #807's merge day, and its premise check at the second: checks
     1 to 4 from the pick log and GitHub, each failure one `stall` issue; the reported numbers
     (the product share of work records, product merges per active day against the 4.33 baseline,
     exit-path issues closed);
   - review convergence (ADR 0010): review rounds per PR (median, share that reached the cap or
     the final check), regrades per PR and how many the next reviewer overturned; re-read every
     issue deferred from a review since the last weekly retro and count the ones that were real
     bugs that should have blocked their merge. `cargo xtask metrics` prints the throughput,
     review-round, stuck and audit/retro-lag numbers; its review numbers are per lane (ADR
     0012: the `Lane:` line, cap 4 strict and 2 light, final check round 5 or 3), and its
     at-cap share counts each PR against its own lane's cap (before #328, 4 rounds for all);
   - the other inputs of AUTOMATION.md §11: reopened issues, review rejections by reason, top
     failing CI checks, flaky tests, infra failures, blocked issues and their age, sessions per
     task vs estimate, judge metric trends, UX scores and the mutation score;
   - what went well and badly, each with a number, and the top 3 root causes (5-whys);
   - refresh the metrics dashboard's snapshot in the retro PR: `cargo xtask dashboard --index
     <main checkout>/ops/logs/index.tsv` rewrites `ops/metrics/dashboard.json`
     (specs/tooling/dashboard.md);
   - **curate the lesson files** (`ops/lessons/` other than `pending/`; ADR 0028 clause 4; keep
     ≤ 60 entries in all of them together): merge duplicates, delete stale ones, move an entry
     whose audience is wrong to the file of the sessions that meet its situation
     (ops/tick/record.md, Lessons), and promote any lesson that recurred 3+ times into the
     instruction file of the session types that must follow it (the core when all of them,
     else their `ops/tick/` file), a template or an ADR (then remove it from its lesson file).
     Keep ops/LESSONS.md's table of files true. Fold the lines of every pending lesson file
     still in `ops/lessons/pending/` (all but its `README.md`) into the files they name, or
     drop a stale one, and delete the file; skip a file that an open agent PR already deletes
     (`git diff --name-status origin/main...origin/<branch> -- ops/lessons/pending/`), as
     ops/tick/record.md does. Then run `cargo xtask metrics --instructions --checkout <main checkout>`
     (specs/tooling/metrics.md) for the period and report its table: a session type whose
     bytes grew more than 25% past its row in ops/metrics/instruction-baseline.md, *After the
     split*, is a finding of this retro (ADR 0028, Enforcement 3);
   - report the `Ops` milestone's open count, the part of it whose subject is on the strict
     list (ops/tick/review.md Lanes; ADR 0019), and the change of each since the last weekly retro. Over 40
     open, run ops/tick/planner.md step 2c's Prune test (ADR 0031 invariant 6; P20; no other
     close) over at most **25** `Ops` issues, in issue number order from the first above the
     cursor (`cursor #B` in the `Prune:` line of the newest weekly retro record that names one;
     none yet: the lowest), wrapping past the highest. Its actions are the `Pruned:` closes and
     comments only (the `Prune question`, and the tagged comment on each dependent the
     dependents rule names): a misframed issue, or a moot one with a dependent, gets
     a question, since the retro adds or removes no label and edits no body (step 3; ADR 0018
     clause 3). The record has the `Prune:` line (ops/tick/record.md), or `- Prune: not run
     (<n> open)` at 40 or fewer;
   - **false prunes** (ADR 0031 Enforcement 3): from the `Pruned:` comments of the last 30 days (`gh
     search issues --repo jacobdam/jpdf3 --match comments Pruned --limit 200`, then keep the issues
     with a comment by `jacobdam` whose first line starts with `🤖 jpdf-agent Pruned:`; `gh`
     re-quotes a quoted phrase, so `'"🤖 jpdf-agent Pruned:" in:comments'` fails as invalid), report
     the prunes per Planner run and per audit, and the false prunes by kind: a pruned issue with a
     `reopened` event at or after its `Pruned:` comment (by `createdAt`, as ops/tick/planner.md step
     2c reads a reopen), or whose work was filed again (a new issue asking for the same change, by
     judgement, named). Bound: at most 10% of the 30 days' prunes, or at most 1 when they are fewer
     than 10. Over it, if a false-prune design issue is open (found as ops/tick/planner.md step 2c
     finds it: `gh issue list --state open --label design --search "False prunes over ADR 0031
     in:body" --json number,author,body`, keeping only an issue by `jacobdam` whose first body line
     after the tag starts `False prunes over ADR 0031's bound:`), name it in the record; otherwise
     file a `design` issue to reopen ADR 0031 (ADR 0011 §6) whose first body line after the tag
     starts `False prunes over ADR 0031's bound:` and names this record, the false prunes and their
     kinds, and the kind with the most false prunes, which is asked, not closed, until that design
     merges (say so in the record too). File it without `ready`, which a retro never adds (ADR 0018
     clause 3): the next full Planner run's step 2a readies it;
   - Count the issue groups the
     Planner missed (a chain of 3 or more follow-ups, or 5 or more open issues on one subsystem,
     with no `design` issue within 7 days of forming): one or more means #247's area threshold
     is due, so ask the Planner to move it into the current milestone (ADR 0012 §3);
   - add a **weekly digest** issue (title `Digest YYYY-Www`, label `digest`): progress per
     milestone and a forecast finish date (trailing 4-week rate; flag a slip > 25%), metric
     trends and the retro summary, ADRs, proposals and `owner-todo` items, and usage per merged
     PR.

Next: ops/tick/review.md
