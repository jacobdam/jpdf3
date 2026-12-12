# Object resolve cache

Area: syntax
ISO 32000-2 clauses: §7.3.10 (indirect objects and references), §7.5.4 (cross-reference table)
Journeys: none (no UI; protects every journey that opens a file with shared objects)
Status: implemented (ADR 0046 task 2 part 1 of 4, #1237, the object-stream tables of part 2,
#1238, and part 3's eviction, #1239; part 2's indirect `/Length` is #1449, part 4 is #1240)

## Behavior
Issue #107, part 3/3 of #79 (audit 0001 item 4), made a shared object parse once per document.
ADR 0046 (docs/adr/0046-a-job-checks-only-its-trace-runs-on-replicas-and-keeps-edits-in-an-overlay.md,
points 3 to 5) makes what a job charges independent of what earlier jobs cached: a hit
charges the work of its miss.

1. **`read(key)` is the one path for objects and object-stream tables**
   (`XrefDocument::read_key`). A key is an object (`Key::Object`) or the offset table of the
   object stream with that object number (`Key::Table`); both kinds share one cache, one
   admitted set and one retained total. `XrefDocument::resolve` and `resolve_for_report` (so
   the page walk) read objects through it, and a compressed object's production reads its
   object stream's table through it (`read_table`), so the object's record names the table by
   one value-read event and keeps none of the table's own events. It appends the value-read
   event to the production that reads the value, if any, then:
   - **admitted in the job** (item 3): returns the cached value; nothing more is charged.
   - **cached** (by an earlier job, or taken back in this one): replays the value's record
     (item 4), then admits it if it fits, and returns the same `Arc`. The lookup makes it the
     most recently used value (item 8).
   - **otherwise**: produces it, recording its events, then caches and admits it if it fits.
     An object is parsed (in use or compressed) as before (overlap check, header check, lexing
     budget). A table is read from its object stream (`objstm_table`: the stream's header,
     dictionary, `/Length` and body, then the `/N` pairs); it records no span.
   Free, missing and generation-mismatched references (§7.3.10: null) return a fresh
   `Arc::new(Object::Null)`, with no event, and are not cached. A read that fails takes back
   the kinds it noted and the admissions made since it began (its own and its dependencies'),
   caches and admits nothing for its own key, and takes back the span its production added
   (specs/core/syntax-memory.md item 5). A dependency it read (a table) stays cached as the
   value it is, unadmitted, so a later read of it in the job replays its record and notes its
   kinds again; so does a cached value whose replay failed. `Arc`, not a clone: a deep clone costs as much as the parse; `Arc` (not `Rc`)
   keeps `XrefDocument` `Send`.
   A compressed object's production records its object stream's span, after checking it
   against the spans recorded so far, every time it reads the table (cached or not): the span
   is the object's production's, so a failed resolve takes it back while the table stays
   cached, and the check finds an object recorded meanwhile inside the object stream. A
   compressed `/Length` (item 5) records no span.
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
   - for a table, `Table::retained_cost` instead (the same overhead and `Arc`, and the pairs by
     capacity);
   - the entry's own `Arc`: two counters and a `Cached`;
   - the recency links of its map slot (item 8): the slot's bytes beyond the entry's pointer
     (two `Option<Key>` and a flag, 32 bytes on a 64-bit layout), times 11/5 for a B-tree node
     at least 5/11 full, so 70 (`slot_links_cost`; `CACHE_ENTRY_OVERHEAD` counts the key and
     the pointer);
   - the record's buffer: 24 bytes per event (one for each check and each object of an array,
     so about 48 bytes per array element), none when empty.
   Every allocation is charged as a glibc chunk (`alloc_bytes`, #109). A record's buffer is
   built through `jpdf-mem`; a refused charge for an event ends the production at its next
   check (or at once for a mark, a span or a value read) with `LimitExceeded("memory")`, and a
   production that fails is dropped with nothing copied.
3. **The job's admitted set** (ADR 0046 point 5) is in the tally (`DocState`, zero at
   `begin`, restored with it after `NeedData`), with the admissions in order and their costs,
   so a take-back (item 4) and a failed read (item 1) put it back to a mark or to the read's
   start. A value is admitted when its cost fits beside
   the non-evictable charges (`XrefDocument::retain`'s, until a handler is attached) and the
   job's admitted total, under `max_retained_bytes_per_document`; that reads the tally, not the
   cache. Admitting a value caches it if it isn't (a miss), evicting values the job hasn't
   admitted, least recently used first, until the cache's costs with it fit under the cap
   beside the non-evictable charges (item 8). Every admitted value is cached, so evicting all
   the others always leaves room for one the rule admits. A value that doesn't fit is neither
   admitted nor cached (if it was just parsed), and each later read of it in the job reads it
   in full again, as on a fresh replica. An admitted value is free on later reads in the job.
   `XrefDocument::retain` is checked by the same rule (its cost beside the non-evictable charges
   and the admitted total, else `LimitExceeded("retained bytes")`) and evicts the same way to
   make room. The encrypted open charges an indirect `/Encrypt` dictionary as 0 only when the
   job admitted it (`EncryptedDocument`): an admitted value is evicted only after it is
   released (item 8), and a locked document runs no operation, so nothing restores or begins
   before `attach` clears the cache (specs/core/doc-state.md item 6).
4. **A hit replays its record**: each event is applied to the tally in order, each check made
   at its event, so a hit ends the job with the `LimitExceeded` its production would give. The
   replay's events go to no record (the reader of a hit keeps its value-read event only). A
   value-read event reads its value through `read(key)`; a `Malformed` or `Unsupported` there is
   what the production caught, so the replay goes on, and any other error ends it. A mark and
   a take-back put the kinds back as the production did (R2.1 of PR #1069), and the admissions
   too: a value the taken-back read admitted (a compressed `/Length`'s table) is read in full
   again by a later read of the job, which notes its kinds again. A missed-entry
   event sets the rebuild trigger as the production did.
5. **Interim, until the rest of part 2 and parts 3 and 4** (#1449, #1239, #1240):
   - An indirect `/Length` is parsed inline in its stream's production, whether or not a
     resolve cached it, so its events are in the stream's record (#1449 reads it through
     `read(key)`). A compressed one reads its object stream's table through `read(key)`, so
     the table is cached and admitted, and a take-back of the length takes the admission
     back.
   - Overlap is checked as before, and spans stay per document (part 4 checks them on outer
     reads). A compressed object's read, and a compressed `/Length`'s, checks the object
     stream's span against the recorded spans on every read, so one that finds its table cached
     is checked as one that reads it (item 1; R1.1 of PR #1450). A replay checks each span
     event against the recorded spans and records it, as its production did (#1239): a restore
     takes spans back and leaves the cache (item 8), so a rerun that finds a value cached must
     record its span as the first run did, and fail where a fresh run's later read overlaps it.
     A span already recorded at that start (an earlier job read the value) is allowed and adds
     nothing; a read that then fails takes back the spans its replay added. Exception: a
     compressed `/Length`'s object-stream overlap check records no event (its stream's
     production records no span for it, item 1), so a replay doesn't repeat it: a replay after
     a restore or a cancel can then return a stream whose fresh read fails as
     `Malformed("indirect objects overlap")` (the compressed length passes that error through
     to the stream's read, `a_length_read_checks_its_cached_tables_span`). Part 4 (#1240) moves
     the overlap check to outer reads.
6. `XrefDocument::retained_bytes()` reports the cache's costs (objects and tables) and the
   encrypted open's charges; `XrefDocument::admitted_bytes()` reports the job's admitted
   total (a tally value, restored with it).
7. `jpdf_cos::flat_page_count` takes the `Arc` (deref).
8. **Eviction and recency; the cache out of the undo log** (ADR 0046 points 5 and 9 (c);
   `crates/jpdf-syntax/src/value_cache.rs`, #1239). `ValueCache` holds each cached value's
   entry and cost, their total, and a recency list of the evictable values: those cached and
   not admitted in the running job. An admitted value is pinned: out of the list, never
   evicted. The list is linked through the map's own slots, so moving a value in it allocates
   nothing and can't fail; eviction takes the list's head. Recency: a read's lookup moves an
   evictable value to the tail; a released value joins the tail. Releases are every way an
   admission ends: a take-back to a mark, a failed read's take-back, a restore (the admissions
   after its commit point), and the next job's `begin` (the previous job's, in admission order).
   One objects-and-tables order and one total, as point 5 asks.
   The cache is not in `DocState` or its undo log: a restore after `NeedData` and a cancel put
   back the tally and every other `DocState` field (`kept`, the non-evictable charges,
   included) and leave the cache as it is, removing no cached value and putting back no
   evicted one. The undo log keeps no cached value, so its bound (specs/core/doc-state.md,
   Limits) holds with eviction. The read of a hit holds the entry it replays (`read_key`'s
   `Arc<Cached>`): a dependency produced during the replay may evict it (#1060's R4.5), and
   the entry stays alive until the read ends; it is admitted (and cached again) only if it
   fits, like any value.

## Persistence
Nothing is persisted. The cache lives as long as the `XrefDocument`.

## Undo
Not applicable (ADR 0045's restore covers the tally and the admitted set, specs/core/doc-state.md).

## Errors
No new error. A full cache is not an error: the object is re-parsed, and a file that resolves
an uncached object too often fails with `LimitExceeded("bytes lexed per job")`. A replay ends
with the limit error its production would give.

## Limits
- `max_retained_bytes_per_document` (default 128 MiB) bounds what the cache holds beside the
  non-evictable charges, by item 2's cost, and what a job admits. Boundary rows of ADR 0046's
  Verification (crates/jpdf-syntax/src/value_cache_tests.rs,
  `the_retained_cap_admits_at_its_boundary_and_evicts_least_recently_used_first`): a value at
  the cap minus the non-evictable charges and the admitted total is admitted and evicts least
  recently used first; one byte more is not admitted and evicts nothing; earlier jobs plus a
  new value filling the cap exactly evict nothing; each with and without kept bytes, and each
  with a fresh replica's tally. Earlier boundary tests (crates/jpdf-syntax/src/xref.rs):
  `retained_budget_boundary_for_one_object` (at the entry's cost the second resolve returns the
  same `Arc` and lexes nothing; at cost − 1 it re-parses and nothing is retained),
  `retained_budget_boundary_at_the_default_cap` (seeded with kept bytes),
  `retained_budget_adds_up_across_objects`.
- Lexing budget and object count per job: a hit charges what its miss charges, so each holds
  at the fresh charge with a warm cache and fails one below
  (`each_per_job_limit_holds_at_the_fresh_charge_with_a_warm_cache`).
- Memory: each admission adds one entry to the admitted set and one `(Key, u64)` to the
  admission order, both charged through `jpdf-mem`; a refused charge admits nothing. Caching
  a value is one map insert, charged; a refused one caches and evicts nothing (the admission is
  taken back). Pinning, releasing, moving and evicting allocate nothing.
- Memory, held values (P8): a read holds the entry it replays for as long as the replay runs.
  When eviction removes that entry from the cache meanwhile, the entry's allocations, charged
  through `jpdf-mem` when the production made them, stay counted by the allocator until the
  read drops its `Arc`; they are no longer in `retained_bytes`. The bound is one held entry per
  level of read nesting, each at most `max_retained_bytes_per_document`: two levels today (an
  object's replay, and inside it a table's, item 1's frame stack), and only the outer entry
  can be evicted while it is held, since a table's record reads no value. So a replay holds
  at most one cap's worth of values beyond the cap. A replayed span also adds one entry to the
  replay's own list of the spans it added (charged).
- Memory: a record costs 24 bytes per event: about two per value built (a check and an object),
  plus up to three per mark, take-back, span, value read, missed entry and kind noted (the
  event and the check it splits; a kind again after each take-back), so a name noted per
  escape stays a few events
  (`a_kind_noted_again_is_recorded_once`); its exact
  copy is the largest allocation of a large array's read
  (`a_container_needs_its_growth_exactly`). The frame stack holds one frame per read nesting
  level, at most two today: a production or replay of an object, and inside it one of the
  object-stream table a compressed object or a compressed `/Length` reads. A table's own
  production reads no value through `read(key)`: its object stream's `/Length` is read inline
  and may not be compressed (§7.5.7, the `loading_objstm` check).
- Worst case: a hit is a B-tree lookup plus a walk of its record (linear in its production's
  events); an admitted hit is a lookup. Each list move is up to three lookups; an admission's
  eviction removes values from the list's head, each removed once.

## Security
- Trust boundary unchanged: objects are parsed from hostile bytes by the same bounded parser.
  Records are built only by the production path from its own tally writes; a replay reads no
  bytes and makes the same checks.
- Self-check:
  - Arithmetic: costs and totals use `saturating_add`; a saturated cost is over any limit.
    Merged counts saturate.
  - What broken implementation still passes? A hit that skips its replay (the free hit before
    ADR 0046) failed six of part 1's eight `read_key_tests` (checked by mutation). A merge that
    joins checks across an object (changing which limit fails first) fails
    `a_record_merges_only_what_no_check_tells_apart`. A replay that ignores take-backs fails
    the R2.1 test. Checked by hand mutants for #1238: a replay that skips table reads fails
    the four compressed tests of `read_key_tests`; a take-back that keeps the admissions,
    in a production or in a replay, fails
    `a_taken_back_length_read_takes_back_its_tables_admission`; a failed read that keeps
    them fails `a_failed_compressed_resolve_keeps_no_state`; a cached table's span recorded
    without its overlap check fails
    `an_object_inside_the_object_stream_overlaps_it_in_either_order`. Checked by hand mutants
    for #1239: eviction from the list's tail fails three `value_cache_tests` (the boundary
    rows among them); a release that does nothing fails eight; a lookup that doesn't move the
    value fails `the_recency_list_evicts_from_its_head_and_never_a_pinned_value` and
    `a_replayed_span_is_checked_as_its_production_was`; a replayed span left unchecked fails the
    latter; `retain` without eviction fails `a_kept_charge_evicts_least_recently_used_first`; a
    `begin` that releases nothing fails five. Charging events outside `jpdf-mem` fails `every_allocation_site_is_a_charge`,
    which pins the record of a small object event by event. Still passing: an event kind that
    a production writes without recording (only a warm-versus-fresh comparison on that value
    finds it; ADR 0046 task 5's harness runs it over every fixture); the encrypted open
    charging a cached but unadmitted `/Encrypt` dictionary as 0 (no test reaches a locked
    document whose dictionary is cached and not admitted: the open's job admits it as it
    reads it).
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
  `a_restore_keeps_the_admissions_before_its_commit_point`; for tables (#1238):
  `a_compressed_hit_replays_the_table_another_object_read`,
  `a_compressed_hit_whose_table_is_not_cached_produces_it_again` (the table didn't fit, the
  object's entry did), `a_taken_back_length_read_takes_back_its_tables_admission`.
- `crates/jpdf-syntax/src/value_cache_tests.rs` (#1239, item 8):
  `the_retained_cap_admits_at_its_boundary_and_evicts_least_recently_used_first` (Limits),
  `a_value_too_large_to_admit_read_twice_charges_twice` (on a fresh and a warm replica),
  `a_hit_whose_table_produced_again_evicts_its_entry` (R4.5: the held entry's `Arc` is the
  value read, and the tally is a fresh replica's), `a_replayed_span_is_checked_as_its_production_was`
  (item 5, and the lookup's move after a failed replay), `a_kept_charge_evicts_least_recently_used_first`,
  `the_recency_list_evicts_from_its_head_and_never_a_pinned_value`,
  `every_admission_taken_back_is_evictable_again` (a take-back to a mark, a restore, the next
  job's `begin`), `a_slots_links_are_part_of_its_cost` (item 2),
  `a_failed_read_releases_the_dependency_it_admitted` and
  `a_take_back_to_a_mark_releases_in_a_production_and_a_replay` (each kills the mutant that
  drops the release at its call site, R1.1 of PR #1476).
- `crates/jpdf-syntax/src/objstm_tests.rs`: `the_table_is_cached_within_the_retained_limit`,
  `a_failed_compressed_resolve_keeps_no_state` (the table stays cached, unadmitted, and the next
  resolve charges what a fresh one does), `a_length_read_caches_its_table_only`,
  `an_object_inside_the_object_stream_overlaps_it_in_either_order` (the span check on a cached
  table).
- `crates/jpdf-syntax/src/xref.rs`: the retained-budget tests above,
  `shared_object_resolved_many_times_fits_the_default_budget`,
  `null_references_and_errors_are_not_cached`, `object_rejected_for_overlap_is_not_cached`,
  `retained_cost_counts_every_allocation`, `xref_document_is_send` (compile-time).
- `crates/jpdf-syntax/src/mem_tests.rs`: every refused charge, the record's included, ends the
  read at that charge.
- No E2E IDs (no UI).
