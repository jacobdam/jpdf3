# Principles: how the process that builds jpdf works

Each entry is an invariant of the process (ops/areas.toml, areas of `kind = "process"`): the
sessions, the scheduler and its `cargo xtask` code, reviews, retros, capacity and the
instructions, with the ADR that decided it, how it is enforced and what a reviewer checks (ADR
0011 §6). The product's principles (the engine, the apps and their tooling) are in
docs/PRINCIPLES.md; an entry is filed by the kind of what it constrains (ADR 0029). The
CONSTITUTION's rules apply everywhere and are not repeated here; the lesson files
(`ops/lessons/`) say how a session works, these entries what must stay true.

**Who reads it** (this paragraph covers docs/PRINCIPLES.md too). A Worker loads the entries of
either file whose `Paths:` cover the files it changes. The reviewer brief (ops/tick/review.md)
holds the entries of either file whose `Paths:` match a file in the diff. A Design: technical
session (ops/tick/design-technical.md) loads the file of its issue's area kind, and the other
file too when its ADR constrains both kinds (ADR 0029 clause 4); it adds or changes entries
only through a design ADR (`ops/adr/_TEMPLATE-design.md`), never in a Worker PR. Workers and
the reviewer brief match an entry to a change by `Paths:` (ADR 0029 clause 4): each item
is a git `:(glob)` pathspec from the repository root (`**` crosses directories), and a path
ending in `/` covers everything under it. `git diff --name-only origin/main...HEAD --
':(glob)<path>'` lists the changed files an item matches. The two files share one ID sequence
(ADR 0029 clause 3): an ID is never reused or renumbered, and a new entry takes the ID after
the highest in either file or in an open PR (P18).

## P5. A protected file's tests run against the file, on its platform, from one manifest
- **Invariant:** every test of a protected file (CONSTITUTION 12) is an entry in
  `ops/protected-tests/manifest.toml` with its script, targets, platforms, tools and helper
  files; each target matches `ops/judge/protected.txt` and exists. The runner passes each
  target's protected path to the script, or a copy's path when told to test a copy, and never
  writes a file at a protected path. An entry's platforms include every platform where a
  target runs (macOS for `ops/driver/`: the Mac mini and the hosted `macos-15` runner; Linux
  for a workflow job on `ubuntu-*`); it passes on main on each, and a missing tool fails it. A
  PR that changes `ops/protected-tests/` is in the strict lane. An applied proposal's
  `ops/proposals/<topic>/` directory holds no test and no copy of a protected file.
