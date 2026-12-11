# The reader reads through FileBytes

Area: syntax
ISO 32000-2 clauses: §7.2 (lexical conventions), §7.3 (objects), §7.5 (file structure)
Journeys: J-RD-01, J-RD-26
Status: implemented

ADR 0045 tasks 4 and 5 (#1156, #1157): the reader's move onto the chunk store
(specs/core/file-bytes.md), in two parts. Part 1 (items 1 to 5) reads through the store; part 2
(items 6 to 9) passes `NeedData` on through every reader, restores `DocState` after it, and makes
`jpdf_engine::Document::open` take a store.

## Behavior
1. **`Input`** (crates/jpdf-syntax/src/input.rs) is what every reader in `jpdf-syntax` reads:
   the document's `FileBytes`, or a byte slice (tests, `FileBytes`-free callers), cut to a
   length. It is `Copy` and keeps the source's offsets: `prefix(end)` cuts the length, never
   shifts offsets (the object-stream reader's "the lexer sees nothing past the slot").
   - `byte(at)`: the byte, `None` at or past the length, `NeedData` when its chunk isn't held.
   - `read(range)`: `None` when the range isn't within the length (or its start is past its
     end), with no chunk asked for; otherwise `FileBytes::read`'s answer: a borrow within one
     chunk, a copy charged through `jpdf-mem` across chunks, or `NeedData` naming the range's
     missing chunks. On a slice, always a borrow.
   - `held(at)`: the bytes one borrow gives around `at` with their first offset: the whole
     (cut) slice, or the held chunk containing `at` cut to the length; `NeedData` for that one
     chunk when it isn't held.
2. **The lexer** holds an `Input`, the run `held` gave last and its start. Each byte read
   (`peek`, the look-aheads of `name`'s `#xx`, the stream end-of-line rule) is from that run,
   or else from `held`, whose run replaces it. So `peek` is fallible: a missing chunk is a
   `ParseError::Stop(NeedData)`, which no reader turns into a `Malformed` (the scan's arms
   return a `Stop` as it is). Positions, charges and `Resume` points are unchanged: the input's
   length is where `seek` and the end-of-input rule stop.
   - A token's bytes (a regular run: number or keyword) are borrowed from the run when it holds
     them, else read from the input (a charged copy for a run across a chunk boundary).
   - `Token::Keyword` holds a `Word`: the keyword's length and, up to 16 bytes, its bytes. It
     owns and borrows nothing, so `Token` has no lifetime. Every keyword a reader compares is
     shorter than 16 bytes (`startxref`, `endstream`, `trailer`, `xref`, `obj`, `R`, `n`, `f`,
     `true`, `false`, `null`, `stream`); a longer one compares equal to none of them.
   - `eat_literal` reads the literal's range; `find` is `find_first_of` with one needle, which
     reads byte by byte from the run: at each position the first byte, then a needle's rest only
     where its first byte matches. The window, the charges and the position are as before.
3. **The byte-level reads** outside the lexer go through `Input` too, each fallible:
   `starts_before_token` (one byte), the `startxref` window (one `read` of the last 1024 bytes,
   plus the byte before the keyword), a table entry's record check (one `read` of its 21 bytes
   at most), the stream data's end-of-line strip (2 bytes), the rebuild scan's look-back
   (`header_start`, one byte per step, counted as before) and its byte before `trailer`, and a
   cross-reference stream's records (one `read` per record, so no read copies more than one
   record).
4. **`XrefDocument` owns a `FileBytes`** and has no lifetime parameter; so do `Opened` and
   `EncryptedDocument`, and `attach` takes a `Box<dyn Decryptor>`.
   - `parse(&[u8])` and `open(&[u8])` copy the bytes into a store with every chunk supplied
     (`FileBytes::whole`) and call `parse_bytes(FileBytes)` / `open_bytes(FileBytes)`.
   - `FileBytes::from_vec(Vec<u8>)` takes a whole file without copying it: every chunk is a
     view of the one buffer (a chunk is an `Arc` of its buffer and its start; a supplied chunk
     has a buffer of its own).
   - `stream_data` returns `Result<FileSlice<'_>, SyntaxError>`: a borrow of the chunk that
     holds the data, a charged copy across chunks, empty for a range past the length (as
     before), `NeedData` for a missing chunk (ADR 0045 Enforcement 1).
