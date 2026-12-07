# 43. A document runs jobs whose results don't depend on its history, on one replica per worker, and keeps edits in an overlay over an unchanged base

Status: proposed (design issue #1055; queued by the owner: option 1 of #1050 and option 1 of
#1052, routed in #1055). Constrains the product: `jpdf-syntax`'s budgets and caches,
`jpdf-filters`' decode budget, `jpdf-engine`'s entry points, the display list
(`jpdf-content`), edits and saving (`jpdf-edit`, `jpdf-write`), and the worker pools of the
bindings and apps. A design ADR merges 24 hours after the latest of: its PR marked ready, its
last `ai-review` success, the owner's last `/release`, unless the owner comments `/hold`
(ADR 0011 §7; ops/tick/design-technical.md step 5). The owner's `/approve` ends the window
early.

## The problem class
The reader was shaped by its only callers so far, `jpdf-cli` and the judge: open, read once,
exit. `jpdf_engine::Document::open` (crates/jpdf-engine/src/lib.rs) builds an `XrefDocument`,
walks the page tree and drops it; the `Document` it returns keeps only the page count, the
`Recovery` and the limits. The apps keep a document open for hours, render it on several
workers and edit it. #1050 names four gaps, one missing decision about what a document is over
its lifetime:

1. **Budgets are per document lifetime, not per job.** `LexBudget`
   (crates/jpdf-syntax/src/lexer.rs:72) counts bytes lexed against `Limits::lex_budget` (4 ×
   the file size + 1 MiB) and objects against `max_objects_per_document` (20,000,000), for the
   document's whole life. An object that doesn't fit the resolve cache "is re-parsed (and
   charged to the lexing budget) on every resolve" (`XrefDocument::cache`,
   crates/jpdf-syntax/src/xref.rs), and the cache admits objects until
   `max_retained_bytes_per_document` (128 MiB) is reached and never evicts
   (specs/core/resolve-cache.md: "there is **no eviction**"). `DecodeBudget`
   (crates/jpdf-filters/src/lib.rs) is "one per document, kept across decode calls" against
   `max_decoded_bytes_per_document` (4 GiB). Scrolling a large file back and forth ends in
   `LimitExceeded` on a valid file. PLAN §2.2 asks for "a time/operation budget per job, with
   cooperative cancellation".