- **Decided in:** ADR 0014.
- **Enforced by:** `cargo xtask protected-tests` since ADR 0014 task 2 (#424); reviewer
  vigilance for the rest. Its checks (task 2: a failing entry, a missing tool, an unlisted
  file, a missing or unprotected target, a target or platform the platform table rejects) run
  in `cargo xtask ci linux` with the Linux entries on every PR since task 3 (#425), and in
  `cargo xtask ci macos` with the macOS entries on main, nightly and `workflow_dispatch` since
  task 4 (#426). "Applied" has no gate.
- **Reviewers check:** until ADR 0014 task 2 has merged, only that a changed test of a
  protected file still takes its target as an argument and the cases it adds or
  changes pass on the target's platform.
  From then on: a new or changed test of a protected file has a manifest entry with the
  target's platforms and helpers, and takes the protected path from the runner; the runner
  never writes a protected path. From ADR 0014 task 5 on (the proposal life cycle): a proposal
  PR ran the runner with its copy's path and says which entries fail on purpose; a test it
  changes stays in its own directory and its apply steps move it into `ops/protected-tests/`
  in the same signed commit; an applied proposal's directory keeps only its `.md` and `.diff`
  records.
- **Paths:** `ops/protected-tests/`, `ops/proposals/`, `xtask/src/protected_tests*`.

## P6. The Planner gates `ready`, at most three times a UTC day (the close term aside), and reruns only for a new issue
- **Invariant:** agent sessions add `ready` only in a Planner session, except for the design
  and product queues (`design` plus `ready`, `design-product` plus `ready`, ops/tick/planner.md's
  opening). `cargo xtask next-session` picks the Planner only while fewer than 3 distinct
  journal files dated today (UTC) hold a `- Session: planner…` record, and on a day that
  already has one, only at step 11 (nothing before it applies) and only when an issue is
  *new*: open, in the current milestone, without `ready`, a skip label, `in-progress`,
  `design`, `design-pending` or `design-product`, not in flight, with every issue on its
  `Depends on:` line closed (owner issue #478), and created at or after the
  end of the minute in the newest such record's file name (`HHMM-`; a name without a valid
  time reads as the end of its day). One exception, outside the cap: step 8's close term
  (#526, owner issue #508), while the current milestone has no open issue, picks the Planner
  once for each close event (ops/tick/planner.md step 4) that no Planner record's minute start follows,
  however many Planner runs the day already had.
- **Decided in:** ADR 0015 (amending ADR 0011 §1's once-a-day bound); the dependency term by
  owner issue #478; the close term's exception by #526 (owner issue #508).
- **Enforced by:** `cargo xtask next-session` (xtask/src/next_session.rs) and its `--from`
  fixtures (xtask/tests/next_session.rs), from ADR 0015 task 1 on (#440). That a
  session filing Worker issues leaves `ready` off is reviewer vigilance.
- **Reviewers check:** a change to step 8 or 11 keeps the count per distinct file (one file
  on two refs counts once), compares an issue's creation time to the newest record's minute
  (not its day, not the oldest record), and keeps the rerun last, after step 10; each filter of
  the *new* test has a near-miss fixture; no title or body of a new issue is printed (numbers
  only); a session's TICK text that files Worker issues doesn't add `ready`.
- **Paths:** `xtask/src/next_session.rs`, `xtask/src/next_session/`,
  `xtask/tests/next_session.rs`, `specs/tooling/next-session.md`, `ops/TICK.md`, `ops/tick/`.

## P7. The retro measures R13 daily and never gates or orders work
- **Invariant:** every daily or weekly retro record (`docs/retros/NNNN.md`, second line
  `Kind: daily` or `Kind: weekly`, third `Period: YYYY-MM-DD..YYYY-MM-DD`; an incident record
  whose period would be empty writes `Kind: incident` and `Period: none` and reports today so
  far for the incident only, ADR 0018) answers three questions with numbers
  from `cargo xtask metrics`: is the current milestone moving (open count, moves, forecast,
  product share of merges), where the sessions went (unknown, idle, rework, records, product,
  process; idle hours and idle hours with work waiting), and where the owner stepped in (one
  action, one intervention; target 0, exempt kinds counted apart), plus the skip-label table
  and the quality floor. Daily periods neither overlap nor skip a day; a weekly period spans
  the days since the previous weekly one, and rules that count weekly retros read it.
  `cargo xtask next-session` makes the retro due when no retro record is dated today (UTC). On
  any issue or PR but its own `retro` issue and PR and the issues it files, a retro adds or
  removes no label and moves no milestone; it never edits `ops/QUEUE.md` or reorders a PLAN.md
  task. Each stall it finds is one `discovery` + `stall` issue in milestone `Ops` with
  `ops-tier:1` (ADR 0027 clause 6, from its task 2's merge; before it, the current milestone),
  without `ready`, one open per cause. At most 3 action items are under measurement at a time, each on a
  distinct number, each judged on the 7 UTC days after its merge day, extended at most once.
- **Decided in:** ADR 0018 (amending ADR 0011 §1's Retro row, §2's read-only bullet, §5's
  area cycle, §6's "two retros in a row" and its Success check, and ADR 0012 §2 and its
  Success check); where stall issues are filed amended by ADR 0027 clause 6.
- **Enforced by:** the scheduler's daily term and its fixtures (ADR 0018 task 1),
  `cargo xtask metrics` (tasks 3–5); the rest is reviewer vigilance.
- **Reviewers check:** a retro session ran no label or milestone write on another issue and no
  QUEUE.md write; its record has every section with numbers from the tool (not by hand once
  the tool computes them) and a `Period:` as ADR 0018 sets it (a daily one starts the day
  after the newest dated `Period:` end, a weekly one the day after the previous weekly end,
  both end yesterday; an incident record with an empty period writes `Kind: incident` and
  `Period: none`);
  a new action item keeps the count under measurement at 3 or fewer with a number no other
  item uses; a verdict cites the item's 7-day window; a change to the session classes or the
  intervention kinds updates both ADR 0018's definitions and the metrics fixtures.
- **Paths:** `docs/retros/`, `xtask/src/metrics.rs`, `xtask/src/metrics/`,
  `xtask/tests/metrics.rs`, `xtask/tests/fixtures/metrics/`, `specs/tooling/metrics.md`,
  `xtask/src/next_session.rs`, `xtask/src/next_session/`, `xtask/tests/next_session.rs`,
  `specs/tooling/next-session.md`, `ops/TICK.md`, `ops/tick/`.

## P9. A milestone holds its exit path; a subject's sensitivity sets its lane, not its milestone
- **Invariant:** an open process-area issue (ADR 0012 §2's scope) is in a numbered milestone
  only by one of the terms of ADR 0019 clause 1: its gate, last step or the next milestone's
  first issues need it (1); `crash` or product `security` as ADR 0009 places it (3); an owner
  pick (4); an audit's or a retro's ask (6). Otherwise it is in `Ops`. (ADR 0027 removed term 2,
  the fix of a wrong pick or a scheduler failure, and term 5, `stall` issues: both are in `Ops`
  with `ops-tier:1`.) A strict-list subject chooses no milestone; its PR is strict wherever the issue
  sits. An owner pick is the newest owner statement about the issue's milestone: an untagged
  `jacobdam` comment on the issue naming the milestone, or an untagged `jacobdam` comment
  elsewhere naming the issue and the milestone, which a tagged `jacobdam` marker
  `🤖 jpdf-agent Owner pick: <Mn> (<URL>)` on the issue points to; the marker counts only once
  the Planner has read the linked comment and found it so, and statements are ordered by the
  owner comment's `created_at`, never the marker's. No ops/tick/planner.md step 2 move takes a pick out; ADR
  0009's latent-high moves still apply, naming the pick for the owner. An `Ops` issue enters a
  numbered milestone only by term 1 starting to hold, held by term 1 alone (the Planner's move
  posts a plain tagged comment naming the gate or step, and the issue goes back to `Ops` once
  nothing needs it); by an owner pick, held by the owner's statement above; or by an audit's or
  a retro's request (ADR 0027 removed the overlap pull and the term 2 pull), recorded in a
  tagged `jacobdam` comment `🤖 jpdf-agent Pulled from Ops: <Mn> (<why>)` that keeps it there
  (ADR 0035).
- **Decided in:** ADR 0019 (amending ADR 0012 §2); terms 2 and 5 and the overlap pull removed by
  ADR 0027 clause 6; the `Pulled from Ops:` marker kept for an audit's or a retro's ask only by
  ADR 0035.
- **Enforced by:** the Planner's ops/tick/planner.md step 2 on every run (ADR 0019 task 1); the
  audit's list of strict-list `Ops` issues (ops/tick/audit.md) and the weekly retro's `Ops` count (ops/tick/retro.md step 5);
  the rest is reviewer vigilance. ADR 0018 task 3 (#482) measures the moves once it lands.
- **Reviewers check:** a TICK passage that files issues or moves them between milestones keeps
  clause 1's terms and adds none without an ADR; it doesn't file a strict-list follow-up in a
  numbered milestone on its subject alone; a rule that reads an owner pick reads it only from
  `jacobdam` comments, untagged as the owner feed tests it, or from the `Owner pick:` marker
  after reading its link, ordered by the owner comment's `created_at`; no Planner text moves an
  owner pick or pulls an `Ops` issue into a milestone by overlap; a rule that records a pull
  from `Ops` posts the `Pulled from Ops:` marker only for an audit's or a retro's ask, never for
  a term 1 move or an owner pick.
- **Paths:** `ops/TICK.md`, `ops/tick/`, `AUTOMATION.md`, `ops/QUEUE.md`.

## P10. Owner items move through text states; one session routes them; reactions are display
- **Invariant:** an owner item (a line of `ops/driver/owner-issues.sh` that precedence step 1
  considers, other than a review body: an owner issue without `owner-todo`, `blocked` or
  `deferred`, or an owner comment or inline review comment from the feed's `FLOOR` on, not an
  `/approve` that the design window counts, #372) is *handled* only by a tagged `jacobdam`
  reply `🤖 jpdf-agent done: <its URL>`, and *routed* only by an open PR or issue authored by
  `jacobdam` whose tagged body has the line `Owner instruction: <its URL>` (exact URL; an issue
  also labeled `owner-work`), or by the label `owner-work` on the untagged owner issue itself,
  and only while that URL is a pending owner item; every other item is *unrouted*. The
  scheduler computes these states from that text and those labels only, and nothing reads a
  reaction as state. An owner issue is routed only by its own label. A routed PR, or the PR of
  a route issue, is picked only through the failing-own-PR function step 3 also uses, so a
  skip label on it or its issue parks both picks. A review body is never routed: it keeps
  today's per-item pick, first in step 1 unless an older unrouted owner item sits on its PR,
  which the owner feed session reads first. The owner feed session takes every unrouted item its
  brief lists and leaves each one handled (carried out, or a question back) or routed; it
  writes no code, spec, ADR, test or proposal, and writes a journal entry only for an
  `Ignored:` line, a lesson or an item left unrouted. Routes keep rule a's priority
  (precedence step 1), except while an unrouted owner item sits on the route, which the owner
  feed session reads first.
- **Decided in:** ADR 0020 (amending ADR 0011 §1 and §2, ops/TICK.md §0).
- **Enforced by:** `cargo xtask next-session`'s step 1 terms and their `--from` fixtures (ADR
  0020 tasks 1 and 2); the guard's exact reaction shapes (task 3, an `ops/proposals/` change);
  the rest is reviewer vigilance.
- **Reviewers check:** a scheduler change reads a route only from a `jacobdam` author with a
  tagged body, the exact `Owner instruction:` URL of a pending owner item and (for an issue)
  `owner-work`, treats a closed route as unrouted, keeps the floor and skip-label terms of an
  owner item, keeps review bodies out of routes and the owner feed brief and behind an older
  item on their PR, and picks a routed PR or a route issue's PR through the same function as
  step 3, not a copy of it; no rule or tool reads a reaction, or counts a reaction as a reply;
  a TICK passage for the owner feed session adds no output beyond ADR 0020's allowed actions;
  a session type that stops writing its journal shows that no scheduler term or metrics join
  reads its records.
- **Paths:** `xtask/src/next_session.rs`, `xtask/src/next_session/`, `ops/TICK.md`, `ops/tick/`,
  `xtask/tests/next_session.rs`, `specs/tooling/next-session.md`, `AUTOMATION.md`,
  `ops/proposals/`.

## P15. Rust-source rules are rustc's where it can decide them; a Rust text scan only over-reads
- **Invariant:** (1) once ADR 0026's task 1 is applied, the judge's clippy run passes
  `-F clippy::<lint>` for every lint of `REQUIRED_CLIPPY` in `ops/judge/policy.py` and reads
  clippy's configuration only from the judge copy's `clippy.toml` (`CLIPPY_CONF_DIR`), so no
  attribute, manifest spelling or clippy configuration file lowers a denied lint in code that
  run compiles, since no first-party package has a build script or a proc-macro target (code
  that runs inside that build, where the workflow's flags and variables don't bind it);
  first-party code doesn't use the `clippy` cfg; the judge's and the guard's
  text matching of lint attributes and manifest keys are early messages, not the gate. (2)
  For every text rustc lexes without error in an edition, `strip_rust`'s view for that edition
  (`ops/judge/policy.py`, `.claude/hooks/guard.py`) blanks no byte rustc reads as code;
  reading as code what rustc reads as a comment or literal is allowed, and a text rustc
  rejects is outside this. (3) The guard is best effort: a text it passes and the judge fails
  is no bypass of the gate.
- **Decided in:** ADR 0026.
- **Enforced by:** nothing yet; ADR 0026's tasks add it. Task 1: the `-F` flags and
  `CLIPPY_CONF_DIR` in the `clippy` step of `.github/workflows/ci.yml`, the flags printed from
  `REQUIRED_CLIPPY` (a gate, through an `ops/proposals/` file, CONSTITUTION 12), a fixture crate
  per variant, a policy gate on first-party targets of kind `custom-build` or `proc-macro`
  (read from `cargo metadata`, not from manifest spellings), and policy reports of extra
  clippy configuration files and the `clippy` cfg. Task 2: a differential harness in
  `ops/protected-tests/` that compares each view with rustc's own report of the bytes it lexes
  as code (a measurement). The rest is reviewer vigilance.
- **Reviewers check:** a new denied lint is in `REQUIRED_CLIPPY` (a rustc lint: `DENIED` and a
  `forbid`); a new scan of Rust source or manifests for a rule rustc can enforce asks rustc, and
  one that can't reads as code whatever it can't place, has a harness case, and says in its spec
  why rustc can't decide it; a change to `strip_rust` or its views keeps task 2's harness
  passing once it exists and adds a case for the form it changes; once task 1 is applied, a
  finding that a text matcher of lint levels misses a spelling is a minor unless the clippy run
  with the flags and the judge's configuration also accepts it, and a finding about the guard
  that the judge catches is a minor; a macro that reaches `unwrap`, `expect` or `panic!` is a
  finding, since clippy skips them in expansions; first-party code under a `cfg` or feature the
  judged run doesn't enable, a first-party build script or proc-macro crate, or a first-party
  macro another crate expands, meets ADR 0026's requirements on future callers.
- **Paths:** `ops/judge/policy.py`, `ops/judge/selftest.py`, `.claude/hooks/guard.py`,
  `.github/workflows/ci.yml`, `Cargo.toml`, `**/Cargo.toml`, `**/build.rs`, `clippy.toml`,
  `**/.clippy.toml`, `**/clippy.toml`, `ops/protected-tests/rust-lexer-strip/`,
  `ops/protected-tests/rust-lexer-oracle/`, `ops/proposals/forbid-denied-lints*`,
  `ops/proposals/rust-lexer*`.

## P16. Worker capacity is split by configured shares; the exit path and shipping work go first; ops security is its own track
- **Invariant:** step 10 picks from `Ops` exactly when `o × (product + ops) < n × ops` over
  the newest `window` work records (n of them, o Ops; the numbers are the `[capacity]` table
  of `ops/areas.toml`, the only place they live), else from the product queue, and from the
  other queue when the chosen one is empty. A work record is a `worker` or `qc` record naming
  an issue or PR (owner sessions included; `design-window` and interactive `none (…)` records
  left out), classed by its issue's `area:` kind, open or closed, a PR by its first `Closes`.
  A ready process-area issue in the current milestone is picked before the split and counts
  as Ops. The product queue takes `exit-path` issues first; only the Planner sets `exit-path`,
  on the current milestone's product-area issues, by PLAN.md §8's row and `gates.toml`. Every
  open `Ops` issue has exactly one of `ops-tier:1`, `ops-tier:2`, `ops-tier:3`,
  `ops-security` (with one `ops-sev:*`); the Ops queue takes `ops-sev:high`, then
  `ops-tier:1`, then `ops-tier:2`, and the Planner gates `ready` for them. A numbered
  milestone holds a process-area issue only by its gate or last step (term 1), a `crash` or
  product `security` issue as ADR 0009 places it (term 3), an owner pick (term 4) or an
  audit's or retro's ask (term 6). `security` and `sev:*` cover hostile input
  against what ships and any check of a CONSTITUTION rule about what ships, wherever it runs
  (the judge's `unsafe` and lint scans included); a bypass of a check of who instructs the
  agent, what it may do or send, or whether the grade is honest (the tag, the owner feed, the
  guard, protected paths, the judge's own integrity) carries `ops-security` and one
  `ops-sev:*`, never both kinds; rule d takes
  `ops-sev:critical` and ungraded ops issues only. The work mix is read over the newest 20
  work records and orders nothing in step 10.
- **Decided in:** ADR 0027 (amending ADRs 0009, 0011 §3, 0012 §2, 0018 clauses 3 and 4, and
  0019).
- **Enforced by:** `cargo xtask next-session` (the split, the queues, rule d, the work mix,
  the pick log's numbers; ADR 0027 task 4) and `cargo xtask issue-lint` (the label sets, task
  5); the weekly retro's check of the pick log; the tier, the track and level, and the exit
  path are reviewer vigilance and the audit's (ops/tick/audit.md).
- **Reviewers check:** a scheduler change keeps the split's numbers in `[capacity]` and
  nowhere else, and classes every work record kind as clause 2 says; a filing or moving
  passage gives an `Ops` issue one clause 4 label and puts a threat on the track of the check
  it bypasses; no text adds a way for a process issue into a numbered milestone beyond terms
  1, 3, 4 and 6 without an ADR; no tier or severity text relaxes an existing check (it only
  orders new work); a session other than the Planner never sets `exit-path`; no text defers
  process issues for the work mix.
- **Paths:** `ops/TICK.md`, `ops/tick/`, `AUTOMATION.md`, `ops/areas.toml`, `xtask/src/next_session.rs`,
  `xtask/src/next_session/`, `xtask/src/issue_lint.rs`, `specs/tooling/next-session.md`,
  `specs/tooling/issue-lint.md`, `ops/adr/0009-security-severity-and-release-gates.md`.

## P17. A session loads its own instructions; each rule lives in one file its readers load
- **Invariant:** an autonomous session's required reading is the core (`ops/TICK.md`, the
  driver's prompt), CONSTITUTION.md, its brief's `Load:` list (with no brief, the files the
  core's fallback names), the files those name as `Next:` or `Lessons:`, the lesson files for
  its pick, and a reference a required file names for the case at hand; everything else is
  reference. A rule a session type must follow is stated once, in a file that type loads (the
  core, its `ops/tick/` file, a shared file it reaches by `Next:`, or a lesson file); other
  files point at it and never restate it. The core keeps §0, §1 and §2's exits and rules a,
  b, c, d, e, f and i under those numbers (ADR 0028 clause 2 kept rules d and i there: other
  session types apply them); a live reference to a section that moved (the former §3 to §11,
  now in `ops/tick/`) or to a moved §2 rule (g, h, j, k) names the file and step, never the
  TICK section number or a bare `§N` standing for one. Other documents' references to
  their own sections are out of scope. Records (journals, pending lessons, retros, audits,
  numbered ADRs, `ops/proposals/`) keep theirs and resolve through the core's table of former
  sections.
- **Decided in:** ADR 0028 (amending ADR 0011 §3 for where a pending lesson moves).
- **Enforced by:** a check in `cargo xtask ci` (no `TICK §N` reference in a live file; no run
  of `§N` that starts bare in ops/TICK.md, `ops/tick/` or `ops/lessons/` outside `pending/`,
  N from 3 to 11 or `§2` with a moved rule in both, the former-section table aside; every `ops/tick/` and
  `ops/lessons/` literal in `next-session`, every `Next:` and `Lessons:` path and every
  `lessons` name is an existing file; each type file with lessons of its own has its
  `Lessons:` line first; no `ops/tick/` file, and no `ops/lessons/` file outside `pending/`,
  is unreachable; ADR 0028 task 2); `xtask/tests/next_session.rs`
  (each pick's `Load:` list contains its session type's file, by a table of pick fixtures);
  `cargo xtask metrics` reports instruction bytes and median tokens per session type for the
  retro. Whether a moved rule's readers load it is reviewer vigilance.
- **Reviewers check:** a new or moved rule is in a file every session type that must follow it
  loads (the PR names the types); no rule is restated in a second file; a new session type has
  its own file, a `Load:` line, a row in the routing test's table and, with lessons of its
  own, a row in the lint's `Lessons:` table; a new `area:` has a `lessons` key.
- **Paths:** `ops/TICK.md`, `ops/tick/`, `ops/lessons/`, `ops/LESSONS.md`, `CLAUDE.md`,
  `AUTOMATION.md`, `ops/areas.toml`, `xtask/src/next_session.rs`, `xtask/src/next_session/`,
  `xtask/tests/next_session.rs`, `xtask/src/issue_lint.rs`, `xtask/src/metrics.rs`,
  `xtask/src/instructions.rs`, `ops/adr/_TEMPLATE-design.md`.

## P18. A decision is filed by the kind of what it constrains; numbers and IDs span both homes
- **Invariant:** every numbered ADR and every principle sits in the home of the kind
  (ops/areas.toml) of what it constrains: a product decision in `docs/adr/` and
  docs/PRINCIPLES.md, a process decision in `ops/adr/` and ops/PRINCIPLES.md. A decision that
  constrains both kinds is filed by what it mainly constrains, and its row in the other
  folder's index (for a principle, the index of the ADR that decided it) names it. ADR numbers
  form one sequence across both folders and principle IDs one sequence across both files: none
  is reused or renumbered, and a new one takes the next after the highest in either home or in
  an open PR (no file keeps a list of those: look at the open PRs). Each folder's `README.md`
  lists its ADRs, and `docs/adr/README.md` lists the process ADRs ADR 0029 moved out of it, by
  their `ops/adr/` path, so a record's old `docs/adr/` path resolves there; a later process ADR
  that constrains only the process is listed only in `ops/adr/README.md`, so its PR changes no
  product-area file, and one that constrains both kinds also gets a row in the other folder's
  cross-kind table. A live file names an ADR, a folder's `_`-file or index,
  or a principle (`<file> P<n>`) in the home that holds it; records (P17's list, numbered ADRs
  in both folders included) keep the paths they were written with.
- **Decided in:** ADR 0029.
- **Enforced by:** `cargo xtask check-instructions`, a step of `cargo xtask ci linux`
  (`xtask/src/decisions.rs`): a number in both folders, an ID in both principles files, an
  index that misses an ADR of its folder (or, for `docs/adr/README.md`, a moved one), a live
  reference that names an ADR number or principle ID in the other home, or a `_`-file or index
  that doesn't exist. `cargo xtask next-session` gives a Design: technical session the
  principles file of its issue's area kind, both when the kind is unknown
  (`xtask/tests/next_session.rs`, `KIND_CASES`). Which kind a decision constrains is reviewer
  vigilance.
- **Reviewers check:** a new ADR or principle is in the home of the kind of what it constrains;
  for one that constrains both, the PR names the side it mainly constrains and the other
  folder's index names it; it takes the next number or ID across both homes and the open PRs;
  an index row's kind matches its folder.
- **Paths:** `docs/adr/`, `ops/adr/`, `docs/PRINCIPLES.md`, `ops/PRINCIPLES.md`,
  `xtask/src/decisions.rs`, `ops/areas.toml`.

## P19. An audit files findings by the change that fixes them; a group goes to design by the Planner's group test
- **Invariant:** every finding an audit's reports list is filed where the change that fixes
  it is (one issue per change: a new one, an open issue making that change, or the audit PR
  when it makes the whole change; a part it leaves goes into the issue of the rest), and the
  audit record maps each finding ID there; a security finding whose change is in an issue that
  is not a `security` issue of its grade also has its own `security` issue with its `sev:*` label, in the milestone ADR 0009 gives it (M10 for medium
  and low), and the map names both. The record's Main findings names each root-cause group by
  its issues, and the audit files a `design` issue (without `ready`) only for a group that meets
  ops/tick/planner.md step 2a's test, with no open `design` issue or merged design ADR covering
  it. Other labels, milestones and grades stay as ADR 0009 and ops/tick/record.md give them.
- **Decided in:** ADR 0030 (amending ADR 0011 §1's Audit row).
- **Enforced by:** reviewer vigilance on the audit PR (the findings-to-issues map against the
  posted reports, the Main findings against the group test); the weekly retro's count of the
  groups the Planner missed (ops/tick/retro.md) measures whether groups reach design.
- **Reviewers check:** every finding ID in an audit's posted reports is in the record's map, in
  one issue (or the audit PR), plus its own `security` issue when the exception applies;
  findings in one issue share the change that fixes them; each Main finding cites its issues,
  and one that meets step 2a's test has a `design` issue or names the open one covering it; no
  text files a `design` issue for a group below that test, or holds a plain finding back for a
  design.
- **Paths:** `docs/audits/`, `ops/tick/audit.md`, `AUTOMATION.md`.

## P20. An issue no longer wanted is pruned only by a named authority, never past owner text or a dependent
- **Invariant:** an open issue is closed as no longer wanted, or its body reframed, only by
  Prune (ops/tick/planner.md step 2c; the audit's housekeeping and the retro's over-40 close run
  the same test), only as moot, contradicted, off-goal or misframed, and only with the authority
  the kind requires named in a `🤖 jpdf-agent Pruned: <kind> (<authority>)` comment or a
  `Reframed:` line; no authority, no prune, and age, size or tier is no authority. Against owner
  text only a newer untagged owner comment or a CONSTITUTION rule is an authority. Prune never
  closes or edits an owner issue, a `human` issue, an issue with an untagged owner comment, an
  owner pick, an issue labeled `owner-todo`, `blocked`, `deferred`, `design`, `design-pending`,
  `design-product`, `security`, `crash`, `sev:*`, `ops-security`, `ops-sev:*`, `exit-path` or
  `digest`, or one with an open PR or a live claim: it asks there with one
  `🤖 jpdf-agent Prune question:` comment per kind and authority, and adds no label. It closes
  an issue that an open issue's `Depends on:` line or a deferral names only as moot and only
  after re-pointing each dependent, every one of which is open to its edits; a reopen after a
  prune stands against the same authority. The retro's prunes are closes and questions only.
  The Planner tests at most 15 issues a run, the audit and the retro at most 25 each, each from
  a cursor in its record's `Prune:` line.
- **Decided in:** ADR 0031.
- **Enforced by:** reviewer vigilance in the Planner, audit and retro PRs; the weekly retro's
  false-prune count (a pruned issue reopened or its work filed again within 30 days: at most
  10% of the prunes, or 1 when fewer than 10), over which it files a `design` issue to reopen
  ADR 0031 (ADR 0031, Enforcement 3).
- **Reviewers check:** each prune names an authority of its kind that holds on main or GitHub;
  no exception was closed, edited or labeled; dependents were re-pointed first; the record's
  `Prune:` line matches the comments posted; no text closes an issue as no longer wanted by
  age, size or tier.
- **Paths:** `ops/tick/planner.md`, `ops/tick/audit.md`, `ops/tick/retro.md`,
  `ops/tick/record.md`, `ops/QUEUE.md`, `docs/audits/`, `docs/retros/`, `AUTOMATION.md`.

## P23. A rule has one normative home; a session fixes a contradiction by itself only in the mechanical cases
- **Invariant:** each rule is decided in one normative file (the CONSTITUTION, an owner
  instruction, a numbered ADR, a principle, an instruction file or docs/PRODUCT.md);
  descriptive docs (AUTOMATION.md, PLAN.md, README files, spec prose) point to it or match it.
  When two homes disagree, a session changes one by itself only when the case is mechanical (a
  descriptive doc against a normative file or the code, a stale condition, a wrong path or
  citation, a missing amendment note) and the line it edits carries out no owner ruling; a
  disagreement between two normative files goes to the owner as one issue with options; a doc
  against code that may be wrong is a `bug` issue; a protected file changes through
  `ops/proposals/`. A fresh verifier confirms each sweep finding and its class first. A PR that
  changes a rule in a normative file names its other homes in an `Other homes:` line.
- **Decided in:** ADR 0034 (the owner's ruling on #865, option 3; amending ADR 0011 §1's Audit
  row).
- **Enforced by:** `cargo xtask check-instructions` (the paths, references and amendments
  checks, in `cargo xtask ci linux`; the conditions check with `--issues`, run by each sweep;
  ADR 0034 tasks 1 to 4); the audit's consistency sweep (ops/tick/audit.md) and its `##
  Consistency sweep` table, with `cargo xtask metrics`' weekly `drift` counts by origin, as the
  measurement; the `Other homes:` line, the class of each fix and whether a restatement should
  be a link are reviewer vigilance.
- **Reviewers check:** a PR that changes a rule in a normative file has an `Other homes:` line,
  and no file that states the rule is missing from it or left contradicting the change; a fix
  of a contradiction is in a mechanical case, quotes its verifier's finding, and edits no line
  that carries out an owner ruling; a fix between two normative files has an owner ruling it
  links; a `lint-ok` opt-out gives a reason that holds.
- **Paths:** `ops/TICK.md`, `ops/tick/`, `ops/lessons/`, `CLAUDE.md`, `AUTOMATION.md`,
  `PLAN.md`, `docs/PRODUCT.md`, `docs/adr/`, `ops/adr/`, `docs/PRINCIPLES.md`,
  `ops/PRINCIPLES.md`, `ops/sweep-slices.md`, `xtask/src/instructions.rs`.

## P24. A judge check trusts only state the PR can't write, fails closed on what it can't classify, and has a CI-run test that reaches each failing branch
- **Invariant:** for every check whose result reaches a judge verdict (a policy violation, a gate
  criterion, a ratchet regression, the records fast path's skip): (1) each input that decides it
  is the judge's copy of the base commit, a protected file, GitHub data read with the judge's
  token, the PR's own commits as the full check reads them, or an output under test (CLI results,
  test and journey reports), read only from a job that ran in this run and is expected on this
  event, and never used as a reference, baseline, threshold, plan or set of what to grade;
  anything else PR code in the run could have written is checked against one of those or
  recomputed in the trusted job; (2) a value outside the check's named cases fails it or is
  reported by name and fails the result, and a skip, prune or fast path applies only when every
  view the full check reads also qualifies; (3) each place that can turn the result to fail has a
  case run by CI on every PR that runs the judge, with otherwise valid input, asserting the
  published result; a case that skips in CI doesn't count.
- **Decided in:** ADR 0036.
- **Enforced by:** for clause 3, once ADR 0036's task 1 lands, the `judge-failing-lines` entry
  of `ops/protected-tests/` (a line recorder over the deciding lines of `policy.py`, `gate.py` and
  `sev_counts.py` while `selftest.py`'s `gate_unit` and `policy_unit` run, in `cargo xtask ci
  linux`), whose allowlist is also the measurement; reviewer vigilance for clauses 1 and 2
  and until then.
- **Reviewers check:** a proposal or PR that adds or changes a judge check names its cases and
  what an outside value does, and adds a test for each failing branch it adds or changes and
  for one outside value, asserting `pass` and the failure list; a new input of a trusted job
  names the protected source it is checked against or is recomputed there; a new skip, prune or
  fast path names the full check it stands in for and has a test that it passes nothing that
  check fails; an output under test is read only from a job that ran and is expected on
  the event; a test of a judge file that skips in CI is a finding; an allowlist line names an
  issue or a test that covers it. How the judge reads Rust source and lint levels is P15's.
- **Paths:** `ops/judge/`, `.github/workflows/ci.yml`, `ops/proposals/`,
  `ops/protected-tests/`.

## P25. A guard Bash rule only over-reads, stays bounded and fails closed; isolation closes reads
- **Invariant:** for every guard rule that reads a Bash command to stop a read (a read rule): (1)
  if it blocks a command, it blocks that command with any text before it (a separator, a keyword,
  a wrapper or any word), with a separator and any text, or option words, after it, and with any
  word requoted or a character escaped; a search's roots are every word after its tool to the end
  of the command, whatever separators or quotes lie between, and a search blocks when any one of
  its roots reaches a target; it keeps no working-directory, quote, command-structure or
  option-credit state that turns a block into a pass (a single plain tagged gh post's inert view
  aside); (2) a relative path word it judges is resolved against the event's `cwd` only when no
  word of the command can change the directory, else a search with a relative or missing root
  blocks, and so does a relative word ending in a target's tail; (3) its time is linear in the
  command's length with a fixed number of file-system calls, a command over a fixed length is
  blocked, and any exception while the hook checks a Bash command, or an unreadable event, is a
  block; (4) what it doesn't read is the isolation layer's residual, listed in its proposal, and
  only these kinds may be listed: names built at run time, interpreters' code, aliases and
  functions, encodings, symlinks, tools outside its closed lists.
- **Decided in:** ADR 0038.
- **Enforced by:** nothing yet; ADR 0038's task 1 adds the self-test's variant generator and
  timing units (a gate, through an `ops/proposals/` file), and task 2 measures the isolation
  layer. The rest is reviewer vigilance.
- **Reviewers check:** a read rule's proposal names its closed lists (tools, options that
  recurse, directory-changing words) and its residual list; a pass it adds is earned by the
  command's words alone, never by a model of the shell; each closed list has a case per entry;
  each limit has a case at it and one past it; each residual entry is of a kind clause 4
  lists; a finding that reaches a target through
  something on the residual list is at most a minor and goes to the isolation work, while a
  reproduced pass that breaks clause 1, 2 or 3, or isn't on the list, is a defect of the rule;
  a timing unit covers each input class that takes another path through the rule.
- **Paths:** `.claude/hooks/guard.py`, `ops/proposals/guard-*`, `ops/proposals/guard-*/**`,
  `ops/protected-tests/guard-*/**`.

## P26. A guard rule against a remote ref write reads only plain words; a command naming a push that holds any shell construct is blocked
- **Invariant:** for every guard rule that stops a remote ref write through git (a push rule),
  over the command text with only a single plain tagged gh post's title and body removed: (1) it
  fires when that text, with backslash-newlines and then every character but ASCII letters,
  digits, whitespace, `.` and `-` removed and lowercased, holds `push`, `send-pack`, `mirror` or
  `remote.`; (2) a command it fires on passes only if every character of the text is an ASCII
  letter, a digit, the space or one of `. _ / @ = + : -`; (3) on such a command every word,
  lowercased, is read with no subcommand position, value-skip list or `git` anchor, and a word
  starting with `+`, `:` or `=`, a long option whose name is a prefix of `delete`, `force`,
  `force-with-lease`, `force-if-includes`, `mirror` or `prune`, a short-option word holding `d`
  or `f`, a word holding `alias.` or forty `0`s in a row, or one holding `remote.` and then
  `.push` or `.mirror` blocks; (4) ADR 0038 clauses 1 and 3 hold, with a length cap on the
  commands it fires on; (5) its residual list names only the kinds ADR 0041 clause 5 lists; a ref
  write through gh is left to task 2's ruleset.
- **Decided in:** ADR 0041.
- **Enforced by:** nothing yet; ADR 0041's task 1 adds the self-test cases (a gate,
  through an `ops/proposals/` file), and task 2 proposes the server-side ruleset. The rest is
  reviewer vigilance.
- **Reviewers check:** a push rule reads no quote, escape, expansion, substitution or separator
  (a reading that turns a block into a pass is a defect, whatever it gets right); each closed
  list has a case per entry, each character outside the plain set has a blocked case, clause
  1's cleaning and both lowercasings each have a case a rule without them allows, and
  the cap has a case at it and one past it; a finding that writes a remote ref through
  something on the residual list is at most a minor and goes to task 2's layer, while a
  reproduced write that clauses 1 to 3 should block, or that isn't on the list, is a defect of
  the rule; a false positive is listed, not fixed by reading the shell.
- **Paths:** `.claude/hooks/guard.py`, `ops/proposals/guard-*`, `ops/proposals/guard-*/**`,
  `ops/protected-tests/guard-*/**`, `ops/proposals/agent-branch-ruleset*`.

## P32. A guard write rule finds its writer in any position and reads every later word as an operand
- **Invariant:** for every guard rule that reads a Bash command to stop a write to a protected
  path or under `~/.claude` (a write rule; not the push rule, P26, nor the post rules): (1) the
  command's words are split at whitespace and the shell's control characters, with quotes and
  backslashes removed; it finds a writer from its closed list at any word, by the word's
  casefolded last component, whatever comes before it, and ADR 0038 clause 1's wrapped, appended
  and requoted forms of a blocked command block; a tool that writes only with an option is a
  writer when that option, in any spelling and form the tool accepts, is any later word; (2) every
  later word to the end of the command is an operand, read as casefolded text with `~`, `~<the
  user's own name>`, `$HOME` and `${HOME}` expanded to the event's home and `$PWD`, `${PWD}` and
  `~+` to its `cwd`, anywhere, and the `/System/Volumes/Data` prefix cut; a word that is not an
  option reaches a target when it is, is an ancestor of, or lies under the home's `.claude` or a
  `PROTECTED` entry (as whole components), or is a worktree root or its ancestor; an option word
  when a suffix after its dashes reaches one the same way; a write blocks when any operand reaches
  a target, with no operand position, option test or per-tool syntax turning a block into a pass;
  (3) a command holding any word that can change the directory, the work tree or the home (a
  closed list: ADR 0038 clause 2's, the tools' directory options alone or attached, `find
  -execdir`, and any word but clause 2's expansions that holds the name `HOME` or `PWD`, and the
  `GIT_DIR` and `GIT_WORK_TREE` assignments) blocks every writer it holds; (4) ADR 0038 clause 3
  holds: time linear in the command's length, a fixed number of file-system calls per command, a
  command over a fixed length blocked, any exception or unreadable event a block; (5) its residual
  list holds only ADR 0038 clause 4's kinds, hard links that exist before the command, `/.vol`
  paths and, in a proposal (6) covers, the rule's reading on main; (6) a proposal that changes
  only how paths are compared applies its comparison to every operand the rule on main reads, adds
  no per-tool reading and no file-system call per Bash operand, and lists the rule's reading on
  main as its residual, with ADR 0047's task 2; a pass through that reading is task 2's, not a
  finding of the proposal.
- **Decided in:** ADR 0047.
- **Enforced by:** nothing yet; ADR 0047's task 2 adds the self-test's prefixed, joined,
  case-changed, operand-position, variable-spelled and ancestor forms of every blocked write (a
  gate, through an `ops/proposals/` file). The rest is reviewer vigilance.
- **Reviewers check:** a write rule's proposal names its closed lists (writers, in-place
  spellings, directory-changing words) and its residual list; each list has a case per entry; each
  blocked case has its prefixed, joined, case-changed, operand-position, variable-spelled and
  ancestor forms; the length cap has a case at it and one past it, and an unreadable event a case;
  a finding that reaches a target through something on the residual list is at most a minor and
  goes to the isolation work, while a reproduced pass that breaks clauses 1 to 4, or isn't on the
  list, is a defect of the rule; a comparison-only proposal that adds a per-tool reading, or
  leaves an operand the rule reads uncompared, breaks clause 6.
- **Paths:** `.claude/hooks/guard.py`, `ops/proposals/guard-*`, `ops/proposals/guard-*/**`,
  `ops/proposals/protected-path-aliases*`, `ops/protected-tests/guard-*/**`.

## P33. A rejected scope regrade is a quick owner question, asked once, before the finding is built
- **Invariant:** a regrade or dispute of a blocker or major rests on scope only when its triage
  line, as posted, has the scope form (`regraded <grade> (scope: <path> <clause>): "<quote>":`
  or `disputed (scope: <path> <clause>): "<quote>":`) with a quote verbatim in an ADR, a
  principles entry, a file under `specs/`, docs/PRODUCT.md or PLAN.md, both on origin/main and
  at the last main commit before the issue's first PR was opened; never for a finding that it,
  or a reviewer's line about it, ties to a CONSTITUTION rule by number. A reviewer's rejection
  of such a line (a missing line or a split between two reviewers included) becomes a `scope
  question:` triage line and one `Scope question` comment per round on the PR, after which the
  PR is a draft with `ai-review` failure and its issue carries `owner-todo`, unless the author
  accepts the rejection and fixes the finding. At most one open question per PR and two per
  issue; past that, a rejection is final. The owner's answer is final: out of scope counts as an
  accepted regrade or dispute, in scope as a final rejection, any other answer is carried out as
  an instruction, and no later ruling covers the finding. K and the cap don't move while the PR
  waits; once every finding is answered, the session posts the answer's triage, removes
  `owner-todo`, marks the PR ready, then runs ops/tick/review.md steps 5 and 6 as for that
  ruling, and an in-scope answer after the final check allows one more check of its fix. A scope
  question doesn't spend the design step.
- **Decided in:** ADR 0048.
- **Enforced by:** nothing yet; ADR 0048's task 1 writes the rules into ops/tick/review.md and
  the files that cite them, and task 2 makes `cargo xtask metrics` count the questions per
  issue for the retro (ADR 0010 Success check). The parking reuses the scheduler's skip of a
  PR whose issue carries `owner-todo`. The rest is reviewer vigilance.
- **Reviewers check:** a change to the review rules keeps the scope form fixed at triage time (a
  regrade can't become a question after its rejection), the quote checked at both commits (never
  a PR's head), the CONSTITUTION exclusion read from the reviewers' text, the unparking order,
  both bounds, and K unchanged while the PR waits; a reviewer ruling on a scope-form line checks
  that the quote is in the cited file and bears on the finding's case.
- **Paths:** `ops/tick/review.md`, `ops/tick/design-technical.md`, `ops/tick/record.md`,
  `ops/TICK.md`, `AUTOMATION.md`, `specs/tooling/next-session.md`, `xtask/src/metrics.rs`,
  `ops/adr/0010-*`, `ops/adr/0011-*`, `ops/adr/0048-*`.
