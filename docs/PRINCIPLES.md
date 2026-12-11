# Principles: how the jpdf product is built

Each entry is an invariant of the product (ops/areas.toml, areas of `kind = "product"`): the
engine, the apps and bindings, and the tooling that builds and tests them (`cargo xtask`,
`tools/`, `fuzz/`), with the ADR that decided it, how it is enforced and what a reviewer checks
(ADR 0011 §6). The principles of the system that builds jpdf (the process: sessions, the
scheduler, reviews, retros, capacity) are in ops/PRINCIPLES.md; an entry is filed by the kind
of what it constrains (ADR 0029). The CONSTITUTION's rules apply everywhere and are not
repeated here; the lesson files (`ops/lessons/`) are about how the agent works, not the product.

**Who reads it, and how `Paths:` match a change:** ops/PRINCIPLES.md, Who reads it; it covers
both files. The two files share one ID sequence (ADR 0029 clause 3): an ID is never reused or
renumbered, and a new entry takes the ID after the highest in either file or in an open PR
(ops/PRINCIPLES.md P18).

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

## P3. Third-party code enters the product only through `jpdf-backends`
- **Invariant:** product members (CONSTITUTION 8: `crates/`, `bindings/` and the shipped tools)
  other than `jpdf-backends` depend on no third-party crate in their normal or build
  dependencies; third-party functionality is reached through a `jpdf-traits` trait implemented
  in `jpdf-backends` (CONSTITUTION 11). Tooling members (`tools/*` that don't ship, `xtask`) may
  depend directly on crates that pass rules 9 and 10 at the tooling criterion. The fuzz project is
  outside the root workspace with its own lockfile, so `libfuzzer-sys` never enters the root
  lockfile.
- **Decided in:** CONSTITUTION 11; ADR 0005 (fuzz).
- **Enforced by:** reviewer vigilance for the "only `jpdf-backends`" part: no gate checks it
  today. The judge's dependency checks (`cargo deny`, `cargo vet`, protected) check licenses,
  audits and `unsafe` of whatever is added, not which crate adds it; the jpdf-cli dependency
  gate (specs/tooling/cli-dependency-gate.md) checks only the `jpdf-cli` graph. The root
  `Cargo.toml` has `exclude = ["fuzz"]`.
- **Reviewers check:** a `Cargo.toml` change to a product member outside
  `crates/jpdf-backends/` adds no third-party normal or build dependency; a tooling member that
  takes one isn't reached by the product (`product_reach`) and has a `safe-to-run` `policy`
  entry; `fuzz/` stays excluded.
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
- **Enforced by:** in part. Now: `jpdf-mem`'s fallible API (types, task 1;
  `crates/jpdf-mem/tests/`), which jpdf-syntax, jpdf-cos, jpdf-traits, jpdf-backends and
  jpdf-cli allocate through, with boundary tests at the soft cap (task 4 and task 5 part 1, e.g.
  `tests/global_meter.rs` in jpdf-syntax and jpdf-cos); `CappedAlloc`'s count and refusal at
  `H` in `crates/jpdf-alloc` (task 7, under CONSTITUTION 3's allocator exception, which the
  judge's policy check holds it to; `crates/jpdf-alloc/tests/`), installed in jpdf-cli with
  `JPDF_MEM_CAP_MIB` and `JPDF_MEM_REPORT` (`tools/jpdf-cli/tests/memory.rs`); the limits
  harness against its baseline (specs/tooling/limits.md) in `cargo xtask ci linux` at `--mib 64`
  on every PR and in the nightly at 500 MiB (task 8, #517), and with the footprint on macOS in
  `cargo xtask ci macos` at `--mib 64`, pushes to main only (task 9, #518); every fuzz target
  under `CappedAlloc` at 1024 MiB with its gauge (`every_target_installs_the_capped_allocator`
  in `xtask/src/fuzz.rs`) and the nightly's replay of each corpus without a sanitizer under
  `ulimit -v 2097152` (task 10, #519; specs/tooling/nightly.md item 13); jpdf-cli's failure
  messages and `validate_flag` (task 5 part 2, #802); `cargo xtask mem-lint` in `cargo xtask ci
  linux`, clippy's `disallowed_methods` at `forbid` over the gated code with the std methods of
  `xtask/mem-lint/clippy.toml` (task 6, #515; specs/tooling/mem-lint.md). Not yet: for replayed
  fuzz inputs, the counted peak against a
  baseline and the OS peak under 2 GiB − 64 MiB (the replay checks only each exit status, under
  the 1024 MiB cap and the 2 GiB address-space limit).
  Checkpoints in input loops, reservations around backend calls, copies
  through trait methods the lint can't list, and the allocator's installation in each binary
  stay reviewer vigilance. Decode and raster stay off the jpdf-cli path until their own harness
  cases pass (specs/core/memory-budget.md, Gate; specs/tooling/cli-dependency-gate.md). The
  model these replace, `jpdf_syntax::MemoryBudget`, is deleted (task 11, #520), so nothing argues
  the budget from a sum of limits.
- **Reviewers check:** an allocation in the gated code goes through `jpdf-mem` (the lint sees
  the std methods it lists; a method it misses is still a finding); input-sized data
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

## P11. Lenient reads are listed tolerances or the one rebuild; one view per document
- **Invariant:** every deviation from ISO 32000-2 the reader accepts is either a tolerance
  listed in `specs/core/recovery.md` (one reading, never a choice between two objects for one
  reference) that sets its kind in `recovery()` (after `open`, in the result of the job that
  noted it, ADR 0046 point 6), or the rebuild. The file's cross-reference is
  the view unless the chain read fails with `Malformed` or an entry that `Document::open` uses
  doesn't hold its object; then one forward scan, at most once per open, replaces the whole
  view and is never merged with the sections that did read. An unused bad entry changes
  nothing. `LimitExceeded` and `Unsupported` never start the rebuild. A view doesn't change
  once `open` returns. The rebuild uses only limits that existed before it (the one lexing
  budget, carried over; `max_xref_entries` for every header found, with one table alive at a
  time; `max_objects_per_job`, named `max_objects_per_document` before ADR 0046 task 1;
  the per-parse limits; `jpdf-mem`; all within `open`'s job), its work is linear in the
  file's size, and every answer comes after a lexing-budget check of every byte lexed for
  it.
- **Decided in:** ADR 0021; ADR 0040 for where the rebuild scan resumes after a failed value.
- **Enforced by:** nothing yet beyond the types on main (the entries and trailer of
  `XrefDocument` are set only when it is built, and its methods take `&self`); ADR 0021's tasks
  add the rest. Then: the `Recovery` type, one exhaustive enum of tolerance kinds and one
  rebuild cause (types, task 1); rebuild cases in `cargo xtask limits` (measurement, task 2);
  #583's `wide` run against qpdf's open rate; the `Resume` type, the only way the scan moves
  after a failed value (types, ADR 0040 task 1). No lint can tell a lenient read from a strict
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
  signed revision is never read through the rebuilt view). After a failed value, the scan
  moves its search only to the `Resume` the parser reports, and nothing in the scan steps back
  from a lexer position by a count. A new failure path of the parser or the scan has a rule in
  ADR 0040's list and a fixture with a near miss. No byte inside a complete string, name or
  number, or inside a reference's parts, is searched again, and no byte after the rejected
  token or the reference's `R`, from the rejected keyword's first byte, or from the byte that
  failed is skipped.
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
- **Enforced by:** in part: #579 added the secret types' missing derives and jpdf-crypt's
  leak test for revisions 2 to 4 (crates/jpdf-crypt); ADR 0022's tasks, #580 and #581 add the
  rest. Once they merge: jpdf-syntax's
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
- **Enforced by:** the cells as a product of three enums that the check iterates
  (`Cell::all()` in `tools/arlington/tests/shipped_reads.rs`), mapped to distinct fixture
  reads by an exhaustive `match` and pinned at 12 by a literal (types); a fixture workspace
  with one read per cell, each cell run alone reporting exactly its own read and the whole
  check all 12 (a gate, in `cargo nextest`: `each_cell_compiles_only_its_own_read`, ADR 0024
  task 1). A "Not seen" fixture and a seen neighbour per clause (a gate, ADR 0024 task 2):
  `coverage_tree` holds every "Not seen" case at once and
  `coverage_not_seen_cases_give_no_finding` runs the four checks on it, and each
  `coverage_seen_*` test changes one case and asserts its exact findings, listed by an
  exhaustive `match` over `Seen` (`seen_findings`). That each prose clause names its fixture
  is reviewer vigilance.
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
  pattern. The "key twice" value of ADR 0025's list is P22's: measured once by the
  repeated-key rule's table, not in each tolerance's table (ADR 0033). An exempt tolerance
  keeps an input of its pattern while qpdf, or a majority of the engines on its row of
  `specs/core/recovery.md`, read it as jpdf does, the reading picks one object per
  reference, and jpdf shows every page an engine on its row shows (ADR 0039); any other
  input is read strictly. A change that only removes inputs from an exempt tolerance keeps
  the exemption for the rest, with no enumeration. A change that accepts a new input is
  enumerated: ADR 0025 point 3 decides the new inputs, ADR 0039 the kept ones.
- **Decided in:** ADR 0025; ADR 0039 (exempt tolerances).
- **Enforced by:** nothing yet; ADR 0025 task 1 adds the first table and test (stream data
  start). Then: per tolerance, a table-driven test that reads the committed engine output and
  checks every neighborhood input (measurement). That a new tolerance has one is reviewer
  vigilance. For an exempt tolerance, `each_tolerance_sets_exactly_its_kind` pins jpdf's
  reading on its fixtures; the engine cells of its row are hand-run (ADR 0039).
- **Reviewers check:** a lenient read states its pattern exactly, with no "any X" that the
  table doesn't cover; its byte classes come from the 256-value sweep through both engines,
  not from ISO 32000-2's tables; the neighborhood enumerates one value of each class at each
  place up to the look-ahead plus one, with each terminator class and the unbounded parts
  repeated; the table is the committed script's output (rerun it on a few inputs); the test
  takes expected outcomes from the table, not from the pattern; a split input is accepted only
  under ADR 0025 point 3's exception, naming the engine whose reading it takes; a PR that
  removes inputs from an exempt tolerance names each one on which ADR 0039's three
  conditions fail, with the engine runs, not only that the engines split.
- **Paths:** `crates/jpdf-syntax/`, `crates/jpdf-cos/`, `crates/jpdf-engine/`,
  `crates/jpdf-filters/`, `specs/core/recovery.md`, `specs/core/streams.md`,
  `specs/core/xref.md`, `specs/cli/jpdf-cli.md`.

## P21. A test binary without libtest takes a closed argument set; the counter test checks a read after every allocator call
- **Invariant:** a test target declared with `harness = false` takes only filters, `--list`,
  `--format terse` (or `--format=terse`), `--ignored`, `--exact` and `--nocapture` (what `cargo
  test` and `cargo nextest` pass on their own), refuses any other argument with exit 101 before
  any check runs, and exits 0 only when every check of every selected test passed or no test
  was selected. In `crates/jpdf-alloc/tests/count.rs` (and any test that later moves under ADR
  0032), every allocator call between the first and last read of the process-wide allocation
  counter is followed, before the next call, by a read of the count and the peak, each
  compared exactly with the count read before the call plus the call's change, and the larger
  of the peak read before the call and that count. `crates/jpdf-alloc/tests/cap.rs` is outside
  this second sentence: it keeps libtest and doesn't read both values after every call (it reads
  the peak once, at the cap), measured stable under load (ADR 0032, Requirements on future callers).
- **Decided in:** ADR 0032.
- **Enforced by:** a gate: `crates/jpdf-alloc/tests/args_table.rs` checks the argument reader
  (`tests/args/mod.rs`) table-driven, and `count.rs` checks its own command line by running
  itself as a child after its last counter read (`-Z unstable-options` must exit 101 before
  entering `checks`, whose first line prints, `--list --format terse` must list its one test,
  with `--ignored` added nothing, and with a closed stdout the listing and a run exit 1 without a
  panic); both run in CI's nextest run (#892). Types, in part: every step of `count.rs` goes
  through one helper, `Meter::call`. `cargo mutants` on jpdf-alloc is the measurement. That no
  allocator call is made outside the helper, and that no counter read comes before `main` reads
  its arguments (outside `checks`, which prints first), is reviewer vigilance.
- **Reviewers check:** no argument outside the set is accepted, and every one outside it exits
  101 before a check runs (`main` reads the arguments first); a difference from libtest outside
  the set is not a finding unless the binary exits 0 for it; a failed check exits non-zero;
  every allocator call in `count.rs`'s checks (setup calls included) is followed by a read of
  both values before the next call, each checked exactly against values from the reads before
  it; no retry of a counter check; `main`'s `--list` writes exactly what `Args::listing` returns
  for the arguments `main` parsed (#892: a test listed under `--ignored` too is skipped by
  nextest as ignored).
- **Paths:** `crates/jpdf-alloc/tests/`, `specs/core/allocator.md`, `**/Cargo.toml`.

## P22. A repeated dictionary key is read by one rule, in jpdf-syntax
- **Invariant:** how a key that appears more than once in a dictionary is read is decided
  in jpdf-syntax, for every dictionary the reader reads: `Dict::get` reads the last entry, and
  no entry when that is null, as qpdf, mutool and pdfinfo read every repeat measured (#739,
  #976); `TrailerParts::fill_from` and the trailer `/Encrypt` and `/ID` reads use it. No crate
  other than jpdf-syntax inspects a dictionary's entries for
  repeated keys or refuses, compares or picks among a repeated key's values: for any key it
  reads, in a dictionary within its entry bound, its outcome with the key repeated equals
  its outcome on the dictionary rebuilt from `Dict::get`'s answer (no entry for `None`, one
  entry holding the value for `Some`), except the recovery report's `RepeatedKey`, which
  jpdf-syntax's lookup (`Dict::lookup`) sets for a repeat (#1120, specs/core/recovery.md).
  The rule's reading is measured by its own P14 table, with a near miss for each caller
  (#739); a tolerance's own table doesn't repeat the "key twice" value.
- **Decided in:** ADR 0033.
- **Enforced by:** measurement: the engine tables of specs/core/repeated-keys.md and their
  tests, which check each engine and jpdf against the last-entry reading on every repeat row
  (#974, #975, #976); ADR 0033 task 1 adds jpdf-crypt's equivalence test. That no other crate
  scans for repeated keys is reviewer vigilance.
- **Reviewers check:** no code outside jpdf-syntax iterates a dictionary's entries to find,
  count, compare or choose among repeated keys (counting all entries for a size bound is
  not that); a lookup in a crate outside jpdf-syntax goes through `Dict::get` or
  `Dict::get_noting` (directly or through a helper that calls one), never reading whether a
  key repeats; a security handler value accepted outside ADR 0033
  Decision point 4's strict set is a row of its committed engine table.
- **Paths:** `crates/`, `specs/core/security-handler.md`, `specs/core/recovery.md`.

## P29. A tool opens its repository inputs with no link at any component, in one open; its writes are checked once
- **Invariant:** a development tool that reads or writes a file under `tools/corpus/manifests/`
  takes the checkout root from its crate path lexically; reads each such input only through
  tools/fsio's reading function, which opens it with no symlink at any component of its absolute
  path as one open (macOS `O_NOFOLLOW_ANY`) or a walk from `/` of opens each relative to the
  directory before it (Linux),
  and refuses from the handle anything but a regular file with one link; checks each output path
  for links once before any work and writes only through the checked path; and names no input
  bytes in an error about a repository input. A write moved by a link swapped in during the run
  is the one residual.
- **Decided in:** ADR 0044.
- **Enforced by:** types (`RepoInput`, whose only constructor is the reading function, and the
  checked `Outputs`; ADR 0044 task 1); the rest is reviewer vigilance.
- **Reviewers check:** no repository input is opened by path, checked by name first, or parsed
  from anything but a `RepoInput`; the per-target flag values match the target's `<fcntl.h>`; the
  root is not resolved through `..` on the disk; an error about a repository input holds no field
  value or line text; each command has a test, through its entry function, that a symlink and a
  hard link at its input make it fail, with harmless stand-ins (never the sealed manifest or a
  protected path). A finding that reads through a link, present before the run or swapped in
  during it, is a defect of the tool; one that moves a write by a swap during the run is at most
  a minor (clause 5).
- **Paths:** `tools/corpus/`, `tools/fsio/`, `xtask/src/nightly.rs`, `specs/tooling/corpus.md`,
  `specs/tooling/fsio.md`.

## P30. The reader reads only through `FileBytes`; a run that stops for missing bytes leaves its state as at its last commit point
- **Invariant:** for any file and any sequence of supplies, reruns, evictions and cancels, each
  operation that ends gives the result it gives on the file with every chunk held, run after
  the same operations that ended before it, under the same limits (but for
  `LimitExceeded("memory")`); a run that ends in `NeedData`, and a cancel, leave `DocState` as it
  was at its operation's last commit point; every `NeedData` names at least one chunk not held when it
  was returned; no code outside `FileBytes` reads the file's bytes.
- **Decided in:** ADR 0045.
- **Enforced by:** ADR 0045 tasks 3 to 5 add the types (`XrefDocument` owns
  `FileBytes`; its mutable state is `DocState`, written only through logged methods), task 6
  the starved-source harness (measurement), and task 7 (#1158) the lint `cargo xtask
  reader-lint` in `cargo xtask ci linux` on `NeedData` arms, catch-all error arms and
  `Cell`/`RefCell` outside `DocState`'s and `FileBytes`'s modules, with its allow list
  (specs/tooling/reader-lint.md); reviewer vigilance for what they don't see.
- **Reviewers check:** no reader holds or builds a `&[u8]` or `Vec<u8>` of the whole file; no
  code catches `NeedData` outside the engine's supply loop, by an arm or by a combinator; every
  write a reader makes that outlives a run goes through a `DocState` method that logs it, and
  no reader keeps state between runs anywhere else; only the readers ADR 0045 point 6 names
  (or a later ADR adds) have commit points, and a rerun runs nothing before the last one; a
  `NeedData` names only the chunks of the range being read (or, for the rebuild scan, its next
  batch), never the whole file; linearization data decides only fetch order, never what an
  object is.
- **Paths:** `crates/jpdf-syntax/`, `crates/jpdf-cos/`, `crates/jpdf-engine/`,
  `tools/jpdf-cli/`, `bindings/`, `specs/core/`.

## P31. A job checks only its own trace; workers hold replicas; edits live in an overlay; display items name their source
- **Invariant:** a job (one engine call the host makes, ADR 0045's operation) gives a final
  result that depends only on the file's bytes, the limits, the overlay's state and its own
  call, after any history of other jobs (cancelled ones included), with any bytes held and on
  any replica, except a `LimitExceeded("memory")`. Every check a job makes (each per-job limit,
  the resident cap, the retained cap's admission, overlap) reads only the job's tally, which a
  miss and a hit build from the same events, and what `open` fixed. No per-job count outlives its
  job, and no per-document cap is reset. A document is `Send` and no engine API needs `Sync`:
  parallelism is by replicas. The base doesn't change after `open`; every edit is a transaction
  in the overlay; an incremental save appends exactly the overlay's net change since the last
  save to the bytes as last saved, and reopening it gives the document's values. Every display
  item names the operator and stream that drew it.
- **Decided in:** ADR 0046 (which amends ADR 0045 points 4, 5 and 8 and its invariant: ADR 0046
  point 9).
- **Enforced by:** nothing yet. ADR 0046 task 1 adds the types (the tally in `DocState`, zero at
  `begin`; the `Send` assertion; each `Limits` field's kind), task 2 `read(key)`, the records
  and the admission from the tally, task 3 the resident check on the tally, task 5 the history
  harness (measurement), tasks 8 and 9 the overlay and the reopen harness, task 6 the provenance
  check; reviewer vigilance for what they don't see. The value cache's module holds
  interior-mutable state outside `DocState` (ADR 0046 point 9 (c)): P30's lint allows it, and
  P30's "no state between runs anywhere else" reads with that exception.
- **Reviewers check:** every read of a cached value goes through `read(key)`, and a new cache
  stores a record with each value; a production appends an event for each charge, file read,
  tolerance kind, span, dependency read, overlay entry read and absent number looked up, and no
  check reads a cache, its free room or the chunk store; a production catches only a
  dependency's `Malformed` or `Unsupported`, and the overlap check runs on outer reads only;
  admission reads the tally, and eviction
  takes only values the running job hasn't admitted, least recently used first; an overlay
  change evicts every cached value whose record names, directly or through its dependencies,
  what it changed; no count that a job charges outlives the job; a host with no user runs each
  command as one job; no code reads a clock to decide a result, and each new input loop's
  checkpoint checks the cancel signal; no engine type gains a `Sync` requirement or shared
  mutable state between replicas; no code writes the base after `open`, and every edit path goes
  through `commit`; a save writes no byte before the last save's end; a new display item kind
  takes a provenance.
- **Paths:** `crates/jpdf-syntax/`, `crates/jpdf-cos/`, `crates/jpdf-filters/`,
  `crates/jpdf-engine/`, `crates/jpdf-content/`, `crates/jpdf-render/`, `crates/jpdf-font/`,
  `crates/jpdf-color/`, `crates/jpdf-text/`, `crates/jpdf-edit/`, `crates/jpdf-write/`,
  `crates/jpdf-traits/src/limits.rs`, `tools/jpdf-cli/`, `bindings/`, `specs/core/`.

## P34. Stream data is decoded through the document's one seam, one counter and the engine's backends
- **Invariant:** every decode of a document's stream data runs `jpdf_filters::decode` through
  the document's one `StreamDecoder` (a jpdf-syntax trait that jpdf-filters implements), built
  by jpdf-engine over the backends it alone constructs from jpdf-backends, under the limits the
  document was opened with (clamped, P1), and charges the document's one decode counter
  (`DecodeBudget`), which lives in jpdf-syntax's document state and whose kind, per document or
  per job, is ADR 0046's (P31). A cross-reference or object stream decodes its whole chain or
  fails with `Malformed` at its offset, a `LimitExceeded` of the limit's own kind (the memory
  refusal included), or `Unsupported`; a refused chain is refused before any stage runs; a
  failed decode keeps its charges and caches nothing. Decryption runs before decoding, through
  the `Decryptor`.
- **Decided in:** ADR 0049.
- **Enforced by:** nothing yet. ADR 0049 task 1 adds the types (the trait and its kind enum, the
  required decoder argument of `XrefDocument::parse` and `open`, the limits and counter passed
  by the document), task 2 the decoder's tests, task 3 the jpdf-cli dependency gate's new
  allowed set and registry rule and the limits harness's decode cases, task 4 the
  object-stream case; reviewer vigilance for what they don't see.
- **Reviewers check:** no code outside jpdf-filters calls `jpdf_filters::decode` on a
  document's stream data except through the seam; no code builds a second backend set, a
  decoder with limits of its own, or a second decode counter for a document (a `DecodeBudget`
  built outside jpdf-syntax's document state is a finding, tests of jpdf-filters' own functions
  aside); the counter is restored with the other `DocState` counters on `NeedData` (P30); no
  reader catches a `LimitExceeded` from a decode (only a `Malformed` or `Unsupported` at an
  `/XRefStm` is ignored); the `StreamDecoder` never decrypts and the `Decryptor` never decodes;
  a binding passes no backend or decoder; a backend that allocates outside `jpdf-mem` runs
  inside an `admit` (P8); a new crate on the jpdf-cli path comes with its own limits-harness
  case in the same PR.
- **Paths:** `crates/jpdf-syntax/`, `crates/jpdf-filters/`, `crates/jpdf-engine/`,
  `crates/jpdf-backends/`, `tools/jpdf-cli/`, `bindings/`, `specs/core/`.

## P35. A tool run longer than a session keeps checked per-unit records outside the checkout and publishes only what one run writes
- **Invariant:** a development tool whose run can outlast a session (the archive build of
  `tools/corpus`, the `wide` run of #583) reads its slow work through records kept outside the
  checkout, one per unit of work (an archive for the build), written only once the unit is
  done; every run plans from scratch and takes from an earlier run only what a record holds;
  a run skips a unit only for a record that passes the hostile-input read and matches its own
  plan and pins, and publishes only after a check in that run ties every record to its plan,
  pins and the kept bytes; a record that fails is redone, never trusted and never fatal; one
  run per unit set at a time; a run that stops for
  its deadline or a failure writes nothing in the checkout and keeps its finished records; and
  what a run publishes is byte for byte what one uninterrupted run with the same code and
  inputs writes. An uninterrupted run takes the same path, not a second one.
- **Decided in:** ADR 0050.
- **Enforced by:** types (the publish step takes only checked units; ADR 0050 task 1); task 2's
  replay of the regress build against the committed manifest; the rest is reviewer vigilance.
- **Reviewers check:** no write in the checkout (a manifest, pins, a directory) before every
  unit has a record checked in that run; no record used to publish unchecked, including one the
  same run wrote; no field of an output taken from a record but what the record exists for (the blob
  ids); a deadline test with a unit started one second before it and none at it; a test that
  stops at each unit boundary and compares the resumed output with one run's.
- **Paths:** `tools/corpus/`, `specs/tooling/corpus.md`, and the module of #583's run when it
  exists.

## P36. Interfaces later milestones extend have their final shape; what isn't implemented draws a reported placeholder; hosts speak one versioned byte protocol
- **Invariant:** every display item a render can't draw with an implementation (an item kind, a
  colour family, a font program, a filter, a text rendering mode, a backend `Unsupported`) is
  drawn as a placeholder over its device-space bounds, clipped by the current clip, and counted
  in the render's report by its `UnsupportedKind`; no item is dropped or approximated without a
  report (a substitution, such as a non-embedded standard 14 font drawn in the bundled fallback
  font at its `/Widths`, and a bracket M1 doesn't implement count their own kinds); a limit on
  one item's input makes that item a placeholder, and a limit on the page or the job (the raster
  work budget included) fails the render. These interfaces have their final shape, and an
  implementation added later adds a variant, a case, a defaulted method or a message kind
  without changing an existing signature, variant's fields or frame layout (the exhaustive
  matches over an enum gain an arm in the same PR): `jpdf_content::DisplayItem`,
  `jpdf_color::ColorSpace` and `Paint`, `jpdf-font`'s font model and its widths function, the
  `StreamDecoder` kind enum (P34), the backend traits, and the protocol v0 message kinds (a kind
  needed in another shape is superseded by a new kind). `UnsupportedKind` is the report's
  vocabulary: a kind is retired when implemented, and its wire code is never reused. Every frame a host sends is decoded by the
  engine as hostile input under a bound; a frame that fails validation gets a typed `Error` and
  leaves every state unchanged. The Rust, TypeScript and Swift codecs decode and encode every
  golden vector identically, and every message kind has one.
- **Decided in:** ADR 0051.
- **Enforced by:** nothing yet. ADR 0051 tasks 3, 6 and 14 add the types (every item kind, the
  per-item `Drawn` or `Placeholder` return folded into the report, exhaustive matches), tasks 8
  and 11 the exact `Unsupported` lists of the backend conformance runs, task 19 the Rust vector
  test and tasks 35 and 36 the TypeScript and Swift ones (each with an "every kind has a vector"
  test), task 11 `Rasterizer::supports` and its conformance case, task 14 the raster work
  budget, tasks 9, 13, 17 and 21 the fuzz targets, tasks 32 and 33 J-FA-01; reviewer vigilance
  for what they don't see.
- **Reviewers check:** a new path that can't draw something returns `Placeholder` with an
  `UnsupportedKind`, never an empty draw, an unreported approximation or an error for the whole
  page (a page or job limit aside); a placeholder's bounds are the item's own; the renderer asks
  `Rasterizer::supports` before it builds the list; a `match` over `DisplayItem`, `ColorSpace` or
  the message kinds has no `_` arm; a change adds a variant or kind and changes no existing
  one's fields or layout; a backend's `Unsupported` list only shrinks; a protocol change edits
  `specs/core/protocol-v0.md`, the three codecs and the vectors in one PR; a host's geometry is
  the layout of its own page images, pointer pixels divided by its scale and the live drag
  outline, and a host parses no PDF bytes (CONSTITUTION 6); no new cache bypasses `read(key)` (P31); `jpdf-cli render` stays exit 3 until
  a PR shows the smoke corpus rendering under its time limit with no crash.
- **Paths:** `crates/jpdf-content/`, `crates/jpdf-color/`, `crates/jpdf-font/`,
  `crates/jpdf-render/`, `crates/jpdf-annot/`, `crates/jpdf-cos/`, `crates/jpdf-backends/`,
  `crates/jpdf-engine/`, `crates/jpdf-traits/`, `crates/jpdf-syntax/`, `tools/jpdf-cli/`,
  `bindings/`, `apps/web/`, `apps/macos/`, `specs/core/`.
