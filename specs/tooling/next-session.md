# cargo xtask next-session

Area: tooling
ISO 32000-2 clauses: none (project tooling)
Journeys: none (development tool; ops/adr/0011-session-types-and-scheduler.md §2, ops/TICK.md §2)
Status: implemented

## Behavior
`cargo xtask next-session [--from DIR]` decides what the session does (`--outcome noop` only
logs an outcome, Persistence), so sessions stop picking their own work from prose (ADR 0011
§2). Task 1a (#242) added precedence steps 1–5 (TICK rules a–f); task 1b part 1 (#273)
added steps 7 (rules g, h) and 10 (rule i) and the interim product-merge counter
(ADR 0011 §3); part 2 (#243) adds step 11 (Planner or idle), which
replaces the `legacy` exit, and reads the `Session:` records of ADR 0011 §3. Task 3 part 2
(#275) adds step 6 (Design: technical) and takes `needs-design` PRs out of step 3. Task 2 part 1 (#244) adds step 8's Planner triggers (a milestone with no plan, 7
days without a Planner run) and widens `records.txt` to 7 days. Task 2 part 2 (#288) adds the
work-mix budget of ADR 0011 §3: step 8's third term and step 10's product-first order. Task 6
part 1 (#249) adds step 8's Design: product terms (ops/tick/design-product.md) after the Planner's. Task 3
part 3 (#314) adds step 3's third term: an own design PR past its 24-hour window (ADR 0011 §7),
which TICK §1 checked by hand before. #373 counts that term's `ai-review` success from the
triage comment it links, so a record-only update doesn't restart the window. #372 adds the
owner's `/approve`, which ends that window early, and lets step 3's first term pick a design
PR that fails in its window. ADR 0015 task 1 (#440) adds step 11's rerun: on a day the Planner
already ran, `planner new-issues` for an issue filed after its newest run, at most 3 Planner
runs a UTC day. ADR 0018 task 2 (#481) adds the pick log (Persistence) and the idle brief's
waiting note. #638 (audit 0007) leaves Design: product records out of the work mix, adds step
5's nightly term and stops a nightly that failed only in its nightly job from counting as main
red (step 2, input 22). #679 (#667 ask 1) leaves a parked owner item out of step 1 until new owner
text (input 23). #680 (#667 ask 2) turns a third pick of the same owner item with nothing
changed into `worker owner-repeat` (input 24, the pick log's fifth field). #685 (ADR 0020 task
1, part 1 of 3 of #561) adds owner routes (input 25): an owner item whose work is filed as an
`owner-work` issue is picked through that issue (`owner-routed`) instead of on its own; #686
(part 2 of 3) adds PR routes, picked through step 3's own failing-PR test, now one function
both steps call; #687 (part 3 of 3) puts review bodies first in step 1, behind an older
unrouted owner comment on the same PR. #711 (#668 ask 2) adds `cargo xtask next-session
--outcome noop`, which runs no scheduler and appends the pick log's outcome line
(Persistence) for a session that changed nothing. #526 (part 2 of 3 of #508) adds step 8's
close term: an empty current milestone makes the Planner due for each stage of its close
(ops/tick/planner.md step 4), even after the day's Planner runs, once per event that can move a
stage. #859 (owner ruling on #840) gives the close itself to the owner: with a close notice
open the term reads no window and no owner command, and holds only for an issue of the
milestone closed since the notice (the Planner's re-check). ADR 0027 task 4 (#807) replaces step 10's order with the capacity split: the *work
records* (owner sessions included) classed by their issue's `area:` kind, the split read from
`[capacity]` in `ops/areas.toml`, the override, the product queue (`exit-path` first) and the Ops
queue, rule d's ops terms (step 4), the work mix over work records, and the pick log's sixth
field; it retires `pr-files.json` (input 18) and adds labels to `all-issues.json` (input 19).
#689 extends step 1's repeat-pick alarm to route picks (`owner-routed #N`, an issue or a PR).

- **Output.** Exit 0 and, on stdout, a first line (the **pick**) and a brief:
  - first line: `<type> <step> <reference>`, `audit due`, `retro due`, `planner due`,
    `planner`, `planner new-issues` or `idle`.
    Its first word is the session type: `worker`, `design-technical`, `audit`, `retro`,
    `planner`, `design` (Design: product, ops/tick/design-product.md), or `idle` (no session: exit at once).
    Steps and references:

    | Step | TICK rule | First line |
    |---|---|---|
    | 1 | a | `worker owner-routed #N` (an issue or a PR), `design-technical owner-routed #N`, `design owner-routed #N`, `owner-feed` (#694), `worker owner-comment <url>` (a review body), `worker owner-repeat <url>` or `worker owner-repeat #N` (a route, #689) (`worker owner-done #N` is gone since #695: closed owner issues are `owner-feed` items) |
    | 2 | b | `worker main-red run <databaseId>` |
    | 3 | c | `worker own-pr #N`, `worker scheduler-bug #N`, `worker design-window #N` (the lowest of every due design PR it lists, #896) |
    | 4 | d | `worker crash-security #N` |
    | 5 | e, f | `worker flaky #N`, `worker nightly #N`, `worker leftover-worktree <branch>` |
    | 6 | (§2 step 6, ops/tick/design-technical.md) | `design-technical needs-design #N` (a PR), `design-technical design-issue #N` |
    | 7 | g, h | `audit due`, `retro due` (the reason is on the `Rule:` line) |
    | 8 | j, k | `planner due` (the reason is on the `Rule:` line), then `design product v1`, `design product v1 #N`, `design product #N` |
    | 10 | i | `worker ready #N` |
    | 11 | j | `planner`, `planner new-issues` (ADR 0015), `idle` |

  - then a blank line and the brief: a `Rule:` line (the TICK letter, or `step 6`, which has
    none, and why this item was picked), a `Load:` list (the commands and files to read, one per line, `- ` first; with the session
    type file that *Session type files* below names, and last the lesson files that *Lesson
    files* names), and a
    `Notes:` list when there is something to note (each open agent PR on the owner's `/hold`
    and each one on an `owner/` branch, which step 3 doesn't pick; an active judge alarm;
    worktrees whose branch's PR is merged or closed, which can be removed; a due audit or
    retro that step 7 didn't pick because its PR is open, and a due Design: product term that
    step 8 didn't pick for the same reason; on an `idle` pick, the issues *waiting* for a Planner
    run (step 11); on a `planner`, `planner due` or `planner new-issues`
    pick, last, the work-mix reading, which the Planner copies into `ops/QUEUE.md`, ops/tick/planner.md).
- **Inputs.** It runs only read commands from the current directory (the main checkout or a
  worktree; its one write is the pick log, Persistence). Each
  has a file name; `--from DIR` reads that file from `DIR` instead and runs no command, so every
  pick can be tested offline:
  1. `feed.jsonl`: the stdout of `ops/driver/owner-issues.sh` (JSON lines, the owner feed).
     Every line needs a `body`, a string or `null` (an empty body); a line whose body is tagged
     (the term below) is dropped, since the script's jq `\s` keeps U+001C to U+001F while the
     guard strips them, so such a line is agent text (#217);
  2. `floor.txt`: the feed's `FLOOR` timestamp. Live, it is the value of the line
     `FLOOR="…"` in `ops/driver/owner-issues.sh` (one source; the file is protected);
  3. `owner-open.json`: `gh issue list --state open --author jacobdam --limit 1000 --json number,labels,comments`;
  4. `owner-closed.json`: `gh issue list --state closed --author jacobdam --search closed:>=<today − 14 days> --limit 1000 --json number,body,labels,comments` (`labels` since #695, ADR 0020 step 1.4; required, as on `owner-open.json`)
     (today is the UTC day from the system clock, as in `cargo xtask metrics`);
  5. `prs.json`: `gh pr list --author @me --state all --limit 200 --json number,state,isDraft,autoMergeRequest,createdAt,body,headRefName,headRefOid,labels,statusCheckRollup,mergeable,title` (`headRefOid` since #631; optional in a fixture);
  6. `issues.json`: `gh issue list --state open --limit 1000 --json number,title,labels`;
  7. `runs.json`: `gh run list --workflow ci.yml --branch main --limit 20 --json databaseId,status,conclusion,event,updatedAt`
     (`updatedAt` since #526, read only for a completed run with event `schedule` or
     `workflow_dispatch`, which needs it in `YYYY-MM-DDTHH:MM:SSZ` form, else exit 1);
  8. `worktrees.txt`: `git worktree list --porcelain`;
  9. `judge-alarm-since`: live, `ops/state/judge-alarm-since` (TICK rule b's local state file,
     the Unix time the alarm was raised). It is the only optional input: a missing file means
     no alarm;
  10. `now.txt`: Unix seconds; live, the system clock;
  11. `main-log.txt`: `git log --first-parent --no-renames --name-status --format=commit %H %ct %s origin/main`
      (the whole first-parent history; about 70 KB on 2026-11-23);
  12. `tags.txt`: `git for-each-ref --format=%(refname:short) %(creatordate:unix) refs/tags`;
  13. `milestones.json`: `gh api repos/jacobdam/jpdf3/milestones?state=open&per_page=100`;
  14. `blocked.json`: live, built from read commands: for each number in
      `gh issue list --label blocked --state all --search updated:>=<UTC day 7 days before now> --limit 100 --json number`,
      the array that `gh api repos/jacobdam/jpdf3/issues/<n>/events?per_page=100` prints, written
      as `[{"number":N,"events":[…]}, …]`;
  15. `records.txt`: session records (ADR 0011 §3), one line `<path>\t<line>` per line
      starting `- Session: ` of a journal file. Live: for `refs/remotes/origin/main` and, for
      each open agent PR in `prs.json`, `refs/remotes/origin/<headRefName>`,
      `git -c core.quotePath=true ls-tree -r --full-tree <ref> -- ops/journal/<day>/ …` with one
      `<day>` for today and each of the 6 days before it (today: the UTC day of the same clock
      reading as `now.txt`; `--full-tree` so the path is from the repository root wherever the
      command runs), then `git cat-file blob <id>` for each regular
      file (mode `100644`) listed whose path is `ops/journal/<day>/<name>.md` for one of those days, with a plain
      `<name>` (no `/`, not C-quoted: git quotes any unusual byte), each blob id and path once,
      so everything listed parses below. A blob that can't be read as text (not UTF-8, over the
      output cap, a failed `cat-file`) is skipped: its records are missed, which costs at most one
      more Planner run that day, never a stopped scheduler. The refs are what the
      session's last `git fetch` brought (TICK §1); a ref that doesn't exist (a PR branch pushed
      after that fetch) is a failed command, exit 2.
  16. `queue.md`: `ops/QUEUE.md` on origin/main (the Planner's plan, ops/tick/planner.md). Live:
      `git ls-tree --full-tree refs/remotes/origin/main -- ops/QUEUE.md`; a failed command is
      exit 2. When it lists a regular file (`100644 blob <id>\tops/QUEUE.md`),
      `git cat-file blob <id>`. Optional, like `judge-alarm-since`: no such file on main, or a
      blob that can't be read as text (a failed `cat-file`, not UTF-8, over the output cap),
      means no plan, never a stopped scheduler (the Planner rewrites the file). With `--from`,
      a missing file means no plan; a file that isn't UTF-8 is exit 1 (a broken fixture).
  17. `holds.json`: `gh pr list --author @me --state open --limit 200 --json number,comments`
      (the conversation comments of each open PR, for the owner's `/hold`, #295).
  18. (retired by #807: `pr-files.json`, the changed files of each PR for the interim work mix;
      a file of that name in a `--from` directory is ignored);
  19. `all-issues.json`: `gh issue list --state all --limit 1000 --json
      number,milestone,closedAt,labels` (every issue, closed ones included: the milestone and
      labels for the work records and the work mix, ADR 0027 clauses 2 and 8; `closedAt`, `null`
      or `YYYY-MM-DDTHH:MM:SSZ` and required in every entry, for step 8's close term, #526);
  20. `areas.toml`: live, `ops/areas.toml` in the current directory (the main checkout), as
      `cargo xtask issue-lint` reads it: each `area:` label's kind (product or process) and the
      `[capacity]` table (`product`, `ops`, `window`; ADR 0027 clause 1), which is required.
  21. `design-ready.json`: live, built from read commands: for each open agent PR in `prs.json`
      labeled `design`, the `ready_for_review` events of
      `gh api --paginate --slurp repos/jacobdam/jpdf3/issues/<n>/timeline?per_page=100` (every
      page; other events are dropped, and each kept one only as `event` and `created_at`, which
      must be `YYYY-MM-DDTHH:MM:SSZ`), written as `[{"number":N,"events":[…]}, …]` (#314). With
      no such PR it is `[]` and no command runs. Each entry also has `"pushes":[{"at":T,
      "record":B}, …]` (#631), newest first, from
      `gh api --paginate --slurp repos/jacobdam/jpdf3/activity?ref=refs/heads/<branch>&per_page=100`:
      GitHub's `timestamp` of each push to the head branch (set by GitHub when the push arrives,
      not by the pusher, unlike a commit date) and whether every first-parent commit in its
      `before..after` (`git rev-list --first-parent --parents`) is a record change: a commit
      whose `git diff-tree --no-renames -r --name-status` against its parent, or, for a merge of
      two parents whose second parent is on `refs/remotes/origin/main` (`git merge-base
      --is-ancestor`; a merge of any other commit is never a record change, since
      `--first-parent` doesn't list what it brings in, #631 R1.1), against `git merge-tree
      --write-tree` of them (what `--remerge-diff` shows), changes only files under `ops/journal/` and adds or edits (`A`, `M`) `.md` files
      directly under `ops/lessons/pending/` other than its `README.md` that are not on
      origin/main (ops/tick/review.md's record commit; C-quoted paths never count). A
      conflicted re-merge, three or more parents or any git error is not a record change. The
      entries must chain: the newest `after` is the fetched `refs/remotes/origin/<branch>`
      (missing: exit 2, as for `records.txt`), which must equal the PR's `headRefOid` in
      `prs.json` when that field is there (live it always is; a stale fetch leaves the pushes
      unknown, #631 R1.4), each `before` the next older `after`, the oldest a
      `branch_creation` (never a record change) and every other a `push`; otherwise (a gap, a
      force push, a branch name outside `[A-Za-z0-9/._-]`) the member is left out and the PR's
      pushes are unknown.
  22. `nightly-jobs.json`: live, only when step 2's run (below) is a nightly, event `schedule` or
      `workflow_dispatch`, with conclusion `failure` (#638): the object
      `{"run":R,"annotations":A}`, where R is the stdout of
      `gh run view <databaseId> --json databaseId,jobs` and A, when R's jobs hold exactly one
      named `project-nightly` and it concluded `failure`, the stdout of
      `gh api repos/jacobdam/jpdf3/check-runs/<that job's databaseId>/annotations?per_page=100`
      (a job's id is its check run's), else `[]`. Both are inserted as text, so broken output
      fails to parse (exit 1). Otherwise no command runs and there is no such input. With `--from`, a missing file is no input, which step 2 reads as
      red (fail closed, the behavior before #638); a file there is read only in that case.
  23. `parked.json` (#679): live, built from read commands after inputs 1, 5 and 6: for each
      *park candidate* (step 1's parked term below: the number of each feed comment one of whose
      subjects carries `owner-todo` or `blocked`, and each such subject; each number once), the
      timeline of `gh api --paginate --slurp repos/jacobdam/jpdf3/issues/<n>/timeline?per_page=100`
      (every page), trimmed to its `labeled` events of `owner-todo` or `blocked` and the
      `commented` events whose `user.login` is `jacobdam` and whose body starts
      `🤖 jpdf-agent picked up <token>`, rebuilt as that line alone (`<token>` up to the first
      whitespace, kept only when it is printable ASCII without `"` or `\`), each `created_at`
      checked to be `YYYY-MM-DDTHH:MM:SSZ`, written as `[{"number":N,"events":[…]}, …]`.
      With no candidate it is `[]` and no command runs; when input 1, 5 or 6 doesn't parse it
      is `[]` too, so the step that reads that input reports the error as before. Required with
      `--from`; there, events other than `labeled` and `commented` are ignored, and a
      `commented` event counts only with `user.login` `jacobdam`. Live, a failed call is exit 2
      and a page or kept event that doesn't parse is exit 1.
  24. `picks.tsv` (#680): live, the newest part of the pick log (Persistence) in the main
      checkout: its last 65 536 bytes, from the first line that starts inside them (the whole
      file when it is smaller), bytes that aren't UTF-8 read as U+FFFD. Optional and
      best-effort, like the log itself: a missing file is no history, and a failure to find the
      checkout or read the file prints `xtask: next-session: warning: pick log not read:
      <reason>` and is no history, never exit 1 or 2. With `--from`, optional too; a file that
      isn't UTF-8 is exit 1 (a broken fixture). It is read before this run's own line is
      written.
  25. `owner-work.json` (#685, ADR 0020): `gh issue list --state open --label owner-work
      --limit 1000 --json number,author,body,labels`, the open issues that may be *routes*
      (step 1). Each entry needs a number `number`, `author` null or an object with a string
      `login`, a string `body` and `labels`; anything else is exit 1. Required with `--from`.
      A closed issue is not in it, so a route that closes or merges stops routing its item.

  `issues.json` (input 6) also reads `body`, `milestone` and `createdAt` (step 11's rerun,
  ADR 0015):
  `gh issue list --state open --limit 1000 --json number,title,labels,body,milestone,createdAt`.

  Nothing is written to GitHub or git. The one file write is a live run's line in the pick
  log (Persistence); `--from` writes nothing.
- **Common terms.**
  - *Tagged:* text whose body starts, after leading whitespace, with `🤖 jpdf-agent` (agent
    text; CONSTITUTION 1). Leading whitespace is every character Python's `str.isspace()` is
    true for (Unicode `White_Space` plus U+001C to U+001F), the set the guard's `str.lstrip()`
    strips before its tag check (`xtask/src/tag.rs`, #217): a body the guard let the agent post
    is tagged here, whatever it starts with. An owner reply is a comment by `jacobdam` (the
    shared account).
  - *Skip labels:* `owner-todo` (the owner's turn), `blocked`, `deferred`. A `deferred`
    issue carries an `Undefer when:` condition in the comment that set the label, and the
    Planner lifts it when the condition holds (ops/tick/record.md and ops/tick/planner.md step 1a, #461); the
    scheduler doesn't read the condition and keeps skipping the label until it is removed.
  - *Agent PRs:* the entries of `prs.json` whose body is tagged. `--author @me` is the shared
    account, so untagged PRs there are the owner's and are ignored everywhere below.
  - *Linked issue* of a PR: the first `Closes #N` in its body with digits after the `#` (a
    quoted `Closes #<issue>` is skipped; ops/tick/worker.md step 4). Work records, briefs,
    type files, subjects, step 7's slot rule and the labels of a PR's issue read it.
  - *Links* (#906): a PR links issue `N` when any `Closes #N` in its body, read as *Linked
    issue* reads the first, names `N`: a PR closing several issues (PR #903: `Closes #865`,
    `Closes #857`, `Closes #901`, one per line) links each. The in-flight test, the route tests
    (a route linked by an open PR, a PR route by its route issue) and the closed owner issue
    test of step 1 read it.
  - *In flight:* an issue is in flight when an open agent PR links it (*Links*).
  - *Needs design:* an open agent PR labeled `needs-design` (exact name): escalated to a
    design session (ops/tick/review.md step 6). It is a draft with `ai-review` failure on purpose, so it is
    failing too; step 6 picks it, never step 3.
  - *Work record* (ADR 0027 clause 2, #807): a `records.txt` line whose text after
    `- Session: `, split on whitespace, is exactly three words: the first `worker` or `qc`, the
    second anything but `design-window` (a merge step), the last `#<digits>` or a URL that
    starts `https://github.com/jacobdam/jpdf3/issues/` or `…/pull/` followed by one or more
    digits and then the end or a `#` (an owner comment's URL, as `worker owner-comment` records
    name it), at most 19 digits. The number is a PR when `prs.json` (any state) lists it, and the
    record then names the issue that PR's first `Closes #N` links (*Linked issue*); else it
    names that issue. Owner instructions (`worker owner-…`) are work records; Design, Planner,
    audit, retro and owner-feed records, `worker main-red`, `worker leftover-worktree`, an
    interactive session's `none (…)` and anything else are not. The record's *side* is the kind
    in `areas.toml` of the named issue's one `area:<name>` label (exact; read from
    `all-issues.json`, so an issue closed since counts): *product* or *Ops* (kind `process`).
    A record whose issue isn't in `all-issues.json`, has no listed `area:` label or more than
    one, or whose PR links no issue is left out. The lines are ordered by path (a journal file's
    name starts with its UTC time; lines of one file keep their order), each (path, text) pair
    once (the same file on two refs).
  - *Split* (ADR 0027 clause 1): over the newest `window` work records (`n` of them, at most
    `window`; `o` on the Ops side), `Ops` is due when `o × (product + ops) < n × ops`, with
    `areas.toml`'s `[capacity]` values (today 3, 1 and 12: due at `o` ≤ 2 of 12, not at 3; at
    `n` = 3, due at `o` = 0 and not at 1; never at `n` = 0).
  - *Work mix* (ADR 0011 §3 as ADR 0027 clause 8 reads it): of the newest 20 work records,
    those on the product side whose issue's milestone in `all-issues.json` is the current
    milestone (exact title) are *milestone work*. Fewer than 20 work records (in the 7 days
    that `records.txt` covers), or no current milestone (step 10's): *not measured*, never below
    the budget. The work mix is *below the budget* when `counted × 100 < 70 × 20` (13 or fewer
    of 20; 14 meets it). It makes step 8's Planner term due and orders nothing in step 10. The
    *reading* is a `Notes:` line: `work mix: <c> of the last 20 work records on milestone work
    (<c × 5>%; budget 70%)`, `work mix: not measured (<n> of the 20 work records it needs)` or
    `work mix: not measured (no current milestone)`.
  - *Product issue* and *process issue* (step 10): an issue with exactly one label
    `area:<name>` (exact) of an area listed in `areas.toml`, of kind `product` or `process`.
  - *Ops rank* (ADR 0027 clause 4): an issue with exactly one of `ops-tier:1`, `ops-tier:2`,
    `ops-tier:3` and `ops-security` has rank 0 when it is `ops-security` with exactly the one
    `ops-sev:*` label `ops-sev:high`, 1 for `ops-tier:1`, 2 for `ops-tier:2`, and no rank
    otherwise (`ops-tier:3`, any other `ops-sev:*` set, or not exactly one of the four).
  - *Failing* open PR: a head check run whose conclusion is `FAILURE`, `TIMED_OUT`,
    `STARTUP_FAILURE`, `ACTION_REQUIRED` or `CANCELLED`, or a status context in state `FAILURE`
    or `ERROR`, or no `ai-review` status context in state `SUCCESS` on the head (unreviewed, as a
    session that died before review leaves it, or reviewed and failed), or `mergeable`
    `CONFLICTING` (a merge conflict with its base: auto-merge can never land it, #270).
    `MERGEABLE` and `UNKNOWN` (GitHub computes mergeability lazily, so a fresh push or base
    change reads `UNKNOWN` for a while) don't count; a conflict that `UNKNOWN` hides is seen by
    a later run.
- **Precedence** (first match wins; within a step, the order given):
  1. **Owner instructions** (rule a, §0 of TICK):
     - **review bodies first** (#687, ADR 0020 invariant 5 and step 1.1). The *pending
       comments* are the feed comments the owner comment term below admits (from the floor, not
       held by an open PR's body, not a counted `/approve`, not routed, not parked), in its
       order: oldest `created_at` first, then by URL. When one of them is a review body (its URL
       contains `#pullrequestreview-`), the first such is the *review*, and its PR `<n>` is its
       URL's number (`…/pull/<n>#…`, plain ASCII digits). The review's *subjects* are `<n>` and
       the issue the agent PR numbered `<n>` in `prs.json` links (*Linked issue*; the parked
       term's subjects). The first pending comment whose URL's number is a subject goes first →
       `worker owner-comment <url>`. That is the review itself unless an older pending comment
       sits on the same PR (a comment or inline review comment on `/pull/<n>`, or one on the
       issue it links); then that older comment is picked instead, with a `Notes:` line `owner
       item <review> waits behind the older <url> on PR #<n> (ADR 0020 invariant 5): a review is
       worked only after the older owner text on its PR`, so no review is worked before an
       older correction on its PR is read (#694: that older comment is the owner feed's,
       below, picked at once with every other unrouted item). A comment on another PR or issue, or a newer one,
       doesn't hold the review back, and the review comes before every route, owner issue and
       older comment elsewhere. That includes a pending owner issue the review's PR closes: an
       owner issue's feed line has no time, so it can't be older, and the review's session
       reads that issue as its PR's linked issue anyway. The review's pick is an owner-comment
       pick: the repeat-pick alarm below applies to it, and not to the owner feed's. A review body is never routed (the next term), so a review on a failing
       routed PR is picked, not the route. A review URL whose number doesn't parse (no feed
       review has one) has no subjects and is picked itself. Load: the URL and `gh pr list
       --state all --search "<id> in:body"`, as the owner comment term's;
     - **an owner item's route** (#685, ADR 0020 invariants 1 and 3). A *pending owner issue* is
       a feed line of kind `issue` with `is_pr` false, no `done:` reply for its URL and no skip
       label (the first term below, without its in-flight test); a *routable comment* is a
       feed comment created at or after the floor whose URL is not an `/approve` step 3's
       window term acts on and does not contain `#pullrequestreview-` (a review body keeps its
       own pick). An entry of input 25 is a *route* when its `author.login` is `jacobdam`, it
       carries the label `owner-work` (exact), and either its body is tagged and has a line
       that, after leading whitespace, starts `Owner instruction: <URL>` with `<URL>` a
       routable comment's URL followed by whitespace or the end (each such line routes that
       comment), or its body is untagged and its number is a pending owner issue (it routes
       itself). Nothing else routes: a stranger's or authorless entry, one without the label,
       an untagged entry's lines, a URL with a digit or other text after it, a line that
       starts with other text, a URL that is no routable comment (a stranger's or handled
       comment, neither in the feed; a pre-floor one; a review body; an owner issue's URL,
       since an owner issue routes only by its own label). An item a route routes is *routed*:
       the per-item terms below leave it out, and each routed item gets a `Notes:` line `owner
       item <url> is routed by #<n> (owner-work, ADR 0020): rule a's per-item picks leave it
       out while the route is open` (an owner issue's item is its issue URL). A route is
       picked when it carries no skip label, no open agent PR links it (*Links*), and
       no item the terms below would pick *sits on* it: an owner issue numbered `<n>`, or a
       comment whose URL has `/issues/<n>` or `/pull/<n>` followed by a non-digit or the end
       (so a comment on #520 or #5 doesn't sit on #52). Such an item may change the work, so
       the item is picked first, by its own term; a suspended route therefore always leaves a
       pick. Lowest number first → `worker owner-routed #<n>`, `design-technical
       owner-routed #<n>` when it also carries `design`, or `design owner-routed #<n>` when it
       carries `design-product` (Design: product); Load: `gh issue view <n> --comments`, each
       routed item's URL, `gh pr list --state all --search '"Closes #<n>" in:body'`. A route
       that waits (a skip label, or an open PR linking it) keeps its items routed, so nothing
       in step 1 picks them; a linking PR is a PR route (below). This term comes after the
       review bodies (#687). A route's pick, issue or PR, is an item pick for the repeat-pick
       alarm below (#689);
     - **PR routes**, in the same term (#686, ADR 0020 invariant 3). An open PR of `prs.json`
       (an agent PR: tagged, by the owner account) is a *PR route* when its body has a line
       `Owner instruction: <URL>` naming a routable comment, as a route issue's line does (each
       such line routes that comment, so the comment is routed and gets a `Notes:` line `owner
       item <url> is routed by PR #<n> (its body's Owner instruction: line, ADR 0020): rule a's
       per-item picks leave it out while the PR is open`), or when it links (*Links*) an
       open route issue (that route's work). A PR route is picked only when step 3's
       failing-own-PR test (step 3's first term, one function both steps call, so the two can't
       drift) would pick it, and no item the terms below would pick sits on the PR's number or
       on a route issue it links (*Links*). A PR route that the test doesn't pick (green, held, on an
       `owner/` branch, `needs-design`, a skip label on it or on its linked issue) keeps its
       items routed, so nothing picks them, as a waiting route issue does. Route issues and PR
       routes together, lowest number first → `worker owner-routed #<n>` for a PR; Load: step
       3's list for the PR (`gh pr view <n> --comments`, `gh pr checks <n>`, its linked
       issue's `gh issue view`), then each item its lines route, then for each route issue it
       links, `gh issue view` of that issue (once: none when it is the linked issue) and its
       items not listed yet (#686 R1.6, #906). A PR that names an item any
       other way (not on such a line) keeps the in-flight tests of the two terms below;
     - *unrouted owner issues* (#694: no pick of their own any more; the owner feed term below
       lists them): an owner issue (a feed line of kind `issue` with `is_pr` false; an owner PR is the
       owner's own work, and owner comments on it come as comment lines) that has no owner reply starting with
       `🤖 jpdf-agent done: <the issue's URL>` (exact URL, followed by whitespace or the end),
       carries no skip label, and isn't linked by an open PR that isn't failing, is held or
       needs design (step 3; that PR is already doing it, or waits for the owner's `/release` or
       a design session, step 6; a failing one is picked here, so rule a outranks rule c for it),
       and isn't routed (the term above). Lowest number first. `owner-open.json` supplies the replies and labels; an issue missing
       from it counts as pending with no labels;
     - *unrouted owner comments* (#694: no pick of their own any more; the owner feed term
       below lists them): an owner comment (feed kinds `comment`, `review_comment`, `review`;
       any pending review body is taken by the first term, so this term holds the others)
       created at or after
       the floor (earlier ones need no reply, TICK §0), whose URL appears in no open PR body
       that isn't failing, is held or needs design, and that isn't the `url` of an owner
       `/approve` step 3's window term counts for a due PR, listed or past its cap (#372, PR #376 R1.1, #896: else rule a would
       pick it first every run; the design-window session posts both replies), that isn't
       routed (the first term), and that is not *parked* (#667 ask 1, #679). Oldest `created_at` first, then by URL. *Parked:* the
       comment's URL is `https://github.com/jacobdam/jpdf3/issues/<n>#…` or `…/pull/<n>#…`;
       input 23 holds, for `<n>`, an owner-account reply whose body starts `🤖 jpdf-agent picked
       up <its URL>` (exact, followed by whitespace or the end: a session took it); one of its
       *subjects*, `<n>` and the issue that an agent PR numbered `<n>` links (*Linked issue*),
       carries `owner-todo` or `blocked` now (an open issue's labels in `issues.json`, else an
       open agent PR's in `prs.json`), and the newest `labeled` event in input 23 of a label it
       carries is later, to the second, than the comment's newest `picked up` reply (the picking
       session parked it, not a label that was already there: a session that dies after the
       pick-up leaves the item to rule a); and no feed comment whose own subjects include that
       subject has a `created_at` at or after that event. The comment itself is such a feed
       comment, so it is parked only when that label was added after it; any later owner comment
       on the issue, or on a PR that links it, brings every item there back. GitHub writes no
       `labeled` event when a carried label is added again, so a session that ends waiting on
       the owner while the label is already on removes it and adds it again (TICK §2 rule a). So
       an item whose session ended "waiting on owner" (TICK §0: it adds `owner-todo`, or
       `blocked`) waits for the owner instead of being picked by every session (#510's 25
       records-only PRs on 2026-11-29). A label already on the subject when the item was picked
       up (a design PR's window `owner-todo`, ops/tick/design-technical.md step 5; an answered Design question's)
       parks nothing until it is added again. Each parked comment at or after the floor, other
       than an approval step 3 takes, gets a `Notes:` line `owner item <url> left out of rule a:
       #<s> was labeled <label> at <time>, after the item and its picked up reply, with no owner
       text since; new owner text on #<s> or its PR brings it back (#667)`. Removing the label
       (the owner's part done, TICK §0) also brings it back;
     - **the owner feed** (#694, ADR 0020 step 1.3 and invariant 2): when an unrouted owner
       issue or comment exists (the two terms above) → `owner-feed`, when any of these holds,
       in this order (the first gives the `Notes:` line `owner feed: <reason> (ADR 0020 step
       1.3)`): an unrouted item *suspends* a route (a route issue or PR route above that would
       be picked if no item sat on it: no skip label and no linking PR for an issue, step 3's
       test for a PR; "an item suspends a route's pick, so it is picked at once"); an unrouted
       owner issue exists (its feed line has no time; "an owner issue is pending (its feed line
       has no time), so it is picked at once"); the newest unrouted comment's `created_at` is
       at or before now − 600 s (the quiet period: "the newest item is at least 10 minutes old
       (the quiet period)"); the oldest one's is at or before now − 3600 s (the trickle bound:
       "the oldest item is at least 60 minutes old (the trickle bound)"). Times compare as text
       in GitHub's `YYYY-MM-DDTHH:MM:SSZ` form, as the floor does, so a `created_at` after now
       (clock skew) is not old. The review-body term's older comment (above) is picked here
       too, at once, with the note `owner feed: <url> suspends the review's pick, so it is
       picked at once (ADR 0020 step 1.3)`. Otherwise nothing in step 1 is picked for them, and
       each unrouted comment, at most 25 in step 1's order, gets `Notes:` line `owner item <url>
       (created <at>) waits for the owner feed's quiet period: picked once the newest unrouted
       item is 10 minutes old or the oldest 60 (ADR 0020 step 1.3)`, and beyond 25 one line
       `owner feed: <k> more unrouted owner items wait for the quiet period too`; an item on a route that is not picked anyway (a skip
       label, a linking PR, a green or parked PR route) waits so too. Rule: `a (the owner feed:
       leave every listed owner item handled or routed, oldest first: ADR 0020 step 1.3;
       ops/tick/owner-feed.md)`. Load: the unrouted owner issues' URLs (`https://github.com/jacobdam/jpdf3/issues/<n>`,
       lowest number first: no time, so none is newer), then the unrouted comments' URLs in
       the order above, never a review body, at most 25 in all, then `ops/tick/owner-feed.md (the
       owner feed session)`; beyond 25, the note `owner feed: <k> more unrouted owner items
       wait for the next owner-feed pick (at most 25 per brief, ADR 0020 step 1.3)`. The pick
       names no single item, so it has no state and the repeat-pick alarm never applies to it
       (Limits);
     - **the repeat-pick alarm** (#667 ask 2, #680), applied to the pick the terms above
       make (#694: the review body's `owner-comment <url>`, as `owner-issue #N` and the
       comment's `owner-comment <url>` were before #694; #689: a route's `<type> owner-routed
       #N`, `<type>` `worker`, `design-technical` or `design`; never `owner-feed` or
       `owner-done`). The pick's *item* is
       `#N` or `<url>`; its *state* is FNV-1a 64 (16 lowercase hex digits) of a text that lists
       the item, then the labels (sorted) of each of its subjects (step 1's parked term: `N`,
       or for a URL its number, and the *Linked issue* of an agent PR with that number, which for a
       PR route `#N` is the issue it closes, #689; `-` for one
       `issues.json` doesn't list), then, for each agent PR in `prs.json` of any state that is
       a subject, whose *Linked issue* is one, or (for a URL) names the URL in its body, the PR's number and the
       FNV-1a 64 of its whole parsed object but `mergeable`, which GitHub recomputes lazily
       after main moves (state, draft, auto-merge, labels, body, title, check rollup; `title` joined
       the object with ADR 0028, so each such state changed once then, and a title edit is a
       change), then each feed line on a subject (an owner issue line, or a
       comment whose own subjects meet the item's), sorted. Every such pick gets a `Notes:`
       line `owner item <item> has state <state>, logged with this pick: …` and logs the state
       as the pick log's fifth field. When the two newest exit-0 lines of input 24 (lines with
       exit 1 or 2 are skipped: no session worked a pick; outcome lines, #711, are no exit-0
       lines either) are both well-formed five-field lines
       whose first line is this pick (`owner-issue` or `owner-comment` of this item, or
       `owner-routed` of it in any of its three types, not `owner-repeat`) and whose state is this state, and no `owner-repeat` line of this item
       with this state is anywhere in input 24 (the alarm fires once per item and state), the
       pick becomes `worker owner-repeat
       <item>` with Rule `a (the same owner item picked twice before with nothing changed: …)`,
       its Load list plus `ops/TICK.md §2 rule a (a repeated pick)`, and, instead of the state
       note, `owner item <item> was picked at <t1> and at <t2> with the same state <state> …`.
       Any other exit-0 line among the two (another pick, an older four-field line, a bad time
       or state) means no alarm. The session posts one tagged note and adds `owner-todo` (TICK
       §2 rule a), which takes the item out of rule a: an owner issue by its skip label, an
       owner comment by the parked term (a `labeled` event after its picked up reply) when the
       label is on an open issue or open agent PR among its subjects, a route issue by its
       skip label, and a PR route by the skip label on the issue it closes (or on the PR when
       it closes none), which stops step 3's test (#689). Where it parks nothing (a
       subject closed, or an owner PR, which `prs.json` leaves out), or once the owner takes the
       label off with no comment (the state is the alarmed one again), the item is picked as
       before #680 and no second note is posted until its state changes; an alarm session that
       dies before posting leaves the same. So an unchanged item costs two sessions before the
       owner is asked, once per state, instead of #510's 25, unless the alarm session dies
       before posting: then the owner is not asked until the state changes (the log can't tell
       a dead alarm from one whose label parked nothing);
     - *closed owner issues* (#695, ADR 0020 step 1.4; no pick of their own: `worker
       owner-done #N` is gone): a closed owner issue in `owner-closed.json`, untagged, labeled
       `owner-work` (an owner issue routed by its own label, invariant 1) or with an owner reply
       starting `🤖 jpdf-agent picked up <its URL>` (a legacy pick-up, before routes), and with
       none starting `🤖 jpdf-agent done: <its URL>` (both exact, as above; a reply for a
       comment on the issue doesn't count), is an unrouted item of the owner feed term above:
       it has no time, so it is picked at once, after the open owner issues' reason (`owner
       feed: a closed owner issue has no done: reply (it has no time), so it is picked at once
       (ADR 0020 step 1.3)`), and its URL is listed with the open owner issues, lowest number
       first. Each gets a `Notes:` line `owner issue #<n> is closed with no done: reply
       (owner-work or a picked up reply): the owner feed posts its done: (ADR 0020 step 1.4)`.
       One that an open PR links (*Links*), green or failing, is left out: its done:
       waits for that PR's merge (TICK §0), and a failing one is step 3's (#695 R1.3). A PR
       that stays open (parked, held, `needs-design`) past the issue's 14 days in
       `owner-closed.json` leaves that done: unasked, a known gap (#695 R2.1; the legacy
       `owner-done` term asked it whatever the PR's state, and a closed owner issue with an
       open PR still waiting on it is rare). Its skip
       labels are not read, a decision of #695 (R1.4) beside ADR 0020 invariant 1's skip-label
       term for open items: a closed issue is not worked, only answered, so the label's "not
       now" has nothing left to stop, and a label left on a closed issue (an `owner-todo` a
       session added while it waited, which nobody removes after the close) would otherwise hide
       the owed done: until the 14 days pass, as the `owner-done` term before it never did. A
       review body still goes first (the first term), and so does a route: a closed item sits on
       no route, so it never suspends one. An issue in both lists (closed between the feed's
       fetch and `owner-closed.json`'s) is listed once.
  2. **Main red** (rule b): of the runs in `runs.json` with `status` `completed` and an event
     other than `pull_request`, the one with the largest `databaseId` (the newest; list order
     isn't trusted) has conclusion `failure`, `timed_out` or `startup_failure`. A newer run
     still in progress doesn't hide it. Exception (#638, audit 0007 AC.108):
     when that run is a nightly (`schedule` or `workflow_dispatch`) with conclusion `failure`
     and input 22 shows it failed only on its findings, main is not red. That holds when
     exactly one job is named `judge-verdict` and it concluded `success`; exactly one job is
     named `project-nightly`, it concluded `failure`, and its annotations hold one with
     `annotation_level` `failure` and `message` exactly `Process completed with exit code 4.`
     and none with level `failure` whose message starts `Process completed with exit code `
     otherwise; and every other job concluded `success` or `skipped`. Exit 4 is the nightly's
     code for a failed limits case and nothing else (specs/tooling/nightly.md item 10: a tool
     failure is 1 and infrastructure 75, and either wins over 4), and each failed case is filed
     as a `crash` or `bug` issue (item 16) that step 4 or step 5 picks; the verdict doesn't
     wait for `project-nightly` (.github/workflows/ci.yml). The brief then notes `nightly run
     <id> failed only in project-nightly, with exit 4 (a failed limits case; judge-verdict
     passed): not main red; its findings are filed as issues (steps 4 and 5)`. Anything else
     is red: no jobs input; the verdict missing, doubled or not `success`; `project-nightly`
     missing, doubled or ending other than `failure`; exit 1, 75, no exit annotation, or 4
     next to another code; another job failing, cancelled or with an empty conclusion. An
     input about another run, or one that doesn't parse (not an object; `run`, its
     `databaseId` or `jobs`, or `annotations` missing; a job without a string `name` and
     `conclusion`, a `project-nightly` job without a number `databaseId`; an annotation
     without a string `annotation_level` and `message`), is exit 1. A nightly that a newer
     green push run follows is hidden, as any red run is. Skipped while the judge-alarm file exists (rule b: the alarm is already
     raised; the session continues with other work); the brief notes the alarm instead.
  3. **Own PRs and the scheduler** (rule c, and ADR 0011 §2 Failure):
     - (the *failing-own-PR test*, shared with step 1's PR routes, #686) an open PR in
       `prs.json` that is failing, where neither the PR nor its linked issue
       carries a skip label, that doesn't need design (step 6's), and that is not *held*. For a
       PR labeled `design` (exact) that isn't a draft, the linked issue's `owner-todo` doesn't
       count (only `blocked` and `deferred` do, as in the window term below): the issue carries
       it while the window runs, so without this a design PR that conflicts or loses its
       review in its window was picked by no step (#372, the #347/#359 deadlock). A draft
       design PR keeps the full rule (a design question or an escalation is the owner's turn). Lowest number first. A PR is held when,
       of its comments in `holds.json` that are an owner command, the newest (largest
       `createdAt`; on a tie, the later in the list) is a hold. An owner command (one reader,
       `owner_command`, for `/hold`, `/release` and `/approve`; #630, audit 0007 AS.1) is a
       comment with author `jacobdam`, a body that doesn't contain the tag (ASCII case; Actions'
       `contains` ignores case) and whose first word is `/hold`, `/release` or `/approve` in
       any ASCII case, exactly: the word runs from the body's first character to the first
       ASCII whitespace (space, tab, LF, FF, CR; not U+000B, which Rust's
       `is_ascii_whitespace` leaves out) or the end. So `/Hold` and `/HOLD now` hold,
       `/RELEASE` releases, and `/holdx`, `/hold,`, `/release-notes look wrong`, `/approved`
       and ` /hold` are no command, never a release. ops/proposals/owner-command-word.md
       makes `.github/workflows/owner-commands.yml` read the same; until the owner applies it,
       the workflow releases on `/Hold` and `/release-notes` and holds on `/holdx`, and this
       rule reads those as the owner meant them, not as the workflow acted.
       ops/tick/record.md: nothing moves until
       `/release`, so a session picked for it could do nothing, and every later session would
       get the same pick (#295). The brief notes each held open agent PR
       (`PR #N is on the owner's /hold (no /release after it): step 3 doesn't pick it`), lowest
       number first. A held PR still links its issue (in flight), and step 1 treats it like a
       PR that isn't failing: its owner issue or comment waits for the `/release` too. The
       same goes for an open PR whose head branch starts with `owner/` (case and position
       exact): AUTOMATION.md §6.1's branch for the owner's own protected change. The owner
       signs its commits, posts its `ai-review` and merges it, so a session can't push to it
       and has nothing to do; its body is tagged when the owner's interactive session wrote
       it, so it is in `prs.json` (#298: PRs #290 and #291 link their issues with `Refs`, so
       the linked-issue skip missed them). The brief notes each one (`PR #N is the owner's
       own change (an owner/ branch, AUTOMATION.md §6.1): step 3 doesn't pick it`, without
       the branch name), lowest number first, after the held ones; a PR that is both gets
       both notes;
     - an open issue labeled `bug` whose title starts with `next-session: `, with no skip
       label and not in flight;
     - an open agent PR labeled `design` (exact name: a design ADR PR, ops/tick/design-technical.md step 5, or a
       later `docs/PRODUCT.md` change, ops/tick/design-product.md step 6; v1 never carries it) whose 24-hour
       window has passed (ADR 0011 §7, #314): not a draft (`isDraft` false), auto-merge off
       (`autoMergeRequest` null), not failing (so `ai-review` success is on its head and it has
       no conflict), not held, not on an `owner/` branch, and with no skip label on the PR. Its
       linked issue's `owner-todo` doesn't stop it (the issue carries it while the window runs,
       and this session removes it), but `blocked` or `deferred` there does (the safe side:
       a session or the owner parked the work). The window *has passed* when every one of these
       times is at or before `now − 86 400` (so at exactly 24 hours it has passed): the PR marked
       ready (the newest `created_at` of its `ready_for_review` events in `design-ready.json`,
       or its `createdAt` when it has none: it was created ready); the newest `ai-review` status
       context in state `SUCCESS` in its `statusCheckRollup` (by `startedAt`), counted from the
       triage comment its `targetUrl` names when that is one of this PR's comments in
       `holds.json` with author `jacobdam` and a body starting `🤖 jpdf-agent **AI review
       triage` (that comment's `createdAt`, #373) and the PR's `pushes` in `design-ready.json`
       are known with every push whose `at` is at or after that `createdAt` a record change
       (#631: a push in the triage's second counts as after it), else from its own
       `startedAt`; and, when the
       newest of its owner commands in `holds.json` (the hold rule above) is a release,
       that command's `createdAt`. The window also ends early by the owner's `/approve`
       (#372): an owner command (the hold rule's reader) whose first word is `/approve` (so
       `/approved`, `ok /approve` and ` /approve` are not). It counts when it is
       the newest of the PR's owner commands counted together with the approvals (largest
       `createdAt`, on a tie the later in the list; so a `/release` or `/hold` after it ends
       it) and its `createdAt` is at or after the time the `ai-review` success counts from
       (the linked triage comment's, else the status's): the owner saw that review, and a
       success re-posted after a record-only update links the same triage, while a new round
       after any other push links a later one, and a re-post linking the old triage after
       any other push counts from its own time, after the push (#631). It doesn't change the hold rule, so an
       approval after a `/hold` leaves the PR held. A PR with no entry in `design-ready.json` (only a broken
       fixture, live) is never picked, approved or not. One pick lists every such PR (#896, owner
       instruction on #894, items 1-4), lowest number (oldest) first, at most 25 (`WINDOW_ITEMS`,
       as the owner feed's 25); its first line names the first, `worker design-window #N`, so
       the pick log, the work mix and the lesson rule read it as one PR's pick. With one PR the
       `Rule:` line says `c (own design PR past its 24-hour window, ADR 0011 §7: enable
       auto-merge, remove owner-todo from its issue)`, or for an approval that counts `c (own
       design PR approved by the owner's /approve, ADR 0011 §7: enable auto-merge, remove
       owner-todo from its issue)`; with several, `c (own design PRs past their 24-hour window
       or approved by the owner's /approve, ADR 0011 §7: for each listed PR, enable auto-merge,
       remove owner-todo from its issue; one records PR, #896)`, and `Notes:` has one line per
       listed PR, `design window due: PR #N (past its 24-hour window)` or `(approved by the
       owner's /approve)`, in the same order. More than 25 due adds the note `design window: K
       due design PRs not listed: K; they wait for the next design-window pick (at most 25 per
       brief, #896)`.
       The brief loads, per listed PR, `gh pr view N --comments` and the linked issue (when
       there is a `Closes` link; an issue two listed PRs close is listed once, after the first),
       then `ops/tick/design-technical.md step 5` and `ops/tick/record.md`. Every approval
       that counts on a due PR is left out of step 1 (above), the listed ones and those past
       the cap alike (the next design-window pick lists them and its session posts the
       replies).

       The order follows ADR 0011 §2 step 3: a failing PR first (a design PR whose CI fails is
       fixed there when its issue has no skip label), then the scheduler's own bug (a broken
       scheduler can mis-pick everything else), then the window, which is the least urgent: the
       owner already had the 24 hours, and a later session merges it as well. It outranks step
       4 because ADR 0011 §2 puts it in step 3.
  4. **Crash and security** (rule d): an open issue labeled `crash`, or `security` with
     `sev:critical`, `sev:high` or no `sev:*` label (TICK: label it first), or (ADR 0027 clause
     7) `ops-security` with exactly the one `ops-sev:*` label `ops-sev:critical`, or not yet
     graded (`ops-security` with no or several `ops-sev:*` labels, or an `ops-sev:*` label
     without `ops-security`), with no skip label and not in flight. Order: `sev:critical` (on a
     `crash` or `security` issue) and `ops-sev:critical`, then `security` with no `sev:*` and
     the ungraded ops issues, then the rest; lowest number first within each. The brief loads
     ADR 0009 and ADR 0027.

     Not in this part: step 4's `design-pending` containment rule (task 4, #246/#247).
  5. **Flaky and leftovers** (rules e, f): an open issue labeled `flaky` (same filters, lowest
     number first); then a worktree in `worktrees.txt` on a branch `t/…` (by name; the line
     `branch refs/heads/t/…`) for which `prs.json` has no PR of any state with that
     `headRefName` (a session died before its PR). The first such branch by name. Worktrees
     whose branch has only merged or closed PRs go into the brief's `Notes:` (they can be
     removed) and are never picked.

     Between the two, a *nightly finding* (rule e, #638, audit 0007 AC.103): an open issue
     labeled `bug` or `perf` and not `security` (rule d's, or M10's for `sev:medium` and
     `sev:low`, ADR 0009), with no skip label and not in flight, whose body is tagged and
     has a line starting `nightly-signature: ` (the line `cargo xtask nightly --file-issues`
     writes, specs/tooling/nightly.md item 16; the prefix is that tool's constant). Any
     milestone or none, with or without `ready`: the nightly files them with neither. Lowest
     number first → `worker nightly #N`; the brief loads the issue and
     `specs/tooling/nightly.md item 16`. Flaky comes first (it has the 5-session deadline); a
     `crash` finding is step 4's. A finding's milestone doesn't hold it back: to postpone one,
     label it `deferred` with an `Undefer when:` line (ops/tick/record.md), not a later milestone. Ratchet regressions show up as a red judge on main (step 2).
  6. **Design: technical** (ADR 0011 §2 step 6, ops/tick/design-technical.md; #275), in this order:
     - a PR that needs design, where neither the PR nor its linked issue carries a skip label,
       not held and not on an `owner/` branch (as in step 3: nothing moves until `/release`,
       ops/tick/record.md). Lowest number first → `design-technical needs-design #N`. The brief loads the
       PR's comments (its ledger), its linked issue and the search for earlier PRs closing it
       (their ledgers, ops/tick/design-technical.md step 2), then the design files below; a PR without a `Closes`
       link gets no issue lines;
     - an open issue labeled `design` and `ready` (exact names) with no skip label and not in
       flight. Any milestone, none included (design queue items are filed by audits, the owner or
       other sessions, ADR 0011 §1), and `in-progress` doesn't stop it (ops/tick/design-technical.md step 1 resumes
       a design session that died). Lowest number first → `design-technical design-issue #N`.
       The brief loads the issue, then the design files.

     The design files, in order: `ops/tick/design-technical.md`, `specs/tooling/design-technical.md`,
     the principles of the kind (ops/areas.toml) of the issue's one listed `area:` label (for a
     PR, of the issue it closes): `docs/PRINCIPLES.md` for `product`, `ops/PRINCIPLES.md` for
     `process`, both when there is no such issue or it has no listed `area:` label or more than
     one (ADR 0029 clause 4); then `ops/adr/_TEMPLATE-design.md`,
     `ops/adr/0010-review-rounds-converge.md`, `ops/adr/0011-session-types-and-scheduler.md §5`.
     Not in this part: the third term of ADR 0011 §2 step 6 (an area over its threshold, task 4,
     #247).
  7. **Audit, then retro** (rules g, h). From `main-log.txt` (newest first): an *audit or retro
     record* commit (not ops/tick/review.md's record commit, which holds only journal and pending
     lesson files) adds (status `A`) a file `docs/audits/NNNN.md` or `docs/advocate/NNNN.md` (an
     *audit slot*, ADR 0011 §1), or `docs/retros/NNNN.md` (a retro), with exactly four digits and
     nothing else in the name. A *product merge* is a first-parent commit that changes (any status) at least one
     path starting with `crates/`, `bindings/`, `apps/`, `fuzz/`, `tools/jpdf-cli/` or
     `tools/fsio/` (ADR 0011 §3, until task 4 adds `area:` labels; git C-quotes unusual paths,
     and the opening `"` is ignored).
     - **Audit due** when there is no audit-slot record, or 10 or more product merges are newer
       than the newest one (its own commit not counted), or `now` is at least 7 days (604 800 s)
       after that commit's time → `audit due`.
     - **Retro due** (daily, ADR 0018 clause 2), with *since* the time of the newest retro
       record (or of the first commit, the last line of the log, when there is none), when there
       is no retro record, or no retro record is dated today (the UTC day of *since*,
       `since div 86 400`, is before the UTC day of `now`; never a 24-hour age and never the
       local clock: `%ct` and `now` are Unix seconds, so the Mac mini's +07:00 doesn't move the
       day; a record dated after `now`, clock skew, is not before today), or there is an
       incident after *since* (today's terms: on a day that already has a record, an incident
       after it is due):
       - a revert: a first-parent commit newer than the retro record (any commit when there is
         none) whose subject starts with `Revert "` (GitHub's revert PR title);
       - a judge alarm raised after *since* (the alarm file's time);
       - a milestone tag `m<digits>` created after *since*;
       - 3 or more issues in `blocked.json` with a `labeled` event for the label `blocked`
         created after *since* (rule h's "3 issues blocked since the last retro"; the daily
         term keeps *since* within the last UTC day or two).
       → `retro due`, with the reason `no retro record on origin/main`,
       `no retro record dated <today> (newest: <short sha>, <its day>)` or the incident.
     - **Slot in flight** (#282): a due audit (or retro) is not picked while an open agent PR
       links an open issue (one in `issues.json`) labeled `audit` (or `retro`); the session
       doing it is already in CI or review, and picking it again writes a second record. The
       PR's checks don't matter: a failing one is step 3's pick, and one whose issue carries a
       skip label is parked (`owner-todo`: the owner's turn; `blocked`, `deferred`: set aside),
       not a reason for a new audit. The hold has no time limit: a parked audit or retro PR holds
       its term until it merges or closes, and each run's brief notes it
       (`audit due (<why>) but PR #N is open for it: not picked`, lowest PR number), and the
       scheduler goes on: a retro due after an audit in flight is picked. The label is the
       signal, so the audit or retro issue must carry it (ops/tick/audit.md, ops/tick/retro.md); one without it is not
       seen, and the term is picked as before.
     Rule h's other incidents need no term of their own: main red for 3 sessions ends in a
     revert (rule b), and a milestone tag is pushed by the owner, who closes the milestone (#859):
     the tag itself is the incident.
     The user-advocate slot (every 2nd audit slot) comes with task 8 (#251); until then every
     due slot is an audit.
  8. **Planner due** (rule j; ADR 0011 §1): skipped when the Planner ran today (step 11's
     test). Otherwise due, with each reason that holds on the `Rule:` line, when:
     - *the current milestone has no plan:* there is a current milestone (step 10's) and the
       plan's milestone differs from its title, or there is no plan. The plan's milestone is
       the text after `Milestone: ` on the first line of `queue.md` that starts so (no leading
       space; case matters), trimmed; a missing file or no such line is no plan. The file's
       text is never printed;
     - *no plan in 7 days:* no `records.txt` line whose first word after `- Session: ` is
       `planner` (so `planner due` counts) has a path day from today − 6 to today (UTC days of
       `now`; a later day doesn't count).
     - *the work mix is below the budget* (#288).

     - *the milestone is closing* (#526; ops/tick/planner.md step 4), the one term that holds even when
       the Planner ran today: the current milestone `<M>` has no open issue (no `issues.json`
       entry whose milestone title is `<M>`), and an *event* that can move a stage of its close
       happened after the newest Planner record. An event is *covered* when a `records.txt`
       line whose first word after `- Session: ` is `planner` (any of the 7 days, any ref) has
       a file whose *start* is after the event: the start of the minute in its name's `HHMM-`
       (step 11's reading of the name), or the start of its day when the name has no valid
       time. A Planner session that started in the event's own minute may have read GitHub
       before it, so its record covers nothing then (the safe side: one more run; step 11's
       rerun reads the end of the minute instead, to file no rerun for issues it filed
       itself). The term holds when the newest event is not covered. The *close notice* is the lowest-numbered
       `issues.json` entry titled exactly `Milestone <M> close: pre-close checklist` whose body
       is tagged and whose number `owner-open.json` lists (the shared account's own open
       issues, `--author jacobdam`; #774), any milestone, any labels. Another author's issue
       with that title and a tagged body is passed over, whatever its number. Without one, the events are: an
       `all-issues.json` entry in `<M>` closed (its `closedAt`), a finished nightly (a
       `runs.json` run with status `completed` and event `schedule` or `workflow_dispatch`, at
       its `updatedAt`: the run the checklist may have started, ops/tick/planner.md step 4 (a)), and the
       newest `main-log.txt` commit with a file line whose path is exactly
       `docs/milestones/<m>.md` (`<m>` the title in ASCII lower case; at its commit time: the
       checklist's PR merged, so the notice is due, case 3). With the notice it is the owner's
       turn (the owner closes the milestone, #859): the one kind of event is an
       `all-issues.json` entry in `<M>` closed at or after the notice's `createdAt` (work no
       checklist judged, which the Planner's re-check catches; the notice was filed after its
       own re-check, so a close in its second counts, the safe side). The notice's comments,
       its age, nightlies and the milestone's record are not read then. The notice's milestone may also be open with an open issue: then the term
       doesn't hold (the Planner closes that notice on its next ordinary run).

     → `planner due`. The reasons, in this order, on the `Rule:` line: `ops/QUEUE.md is missing
     on origin/main or unreadable` or `ops/QUEUE.md on origin/main doesn't plan the current
     milestone <M>`, `no Session: planner record is dated in the last 7 UTC days`, `the work mix
     is below 70%: <c> of the last 20 work records on milestone work` (these three only when no
     Planner record is dated today), and the close term's: `the current milestone <M> has no
     open issue and no close notice, and <event>, after the newest Planner record (ops/tick/planner.md step
     4)`, with `<event>` one of `#<N> closed at <time>`, `nightly run <id> finished at <time>`
     or `docs/milestones/<m>.md changed on main at <time> (<sha7>)` (the newest; on a tie the
     first in that order), or, with a notice, `the current milestone <M> has no open issue, and
     #<N> closed at <time>, after close notice #<K> was filed, …` (the newest; times in
     GitHub's form).
     With the close term the `Load:` list adds `docs/milestones/_TEMPLATE.md` and, with a
     notice, `gh issue view <N> --comments`.

     **Design: product** (rule k; ADR 0011 §1, ops/tick/design-product.md), when the Planner term didn't pick:
     - *v1:* `docs/PRODUCT.md` is not on origin/main. v1's issues are the open ones labeled
       `design-product` and not `ready` (ready ones are gap issues for after v1, ops/tick/design-product.md step
       3). None → `design product v1` (the session files one). Else, when any of them has a
       skip label or an open dependency (step 10's `Depends on:` test; an escalated v1 waiting
       on its design ADR, ops/tick/design-technical.md output 2) → nothing, and the brief notes `Design: product due
       (<why>) but an open design-product issue without ready has a skip label or an open
       dependency: not picked` (unless a product PR is open: then the slot rule's note below);
       else `design product v1 #N`, the lowest. Whether the file is there comes from `main-log.txt`
       (newest first): the newest commit with a file line whose path is exactly
       `docs/PRODUCT.md` decides; status `D` means deleted, `A`, `M` or `T` present, and no
       such line means never added. `--no-renames` turns a rename into `D` plus `A`, so a
       rename away from the path reads as a delete. The file's text is never read;
     - *a product issue:* the file is on origin/main, and an open issue is labeled
       `design-product` and `ready`, with no skip label and its dependencies closed (step 10's
       `Depends on:` test), in any milestone or none (product decisions aren't milestone work;
       such issues are filed `ready`, ops/tick/planner.md's opening, so no Planner run is needed) →
       `design product #N`, lowest number first. An in-flight one needs no filter of its own:
       the PR linking it trips the slot rule below. While the file is missing, only v1 is
       picked;
     - *one product PR at a time:* neither is picked while an open agent PR links an open issue
       labeled `design-product` (step 7's slot rule, #282: any checks, any other labels; a
       failing one is step 3's). The brief notes the term instead (`Design: product due (<why>)
       but PR #N is open for it: not picked`, lowest PR number), also when an earlier step
       won, as step 7's notes do. So the v1 PR, which waits for the owner's approval with no
       timeout (ADR 0011 §7), holds both terms until it merges or closes.
     QC and Design: UI (step 8) and 9. Gardener: not in this part (tasks 4, 5, 7, 8).
  10. **A ready issue** (rule i, ADR 0027): a *candidate* is an open issue labeled `ready`,
      with no skip label and none of `in-progress` (claimed), `design`, `design-pending`,
      `design-product` (step 8's), not in flight, and with its dependencies closed: every `#N`
      of the list right after `Depends on:` on a dependency line of its body is not an open
      issue in `issues.json`. A dependency line is one whose text, after leading whitespace and
      an optional `**` (no space after it), starts with `Depends on:`; the phrase anywhere else
      in a line (``Its `Depends on: #14` is met by``, `**Refs:** … Depends on: #14`) names
      nothing (#412: #303's body named #14 that way, and the loop idled for about 70 sessions).
      The list is `#N` items separated by commas, spaces or `and`, each optionally followed by
      one `(…)` note without nested parentheses; it ends at the first other text (a tab, a
      second or nested note included), so prose after the phrase names nothing (bold markers
      around the words allowed; case matters). The *current milestone* is the open milestone
      whose title is `M<digits>` with the smallest number. In this order:
      1. **Override** (clause 5): the lowest-numbered candidate in the current milestone that is
         a *process issue*. `Rule:` `i (a ready process-area issue in the current milestone
         comes before the capacity split, ADR 0027 clause 5; <share>)`.
      2. **The split** (clause 1): the *product queue* is the candidates in the current
         milestone that are *product issues*, those labeled `exit-path` (exact) first, lowest
         number first within each; the *Ops queue* is the candidates whose milestone is `Ops`
         (exact title) with an *Ops rank*, by rank, then lowest number. When the *split* says
         `Ops` is due, the Ops queue's first, else the product queue's first; an empty queue
         falls back to the other, and with both empty, step 11. `Rule:` `i (capacity split,
         ADR 0027: <share>, <why>: <which>)`, where `<share>` is `<o> of the newest <n> work
         records are Ops, against a share of <ops> in <product + ops>`, `<why>` is `so Ops is
         due`, `so Ops is due, but the Ops queue is empty`, `so the product queue` or `so the
         product queue, but it is empty`, and `<which>` names the class taken (`the
         lowest-numbered exit-path issue`, `no exit-path issue is ready, so the lowest-numbered
         product issue`, `the lowest-numbered ops-sev:high issue`, `no ops-sev:high issue is
         ready, so the lowest-numbered ops-tier:1 issue`, `no ops-sev:high or ops-tier:1 issue
         is ready, so the lowest-numbered ops-tier:2 issue`).

      The pick is `worker ready #N`; its brief loads the issue, and ADR 0027 for an override or
      an Ops pick. A candidate in neither place (in the current milestone without exactly one
      listed `area:` label, or in `Ops` without exactly one of the four `Ops` labels) is listed
      in a `Notes:` line, numbers only: `ready but in neither step 10 queue (no single `area:`
      label, or not exactly one `Ops` label; ops/TICK.md §0): #A, #B`. The pick log's sixth
      field (Persistence) records `queue=<override|product|ops> n=<n> o=<o> product=<product
      queue length> ops=<Ops queue length> exit-path=<exit-path candidates in the product
      queue>`.
  11. **Planner or idle** (rule j; ADR 0011 §1, the Planner's bound, as ADR 0015 amends it):
      nothing above applies. A *Planner file of today* is a path `ops/journal/<today>/<name>.md`
      (today: the UTC day of `now`; `<name>` without `/`) with a `records.txt` line whose text
      after `- Session: ` has `planner` as its first whitespace-separated word (case matters;
      `planner due` and `planner new-issues` count, `planners` and `Planner` don't). Each path
      counts once, however many lines or refs list it. With none: `planner`, a Planner session
      (ops/tick/planner.md), whose record says `- Session: planner`. With one or more (the Planner ran
      today):
      - **`planner new-issues`** when fewer than 3 such files exist and at least one issue is
        *new*: in `issues.json` (open), its milestone the current milestone (step 10's, exact
        title; none means none is new), without `ready` and without a skip label, `in-progress`,
        `design`, `design-pending` or `design-product` (exact names), not in flight, with no
        issue on its `Depends on:` line open (step 10's test, #478: a design ADR's task that
        waits for the ADR starts no rerun), and with a
        `createdAt` at or after the *rerun time* (text comparison, both in GitHub's form). The
        rerun time is the end of the minute in the newest file's name: of the files' names, each
        read as the minute `HH × 60 + MM` of its first four characters when they are ASCII
        digits followed by `-` with `HH` < 24 and `MM` < 60, the largest, plus one minute, on
        today's date (`2359-…` gives 00:00:00 of tomorrow). A name without such a time reads as
        the end of its day: when any of today's files has one, no issue is new. The `Rule:`
        line is `j (nothing applies, the Planner ran <n> of at most 3 times today, and these
        issues are new since its newest run: #A, #B): the Planner again, ADR 0015`, lowest
        number first, numbers only; the brief loads what `planner` loads. Its record says
        `- Session: planner new-issues`, which moves the rerun time to its own minute;
      - otherwise **`idle`**: the session exits at once and writes nothing. When issues are
        new in the sense above but the day's 3 Planner runs are spent, they are *waiting*:
        the brief's `Notes:` list has the line `waiting for a Planner run (new since its newest
        run, but the Planner ran <n> times today, at most 3): #A, #B` (lowest number first,
        numbers only), and the pick log records them (ADR 0018 task 2). With no new issue
        there is no such line.

      A Planner record on a closed unmerged PR is not on any listed ref, so it doesn't count
      (that run's labels may still stand; one more run that day is harmless). The rerun sits at
      step 11, after step 10: the Planner orders work, it doesn't interrupt it (ADR 0015
      Consequences). Step 8 is unchanged: once any Planner file of today exists, its terms are
      off for the day.
- **Exit codes** (ADR 0011 §2 Failure):
  - **0**: a pick was printed. `--outcome noop` (Persistence, Outcome line) always exits 0,
    with the outcome line on stdout, or nothing when it couldn't be written.
  - **2**: unknown. A command could not start, failed or printed too much (gh or network
    error); the message goes to stderr and the session does no work.
  - **1**: the scheduler is broken: a usage error, an unreadable or missing `--from` file
    (other than `judge-alarm-since`, `queue.md` and `nightly-jobs.json`; live, a missing
    `ops/areas.toml` too), or an
    input that doesn't parse (not JSON, not the
    expected shape, no `FLOOR` line, a floor not in the form `YYYY-MM-DDTHH:MM:SSZ`). Every
    input is parsed in full whatever is picked, so a renamed field fails every run, except
    `nightly-jobs.json`, which is parsed only when step 2 reads it (input 22: live, it exists
    only then). A panic exits 101; any exit other than 0 and 2 sends the
    session to TICK's legacy fallback and the `next-session: <first line>` bug issue.
- **Parsing.** `feed.jsonl`: one JSON object per non-empty line, each with a string `kind`;
  `issue` lines need a boolean `is_pr` and, when it is false, a number `number`; comment kinds a string `url` and `created_at`; other
  kinds are an error. The lists are JSON arrays of objects; the fields named above must have the
  right type (labels: `[{name}]`; comments: `[{author: {login}, body}]`, a null author counts as
  not the owner; `mergeable`: a string, one of `MERGEABLE`, `CONFLICTING`, `UNKNOWN`;
  `statusCheckRollup`: objects with `__typename` `CheckRun` (`name`,
  `conclusion`) or `StatusContext` (`context`, `state`), other entries are ignored; on an open PR
  labeled `design`, an `ai-review` status in state `SUCCESS` also needs `startedAt` in the form
  `YYYY-MM-DDTHH:MM:SSZ`, and its `targetUrl`, if present, is a string or null). In
  `holds.json`, a comment by `jacobdam` whose body starts `🤖 jpdf-agent **AI review triage`
  also needs a string `url` and a `createdAt` in that form (#373); an owner `/approve` needs
  that `createdAt` and a string `url` too (#372); other comments need neither
  `url` nor, unless they are an owner command, `createdAt`. Every PR in `prs.json` needs `isDraft` (a boolean),
  `autoMergeRequest` (null or an object) and `createdAt` (`YYYY-MM-DDTHH:MM:SSZ`).
  `design-ready.json`: objects with a number `number` (each at most once) and an array `events`
  of objects with a string `event`; a `ready_for_review` event also needs `created_at` in that
  form, other events need nothing more. An optional `pushes` is an array of objects with `at`
  in that form and a boolean `record` (#631). Timestamps are compared as ISO 8601 UTC text (GitHub
  writes one fixed form).
  `main-log.txt`: non-empty lines are either `commit <40 hex digits> <Unix seconds>[ <subject>]`
  or `<status>\t<path>` with status `A`, `M`, `D` or `T` after a commit line; anything else (a
  rename line, a file line before the first commit) is an error, and so is a log with no commit.
  `tags.txt`: `<name> <Unix seconds>` per non-empty line. `milestones.json`: objects with a
  string `title`. `blocked.json`: objects with a number `number` and an array `events` of
  objects with strings `event` and `created_at` (`YYYY-MM-DDTHH:MM:SSZ`); a `labeled` event also
  needs `label: {name}`. `records.txt`: every non-empty line is `<path>\t<text>` with `<path>`
  `ops/journal/YYYY-MM-DD/<name>.md` (a real date, `<name>` without `/`) and `<text>` starting
  with `- Session: `; anything else is an error. `all-issues.json`: objects with a number
  `number`, `milestone` null or an object with a string `title`, and `labels` (as in
  `issues.json`). `areas.toml`: `cargo xtask issue-lint`'s parser and rules
  (specs/tooling/issue-lint.md; its `process` and `records` areas included), and a `[capacity]`
  table, which is required here. `issues.json`: `body` a string, `milestone` null or an object with a
  string `title`, `createdAt` a string in the form `YYYY-MM-DDTHH:MM:SSZ` (on every issue). Unix seconds (`now.txt`, the alarm file after trimming whitespace, the log,
  the tags) are digits only, within the years 1970–9999 (`cargo xtask metrics`' rule).

## Session type files (ADR 0028 clause 3)
Every pick but `idle` names the `ops/tick/` file of the session it starts in its `Load:` list:
in place of the pick's old `ops/TICK.md §N` line (`planner…`, `audit due`, `retro due`, the
step 6 picks, `design product…`, `owner-feed`, `worker design-window`), else after the pick's
other lines; no other line moves. ops/TICK.md, the prompt, is never listed;
`owner-repeat` names its rule a there (`ops/TICK.md §2 rule a`).
- `ops/tick/worker.md`: `worker ready`, `main-red`, `scheduler-bug`, `crash-security`, `flaky`,
  `nightly`, `leftover-worktree`.
- By the PR or issue worked: `worker own-pr`, `worker owner-routed` for a PR, and `worker
  owner-comment` on a review of an open PR in `prs.json` (a review of any other PR: worker.md).
  A PR labeled `design` whose linked open issue is labeled `design-product` gets
  `ops/tick/design-product.md` and `ops/tick/design-technical.md step 5` (its merge window);
  one whose linked open issue isn't, `ops/tick/design-technical.md`; one with no linked open
  issue, both design files (the scheduler reads no PR's changed files). Any other PR: one
  linking an open issue labeled `audit` gets `ops/tick/audit.md`, `retro` `ops/tick/retro.md`;
  a Planner PR, whose `title` starts `Planner YYYY-MM-DD:` (ops/tick/planner.md step 6), gets
  `ops/tick/planner.md`; else worker.md (a records PR and a rule b fix or revert also close
  nothing). A PR object without `title` (a `--from` input written before it) reads as an
  empty title. A route issue (`owner-routed #N`) by its pick's first
  word: `design` design-product.md and `ops/tick/design-technical.md step 5`,
  `design-technical` design-technical.md, `worker` worker.md. `worker owner-repeat` keeps the
  repeated pick's list without its `ops/tick/` lines, then `ops/TICK.md §2 rule a`.
- `ops/tick/design-technical.md`: both step 6 picks; a `needs-design` PR whose linked issue is
  labeled `design-product`, or that links none, also gets design-product.md (its step 6 hands
  the PR back there). `worker design-window` gets `ops/tick/design-technical.md step 5` and
  `ops/tick/record.md`: it reads one step, not the file down to its `Next:` line.
- `ops/tick/design-product.md`: `design product v1` and `design product #N`; `#N` (a later
  change to `docs/PRODUCT.md`) also gets `ops/tick/design-technical.md step 5`.
- `ops/tick/planner.md` and `ops/tick/design-technical.md step 5` (the Planner files and closes
  a design ADR's tasks by it): `planner`, `planner due`, `planner new-issues`.
- `ops/tick/audit.md` and `ops/tick/planner.md step 2` (the audit's issue rules apply it):
  `audit due`. `ops/tick/retro.md`: `retro due`. `ops/tick/owner-feed.md (the owner feed
  session)`: `owner-feed`.

## Lesson files (ADR 0028 clause 4)
After the pick's other lines, its `Load:` list names its lesson files, `ops/lessons/<name>.md`,
each once and in this order, without moving a line the pick already listed (`lessons::files`;
`choose` appends them to `choose_pick`'s pick):
1. a fixed set by a `worker` pick's second word: `main-red`, `flaky` and `nightly` (rules b and
   e) `ops/lessons/judge-ci.md` and `ops/lessons/tooling.md`; `leftover-worktree` (rule f)
   `ops/lessons/tooling.md`; any other kind none;
2. the `lessons` files of the issue the first line's last word names (`#N`, or an issue or PR
   URL of this repository, as a work record names one): when `N` is a PR in `prs.json`, the
   issue its first `Closes #N` links (none when it links none), else issue `N`; read from
   `all-issues.json` (open or closed), its one `area:` label that `ops/areas.toml` lists, and
   that area's `lessons` key (specs/tooling/issue-lint.md). No file when the issue isn't in
   `all-issues.json`, has no listed `area:` label or two of them, or the area has no key or
   `[]`.

`worker owner-repeat` (it posts one note) and `worker design-window` (a merge step) get none, and
neither does a pick that names no issue (`idle`, `planner…`, `audit due`, `retro due`,
`owner-feed`, `design product v1`, `worker main-red run <id>` beyond its fixed set).
ops/lessons/all.md is never listed (ops/TICK.md §1 reads it in every session), and a session
type's own lesson file comes from the `Lessons:` first line of its `ops/tick/` file, not from
the brief. The broken-scheduler fallback, which has no brief, reads the files ops/TICK.md's
fallback paragraph names (`judge-ci` and `tooling`). Pinned by
`every_pick_loads_its_lesson_files` in `xtask/tests/next_session.rs`: each fixed set, an area
with two files and one with `[]`, the issue of an own PR and of a review on a PR (never the
PR's own number), a PR closing nothing, no, two, unknown-case and another issue's `area:`
labels, a fixed set merged with its issue's area files without repeats, and `idle`, `planner`,
`owner-repeat` and `design-window` with none.

## Persistence
The session copies the first line into its journal entry as
`- Session: <first line>` (ops/tick/record.md), which step 11 reads back on later runs.

**Pick log** (ADR 0018 task 2, #481). Each live run (no `--from`, no `--outcome`) appends one
line to
`ops/state/picks.tsv` in the **main checkout**: the parent of `git rev-parse
--path-format=absolute --git-common-dir` run in the current directory, so a run from a linked
worktree (or a subdirectory) writes the same file as one from the main checkout. `ops/state/`
is git-ignored local state, like `judge-alarm-since`, and is created when missing. The line
is four, five or six tab-separated fields and a newline:
1. the UTC time of the write, `YYYY-MM-DDTHH:MM:SSZ`;
2. the exit code: `0`, `2` (unknown) or `1` (broken);
3. on exit 0, the pick's first line, each control character (tab, newline, CR, DEL, …) turned
   into a space and cut to 512 bytes at a character boundary; empty on exit 1 or 2 (the error
   text stays on stderr);
4. for an `idle` pick, the waiting issues (step 11) as `#A,#B`, lowest first; else empty;
5. for a step 1 pick of an owner item (`owner-comment`, `owner-repeat`, `owner-routed` since
   #689; `owner-issue` before #694; never `owner-feed`, which names no item), the item's state (16 lowercase hex digits, step 1's repeat-pick alarm, #680); else empty.
   Lines written before #680 have four fields.
6. only for a step 10 pick (ADR 0027, #807): `queue=<override|product|ops> n=<n> o=<o>
   product=<p> ops=<q> exit-path=<e>` (step 10), so ADR 0027's success check can test each pick
   against the split and the exit-path order. Every other line has five fields, so the repeat
   alarm's five-field read of an owner item's line is unchanged.

Every scheduler run that gets past argument parsing logs its outcome, exit 1 and 2 included
(an `--outcome` run writes its outcome line instead, below); a usage
error (exit 1 before the scheduler starts) and a panic write no line. The line is written with
one append, after the decision and before the brief is printed; it never changes the pick, the
brief or the exit code. The write is a best-effort record, not a step in P4's sense (ADR
0013): its result is always a warning at most and nothing after it in the run depends on
it, so it runs after a failed load or decision without a driver. Since #680 a later run
reads it back (input 24): its two newest exit-0 lines can turn a step 1 pick into
`owner-repeat`, and nothing else; a lost or unreadable line means at most one more session
before the alarm. `--from` writes nothing. `cargo xtask status` writes nothing.
`cargo xtask metrics` reads the file (ADR 0018 task 3); a session's pick is the first line
whose time falls in its window.

**Outcome line** (#711, the owner's #668 ask 2). A session that changed nothing writes no
journal (ops/tick/record.md), so its pick line alone looks like a session that died midway.
Before it exits it runs `cargo xtask next-session --outcome noop` (from the main checkout or
a worktree; exactly those two arguments, any other `--outcome` word or an extra argument is a
usage error, exit 1, and `cargo xtask status` takes no `--outcome`). That runs no scheduler
and reads no input but the pick log's tail (input 24's read, with its warning), and appends
one line to the same file, never rewriting an earlier one:
1. the UTC time of the write, `YYYY-MM-DDTHH:MM:SSZ`;
2. the outcome word `noop` (the only one; a word, never an exit code, so every reader of
   field 2 tells the two kinds apart);
3. the time of the pick it closes: field 1 of the newest *pick line* of the tail, one whose
   field 1 is `YYYY-MM-DDTHH:MM:SSZ` and whose field 2 is `0`, `1` or `2` (a partial last
   line counts); empty when the tail holds none. Outcome lines are passed over, so a second
   `noop` names the same pick.

When the file ends inside a line (a cut write; its last byte is read apart from the tail, so
this holds when the tail read fails or a line longer than the tail leaves it empty, PR #713
R1.3), a newline goes first, so the outcome stays a line of its own. The command prints the
line it wrote on stdout and exits 0; a line that can't be written prints
`xtask: next-session: warning: pick log not written: <reason>`, nothing on stdout,
and still exits 0 (best effort, like the pick line). Readers: the repeat
alarm (input 24) reads only exit-0 lines, so an outcome line is no pick to it, between two
picks or alone; `cargo xtask metrics`' session join (#482, open) is to count a pick that a
`noop` line closes and no journal entry joins as its own class, not as unknown. Which pick a
line closes is the session's claim: a second live run between the session's pick and its
outcome (TICK §2 forbids it) makes the outcome name that run's pick.

## Undo
Not applicable.

## Errors
Every error goes to stderr as `xtask: next-session: <message>` with the exit code above. A pick
log that can't be written (no repository found, `ops/state` not a directory, a write error, a
clock before 1970) prints `xtask: next-session: warning: pick log not written: <reason>` on
stderr and changes nothing else; one that can't be read (input 24) prints `xtask:
next-session: warning: pick log not read: <reason>` and is read as no history. With
`--from`, a missing input file other than `judge-alarm-since`, `queue.md` and
`nightly-jobs.json` is exit 1 (the fixture is broken),
never 2 (no command ran).

## Limits
- Pick log: the first line is cut to 512 bytes per line (above); the file has no size cap. At
  about 70 bytes a line and under 300 runs a day it grows by about 20 KB a day; the owner can
  delete or rotate it (the metrics read what is there).
- Outcome line (#711): at most 47 bytes (48 with a leading newline; 27 with no pick found).
  It reads at most input 24's tail (`repeat::LOG_TAIL`, 64 KiB), so a pick older than the
  tail is not found and the third field is empty.
- Command output: `macos::capture` caps each pipe at `MAX_TOOL_OUTPUT`; over it is exit 2.
  `--from` files are read whole (test fixtures and saved inputs, written by us).
- JSON nesting: `jpdf_testgen::json` caps depth at 128.
- `gh` lists: `--limit 1000` (PRs: 200, newest first; runs: 20). A cut-off list can hide an old
  item. For owner issues and open issues 1000 is far above today's counts (under 100). For PRs
  only the open ones (a handful) and the branches of local worktrees matter. A `gh issue list`
  `comments` field holds at most the first 100 comments of an issue (gh's GraphQL page), so a
  done: reply after the 100th comment is missed and the issue is picked again; the session
  then sees the reply and exits under rule a. No owner issue has 100 comments today. The same
  cap applies to `holds.json`: a `/hold` or `/release` after a PR's 100th comment is missed,
  and step 3 judges the PR by the earlier commands (a missed `/hold` picks it as before #295;
  the session then sees the hold and does nothing, ops/tick/record.md). No open PR has 100 comments
  today.
- The design window (#314): `design-ready.json` reads every timeline page of each open agent
  design PR (one `gh api` call each; one or two such PRs at a time), so no ready event is
  missed. `holds.json`'s 100-comment cap applies to `/release` too: a release after a PR's
  100th comment is missed, and the window would start at an earlier time, so the PR could be
  picked before 24 hours after that release (the owner can `/hold` again; no open PR has 100
  comments today). The `ai-review` time is the status's `startedAt` as `statusCheckRollup`
  shows it (the newest status of each context on the head; checked on PR #327 on 2026-11-24),
  or the `createdAt` of the triage comment its `targetUrl` names (#373; `targetUrl` checked on
  PR #359 on 2026-11-27). A triage comment after a PR's 100th comment is missed, so the status
  time counts and the window restarts (the safe side). An `/approve` after a PR's 100th
  comment is missed (the window runs its 24 hours: the safe side), but a `/hold` or
  `/release` after the 100th that follows an earlier approval is missed too, so that approval
  still counts (#372); the owner's `/hold` itself still drafts the PR through the workflow, so
  GitHub can't merge it, and the session sees the hold (ops/tick/record.md). No open PR has 100 comments
  today.
- Blocked issues: only issues that still carry `blocked` when the scheduler runs are listed
  (`--label blocked`), so an issue labeled and unlabeled between two retros is missed; listing
  every issue updated in the week would cost one events call each. At most 100 issues updated
  in the last 7 days, and one page of 100 events each
  (`gh api` returns the oldest first, so an issue with more than 100 events hides its newest
  ones: a missed incident, and the daily retro still comes the next UTC day).
- `main-log.txt` holds the whole first-parent history, read live through the same 16 MiB cap;
  it grows by about 250 bytes per merge.
- A `Depends on:` number that `issues.json` doesn't list counts as closed, so a list cut off at
  1000 issues could release an issue early.
- `records.txt`: one `git ls-tree` per open agent PR plus main (7 directory paths each), and
  one `git cat-file` per journal file of those 7 days on any of those refs (an estimate for a
  full week: about 15 a day, so about 100; at 48f63d9 main had 8, since per-day directories
  started on 2026-11-23), each capped like any command. A Planner record older than 6 days is not
  read, which is what step 8's 7-day term wants.
- `docs/PRODUCT.md`: no command of its own; step 8 reads `main-log.txt`, so a log cut off by
  the cap is exit 2 as before. A history that reached the file only through a non-first-parent
  merge would show the merge's first-parent diff, which names it (git's `--first-parent`
  implies `--diff-merges=first-parent`).
- `queue.md`: one `git ls-tree` and at most one `git cat-file`, capped like any command. A record is found only in a file under its own day's directory, so an entry filed
  under the wrong day counts for the day its path says.
- The work records: `prs.json` lists the 200 newest PRs of the account, so a record naming an
  older PR reads it as an issue number, which `all-issues.json` doesn't list as an issue, and
  the record is left out (the window's records are at most 7 days old, and about 40 PRs open a
  week). `all-issues.json`: the 1000 newest issues (issue and PR numbers together reached 813 on 2026-12-05). An issue with no `area:`
  label (closed before #308 labelled open issues on 2026-12-05, unless that session labelled it)
  leaves its records out, so right after #807 the window can hold fewer than `window` records
  and the split reads them as they are (`n` smaller). The windows cover only `records.txt`'s 7
  days: with fewer than 20 work records the work mix is not measured, so a slow week can't
  breach it.
- Step 11's rerun (ADR 0015): at most 3 Planner sessions a UTC day, counted over the files
  `records.txt` lists. A record that leaves that list (a Planner records PR closed unmerged, a
  blob that can't be read, a session that dies before it pushes) allows one run beyond the cap,
  and if it was the newest, the issues it judged count as new again: the exposure the once-a-day
  bound had (one more Planner run that day). Issues the Planner files during its own run, after
  its record's minute, are new for the next run; that costs at most one rerun, inside the cap.
- The close term (#526): no command of its own (two fields more in inputs 7 and 19). It is
  outside step 11's 3-a-day cap (ADR 0015 as #526 amends it; P6): a fourth Planner run on a
  day is picked for a close event as for the first. While Planner records land on a listed
  ref, each event costs at most two Planner runs: one, or two when the first starts in the
  event's own minute (its record doesn't cover the event; a session lasts more than a minute,
  so the second's does). While they don't land (every run dies, or each records PR closes
  unmerged), every session that steps 1 to 7 leave is a Planner, as rule b's red main
  repeats `main-red`: that repeat has no bound here, and it shows only in the pick log and
  as process sessions in the retro's classes (ADR 0018), not as a count of its own. An event the Planner causes itself during its run (an issue of the
  milestone it closes, a fold) is after its record's start and costs one more run. A Planner run
  that leaves no record on a listed ref (it died, its PR closed unmerged) leaves the event
  uncovered, so the next session is a Planner again: the safe side for a close that should
  move. Not events: an issue moved out of the milestone (no time in any input; the Planner's
  own moves happen in a run that reaches step 4 anyway, and step 11's daily run covers a move
  by another session), an issue that leaves the milestone while a notice is open (the term
  makes no Planner run for it: the next Planner run picked for another reason, at the latest
  the 7-day term's, re-checks and closes the notice, ops/tick/planner.md step 4, and the owner
  may close the milestone before that run; the notice's checklist lists what left before it),
  and a nightly older
  than `runs.json`'s 20 newest runs. A notice the owner closed with the milestone still open
  is not read (closed issues aren't in `issues.json`), so the no-notice events come back: at
  most one Planner run per finished nightly, each leaving step 4 at once (its case 4) (#859).
  `all-issues.json`'s 1000 newest issues: an issue of the milestone closed beyond them is
  missed, which costs at most the wait for step 11's daily run.
- Parked items (#679): one timeline call (all pages) per park candidate, at most two per
  feed comment and in practice one or two a run (an owner item on an issue labeled
  `owner-todo`); none when no subject carries a park label. Only `labeled` events of the park
  labels and `picked up` replies are kept. A subject's labels come from `issues.json` (open
  issues) or `prs.json` (agent PRs): a comment on an issue whose label is on its PR only (a PR
  labeled `owner-todo` that links the issue) is not parked, nor one on an owner PR (untagged,
  not in `prs.json`'s agent PRs): the old behavior, picked again. New owner text is read from
  the feed, which lists unhandled items only, so an owner comment already answered with a
  "done:" reply no longer brings the older item back; the session that answered it saw the
  older item too. An owner edit of an old comment keeps its `created_at`, so it doesn't count
  as new text.
- The repeat-pick alarm (#680): input 24 reads at most 65 536 bytes (about 900 lines), from a
  seek to the end, so the log's size doesn't matter; only its two newest exit-0 lines decide.
  The once-per-state check reads the same tail, so an alarm older than it (about 900 runs)
  no longer counts and the item can be alarmed once more. "In a row" is over the whole log,
  not per item: two owner items picked in turn never repeat
  (each line between breaks the other's row), which the parked term (#679) covers when their
  sessions park them. The state covers the item's subjects, their agent PRs and the owner's
  text on them, not work done elsewhere: a session that only files or edits other issues (a
  split's parts, a milestone move) leaves the state as it was, so two such sessions on one
  item, or one session that runs the scheduler twice (each live run logs a line), bring the
  alarm one session early; its cost is one tagged note and `owner-todo` for the owner to
  lift. Tagged comments are not in the state (the issue list carries no comments), so a
  session that only comments doesn't count as a change, as #510's records-only sessions
  didn't. A PR object's digest is over gh's JSON as parsed (without `mergeable`), member order
  and the check rollup included: a reordering, a check rerun or a status re-posted with no
  other change reads as a change (no alarm: the safe side).
- No loop runs on a count from the input except over the parsed lists themselves.
- Input 25 lists at most 1000 open `owner-work` issues (gh's `--limit`); beyond that a route
  is missed and its item keeps its per-item pick (the behavior before #685), never a wrong
  route. Each route's lines are matched against each routable comment: at most the feed's
  comments times the body's lines, both bounded by the inputs.
- PR routes (#686) read only `prs.json`'s open PRs (its own `--limit`): each open PR's body
  lines are matched against each routable comment, once per feed comment the per-item terms
  test, so at most the feed's comments squared times the open PRs' body lines, all bounded by
  the inputs (the feed holds tens of items live). A PR beyond `prs.json`'s limit is no route,
  and isn't in flight either, so its item keeps its per-item pick, never a wrong route.
- The review-body term (#687) scans the pending comments twice (the first review, then the
  first comment on its subjects), with one `prs.json` lookup: linear in the inputs.
- The owner feed's 25-item Load list (#694) is cut without regard to why the pick was made:
  with more than 25 unrouted owner items (issues first, then comments oldest first), the
  comment that suspends a route or holds back a review body can be left out of that run's
  brief, and the route or review waits
  for a later `owner-feed` run that reaches it. Each run still leaves its listed items handled
  or routed, so the backlog shrinks.
- The owner feed (#694) has no repeat alarm: its pick names no single item. An owner feed
  session that dies, or leaves an item unrouted, gets the same `owner-feed` pick next run, as
  a per-item pick did before #680; ADR 0020's journal rule makes such a session write a journal
  entry, so the retro sees it. Its quiet period reads the feed's `created_at`, which the
  owner's edits don't change: an edited conversation or inline review comment is pending again
  (TICK §0; a review body is read once, #263) with its old time,
  so it is past the quiet period at once.
- The repeat-pick alarm reads `owner-comment`, `owner-routed` (#689) and `owner-repeat`
  picks (and `owner-issue`, of which none is made since #694). A route's state covers the
  route issue's labels and the agent PRs that close it, not its body: a session that only adds
  an `Owner instruction:` line to the route, or only comments on it, leaves the state as it
  was (one alarm early at worst, as for an owner item). A routed design PR out of draft in its
  24-hour window is not parked by `owner-todo` on its issue (step 3's window rule), so the
  alarm's label parks nothing there; the label changes the state, so a second alarm needs two
  more unchanged picks, as on a merged PR (step 1). The item of a route on an owner issue is
  its number `#N`, as a legacy `worker owner-issue #N` line's: a log holding both counts them
  as one item, which only the lines from before #694 can bring.

## Security
- **Who gives instructions.** The feed is the protected `owner-issues.sh`; the scheduler only
  narrows it (floor, done: replies, in-flight PRs, parked items, and tagged bodies the script's
  filter kept: #217, *Tagged*). A done: reply counts only from the owner
  account and only with the exact URL followed by whitespace or the end, so a reply for
  `…/issues/1234` never handles `…/issues/123`. A stranger can't hide an instruction: their
  comments are not owner replies, and a PR counts as in flight only when it is a tagged PR
  of the shared account (`--author @me`; the guard forces the tag on agent PRs, and the owner's
  own untagged PRs are ignored). The skip labels can be set by the agent account
  (ADR 0011 Consequences: the guard can't check labels). A hold counts only from an untagged
  owner-account comment, as the workflow applies it, so a stranger's `/hold` or `/release`
  changes nothing; an agent comment can't release a hold (it carries the tag). The owner's
  commands only ever hold back step 3: a held PR is skipped, never picked. The `owner/`
  branch skip only holds back step 3 too: any session can name a branch that way (the
  account is shared), but that only stops its own PR from being picked, and whatever the PR
  links then waits on it, as it would on a held PR: an owner issue or comment it names (step
  1), and any other issue it closes, a `crash` or `security` one included (in flight, steps 4
  to 10). An open PR with a skip label already does the same, so nothing new is exposed.
- **Parked items** (#679). Parking only holds back step 1, and only for an item a session
  already picked up (an owner-account reply with the exact URL, as for done: replies) whose
  subject carries a skip label set after the owner wrote; new owner text or removing the
  label undoes it. The labels can be set by the agent account (above), so a session that
  labels an item's issue wrongly hides that item until the owner writes again, as a skip label
  already hides an owner issue; the `Notes:` line names each parked item, and `cargo xtask
  status` shows the label. A stranger can't park an item: the `picked up` reply counts only
  from the owner account, and the labels need write access. Input 23's commands take the
  number from the comment's URL only after it parsed as ASCII digits, so no text reaches
  `gh`'s arguments; only fixed label names and the checked URL token are written back, so the
  trimmed text is JSON without escaping.
- **Owner routes** (#685, ADR 0020). A route only takes an item out of the per-item picks and
  picks the route issue in its place; it never makes a stranger's text an instruction. It
  counts only from an issue authored by the owner account (the agent's tagged issues, and the
  owner's own untagged ones) with `owner-work`, and only for a pending owner item (a feed
  comment or owner issue): a stranger's issue, a line naming a stranger's comment, a handled
  item or a review body routes nothing. A tagged route's line counts only with the exact URL
  followed by whitespace or the end, so `…-1234` never routes `…-123`. The agent account can
  write a route for the wrong item (right shape, wrong URL): that item then waits on the wrong
  issue, as a wrong skip label hides it today; the `Notes:` line names each routed item, and
  the item stays pending until a `done:` reply, so closing the route brings it back (ADR 0020
  Verification names this limit). Labels and bodies need write access, so a stranger can't
  route or unroute an item. A PR route (#686) counts only from `prs.json`, which holds tagged
  PRs of the owner account only, and is picked only through step 3's own test, so a skip
  label, a hold or an `owner/` branch parks it in both steps, and a route never picks a PR
  step 3 wouldn't. A PR line naming the wrong item hides that item while the PR is open, as a
  wrong route issue does; its `Notes:` line names it.
- **Review bodies first** (#687). The term only reorders step 1's pending owner comments, all
  from the protected feed; it adds no item and drops none. The subjects come from `prs.json`
  (tagged PRs of the owner account) and from the review's URL, read as ASCII digits only. An
  agent PR whose `Closes #N` names the wrong issue makes an older owner comment on that issue
  go before the review: one extra owner-comment session ahead of it, never a lost item.
- **The repeat-pick alarm** (#680). Input 24 is the unprotected pick log, so any local
  process can forge it. A forged pair of lines naming an item with its current state (the
  state is computable from public data) turns one pick into `owner-repeat`: that session posts
  a tagged note and adds `owner-todo`, which hides the item from rule a until the owner writes
  again or removes the label, as a wrong skip label already can (above), and in plain sight:
  the note and the label are on the item's issue. Forging the log can also hide the alarm
  (another line between), which only restores the behavior before #680. The log never
  reaches `gh`'s arguments: the item is compared with the pick step 1 made from the
  feed, and the times and state that the note prints are checked to be
  `YYYY-MM-DDTHH:MM:SSZ` and 16 hex digits first. FNV-1a is not a security boundary here: it
  only tells "changed" from "unchanged", and a collision means one early alarm.
- **Nightly runs and findings** (#638). The jobs input's commands take the run id from
  `runs.json` and the job id from the run's jobs only after `number` checked each is all
  digits, so no text reaches `gh`'s arguments. Step 2's exception reads GitHub's job names
  and conclusions on main's own workflow and the `project-nightly` job's check-run
  annotations. The job's own output can add an
  annotation (a `::error::` workflow command), so a printed `Process completed with exit code
  4.` line reads like the runner's. That alone can't hide a tool failure or an infrastructure
  failure: the runner adds its own annotation for exit 1 or 75, which keeps the run red. Known
  gap: GitHub keeps a limited number of error annotations per step, so a step that printed
  many `::error::` lines, one of them that exit-4 text, could lose the runner's own and read
  as findings only; the nightly would have to print such lines first. The exception can only
  turn a red pick into a note, never skip a red verdict: a failed or missing `judge-verdict`
  stays red. Step 5's nightly term is a label plus a body line, which
  the shared account can write on any issue (as it can add `flaky`): a forged one only orders
  a Worker session on that issue, and an owner issue is step 1's first anyway.
- **Design: product.** Its terms read the agent account's labels and main's history, so a
  session can hold them off (an open PR linking a `design-product` issue) or call one up (the
  label): the same exposure as step 7's slot rule. Nothing here is a mechanical merge gate:
  under ops/tick/design-product.md step 6, v1 merges only after an untagged owner comment approves it, and a
  later `docs/PRODUCT.md` change merges after a 24-hour window unless the owner `/hold`s it,
  so a forged `design product #N` pick can lead to a merged change the owner didn't stop in
  time, as a design ADR PR can (ADR 0011 §7).
- **The design window** (#314). The pick only tells a session to enable auto-merge on its own
  design PR; it never merges anything and never skips the owner's command: a held PR (the
  owner's newest command is a `/hold`) is never picked, and an owner `/release` starts the
  window again, both by step 3's unchanged command rule (untagged, from `jacobdam`, as the
  workflow acts on it). A stranger's or an agent comment can't restart or end the window. The
  times come from GitHub (the timeline, the status, the PR) and from owner comments; the
  `ai-review` status is posted by the agent account, so a session could post one early and
  start its own window early, as it could under TICK §1's by-hand check: the owner still gets
  24 hours from the PR marked ready and from any `/release`. Since #373 the success counts from
  the triage comment it links; until #631 a session that re-posted a success after a
  non-record push while linking the old triage comment (ops/tick/review.md allows the old link
  only after a record-only update) kept the old start (audit 0007 AS.4, CX.1). Since #631 the
  triage counts only when GitHub's push times show nothing but record changes at or after it,
  so such a re-post counts from its own time. The push times come from GitHub; the record test
  reads the pushed commits themselves, so a commit date or message can't change it. Only the
  agent account can post the status or a tagged `jacobdam` comment, a stranger's
  comment never counts (author check), and a link that names no triage comment of this PR falls
  back to the status time (a restart). The owner's `/approve` (#372) counts only from an
  untagged `jacobdam` comment, so a stranger or an agent comment can't end the window; it can
  only make a PR merge sooner, never hold one back or release a `/hold`. It counts from the
  review time above, so since #631 a re-post with an old link after a non-record push voids an
  approval the owner gave on other content (Codex's fixture: triage 01:00, approval 02:00, a
  push, a success at 05:55 linking the triage; now not approved). A record push after the
  approval keeps it: those files are the session's own records, which no review reads.
  Step 3's first term now picks a non-draft design PR whose issue has `owner-todo`; that only
  sends a session to fix its own failing PR (TICK rule c), which merges nothing by itself. A wrong pick costs a design ADR
  merged before the owner's 24 hours, which is why this term is in the strict lane (ADR 0012
  §1, ADR 0011 §7). The cutoff `now − 86 400` saturates and is floored at the epoch (`now` is
  in the years 1970–9999).
- **What it outputs.** Issue and PR numbers, run ids, branch names and owner-comment URLs from
  the feed. No titles or bodies are printed, so issue text (data, CONSTITUTION 1) never appears
  in the pick or brief as if it were an instruction. Branch names come from the local worktree
  list.
- **Read-only.** It runs `gh issue list`, `gh pr list`, `gh run list`, `gh api` reads (GET
  only: milestones, issue events, PR timelines), `git worktree list`,
  `git log`, `git for-each-ref`, `git ls-tree`, `git cat-file`, `git rev-parse` and the
  protected feed script, which only reads. Its one write is the pick log, a live run's line in
  the main checkout's `ops/state/picks.tsv` (and, for `--outcome noop`, the outcome line).
- **The pick log is unprotected and forgeable.** Any local process or session can edit
  `ops/state/picks.tsv`, so it is evidence for the retro's counts (ADR 0018), never an
  instruction or a gate: nothing picks work or grants anything from it. It holds what the
  brief already prints and no more: the time, the exit code, the first line (numbers, run ids,
  branch names, URLs; no titles or bodies) and issue numbers, never an error message or a
  title (P6). A control character in the first line is a space, so a line can't forge another
  line or field. An outcome line (#711) holds two times and the fixed word `noop`, all built
  by the command (the pick time is checked to be `YYYY-MM-DDTHH:MM:SSZ`), so no log text and
  no argument reaches it. A forged or missing `noop` line moves a retro count by one session
  (a no-change session counted as died midway, or the reverse) and changes no pick.
- **The close term** (#526) reads a notice only when its body is tagged and `owner-open.json`
  lists it (the shared account wrote it, #774); an outsider's issue with the notice's title,
  tagged or not and of any number, is never a notice (before #774 a stranger's tagged,
  lower-numbered issue became the notice). Since #859 the term reads no comment on a notice,
  so no outsider text can start or delay anything there; and no session tags or closes a
  milestone, so a forged notice or record costs at most a Planner run at the wrong time, which
  re-checks the milestone itself (ops/tick/planner.md step 4). Issue titles and bodies are
  compared, never printed; the reason prints numbers and times only.
- **Session records are self-reported** (ADR 0011 §3). Any session (or anyone who can push a
  branch with a tagged open PR) can write a `- Session: planner` line dated today and turn the
  rest of the day's fallback picks into `idle` or `planner new-issues` (step 11), and turn step 8 off: both of its terms for that
  day, and the 7-day term for 7 days. The cost is bounded: `idle` happens only when steps 1–10
  found nothing, the milestone term comes back the next UTC day, and the 7-day term after 7
  days (a forged record delays a Planner run by at most that long; step 11 still runs it
  whenever nothing is ready). Forged records also move the work-mix reading: they can make the
  Planner due once a day or reorder step 10 between ready issues, never block or hide one (the
  budget only orders). Step 11's rerun (ADR 0015): a forged record can't add a run, since a
  visible record only raises the day's count or moves the rerun time later. A record named
  `2359-…` (or with no valid time), or 3 forged files dated today, stop reruns for the rest of
  the day: the once-a-day bound, so at most until 00:00 UTC. An issue is new only in the current
  milestone, and setting a milestone needs triage access (only the shared account has it), so
  an outsider's issue never triggers a rerun; an agent session that files issues on every run
  can trigger at most 2 reruns a day. The brief prints new issues' numbers, never their titles. An `area:` label is set by the agent account too (ADR 0011
  Consequences), so a session can mark an issue product; the journal shows the pick. A branch name from `prs.json`
  goes to git only as `refs/remotes/origin/<name>`, so it can't be read as an option, and git's
  ref-name rules forbid `:` (no `<ref>:<path>` reads). Record lines are matched, never printed.
- Self-check:
  - Arithmetic: the 14-day and 7-day subtractions from today and the records window's first
    day (`i64` days since 1970, checked), step 8's `today - day` (only when `day <= today`;
    both are days of the years 0000–9999, so it can't overflow), the day of `now` for `records.txt` (`now / 86 400`, a checked conversion to `i64`), `now` minus a commit time (checked; both are bounded by the years 1970–9999),
    and `since + 1` (saturating). The close term: a GitHub time to seconds (`day × 86 400 +
    h × 3 600 + m × 60 + s`, checked, from a validated form with `h` < 24 and `m`, `s` < 60),
    a record's start
    (`day × 86 400 + minute × 60`, or `day × 86 400`, checked). Step 11's rerun time: `today × 86 400 + (minute + 1) × 60`
    (`checked_mul` and `checked_add`; `today` is a day of the years 1970–9999 and the minute is
    below 1 440, so neither fails; a failure would make no issue new); the name's digits are
    read from a fixed-length slice pattern, never indexed. The work mix: `counted × 100` and `70 × 20` (a count of at
    most 20 records and constants), `counted × 100 / 20`, and the window's first index
    `len − 20`, taken only when `len ≥ 20`.
  - What broken implementation still passes? The records window's day list is
    `record_dirs`, unit tested on a known day; only its use in the live command is not run. Every step has a fixture that selects it and a
    near miss for each filter (a done: reply for a longer URL, a pre-floor comment, a
    `pull_request` run, a PR with the skip label only on its issue, a `t/` branch with a
    closed PR, a green PR whose `mergeable` is `UNKNOWN` or `MERGEABLE`, …), and a precedence test where every step applies and each one is removed in
    turn. A scheduler that ignored a filter, or swapped two steps, fails one of them.
  - What the tests can't see: the live `gh` field shapes (the fixtures are written from
    `gh --json` output seen on 2026-11-23; `mergeable` on PRs #265 and #271); a field rename is a parse error, exit 1, which the
    failure rule turns into a bug issue. The live assembly of `blocked.json` and the git
    command lines (which paths `--name-status` prints) are not run by the tests; they were
    checked once by hand on 2026-11-23 (the pick was `retro due`, from #162, #168 and #187).
    For `records.txt`, the listing filter, the dedupe and the skip of unreadable blobs are unit
    tested (`session_lines` in `xtask/src/next_session.rs`, on a fake listing and reader); the
    ref list, the two git command lines and the clock-to-day step are not; nor are the two
    `ops/QUEUE.md` command lines (checked by hand on 2026-11-24: the live run from the worktree
    exits 0, and `ls-tree` on origin/main without the file prints nothing). They were checked by
    hand on 2026-11-23: the `ls-tree` line run from `xtask/` lists main's three journal files of
    that day with root-relative paths, and the scheduler ran live with exit 0. A producer that
    read the wrong refs would pass every test. The live assembly of `design-ready.json` (#314)
    is not run by the tests either: on 2026-11-24 the `--paginate --slurp` timeline of PR #327
    printed one page, an array of event objects with its `ready_for_review` event and its
    `created_at`, and the scheduler ran live with exit 0 (no open design PR, so no call).
    Its `pushes` member (#631) is unit tested in `xtask/src/next_session/pushes.rs` (the record
    path rule, the chain from creation to head, the activity pages, the triage comparison, and,
    in a scratch repository, the per-push git test: a record commit; a code commit; a clean
    merge of main; that merge amended with code; a clean `--no-ff` merge of a code commit not on
    main; a resolved conflicted merge of main; non-ids and an unknown id; the `headRefOid`
    comparison, `head_current`); its `gh api` command line is not. On 2026-12-08 a probe of the live member for the
    branches of PRs #1069 and #1067 printed seven pushes each, chained to the fetched heads:
    #1069's last push (00:16:30, a journal file) a record change after its 00:16:10 triage, so
    its window keeps the triage's time as before; its 00:15:08 merge of origin/main resolved
    conflicts in `docs/PRINCIPLES.md` and `docs/adr/README.md`, so not a record change (it came
    before that triage).
  - The work records, the work mix and step 10 (ADR 0027, #807): what broken implementation
    still passes? Each filter has a fixture whose removal changes the pick: the window's order
    by path (records written newest first), the newest 20 and the newest 12 (older records that
    would change the share), the (path, text) dedupe (each line twice), each kind that is no
    work record and each work record off the milestone, the PR-to-issue step (a PR linking
    another issue, none), the side (a process area, no label, two labels, an unknown one), a
    closed issue's labels, the 14/13-of-20 boundary, the split's 2/3-of-12 boundary and its
    small-`n` cases, each fallback, the `exit-path` order, the Ops rank and each set it refuses,
    the override and its near misses, and rule d's ops terms. What the tests can't see: the live
    `gh` command line of input 19 (checked by hand when #807 merged: the list holds `labels`);
    whether a live step 10 pick writes the sixth pick-log field (`--from` writes no log, so only
    `log_line`'s unit test covers the format, and a decision that dropped the field would pass);
    and a record whose PR is older than `prs.json`'s 200 (read as an issue number, left out).
  - Step 11's rerun: what broken implementation still passes? Each is a hand mutant that fails
    a test: comparing the creation day instead of the minute (an issue at 00:04:59 after a
    record at 00:04), the oldest record's minute (two records bracketing the issue), counting
    lines instead of files (one file listed twice, one file with two records), `<=` 3, `>`
    instead of `>=` (00:05:00 exactly), dropping the `+ 1` minute, each filter of *new* (each
    label, the milestone, in flight), skipping a name without a time instead of reading it as
    the end of the day, a dropped `-` or digit check, `MM` = 60 accepted, any word
    `planner`, any day, an unchecked `createdAt`, and dropping the dependency filter (#478: an
    issue whose `Depends on:` names an open issue). Equivalent ones: taking the last file
    instead of the newest (the files are a set sorted by path, and a path's day directory is
    fixed, so the last is the newest minute; a last-*listed* rule is caught by the bracketing
    fixture listed newer first), and `HH` = 24 accepted (it reads past the day's end, so no
    issue created by `now` is new, as for a name without a time). What the tests can't see:
    the live `createdAt` field (checked by hand on the live command, see the PR), and whether
    the Planner readies the issue (ops/tick/planner.md step 2).
  - Labels and `Depends on:` lines are written by the agent account, so a session can move work
    up or down the queue by editing them (ADR 0011 Consequences); the journal shows the pick.

## Accessibility
Not applicable (CLI).

## Platforms
macOS and Linux (`gh`, `git`, bash for the feed script).

## Performance
Nine `gh` calls (#807 retired `pr-files.json`, the slowest at about 9 s), one more per blocked issue updated in the last 7 days and one (all pages) per open agent design PR, three `git` commands
plus one `git ls-tree` per open agent PR and one `git cat-file` per journal file of the last 7
days, two more for `ops/QUEUE.md`, and the feed script (which makes its own); a few seconds.

## Tests
`xtask/tests/next_session.rs` runs the binary with `--from` on fixtures built from a base set
of inputs where no step before 11 applies (→ `planner`):
- one test per step and sub-case that selects it, with the expected first line, and its near
  misses that must not select it;
- `step1_guard_space_before_the_tag` (#217): a body that starts with U+001C to U+001F and the
  tag is agent text in a feed issue, comment, review comment and review line, a closed owner
  issue and an `owner-work` route, while U+200B before it (and U+001B, in the feed lines) stays
  owner text; a feed `body` that is a number, a list or missing is exit 1, and `null` is an
  owner item. `xtask/src/tag.rs`'s unit tests pin the stripped set against Rust's `White_Space`
  over every code point;
- precedence: all steps apply, then each is removed in turn and the next one is picked;
- exit 1 for each malformed input and a missing `--from` file; exit 0 with a missing
  `judge-alarm-since` (and `nightly-jobs.json`, read as red);
- #638: step 2's nightly exception (for `schedule` and `workflow_dispatch`, with the note,
  also next to a warning annotation and a failure annotation that names no exit code) and
  each of its red cases above (exits 1, 75, none, 4 with 1, the messages `… code 4` and
  `… code 41.`, the exit-4 message at level `notice`), a push run or a `timed_out` nightly with
  a jobs file, a jobs file left unread behind a newer green run, and the exit-1 inputs; a unit
  test of the live input: the two calls and the composed text for a failed nightly, one call
  and `[]` with no failed `project-nightly` job, no call for a push failure, a `timed_out` or
  green nightly or a broken `runs.json`, and a failed call failing the input; step 5's nightly term with
  `bug` and `perf`, and its misses (another label, an untagged body, no signature line, the
  prefix mid-line, a skip label, a `security` label, in flight), its order (a crash first, flaky first, lowest
  number, before a leftover worktree) and its brief; the work mix leaves out `design product
  v1`, `design product v1 #N` and `design product #N`, and not `design #5`, `design products
  #5`, `Design product #5` or `designproduct #5`; exit 1 for a usage error;
- step 11's rerun (ADR 0015): with a record `0004-planner.md`, an M0 issue created at
  `00:04:59` is `idle` and at `00:05:00` is `planner new-issues` (also later that day; not one
  of yesterday), with the whole brief (two new issues, lowest first, no title); a Planner record
  only yesterday is `planner`; `planner due` counts (at `03:00:59` and `03:01:00`); each of
  `ready` (with an open dependency, so step 10 doesn't take it), the skip labels,
  `in-progress`, `design`, `design-pending` and `design-product` stops it, and other labels
  (`bug`, `discovery`, `readyx`, `Design`, `design-products`) don't; an `Ops` issue, an `M1`
  issue and one with no milestone; in flight (an open PR) and not (a merged one); a
  `Depends on:` line naming an open issue (alone, with a closed one, in bold) stops it, and a
  closed one, no line and the phrase mid-line don't, and of two new issues where one depends on
  the other only the one it depends on is listed (#478); a ready issue
  and an owner issue outrank it; 2 Planner files today rerun and 3 are `idle` (the base's
  `planners` and `Planner` files don't count), one file listed twice or holding two records
  counts once, yesterday's file doesn't count, and `planner due` and `planner new-issues` are
  among the 3; two records bracketing the issue, in both list orders (the newer decides); ten
  names without a valid time (`planner.md`, `2460-`, `0060-`, `2400-`, no `-`, three or five
  digits, `0500.md`, a letter, a leading `-`), alone and next to a valid one, are the end of the
  day, and `0000-`, `0500-`, `0558-`, `0559-` and `2359-` are read; a `createdAt` missing,
  null, a number, empty, with a space or without the `Z` exits 1, also when step 1 picks; the
  precedence test has a `planner new-issues` entry between step 10 and `idle`; a unit test
  reads the minute and the day's count;
- step 11: `idle` from a Planner record dated today in any line order, `planner` without one;
  near misses: a Planner record dated yesterday or tomorrow, `planners`, `Planner`, `planner`
  as a later word, a worker record, an empty file (which is `planner due` since step 8: no Planner record in 7 days); the day boundary at midnight UTC and one
  second before; an earlier step outranks `idle`; malformed lines (no tab, text not starting
  with `- Session: `, a malformed line after a Planner record dated today, a path not `ops/journal/YYYY-MM-DD/<name>.md` in six ways) exit 1 whatever is picked;
- steps 7 and 10: each record kind, product path and incident with its near misses (a changed
  record, a 3-digit name, a path that only starts like a product path, a revert before the
  retro record, a tag at the retro record's second, 2 blocked issues, an `unlabeled` event,
  each skip label, an open dependency, a non-current milestone) and the audit's 7-day boundary
  at the second it is reached and one second before;
- step 7's daily retro (ADR 0018 Verification): a record at `2026-11-28T23:59:59Z` with `now`
  at `2026-11-29T00:00:00Z` is due and one at `2026-11-29T00:00:00Z` is not (a 24-hour age
  fails this pair); a record on another UTC day 30 minutes ago is due, one 23 hours old on the
  same day is not, one second before the next midnight is not and the midnight is; a record
  dated after `now` is not due; no record is due at once with its reason; the same fixtures
  under `TZ` set to `Asia/Ho_Chi_Minh` (+07:00), `Pacific/Honolulu` (-10:00) and `UTC` give
  the same picks; an incident after a record dated today is due (the incident tests' base);
  step 7 before step 8 (no retro record today and no Planner record in 7 days: `retro due`;
  the near miss, a retro record today: `planner due`); the slot in flight holds it;
- step 3's hold (#295): a failing PR whose newest owner command is `/hold` is not picked and
  the brief notes it; near misses: `/release` after the `/hold` (by `createdAt`, whatever the
  list order), a tagged `/hold`, a `/hold` by another author, a body that only contains
  `/hold` after other text, a hold on another PR number; an equal `createdAt` goes by list
  order; a `/holdx` body counts as a hold (the workflow's prefix match); `/Release` or `/Hold`
  after a `/hold` releases it, and a body with the tag in other case is no command; step 1:
  an owner issue linked by, or an owner comment named in, a held failing PR is not picked,
  and two held PRs are noted lowest first; a malformed
  `holds.json` (no `comments`, no `createdAt` on an owner command, an owner command's `createdAt`
  not in GitHub's `YYYY-MM-DDTHH:MM:SSZ` form, a PR listed twice: #314) exits 1;
- step 6 (#275): a `needs-design` PR is picked and not step 3's, lowest number first, after a
  failing PR without the label (step 3); near misses: `needs-designx`, `design`, `Needs-design`
  (step 3 picks them), each skip label on the PR and on its issue, a merged or closed PR, an
  `owner/` branch, an untagged PR, a held PR (none picked); a PR without a `Closes` link has no
  issue lines; the whole brief. Step 1: an owner issue it closes and an owner comment its body
  names are not picked, and are without the label. A `design` and `ready` issue in any
  milestone, none, or claimed is picked, lowest first, after a `needs-design` PR; near misses:
  `design` alone, `ready` alone, `design-pending`, each skip label, linked by an open PR (picked
  when the PR is merged or closed); the whole brief. The precedence test has a step 6 entry
  between steps 5 and 7 (its issue term), and a `needs-design` PR loses to main red, the
  scheduler bug, a crash, a `sev:high` security issue, a flaky test and a leftover worktree and
  wins over a due audit; step 10's `design` near miss is now step 6's pick (step 10's own
  `design` skip is defensive only: step 6 takes any such issue first);
- step 3's one pick for every due design PR (#896, `step3_design_window_batch`): two due PRs in
  reversed list order give the lowest's first line, the several-PR `Rule:` line, both PRs and
  their issues in the Load list and one `design window due` note each (the whole brief); two
  closing one issue list it once; an approved PR and one past its window each get their own
  note; near miss: the second PR still in its window gives the one-PR brief with no such
  note; 26 due list the lowest 25 and note one not listed, 27 note two, 25 due note none; an
  approval that counts on the 26th due PR leaves step 1 (the pick stays the design window's),
  and without it the feed's comment is the owner feed's;
- step 3's design window (#314): an agent design PR whose issue carries `owner-todo` is picked
  with its whole brief (and without a `Closes` link, without the issue line); each start time
  being the latest (the newest of two ready events in either list order, `createdAt` with no
  ready event, the newest of two `ai-review` successes, the owner's last `/release`, a `/Hold`
  release) at exactly 24 hours (picked) and one second less (not); a ready event wins over a
  later `createdAt`; near misses: a non-owner, tagged or prefixed `/release`, a release on
  another PR, other timeline events, a pending `ai-review` or another context's later status
  (all still picked); a draft, auto-merge on, held (noted), no `ai-review` success, an
  `ai-review` failure, a failed check, a conflict, no label, `designx`, `Design`,
  `needs-design`, each skip label on the PR, untagged, merged, closed, an `owner/` branch, no
  `design-ready.json` entry (none picked); a failing design PR whose issue has no skip label
  is `own-pr`; lowest number first, and a waiting lower PR doesn't hide a higher one; a failing
  PR, the scheduler bug and main red win over it, and it wins over a crash; malformed
  `design-ready.json` (12 shapes, also with no design PR open) and `prs.json` (`isDraft`,
  `autoMergeRequest`, `createdAt` wrong or missing; an open design PR's `ai-review` success
  without or with a malformed `startedAt`, which a PR without the label doesn't need) exit 1;
  `design-window #N` is a PR for the work mix; and (#373) the `ai-review` success counts from
  the triage comment its `targetUrl` names: a success re-posted after the window passed that
  links a triage at exactly 24 hours is picked and one a second later isn't, also with the
  status earlier than the comment; with two triage comments, the linked one counts in either list order (the new one linked: a restart, as after a non-record push and a new round; the old one linked: kept, as after a record-only re-post); an owner `/release` after the triage still restarts it; near
  misses (the status time counts): no such comment, a null or absent `targetUrl`, a link to
  another comment, another author, a review comment (not a triage), an untagged or indented
  header, the triage listed under another PR; a triage comment without `url` or with a
  malformed `createdAt`, and a `targetUrl` that isn't a string or null, exit 1. Hand mutants of
  the PR-number key, the author check and the header check each fail a test. Hand mutants of every filter (draft, auto-merge,
  failing, parked, skip label, `<=` to `<`, `all` to `any`, the release, the review time, the
  newest ready event, the missing entry, the event filter, the review state, context and
  newest, `createdAt`, the duplicate check, the record word) each fail a test, except two that
  are equivalent: the release lookup ignoring a newest `/hold` (that PR is held, so never
  picked) and a looser label test in `design_label` (the review time is read only for the exact
  label, so such a PR is never picked); and (#631) the linked triage counts only with known
  pushes, none at or after it other than record changes: no push, record pushes after it and
  in its second, and another push a second before it are picked; another push after it, in its
  second, or before a later record push, and unknown pushes are not; with an `/approve` after
  the triage and a push after the approval (Codex's CX.1 fixture), a record push keeps the
  approval and another push or unknown pushes void it; a `pushes` member that isn't an array,
  an entry without `at` or `record`, a malformed `at` and a `record` that isn't a boolean exit
  1. A hand mutant dropping the push filter, or `<` to `<=` in the comparison, fails a test;
- step 3's failing design PR (#372): a design PR that conflicts or has no `ai-review`
  success, whose issue has `owner-todo`, is `worker own-pr #N` (the existing window test's
  failing cases changed from `planner` to that pick); near misses: `blocked` or `deferred` on
  the issue (with or without `owner-todo`), a draft (with `owner-todo`: not picked; without:
  picked), no label, `designx`, `Design`, each skip label on the PR, held;
- step 3's `/approve` (#372): a design PR an hour into its window is picked with an approval
  at the review's second and after it, not one second before; the whole brief with the
  approval's `Rule:` line; `/Approve`, `/APPROVE`, text after a space, a second line, a tab
  count; near misses: another author, a null author, the tag (any case), `/approved`,
  `/approvex`, `ok /approve`, ` /approve`, `approve`, an approval on another PR; a `/hold`
  after it and an approval after a `/hold` (held, noted); a `/release` after it; an approval
  after a `/release` in either list order; equal times by list order; other comments after it;
  a record-only re-post linking the triage the owner saw keeps it, an unlinked later status
  and a new round's later triage end it, an unreviewed push is `own-pr`; a draft, auto-merge
  on, a skip label on the PR, no label, an `owner/` branch, `blocked` or `deferred` on the
  issue, no `design-ready.json` entry (none picked); an approval with an empty or malformed
  `createdAt` or no `url` exits 1. Step 1 (R1.1): with the approval in the feed, one that
  counts is step 3's pick, while one before the review, after a `/hold`, followed by a
  `/release`, on a draft or conflicting PR (which, green again on the same review, is then
  step 3's by it), or older than the review of a PR picked by its window is
  `worker owner-comment <url>`, and another owner comment on the PR stays rule a's, also next
  to a newer approval that counts. Hand mutants of the review-time comparison (`>` and dropped), the
  newest-command rule, the draft exemption, the issue-label rule, the word boundary, the tag,
  author and case checks, the hold/release counting, step 1's skip and its approval-only
  filter each fail a test;
- step 3's `owner/` branch (#298): a failing PR on `owner/<x>` or the bare `owner/` is not
  picked, its linked issue stays in flight, and the brief notes it once without the branch
  name; near misses: `t/301-y`, `owner`, `owners/x`, `Owner/x`, `t/owner/x`, ` owner/x`,
  `x-owner/y` (all picked); a merged or closed owner PR is not noted and doesn't hold its
  issue; a green owner PR is noted; a held owner PR gets both notes; step 1: an owner issue
  the owner PR closes and an owner comment its body names are not picked;
- step 7's slot in flight: an open PR linking an `audit` or `retro` issue holds that term only
  (failing: step 3 picks it; with `owner-todo` on its issue: nothing), with near misses (the
  other label, a longer label, a merged, closed or untagged PR, no `Closes` link, a closed
  issue, the label on the PR instead of the issue), and the notes' text;
- step 8: `planner due` with no `queue.md`, and for each near miss of the `Milestone:` line
  (another milestone, `M01`, `M0x`, lower case, a leading space or `- `, no space after the
  colon, an empty file, a later matching line after a non-matching one), `planner` with the
  line trimmed or without a newline; the reason text for each term and both together, without
  the file's text; the current milestone moving to M1; no current milestone; the 7-day term at
  6 and 7 days and a record dated tomorrow, `planner due` as a Planner record and the other
  kinds as near misses, the window at the last second of a day and at midnight; the once-a-day
  bound (a `planner due` record today turns both terms off and step 11 into `idle` when no issue is new since it, and step
  10 picks again); step 8 after steps 1 to 7 and before step 10 (a second pass of the precedence
  test without the `idle` entry and with no `queue.md`); a `queue.md` that isn't UTF-8 is exit 1;
- step 8's close term (#526): with M0 empty and a Planner record today at 05:00, `idle`; an
  M0 issue closed at 05:30 and at 05:00:00 (the record's minute start) is `planner due`, at
  04:59:59 `idle`; near misses: closed in M1, `closedAt` null, an open issue left in M0; the
  covering record is a Planner one (`planners` doesn't cover; a name without a time and one
  in the event's own minute don't; `planner new-issues` the minute after covers); without a
  record today it is due alone; the
  full `Rule:` line and the added Load entry; a finished `schedule` and `workflow_dispatch`
  run (due) and a `push` run, an `in_progress` one and one finished before the record's
  minute (`idle`); `docs/milestones/m0.md` on main (due), `m1.md` and `M0.md` (`idle`); the
  newest of two events decides in either input order (one covered, one not: due; both
  covered: `idle`), and the reason names it (a tie names the issue); of two commits changing
  `m0.md`, the newer decides; with three Planner records today (the cap) an event is still
  `planner due`. (#859) With a notice for M0 open: a window that ended after the record, at
  `now`, and an owner `/approve` are `idle` (due before #859); an M0 issue closed in the
  notice's own second and after it is due; near misses: one second before it, in M1, still
  open, after it but covered; a nightly and `docs/milestones/m0.md` after the record are
  `idle` with the notice and due without it; an untagged notice and one for M1 are no notice
  (a close one second before them is due). Of two tagged owner-account notices listed highest
  first (`owner-open.json` in both orders), the lowest number decides (filed after the close:
  `idle`; before it: due); the notice reason and the `gh issue view <N> --comments` Load
  entry are pinned (and absent without a notice). A stranger's tagged notice (not in
  `owner-open.json`) alone is `idle`; next to an uncovered close it is passed over (due, the
  reason names the close and not the stranger's issue), and the same issue listed there is
  the notice (`idle`); the owner's #901 filed after the close next to a stranger's #899 filed
  before it is `idle`, and in the other order due, naming #901 and never #899 (#774). Exit 1
  for `closedAt` missing, a date only or a number, a nightly without or with a bad
  `updatedAt`, an `owner-open.json` entry without `number`, and a notice's bad `createdAt`
  (exit 0 when the same issue is a stranger's); exit 0 for a `push` run or a running nightly
  without `updatedAt` and a comment of any kind without a time; unit tests of the time parse
  (each field's bound) and a record's start (a name without a valid time is its day's start);
- step 8's Design: product (#249): `design product v1` with the base log minus its
  `docs/PRODUCT.md` line, and its full brief; the newest commit decides (`D` on top is v1;
  `M`, `T`, `A` on top are present, also over an older `D`; `D` over an older `A` is v1); near
  misses of the path (`docs/PRODUCT.md.bak`, `docs/product.md`, `PRODUCT.md`,
  `x/docs/PRODUCT.md`, a quoted path) are v1; v1 with open `design-product` issues: the lowest
  one without `ready` with its brief, a ready one alone → plain v1, any waiting one (each skip
  label, an open dependency, also beside a workable one or a ready gap issue) → nothing with
  the note, a waiting ready gap issue (each skip label, an open dependency) beside a workable
  v1 issue → that v1 issue (#313), an issue with another label → plain v1; with the file present, the lowest ready
  `design-product` issue in any milestone or none, its brief, and that it wins over a ready
  Worker issue; a closed dependency; near misses (not `ready`, each skip label, an open
  dependency, `design`, `design-products`); a ready `design-product` issue in M0 is never step 10's; while the file
  is missing a ready product issue is never picked; the slot rule (an open PR linking a
  `design-product` issue with `owner-todo` holds both terms with the note; a failing one is
  step 3's; near misses: the `design` label, another issue, no `Closes`, merged, closed,
  untagged, the label on the PR); `planner due` wins, and the note still shows; the
  precedence test's step 8 entry between `retro due` and step 10, and its second pass, where
  `planner due` wins over it;
- the work mix (ADR 0027 clause 8, #807): 14 of 20 work records meets the budget, 13 of 20 is
  below it (`planner due`, its reason and the note), 20/20, 0/20, 19 work records (not
  measured), all three step 8 reasons together, the note only on Planner picks, no current
  milestone, a Planner record dated today (idle); the newest 20 by path whatever the line
  order; a duplicated line counted once and a different line in the same file counted; every
  kind that is no work record (Design, Planner, audit, retro, owner feed, `design-window`,
  `main-red`, a leftover worktree, an interactive `none (…)`, malformed words, an unlisted
  number) and the work records off the milestone that push milestone records out (each owner
  word, `crash-security`, `scheduler-bug`, QC, an Ops issue); each Worker step, QC and owner
  instruction on the issue, a PR by `own-pr`, `owner-routed` and a PR URL in any state; the
  issue in another milestone, in none, in a process area (in the window, not milestone work);
  no, an unknown or two `area:` labels and an unlisted issue (left out, not measured); a closed
  issue counted by its labels; a PR linking another issue or none; the current milestone
  moving to M1; `work_target`'s unit test: each work word and URL form and its near misses
  (another repository, a commit URL, trailing letters, no digits, `http`, 20 digits);
- step 10 (ADR 0027, #807): the split's boundary (2 of 12 Ops picks `Ops`, 3 doesn't; only the
  newest 12 count; `n` = 3 with `o` = 0 and 1; `n` = 0), owner instructions on a process issue
  filling the Ops share, the rule text both ways, `[capacity]` deciding the share; each
  fallback (Ops due but empty, product empty) and both empty (step 11); the product queue's
  `exit-path` first; the Ops queue's order (`ops-sev:high`, tier 1, tier 2) and every label set
  it never takes (tier 3, medium, low, a tier with `ops-security`, two tiers, none), the
  stranded note, a product-area issue in `Ops` taken by its tier; the override before both
  queues whatever the split, and its near misses (not ready, skipped, an open dependency);
  rule d's ops terms (`ops-sev:critical`, ungraded both ways taken; high, medium, low, a tier
  and a wrong case not); the pick log's sixth field on a step 10 pick and five fields
  otherwise (`log_line`'s unit test); malformed `all-issues.json` (no `labels`, `labels` not a
  list) and `areas.toml` (no `[capacity]`, a window that isn't a multiple of the share) exit
  1, also when step 1 picks;
- parked items (#679), `step1_leaves_out_a_parked_owner_item`: the #510 sequence of
  2026-11-29 (the comment at 02:02:56, its picked up reply at 03:08:32, `blocked` and
  `owner-todo` added at 03:22:58, PR #551 failing) gives `planner`, with the Notes line; the
  same without its timeline picks it (the loop); either label alone parks it. Near misses
  (picked): a picked up reply after the label or at its second (one second before it: parked),
  a second reply after the label; a label carried since before the pick-up (parked once it is
  removed and added again after it); the label removed (`unlabeled` events, the label gone);
  no picked up reply, one for another URL, for the URL with a digit added or by
  another login, the reply on the PR's timeline instead of the issue's; the label not carried
  (`ready`, `deferred`), carried but added before the comment, and an old `blocked` event when
  only `blocked` is carried (parked again once the newer `owner-todo` is carried too); the
  comment at the label's second (picked) and one second before it (parked); owner text on the
  issue or on its PR at or after the label (the older item picked), one second before it
  (that text picked) and on another issue (that text picked). A comment on the PR is parked
  by the label on its linked issue or on the PR itself, not with neither; a comment on the
  issue with the label on its PR only is picked. `parked_json_malformed_exit_1`: each
  malformed shape and a missing file exit 1; an unknown event kind is ignored. Unit tests in
  `xtask/src/next_session/parked.rs`: the URL number (issues, pull, other repo, no anchor,
  non-digits, overflow), the candidates (a PR comment with its PR and linked issue labeled
  gives two numbers, also when only the issue is; repeated numbers once; none unlabeled) and
  the trimmed timeline (kept events, every dropped kind, two pages,
  each parse error);
- the repeat-pick alarm (#680), `step1_repeat_pick_turns_into_owner_repeat`: the #510 item
  with no log is picked and its state noted; two log lines of it with that state pick
  `worker owner-repeat <url>` with the times note and the TICK load line; exit 2 lines between
  don't break the row; an unrelated PR or owner text on another issue leaves the state as it
  was; an earlier alarm with another state doesn't stop it. Near misses (picked as before): one
  earlier line, another pick between, an older four-field line, another state on either line,
  another item (the URL with a digit added); an `owner-repeat` line with this state before,
  between or after the two picks (once per item and state); a label added to or removed from
  #510, PR #551 out of draft, new owner text on #510 or on PR #551, and a PR that only names the
  URL (no `Closes #510`) out of draft. `step1_repeat_pick_of_a_pr_comment`: a comment on PR
  #300 repeats, and a label on #301 (the issue it closes) or owner text on #301 changes its
  state; a comment on merged PR #299 (its issue closed, so the alarm's label parks nothing)
  alarms once, then is picked as before after two more unchanged picks.
  `step1_repeat_pick_of_a_route_issue` (#689): route #52's pick, as `worker`,
  `design-technical` and `design`, repeats into `worker owner-repeat #52` with the times
  note, the TICK load line and no `ops/tick/` line; an unrelated PR leaves the state. Near
  misses: `in-progress` on #52, a closed PR closing #52, another pick between, the same state
  under route #53; with `owner-todo` on #52 nothing names #52.
  `step1_repeat_pick_of_a_pr_route` (#689): PR route #340 (closes #301) repeats into
  `worker owner-repeat #340`; a changed check rollup (still failing) or a label on #301 keeps
  the route pick, and `owner-todo` on #301 parks the PR.
  (#694: these two use review bodies, the only per-item comment pick left; the comment and
  issue forms they used are owner-feed picks.) `step1_repeat_pick_of_an_owner_issue` (#694):
  an owner issue's `owner-feed` pick gets no state note and no alarm after two legacy
  `worker owner-issue #900` lines with a state, or two `owner-feed` lines; a `planner` pick
  logged twice gets no state note. `picks_tsv_not_utf8_exit_1`. Unit tests in
  `xtask/src/next_session/repeat.rs`: the item of each first line, the three route types
  included (and 22 that name none),
  the row (exit 1 and 2 lines skipped, no final newline; an earlier alarm with this state, with
  another state, of another item) and its near misses (a bad time, an uppercase, short, long or
  non-hex state, a sixth field), and the FNV-1a 64 test vectors; in
  `xtask/src/next_session.rs`, the live tail read in a fresh repository (no file, a small file
  whole, exactly 65 536 bytes whole, one byte more from the next line start, a line starting at
  the tail's first byte kept whole, non-UTF-8 bytes replaced, `ops/state` as a file read as no
  history with the warning's reason naming the file) and the fifth log field;
- owner routes (#685, ADR 0020 Verification), `step1_owner_routes`: a tagged route by the
  owner with the line picks `worker owner-routed #52` instead of the comment, `design-technical
  owner-routed` with `design`, `design owner-routed` with `design-product`; near misses keep
  the comment's pick: a stranger's route, no author, no `owner-work`, an untagged entry with the
  line, another URL, the URL then a digit, the line mid-text, a closed route (absent). Lines
  naming a comment not in the feed, a pre-floor one, a review body (the review still picked) or
  an owner issue's URL (the issue still picked) route nothing. A route with a skip label, or
  linked by a green open PR, picks nothing (the item stays routed); linked by a failing one,
  step 1 picks the PR as `worker owner-routed #320` (#686; step 3's `own-pr` before). The lowest route first, and a route before an unrouted owner issue.
  `step1_owner_issue_routes_itself`: an untagged owner issue with `owner-work` picks `worker
  owner-routed #250` (`design-technical` with `design`); handled, a skip label, or not in the
  feed picks nothing; without the label it is `owner-issue`; the brief's Load list and routed
  note, and an unrouted owner comment on #250 picked before it.
  `step1_route_waits_for_an_unrouted_item_on_it`: a comment on #52 (an `/issues/52` URL, and a
  `/pull/52` URL, which tests the segment though GitHub gives an issue no inline comments) is
  picked before route #52; one on #5 or #520 isn't on it; once handled the route is picked.
  `step1_route_line_naming_a_counted_approve_routes_nothing` (R1.1): a line naming an owner
  `/approve` that step 3 counts leaves step 3's `design-window` pick; one given before the
  review it would cover is routable, so the route is picked.
  `step1_owner_work_malformed_exit_1`: each malformed shape (not an array; `author`, `body`,
  `labels` missing; `number` a string; `labels` not an array, a label without a string `name`;
  `author` without a string `login`; `body` null) and a missing file. Unit
  tests in `xtask/src/next_session/routes.rs`: the exact line (whitespace before, text after a
  space, a digit or `#` after, text before, no space after the colon, a bare URL), the number
  an item sits on, and the pick word per label; `work_target_words` in
  `xtask/src/next_session.rs` (#807): `worker owner-routed #N` is a work record (ADR 0027
  clause 2), and the Design `owner-routed` picks are not;
- PR routes (#686, ADR 0020 Verification, *routed PRs* and *suspension*, PR half):
  `same_as_step3` reruns a fixture with its first PR's body given the line for a feed comment
  and asserts the routed run picks `worker owner-routed #N` exactly when the plain run picks
  `worker own-pr #N`, and otherwise what the plain run picks. Every open agent single-PR
  fixture of `step3_own_pr`, `step3_conflicting_pr` and
  `step3_design_pr_failing_in_its_window` runs through it (#686 R1.1: each CheckRun
  conclusion, a judge `FAILURE` or `ERROR`, `ai-review` pending or another context's
  success, each `mergeable` value, the design PR's issue with `blocked` or `deferred`, a
  draft with and without `owner-todo`, no `design` label, held, and each skip label on the
  PR or its issue; a merged, closed or untagged PR is no route, so those stay plain).
  `step1_routed_prs_follow_step3` runs it for: green (no pick); no checks, no `ai-review`,
  a failing check, a conflict (picked); a skip label on the PR, `needs-design`, an `owner/`
  branch, held (no pick); each skip label on the linked issue (no pick), and none (picked);
  a routed PR #340 before an unrouted failing #339 in step 1, while step 3 alone takes #339
  first.
  `step1_route_issue_prs`: a failing PR linking route issue #52 is picked ahead of main red,
  and the same with an untagged owner issue labeled `owner-work` as the route issue; green,
  main red is picked; the route issue labeled `owner-todo` (no pick of either); a linked issue
  that is no route leaves the comment its own pick; route issue #52 before routed PR #340, and
  #340 before route issue #400; the brief's Load list and the PR's routed note, and for a PR
  that only links route issue #52, #52's item in its Load list (#686 R1.6), and for a PR
  with its own line for that item that also links #52, the item loaded once (#686 R2.1).
  `links_every_closes_line` (*Links*, #906): PR #340 whose second line is `Closes #<n>`, after
  `Closes #9`, links #<n> in each test that reads *Links*: route issue #52 (green, no pick;
  failing, picked as the route, its Load list `gh issue view 9`, `gh issue view 52`, then #52's
  item; a fresh unrouted owner comment on #52 sits on it and suspends it, so the owner feed is
  picked at once, while one on #53 leaves the PR its pick), closed owner issue #173 and open owner issue #250 (no owner
  feed pick), ready issue #701 (no pick), and in-progress issue #312 in the status (`(PR
  #340)`); near misses for each of the four picks: the line as `closes #<n>`, the number with a
  `0` added, the PR closed (each picks the issue as if no PR linked it), and for the status the
  line as `closes #312` (`no open agent PR closes it`). Each of the six `links` calls, and each of
  the PR route's three readings of its route issues (the sits-on test, the suspend term, the
  Load list), reverted to the first line alone fails it. The unit test `closes_link` reads every line in order and
  skips a quoted or lowercase one.
  `step1_routed_design_pr_in_its_window`: a failing design PR in its window, not a draft, its
  issue with the window's `owner-todo` (picked as the route), and as a draft (no pick).
  `step1_routed_pr_waits_for_an_unrouted_item_on_it`: an owner comment or inline review
  comment on routed PR #340 is picked first, failing or green (no quiet period until ADR 0020
  task 2); one on #34 or #3400 isn't on it; a comment on route issue #52 that the PR links is
  picked first, and once the PR's body routes it too the PR is picked (no new route issue); the
  same comment while #52 is no route issue doesn't stop it; once the comment on the PR is
  handled the PR is picked again; a comment on route issue #321 (labeled with its window's
  `owner-todo`) whose linking design PR #320 is in its window, not a draft and failing is
  picked at once, and without it the PR is picked (#686 R1.3). Existing assertions that changed
  with it: `step3_skips_a_pr_on_the_owners_hold` and
  `step3_skips_the_owners_own_pr_on_an_owner_branch` now expect `worker owner-routed #300` for
  the unheld, `t/` branch case (the failing PR's line routes the comment); the two #551
  fixtures of `step1_leaves_out_a_parked_owner_item` and
  `step1_repeat_pick_turns_into_owner_repeat` name the comment without the line, so they keep
  testing the per-item terms, and the parked test adds the line form (routed: no pick, with or
  without the timeline);
- review bodies first (#687, ADR 0020 Verification, *review bodies*),
  `step1_review_bodies_first`: an owner review body on agent PR #41 (which links #60) is
  picked as `worker owner-comment <url>`; a pre-floor one isn't; it goes before an owner issue
  and before a route issue (without the review, the route); on a failing routed PR the review,
  not the route; named by a green open agent PR's body no pick, by a failing one picked. An
  older owner comment on `/pull/41` (a conversation comment, an inline review comment) or on
  `/issues/60` is picked first; the same comment newer, or before the floor, leaves the
  review first; one on #42, #61, #4, #410 or #6 doesn't hold it back; in the same second the
  URL order decides (`…/issues/60#…` before `…/pull/41#…`); without PR #41 in `prs.json` a
  comment on #60 doesn't hold it back, and one on `/pull/41` still does; a pending owner
  issue #60 that failing PR #41 closes doesn't hold it back, and without the review, #60 is
  picked; the older comment once routed (by a parked route issue)
  or held by a green PR's body leaves the review first; of two reviews the oldest, held back
  only by its own PR's older text; and the brief's waiting note. A handled review (a `done:`
  reply) and a stranger's or tagged one are not in the feed (`ops/driver/owner-issues.sh`
  drops them), so they need no fixture here. No existing assertion changed: no fixture had a
  review body next to a route or an owner issue;
- the idle brief's waiting note (#481): with the day's 3 Planner runs spent and two new issues,
  `idle` with the line listing `#702, #703` and no title; near misses: an issue filed before the
  newest run and one with an open dependency (idle, no line), and 2 runs (`planner new-issues`,
  no line);
- the pick log (#481), live runs in fresh git repositories under `CARGO_TARGET_TMPDIR` with
  `GIT_CEILING_DIRECTORIES` so no run reaches the real checkout (no feed script there, so each
  run is exit 2): two runs append two lines `<time>\t2\t\t\t`, the exit code and empty stdout
  unchanged; runs from a linked worktree and its subdirectory write the main checkout's file
  and nothing in the worktree; `ops/state` as a file, and a directory outside any repository,
  warn on stderr and keep exit 2; a `--from` run inside a repository writes nothing (and
  nothing on stderr). The `usage_and_live_failure` live run sets `GIT_CEILING_DIRECTORIES` for
  the same reason. Unit tests build the line from a decision: an idle pick with and without
  waiting issues, a Worker pick, exit 2 and 1 (no pick, no error text), control characters as
  spaces, a first line at 512 bytes kept, one past cut, a 2-byte character across the limit
  dropped whole, five fields and one newline, a step 1 pick's state in the fifth; two appends to a new `ops/state/`; the common-dir
  parse (an absolute path with and without its newline; empty, relative and `/` are errors);
  and `run`'s last step (`finish`) in a fresh repository: not live writes nothing, live writes
  `0 idle #702,#703`, `0 planner` and `2` for an error, returning the brief or the error
  unchanged. A live run that reaches exit 0 isn't run end to end (it needs every `gh` and `git`
  input faked); `finish` takes the decision `run` makes, and the log reads the same `Pick`
  whose waiting list the brief's note prints;
- the outcome line (#711): `outcome_noop_closes_the_newest_pick` runs the binary in a fresh
  repository: a live run (exit 2), then `--outcome noop` exits 0, appends one three-field line
  `<time>\tnoop\t<that pick's time>` and prints it; `--outcome done`, a bare `--outcome` and
  `status --outcome noop` exit 1 with no stdout and leave the log as it was. Unit tests:
  `parse_mode` (`--outcome noop`, none and `--from d` are the scheduler's; near misses
  `--outcome`, `done`, `NOOP`, an extra word, with `--from` either side, bare `noop`, bare
  `--from`; `status`'s `parse` rejects the flag); `log_outcome_at` in a fresh repository (no
  log yet: an empty third field; after a pick line: its time; after a line longer than the
  tail with no newline: a leading newline and an empty third field; a clock error and
  `ops/state` as a file: empty stdout, the log unchanged); `now_secs` reads the real clock
  (a value from 2026 to 2100, so a constant fails);
  `outcome::closes` (the newest pick line, exit 1
  and 2 lines included, an outcome line after it passed over, a partial last line; nothing
  for an empty log, outcome lines only, code `3`, `00` or empty, a bad time, one field) and
  `outcome::line` (with and without a pick, no log, a file ending inside a line with and
  without a tail);
  `repeat::outcome_lines_are_no_picks` (outcome lines between and after two picks of one item
  still fire the alarm; outcome lines alone, or around one pick, fire nothing);
- unit tests in `xtask/src/next_session.rs` for the `FLOOR` line, the done: URL match, the
  ISO time form, the `Depends on:` parser, the journal listing over several days, the
  `ops/QUEUE.md` listing line, the `Milestone:` line and the record words of the work mix
  (`design-window #N` among them, and `owner-feed`, #694);
- the owner feed (#694, ADR 0020 Verification, *the pick* and *suspension*):
  `step1_owner_feed_quiet_period_and_trickle_bound`: two comments 30 and 10:00 minutes old
  pick (the quiet period), 30 and 9:59 wait; 60:00 and 0 pick (the trickle bound), 59:59 and
  0 wait; one comment at 10:00 picks and at 9:59 or a minute in the future waits; the waiting
  notes, the reason notes, the Load list and the Rule line; an owner issue beside a fresh
  comment picks at once, and the same issue handled leaves the comment waiting.
  `step1_owner_feed_lists_at_most_25_items`: 25 comments are listed with no note; 26 list the
  oldest 25 and note one more. `step1_owner_feed_suspension_at_once`: a fresh comment on route
  #52 picks `owner-feed` at once (the routed comment not listed); on #5 the route is picked;
  on #52 while the route carries `owner-todo` it waits, and at 10:00 it is picked; a comment
  older than a pending review body on PR #41 picks `owner-feed` at once with its note and
  without the review in the brief, and a fresh comment elsewhere joins the batch.
  Every test's `pick` helper prints an `owner-feed` pick as `owner-feed <item> <item> …` (its
  Load list's URLs), so each assertion that expected `worker owner-issue #N` or
  `worker owner-comment <url>` for an owner issue or comment now names the same items in the
  batch; where a fixture held two items (an owner issue and a comment, two issues, a parked
  item and new owner text), the batch names both. The #679 and ADR 0020 fixtures dated
  2026-11-29 run at `now` 2026-11-30T00:00:00Z where they expect a pick or none, so their
  comments are past the quiet period; in `step1_leaves_out_a_parked_owner_item` "no step 1
  pick" is the fixture's pick at that time (`retro due`), not `planner`.
- closed owner issues (#695, ADR 0020 Verification, *the pick*: "a closed owner issue with
  `owner-work`, with a legacy picked up, with neither, and with `owner-work` and a done:"):
  `step1_owner_closed_issue` (replaces `step1_owner_done`): `owner-work`, a legacy picked up
  reply, or both → `owner-feed` naming the issue; neither, or `owner-workx`, → no pick; a
  done: reply with either mark → no pick, a done: for `…/1730` doesn't count; a tagged body
  or a stranger's picked up reply → no pick; the reason and per-issue notes; two closed issues
  with an open owner issue and a fresh comment → one batch, issues lowest first, then the
  comment; a fresh comment alone waits, and with a closed item is picked at once; a review
  body still first; an open route still first; `owner-todo`, `blocked` or `deferred` on the
  closed item doesn't stop it; an open PR (green or failing) that links it → no owner-feed
  pick, a merged one → picked; one closed item and 24 comments fill the brief with no note,
  with 25 comments the closed item comes first, the newest comment waits and the note says
  1 more; an issue in both lists is listed once; `owner-closed.json` without `labels`, or
  with a non-list, is exit 1. The
  `worker owner-done #173` step of `precedence_removes_each_step_in_turn` is removed (no such
  pick exists), and `review_round_1_near_misses`' R1.7 entries gain `"labels":[]` (the field
  is required now); no other assertion changed.
