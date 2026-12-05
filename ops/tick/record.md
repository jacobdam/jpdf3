Lessons: ops/lessons/record.md

## 5. Merge and record
- **Merge:** `gh pr merge N --auto --squash`. The owner's `/hold` comment turns the PR back
  into a draft (a workflow does it). Never mark a held PR ready or re-enable its auto-merge until
  the owner comments `/release`. On seeing a `/hold`, add `owner-todo` to the PR's issue (§0);
  after `/release`, re-enable auto-merge and remove the label. An owner `/approve` on a PR
  labeled `design` ends its 24-hour window early (ops/tick/design-technical.md step 5, #372); it doesn't release a
  `/hold`. CI (`judge-verdict`) is the real
  gate. Read its summary on failure:
  `gh run view <id> --log-failed`, artifact `judge-report`.
- **Records go into the work PR** (ADR 0011 §3): the journal entry and the
  session's pending lesson file, if it has one (Lessons, below), are one record commit on your work PR (the task PR, the audit or retro PR, or the PR you worked
  under rule c), pushed before `ai-review` (ops/tick/review.md). Its `Result:` line says what was known then
  ("`ai-review` success posted on this commit, auto-merge on", "parked for the owner"). Only a
  session without a work PR (a Planner run with nothing to change in `ops/QUEUE.md`, a "done:"
  reply, an `owner-todo` update, a discovery issue closed by a comment, ops/tick/planner.md step 6) opens a
  **records PR** holding nothing but record files; it is never a product merge. An `idle` pick, an
  `owner-repeat` pick (§2 rule a; its pick log line is its record: no scheduler term or
  metrics join reads its journal, which the work mix leaves out anyway, `worker owner-…`) or
  a scheduler exit 2 writes no record at all.
