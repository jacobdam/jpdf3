# Object resolve cache

Area: syntax
ISO 32000-2 clauses: §7.3.10 (indirect objects and references), §7.5.4 (cross-reference table)
Journeys: none (no UI; protects every journey that opens a file with shared objects)
Status: implemented (ADR 0046 task 2 part 1 of 4, #1237; parts 2 to 4 are #1238 to #1240)

## Behavior
Issue #107, part 3/3 of #79 (audit 0001 item 4), made a shared object parse once per document.
ADR 0046 (docs/adr/0046-a-job-checks-only-its-trace-runs-on-replicas-and-keeps-edits-in-an-overlay.md,
points 3 to 5) makes what a job charges independent of what earlier jobs cached: a hit
charges the work of its miss.

1. **`read(key)` is the one path for objects** (`XrefDocument::read_key`):
   `XrefDocument::resolve` and `resolve_for_report` (so the page walk) read through it. It
   appends the value-read event to the production that reads the object, if any, then:
   - **admitted in the job** (item 3): returns the cached value; nothing more is charged.
   - **cached** (by an earlier job): replays the value's record (item 4), then admits it if it
     fits, and returns the same `Arc`.
   - **otherwise**: parses the object (in use or compressed) as before (overlap check, header
     check, lexing budget), recording its events, then caches and admits it if it fits.
   Free, missing and generation-mismatched references (§7.3.10: null) return a fresh
   `Arc::new(Object::Null)`, with no event, and are not cached. A read that fails takes back
   the kinds it noted, caches and admits nothing, and takes back the span and object-stream
   table its production added (specs/core/syntax-memory.md item 5). `Arc`, not a clone: a deep
   clone costs as much as the parse; `Arc` (not `Rc`) keeps `XrefDocument` `Send`.
2. **Each cached object keeps its record, charged to
   `Limits::max_retained_bytes_per_document`.** A record is the list of its production's
   events (ADR 0046 point 3): bytes lexed, the lexing checks, objects built, kinds noted, marks
   and take-backs, spans, value reads and a missed entry. Only the production path builds one
   (`LexBudget::begin_frame`/`end_frame`, a frame stack in the budget), and the cache stores
   a value only with its record (`Cached`). Merges, none of which changes a check's outcome or
   the first check that fails: bytes lexed add up until the next event; a check takes them
   and joins the check right before them (both compare one growing count with one limit), so a
   check right after a check, with no bytes between, adds nothing (after another event it is
   recorded, as `Checked(0)`); objects add up, and noted kinds join, when nothing lies between;
   and a kind the frame already recorded since it began or since its last take-back is not
   recorded again (the tally holds it until a take-back, which goes back only to one of the
   frame's own marks; R1.1 of PR #1388: the lexer notes `NameEscape` per escape of a name).
   A value's cost (`entry_cost`) is:
   - `retained_cost(o)`: `CACHE_ENTRY_OVERHEAD` (64 bytes, the map's key and pointer in a B-tree
     node at least 5/11 full plus internal nodes, reasoned from std's layout, not measured),
     the `Arc` of the root `Object` (48 bytes, a 64-byte chunk), and every heap allocation below
     it by capacity (string and name buffers, array buffers, dictionary buffers and their keys;
     a stream's box and dictionary, not its data, which is a range of the file);
   - the entry's own `Arc`: two counters and a `Cached`;
   - the record's buffer: 24 bytes per event (one for each check and each object of an array,
     so about 48 bytes per array element), none when empty.
   Every allocation is charged as a glibc chunk (`alloc_bytes`, #109). A record's buffer is
   built through `jpdf-mem`; a refused charge for an event ends the production at its next
   check (or at once for a mark, a span or a value read) with `LimitExceeded("memory")`, and a
   production that fails is dropped with nothing copied.
3. **The job's admitted set** (ADR 0046 point 5) is in the tally (`DocState`, zero at
   `begin`, restored with it after `NeedData`). A value is admitted when its cost fits beside
   the non-evictable charges (`XrefDocument::retain`'s, until a handler is attached) and the
   job's admitted total, under `max_retained_bytes_per_document`; that reads the tally, not the
   cache. Until eviction (part 3) a hit always fits: its cost is already in `retained`, beside
   the non-evictable charges and every admitted value (each cached), so
   `kept + admitted + cost <= retained <= max`; the rule decides for a hit only once part 3
   evicts, and part 3 tests it there. An admitted value is free on later reads in the job. A
   just-parsed value is cached
   only if it is admitted and the cache's room (`retained`) also holds it: no eviction yet
   (part 3, #1239), so a value that fits the job's rule but not the cache's room is neither
   cached nor admitted, and each read of it in the job reads it in full again.
4. **A hit replays its record**: each event is applied to the tally in order, each check made
   at its event, so a hit ends the job with the `LimitExceeded` its production would give. The
   replay's events go to no record (the reader of a hit keeps its value-read event only). A
   value-read event reads its value through `read(key)`; a `Malformed` or `Unsupported` there is
   what the production caught, so the replay goes on, and any other error ends it. A mark and
   a take-back put the kinds back as the production did (R2.1 of PR #1069). A missed-entry
   event sets the rebuild trigger as the production did.
5. **Interim, until parts 2 to 4** (#1238 to #1240):
   - An indirect `/Length` is parsed inline in its stream's production, whether or not a
     resolve cached it, so its events are in the stream's record (part 2 reads it through
     `read(key)`).
   - An object-stream table is read inline in its first compressed object's production and
     cached as before; a later compressed object's record has no table events, so its hit, in
     a job that never read the table, charges less than a fresh replica's miss (part 2 reads
     tables through `read(key)`).
   - Overlap is checked as before: span events are recorded and not replayed, and spans stay
     per document (part 4 checks them on outer reads).
   - Values are never evicted (part 3). So the cache's room, which tables, the non-evictable
     charges and values cached by earlier jobs take, decides whether a just-parsed value is
     cached and admitted: a job's lexing charge, and its result at a limit, can depend on
     earlier jobs here (R1.5 of PR #1388).
6. `XrefDocument::retained_bytes()` reports `retained`: the cache's costs, the tables' and the
   encrypted open's charges.
7. `jpdf_cos::flat_page_count` takes the `Arc` (deref).

## Persistence
Nothing is persisted. The cache lives as long as the `XrefDocument`.

## Undo
Not applicable (ADR 0045's restore covers the tally and the admitted set, specs/core/doc-state.md).

## Errors
No new error. A full cache is not an error: the object is re-parsed, and a file that resolves
an uncached object too often fails with `LimitExceeded("bytes lexed per job")`. A replay ends
with the limit error its production would give.

## Limits
- `max_retained_bytes_per_document` (default 128 MiB) bounds what the cache holds, by item 2's
  cost, and what a job admits. Boundary tests (crates/jpdf-syntax/src/xref.rs):
  `retained_budget_boundary_for_one_object` (at the entry's cost the second resolve returns the
  same `Arc` and lexes nothing; at cost − 1 it re-parses and nothing is retained),
  `retained_budget_boundary_at_the_default_cap`, `retained_budget_adds_up_across_objects`.
- Lexing budget and object count per job: a hit charges what its miss charges, so each holds
  at the fresh charge with a warm cache and fails one below
  (`each_per_job_limit_holds_at_the_fresh_charge_with_a_warm_cache`).
- Memory: a record costs 24 bytes per event: about two per value built (a check and an object),
  plus up to three per mark, take-back, span, value read, missed entry and kind noted (the
  event and the check it splits; a kind again after each take-back), so a name noted per
  escape stays a few events
  (`a_kind_noted_again_is_recorded_once`); its exact
  copy is the largest allocation of a large array's read
  (`a_container_needs_its_growth_exactly`). The frame stack holds one frame per read nesting
  level (one today).
- Worst case: a hit is a B-tree lookup plus a walk of its record (linear in its production's
  events); an admitted hit is a lookup.

## Security
- Trust boundary unchanged: objects are parsed from hostile bytes by the same bounded parser.
  Records are built only by the production path from its own tally writes; a replay reads no
  bytes and makes the same checks.
- Self-check:
  - Arithmetic: costs and totals use `saturating_add`; a saturated cost is over any limit.
    Merged counts saturate.
  - What broken implementation still passes? A hit that skips its replay (the free hit before
    ADR 0046) fails six of the eight `read_key_tests` (checked by mutation). A merge that
    joins checks across an object (changing which limit fails first) fails
    `a_record_merges_only_what_no_check_tells_apart`. A replay that ignores take-backs fails
    the R2.1 test. Charging events outside `jpdf-mem` fails `every_allocation_site_is_a_charge`,
    which pins the record of a small object event by event. Still passing: an event kind that
    a production writes without recording (only a warm-versus-fresh comparison on that value
    finds it; ADR 0046 task 5's harness runs it over every fixture).
  - What the tests can't see: fragmentation and other allocators (the chunk model is glibc's).

## Accessibility
Not applicable (no UI).

## Platforms
Same on every platform.

## Performance
A miss records its events (a push per event into its frame) and copies the record once; an
unadmitted hit walks its record; an admitted hit is a lookup.

## Tests
- `crates/jpdf-syntax/src/read_key_tests.rs`: `a_hit_charges_what_its_miss_charges` (an array,
  a stream with an indirect `/Length`, a kind from the lexer and one from a reader's `get`),
  `a_compressed_hit_charges_what_its_miss_charges`, `an_object_read_twice_in_a_job_charges_once`,
  `each_per_job_limit_holds_at_the_fresh_charge_with_a_warm_cache`,
  `a_taken_back_length_kind_stays_taken_back_on_a_warm_replica` (R2.1 of PR #1069, a `/Foo`
  length and a cut one), `a_replay_reads_a_value_read_event_through_read_key`,
  `a_record_merges_only_what_no_check_tells_apart`, `every_read_ends_its_productions`,
  `a_kind_noted_again_is_recorded_once`, `a_restore_takes_back_the_jobs_admissions`,
  `a_hit_sets_the_missed_entry_its_production_set`,
  `a_kind_noted_after_a_take_back_is_recorded_again`,
  `a_restore_keeps_the_admissions_before_its_commit_point`.
- `crates/jpdf-syntax/src/xref.rs`: the retained-budget tests above,
  `shared_object_resolved_many_times_fits_the_default_budget`,
  `null_references_and_errors_are_not_cached`, `object_rejected_for_overlap_is_not_cached`,
  `retained_cost_counts_every_allocation`, `xref_document_is_send` (compile-time).
- `crates/jpdf-syntax/src/mem_tests.rs`: every refused charge, the record's included, ends the
  read at that charge.
- No E2E IDs (no UI).
