# The reader reads through FileBytes

Area: syntax
ISO 32000-2 clauses: §7.2 (lexical conventions), §7.3 (objects), §7.5 (file structure)
Journeys: J-RD-01, J-RD-26
Status: implemented

ADR 0045 task 4 (#1156), part 1 of 2 of the reader's move onto the chunk store
(specs/core/file-bytes.md). Part 2 (task 5, #1157) passes `NeedData` through the chain read, the
object-stream reader and `stream_data` with `DocState`'s restore, and makes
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
   `open(&[u8])` copies, as `XrefDocument::parse` does. `jpdf-cli info` reads the file as before
   (`read_limited`) and hands the buffer to `open_vec`, so its memory is the file once, as
   before.

Not here (task 5, #1157): no store is ever partial on a production path yet, so no `NeedData`
reaches a caller; the chain read's catch-all arms (`read_xref_stm`'s `Err(_)`), the
`DocState` restore after a run that ends in `NeedData`, and `Document::open` taking a store.

## Persistence
None: read-only.

## Undo
None.

## Errors
No new error kind. `NeedData` (specs/core/file-bytes.md) can come from every read listed above
when the store lacks a chunk; with every chunk held (every production path today) no read
returns it. A refused copy is `LimitExceeded("memory")`, as every `jpdf-mem` charge.

## Limits
Every existing limit keeps its value, its check and its place: the lexing budget is charged per
byte lexed exactly as before (the token boundary test compares `used` and `objects` for every
token kind at every boundary position), `max_file_size` is checked by `FileBytes::new` before
any chunk is held (`from_vec` and `whole` at the limit pass, one byte more is
`LimitExceeded("file size")`: `from_vec_holds_every_chunk`).

**Memory.** New allocations, each through `jpdf-mem`:
- `whole`: one copy of the file, chunk by chunk (with its `Arc` and map entry per chunk). Only
  `parse(&[u8])`, `open(&[u8])` and `Document::open(&[u8])` make it, for a caller that keeps its
  own bytes; jpdf-cli uses `open_vec`.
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
  `NeedData` through a combinator passes here, since no production store is partial: task 5's
  arms and task 6's starved-source harness catch it.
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

`engine_open` (fuzz/fuzz_targets/engine_open.rs, specs/tooling/fuzz.md) now opens through
`Document::open_vec`, so the fuzzer reaches the shared-buffer store jpdf-cli uses.

Changed assertions: `every_allocation_site_is_a_charge` (crates/jpdf-syntax/src/mem_tests.rs)
counts 4 more charges for the store's one chunk; `least_room`/`assert_boundary` there and
`the_process_gauge_bounds_the_public_api` (crates/jpdf-syntax/tests/global_meter.rs, its
room-0 case included) build the store before setting the room, so they still measure the
reader's own admissions (the store's are `file_bytes_tests`'); `stream_data`'s callers in tests unwrap its `Result`; `strip_eol`,
`header_start` and `read_entries` tests pass an `Input`. Every other test is unchanged.
The limits harness at `--mib 64`: every case within its baseline (result in the PR).
