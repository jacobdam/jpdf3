# 46. A job checks only its own trace, so its result doesn't depend on history; workers hold replicas; edits live in an overlay over an unchanged base

Status: proposed (design issue #1068; escalated from #1055 / PR #1059, which proposed ADR 0043
and reached the review cap; ADR 0043 never merged and this ADR takes its place). The owner
queued the design: option 1 of #1050 and option 1 of #1052, routed in #1055 and now carried by
#1068. Constrains the product: `jpdf-syntax`'s budgets and caches, `jpdf-filters`' decode
budget, `jpdf-engine`'s entry points, the display list (`jpdf-content`), edits and saving
(`jpdf-edit`, `jpdf-write`), and the worker pools of the bindings and apps. It builds on ADR
0045 (PR #1067, proposed, design issue #1066) and amends its points 4, 5 and 8 and its invariant
(point 9 below), as ADR 0045's Requirements on future callers point 8 asks. A design ADR merges
24 hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step
5). The owner's `/approve` ends the window early.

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

ADR 0043 (PR #1059) answered all four. Its review rounds converged on gaps 2 to 4 (points 6 to
15 drew only minors after round 1) and never on gap 1's history rule. ADR 0045 (PR #1067)
replaced ADR 0042, the byte input ADR 0043 was written on, with one rule for all state a stopped
run writes (`DocState`, commit points, a cancel that restores). This ADR keeps ADR 0043's answers
to gaps 2 to 4 and gives gap 1 a rule of the same shape as ADR 0045's.

The class: **nothing decides which state belongs to the file, which to one piece of work, and
which to the user's edits, so each later caller (the renderer's jobs, the worker pool, the
annotation tool, the editor) would pick its own**. Inside it, the class the ledger shows: **a
check that reads the cache or the chunk store gives a job's result a dependence on history**.