2. **The document is `!Sync`.** `XrefDocument`'s caches are `RefCell` and `Cell` (`spans`,
   `cache`, `retained`, `objstms`, `loading_objstm`; `LexBudget`'s counters), so PLAN §5's
   "parallel page/tile rendering with cancellation" can't share one document between threads.
   On the web it can't anyway: WASM threads need `SharedArrayBuffer`, which needs COOP/COEP
   headers that the GitHub Pages demo can't send (apps/web/csp.ts). The owner chose
   single-threaded WASM everywhere on the web, parallelism by several Workers, each with its
   own copy of the parsed state, fed the same bytes (#1052 option 1).
3. **No place for edits.** The reader is a read-only view of the newest revision. Nothing
   holds changed, new or deleted objects, nothing groups an edit into an undoable step, and no
   rule says what an incremental save writes (J-OS-01, J-ANN-20; PLAN §8 M5's "minimal
   incremental save"; #1051's first apps save incrementally in M1).
4. **The display list (M2, or #1051's first apps in M1) has no provenance rule.** M8's text
   edit and redaction (J-ED-01, J-SC-07) need each display item to name the content stream,
   operator and graphics state it came from. Built without that, it is rebuilt in M8.

ADR 0042 (#1048, PR #1049, proposed) decides the byte input under all this: a chunked
`FileBytes`, `NeedData`, and operations bracketed by `begin` and `end`. This ADR decides what
runs on top of it, and the two agree (points 1, 2 and 4).

The class: **nothing decides which state belongs to the file, which to one piece of work, and
which to the user's edits, so each later caller (the renderer's jobs, the worker pool, the
annotation tool, the editor) would pick its own.**

## Why point fixes don't converge
No PR has tried these yet, so there is no ledger. Here is how point fixes would go:
- **Per-job budgets interact with caches.** Resetting `LexBudget` at each job looks like a
  one-line fix. But a cache hit costs a job nothing today, so a job that fits its budget after
  another job warmed the cache can fail on a fresh document. With several workers (gap 2), the
  same page then renders on one worker and fails on another. With today's cache, which admits
  until full and never evicts, a document whose cache filled early re-parses (and charges) what
  a fresh one caches. The fix to gap 1 has to decide what a cached value costs.
- **Replicas interact with edits.** Several workers each hold a copy of the document (gap 2).
  An edit made on one has to reach the others in the same order, or two tiles of one page show
  different versions.
- **Edits added per feature diverge.** Annotations (M5), forms (M7), page operations (M6) and
  content edits (M8) would each keep their own dirty flag and undo stack, and an incremental
  save would have to ask each one what changed.
- **Provenance added late is a rewrite.** The display list is built once (in #1051's first
  apps, then M2). Adding a source reference to every item in M8 changes every item kind and
  every producer.

The missing decision is **what a job may depend on, what workers share, where edits live, and
what an output item names about its input**.

## Decision

### A. Jobs (gap 1)
1. **A job is one engine call the host makes.** Opening a document, a page's content read, a
   render, a `resolve` the host asks for, an edit command, a save: each is one job, named by
   its `JobId` in the command protocol (M4; before it, the engine call itself). It is
   ADR 0042's operation (its point 3): the engine brackets it with `begin(job)` and `end()`,
   and reruns after `NeedData` are the same job. If ADR 0042 is not accepted, task 1 adds
   `begin` and `end` for jobs alone.
2. **Each limit is either per document or per job.**
   - **Per document** (state the document holds; never reset): `max_file_size`,
     `max_xref_entries`, `max_xref_sections`, `max_pages`,
     `max_retained_bytes_per_document`, ADR 0042's `max_resident_file_bytes`, and the new
     `max_overlay_bytes` (point 10).
   - **Per job** (work; each job starts at zero): the lexing budget (`lex_budget` of the file
     size, as today), the object count (`max_objects_per_document`, renamed
     `max_objects_per_job`, default unchanged) and the decoded bytes
     (`max_decoded_bytes_per_document`, renamed `max_decoded_bytes_per_job`, default
     unchanged).
   - The per-call limits (per parse, per stream, per decode call, per image, per raster call)
     stay as they are.

   Every `Limits` field has exactly one kind, and P1 clamps every field as today. The per-job
   counters live in a job value that `begin` creates and `end` drops. P11's "one lexing
   budget, carried over" into the rebuild holds within `open`'s job, where the rebuild runs.
   A host with no user to cancel its work (`jpdf-cli`, the judge's commands, the limits
   harness, the fuzz targets) runs each command as one job, so one command's total work keeps
   today's bound (Requirements on future callers point 8).
3. **A job's result doesn't depend on the document's history.** A job's final result (any
   result but `NeedData` and `Cancelled`) depends only on the file's bytes, the limits, the
   overlay's state (its net entries, point 11) and the job's own call. It does not depend on
   which jobs ran before, on what the caches hold, or on which replica ran it. The one
   exception is `LimitExceeded("memory")`: P8's cap is shared by the whole process
   (point 8). Four rules give this:
   - **A cache hit acts as the miss would, except for the parsing.** Every cached value (an
     object, an object-stream table, the rebuild scan's committed state, and every later
     cache: decoded streams, fonts, glyphs, images) keeps its production record. The record
     holds the charge to each per-job counter (bytes lexed, objects, decoded bytes) of its
     own work, the tolerance kinds noted, the byte spans recorded, and, in the order they
     were read, the values its production read through the cache (its dependencies: the
     object-stream table of a compressed object, the object of an indirect `/Length`), with
     every overlay entry and every file chunk it read (point 9; ADR 0042). Every
     read of a value, inside another value's production or not, goes through one path: a
     miss parses, charges, caches and records; a hit on a value not yet stamped in the run
     first reads each dependency through that same path (a cached one is touched and replayed
     if not stamped, an evicted one is read again), then replays the value's own record: it
     charges each count (and can fail the job with the same `LimitExceeded` the parse would
     give), notes the kinds, checks the spans (the fourth rule), checks its recorded chunks
     beside the operation's pins against `max_resident_file_bytes` as its miss would (ADR 0042
     point 6; `LimitExceeded("resident file bytes")` if they don't fit, though it reads and
     pins none of them) and moves the value to the most recent place. So the job's charges,
     kinds, spans and cache recency after a hit are those after the miss. The value is then
     stamped with the run, and a later use in the run replays nothing. A value that isn't
     cached (it didn't fit, next rule) is parsed again on each use and charged each time,
     because that is real work.
   - **The stamp belongs to one run, and the engine names it.** Every `begin`, a rerun's
     included, starts a new run number the engine assigns (never the host's `JobId`), so
     stamps from earlier runs and other jobs count as no stamp. A host can't reuse an id to
     skip a replay. A value cached or replayed in any run of the job also carries the job's
     number (engine-assigned too, kept across its reruns) until the job ends (a final result,
     `Cancelled`, or ADR 0042 point 3's `begin` of another operation).
   - **A job never evicts its own values; it evicts older jobs' values, least recently used
     first.** Objects and object-stream tables share one recency order and one retained-cost
     total. The non-evictable charges are `XrefDocument::retain`'s (the encrypted open's
     dictionary, `/ID` and exempt set), the rebuild scan's state and record for the
     document's life (it is a rebuilt file's cross-reference, so no later job scans again,
     ADR 0042 point 7), and, while a job runs, every value carrying its number. A new value
     evicts values of ended jobs, least recently used first, until it fits beside those; if
     it can't fit, it isn't cached. So whether a value the job reads is cached depends only on
     the job's own reads (a hit touches the values the miss would have, and makes the value
     the job's), never on what earlier jobs left. This replaces specs/core/resolve-cache.md's
     admit-until-full rule across jobs and keeps it within one.
   - **Overlap is checked within a job.** A parsed or replayed span is checked against the
     spans of the cross-reference sections and trailers `open` read (fixed when `open` ends,
     the same on every replica) and the spans the job itself has parsed or replayed. Objects
     that only different jobs read are not checked against each other. The overlap check
     bounds re-parsing (xref.rs: "about one pass over the file"), and each job's own lexing
     budget now bounds each job.

   `Recovery` stays fixed when `open` returns (`Document::recovery`). A later job reports the
   tolerance kinds its own parses and replays noted, with its result.
4. **A rerun is the job started again, and this amends ADR 0042.** When a run ends in
   `NeedData`, the job's counters go back to zero and its stamps
   lapse (the next `begin` names a new run). The rerun replays what is still cached and
   parses the rest, so by point 3 it charges exactly what the run with every byte held
   charges, however many runs it took and whatever was evicted between them. This replaces
   ADR 0042 point 4's snapshot and kept tally, and keeps that point's rule that a result
   never depends on how the bytes arrived. ADR 0042's points 3 and 6 hold as written within
   an operation, because the job's values are never evicted before it ends (point 3): a
   value an earlier run cached is still cached, so a rerun replays it without reading its
   chunks, and point 6's unpinning of a chunk whose readers are all cached values stays
   sound. A value that didn't fit the retained cache keeps its chunks pinned as an uncached
   reader, in every run alike, since which values fit depends only on the job's own reads;
   a page walk over more page objects than the retained cap holds, whose chunks pass the
   resident cap, is `LimitExceeded("resident file bytes")` in every run, as ADR 0042 point 6
   says. Point 7's committed scan state is a non-evictable cached value whose record a rerun
   replays. A read a rerun skips because its value is cached is a read the run with every
   byte held makes, so ADR 0042 point 5's bound (at most one rerun per read) holds.
5. **Time is bounded by cancellation, not by a clock.** No engine code reads the time to
   decide a result: a time limit would make results depend on the machine. A job checks a
   cancel signal at every budget checkpoint (`LexBudget::check` and its counterparts in
   `jpdf-filters` and later crates), which P8 already makes every input loop's checkpoint. On
   native platforms the signal is a `std::sync::atomic::AtomicBool` the host sets. A cancelled
   job returns `Cancelled`. Like `NeedData`, it is not a final result: the job's counters are
   dropped, values it finished stay cached with their records, and a later job replays them.
   On the web, a running job can't see a cancel (sharing memory needs COOP/COEP, which
   #1052 option 1 rules out). The host drops queued jobs, and ends a running job past its
   deadline by terminating that Worker and opening a new replica (point 7).

### B. Replicas (gap 2)
6. **A document is `Send` and never needs `Sync`.** Its caches stay `RefCell` and `Cell`. A
   document can move to the thread that runs it, and no engine type is shared between
   threads except the cancel signal.
7. **Parallelism is by replicas.** A replica is a document opened with `open` from the same
   bytes and limits as the first, owned by one worker: a Web Worker on the web, a thread of
   the XPC helper on macOS, a thread of `jpdf-cli`. Replicas share no engine state. By
   point 3, every replica gives every job the same result, so the host may send a page's jobs
   to any replica, and the result of `open` (page count, `Recovery`) is the same on each.
   - This is the setup PLAN §5's "2× PDFium on WASM" is measured on (#1052 option 1).
   - Native builds use the same model, though they could share memory. That keeps one code
     path, tested once for both platforms. It also keeps locks off the resolve path, and lets
     the native and WASM targets be measured on the same design. Sharing parsed state between
     native threads needs a later ADR backed by a bench.
   - A cheaper replica (a copy of `open`'s result instead of a second `open`) is allowed
     later, if the harness of Enforcement 3 shows it equal. It is not decided here.
8. **Replicas multiply the per-document memory.** On the web each Worker is its own WASM
   instance, with its own memory and its own cap. In the XPC helper and `jpdf-cli`, all
   replicas share the process's cap (P8). The pool picks its size so that N replicas'
   per-document caps (`max_retained_bytes_per_document`, `max_resident_file_bytes`,
   `max_overlay_bytes`) plus their jobs' working memory fit under the soft cap
   (Requirements on future callers point 5). `LimitExceeded("memory")` is the one result that
   may differ between replicas: the host retries such a job on a replica with no other job
   running.

### C. Edits (gap 3)
9. **The base never changes; edits live in an overlay.** A document is a base, the revision
   `open` read (ADR 0042's reader of the newest revision, unchanged after `open`), plus an
   overlay: a map from object number to `Changed(value)`, `Deleted` or `New(value)`.
   `resolve` reads the overlay first, then the base, and so does every read inside a base
   value's production (a dependency of point 3: an indirect `/Length`, an object stream), so
   a base value reads what the saved file would give it. Every commit, undo, redo and
   applied delta (point 14) evicts each cached value whose record names, directly or through
   its dependencies, an entry it sets or removes (a record names every overlay entry its
   production read, and every base entry it read through the cache); the next read parses
   it again against the new state.
   So a replica that cached a value before a change and one opened after it give the same
   value. New objects take numbers from the
   larger of the trailer's `/Size` (ISO 32000-2 §7.5.5) and the highest entry plus one
   (§7.5.6). Overlay reads charge no lexing.
10. **The overlay is memory the document can't evict.** Its values and the undo records of
   point 11 are charged through `jpdf-mem` against the new per-document
   `Limits::max_overlay_bytes` (default 128 MiB, the same as
   `max_retained_bytes_per_document`). They can't be read back from the file. When a commit would
   pass the cap, the oldest undo records are dropped first: the user loses the oldest undo
   steps, never an edit. A transaction that doesn't fit with no undo records left is refused
   with `LimitExceeded("overlay bytes")`, and the overlay is unchanged. Only the primary
   (point 14) keeps undo records; a replica holds the net overlay alone, never more than the
   primary's, so a delta the primary took fits on a replica under the same cap.
11. **Every edit is one transaction; undo and redo move whole transactions.** An edit command
    (an annotation tool in M5, a form fill in M7, a page operation in M6, a content edit in M8)
    builds one transaction: the overlay entries it sets, each with the entry's previous state.
    `commit(&mut self, transaction)` applies it whole or, on any error, not at all (PLAN §2.1:
    a failed command leaves the state unchanged). Undo restores the newest transaction's
    previous states and moves it to the redo list, and a new commit clears that list. The
    **overlay version** is a counter that every commit, undo and redo increments. The **save
    point** is the version at the last save (or at `open`). The document is unedited exactly
    when its overlay's net state equals the state at the save point, so undoing back to the
    save point makes it unedited again.
12. **An incremental save writes only the overlay's change since the last save.** Its output
    is the bytes as last saved, unchanged, followed by one update section
    (ISO 32000-2 §7.5.6). The section holds exactly the entries whose net state differs from
    the last save: changed and new values as objects, deleted ones as free entries with the
    generation incremented (§7.5.4), computed with checked arithmetic: an object whose
    generation is already 65,535 gets a free entry that keeps 65,535, and its number is
    never reused (§7.5.4). It ends with a cross-reference section of the kind of the newest
    one the base read (a table, or a stream, §7.5.8) and a trailer that holds `/Size` (raised
    to cover new numbers, §7.5.5), `/Prev` (the previous `startxref`), `/Root`, and, when the
    newest trailer has them, `/Info`, `/Encrypt` and `/ID` (the first string kept, the second
    replaced, §14.4). A cross-reference stream writes its own stream entries (§7.5.8.2).
    Nothing else of the newest trailer is copied, `/XRefStm` included.
    - The engine never touches the file system (PLAN §2.1). Under ADR 0042 it doesn't hold
      every byte, so it returns the tail and the host appends it.
    - An unedited document's save returns an empty tail.
    - After a save, the base stays as it was. The engine records the new save point and the
      tail's `startxref`, and the next save appends another section after it.
    - In an encrypted document, the tail's strings and streams are encrypted with the
      document's handler and key (§7.6), and the trailer keeps `/Encrypt`.
    - Opening the saved bytes gives, for every object number of the base or the overlay, the
      value the document's `resolve` gives.
    - Write strictly (CONSTITUTION 17): a base `open` read through the rebuild (`Recovery`
      with a rebuild cause, ADR 0021), or with any tolerance kind noted while reading the
      cross-reference chain and trailers (before the page tree walk), can't take an
      incremental save. Its own cross-reference is what other readers read differently, and
      the appended `/Prev` would hand them that chain. That save returns
      `Unsupported("incremental save of a repaired cross-reference")`, and the full rewrite
      (M6) saves it. A tolerance inside an object the chain located doesn't refuse it: the
      update doesn't change how other readers find that object.
13. **Some edits need a full rewrite.** A transaction may be marked rewrite-only: a
    redaction (M8), a change of encryption or permissions (M6). An incremental save of an
    overlay whose net state holds one is refused with a typed error, since the old bytes would
    keep what was removed. The full rewrite (M6) writes the merged view.
14. **Edits reach every replica in one order.** Edit commands run on one replica, the
    primary. Every commit, undo and redo there produces an overlay delta: the entries it sets
    and the version it leads to, as bytes in the command protocol's format. The host forwards
    each delta to the other replicas. Each validates it like any host input (CONSTITUTION 5)
    and applies it only if it follows the replica's own version. A replica follows one
    primary, so within that primary's history a version names one overlay state (two
    histories from one `open` can share a version number with different states, and no
    replica mixes them). A job names the overlay version it is for, and a replica at another
    version refuses it with `StaleVersion`, so a host never shows a page drawn from two
    versions. A replica that fails to apply a delta is dropped and replaced: a new `open`,
    then one delta from version 0, which the primary exports.

### D. Provenance (gap 4)
15. **Every display item names its source.** Every item of the display list carries a
    provenance:
    - the content stream it came from, as a chain from the page down: the page's
      `/Contents` index, then for each nested stream (a Form XObject, a pattern, a Type 3
      glyph, an annotation appearance) the operator that invoked it and the stream's object;
    - the operator's index in its stream and the byte span of the operator and its operands
      in the decoded stream;
    - the graphics state in effect, as an index into the list's table of states;
    - for a glyph, its index in the show operator's string operand.

    An item drawn from an overlay object (an annotation the user added) names that object like
    any other. The item's constructor takes the provenance, which has no default value, so no
    producer can leave it out.

## The invariant
1. A job's final result is a function of the file's bytes, the limits, the overlay's state
   and the job's call. It is the same after any history of other jobs (cancelled ones
   included) and on any replica, except a `LimitExceeded("memory")`.
2. No per-job count outlives its job, and no per-document cap is ever reset.
3. The base doesn't change after `open`. Every edit is in the overlay. An incremental save's
   output is the bytes as last saved followed by one update section holding exactly the
   overlay's net change since that save, and reopening it gives the document's values.
4. Every display item's provenance names the operator in the stream that drew it.

## Enforcement
1. **Types.**
   - The per-job counters live in the job value that `begin` creates and `end` drops, so no
     count can survive its job. The document's fields hold per-document state only.
   - A compile-time assertion (`fn assert_send<T: Send>() {}` called with `XrefDocument` and
     `jpdf_engine::Document`) keeps both `Send`. No engine API requires `Sync`.
   - The base's fields are set only by `open` and have no setter. The overlay changes only
     through `commit`, undo and redo, all `&mut self`.
   - The display item constructor requires a provenance, and provenance has no `Default`.
   - Each `Limits` field's kind is listed by an exhaustive destructuring, as
     `Limits::clamped_to` does (crates/jpdf-traits/src/limits.rs), so a new field fails to
     compile until it has a kind.

   What types can't express: a cache hit that skips the replay, and a cache that admits
   without evicting in recency order. Enforcement 3 measures those.
2. **A lint or gate:** none. A lint can't tell a replayed hit from a skipped one, and types
   already rule out the resets a lint could catch.
3. **Measurements.**
   - **The history harness.** It takes every `jpdf-syntax` and `jpdf-engine` test fixture and
     the `smoke` corpus. Each job (open, resolving every object, each page's content read,
     each stream decode) runs twice: on a fresh replica, and on a replica that first ran a
     seeded random sequence of other jobs. Some of those earlier jobs are cancelled at a
     random checkpoint, and the replica runs with a retained cap small enough to force
     eviction. The harness compares the whole results, `LimitExceeded` and its kind included,
     and the tolerance kinds each job reports. Each file is run a second time with each
     per-job limit set exactly to the charge the fresh run measured, so a charge that depends
     on history flips the result. One pair of replicas runs on two threads
     (`std::thread::scope`). Once ADR 0042's starved-source harness exists, the two are one
     harness with two axes.
   - **The reopen harness (M5).** It applies seeded random transactions (with undo and redo)
     to the fixtures, saving incrementally after random steps. It checks that:
     - the bytes as last saved are a prefix of the output;
     - reopening gives the document's value for every object number;
     - `qpdf --check` passes (an external reference program);
     - an unedited document's save is empty.
   - **The provenance check (M2).** For every item of every fixture page, it re-lexes the byte
     span the item names in the decoded stream, and checks that the operator there is one
     that draws that item's kind.
4. **Reviewer vigilance:** P28 (docs/PRINCIPLES.md), for what the harnesses don't reach: a
   new cache without production records, a loop without a cancel check, an edit path that
   writes outside a transaction.

## Verification
- The history harness has a self-test that breaks two things on purpose. A resolve whose hit
  charges nothing (today's) must fail the harness on at least one fixture: one whose job fits
  the budget set to its fresh charge only with a warm cache. A cache that admits until full
  (today's) must fail it at the small retained cap. Its fixtures include a compressed object
  cached by an earlier job whose object-stream table is evicted, and a stream with an
  indirect `/Length` whose object a later read in the same job resolves directly, each with
  a span another object of the job overlaps (point 3's dependencies).
- Reruns (point 4): a job that replays a value cached by an earlier job and then ends in
  `NeedData`, and one that reads a value too large to cache and then ends in `NeedData` (the
  rerun parses it again), each starved at each per-job limit set to the charge of the run with
  every byte held, give that run's result. A host that sends a job's `JobId` again after it
  ended gets every replay charged again (the stamps name engine run numbers).
- The one-job host (point 2): a `jpdf-cli` command over a two-page fixture whose pages each
  have their own Flate stream of decoded size d, with `max_decoded_bytes_per_job` set to d,
  is `LimitExceeded` on the second page's decode, as it is today per document.
- A job's own values (points 3 and 4), as cases of ADR 0042's starved-source harness: a
  starved `open` of a page tree whose page objects pass the retained cap is
  `LimitExceeded("resident file bytes")` when the uncached pages' chunks pass the resident
  cap, in the starved run and the run with every byte held alike; a 20-page tree with one
  page object per chunk, a retained cap of 10 page objects and a resident cap of 12 chunks
  gives the same result in both, within ADR 0042 point 5's rerun bound; and a job run after
  others that filled the retained cache caches the same values as on a fresh replica.
- Overlay dependencies (point 9): a base stream with `/Length 7 0 R`, cached, then a commit
  that changes object 7, a job that reads the stream again, then an undo; after the commit
  and after the undo, the replica that cached it, a new replica given the delta to that
  version, and the reopened incremental save give the same stream data.
- Resident cap on a hit (point 3): a page job whose uncached content stream pins 30 MiB and
  whose font dictionary is 40 MiB of file bytes is `LimitExceeded("resident file bytes")` at
  the 64 MiB default on a fresh replica and on one where an earlier job cached the
  dictionary (a case of the history harness).
- Exact-boundary tests:
  - each per-job limit at its value passes and one below fails, in a job run after another
    job that used most of it (which proves the reset);
  - `max_overlay_bytes`: a commit that fills the cap exactly is taken, one byte more drops the
    oldest undo record, and with no undo record left it is `LimitExceeded("overlay bytes")`
    with the overlay unchanged;
  - `max_retained_bytes_per_document`: a new value whose cost equals the cap minus the
    non-evictable charges (point 3's list, the running job's values included) is cached,
    evicting ended jobs' values least recently used first; one byte more is not cached and
    evicts nothing; ended jobs' values and a new value that together fill the cap exactly
    evict nothing, and one byte more evicts the least recently used ended job's value;
  - P1 clamps the renamed and new fields (the `all_fields` tests in
    crates/jpdf-traits/src/limits.rs).
- Cancel: a fake signal that fires at checkpoint k, for every k of a fixture's job, gives
  `Cancelled`; running the same job again gives the uncancelled result.
- Replicas: a job naming another overlay version gets `StaleVersion`; a delta that doesn't
  follow the replica's version is refused, and the replica is unchanged.
- Saving:
  - a known-answer fixture whose tail is compared byte for byte;
  - undo back to the save point gives an empty tail;
  - a deleted object becomes a free entry with its generation incremented, and one at
    generation 65,535 a free entry that keeps 65,535;
  - a hybrid base's update copies no `/XRefStm`, and a stream base's update writes its own
    `/W`, `/Index` and `/Length`;
  - an encrypted fixture's tail opens in qpdf with the password;
  - a rebuilt base, a base with a cross-reference tolerance and a rewrite-only transaction
    are each refused with their typed errors.

**What broken implementations still pass:**
- A production record that leaves out one kind (the tolerance kinds, say) passes the history
  harness when no fixture's job notes that kind on a value another job cached first.
- A recency order that is only approximately least-recently-used passes when no fixture fills
  the small cap in the order that exposes it.
- A loop with no cancel check passes every result test: cancellation just comes late there.
  Only reviewers (P28) and the M4 latency journeys see it.
- A provenance that names the right operator kind but the wrong graphics state passes the
  re-lex check. Only M8's edit and redaction tests, which act on that state, would see it.
- An incremental save that rewrites an unchanged object passes the reopen harness and
  `qpdf --check`. Only the known-answer fixtures catch it.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #1050 | closed by this ADR's PR | Its four gaps are points 1 to 15 |
| #1052 | closed by this ADR's PR | Points 6 and 7 record option 1; task 6 changes PLAN §5 and §9 to match |
| #1055 | the design issue, closed by this ADR's PR | — |
| #1048 (PR #1049) | kept | ADR 0042's operation is this ADR's job (point 1); point 4 replaces its point 4's kept tally and reads its points 3, 6 and 7 with eviction |
| #1051 | kept | The first apps build on this ADR's interfaces in thin form; its split depends on the tasks below |
| #73 | kept, with point 5 | A render call gets the cancel signal of task 3 |
| #84 | kept | "Undo everywhere" is a journey gap (M4); point 11 is the engine side |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | M1, `jpdf-syntax`: the job value (`begin` and `end`, or ADR 0042's if its task 3 merged first) holding the bytes-lexed and object counters moved out of `LexBudget`; `max_objects_per_document` renamed `max_objects_per_job`; each `Limits` field's kind (Enforcement 1); `jpdf-engine` brackets `open` as a job and `jpdf-cli` runs each command as one job (point 2); the `Send` assertion; the boundary tests of the per-job counters and the one-job test of Verification; specs/core/limits-ceiling.md's and specs/core/recovery.md's text (kinds noted after `open` go with the job's result, point 3). Estimate: about 450 lines of code, so 900 with tests. | #1055 |
| 2 | M1, `jpdf-syntax`: production records (with their dependencies) on cached objects and object-stream tables, every read through the one cache path (an indirect `/Length` included), the run number and stamp, the replay, eviction in recency order across both caches, the overlap check within a job against `open`'s spans (point 3) and the rerun rule (point 4); specs/core/resolve-cache.md rewritten for it. Estimate: about 600 lines of code, 1,200 with tests. | task 1 |
| 3 | M1, `jpdf-syntax`, `jpdf-filters` and `jpdf-engine`: `DecodeBudget` per job (`max_decoded_bytes_per_job`), the cancel signal at every budget checkpoint, `Cancelled` in `SyntaxError`, `FilterError` and `EngineError`, and the fake signal's tests (point 5). Estimate: about 400 lines of code, 800 with tests. | task 1 |
| 4 | M1: the history harness (Enforcement 3), its self-test (Verification) and the two-thread replica pair, as integration tests of `jpdf-engine` that the project test run picks up. Estimate: about 500 lines of code, 1,000 with tests. | tasks 2, 3 |
| 5 | M2: the provenance check (Enforcement 3) over the display list's fixtures, and its mutation run. Estimate: about 400 lines. | the display list's first issue (#1051's split or M2) |
| 6 | M1, PLAN.md: §5's WASM target measured on several single-threaded Workers (replicas), §9's WASM risk row's mitigation (no COOP/COEP hosting: replicas, cancel by terminating a Worker), §2.2's per-job budget line. Estimate: about 30 lines. | #1055 |
| 7 | M5, `jpdf-edit`: the overlay, transactions, undo and redo, the version and save point, `max_overlay_bytes` with the undo-record drop (points 9 to 11), and `resolve` through the overlay. Estimate: about 600 lines of code, 1,200 with tests. | task 1 |
| 8 | M5, `jpdf-write`: incremental save of a plain document (point 12 without encryption, point 13's refusals) and the reopen harness with `qpdf --check`. Estimate: about 650 lines of code, 1,300 with tests. | task 7 |
| 9 | M5, `jpdf-write`: the tail of an encrypted document (point 12's encryption bullet), with the qpdf password check. Estimate: about 300 lines of code, 600 with tests. | task 8 |
| 10 | M5: overlay deltas (point 14): export, validation and apply, `StaleVersion` on jobs, and the replacement of a failed replica; the delta's protocol message lands with the command protocol. Estimate: about 550 lines of code, 1,100 with tests. | task 7 |

Tasks 7 to 10 are M5 work, as #1050 option 1 says. #1051 (M1, the owner's option 1 there)
needs an overlay, one transaction kind, undo and an incremental save for one annotation type.
When the Planner splits #1051, the parts of tasks 7 and 8 it needs are the first apps' work.
Their milestone is the Planner's call under that owner pick; this ADR doesn't make it.

Each task issue carries `Designed in: #1055` and `Depends on:` lines
(ops/tick/design-technical.md step 5).

## What reviewers check against
P28, added to docs/PRINCIPLES.md by this ADR. Its text is there and is not repeated here,
so the two can't drift: the invariant above, enforced by Enforcement 1 and 3 (tasks 1 to 5,
7 and 8) and by reviewers for what those don't see.

## Requirements on future callers
1. **Every new cache** (decoded streams, fonts, the glyph cache, images, ICC transforms: PLAN
   §5's shared resource store) keeps a production record per value, replays it on a value's
   first use in a job, and evicts in recency order within the retained cap it charges.
2. **Every engine entry point the host calls is a job** (`begin` and `end`). The command
   protocol (M4) names it by `JobId`, carries `Cancelled`, `StaleVersion`, the overlay version
   of every job that reads pages, and the overlay delta message.
3. **Every input loop's checkpoint** (P8) checks the cancel signal too. No engine code reads a
   clock to decide a result.
4. **The web Worker pool** runs one replica per Worker, supplies each the same bytes, drops
   queued jobs to cancel them, and terminates a Worker whose running job is past its
   deadline, then opens a new replica.
5. **The native pools** (the XPC helper, `jpdf-cli`) size N so that N replicas' per-document
   caps plus their jobs' working memory fit under P8's soft cap, and retry a job refused with
   `LimitExceeded("memory")` on a replica with no other job running.
6. **The display list, from its first commit** (#1051's first apps or M2), carries point 15's
   provenance on every item, nested streams as chains, and counts its provenance bytes in the
   display list's own limits.
7. **Every edit command** (M5 annotations, M6 page operations, M7 forms, M8 content edits) is
   a transaction through `commit`, and none writes the base. M8's redaction is rewrite-only,
   and its spec decides which undo records the full rewrite drops, so a later save can't
   bring back removed content. M9's signing relies on point 12: an incremental save never
   changes a byte the last save wrote, so earlier signatures' `/ByteRange`s stay intact.
8. **A host with no user to cancel** (`jpdf-cli`, the judge's commands, the limits harness,
   the fuzz targets) runs each command as one job, so the per-job budgets bound the whole
   command as the per-document ones do today.

## Consequences
- **Easier:**
  - A document can stay open for hours: no per-job count accumulates.
  - Results are reproducible per job, so a bug report names a file, the limits and one job,
    not a session's history.
  - Parallel rendering is the same on both platforms, and the web runs on any static host,
    GitHub Pages included.
  - Annotations, forms, page operations and edits share one undo and one save.
  - M8 has the provenance it needs.
- **Harder:**
  - Each cache stores a production record and pays a replay on first use in each job.
  - The resolve cache gains eviction, so specs/core/resolve-cache.md's "contents depend only
    on resolve order" no longer holds. Its replacement, results that don't depend on the
    contents, is what Enforcement 3 measures.
  - Per-job budgets give up the engine's bound on a document's total work over its life. A
    hostile file can make every job cost its whole budget (4 × the file size lexed, 4 GiB
    decoded): an app that renders 10,000 pages, each naming one stream that decodes to the
    per-stream maximum, does 10,000 jobs' worth of work. Each job stays bounded, the user
    and the host's cancellation (point 5) bound how many run, and a host with no user runs
    one job per command (point 2).
  - Replicas multiply per-document memory and repeat `open`'s work, the rebuild scan
    included, once per worker.
  - On the web, cancelling a running job costs a Worker and a new `open`.
  - Edits reach replicas through a delta format, which the protocol carries and the engine
    validates.
- **Not covered:**
  - How fast jobs are. The bench (PLAN §5) measures that on the replica setup.
  - Opening from a URL, the native fetch policy and the protocol's other messages: ADR 0042
    and M4.
  - Full rewrite (M6) and its renumbering, beyond "it writes the merged view". Its own spec
    decides those.
