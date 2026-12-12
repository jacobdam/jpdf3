# The document state behind an undo log (`DocState`)

Area: syntax (`crates/jpdf-syntax/src/doc_state.rs`)
ISO 32000-2 clauses: none (how the reader keeps what it wrote, not what it reads)
Journeys: J-RD-26 (its reader needs this and later tasks; no journey step changes here)
Status: implemented (#1155, ADR 0045 task 3)

Decided in ADR 0045 points 3 to 6; P30. This part moves every value a read of an `XrefDocument`
writes into one value, `DocState`, and adds the operation methods and the undo log. Nothing
calls the operation methods yet, so no read changes: task 5 (#1157) restores on `NeedData`
(specs/core/reader-input.md item 7),
task 9 (#1159) brackets each engine operation, tasks 11 and 12 (#1161, #1162) add the
resumable readers' commit points, and task 10 (#1160) adds the log to P8's derivation.

## Behavior
1. **What it holds.** `DocState` (in `doc_state.rs`, its fields private to that module) holds
   every `Cell` and `RefCell` the reader had: the lexing budget (`LexBudget`, moved there from
   `lexer.rs`: bytes lexed `used`, objects built `objects`, tolerances `noted`), and from
   `XrefDocument` the spans (the tally's since #1240, specs/core/resolve-cache.md item 5,
   beside the sections' spans `open` fixed), the value cache (objects and object-stream tables, one map keyed
   by `Key` since #1238; since #1239 a `ValueCache` of `value_cache.rs`, which is not in the
   undo log, specs/core/resolve-cache.md item 8), the non-evictable retained charges (`kept`),
   the missed-entry flag and the object-stream load flag. `XrefDocument` keeps one field, `state`,
   and no read writes its other fields: they are set when its view is built, except
   `decryptor`, which `EncryptedDocument::attach` sets through `&mut self` (item 6). After this
   part no `Cell` or `RefCell` field is left in `jpdf-syntax` outside `doc_state.rs` (the
   thread-local charge counter of `mem.rs` is test-only, not a field).
2. **Counters and maps.** The counters (`used`, `objects`, `noted`, `kept`, the missed flag,
   the load flag, and the job's admitted total and admission count, specs/core/resolve-cache.md
   item 3) are recorded as a whole at each commit point, once, however often they are
   written (ADR 0045 point 4); a restore truncates the admission order to its count. The maps
   (spans by start, the admitted set by `Key`) are logged per key: at a key's first write since the commit point, the log records
   what the key held then, `None` or the value.
3. **Operations.** `XrefDocument::begin(op)` begins `op` (an `Operation`, a number the engine
   chooses): the state now is its first commit point. `begin` with `op` while `op` is in
   progress is its rerun and changes nothing; with another operation in progress, that one is
   cancelled first (item 5), and its refused restore, if any, is returned after `op` has begun.
   `end()` ends the operation and keeps every write; the log is emptied. `commit()` makes the
   state now the commit point and empties the log. `restore()` puts every counter back to the
   commit point, and every logged key back to what it held then (removed if it held nothing,
   given its old value in place if it is still there), empties the log and leaves the
   operation in progress. `cancel()` restores, then ends.
4. **No operation in progress.** Writes are not logged, nothing more is charged, and
   `restore`, `commit` and `cancel` do nothing. Every read today runs without one, so reads,
   their results and their charges are as before this part.
5. **Writes.** Each map write goes through one method that logs first: `insert_span` (an
   outer read's overlap check, specs/core/resolve-cache.md item 5),
   `admit` (a miss's and a hit's admission). The cache's writes (`cache_admitted`, `keep`'s
   eviction) are not logged (ADR 0046 point 9 (c)). The
   removals take back inserts made after the commit point, which those inserts logged first,
   so they log nothing: `take_back_span` takes back an insert of the same call into an absent
   key, and `take_back_admissions` takes back the admissions made since a mark or since a
   failed read began (no read spans a commit point). So no write removes a key the commit point held,
   and a restore never inserts one again; `undo` still inserts such a key (charged) if one is
   ever found, and returns `LimitExceeded("memory")` if that charge is refused, after restoring
   the rest.
6. **Clearing the caches** (`EncryptedDocument::attach`, ADR 0022 point 7) ends the operation in
   progress first, so no restore reaches back past the clear. An `EncryptedDocument` begins no
   operation, so today none is in progress there.
7. **The rebuild.** The used-entry rebuild (`rebuild_used_entry`) keeps the budget, as before,
   and the operation in progress; the rebuilt view's state is that operation's commit point
   (ADR 0045 point 6: the decision to rebuild is one). The open's own rebuild (the chain read
   `Malformed`) runs before any `XrefDocument` exists, so it has no operation; task 9 (#1159)
   gives the open one (`jpdf_engine::Document::open` keeps the open one job with no operation,
   specs/core/job-tally.md item 4).
8. **The tally** (ADR 0046 point 9 (b), task 1; specs/core/job-tally.md): `begin` of another
   operation sets the lexing budget's counters and kinds to zero before its commit point;
   nothing else of this spec changes.
9. **The resumable readers' continuations.** The rebuild scan's (specs/core/rebuild.md) and
   the page tree walk's (specs/core/page-walk.md) are fields of `DocState`. Each is changed
   only at its reader's commit points, right before the commit, so no restore changes them and
   the log has no entry for them, or taken out once the reader answers something final, with no
   commit point (the scan in `scan`; the walk by `drop_page_walk`), after which no rerun reads
   it. `end` (so `cancel`, and a `begin` of another operation) takes the walk's out too.

## Persistence
None: the state lives as long as its document.

## Undo
This is the reader's undo, not the user's: no user action is undone.

## Errors
| Call | Error | When |
|---|---|---|
| a logged write (a resolve) | `LimitExceeded("memory")` | the log entry's charge, or the map's own after it, refused: the map is unchanged |
| `restore`, `cancel`, `begin` (another operation in progress) | `LimitExceeded("memory")` | a key removed since the commit point inserted again and its charge refused (item 5: no write does this today) |

## Limits
- The log holds at most one entry per distinct key written since the commit point, whatever
  the number of writes: span starts (bounded by the objects and sections the operation reads,
  `max_xref_sections` and `max_objects_per_job`), admitted keys, references and
  table numbers (bounded by the entries the view lists, `max_xref_entries`). Each entry is one `jpdf-mem`
  charge (`btree_insert`), made before the write. The values it keeps are values the maps held
  at the commit point (`usize` ends and unit values; no cached value since #1239), so the log
  keeps nothing alive that eviction would free; a value overwritten in place keeps nothing
  either, and no write overwrites an admitted key
  today (each is looked up first). Task 10 adds the log's bound to P8's derivation.
- The counters' record is one fixed-size value per document.
- The log charges only while an operation is in progress (item 4), so `mem_tests`' pinned
  charge counts are unchanged.

## Security
Self-check before review:
- **Arithmetic on input- or caller-derived values.** None added: `restore` copies recorded
  values; `kept`'s updates are the existing `saturating_add`/`saturating_sub` at the
  callers. The test-only `log_len` adds three lengths with `saturating_add`.
- **What broken implementation still passes?** A write method that skips the log on a path no
  test resolves under an operation: the tests cover each method through a resolve (a cached
  object and its span, an object stream's table and span, a compressed `/Length`'s table)
  and directly; the starved-source harness (task 6) checks every fixture. A restore that
  puts back the counters but not a map, or the reverse: each test compares the whole observable
  state (`used`, `objects`, the recovery report, `kept`, the admitted total and count, every
  span, both flags) and the table's presence; since #1239 a restore leaves the cache, and the
  tests check the values it kept are evictable. A `begin` that restarts its own rerun: `begin` with the same
  operation must keep the log, and a later restore must still reach `begin`'s state. An
  `end` that keeps the log: `end_keeps_the_writes` checks the log is empty and that a restore
  after it changes nothing. A log that records the last value instead of the commit point's:
  `a_restore_puts_back_a_value_held_at_the_commit_point` writes a span twice after `begin`.
- **Each check, its refusal and its near miss:**

  | Rule | Should change the state back | Near miss kept |
  |---|---|---|
  | restore with an operation | each write kind after `begin` | writes before `begin`; writes before a `commit` |
  | no operation | — | a restore after `end`, and with none begun, changes nothing |
  | begin, same operation | — | its logged writes stay logged and are restored later |
  | begin, another operation | the first operation's writes | the second's commit point is the cancelled state |
  | begin's commit point | writes after `begin` | counter and map writes before `begin` with no operation, and between `end` and the next `begin` |
  | first write per key | the commit-point value, after two writes | one entry for insert, take back, insert |
  | log charge refused | — (write refused, state unchanged) | the map's charge refused after the entry: unchanged, and restore leaves it so |
  | clear ends the operation | — | writes after the clear are not logged |
  | rebuild is a commit point | writes on the rebuilt view | the rebuilt view's state |

- **What these tests can't see.** Whether a future write method logs (reviewers, P30; the lint
  of task 7 finds a `Cell` or `RefCell` field outside this module), and the log's memory beyond
  the charge count (task 10).

## Accessibility
None (no UI).

## Platforms
Same code everywhere.

## Performance
Without an operation, one branch per map write. With one, a log lookup per write and one map
insert per distinct key; a restore walks the log once.

## Tests
`crates/jpdf-syntax/src/doc_state_tests.rs`: a restore after each kind of write (bytes lexed,
objects built, a span, an admission, `kept` by `retain`, a noted tolerance, the missed flag, an
object-stream table's admission, the load flag, a span written over a commit-point value), with
the rerun after it making the same writes (since #1239 it replays the values the first run
cached, which stay cached, and makes no more `jpdf-mem` charges than the first run); `begin` as the commit point after earlier writes; one log entry
per key; `commit`, `end`, `cancel` and `begin` (same and another operation); no logging and no
extra charge without an operation, one charge per distinct key with one; a refused log charge
and a refused map charge after it; a refused re-insert on restore; clearing the caches; the
used-entry rebuild as a commit point. The existing `jpdf-syntax` tests pass unchanged.
