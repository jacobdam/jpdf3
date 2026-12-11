# The chunked file store (`FileBytes`)

Area: syntax (`crates/jpdf-syntax/src/file_bytes.rs`)
ISO 32000-2 clauses: none (how the engine holds the file's bytes, not how it reads them; Annex F
linearization decides only fetch order, ADR 0045 point 12, and is not read here)
Journeys: J-RD-26 (its reader needs this store and later tasks; no journey step changes here)
Status: implemented (#1153, ADR 0045 task 1)

Decided in ADR 0045 points 1, 2, 8 (the supply checks) and 9 (`NoProgress`); P30. This part adds
the store, its errors and `SyntaxError::NeedData`. Task 4 (#1156, specs/core/reader-input.md)
moved the lexer, the parser and every byte-level read onto it and added `FileBytes::whole` and
`FileBytes::from_vec` (every chunk held; `from_vec` takes the file's buffer without a copy, each
chunk a view of it); task 5 (#1157) passes `NeedData` through the chain read, task 10
(#1160) adds the resident cap, pins and eviction, and task 13 (#1163) the per-chunk digests and
`SourceChanged`.

## Behavior
1. **The store.** `FileBytes` holds the declared length and a map from chunk index to that
   chunk's bytes. Every chunk is `CHUNK = 65,536` bytes, except the last, which holds the
   remainder (a full `CHUNK` when the length is a multiple of it). The chunk count is
   `ceil(length / CHUNK)`; a length of 0 has no chunks.
2. **`FileBytes::new(declared: u64, limits)`.** A length over `limits.max_file_size`, or one
   that doesn't fit `usize` (a file over 4 GiB on wasm32), is `LimitExceeded("file size")`, the
   text `Document::open` gives today. The store starts empty. The engine passes its clamped
   limits, as it does to `XrefDocument::parse`.
3. **`FileBytes::supply(index, bytes)`** is the only way bytes enter the store. It checks, in
   this order, and returns the first refusal:
   1. `index < chunk count`, compared before any offset is formed, so no `index × CHUNK`
      overflows `usize` (on wasm32 any index from 65,536 would): else `ChunkIndex`;
   2. `bytes.len()` equals the chunk's length (`CHUNK`, or the remainder for the last chunk):
      else `ChunkLength { expected, got }`;
   3. the chunk is not held: else `NoProgress` (a supply that adds no chunk, ADR 0045 point 9),
      whether or not the bytes match the held ones;
   4. the copy of `bytes` is charged through `jpdf-mem` (a reservation of the chunk's length,
      its `Arc` (a held chunk is an `Arc` of its buffer and its start, so that `from_vec`'s
      chunks can share one buffer) and the map's node): a refused charge is `Memory`.

   A refusal leaves the store unchanged. `SupplyError` is its own type, not a `SyntaxError`
   variant: it is the host's mistake, never something a reader returns.
4. **`FileBytes::read(range)`** answers, in this order:
   1. `Ok(None)` when `range.start > range.end` or `range.end > length`, as `<[u8]>::get`
      answers, so tasks 4 and 5 keep each reader's out-of-range reading unchanged; no chunk is
      asked for;
   2. `Ok(Some(empty))` for an empty range within the length (at the length included), which
      needs no chunk;
   3. `Err(SyntaxError::NeedData(set))` when a chunk the range touches (from `start / CHUNK` to
      `(end - 1) / CHUNK`) is not held: `set` lists every such chunk, ascending and once each, and
      no chunk outside the range; it is never empty;
   4. `Ok(Some(FileSlice::Borrowed))` when the range lies in one chunk;
   5. `Ok(Some(FileSlice::Copied))` otherwise: a buffer of exactly the range's length, reserved
      once through `jpdf-mem` and filled from the chunks in order.

   `FileSlice` derefs to `[u8]`. Reads take `&self` and `supply` takes `&mut self`, so no
   chunk changes while a read borrows it (ADR 0045 point 8).
5. **`SyntaxError::NeedData(ChunkSet)`** is a new variant. `ChunkSet::as_slice` gives the chunk
   indices. Its text is `file bytes needed: N chunks` (`1 chunk` for one). Since task 5 every reader
   passes it on (specs/core/reader-input.md items 6 to 9), and since task 9 (#1159)
   `jpdf-engine`'s supply loop hands it to the caller (ADR 0045 point 11;
   specs/core/supply-loop.md).
6. **Helpers:** `len`, `is_empty`, `chunk_count`, `is_held(index)` and `chunk_span(index)`
   (the chunk's byte range, `None` at or past the count, checked the same way as `supply`).
   Task 9's `jpdf-cli` and the command protocol answer `NeedData` by these ranges.

## Persistence
None: the store lives as long as its document.

## Undo
None.

## Errors
| Call | Error | When |
|---|---|---|
| `new` | `SyntaxError::LimitExceeded("file size")` | declared length over `max_file_size` or past `usize` |
| `supply` | `SupplyError::ChunkIndex { index, count }` | index at or past the chunk count |
| `supply` | `SupplyError::ChunkLength { expected, got }` | wrong length for that chunk |
| `supply` | `SupplyError::NoProgress` | chunk already held |
| `supply` | `SupplyError::Memory` | the copy's charge refused |
| `read` | `SyntaxError::NeedData(set)` | a chunk of the range not held |
| `read` | `SyntaxError::LimitExceeded("memory")` | the missing-chunk list's or the cross-chunk copy's charge refused |

No user sees these: jpdf-cli answers `NeedData` with chunks it reads at their spans, never
held ones (#1260; specs/cli/jpdf-cli.md, Reading FILE), and the engine passes `NeedData` to its
caller (`Step::NeedData`, `EngineError::NeedData`; specs/core/supply-loop.md).

## Limits
- `max_file_size` bounds the declared length (boundary: at the limit taken, one byte more
  refused), so the chunk count is at most `ceil(max_file_size / CHUNK)` (8,192 at the 512 MiB
  default) and every loop of `read` runs at most that many steps.
- Held chunks are bounded only by the chunk count and the process meter until task 10 adds
  `max_resident_file_bytes`. A copy is at most the range's length, at most the declared length.
- The `ChunkSet` list is counted first, then reserved once through `jpdf-mem` at that length
  and filled within it, and shared by `Arc` (charged too), so cloning a `NeedData` allocates
  nothing.

## Security
Self-check before review:
- **Arithmetic on host-derived values.** `chunk_span` multiplies `index × CHUNK` with
  `checked_mul` only after `index < count`, and ends the span at
  `start + min(CHUNK, len - start)` (`checked_sub`, `checked_add`), which is at most the length,
  so the last chunk of a length within one `CHUNK` of `usize::MAX` has its span (an unclamped
  caller can declare one; the test supplies and reads that chunk); `read` divides
  by the constant `CHUNK` and takes `end - 1` with `saturating_sub` on a non-empty range; `part`
  clips with `max`/`min` and `saturating_sub`. The declared length goes through
  `usize::try_from`. The crate denies `clippy::arithmetic_side_effects`.
- **What broken implementation still passes?** A store that forms `index × CHUNK` before the
  index check passes on 64-bit hosts for every index the tests use below `usize::MAX / CHUNK`;
  the tests also supply `usize::MAX / CHUNK + 1` and `usize::MAX`, which overflow on any host,
  so such a store panics there. A `read` that names every missing chunk of the file instead of
  the range's fails `need_data_names_only_the_missing_chunks_of_the_range` (the `middle` rows).
  A store that compares a re-supplied held chunk's bytes and accepts equal ones fails the
  `NoProgress` test, which re-supplies the same bytes. A `read` that copies within one chunk
  passes on its results; the `Borrowed`/`Copied` assertion and the no-charge assertion on a
  single-chunk read catch it.
- **Each check, its refusal and its near miss** (every term with a should-reject and a
  should-accept case):

  | Check | Refused | Near miss taken |
  |---|---|---|
  | declared ≤ `max_file_size` | 1,001 at 1,000 | 1,000 at 1,000 |
  | index < count | count, `65,536`, overflowing indices, index 0 of an empty file | count − 1 |
  | length = chunk length | `CHUNK ± 1`; remainder ± 1 and 0; `CHUNK − 1` for a full last chunk | `CHUNK`; the remainder; `CHUNK` for a full last chunk |
  | not held | the same bytes again; other bytes | an unheld chunk |
  | check order | index wrong and length wrong → `ChunkIndex`; length wrong and held → `ChunkLength` | — (each row's next check is the one after) |
  | range within length | `end = len + 1`; start past end; `start = end = len + 1`; `usize::MAX..usize::MAX` | `end = len`; empty at `len` |
  | chunk held | each missing chunk of the range | held chunks around it, chunks outside the range |
  | one chunk | ranges across a boundary (by one byte each side, the whole file) | a range ending exactly at a boundary, starting exactly at one |

- **What these tests can't see.** Whether a read allocates exactly once (the capacity is
  reserved once and the fill stays in it; `mem_tests`-style gauge counts show a single-chunk read
  charges nothing, not that a copy charges once), and how long a read over 8,192 chunks takes
  (the `syntax_file_bytes` fuzz target, task 2, runs the store alone and checks each answer
  against a model of it, specs/tooling/fuzz.md). That target sees answers only, never charges,
  holds at most 32 chunks (its operation cap) and a few MiB, so it reaches neither the memory
  refusals nor a store that loses chunks past 32 held (task 10's eviction needs a resident set
  in its model).

## Accessibility
None (no UI).

## Platforms
Same code everywhere. On wasm32, `usize` is 32 bits: a declared length over 4 GiB is refused at
`new`, and the index check comes before any multiplication.

## Performance
A single-chunk read is a map lookup and a borrow; a cross-chunk read copies the range once. The
bench measures whole-file reading once task 5 moves the reader onto the store.

## Tests
`crates/jpdf-syntax/src/file_bytes_tests.rs`: the declared-length boundary; the chunk count and
spans, the last chunk of a length of `usize::MAX` included; each supply check at its boundary and
the order of the checks; `NoProgress` with the store unchanged; every kind of range `read` meets
(outside, empty, missing chunks of the range only, borrowed, copied, after supplying what
`NeedData` named); refused charges on supply (the copy's, and the map node's after the copy) and
on read under a refusing gauge; the error texts. `crates/jpdf-engine/tests/boundaries.rs`: the
engine's conversion of `NeedData`.
