# The job's tally: per-job counters, limit kinds, `open` as one job

Area: syntax (`crates/jpdf-syntax/src/doc_state.rs`, `crates/jpdf-traits/src/limits.rs`,
`crates/jpdf-engine/src/lib.rs`)
ISO 32000-2 clauses: none (how the reader bounds its work, not what it reads)
Journeys: J-RD-26 (a document kept open for hours needs per-job budgets; no journey step
changes here)
Status: implemented (#1105, ADR 0046 task 1)

Decided in ADR 0046 points 1, 2, 9 (b) and 10, and Enforcement 1; P31. This part makes the
lexing budget's counters per job and names each `Limits` field's kind. The rest of the tally
(events, records, admission, the overlap check per job: task 2, #1106; file reads and the
resident cap: task 3, #1107; cancellation: task 4, #1108, specs/core/cancel.md; the decode
budget in the tally: #1242, after ADR 0049 task 1, #1024)
comes later: the spans stayed per document here until #1240 made them the tally's
(specs/core/resolve-cache.md item 5), and the value cache is per replica (out of the undo log
since #1239, specs/core/resolve-cache.md item 8).

## Behavior
1. **The tally.** `LexBudget`'s counters (bytes lexed `used`, objects built `objects`, the
   tolerance kinds `noted`) are one value, `Tally`, private to `doc_state.rs`. They are still
   `DocState` counters, so ADR 0045's restore puts them back to the commit point
   (specs/core/doc-state.md item 2).
2. **Zero at `begin`.** `XrefDocument::begin(op)` with another job than the one in progress
   cancels that one (as before), then sets the tally to zero, then makes the state the new
   job's first commit point. `begin` of the job in progress (its rerun after `NeedData`),
   `commit`, `restore`, `end` and `cancel` don't reset it: a restore goes back to the
   commit point's tally, which is zero for a job with no commit point after `begin`. Every
   other field of `DocState` (the non-evictable retained charges, the two flags) is kept by
   `begin`; the spans are the tally's since #1240, so `begin` empties them. So is the value
   cache kept, which is not in `DocState`'s undo log: `begin`
   makes the previous job's admitted values evictable (specs/core/resolve-cache.md item 8).
3. **No job in progress.** Reads with no job in progress (`XrefDocument::parse`, `open` and
   `resolve` as `jpdf-cos`, the fuzz targets and the tests call them) count on from where the
   tally is: the budget's first value, zero, is set when the reader is built, and nothing
   resets it until a `begin`. So a caller that never begins a job charges one budget for the
   document's life, as before this part.
4. **The opening read starts the first job.** The read that builds a reader (`parse`,
   `open`) starts at a zero tally, and its rebuild (the chain read's, and the used-entry one,
   which keeps the budget, specs/core/doc-state.md item 7) charges the same tally. Until a
   `begin`, everything read on the reader is that first job.
5. **`Document::open` is one job** (ADR 0046 point 1; so are `open_slice` and `open_vec`: all run
   `open_bytes`). It reads with `XrefDocument::parse_bytes`, walks the page tree, rebuilds and
   walks again when the used-entry trigger fires
   (specs/core/rebuild.md item 1), and takes the report, beginning no operation, so by item 4
   the read, both walks and the scan charge one tally against the per-job limits, and an
   open's total work keeps the bound one per-document budget gave it (P11's "one lexing budget,
   carried over" holds within the job). Its writes are not logged, as before this part
   (specs/core/doc-state.md item 4): ADR 0045 task 9 (#1159) brackets engine calls with
   operations once task 10 (#1160) counts the undo log in P8's derivation.
6. **`jpdf-cli` runs each command as one job** (ADR 0046 point 2, Requirements on future
   callers point 8): its one command, `info`, runs one `Opening` (item 5; `Document::open_vec`
   until #1260), whose runs each start the open over with a fresh reader and tally, so the run
   that finishes is the job whose limits decide (specs/core/supply-loop.md item 3). A later command that makes more engine calls brackets them as one job.
7. **The report.** `XrefDocument::recovery()` joins the view's tolerances with the tally's
   kinds: those of the job in progress, or of the last job when none is. A new job starts with
   none (ADR 0046 point 6: a later job reports the kinds of its own tally). `Document::recovery`
   is taken from the open's tally, so it holds every kind the open noted, as before
   (specs/core/recovery.md).
8. **Each `Limits` field's kind** (`jpdf_traits::LimitKind`, ADR 0046 point 2):
   `Limits::kinds()` lists every field with its kind, in declaration order, by an exhaustive
   destructuring whose every binding is used, so a new field fails to compile (or to pass
   clippy's unused-variable lint) until it is listed:
   - **per document** (state the document holds; never reset): `max_file_size`,
     `max_xref_entries`, `max_xref_sections`, `max_pages`, `max_retained_bytes_per_document`;
   - **per job** (each job starts at zero): `lex_budget_factor`, `lex_budget_slack`,
     `max_objects_per_job`, `max_decoded_bytes_per_job`;
   - **per call** (one parse, stream, decode call, image, font program or raster call): the 18
     others.

   ADR 0045's `max_resident_file_bytes` and ADR 0046's `max_overlay_bytes` are per document and
   join the list with their tasks.
9. **Renames** (defaults unchanged): `max_objects_per_document` is `max_objects_per_job`,
   `max_decoded_bytes_per_document` is `max_decoded_bytes_per_job`; the errors are
   `LimitExceeded("bytes lexed per job")`, `LimitExceeded("objects per job")` and
   `LimitExceeded("decoded bytes per job")`. Since ADR 0049 task 1 (#1024) a document holds
   one `DecodeBudget` in its state, outside the tally (`begin` leaves it), and no engine path
   decodes yet; #1242 puts that counter in the tally (P34; specs/core/cancel.md item 7).
10. **`Send`.** A compile-time assertion in `crates/jpdf-engine/src/lib.rs` keeps
    `XrefDocument` and `jpdf_engine::Document` `Send` (ADR 0046 point 10). No API requires
    `Sync`.

## Persistence
None: the tally lives as long as its job.

## Undo
None (no user action). ADR 0045's restore covers the tally (item 1).

## Errors
| Call | Error | When |
|---|---|---|
| any read in a job | `LimitExceeded("bytes lexed per job")` | the job's bytes lexed pass `Limits::lex_budget(file size)` |
| any read in a job | `LimitExceeded("objects per job")` | the job's objects built pass `max_objects_per_job` |
| `begin` (another job in progress) | `LimitExceeded("memory")` | as before: the cancelled job's restore refused (specs/core/doc-state.md, Errors) |

The messages change from `… per document` to `… per job`; no exit code changes.

## Limits
- **Per job, not per document.** A document whose host begins many jobs can do each job's
  budget of work per job (ADR 0046, Consequences): a job is bounded, and the host bounds how
  many run. No product caller begins more than one job yet: the engine runs one `open` per
  document and keeps no `XrefDocument` after it, and `jpdf-cli` runs one command. So the total
  work of every product path is bounded as before this part.
- **History.** Within this part a later job's result can depend on an earlier one: a cache
  hit charges nothing, and the spans an earlier job recorded can make a later job's read
  `Malformed`. Task 2 (#1106) removes that dependence (ADR 0046 points 4 to 6; the spans in
  its part 4, #1240); until then nothing in the product runs a second job on a document
  (above).
- **Exact boundaries.** Each per-job counter at the second job's own charge passes and one
  below fails, after a first job that used most of the budget; both reads in one job fail at
  that value (the control that shows the reset is what lets them pass). `open` at the least
  budget it opens with passes and one below fails, where the read alone and the walk alone in
  a job of its own both fit.
- No new allocation: the tally is three `Cell`s replaced in place.

## Security
Self-check before review:
- **Arithmetic on input- or caller-derived values.** None added in the product: the counters'
  `saturating_add` is unchanged. The tests' `- 1`s are on charges measured above 0.
- **What broken implementation still passes?** A `begin` that resets only some counters:
  `begin_sets_the_tally_to_zero_and_keeps_the_rest` checks all three, that the spans are
  emptied (#1240), and that the cache, `retained` and both flags stay. A reset at the rerun, at `commit` or at `end`:
  `only_another_job_resets_the_tally`. An `open` whose walk runs in a job of its own (the
  read's charges dropped): both `jpdf-engine` `job.rs` tests fail (run by hand: 2 of 2
  failed). A field with the wrong kind:
  `every_field_has_its_kind` pins the per-job and per-document lists and the per-call count.
  A product caller that begins a second job on one document before task 2 makes its result
  history-dependent; no such caller exists, and reviewers check that (P31).
- **Each rule, its refusal and its near miss:**

  | Rule | Resets the tally | Near miss that keeps it |
  |---|---|---|
  | `begin` of another job | `begin(PAGE)` after reads with none | `begin(PAGE)` while `PAGE` is in progress |
  | commit point | — | `commit()` keeps it; a restore goes back to it |
  | `end` | — | `end()` keeps it; reads after it count on |
  | cancel | back to the commit point (zero right after `begin`) | — |
  | the opening read | starts at zero with the read | reads after it, with no `begin`, count on |
  | the open's rebuild | — | the chain read's rebuild keeps the job and its charges |
  | `open` one job | — | the walk is charged on the read's tally |

- **What these tests can't see.** A product caller added later that runs two jobs on one
  document before task 2 lands: reviewers (P31) and the history harness (task 5).

## Accessibility
None (no UI).

## Platforms
Same code everywhere.

## Performance
One assignment per `begin`. No change to any read.

## Tests
- `crates/jpdf-syntax/src/job_tally_tests.rs`: `begin_sets_the_tally_to_zero_and_keeps_the_rest`,
  `only_another_job_resets_the_tally`, `a_cancel_and_the_next_job_start_from_zero`,
  `the_lexing_budget_is_per_job_at_its_boundary`, `the_object_count_is_per_job_at_its_boundary`.
- `crates/jpdf-engine/tests/job.rs`: `the_lexing_budget_bounds_the_whole_open`,
  `the_object_count_bounds_the_whole_open` (a two-page file; at the least value it opens with,
  one below it is refused with the per-job kind, while the read and the walk each fit alone).
- `crates/jpdf-traits/src/limits.rs`: `every_field_has_its_kind`; the `all_fields` tests clamp
  the renamed fields (P1).
- `crates/jpdf-syntax/src/doc_state_tests.rs`: `cancel_restores_and_ends` and
  `begin_reruns_the_same_operation_and_cancels_another` take the commit point after `begin`,
  which now sets the tally to zero (before this part `begin` changed nothing, so the parse's
  state was the commit point).
- Not here: ADR 0046 Verification's one-job decode test (a `jpdf-cli` command over two Flate
  pages): no engine call decodes a stream yet, so it waits for an engine path that decodes
  (#1242; specs/core/cancel.md item 7). The boundary "in a job whose charge comes only from
  records" needs records (task 2, #1106).
