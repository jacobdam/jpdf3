# The page tree walk in resumable form

Area: syntax (`crates/jpdf-cos/src/lib.rs`, `crates/jpdf-syntax/src/page_walk.rs`,
`crates/jpdf-syntax/src/doc_state.rs`)
ISO 32000-2 clauses: §7.7.2 (catalog), §7.7.3.2 (page tree nodes); the reading itself is
unchanged
Journeys: J-RD-26 (its reader needs this and later tasks; no journey step changes here)
Status: implemented (#1162, ADR 0045 task 12)

Decided in ADR 0045 point 6; P30. `jpdf_cos::flat_page_tree` keeps every value it holds from
one kid to the next in `DocState`, makes a commit point after each kid it finishes, and goes on
from there when it is run again after a supply. Its answers are those of the walk before this
change. The engine still begins no operation for `open` and drops the reader on `NeedData`
(specs/core/supply-loop.md item 3), so each rerun of `open` walks from the start, as before;
keeping the reader across runs is #1470 (ADR 0045 task 11 part 2), which reuses this.

## Behavior
1. **The continuation** (`jpdf_syntax::PageWalk`, in `DocState`): the catalog's reference
   (`root`) and its `/Pages` (`pages`); the three entries the report reads after the loop, each
   a `Deferred` (the direct value's answer, or the reference to resolve one hop): whether the
   catalog's `/Type` is `/Catalog`, whether the root's `/Type` is `/Pages`, the root's `/Count`
   as an integer; the root's kids (`kids`); the kids finished (`next`); the finished kids as a
   set (`seen`, the "page tree node appears twice" check); the tolerance kinds so far. Its
   fields are plain values of `jpdf-syntax` types, so the walk keeps no state of its own
   between runs.
2. **Its writes.** `XrefDocument::commit_page_walk(write)` runs `write` on the continuation and
   then commits (specs/core/doc-state.md item 3): so the continuation only ever changes at a
   commit point, a restore leaves it as the last one did, and the undo log needs no entry for
   it. A `write` that fails commits nothing, and nothing puts back what it changed: it must
   leave the continuation unchanged, which the walk's does (its one fallible step, the
   insert into `seen`, comes first). `page_walk(read)` reads it.
   `drop_page_walk()` takes it out with no commit point. `end()`, `cancel()` and a `begin` of
   another operation (which cancels) take it out too, and the rebuild drops it with the old
   view's state (specs/core/doc-state.md item 7).
3. **The commit points.** The walk with no continuation reads the trailer's `/Root`, the
   catalog and the root's `/Kids` as before (its first segment), reserves `seen` for every kid,
   and commits the continuation with `next` = 0. Then, for kid `kids[next]` while one is left:
   the checkpoint, the two checks (the catalog; the root or a kid in `seen`), the kid's
   resolve and the reading of its `/Type` (and `/Kids` when `/Type` names nothing). When the
   kid is a page it is finished: one commit point inserts it in `seen`, adds one to `next` and
   stores the tolerance kinds so far. After the last kid, the report's three reads; then a
   commit point takes the continuation out, and the walk answers.
4. **A rerun.** A walk that finds a continuation skips the first segment and goes on at
   `kids[next]`, or at the report when every kid is finished. It first checks the
   continuation's kids against this call's `max_pages` (the check the skipped `kid_refs` makes):
   more is `LimitExceeded("pages")`, as from the start. With an operation in progress, a
   run that ended in `NeedData` was restored to the last commit point, so the rerun repeats
   exactly the work since it and charges it once (ADR 0045 point 4).
5. **Its answer takes it out.** A walk that answers (pages and kinds) takes the continuation out
   at its last commit point. An error other than `NeedData` (malformed, a limit, unsupported,
   cancelled) takes it out with `drop_page_walk`, no commit point: the answer is final, so
   no rerun resumes it. `NeedData` leaves it.
6. **No operation in progress.** Commits do nothing, as every write is unlogged (specs/core/
   doc-state.md item 4); the continuation is still written and taken out as above. A walk that
   stops with `NeedData` with no operation and is run again goes on from where it stopped, with
   the counters as the stopped run left them: nothing restores them. No caller does this today
   (the engine drops the reader). `end`, and a `begin` of any operation but the one in
   progress, take the continuation out with or without an operation in progress (that `begin`
   cancels first, which ends); so does clearing the caches (`EncryptedDocument::attach`, which
   ends the operation first).
7. **Order change.** The duplicate check reads `seen` before the kid's resolve, as before, but
   the kid goes into `seen` at the kid's commit point, after its resolve, where it went in
   before the resolve. The answers are the same: an insert into a reserved map that already
   passed the check can't answer differently; only a refused charge of that insert (which a
   reserved map doesn't grow for) would now come after the kid's resolve.

## Persistence
None: the continuation lives while a walk is in progress on its document.

## Undo
This is the reader's undo, not the user's: no user action is undone.

## Errors
Unchanged. The walk's errors are those of before. `Malformed("page tree walk lost its place")`
is the answer of a walk whose continuation went between two of its commit points: only a
commit point or the walk's answer takes it out, so no run returns it (no test reaches it).

## Limits
- No limit changes. `kids` holds at most `max_pages` references (the check of `kid_refs`, as
  before, and on a rerun the same check of the continuation's kids against the call's limit:
  3 kids at `max_pages` 3 answer, at 2 are `LimitExceeded("pages")`, rerun and from the start), and `seen` is reserved for every kid once, so it never grows in the loop; both are
  charged to the process's meter as before (P8; specs/core/runtime-memory.md item 2), and they
  move into the continuation, not copied. The per-kid memory checkpoint stays.
- ADR 0045 point 6 names a `PAGE_WALK_BYTES` charge for `seen`; no such constant exists on main.
  `seen` is charged through `jpdf-mem` (`hash_reserve`), as before this change.
- A rerun after `NeedData` repeats only the kid (or the first segment, or the report) the run
  stopped in; each run that stops names chunks not held (the store's rule), so a walk takes at
  most one stop per distinct chunk it reads.

## Security
Self-check before review:
- **Arithmetic on input- or caller-derived values.** `next` grows by `saturating_add(1)` once
  per finished kid, at most `max_pages` times. No other arithmetic is added.
- **Panics.** The continuation sits in a `RefCell` of `DocState`. `page_walk` holds its borrow
  only while its `read` runs and `commit_page_walk` only while its `write` runs; the walk's
  closures copy values out or write the continuation and call no other method of the document,
  so no borrow is held across a resolve. The `XrefDocument` methods say a closure must not call
  the document.
- **What broken implementation still passes?** A walk that stores no tolerance kinds at its
  commit point, that doesn't insert the kid in `seen`, that doesn't advance `next`, that ignores
  the continuation, that keeps it after a final error or after its answer, that drops it on
  `NeedData`, or a `DocState` that keeps it after `end`, or that writes it without a commit:
  each was run by hand and fails a test (Tests). A walk that keeps a value between runs outside
  the continuation (a `static`) passes: reviewers (P30). `max_pages` is the only field of
  `limits` the walk reads (`kid_refs` from the start), and a rerun checks the continuation's
  kids against the call's `max_pages` again (item 4): a rerun whose `max_pages` is below the
  continuation's kid count is `LimitExceeded("pages")`.
- **Each check, its refusal and its near miss:**

  | Rule | Shown by | Near miss |
  |---|---|---|
  | a rerun goes on from the continuation | a continuation past a kid that is not a dictionary answers | the same file with no continuation is `Malformed` |
  | a rerun skips the first segment | a continuation at kid 0 of a file whose catalog is not a dictionary answers, holding the retained bytes of a reader that read only the kid | the same file with no continuation is `Malformed` |
  | a stop keeps the last commit point | after the first-segment stop no continuation; after the kid stop `next` = 0 | — |
  | the kids finished stay seen | `/Kids [4 6 4]`, stopped at 6, is `appears twice` | the whole walk gives the same |
  | the kinds so far are kept | an untyped first page, stopped at the second, reports `UntypedPage` | three typed pages report none |
  | the report resumes after the loop | an indirect `/Count` in a later chunk: stops at 0, 1, 2 and 3 | a direct `/Count`: stops at 0, 1 and 2 |
  | an answer takes it out | after `Ok`, none | after `NeedData`, one |
  | the answer is a commit point | a restore after `Ok` changes neither the recovery report nor the admitted bytes (an indirect `/Count`) | — |
  | no commit inside a kid | two stops in one kid (an indirect `/Type` in a later chunk) hold the same admitted bytes (not the retained bytes: a restore leaves the cache, #1239) | — |
  | a rerun checks `max_pages` | 3 kids rerun at 2: `LimitExceeded("pages")` | at 3: answers |
  | a final error takes it out | `Malformed` in the loop: none | `NeedData`: one |
  | `end`, `cancel`, another `begin` take it out | none after each | a restore keeps it |

- **Not seen by these tests:** a memory refusal at a kid's commit point (`hash_insert` into the
  reserved `seen`); `mem_tests` pin the walk's charges with a fake gauge, unchanged.

## Accessibility
None: no UI.

## Platforms
Same on every platform: the walk is in `jpdf-cos`.

## Performance
The continuation moves the walk's `kids` and `seen` into `DocState` instead of copying them;
each commit point copies the counters (specs/core/doc-state.md item 2), once per kid.
`cargo xtask limits --mib 64`, run on this branch and on main (5c6b1fa9) on the
same macOS machine with nothing else running: all 15 cases pass on both, every counted peak is the
same on both, and `dense-kids` (the page tree case) took 1,568 ms against 1,567 ms.

## Tests
`crates/jpdf-cos/tests/page_walk.rs`:
- `a_starved_walk_answers_as_the_whole_walk`: three typed pages, an untyped first page, a
  `/Count` that doesn't match, an indirect `/Count` in a later chunk that matches and one that
  doesn't, a kid whose indirect `/Type` is in a later chunk, each page in a chunk of its own and none in the chain read's last 64 KiB: the
  walk under an operation on a store supplied only what each `NeedData` names, restored and
  rerun, gives the answer, recovery report and retained bytes of the walk with every chunk
  held, and stops with the continuation at each kid in turn (and at the report for an indirect
  `/Count`); no `NeedData` names a held chunk or none; two stops with the same kids finished
  hold the same admitted bytes (`XrefDocument::admitted_bytes`, the job's admitted total; no
  commit inside a kid); an answer leaves no continuation, and
  after it a restore under the
  operation changes neither the recovery report nor the admitted bytes (the answer is a commit
  point).
- `a_rerun_goes_on_from_the_continuation`, `a_rerun_skips_the_first_segment`,
  `a_rerun_checks_the_page_limit_of_its_call`, `a_kid_finished_before_a_stop_is_still_seen`,
  `the_continuation_stays_only_for_a_rerun`: the table above.
- The existing walk tests (`repeated_keys`, `xref_stream_long`, `global_meter`, `mem_tests`,
  the engine's `supply` and `cancel` tests) run unchanged.