## Why point fixes don't converge
Resetting `LexBudget` at each job looks like a one-line fix. But a cache hit costs a job nothing
today, so a job that fits its budget after another job warmed the cache can fail on a fresh
document, and with several workers (gap 2) the same page renders on one and fails on another.
ADR 0043 point 3 answered this with "a cache hit acts as the miss would", and its ledger (the
`escalated to design: PR #1059` comment on #1055) found one more way a hit differed from its
miss in every round:
- Round 1 (R1.1): a hit replayed the value's own charges but not its dependencies' (an
  object-stream table, an indirect `/Length`); the fix listed dependencies in the record.
- Round 2 (R2.1, blocker): under ADR 0042's eviction a starved job could loop forever; the fix
  re-pinned the chunks of evicted values.
- Round 3 (R3.1): the re-pins differed between runs; the fix said a job never evicts its own
  values, with run stamps and job numbers.
- Round 4 (R4.1): a hit reads no chunks, so ADR 0042's resident cap check never saw them; the
  fix had a hit check its recorded chunks beside the pins. R4.4 to R4.6 (#1060): the scan
  state's replay cost, a value evicted while its own dependencies replay, absent numbers.
- The final check (R5.1): that check counted a dependency's chunks and the value's own chunks
  separately, while the miss held both at once.

Each fix added one more thing a hit does beside the real run, so each round compared the real
run with the hit's imitation of it and found another difference. The missing decision is
**what a check reads**: if every check a job makes reads one record of the job's work that a
miss and a hit build the same way, there is nothing left for a hit to imitate.

## Decision

### A. Jobs (gap 1)
1. **A job is one engine call the host makes: ADR 0045's operation.** Opening a document, a
   page's content read, a render, a `resolve` the host asks for, an edit command, a save: each
   is one job, named by its `JobId` in the command protocol (M4; before it, the engine call
   itself). The engine brackets it with ADR 0045's `begin`, `end` and `cancel` (its point 3),
   and the runs after `NeedData` are the same job.
2. **Each limit is either per document or per job.**
   - **Per document** (state the document holds; never reset): `max_file_size`,
     `max_xref_entries`, `max_xref_sections`, `max_pages`, `max_retained_bytes_per_document`,
     ADR 0045's `max_resident_file_bytes`, and the new `max_overlay_bytes` (point 12).
   - **Per job** (work; each job starts at zero): the lexing budget (`lex_budget` of the file
     size, as today), the object count (`max_objects_per_document`, renamed
     `max_objects_per_job`, default unchanged) and the decoded bytes
     (`max_decoded_bytes_per_document`, renamed `max_decoded_bytes_per_job`, default
     unchanged).
   - The per-call limits (per parse, per stream, per decode call, per image, per raster call)
     stay as they are.

   Every `Limits` field has exactly one kind, and P1 clamps every field as today. P11's "one
   lexing budget, carried over" into the rebuild holds within `open`'s job, where the rebuild
   runs. A host with no user to cancel its work (`jpdf-cli`, the judge's commands, the limits
   harness, the fuzz targets) runs each command as one job, so one command's total work keeps
   today's bound (Requirements on future callers point 8).
3. **A job's trace is the one record of its work.** A run appends an event to its job's trace
   for each of these, in the order they happen:
   - a charge to a per-job counter (bytes lexed, objects, decoded bytes);
   - a file read: the chunks of one `FileBytes::read` range (ADR 0045 point 2);
   - a tolerance kind noted;
   - a span parsed (an object's byte range);
   - a value read through the value cache (point 4), by its key;
   - an overlay entry read, and a lookup of an object number that neither the overlay nor the
     base holds;
   - a mark, where a production takes a snapshot of the tolerance kinds (`LexBudget::noted`),
     and a take-back, which puts the tally's tolerance kinds back to what they were at that
     mark (`XrefDocument::indirect_length` takes back what an unusable length's read noted,
     whether its own parse or a dependency's record noted it).

   The engine keeps only what the checks need of it, the **tally**: the per-job counters, the
   tolerance kinds noted, the spans, the current segment's chunk set (the union of the file
   reads' chunks since ADR 0045's last commit point), and the job's admitted values with their
   total retained cost (point 5). **Every check a job makes reads the tally, and nothing else
   that a cache or the chunk store holds**: each per-job limit, ADR 0045 point 8's resident cap
   (point 9 below), the retained cap's admission (point 5) and the overlap check (point 6). Each
   check is made at the event that feeds it (a charge is checked as it is made), so the order of
   the events decides which check fails first. A per-call limit (per parse, per stream) reads
   only its own call's count, as today. A mark and its take-back are kept in the record like any
   event, so a replay takes back what the dependency's own record noted again (R2.1 of PR
   #1069). The tally is a field of ADR 0045's `DocState` that `begin` sets to
   zero.
4. **A miss appends its production; a hit appends its record, which is the same events.**
   Every read of a value, inside another value's production or not, goes through one path,
   `read(key)`, for every cached kind (an object, an object-stream table, and every later
   cache: decoded streams, fonts, glyphs, images). It appends the value-read event, then:
   - **Admitted in this job** (point 5): nothing more. The value is cached and stays cached
     until the job ends.
   - **Otherwise, cached** (by an earlier job, on this replica): it appends the value's record,
     event by event, in order, with each check of point 3 made at its event as the production
     made it, so a record can end the job with the `LimitExceeded` its production would give. A
     value-read event in the record is a read of that dependency through this same path. The
     read holds the value and its record until it ends, so an eviction during it (a dependency
     produced again and admitted) removes only the cache entry (#1060's R4.5).
   - **Otherwise**: it parses the value, appending the events as they happen. The value's
     record is the list of its own production's events, a dependency kept as its value-read
     event only (the dependency's own events are in the dependency's record). Consecutive
     charges to one counter are kept as one charge, and a file read event leaves out the chunks
     the same record named earlier: neither changes a check's outcome or which check fails
     first. A production that ends in an error caches nothing and records nothing.

   **A production branches only on what the bytes decide.** It may catch a dependency's
   `Malformed` or `Unsupported` (`XrefDocument::indirect_length` turns a `/Length` object's
   `Malformed` into `Length::Unusable`), because no check inside a production reads the tally
   except the limits (the overlap check runs on outer reads, point 6), so a dependency's
   `Malformed` comes from the bytes alone. `LimitExceeded`, `NeedData` and `Cancelled` pass
   through every production unchanged and end the read, on a hit as on the miss. So a record's
   branches are those of every production of the value, whatever job made it (R1.1 of PR #1069).
   The read holds a value whose record it is replaying; a held value whose cache entry is
   evicted meanwhile is charged through `jpdf-mem` like any allocation, and task 2 adds it to
   P8's derivation (one held value per level of read nesting).

   So a job's trace is the same whatever the caches hold: by induction on the reads, each
   `read(key)` appends the same events on a hit as on a miss, and point 5 decides admission
   from the tally alone. Apart from ADR 0045's reruns after `NeedData`, a run does no more work
   than its trace charges: a hit charges what it doesn't redo, a dependency produced again
   inside a hit appends its own events, and a job never parses an admitted value twice.
5. **A job's admitted values stay cached until it ends; other values are evicted least
   recently used first.** After a value is read and is not admitted in the job, it is admitted
   when its retained cost (the value's and its record's, fixed by the bytes) fits under
   `max_retained_bytes_per_document` beside the non-evictable charges (fixed when `open` ends)
   and the tally's admitted total. Admitting it adds its cost to the tally and caches it if it
   isn't, evicting values the running job hasn't admitted, least recently used first, until it
   fits. A value
   that doesn't fit isn't admitted (and isn't cached if it was just parsed), so each later read
   of it in the job reads it in full again, appending its events again: that is the work the
   job does on a fresh replica too. The non-evictable charges are `XrefDocument::retain`'s (the
   encrypted open's dictionary, `/ID` and exempt set) and the view `open` built (the chain's
   entries, or ADR 0045's rebuilt view). A view is not a cached value and is never read through
   `read(key)`: a rebuilt file's later jobs are charged nothing for the scan, as a chain file's
   are charged nothing for the sections `open` read (#1060's R4.4). Objects and object-stream
   tables share one recency order and one retained-cost total, and later caches join them. In
   `open`'s job, ADR 0045's decision to rebuild drops every cache, so it also empties the
   admitted set, its total and the tally's spans, starts a new segment chunk set (the decision
   is a commit point), and keeps the counters and the tolerance kinds (its point 6). This replaces
   specs/core/resolve-cache.md's admit-until-full rule across jobs and keeps it within one.
6. **Overlap is checked on outer reads, within a job.** An outer read is a `read(key)` made
   outside every production: a `resolve` the host asks for, a read by the page tree walk, a read
   by a job's own uncached work (the content interpreter). When an outer read's production or
   replay ends, each span event it appended, in order, is checked against the spans of the
   cross-reference sections and trailers `open` read (fixed when `open` ends, the same on every
   replica) and the spans already in the tally, then added to the tally. An overlap makes the
   outer read `Malformed("indirect objects overlap")`, and the tally's spans, tolerance kinds,
   admitted set and admitted total go back to what they were when that outer read began (its
   charges and file reads stay: that work was done). So a later outer read of a value the
   failed read admitted reads it in full and is checked again, as today's resolve is. Objects
   that only different jobs read are not checked against each other. The overlap check bounds re-parsing within a job (xref.rs:
   "about one pass over the file"), and each job's own lexing budget bounds each job. A caller
   that catches an outer read's `Malformed` (the walk's `read_for_report`) branches on the
   tally, which is the same on every replica; only a production must not, and it can't (point
   4).

   `Recovery` stays fixed when `open` returns (`Document::recovery`). A later job reports the
   tolerance kinds of its tally with its result.
7. **Time is bounded by cancellation, not by a clock.** No engine code reads the time to decide
   a result: a time limit would make results depend on the machine. A job checks a cancel signal
   at every budget checkpoint (`LexBudget::check` and its counterparts in `jpdf-filters` and
   later crates), which P8 already makes every input loop's checkpoint. On native platforms the
   signal is a `std::sync::atomic::AtomicBool` the host sets. A job that sees it returns
   `Cancelled`, and the engine then runs ADR 0045's `cancel`: `DocState`, the tally included,
   goes back to the operation's last commit point, and the job ends; the values it cached stay
   cached, as values the next job hasn't admitted (point 9 (c)). A later
   call is a new job. On the web, a running job can't see a cancel (sharing memory needs
   COOP/COEP, which #1052 option 1 rules out). The host drops queued jobs, and ends a running
   job past its deadline by terminating that Worker and opening a new replica (point 10).
8. **ADR 0045's reruns need nothing more.** The tally is in `DocState`, so a run that ends in
   `NeedData` puts it back to the last commit point (ADR 0045 point 4), and the rerun appends
   the same events from there, whatever the caches hold (point 4). A hit's record appends file
   read events without reading the file, so a rerun reads no more chunks than the run with every
   byte held, and ADR 0045 point 9's bound holds.
9. **Amendments of ADR 0045** (its Requirements on future callers point 8):
   - **(a) History.** ADR 0045's invariant compares an operation with the run "after the same
     operations that ended before it". Under this ADR the result is also independent of those
     operations (the invariant below), which is stronger and keeps ADR 0045's.
   - **(b) Budgets.** ADR 0045 point 4 keeps the lexing budget's `used`, `objects` and `noted`
     per document in `DocState`. They become the tally's per-job counters and kinds, set to zero
     at `begin`, still in `DocState`, so ADR 0045's restore covers them. Commit points don't
     reset them.
   - **(c) Cancel, and what a restore leaves.** ADR 0045 point 4 lists every cache in
     `DocState`. Under this ADR the caches and their recency leave `DocState`: a result doesn't
     depend on them (point 4), so a restore after `NeedData` and a cancel (ADR 0045 point 5)
     put back the tally and every other `DocState` field, and leave the caches as they are,
     removing no cached value and putting back no evicted one. So ADR 0045's undo log keeps no
     cached value, and its bound (one entry per distinct key, values counted in `retained`)
     holds with eviction (R1.2 of PR #1069). A cancelled job's cached values stay, as ADR 0043
     point 5 had it; the tally's admitted set is restored, so they are not the next run's. A
     cache never holds a value of another view: ADR 0045's decision to rebuild drops every
     cache and is a commit point, so no restore goes back before it. ADR 0045's Enforcement 1
     and its lint (Enforcement 2) allow the value cache's module beside `FileBytes`'s: its
     values, records and recency are the interior-mutable state outside `DocState`.
   - **(d) The resident cap.** Wherever ADR 0045 point 8 counts the chunks a segment has read
     (its refusal and the rebuild scan's batch size), it counts the tally's chunk set: a file
     read event, real or replayed, whose chunks with the tally's would exceed
     `max_resident_file_bytes` as `CHUNK`s gives `LimitExceeded("resident file bytes")`. The
     chunks a segment really reads are a subset of the tally's, so the pins stay under the cap.
     A hit is refused where its miss is, its dependencies' chunks included (R4.1, R5.1). The
     pins, the eviction of chunks and `NeedData` stay ADR 0045's, on real reads.

### B. Replicas (gap 2)
10. **A document is `Send` and never needs `Sync`; parallelism is by replicas.** Its caches stay
    `RefCell` and `Cell`. A document can move to the thread that runs it, and no engine type is
    shared between threads except the cancel signal. A replica is a document opened with `open`
    from the same bytes and limits as the first, owned by one worker: a Web Worker on the web, a
    thread of the XPC helper on macOS, a thread of `jpdf-cli`. Replicas share no engine state.
    By point 4, every replica gives every job the same result, so the host may send a page's
    jobs to any replica, and the result of `open` (page count, `Recovery`) is the same on each.
    - This is the setup PLAN §5's "2× PDFium on WASM" is measured on (#1052 option 1).
    - Native builds use the same model, though they could share memory. That keeps one code
      path, tested once for both platforms, keeps locks off the resolve path, and lets the
      native and WASM targets be measured on the same design. Sharing parsed state between
      native threads needs a later ADR backed by a bench.
    - A cheaper replica (a copy of `open`'s result instead of a second `open`) is allowed later,
      if the harness of Enforcement 3 shows it equal. It is not decided here.
11. **Replicas multiply the per-document memory.** On the web each Worker is its own WASM
    instance, with its own memory and its own cap. In the XPC helper and `jpdf-cli`, all
    replicas share the process's cap (P8). The pool picks its size so that N replicas'
    per-document caps (`max_retained_bytes_per_document`, `max_resident_file_bytes`,
    `max_overlay_bytes`) plus their jobs' working memory fit under the soft cap (Requirements on
    future callers point 5). `LimitExceeded("memory")` is the one result that may differ between
    replicas: the host retries such a job on a replica with no other job running.

### C. Edits (gap 3)
12. **The base never changes; edits live in an overlay, which the document can't evict.** A
    document is a base, the revision `open` read (ADR 0045's view, unchanged after `open`), plus
    an overlay: a map from object number to `Changed(value)`, `Deleted` or `New(value)`.
    - `resolve` reads the overlay first, then the base, and so does every read inside a base
      value's production (an indirect `/Length`, an object stream), so a base value reads what
      the saved file would give it. Overlay reads charge no lexing.
    - Every commit, undo, redo and applied delta (point 16) evicts each cached value whose
      record names, directly or through the records of its dependencies, an entry it sets or
      removes: an overlay entry read, a base value read through the cache, or an absent number
      looked up (#1060's R4.6). A value it evicts also leaves the running job's admitted set and
      total. The next read parses it again against the new state, so a replica that cached a
      value before a change and one opened after it give the same value.
    - New objects take numbers from the larger of the trailer's `/Size` (ISO 32000-2 §7.5.5) and
      the highest entry plus one (§7.5.6).
    - The overlay's values and point 13's undo records are charged through `jpdf-mem` against
      the new per-document `Limits::max_overlay_bytes` (default 128 MiB, the same as
      `max_retained_bytes_per_document`). They can't be read back from the file. When a commit
      would pass the cap, the oldest undo records are dropped first: the user loses the oldest
      undo steps, never an edit. A transaction that doesn't fit with no undo records left is
      refused with `LimitExceeded("overlay bytes")`, and the overlay is unchanged. Only the
      primary (point 16) keeps undo records; a replica holds the net overlay alone, never more
      than the primary's, so a delta the primary took fits on a replica under the same cap.
13. **Every edit is one transaction; undo and redo move whole transactions.** An edit command
    (an annotation tool in M5, a form fill in M7, a page operation in M6, a content edit in M8)
    builds one transaction: the overlay entries it sets, each with the entry's previous state.
    `commit(&mut self, transaction)` applies it whole or, on any error, not at all (PLAN §2.1: a
    failed command leaves the state unchanged). Undo restores the newest transaction's previous
    states and moves it to the redo list, and a new commit clears that list. The **overlay
    version** is a counter that every commit, undo and redo increments. The **save point** is
    the version at the last save (or at `open`). The document is unedited exactly when its
    overlay's net state equals the state at the save point, so undoing back to the save point
    makes it unedited again.
14. **An incremental save writes only the overlay's change since the last save.** Its output is
    the bytes as last saved, unchanged, followed by one update section (ISO 32000-2 §7.5.6). The
    section holds exactly the entries whose net state differs from the last save: changed and
    new values as objects, deleted ones as free entries with the generation incremented
    (§7.5.4), computed with checked arithmetic: an object whose generation is already 65,535
    gets a free entry that keeps 65,535, and its number is never reused (§7.5.4). It ends with a
    cross-reference section of the kind of the newest one the base read (a table, or a stream,
    §7.5.8) and a trailer that holds `/Size` (raised to cover new numbers, §7.5.5), `/Prev` (the
    previous `startxref`), `/Root`, and, when the newest trailer has them, `/Info`, `/Encrypt`
    and `/ID` (the first string kept, the second replaced, §14.4). A cross-reference stream
    writes its own stream entries (§7.5.8.2). Nothing else of the newest trailer is copied,
    `/XRefStm` included.
    - The engine never touches the file system (PLAN §2.1). Under ADR 0045 it doesn't hold every
      byte, so it returns the tail and the host appends it.
    - An unedited document's save returns an empty tail.
    - After a save, the base stays as it was. The engine records the new save point and the
      tail's `startxref`, and the next save appends another section after it.
    - In an encrypted document, the tail's strings and streams are encrypted with the document's
      handler and key (§7.6), and the trailer keeps `/Encrypt`.
    - Opening the saved bytes gives, for every object number of the base or the overlay, the
      value the document's `resolve` gives.
    - Write strictly (CONSTITUTION 17): a base `open` read through the rebuild (`Recovery` with
      a rebuild cause, ADR 0021), or with any tolerance kind noted while reading the
      cross-reference chain and trailers (before the page tree walk), can't take an incremental
      save. Its own cross-reference is what other readers read differently, and the appended
      `/Prev` would hand them that chain. That save returns
      `Unsupported("incremental save of a repaired cross-reference")`, and the full rewrite (M6)
      saves it. A tolerance inside an object the chain located doesn't refuse it: the update
      doesn't change how other readers find that object.
15. **Some edits need a full rewrite.** A transaction may be marked rewrite-only: a redaction
    (M8), a change of encryption or permissions (M6). An incremental save of an overlay whose
    net state holds one is refused with a typed error, since the old bytes would keep what was
    removed. The full rewrite (M6) writes the merged view.
16. **Edits reach every replica in one order.** Edit commands run on one replica, the primary.
    Every commit, undo and redo there produces an overlay delta: the entries it sets and the
    version it leads to, as bytes in the command protocol's format. The host forwards each delta
    to the other replicas. Each validates it like any host input (CONSTITUTION 5) and applies it
    only if it follows the replica's own version. A replica follows one primary, so within that
    primary's history a version names one overlay state (two histories from one `open` can share
    a version number with different states, and no replica mixes them). A job names the overlay
    version it is for, and a replica at another version refuses it with `StaleVersion`, so a
    host never shows a page drawn from two versions. A replica that fails to apply a delta is
    dropped and replaced: a new `open`, then one delta from version 0, which the primary exports.

### D. Provenance (gap 4)
17. **Every display item names its source.** Every item of the display list carries a
    provenance:
    - the content stream it came from, as a chain from the page down: the page's `/Contents`
      index, then for each nested stream (a Form XObject, a pattern, a Type 3 glyph, an
      annotation appearance) the operator that invoked it and the stream's object;
    - the operator's index in its stream and the byte span of the operator and its operands in
      the decoded stream;
    - the graphics state in effect, as an index into the list's table of states;
    - for a glyph, its index in the show operator's string operand.

    An item drawn from an overlay object (an annotation the user added) names that object like
    any other. The item's constructor takes the provenance, which has no default value, so no
    producer can leave it out.

### How a hit could differ from its miss, and the rule for each
| Difference (ledger) | Rule | Harness case (Verification) |
|---|---|---|
| Per-job charges (R1.1) | point 4: the record holds them; the check is at its event | each limit set to the fresh run's charge, warm cache |
| A dependency's work (R1.1) | point 4: a value-read event in a record reads through `read(key)` | a compressed object cached by an earlier job, its table evicted; an indirect `/Length` |
| Tolerance kinds and spans | point 3: events; point 6 checks spans in the tally | a kind and an overlapping span noted in a value another job cached |
| Chunks for the resident cap (R4.1, R5.1) | point 9 (d): the check reads the tally's chunk set | R4.1's 30 MiB + 40 MiB page; R5.1's chunks A and Z |
| Whether a value is cached (R3.1, R2.1) | point 5: admission reads the tally; admitted values aren't evicted | earlier jobs fill a small retained cap |
| A value evicted while its record replays (R4.5) | point 4: the read holds the value and record | a hit whose dependency, produced again, evicts its entry |
| A value too large to admit | point 5: read in full at each use | one such value read twice in a job |
| Overlay entries and absent numbers (R4.6) | point 12: records name them; a change evicts | `/Length 8 0 R` dangling, then a commit of `New(8)` |
| Run stamps and job numbers (R1.3, R3.1) | none needed: the tally is in `DocState`, zero at `begin` | a host sending a `JobId` again |
| A rerun after `NeedData` | point 8: ADR 0045's restore covers the tally | starved runs with a warm cache |
| A cancel | point 7: ADR 0045's restore | a cancelled job, then the same call as a new job |
| The rebuild scan's state (R4.4) | point 5: a view, never a value; no replay | jobs on a rebuilt file and on a chain file |
| A dependency's tolerance kind that its reader takes back (R2.1 of PR #1069) | point 3: a mark and a take-back event in the record | the R2.1 `/Length` object at an offset before its token, valued `/Foo` |
| An outer read that fails the overlap check (R2.2 of PR #1069) | point 6: the tally's spans, kinds and admissions go back to the read's start | resolve 9, then S, then 7, in the R1.1 file |
| A production branching on a caught dependency error (R1.1 of PR #1069) | point 4: only byte-decided errors are caught; point 6: overlap on outer reads | the R1.1 stream, cached by one job and read after an overlapping object by another |

## The invariant
1. A job's final result (any result but `NeedData` and `Cancelled`) is a function of the file's
   bytes, the limits, the overlay's state and the job's call. It is the same after any history
   of other jobs (cancelled ones included), with any bytes held, and on any replica, except a
   `LimitExceeded("memory")`.
2. No check a job makes reads what a cache or the chunk store holds: the job-wide checks read
   its tally and what `open` fixed. No per-job count outlives its job, and no per-document cap
   is ever reset.
3. The base doesn't change after `open`. Every edit is in the overlay. An incremental save's
   output is the bytes as last saved followed by one update section holding exactly the
   overlay's net change since that save, and reopening it gives the document's values.
4. Every display item's provenance names the operator in the stream that drew it.

## Enforcement
1. **Types.**
   - The tally is a private field of `DocState` (ADR 0045 Enforcement 1), with no method that
     reads a cache or the chunk store. The limit checks take `&Tally`, and the value cache's
     only lookup is `read(key)`, which returns a value only after appending its events.
   - A record is built only by the production path (no public constructor), and a cached value
     can't be stored without one: the cache's insert takes the value and its record together.
   - A compile-time assertion (`fn assert_send<T: Send>() {}` called with `XrefDocument` and
     `jpdf_engine::Document`) keeps both `Send`. No engine API requires `Sync`.
   - The base's fields are set only by `open` and have no setter. The overlay changes only
     through `commit`, undo and redo, all `&mut self`.
   - The display item constructor requires a provenance, and provenance has no `Default`.
   - Each `Limits` field's kind is listed by an exhaustive destructuring, as
     `Limits::clamped_to` does (crates/jpdf-traits/src/limits.rs), so a new field fails to
     compile until it has a kind.

   What types can't express: a production that charges without appending an event, a record
   that leaves out an event kind, and an admission that reads the cache. Enforcement 3 measures
   those.
2. **A lint or gate:** none. A lint reads syntax and can't tell an event-appending charge from
   one that skips the tally; the types make the tally the only place a check can read.
3. **Measurements.**
   - **The history harness**, a second axis of ADR 0045's starved-source harness (its
     Enforcement 3). It takes every `jpdf-syntax` and `jpdf-engine` test fixture and the `smoke`
     corpus. Each job (open, resolving every object, each page's content read, each stream
     decode) runs on a fresh replica and on a replica that first ran a seeded random sequence of
     other jobs, some cancelled at a random checkpoint, with a retained cap small enough to
     force eviction; each starved and with every chunk held. It compares the whole results,
     `LimitExceeded` and its kind included, and the tolerance kinds each job reports, and, at
     every check, the tally (a test build of `DocState` derives `PartialEq`). Each file runs a
     second time with each per-job limit set exactly to the charge the fresh run measured, and
     the resident cap to its segments' largest chunk set, so a charge that depends on history
     flips the result. One pair of replicas runs on two threads (`std::thread::scope`). Every
     row of the table above has its case.
   - **The reopen harness (M5).** It applies seeded random transactions (with undo and redo) to
     the fixtures, saving incrementally after random steps. It checks that:
     - the bytes as last saved are a prefix of the output;
     - reopening gives the document's value for every object number;
     - `qpdf --check` passes (an external reference program);
     - an unedited document's save is empty.
   - **The provenance check (M2).** For every item of every fixture page, it re-lexes the byte
     span the item names in the decoded stream, and checks that the operator there is one that
     draws that item's kind.
4. **Reviewer vigilance:** P31 (docs/PRINCIPLES.md), for what the harnesses don't reach: a new
   cache whose reads bypass `read(key)`, a check that reads a cache, a loop without a cancel
   check, an edit path that writes outside a transaction.

## Verification
- The history harness has a self-test that breaks three things on purpose, each of which must
  make it fail on at least one fixture: a hit that appends nothing but the value-read event
  (today's free hit); an admission that reads the cache's free room instead of the tally
  (today's admit-until-full); a record whose file read events are dropped (R4.1's gap); and a
  production that sees the overlap check, so a caught overlap changes its branch (R1.1 of PR
  #1069).
- The table's cases, each on a fresh replica and on a warm one, starved and with every chunk
  held:
  - R4.1: a page job whose uncached content stream reads 30 MiB and whose font dictionary is 40
    MiB of file bytes is `LimitExceeded("resident file bytes")` at the 64 MiB default, also
    where an earlier job cached the dictionary.
  - R5.1: a content stream that reads the cap minus one chunk, then a FontFile stream S in chunk
    A with `/Length 8 0 R` and object 8 in chunk Z: `LimitExceeded("resident file bytes")` also
    where an earlier job cached S and 8.
  - A compressed object cached by an earlier job whose object-stream table was evicted, and a
    stream with an indirect `/Length` whose object a later read in the same job resolves
    directly, each with a span another object of the job overlaps.
  - R4.5: a hit on a compressed value V whose table was evicted, at a retained cap where
    producing the table again evicts V's entry, gives the fresh replica's result and tally.
  - R4.4: a rebuilt file's page job charges what the same page job charges on a chain-read copy
    of the file with the same objects (no scan charge).
  - A value that doesn't fit beside the job's admitted values, read twice in one job, charges
    twice on a fresh replica and on one where an earlier job cached it.
  - R1.1 of PR #1069: a stream S with `/Length 7 0 R`, where 7 holds the right length and S's
    data holds `endstream` earlier, and a string object 9 whose span covers 7's offset. A job
    that reads S alone, and a job that reads 9 and then S, each give the same result on a fresh
    replica and on one where the other job ran first. In the same file, a job that resolves 9,
    then S, then 7 gets `Malformed("indirect objects overlap")` for 7, as a job resolving 9 then
    7 does (R2.2 of PR #1069).
  - R2.1 of PR #1069: a stream S with `/Length 7 0 R`, where 7's offset points at the
    whitespace before `7 0 obj` (`OffsetBeforeToken`) and 7's value is `/Foo`, and the same with
    7 truncated after its header: a job that resolves S reports no tolerance kind on a fresh
    replica and on one where an earlier job resolved S.
- Overlay dependencies (point 12): a base stream with `/Length 7 0 R`, cached, then a commit that
  changes object 7, a job that reads the stream again, then an undo; after the commit and after
  the undo, the replica that cached it, a new replica given the delta to that version, and the
  reopened incremental save give the same stream data. The same with `/Length 8 0 R` where 8 is
  absent and the commit adds `New(8)` (R4.6).
- The one-job host (point 2): a `jpdf-cli` command over a two-page fixture whose pages each have
  their own Flate stream of decoded size d, with `max_decoded_bytes_per_job` set to d, is
  `LimitExceeded` on the second page's decode, as it is today per document.
- Exact-boundary tests:
  - each per-job limit at its value passes and one below fails, in a job run after another job
    that used most of it (which proves the reset), and in a job whose charge comes only from
    records (every value cached by an earlier job);
  - the resident cap: a replayed file read event that brings the tally's chunk set to the cap
    exactly passes, one chunk more is `LimitExceeded("resident file bytes")`;
  - `max_retained_bytes_per_document`: a value whose cost equals the cap minus the
    non-evictable charges and the job's admitted total is admitted, evicting values the job
    hasn't admitted, least recently used first; one byte more is not admitted and evicts
    nothing; values of earlier jobs and a new value that together fill the cap exactly evict
    nothing, and one byte more evicts the least recently used value the job hasn't admitted;
  - `max_overlay_bytes`: a commit that fills the cap exactly is taken, one byte more drops the
    oldest undo record, and with no undo record left it is `LimitExceeded("overlay bytes")` with
    the overlay unchanged;
  - P1 clamps the renamed and new fields (the `all_fields` tests in
    crates/jpdf-traits/src/limits.rs).
- Cancel: a fake signal that fires at checkpoint k, for every k of a fixture's job, gives
  `Cancelled` and leaves `DocState` equal to its copy at the job's `begin` (for `open`, at its
  last commit point), with the values the job cached still cached; running the same call again
  as a new job gives the uncancelled result and tally.
- Replicas: a job naming another overlay version gets `StaleVersion`; a delta that doesn't follow
  the replica's version is refused, and the replica is unchanged.
- Saving:
  - a known-answer fixture whose tail is compared byte for byte;
  - undo back to the save point gives an empty tail;
  - a deleted object becomes a free entry with its generation incremented, and one at generation
    65,535 a free entry that keeps 65,535;
  - a hybrid base's update copies no `/XRefStm`, and a stream base's update writes its own `/W`,
    `/Index` and `/Length`;
  - an encrypted fixture's tail opens in qpdf with the password;
  - a rebuilt base, a base with a cross-reference tolerance and a rewrite-only transaction are
    each refused with their typed errors.

**What broken implementations still pass:**
- A production that charges a counter without appending the event, on a value no fixture caches
  in one job and reads in another: the tally comparison sees the difference only where a warm
  run reads that value.
- A recency order that is only approximately least-recently-used: results don't depend on it
  (point 5), so only the retained-cap boundary tests see it.
- A loop with no cancel check passes every result test: cancellation just comes late there. Only
  reviewers (P31) and the M4 latency journeys see it.
- A provenance that names the right operator kind but the wrong graphics state passes the re-lex
  check. Only M8's edit and redaction tests, which act on that state, would see it.
- An incremental save that rewrites an unchanged object passes the reopen harness and
  `qpdf --check`. Only the known-answer fixtures catch it.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #1050 | closed by this ADR's PR | Its four gaps are points 1 to 17 |
| #1052 | closed by this ADR's PR | Point 10 records option 1; task 7 changes PLAN §5 and §9 to match |
| #1055 | folded into #1068 (closed with a link to it) | Its ADR 0043 PR #1059 reached the review cap; this ADR replaces it |
| #1068 | the design issue, closed by this ADR's PR | — |
| #1060 | superseded (closed with a link to this ADR when it merges) | R4.4 is point 5, R4.5 point 4, R4.6 point 12 |
| #1066 (ADR 0045, PR #1067) | kept, amended by point 9 | Its Requirements on future callers point 8 asks for these amendments |
| #1051 | kept | The first apps build on this ADR's interfaces in thin form; its split depends on the tasks below |
| #73 | kept, with point 7 | A render call gets the cancel signal of task 4 |
| #84 | kept | "Undo everywhere" is a journey gap (M4); point 13 is the engine side |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | M1, `jpdf-syntax`: the tally's per-job counters and kinds in `DocState`, zero at `begin` (point 9 (b)); `max_objects_per_document` renamed `max_objects_per_job`; each `Limits` field's kind (Enforcement 1); `jpdf-engine` brackets `open` as a job and `jpdf-cli` runs each command as one job (point 2); the `Send` assertion; the boundary tests of the per-job counters and the one-job test of Verification; the `LimitExceeded` kinds renamed with their limits ("bytes lexed per job", "decoded bytes per job"); the text of specs/core/limits-ceiling.md, specs/core/recovery.md (kinds noted after `open` go with the job's result, point 6), specs/core/streams.md, specs/core/filters.md, specs/core/memory-budget.md, specs/core/xref.md (per-job budgets) and specs/core/backend-traits.md (caches per replica, point 10). Estimate: about 450 lines of code, so 900 with tests. | #1068, and the issue of ADR 0045's task 3 (`DocState`) |
| 2 | M1, `jpdf-syntax`: `read(key)` as the one path for objects and object-stream tables (an indirect `/Length` included), the events, records and their replay, the admitted set and admission from the tally, eviction in recency order across both caches, the overlap check on outer reads with its restore of the tally (points 3 to 6), marks and take-backs, the held value of a replay charged through `jpdf-mem` and counted in P8's derivation (point 4), and the lint allow list of ADR 0045 Enforcement 2 extended to the value cache's module (point 9 (c)); specs/core/resolve-cache.md rewritten for it. Estimate: about 650 lines of code, 1,300 with tests. | task 1 |
| 3 | M1, `jpdf-syntax`: file read events in the tally and the resident check on them (point 9 (d)), with the R4.1, R5.1 and boundary cases. Estimate: about 200 lines of code, 450 with tests. | task 2, and the issue of ADR 0045's task 10 (the resident cap) |
| 4 | M1, `jpdf-syntax`, `jpdf-filters` and `jpdf-engine`: `DecodeBudget` per job (`max_decoded_bytes_per_job`) as tally events, the cancel signal at every budget checkpoint, `Cancelled` in `SyntaxError`, `FilterError` and `EngineError` followed by ADR 0045's `cancel`, and the fake signal's tests (point 7). Estimate: about 400 lines of code, 800 with tests. | task 1 |
| 5 | M1: the history harness as the second axis of ADR 0045's starved-source harness (Enforcement 3), its self-test, the table's cases (Verification) and the two-thread replica pair, as integration tests of `jpdf-engine` that the project test run picks up. Estimate: about 500 lines of code, 1,000 with tests. | tasks 3, 4, and the issue of ADR 0045's task 6 (the harness) |
| 6 | M2: the provenance check (Enforcement 3) over the display list's fixtures, and its mutation run. Estimate: about 200 lines of code, 400 with tests. | the display list's first issue (#1051's split or M2) |
| 7 | M1, PLAN.md: §5's WASM target measured on several single-threaded Workers (replicas), §9's WASM risk row's mitigation (no COOP/COEP hosting: replicas, cancel by terminating a Worker), §2.2's per-job budget line. Estimate: about 30 lines. | #1068 |
| 8 | M5, `jpdf-edit`: the overlay, transactions, undo and redo, the version and save point, `max_overlay_bytes` with the undo-record drop (points 12 and 13), `resolve` through the overlay, and the eviction of values whose records name a changed entry or absent number. Estimate: about 650 lines of code, 1,300 with tests. | task 2 |
| 9 | M5, `jpdf-write`: incremental save of a plain document (point 14 without encryption, point 15's refusals) and the reopen harness with `qpdf --check`. Estimate: about 650 lines of code, 1,300 with tests. | task 8 |
| 10 | M5, `jpdf-write`: the tail of an encrypted document (point 14's encryption bullet), with the qpdf password check. Estimate: about 300 lines of code, 600 with tests. | task 9 |
| 11 | M5: overlay deltas (point 16): export, validation and apply, `StaleVersion` on jobs, and the replacement of a failed replica; the delta's protocol message lands with the command protocol. Estimate: about 550 lines of code, 1,100 with tests. | task 8 |

Tasks 8 to 11 are M5 work, as #1050 option 1 says. #1051 (M1, the owner's option 1 there)
needs an overlay, one transaction kind, undo and an incremental save for one annotation type.
When the Planner splits #1051, the parts of tasks 8 and 9 it needs are the first apps' work.
Their milestone is the Planner's call under that owner pick; this ADR doesn't make it.

Each task issue carries `Designed in: #1055` and `Depends on:` lines
(ops/tick/design-technical.md step 5).

## What reviewers check against
P31, added to docs/PRINCIPLES.md by this ADR, and P11 as this ADR amends it. Their text is
there and is not repeated here, so the two can't drift: the invariant above, enforced by
Enforcement 1 and 3 (tasks 1 to 6, 8 and 9) and by reviewers for what those don't see.

## Requirements on future callers
1. **Every new cache** (decoded streams, fonts, the glyph cache, images, ICC transforms: PLAN
   §5's shared resource store) is read through `read(key)`, stores a record with each value,
   joins the one recency order and retained-cost total, and its production appends its charges,
   file reads and dependency reads as events.
2. **Every engine entry point the host calls is a job** (`begin`, `end`, `cancel`). The command
   protocol (M4) names it by `JobId`, carries `Cancelled`, `StaleVersion`, the overlay version of
   every job that reads pages, and the overlay delta message.
3. **Every input loop's checkpoint** (P8) checks the cancel signal too. No engine code reads a
   clock to decide a result.
4. **The web Worker pool** runs one replica per Worker, supplies each the same bytes, drops
   queued jobs to cancel them, and terminates a Worker whose running job is past its deadline,
   then opens a new replica.
5. **The native pools** (the XPC helper, `jpdf-cli`) size N so that N replicas' per-document
   caps plus their jobs' working memory fit under P8's soft cap, and retry a job refused with
   `LimitExceeded("memory")` on a replica with no other job running.
6. **The display list, from its first commit** (#1051's first apps or M2), carries point 17's
   provenance on every item, nested streams as chains, and counts its provenance bytes in the
   display list's own limits.
7. **Every edit command** (M5 annotations, M6 page operations, M7 forms, M8 content edits) is a
   transaction through `commit`, and none writes the base. M8's redaction is rewrite-only, and
   its spec decides which undo records the full rewrite drops, so a later save can't bring back
   removed content. M9's signing relies on point 14: an incremental save never changes a byte
   the last save wrote, so earlier signatures' `/ByteRange`s stay intact.
8. **A host with no user to cancel** (`jpdf-cli`, the judge's commands, the limits harness, the
   fuzz targets) runs each command as one job, so the per-job budgets bound the whole command as
   the per-document ones do today.
9. **ADR 0045's first-page view** (its Requirements point 6) is a job like any other: its
   provisional result is never a cached value, and its checks read its own tally.

## Consequences
- **Easier:**
  - A document can stay open for hours: no per-job count accumulates.
  - Results are reproducible per job, so a bug report names a file, the limits and one job, not
    a session's history.
  - A new cache or a new limit adds an event kind, not a rule for how a hit imitates a miss.
  - Parallel rendering is the same on both platforms, and the web runs on any static host,
    GitHub Pages included.
  - Annotations, forms, page operations and edits share one undo and one save.
  - M8 has the provenance it needs.
- **Harder:**
  - Each cached value stores a record (charged in its retained cost), and the first read of a
    cached value in each job replays it. A hit whose dependency was evicted produces the
    dependency again, which is real work, and still charged no more than the fresh run.
  - The resolve cache gains eviction, so specs/core/resolve-cache.md's "contents depend only on
    resolve order" no longer holds. Its replacement, results that don't depend on the contents,
    is what Enforcement 3 measures.
  - The resident cap now refuses a hit whose miss would be refused, though the hit reads none of
    those chunks: a page whose cached fonts were read from more than the cap is refused on every
    replica, where today's whole-file reader would open it.
  - A stream whose indirect `/Length` object overlaps an object the job read before is now
    `Malformed("indirect objects overlap")` on its outer read, where today's reader may fall
    back to the `endstream` search; today's outcome depended on which objects earlier resolves
    of the document had read (point 6).
  - Per-job budgets give up the engine's bound on a document's total work over its life. A
    hostile file can make every job cost its whole budget (4 × the file size lexed, 4 GiB
    decoded): an app that renders 10,000 pages, each naming one stream that decodes to the
    per-stream maximum, does 10,000 jobs' worth of work. Each job stays bounded, the user and the
    host's cancellation (point 7) bound how many run, and a host with no user runs one job per
    command (point 2).
  - Replicas multiply per-document memory and repeat `open`'s work, the rebuild scan included,
    once per worker.
  - On the web, cancelling a running job costs a Worker and a new `open`.
  - Edits reach replicas through a delta format, which the protocol carries and the engine
    validates.
- **Not covered:**
  - How fast jobs are. The bench (PLAN §5) measures that on the replica setup.
  - Opening from a URL, the native fetch policy and the protocol's other messages: ADR 0045 and
    M4.
  - Full rewrite (M6) and its renumbering, beyond "it writes the merged view". Its own spec
    decides those.
  - Page operations (M6) change the page tree through the overlay, but the page list and count
    `open` built are fixed with the base. M6's spec decides how a page operation's transaction
    gives every replica the new page list (a walk of the overlaid tree, as a job).