5. **`jpdf_engine::Document::open_vec(Vec<u8>)`** opens a file read whole without a copy;
   `open_slice(&[u8])` (named `open` until part 2, item 9) copies, as `XrefDocument::parse` does. `jpdf-cli info` read the file
   whole (`read_limited`) and handed the buffer to `open_vec` until #1260, which made it
   answer `NeedData` by ranges (specs/cli/jpdf-cli.md, Reading FILE).

6. **Every reader passes `NeedData` on** (ADR 0045 point 2): none turns it into `Malformed`, a
   tolerance, a miss or another reading. The arms that catch errors, read from the code of
   `jpdf-syntax`, `jpdf-cos` and `jpdf-engine` (each `Err(_)`, each `Err(e)` not returned as it
   is, each `.ok()`, `.is_err()`, `unwrap_or` and `map_err` on a `SyntaxError`):
   - `read_xref_stm`'s arms (an unreadable `/XRefStm` stream read as `XRefStmIgnored`):
     changed, no catch-all: only `Malformed` and `Unsupported` are ignored, and `NeedData` is
     returned as it is, with a limit and `Cancelled` (specs/core/cancel.md item 4).
   - `objstm::answer`, which checks the lexing budget before it answers an error: changed,
     `NeedData` is returned before the check. A token's first byte can be charged before the
     read of its next byte needs a missing chunk (`<` as a chunk's last byte), so the check could
     turn `NeedData` into `LimitExceeded("bytes lexed per job")`; the rerun lexes and checks
     those bytes itself.
   - Every other arm already returns it: the ones that catch only `Malformed` (the chain read's
     rebuild decision, `parse_section`'s first token, `open_object`'s miss, `indirect_length`'s
     unusable length, `stream_dict`, the scan's `Malformed` arms, the `PrevZero` read,
     `read_for_report` in `jpdf-cos`, the engine's used-entry rebuild), the lexer's
     `next_located` (its budget check is on the `Malformed` arm only), and the ones that test
     `is_err()` to take back a write and return the error (`resolve`, `compressed`). The other
     budget checks before an answer (`parse_section`, `read_body_and_entries`, the scan's end)
     run after a `?` that already returned any error. The `.ok()`, `unwrap_or` and `map_err`
     sites act on integer conversions and searches, not on a `SyntaxError`, except
     `FileBytes::whole`'s, whose `supply` of a whole file can't need data.
7. **A public read that returns `NeedData` restores** (ADR 0045 point 4): `resolve`,
   `resolve_for_report` and `stream_data` put `DocState` back to the last commit point of the
   operation in progress before they return it, so the run ends with none of its writes kept,
   the reads before it in the same operation included. Without an operation in progress
   (specs/core/doc-state.md item 4) nothing is put back. `resolve_for_report` puts the
   missed-entry flag back first, then restores, so the flag is the commit point's. A restore
   whose charge is refused (doc-state item 5) is the answer instead. The chain read and the
   rebuild run before an `XrefDocument` exists: their `NeedData` leaves no document, and the
   store comes back with it (`parse_keeping`, specs/core/supply-loop.md item 2) for a rerun of
   `open`.
8. **`XrefDocument::supply(index, bytes)`** supplies a chunk to the document's own store
   (`FileBytes::supply`, its checks and errors), so the operation can be rerun after
   `NeedData`; it writes nothing else.
9. **`jpdf_engine::Document::open(FileBytes, &Limits)`** opens the file a store holds, after
   the clamp and the file size check on the clamped limits (specs/core/limits-ceiling.md).
   `open_slice(&[u8])` copies (the old `open`), `open_vec(Vec<u8>)` takes a buffer without a
   copy (jpdf-cli `info` until #1260). `jpdf-engine` re-exports `FileBytes`,
   `CHUNK` and `SupplyError`. The clamp tests and the file size boundary run through all three
   (`each_open` in crates/jpdf-engine/tests/open.rs, `file_size_limit_is_exact`). A store missing a chunk the open reads is
   `EngineError::NeedData` (task 9's supply loop, specs/core/supply-loop.md item 5); no engine
   operation is begun, so the open restores nothing.

## Persistence
None: read-only.

## Undo
None.

## Errors
No new error kind. `NeedData` (specs/core/file-bytes.md) can come from every read listed above
when the store lacks a chunk; with every chunk held (the fuzz targets' stores, and jpdf-cli's
after its first answer, specs/cli/jpdf-cli.md, Reading FILE) no read returns it. jpdf-cli's
first run starts from an empty store, so for a non-empty file its first read returns it (#1260);
an empty file's reads cover empty ranges, which need no chunk, so its one run ends without it. Through the engine it is
`EngineError::NeedData` (item 9; specs/core/supply-loop.md). A refused copy is `LimitExceeded("memory")`, as every `jpdf-mem` charge.

## Limits
Every existing limit keeps its value, its check and its place: the lexing budget is charged per
byte lexed exactly as before (the token boundary test compares `used` and `objects` for every
token kind at every boundary position), `max_file_size` is checked by `FileBytes::new` before
any chunk is held (`from_vec` and `whole` at the limit pass, one byte more is
`LimitExceeded("file size")`: `from_vec_holds_every_chunk`).

**Memory.** New allocations, each through `jpdf-mem`:
- `whole`: one copy of the file, chunk by chunk (with its `Arc` and map entry per chunk). Only
  `parse(&[u8])`, `open(&[u8])` and `Document::open_slice(&[u8])` make it, for a caller that keeps its
  own bytes; jpdf-cli used `open_vec` until #1260 and now supplies chunks to `FileBytes::new`'s
  empty store (specs/cli/jpdf-cli.md, Reading FILE).
- `from_vec`: the buffer's `Arc` and one map entry per chunk, no copy of the bytes.
- Cross-chunk reads: a token's regular run, a record, the 2 bytes before `endstream`, the
  `startxref` window, a table record's 21 bytes, a stream's data from `stream_data`. Each is
  transient (dropped before the next token) except `stream_data`'s, which the caller holds. A
  regular run's copy is as long as the run, which the lexing budget bounds; with every chunk
  supplied whole by `from_vec` the run is still copied when it crosses a 64 KiB boundary, so a
  hostile run of N bytes across a boundary costs N more bytes, charged (#1236 tracks reading a
  long run without the copy).
  Measured: the limits harness at `--mib 64` against the committed baselines (Tests).

## Security
- **Arithmetic:** `held`'s chunk index is `at / CHUNK` for `at` below the length; the store's
  `chunk_span` checks the index against the count before forming an offset. The lexer's run
  offsets use `checked_sub`; `entry_is_record`'s window uses `saturating_sub`/`min` and relative
  indices through `checked_sub`; `from_vec`'s chunk starts come from `chunk_span`.
- **What broken implementations still pass:** a lexer that reads a byte from a stale run (the
  run of another chunk) at a position it never revisits is caught by the boundary test only at
  the positions it covers (every byte of 27 values, one boundary); a reader that swallows
  `NeedData` on a path the part 2 fixtures don't starve (each `/XRefStm`, resolve, report read,
  stream data and chain read case of Tests has one) passes here: task 6's starved-source harness
  runs every fixture starved, and task 7's lint reads the arms.
- **`NeedData` is untrusted only in its chunk list**, which the store builds from the range
  read; no reader reads its content. A restore after it goes through doc-state's charged undo.
- **Hand mutant run:** `Lexer::taken` reading an empty range across chunks fails
  `every_token_reads_alike_across_a_chunk_boundary` and
  `a_document_over_chunks_reads_alike_from_every_store`.
- Not seen by these tests: the copies' sizes (allocations), which the limits harness measures.

## Accessibility
None.

## Platforms
Same everywhere. `held`'s `at / CHUNK` is a `usize` division with no overflow on wasm32.

## Performance
The lexer's hot path is one subtraction and one bounds check per byte, as before; a run
change costs one map lookup per chunk. Searches compare the first byte before the rest.

## Tests
crates/jpdf-syntax/src/input_tests.rs:
- `a_slice_and_a_full_store_answer_alike`: `byte`, `read`, `held`, `prefix` at the chunk edge,
  the last byte, the length and past it; borrow within a chunk, copy across.
- `a_missing_chunk_is_need_data`: each read names exactly the missing chunks of its range.
- `every_token_reads_alike_across_a_chunk_boundary`: 27 values (every token kind, malformed
  ones, a 19-byte keyword, a reference with a comment), the boundary before each byte: object,
  position, bytes and objects charged equal to the slice's.
- `a_token_into_a_missing_chunk_is_need_data`: 8 token kinds stop with `NeedData([1])`.
- `a_search_crosses_chunks`: `find` and `find_first_of` with the needle straddling the boundary
  at every split; a search into a missing chunk is `NeedData`.
- `a_keyword_is_compared_whole`: 3, 4, 16 and 17 bytes.
- `a_document_over_chunks_reads_alike_from_every_store`: objects, a 64 KiB stream and the table
  across boundaries, through `whole` and `from_vec`.
- `from_vec_holds_every_chunk`: lengths 0, 1, `CHUNK`, `CHUNK + 1`, `3 CHUNK − 1`, with
  `from_vec`'s charges (its `Arc` and one map entry per chunk, no copy) against `whole`'s (4 per
  chunk); the file size limit at and one past, for both.

crates/jpdf-syntax/src/need_data_tests.rs (part 2), on a five-chunk file whose objects lie in
known chunks (`the_fixture_lies_where_the_tests_say` pins them), and one slot read:
- `a_resolve_into_a_missing_chunk_is_need_data_and_the_rerun_matches`: `NeedData([1])`, the
  state back at the operation's begin with two earlier resolves undone, no miss; after the
  supply, the rerun's values and counts equal the run with every chunk held.
- `stream_data_in_a_missing_chunk_is_need_data`: the resolve skips the data by its `/Length`,
  `stream_data` is `NeedData([2])` with the resolve undone; after the supply, the whole run's
  bytes.
- `without_an_operation_need_data_puts_nothing_back`.
- `a_report_read_into_a_missing_chunk_restores_the_flag_too`: a miss earlier in the run is
  undone.
- `a_chain_read_into_a_missing_chunk_is_need_data`: each chunk of the `startxref` window, and
  with chunk 0 missing too, only the chain read's chunk.
- `a_hybrid_stream_in_a_missing_chunk_is_need_data_not_ignored`: `NeedData([0])`, never the
  table alone with `XRefStmIgnored`.
- `a_slot_read_passes_need_data_on_past_its_budget_check`: `<` as chunk 0's last byte under a
  spent budget: `NeedData([1])`, and with chunk 1 held, `LimitExceeded("bytes lexed per job")`.

crates/jpdf-engine/tests/supply.rs: `document_open_passes_need_data_on` (task 9 replaced
`a_store_missing_a_chunk_the_open_reads_is_not_implemented_yet`: a store missing a chunk is
`NeedData` naming it; a full store opens as `open_slice` does).

Hand mutants (each fails the test named): `read_xref_stm` without its `NeedData` arm
(`a_hybrid_stream…`); `answer` without its arm (`a_slot_read…`); `stopped` restoring nothing
(the resolve, stream data and report tests); `resolve_for_report` restoring before it resets the flag (`a_report_read…`).

`engine_open` (fuzz/fuzz_targets/engine_open.rs, specs/tooling/fuzz.md) now opens through
`Document::open_vec`, so the fuzzer reaches the engine's full-store path (the shared-buffer
store jpdf-cli used until #1260); it starts with every chunk held, so it reaches neither a
`NeedData` nor a supply, which tools/jpdf-cli/src/supply_tests.rs covers for the CLI.

Changed assertions: `every_allocation_site_is_a_charge` (crates/jpdf-syntax/src/mem_tests.rs)
counts 4 more charges for the store's one chunk; `least_room`/`assert_boundary` there and
`the_process_gauge_bounds_the_public_api` (crates/jpdf-syntax/tests/global_meter.rs, its
room-0 case included) build the store before setting the room, so they still measure the
reader's own admissions (the store's are `file_bytes_tests`'); `stream_data`'s callers in tests unwrap its `Result`; `strip_eol`,
`header_start` and `read_entries` tests pass an `Input`. Part 2: every caller of the old
`Document::open(&[u8])` (the engine's tests, `jpdf-testgen`'s seeds test, the `engine_objects`
fuzz target, the limits harness tests) calls `open_slice`, the same function under its new name;
`need_data_is_not_implemented_until_the_supply_loop` (a bare store read converted) is replaced by
`a_store_missing_a_chunk_the_open_reads_is_not_implemented_yet`, which reaches the same
conversion through `Document::open`. Every other test is unchanged.
The limits harness at `--mib 64`: every case within its baseline (result in the PR).