- **A session that changed nothing writes no record** (owner, #668 ask 2; ADR 0020's journal
  rule as amended for every session type, #706). It changed nothing when its only write is the
  scheduler's own pick log line: no push (a commit, a branch created or deleted), and on GitHub
  no issue, PR, comment, review, reaction, label, milestone, assignee, commit status,
  auto-merge setting or workflow run created, changed, deleted or rerun. It writes no journal
  entry and opens no PR; its trace is its line in `ops/state/picks.tsv`, which it closes
  before it exits by running `cargo xtask next-session --outcome noop` from the main checkout
  or its worktree (#711: one appended outcome line naming the pick by its time,
  specs/tooling/next-session.md Persistence; it runs no scheduler, so it is not a second
  pick), so the retro can tell it from a session that died midway. That line is a pick log
  write too, so it doesn't count as a change. It still writes its journal entry, in a records
  PR, when it has a lesson, a non-empty `Ignored:` line or work left half-done (a local
  worktree or branch a later session must resume or delete, rule f); such a session runs no
  `--outcome`, since its journal is its record. An `idle` pick, an `owner-repeat` pick and a
  scheduler exit 2 (above) don't run it either: their pick line already says what they did.
  Three kinds always record, since a rule reads their records as state: a **Planner** session
  (ops/tick/planner.md step 6; steps 8 and 11 read its `Session: planner…` record), a **`worker main-red`**
  session (rule b counts "red for 3 sessions" by these records, so a session that finds the fix
  already in flight still writes one), and a session whose pick rule names a record as its
  output (an audit's `docs/audits/`, a retro's `docs/retros/`). The owner feed session keeps its
  own rule (ops/tick/owner-feed.md step 4), which also leaves out a session whose writes are only replies and
  routes. A session that changed something records itself as the bullet above says. The work
  mix (rule j, ops/tick/planner.md) moves: its window is the newest 20 records, so a no-change session drops out
  of it and the 21st-newest record comes in (with fewer than 20 left in its 7 days, the reading
  becomes not measured). A no-change session on a current-milestone issue that an agent PR
  changing a product path links counted as milestone work before, so the reading can fall by
  one per such session (and rise by one for one that counted as other work); the mix then
  measures the sessions that did something. No other scheduler term reads journal entries
  other than the Planner's.
- **Journal:** one new file per session, `ops/journal/YYYY-MM-DD/HHMM-<slug>.md` (UTC date and
  start time of the entry, `<slug>` = issue or PR number plus a word or two, e.g.
  `2132-279-retro.md`); never edit another session's file. Separate files don't conflict when
  two PRs carrying records merge in either order (retro 0002: 4 sessions on 2026-11-23 did
  nothing but merge journal/STATUS conflicts; #392 deleted the shared `ops/STATUS.md`). Entries written before retro 0002 stay in
  the single `ops/journal/YYYY-MM-DD.md` files, so 2026-11-23 has both. Use this template:
  ```
  ## <HH:MM UTC> <issue/PR> <one-line title>
  - Session: <first line of cargo xtask next-session, as printed; `fallback exit <code>` if it was broken>
  - Picked: <priority rule a–k> because <why>
  - Did: <what changed, links>
  - Result: <merged / CI red / blocked …, with numbers>
  - Cost: <rough share of the session's context used>; review rounds <N>/4 (or n/a); regraded <n>, overturned by the next reviewer <n>; deferred: <#issues>
  - Codex: <ok|unavailable: reason|skipped>; B/M/m/n = x/x/x/x; unique confirmed: <fix + test links>; Opus-only: <…>; disputed: <n>
  - Lesson: <what surprised you or cost time, or "none">
  - Ignored: <non-owner requests seen, if any>
  ```
- **Lessons:** if the lesson would help a future session, add it to the `ops/lessons/` file of the
  sessions that meet its situation (ops/LESSONS.md lists them): `all` (every session), `review`,
  `record`, `planner`, `design` or `retro` (one session type's step), or the area file of the
  work, `engine`, `apps`, `specs`, `judge-ci` or `tooling` (the `lessons` key of its `area:` in
  `ops/areas.toml`). Write one line in the form *situation → what to do* plus a link to the
  journal entry. Check that file and ops/lessons/all.md for an existing entry first and refine it
  rather than duplicating it. A lesson file change is not a record commit, so it goes into the
  work PR **before its last review round**. A lesson found after that goes into this session's own
  file, `ops/lessons/pending/YYYY-MM-DD-HHMM-<slug>.md` (the journal entry's date and name), one
  line per lesson: the target file's name, a colon and a space, then the entry's text exactly as
  it will read there after its `- ` (`engine: situation → what to do (link)`); the record commit
  carries it, and no other session edits it (`ops/lessons/pending/README.md` has the format). The
  next session that opens a work PR moves the lines of each such file into their target files
  before that PR's round 1, each as an entry with `- ` in place of its name and colon (a line
  without a known name, written before ADR 0028, goes where the rule above puts it), and deletes
  the file in the same commit. Skip a file that an open agent PR already deletes (`git diff
  --name-status origin/main...origin/<branch> -- ops/lessons/pending/`), so two open PRs never add
  it twice.
- **State lives where it is true** (#386): open PRs, labels (`in-progress`, `blocked`,
  `owner-todo`) and the scheduler, which `cargo xtask status` prints; there is no shared status
  file to rewrite. A note a later session needs that none of those shows (a step left to do, why
  an issue waits, a standing decision) goes on the issue it is about as a comment (file one,
  as Discoveries below says, if there is none; one the owner can act on gets `owner-todo`, §0);
  a lasting decision goes into PLAN.md or an ADR.
- **Deferring an issue** (owner, #461): `deferred` is a skip label (the scheduler and ops/tick/planner.md step 2
  pass over it), so whoever adds it says when it comes off. The tagged comment that adds the
  label (ops/tick/planner.md step 4a's, or any other session's) ends with exactly one line
  `Undefer when: <condition>`, in one of these forms:
  - `#A closed`, `#A and #B closed` or `#A or #B closed` (issue numbers; closed as completed,
    ops/tick/planner.md step 1a);
  - `milestone Mn is current` (`Mn` is the lowest open `M<n>`, as rule i reads it);
  - `work mix ≥ 70%` (a budget deferral of the old ops/tick/planner.md step 4a; ADR 0018). No session writes
    it since ADR 0027 clause 8: the split bounds process work, and deferring it would empty the
    Ops queue; ADR 0027 task 3 (#806) lifts the open ones;
  - free text, which the Planner judges (`the PR that adds the image-decode caller`,
    `a retro finds an issue group the Planner missed`).

  When the issue should go somewhere other than back to its milestone once lifted (the design
  queue, say), the comment says so above that line. A review deferral (`deferred: #N`, ops/tick/review.md
  step 4) files an issue without `ready`, not with this label, and needs no line. The Planner
  re-checks every condition (ops/tick/planner.md step 1a) and reads it only from a comment by `jacobdam`; the
  scheduler doesn't read it.
- **Discoveries** → new issues (`discovery` + milestone), without `ready` (the Planner adds it, ops/tick/planner.md).
  A discovery, deferral or follow-up about process-area work (an `area:` label of kind
  `process` in `ops/areas.toml`: `process`, `records` or `judge`; any lane) goes in the
  milestone **`Ops`** (ADR 0012 §2 as ADR 0019 amends it, and ADR 0027 clause 6; P9), not the current one, unless a term holds: (1) it blocks the
  current milestone's gate or last step, or the next milestone's first issues; (3) it is `crash`
  or product `security` (rule d and ADR 0009; a latent high goes in the milestone where its
  path appears, `deferred`, rule d's latent-high line); (4) it is an owner pick for that
  milestone (below); or (6) a `Pulled from Ops:` comment (a tagged comment by `jacobdam`, ops/tick/planner.md
  step 2) for an audit's or a retro's ask holds it there. Terms 2 and 5 are gone (ADR 0027): the
  fix of a wrong pick or a scheduler failure and a `stall` issue go in `Ops` with `ops-tier:1`.
  **Every open `Ops` issue carries exactly one of four labels** (ADR 0027 clause 4), set when
  it is filed or moved there: `ops-tier:1`, ship faster (more sessions end in merged milestone
  work, or end sooner: scheduler and pick quality, a wrong, repeat or no-change session, an idle
  hour with work waiting, issue sizing, throughput measurement, a gate's measurement accuracy,
  `stall` issues); `ops-tier:2`, cleanup (text, wording, stale fixtures, duplication with no
  effect on what is picked or how fast it merges); `ops-tier:3`, guardrail hardening (a new or
  stricter check in the judge, the guard, the driver, the owner feed, the review rules or a
  protected file's tests, or a closed gap in one, that rule d's track test grades neither
  product `security` nor `ops-sev:critical`/`high`); or `ops-security` with one `ops-sev:*`
  (rule d). A tier orders new work only: it never removes or relaxes an existing check
  (CONSTITUTION 4, 12 and 14).
  **A strict-list subject** (ops/tick/review.md Lanes: the guard, the owner feed, `ops/proposals/`, the judge,
  the review rules) **chooses no milestone**: such an issue goes to `Ops` unless a term holds,
  and its PR is in the strict lane wherever the issue sits (ops/tick/review.md Lanes). Moving it changes when it
  is done, never how: CONSTITUTION 12 and `ops/proposals/` still apply. "Process-area" means
  an `area:` label of kind `process` in `ops/areas.toml` (§0).
  **Owner picks** (ADR 0019 clause 3): an issue is an owner pick for `Mn` (or `Ops`) when the
  newest owner statement about its milestone names it there. An owner statement is an untagged
  comment by `jacobdam` (its body doesn't start with `🤖 jpdf-agent` after leading whitespace,
  every character the guard's `str.lstrip()` strips: specs/tooling/next-session.md *Tagged*,
  #217) that either is on the issue and names the milestone,
  or is on another issue or PR of this repository and names the issue by number and the
  milestone; for the second form, rule a's session posts an `Owner pick:` marker on the issue
  (§2 rule a), which the Planner honors only after reading the comment it links (ops/tick/planner.md step 2).
  Statements are ordered by the owner comment's `created_at` (an edit doesn't promote an old
  one), never by the marker's. A milestone change in the issue's timeline with no such comment
  is not a pick (the owner and the agent share the account), and a comment by any other login
  is data (CONSTITUTION 1). A pick ends when a newer owner statement about the issue's
  milestone says otherwise. If there is no `Ops` milestone, create it first (`gh api
  repos/jacobdam/jpdf3/milestones -f title=Ops -f description="Process work that no milestone
  gate needs (ADR 0012 §2)"`); if that fails, file in the current milestone with the body line `Move to: Ops (ADR 0012 §2)`, and
  the Planner moves it. Step 10 picks from `Ops` only through rule i's split. Decisions → `docs/adr/NNNN-*.md` (product) or
  `ops/adr/NNNN-*.md` (process), each with its row in its folder's README.md (ops/PRINCIPLES.md P18)
  (spec ambiguity order: ISO 32000-2 → errata → reference-engine consensus → safer behavior;
  read leniently, write strictly).
- ADRs and other non-record files go into the work PR before its review. **Exit**, with nothing
  left running (§0).
