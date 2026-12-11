# The engine's supply loop and read log

Area: engine
ISO 32000-2 clauses: §7.5 (file structure)
Journeys: J-RD-26
Status: implemented

ADR 0045 task 9, part 1 of 2 (#1159; points 3, 5, 7, 9 and 11; docs/PRINCIPLES.md P30): the
engine passes `NeedData` to its caller and keeps the store, so the host supplies the chunks named
and runs the open again, and the open keeps a log of the chunks it asked for, the engine read
log J-RD-26 names. Part 2 (#1260) makes `jpdf-cli info` answer `NeedData` from its file by
ranges (specs/cli/jpdf-cli.md, Reading FILE steps 3 to 5), through `Opening`.

## Behavior
1. **`jpdf_engine::Opening`** is an open in progress: the store, the clamped limits, the cancel
   signal and the read log.
   - `Opening::new(FileBytes, &Limits)` and `Opening::with_cancel(FileBytes, &Limits, Cancel)`
     clamp the limits to `Limits::default()` (specs/core/limits-ceiling.md) and check the
     store's declared length against the clamped `max_file_size`: `LimitExceeded("file size")`.
     The store may hold no chunk yet (`FileBytes::new(declared length)`).
   - `supply(index, bytes)` is `FileBytes::supply`: its checks in its order (index, length,
     already held), its `SupplyError`s, and a refused supply changes nothing.
   - `chunk_span(index)` is `FileBytes::chunk_span`: the byte range the host reads to supply
     chunk `index`, `None` at or past the chunk count.
   - `chunk_count()` and `is_held(index)` are `FileBytes::chunk_count` and
     `FileBytes::is_held` (#1260): a host that reads ahead supplies only chunks not held, since a
     held one is refused with `NoProgress`.
   - `read_log()`: item 4.
   - `run(self) -> Result<Step, EngineError>` runs the open (item 3). `Step::Opened(Document)`
     when it finishes; `Step::NeedData { opening, chunks }` when a read needed chunks the store
     doesn't hold, with the opening back (its store, everything supplied, the log) and the
     chunks named (at least one, ascending, none held: `FileBytes::read`'s `ChunkSet`); any
     other error ends the open, and the store goes with it. Dropping an opening cancels the open
     (ADR 0045 point 5): no document exists between runs, so nothing is restored.
2. **The reads that run before a document exists give the store back** (jpdf-syntax):
   - `XrefDocument::parse_keeping(FileBytes, &Limits, Cancel) -> Result<XrefDocument,
     ReadFailure>` is `parse_bytes_with_cancel` with the store in its error:
     `ReadFailure { error, bytes }`, for every error of the chain read and of its rebuild's scan.
     `parse_bytes_with_cancel`, `parse_bytes`, `parse`, `open` and `open_bytes` keep their
     signatures and answers (`ReadFailure::into_error`).
   - `XrefDocument::rebuild_used_entry_keeping(self) -> Result<Result<XrefDocument, FileBytes>,
     ReadFailure>` is `rebuild_used_entry` with the store in its error, and in place of `None`
     when the scan finds no root (`Ok(Err(bytes))`). `rebuild_used_entry` keeps its signature.
   - `XrefDocument::into_bytes(self) -> FileBytes` gives a document's store back, for a
     `NeedData` from the page tree walk, which reads through the document.
3. **Each run starts the open over on the chunks held** (ADR 0045 points 4 and 6). The open
   begins no operation (specs/core/job-tally.md item 5), so a run that ends in `NeedData` leaves
   no reader: the store comes back (item 2) and the rerun reads the file from the open's start,
   which is the open's last commit point until ADR 0045 tasks 11 and 12 add the rebuild scan's
   and the page tree walk's. A run is deterministic and starts from the same nothing, so every
   finished open's answer (page count, `Recovery`, or the error) equals the answer with every
   chunk held, except a `LimitExceeded("memory")` (point 7; P30). Every path of the open that
   reads the file passes `NeedData` to `run`: the chain read and its rebuild's scan
   (`parse_keeping`), the page tree walk (`into_bytes`), the used-entry rebuild's scan
   (`rebuild_used_entry_keeping`) and the second walk (`into_bytes`). No path turns it into
   another error, and the used-entry rebuild's match never sees it (the walk's `NeedData` leaves
   before it).
4. **The read log** (J-RD-26's engine read log): every chunk a `NeedData` named, each once, in
   the order first named. `Opening::read_log()` and `Document::read_log()` (the open's, moved
   into the document) return it as chunk indices. A store that held every chunk the open read
   leaves it empty (`open_slice`, `open_vec`). A chunk named again (a part of a `NeedData`
   supplied, the rest named by the rerun; a rerun with nothing supplied) is not logged again.
   After ADR 0045 task 10 adds eviction, an evicted chunk asked for again is not logged again
   either: the log says which chunks the open needed and in what order, not how often.
5. **`EngineError::NeedData(ChunkSet)`**: `Document::open(FileBytes, &Limits)` is one run of an
   `Opening`, and a `NeedData` is this error (the store goes with it). `open_slice`, `open_vec`
   and `open_vec_with_cancel` build stores with every chunk and never return it. The
   `From<SyntaxError>` conversion maps `SyntaxError::NeedData` to it (it was
   `Unsupported("reading a file in chunks")`). Its text: `needs N more chunks of the file, from
   chunk F`, or for one chunk `needs 1 more chunk of the file, chunk F`. jpdf-cli maps it to
   exit 2 (it can't happen there: the CLI runs an `Opening`, whose `run` returns `NeedData` as
   a step that the CLI answers, #1260).
6. **No other engine operation exists yet.** A `Document` keeps no reader after `open`, so no
   engine call runs on an opened document and `begin`, `end` and `cancel` (specs/core/
   doc-state.md) bracket nothing in this part. **Requirement on the first such call** (a page's
   content read, a `resolve` the host asks for): the engine keeps the document's
   `XrefDocument`, runs the call inside `begin(op)`, returns `NeedData` with the document kept
   (the reader has restored its state, specs/core/reader-input.md item 7), supplies through
   `XrefDocument::supply` and reruns with the same `op`, runs `end` on any other answer and
   `cancel` when the host drops the call, and its tests run it starved as
   `a_starved_open_answers_as_the_whole_open` does.

## Persistence
None: read-only.

## Undo
None.

## Errors
`EngineError::NeedData` (item 5) is new; `Unsupported("reading a file in chunks")` is gone. A
refused supply is the store's `SupplyError` (specs/core/file-bytes.md). A refused charge of the
read log is `LimitExceeded("memory")`.

## Limits
- **Runs.** Each `NeedData` names at least one chunk not held (ADR 0045 point 9), so a host that
  supplies what each names reaches the end in at most the chunk count plus 1 runs (the test
  helper `starved` checks both on every fixture). A host that supplies nothing reruns for
  nothing; that is its own loop, and the log doesn't grow (item 4).
- **Time.** Each rerun repeats the open up to its first missing chunk. A host that answers one
  chunk at a time makes a read of the whole file forward (the rebuild scan) quadratic in the
  chunk count until ADR 0045 task 11 makes the scan resume. jpdf-cli (#1260) bounds its reruns
  by reading ahead, at least doubling the chunks held per answer from a floor. A rerun after
  the open has parsed large objects costs that parse's time again and, under libmalloc, OS
  memory: on the limits harness a 64 MiB floor took one case past the 2 GiB ceiling at
  500 MiB, so the floor is the whole file (two runs per open) until tasks 11 and 12 make the
  open resume (specs/cli/jpdf-cli.md, Reading FILE step 4, with the measurements).
- **Memory.** The read log is two buffers, each charged through `jpdf-mem` and both made at the
  first `NeedData`: a bit set of `ceil(chunk count / 64)` words (`jpdf_mem::try_filled`), and the
  order, reserved once at exactly the chunk count (`try_with_capacity`), so the `try_push` of each
  chunk, at most once per chunk, never grows it. So at most `8 × chunk count` bytes each, 64 KiB
  at the 512 MiB `max_file_size` (8192 chunks). Between runs the opening
  holds the store and the log only; the reader of the failed run is dropped before `run`
  returns. The store's chunks are charged by `FileBytes::supply`.
- Every existing limit keeps its value and check; the declared length's check at the clamped
  `max_file_size` has its boundary test (`the_declared_length_is_checked_at_the_limit`: at the
  length, one byte below, and a store declared past the default with loose limits).

## Security
- **Arithmetic:** the log's word and bit are `index / 64` and `1 << (index % 64)` (no overflow:
  the shift is below 64); a word past the bit set (an index at or past the chunk count, which
  the store never names) is skipped, not indexed. `ceil(count / 64)` is `div_ceil`.
- **Untrusted host:** the host's bytes enter only through `FileBytes::supply`'s checks; the
  chunk list of a `NeedData` is the store's own. The limits are clamped before the size check,
  in `Opening` itself, so a caller's loose limits can't pass a store past the defaults.
- **What broken implementations still pass:**
  - a path that turns `NeedData` into another error where no fixture starves it: the second
    walk after the used-entry rebuild can't meet a missing chunk today (the scan before it
    reads every chunk), so its interception is untested; ADR 0045 task 6's harness runs every
    fixture starved;
  - an open that reruns from a kept reader instead of from the start gives the same answers
    here, since no fixture writes state the rerun would see twice; reader-input's tests pin the
    restore;
  - a host-visible read log that lists chunks the engine never named (none can be added: only
    `run` writes it).
- **Hand mutants run:** the walk passing `NeedData` on as an error instead of giving the store
  back fails `a_starved_open_answers_as_the_whole_open`; the log without its bit check fails
  `a_part_supplied_names_the_rest`.
- Not seen by these tests: the log's charges (allocations) and the reruns' time.

## Accessibility
None.

## Platforms
Same everywhere; the bit arithmetic is on `usize` and `u64`, so it holds on wasm32.

## Performance
A run reads what the open reads with every chunk held, up to its first missing chunk (Limits,
Time). An open with every chunk held runs once, as before.

## Tests
crates/jpdf-engine/tests/supply.rs, on a four-chunk file (`spread`: catalog and page tree in
chunk 0, the page in chunk 1, the table in chunk 3, the `startxref` window over chunks 2 and 3):
- `a_starved_open_answers_as_the_whole_open`: opened from an empty store, answering each
  `NeedData` with exactly its chunks: `spread` (the chain read, then the walk), `no-startxref`
  (the chain read's rebuild: the scan reads chunks 0 and 1), `misplaced-page` (the walk misses
  page 4 at the catalog's offset; the used-entry rebuild's scan reads chunk 1), `bad-kid` (an
  error) and a one-chunk file. Each: the answer equals `open_slice`'s, the asks are pinned, every
  ask names only chunks not supplied, the runs are at most the chunk count plus 1, and the log
  is the chunks in the order first asked.
- `a_part_supplied_names_the_rest`: `NeedData([2, 3])`, chunk 3 supplied, the rerun names `[2]`;
  a rerun with nothing supplied names `[2]` again; the log stays `[2, 3]`.
- `document_open_passes_need_data_on`: a store missing each chunk in turn is `NeedData` naming
  it; a full store opens as `open_slice`; `open_vec` and `open_slice` log nothing.
- `supply_refusals_pass_through`: index past the count, a short chunk, then the chunk, then
  `NoProgress`; the run opens; `chunk_span` at 0 and past the count; `chunk_count`, and
  `is_held` before and after the refusals and the supply, and past the count (#1260).
- `the_declared_length_is_checked_at_the_limit` (Limits).
- `a_cancelled_opening_is_cancelled`: a set signal is `Cancelled`.
- `a_signal_set_between_runs_cancels_the_rerun`: set after the first `NeedData` and its supply,
  the rerun is `Cancelled`; left unset, the rerun names chunk 0.
- `need_data_display_text`: two chunks and one.

crates/jpdf-syntax/src/need_data_tests.rs:
- `a_failed_read_gives_the_store_back`: `parse_keeping` with the window's chunk missing, under a
  one-entry `max_xref_entries` (a final error), and with no `startxref` and chunk 1 missing (the
  rebuild's scan); `rebuild_used_entry_keeping` after a miss with chunk 1 missing; `into_bytes`.
  Each store holds exactly the chunks it held.

Changed: `a_store_missing_a_chunk_the_open_reads_is_not_implemented_yet`
(crates/jpdf-engine/tests/boundaries.rs) asserted the old `Unsupported("reading a file in
chunks")`; `document_open_passes_need_data_on` replaces it on the same file layout, every chunk
missing in turn instead of chunk 1 alone.
