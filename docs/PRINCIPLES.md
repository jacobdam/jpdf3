# Principles: how jpdf is built

Each entry is an invariant of the product's code or its `cargo xtask` tooling, with the ADR
that decided it, how it is enforced and what a reviewer checks (ADR 0011 §6). The
CONSTITUTION's rules apply everywhere and are not repeated here; the lesson files (`ops/lessons/`) are about how
the agent works, not the product.

**Who reads it.** A Worker loads the entries whose `Paths:` cover the files it changes. The
reviewer brief (ops/tick/review.md) holds the entries whose `Paths:` match a file in the diff. A
Design: technical session (ops/tick/design-technical.md) loads all of them, and adds or changes entries only
through a design ADR (`docs/adr/_TEMPLATE-design.md`), never in a Worker PR. Until `area:`
labels exist (ADR 0011 §4, #246), `Paths:` is how an entry is matched to a change: each item
is a git `:(glob)` pathspec from the repository root (`**` crosses directories), and a path
ending in `/` covers everything under it. `git diff --name-only origin/main...HEAD --
':(glob)<path>'` lists the changed files an item matches.

**Concerns with no principle yet** (a spec that touches one files a `design` issue instead of
improvising, ADR 0011 §6): isolation of the engine from the apps (#223).

## P1. Callers can tighten limits, never loosen them
- **Invariant:** every value that reaches parsing through `jpdf_engine::Document::open` is at
  most the `Limits::default()` value of its field, whatever the front end (Swift, JS, CLI)
  passed. Bindings enter only through `jpdf-engine`; the layers below it take `&Limits`
  unclamped and are called only by the engine, by tests and by the fuzz targets (`fuzz/`, which
  build their own `Limits`).
- **Decided in:** ADR 0008.
- **Enforced by:** `Document::open` calls `Limits::clamped_to(&Limits::default())` before using
  any field (crates/jpdf-engine/src/lib.rs); `clamped_to` destructures `Limits` exhaustively, so
  a new field fails to compile until it is listed (types), and the `all_fields` tests in
  crates/jpdf-traits/src/limits.rs check that each listed field is clamped.
- **Reviewers check:** a new `Limits` field is in `clamped_to` and in the tests' `all_fields`
  literal; a new public entry point that takes `Limits` from a front end clamps it the same way;
  no binding calls a layer below `jpdf-engine`.
- **Paths:** `crates/jpdf-traits/src/limits.rs`, `crates/jpdf-engine/`, `tools/jpdf-cli/`, `bindings/`.

## P2. Backends see per-call bounds and return one error type
- **Invariant:** no method of a `jpdf-traits` backend trait takes `Limits`. A method that bounds
  work on its input takes the small `Copy` struct derived for that call (`DecodeLimits` from
  `Limits::decode_limits`, `RasterLimits`, `FontLimits`), and every fallible method returns
  `BackendError`. The engine alone keeps document-wide accounting; callers map `BackendError`
  into their own error enums.
- **Decided in:** ADR 0004.
- **Enforced by:** the trait signatures in `crates/jpdf-traits/src/` (types), and the
  conformance suites under `crates/jpdf-traits/src/conformance/`, which check the
  `BackendError` variant.
- **Reviewers check:** a new or changed trait method takes the per-call struct, not `Limits` or
  a raw remaining-budget integer the backend could misuse; it returns `BackendError`; the caller,
  not the backend, charges the document-wide budget.
- **Paths:** `crates/jpdf-traits/`, `crates/jpdf-backends/`, and the callers that derive the
  per-call structs and charge the budget: `crates/jpdf-engine/`, `crates/jpdf-filters/`,
  `crates/jpdf-crypt/`, `crates/jpdf-font/`, `crates/jpdf-render/`.

## P3. Third-party code enters only through `jpdf-backends`
- **Invariant:** root workspace members other than `jpdf-backends` depend on no third-party
  crate in their normal or build dependencies; third-party functionality is reached through a
  `jpdf-traits` trait implemented in `jpdf-backends` (CONSTITUTION 11). The fuzz project is
  outside the root workspace with its own lockfile, so `libfuzzer-sys` never enters the root
  lockfile.
- **Decided in:** CONSTITUTION 11; ADR 0005 (fuzz).
- **Enforced by:** reviewer vigilance for the "only `jpdf-backends`" part: no gate checks it
  today. The judge's dependency checks (`cargo deny`, `cargo vet`, protected) check licenses,
  audits and `unsafe` of whatever is added, not which crate adds it; the jpdf-cli dependency
  gate (specs/tooling/cli-dependency-gate.md) checks only the `jpdf-cli` graph. The root
  `Cargo.toml` has `exclude = ["fuzz"]`.
- **Reviewers check:** a `Cargo.toml` change outside `crates/jpdf-backends/` adds no
  third-party normal or build dependency; `fuzz/` stays excluded.
- **Paths:** `**/Cargo.toml`.

## P4. A multi-step tool reports each step; one driver decides the order
- **Invariant:** a `cargo xtask` command whose spec fixes an order of side-effecting steps, or
  runs a step after another failed, records each step's result as a `steps::Outcome` (`Ok`,
  `Finding`, `Infra`, `Failed`) under the step's name; one driver function, calling the steps
  through an injected interface, decides which run and in what order and returns the log; the
  exit code is `steps::exit_code(&log)` (`Failed` 1, else `Infra` 75, else `Finding` 4, else 0).
  `Finding` is only a result the spec gives exit 4 (a failed limits case); a measured result the
  spec records without failing the tool (a regress `crash`, a bench `timeout`, a fuzz `crash`)
  is `Ok`.
  A tool whose every step stops it on the first failure, in source order, needs no driver.
- **Decided in:** ADR 0013.
- **Enforced by:** the types in `xtask/src/steps.rs` (the driver returns the log; steps return
  an `Outcome`; `exit_code` and its table test) and each driver's tests with a recording fake
  (the full order, one run per failing step); for the nightly, `drive` in
  `xtask/src/nightly.rs` and `xtask/src/nightly/tests/driver.rs` (ADR 0013 task 1, #360). The
  real adapters and `run`'s wiring stay reviewer vigilance. The nightly holds it since ADR 0013
  task 2 (#361: the bench, the fuzz pass and `nightly.json` are steps of their own), and
  `cargo xtask ci linux` since #369 (`drive` in `xtask/src/ci_linux.rs` and its tests;
  specs/tooling/ci-linux.md), which ADR 0013's Requirements on future callers had left as the
  known exception, and `cargo xtask ci macos` since #426 (`drive` in `xtask/src/ci_macos.rs`
  and its tests; specs/tooling/ci-macos.md).
- **Reviewers check:** a new or moved step is called by the driver, not by `run` or another
  step; its real adapter maps every error of the function it wraps to `Failed` or `Infra` as
  the spec's exit codes say, and decides nothing about order; no step's result is folded into
  a `bool` or an exit code before the end; the driver's tests cover the new step's failure.
- **Paths:** `xtask/src/`.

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

## P8. One memory cap at the allocator, one charging path, measured
- **Invariant:** in a process that holds the engine, the bytes Rust's global allocator has
  handed out never pass the hard cap `H` (1536 MiB, or lower; 1024 MiB in the fuzz targets),
  counted by `jpdf_alloc::CappedAlloc`. In the non-test code of the crates under `crates/` and
  of `tools/jpdf-cli` (the `cargo xtask mem-lint` scope, ADR 0017 §3), every allocation whose
  size is a runtime value goes through `jpdf-mem`, which refuses it with a typed error
  (`LimitExceeded("memory")`, CLI exit 2) once the counted bytes plus reservations plus the
  request would pass the soft cap `S = H − 128 MiB`; code that allocates on its own (a
  third-party decoder) runs only inside an `admit` reservation of its per-call limits. Every
  limits-harness case and replayed fuzz input ends with exit 0 or 2, its counted peak within
  its baseline (`ops/metrics/limits-peaks.json`, per platform and `--mib`), on Linux its OS
  peak under 2 GiB − 64 MiB, and on macOS its footprint under 2 GiB − 64 MiB and within its
  baseline. The safety of the budget is never argued from a model of allocator behavior.
- **Decided in:** ADR 0017.
- **Enforced by:** nothing yet; ADR 0017's tasks add it. Then: `jpdf-mem`'s fallible API
  (types, task 1); `cargo xtask mem-lint` in `cargo xtask ci linux` (task 6); `CappedAlloc`'s
  refusal at `H` (task 7, after the owner applies the CONSTITUTION 3 exception, tasks 2 and 3);
  the limits harness in `cargo xtask ci linux` at `--mib 64` on every PR, in the nightly at
  500 MiB, and on macOS in `cargo xtask ci macos` (pushes to main only), and the nightly fuzz
  replay (tasks 8 to 10). Checkpoints in input loops, reservations around backend calls, copies
  through trait methods the lint can't list, and the allocator's installation in each binary
  stay reviewer vigilance. Until task 8 is merged, decode and raster stay off the jpdf-cli path
  (specs/core/memory-budget.md, Gate; specs/tooling/cli-dependency-gate.md).
- **Reviewers check:** an allocation in the gated code goes through `jpdf-mem` (from task 6 the
  lint sees the std methods it lists; a method it misses is still a finding); input-sized data
  isn't copied through `clone`, `to_owned`, `From`/`Into` or `extend` outside `jpdf-mem`; each
  loop over input that allocates calls `checkpoint()`; a backend call runs inside a reservation
  of its output plus working bytes; a binary or fuzz target that holds the engine installs
  `CappedAlloc` and its gauge; no cap, soft-cap margin, ceiling or baseline goes up without the
  PR saying why (CONSTITUTION 14). **The process rule:** a memory finding about allocator
  behavior is a blocker or major only with a concrete input and one of those violations, or a
  measurement (a harness or fuzz case that fails). A predicted allocator behavior
  (fragmentation, arenas, retention, rounding) with no measurement is a minor whose fix is a new
  harness case, never a new model term or default. ADR 0010's other grades still apply as they
  are: a false statement, or a missing test for a behavior or limit the PR claims (an
  exact-boundary test of `S`, say), is a major. A finding about code that doesn't exist yet is
  answered by ADR 0017's Requirements on future callers or by the "Requirements on future code"
  list in specs/core/memory-budget.md (which exists today and which ADR 0017 task 11 keeps):
  disputed as covered by one of them, or added to that spec list in the same PR; no issue is
  filed for it.
- **Paths:** `crates/`, `tools/jpdf-cli/`, `fuzz/`, `bindings/`, `apps/macos/JPDFHelper/`,
  `xtask/src/limits.rs`, `xtask/src/limits/`, `specs/core/memory-budget.md`.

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
  numbered milestone only by term 1 starting to hold, an owner pick, or an audit's or a retro's
  request (ADR 0027 removed the overlap pull and the term 2 pull), recorded in a tagged
  `jacobdam` comment `🤖 jpdf-agent Pulled from Ops: <Mn> (<why>)` that keeps it there.
- **Decided in:** ADR 0019 (amending ADR 0012 §2); terms 2 and 5 and the overlap pull removed by
  ADR 0027 clause 6.
- **Enforced by:** the Planner's ops/tick/planner.md step 2 on every run (ADR 0019 task 1); the
  audit's list of strict-list `Ops` issues (ops/tick/audit.md) and the weekly retro's `Ops` count (ops/tick/retro.md step 5);
  the rest is reviewer vigilance. ADR 0018 task 3 (#482) measures the moves once it lands.
- **Reviewers check:** a TICK passage that files issues or moves them between milestones keeps
  clause 1's terms and adds none without an ADR; it doesn't file a strict-list follow-up in a
  numbered milestone on its subject alone; a rule that reads an owner pick reads it only from
  `jacobdam` comments, untagged as the owner feed tests it, or from the `Owner pick:` marker
  after reading its link, ordered by the owner comment's `created_at`; no Planner text moves an
  owner pick or pulls an `Ops` issue into a milestone by overlap.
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

## P11. Lenient reads are listed tolerances or the one rebuild; one view per document
- **Invariant:** every deviation from ISO 32000-2 the reader accepts is either a tolerance
  listed in `specs/core/recovery.md` (one reading, never a choice between two objects for one
  reference) that sets its kind in `recovery()`, or the rebuild. The file's cross-reference is
  the view unless the chain read fails with `Malformed` or an entry that `Document::open` uses
  doesn't hold its object; then one forward scan, at most once per open, replaces the whole
  view and is never merged with the sections that did read. An unused bad entry changes
  nothing. `LimitExceeded` and `Unsupported` never start the rebuild. A view doesn't change
  once `open` returns. The rebuild uses only limits that existed before it (the one lexing
  budget, carried over; `max_xref_entries` for every header found, with one table alive at a
  time; `max_objects_per_document`; the per-parse limits; `jpdf-mem`), its work is linear in
  the file's size, and every answer comes after a lexing-budget check of every byte lexed for
  it.
- **Decided in:** ADR 0021.
- **Enforced by:** nothing yet beyond the types on main (the entries and trailer of
  `XrefDocument` are set only when it is built, and its methods take `&self`); ADR 0021's tasks
  add the rest. Then: the `Recovery` type, one exhaustive enum of tolerance kinds and one
  rebuild cause (types, task 1); rebuild cases in `cargo xtask limits` (measurement, task 2);
  #583's `wide` run against qpdf's open rate. No lint can tell a lenient read from a strict
  one, so the rest is reviewer vigilance.
- **Reviewers check:** a read that accepts a deviation has its row in `specs/core/recovery.md`,
  its enum kind, a fixture that sets exactly that kind and a near miss that sets none (each
  asserting the whole `Recovery`); nothing chooses between two definitions of one object
  outside the rebuild; the rebuild is started only by a `Malformed` chain read or a bad entry
  the open used, never by a limit or unsupported error or by an unused entry, never after
  `open` returns, and its table and trailer replace the chain's, never merge with them; it adds
  no `Limits` field and no budget of its own; each new exit path checks the lexing budget
  before it answers; a writer or verifier that reads a document checks `recovery()` as ADR
  0021's Requirements on future callers say (an incremental update is strict or refused, and a
  signed revision is never read through the rebuilt view).
- **Paths:** `crates/jpdf-syntax/`, `crates/jpdf-cos/`, `crates/jpdf-engine/`,
  `crates/jpdf-filters/`, `crates/jpdf-write/`, `crates/jpdf-edit/`, `crates/jpdf-sign/`,
  `specs/core/recovery.md`, `specs/core/streams.md`, `specs/core/xref.md`,
  `specs/cli/jpdf-cli.md`.

## P12. Secrets enter as text, stay in jpdf-crypt's types, and one rule decides what is decrypted
- **Invariant:** a password reaches the engine as Unicode text (`&str`; a Swift or JS string
  through the bindings; a `jpdf-cli --password` argument that is valid UTF-8, at most 1024
  bytes) and is encoded, prepared and cut only in Rust, into at most two candidates per
  revision (ADR 0022 point 1). The copies of the password, its candidates, the file key,
  per-object keys and the intermediate hashes that jpdf-crypt keeps live only in `jpdf-crypt`
  types with fixed-size storage, no derived `Debug`, `Display`, `Clone`, `Serialize` or
  `PartialEq` and no public byte accessor; a secret a `Hasher` or `Cipher` call returns in a
  `Vec` is copied into such a type and the `Vec` overwritten (backend internal state is not
  wiped, point 3). The password lives for one call (a later call that needs it, such as M6's
  upgrading rewrite, takes it again as an argument), the file key for the `Document`; no value
  the engine returns (errors, `EncryptionInfo`, `Debug` output) carries any of them. In an
  encrypted document, every string and stream is decrypted or exempted by one function of
  `jpdf-crypt`, called only from jpdf-syntax through its `Decryptor` seam, with the `/Encrypt`
  and `/ID` that ADR 0022 point 5 selects; the exemptions are exactly point 7's. Unlocking does
  at most a fixed amount of work whatever the file holds (point 11: at most four candidate
  checks, a first `/ID` element of at most 1024 bytes, at most 287 rounds of Algorithm 2.B per
  derivation, behind an explicit loop cap). Weak schemes are read and reported, never newly
  created (a file that has one keeps it through an incremental save); malformed AES data is
  read by point 9's listed tolerances, never longer than its input.
- **Decided in:** ADR 0022.
- **Enforced by:** nothing yet; ADR 0022's tasks and #579 to #581 add it. Then: jpdf-syntax's
  encrypted-document typestate, which resolves nothing but the encryption dictionary and the
  objects its values reference until a handler is attached (types, task 1); the secret types'
  missing derives (types, #579); a leak test that formats every error variant and secret type
  of jpdf-crypt (#579, #580) and every `EngineError` an open returns, right, wrong and owner
  passwords included (#581; `EncryptionInfo` from task 3), and finds neither the marker
  password, a candidate nor the file key (measurement); the Algorithm 2.B stop predicate
  tested on its own with injected values of E's last byte, below the cap and at it (#580); a
  fixture per exemption and a near miss that is decrypted (#581); an exact-boundary test per
  length bound. That the rule function is called only through the seam is reviewer vigilance.
  Zeroing on drop is best effort and not claimed; the claim is the process boundary (PLAN.md
  §2).
- **Reviewers check:** a password parameter is text, not bytes, at every engine, binding and
  CLI entry point, and no Swift or TS code transforms it; a type holding a secret derives none
  of the listed traits and exposes no bytes outside `jpdf-crypt`, and a secret returned in a
  `Vec` is copied and the `Vec` overwritten; no error variant or message holds a password,
  candidate, key or decrypted byte, and a new variant gets its leak case; no code outside the
  one rule function chooses whether an object is decrypted, nothing calls it except the seam,
  and a new object source is classified by it; a comparison of a computed `/U` or `/O` with
  the file's needs no constant-time code (ADR 0022 point 4); a new key derivation or candidate
  keeps point 11's bound and has a test for it; decrypted output is charged as a filter
  stage's output is (P8).
- **Paths:** `crates/jpdf-crypt/`, `crates/jpdf-syntax/`, `crates/jpdf-filters/`,
  `crates/jpdf-engine/`, `tools/jpdf-cli/`, `bindings/`, `specs/core/security-handler.md`.

## P13. A gate's configuration cells and coverage clauses each have a fixture
- **Invariant:** every build configuration the compiled-read check of specs/tooling/arlington.md
  item 10 (`tools/arlington/tests/shipped_reads.rs`) runs is a named cell (a profile, a feature
  mode, and all shipped packages together or each one alone), and for each cell a fixture read
  that only that cell compiles gives exactly one finding; a cell for which no such read exists
  is not run, and the spec names the cells that cover it. Each clause of item 10's "Not seen"
  list and each limitation sentence of item 10 names the item 10 checks it is about (of the
  resolved-graph check, the word scan, the blob-id scan and the compiled check) and the fixture
  that runs its input through those checks on one tree: no finding for a "Not seen" clause,
  one finding for its nearest seen neighbour. A clause no fixture can build says so, with the
  reason, and claims nothing more. Until ADR 0024's task 2 merges, item 10's text as task 1
  leaves it is exempt from naming checks and fixtures (not from being true).
- **Decided in:** ADR 0024.
- **Enforced by:** nothing yet; ADR 0024's tasks 1 and 2 add it. Then: the cells as a
  product of three enums that the check iterates, mapped to distinct fixture reads by an
  exhaustive `match` and pinned at 12 by a literal (types); a fixture workspace with one read
  per cell, each cell run alone reporting exactly its own read and the whole check all 12 (a
  gate, in `cargo nextest`); a "Not seen" fixture and a seen neighbour per clause (task 2;
  until it merges, item 10's text as task 1 leaves it is exempt).
  That each prose clause names its fixture is reviewer vigilance.
- **Reviewers check:** a new configuration, axis value or package-set mode of the check has
  its cell and a read only it compiles (a read that two cells compile pins neither); a changed
  or new "Not seen" clause or limitation sentence in item 10 names its checks and its fixture
  pair, and the pair runs those checks (item 10's text as task 1 leaves it is exempt until ADR
  0024's task 2 merges); a closed gap turns its "Not seen" fixture into a seen one in the
  same PR; a sentence about what cargo or rustc does states only what the fixture or a command
  recorded in the PR reproduced.
- **Paths:** `tools/arlington/tests/`, `specs/tooling/arlington.md`.

## P14. A tolerance accepts a closed set, measured against the engines on all its neighbors
- **Invariant:** every tolerance (P11) added or changed after ADR 0025 states its accepted
  inputs as an exact pattern, and within its neighborhood (every input that differs from an
  accepted shape in the places the rule reads, up to the rule's look-ahead plus one, over one
  value of each class that either reference engine or the rule distinguishes, the classes
  found by sweeping all 256 byte values, or ADR 0025's value list, at each place) the reader
  accepts exactly the inputs on which the engines agree, with their reading, plus a split
  input only where ADR 0025 point 3's framing exception picks one engine's reading, with that
  engine's reading. The engines' readings come from a committed script and its committed
  output, with the engine versions. Only the tolerances ADR 0025's Requirements on future
  callers 1 exempts by name (those on main at its merge, ADR 0021 point 7's list, PR #756's
  item 5 and PR #740's reading) keep their rows without one, until a change to their
  pattern.
- **Decided in:** ADR 0025.
- **Enforced by:** nothing yet; ADR 0025 task 1 adds the first table and test (stream data
  start). Then: per tolerance, a table-driven test that reads the committed engine output and
  checks every neighborhood input (measurement). That a new tolerance has one is reviewer
  vigilance.
- **Reviewers check:** a lenient read states its pattern exactly, with no "any X" that the
  table doesn't cover; its byte classes come from the 256-value sweep through both engines,
  not from ISO 32000-2's tables; the neighborhood enumerates one value of each class at each
  place up to the look-ahead plus one, with each terminator class and the unbounded parts
  repeated; the table is the committed script's output (rerun it on a few inputs); the test
  takes expected outcomes from the table, not from the pattern; a split input is accepted only
  under ADR 0025 point 3's exception, naming the engine whose reading it takes.
- **Paths:** `crates/jpdf-syntax/`, `crates/jpdf-cos/`, `crates/jpdf-engine/`,
  `crates/jpdf-filters/`, `specs/core/recovery.md`, `specs/core/streams.md`,
  `specs/core/xref.md`, `specs/cli/jpdf-cli.md`.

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
  milestone holds a process-area issue only by its gate or last step (term 1), an owner pick
  (term 4) or an audit's or retro's ask (term 6). `security` and `sev:*` cover hostile input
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
  1, 4 and 6 without an ADR; no tier or severity text relaxes an existing check (it only
  orders new work); a session other than the Planner never sets `exit-path`; no text defers
  process issues for the work mix.
- **Paths:** `ops/TICK.md`, `ops/tick/`, `AUTOMATION.md`, `ops/areas.toml`, `xtask/src/next_session.rs`,
  `xtask/src/next_session/`, `xtask/src/issue_lint.rs`, `specs/tooling/next-session.md`,
  `specs/tooling/issue-lint.md`, `docs/adr/0009-security-severity-and-release-gates.md`.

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
  `xtask/src/instructions.rs`, `docs/adr/_TEMPLATE-design.md`.
