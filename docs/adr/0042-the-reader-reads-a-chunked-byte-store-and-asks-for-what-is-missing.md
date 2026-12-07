# 42. The reader reads a chunked byte store and asks for what is missing, so no read needs the whole file in memory

Status: proposed (design issue #1048; queued by the owner in an interactive session on
2026-12-07). Constrains the product (`jpdf-syntax`'s reader input, `jpdf-engine`'s open, the
command protocol and the native layers that answer it). A design ADR merges 24 hours after the
latest of: its PR marked ready, its last `ai-review` success, the owner's last `/release`,
unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step 5). The
owner's `/approve` ends the window early.

## The problem class
PLAN §5 lists "progressive loading of web-optimized files; byte-range requests" and promises
peak memory "never proportional to file size for linearized reading". Journey J-RD-26 (M4,
specs/journeys/reader.md) opens a linearized 2,000-page, 300 MB fixture, renders page 1
"before any byte past that section is read (engine read log)", and checks that peak engine
memory does not grow with file size (300 MB against a 30 MB variant).

The reader built so far takes the whole file:
- `jpdf_engine::Document::open(bytes: &[u8], limits)` (crates/jpdf-engine/src/lib.rs).
- `XrefDocument<'a>` holds `data: &'a [u8]` (crates/jpdf-syntax/src/xref.rs); `open` and
  `parse` start with `find_startxref(data, …)`; `LexBudget::new(data.len(), limits)` sizes the
  lexing budget from it.
- `XrefDocument::stream_data` returns `&'a [u8]`, a slice of the whole file; the object-stream
  reader (crates/jpdf-syntax/src/objstm.rs) and the stream length read work on such slices.

The M1 readers in flight or queued are all written against that input: the rebuild scan
(#1031, #1032, ADR 0040), its repair cases (#999, #578), object streams with filters and
encryption (#1037), and decryption of strings and streams (#581). The rebuild scan is the
sharpest case: it reads the whole file forward.

The class: **every reader assumes that any byte of the file can be read at any time, so nothing
can open a file whose bytes arrive in pieces**: a large local file the web app reads through
`File.slice`, a file the macOS app feeds to the XPC helper in parts, and later a file fetched
by HTTP range requests.

## Why point fixes don't converge
No PR has tried this yet, so there is no ledger. Here is how it would go without a decision:
- **Each reader picks its own way to wait.** The lexer, the chain read, the object-stream
  reader, the rebuild scan and the stream decoders would each pause, retry or fail differently
  when a byte is missing. A reviewer of the next reader then finds the case the earlier one
  missed (a read across a chunk boundary, a `/Length` reference whose object is not loaded, an
  `/XRefStm` in a chunk not yet fetched). This is the same pattern ADR 0017 and ADR 0021 record
  for memory and repair.
- **Borrowed slices block eviction.** `stream_data` returns `&'a [u8]` for the life of the
  document. A bounded chunk store has to drop chunks, and a slice borrowed for the life of the
  document stops it from dropping any. Fixing that at one caller leaves the others.
- **Retrofitting late costs more.** The M1 readers are being written now (#1031, #1032 and
  #1037 are open). Each one written on `&[u8]` adds to what M4 would have to change under
  J-RD-26's deadline.

The missing decision is **what the reader's input is, what a read of a missing byte returns,
and who fetches**.

## Decision
1. **The document owns its bytes, in a chunk store.** `jpdf-syntax` gets one concrete type,
   `FileBytes`: the file's declared length and a map from chunk index to chunk bytes. Every
   chunk is `CHUNK = 64 KiB`, except the last, which is shorter. `XrefDocument` owns its
   `FileBytes` and loses its `'a` lifetime. No code in the reader can name a `&[u8]` of the
   whole file. The type is concrete (not a trait) so that the host supplies only bytes, never
   code, and so that it can be fuzzed directly.
2. **A read of a missing byte returns `NeedData`.** A read reaches the store through one
   method, `FileBytes::read(range)`. When any chunk of the range is not held, it returns
   `SyntaxError::NeedData(ChunkSet)`, the missing chunks of that range. Every reader passes
   this through unchanged. It is not `Malformed` and not a tolerance: it never sets a
   `Recovery` flag, never starts the rebuild, and is never caught to try another reading.
3. **The operation reruns from its start.** When it gets `NeedData`, the caller supplies the
   chunks and calls the same operation again (`open`, `resolve`, a page's content read). Parsed
   results already cached (objects, object-stream tables, the xref entries) stay cached, so a
   rerun only redoes the work after the last cached result.
   **An operation is one `jpdf-engine` call the host makes** (`open`, a page's content read, a
   `resolve` the host asks for), never one `jpdf-syntax` call inside it: a page's content
   read that calls `stream_data` for each of its `/Contents` streams is one operation. The
   engine marks it: `XrefDocument::begin(op)` before its first run and `XrefDocument::end()`
   once a run returns something other than `NeedData` (both `&mut self`, so they sit outside
   any read), and a rerun calls `begin` with the same `op`. A document has at most one
   operation in progress: `begin` with another `op` ends the earlier one (its pins go, and its
   next call starts it over), so a host finishes or cancels one operation on a document before
   it begins another (Requirements on future callers point 3); point 5's bound is for an
   operation no other `begin` interrupts. The `jpdf-syntax` calls in between only read. There
   is one exception, the rebuild scan (point 7).
4. **The result never depends on how the bytes arrived.** The same file gives the same result
   for every operation (objects, errors, `Recovery`, `retained_bytes` after the final run)
   whatever chunks were supplied up front, in what order, and how many reruns it took.
   Every count a reader charges is charged once per piece of work, however many runs it
   takes: when a run ends in `NeedData`, the charges of the work it does not keep in a cache
   are taken back. Today that is not so: the lexing budget (`LexBudget` in
   crates/jpdf-syntax/src/lexer.rs) is per document and cumulative, its bytes lexed (`used`,
   against the lexing budget) and its object count (`objects`, against
   `max_objects_per_document`) are never restored, and `LexBudget::restore`, which
   `XrefDocument::resolve` calls after a failed parse, resets only the noted tolerances. Task 3
   adds the rule: every `begin` (point 3, the first run and each rerun) takes a snapshot of
   `used` and `objects` and starts an empty kept tally; every piece of work the run puts in a
   cache (an object, an object-stream table, a cross-reference section) adds its own charge to
   the tally, the bytes it lexed and the objects it counted itself, without those of a nested
   value that is tallied on its own (the object-stream table a compressed `resolve` reads); and
   when the run ends in `NeedData` the counts are set to the snapshot plus that tally. So work
   the run cached stays charged once (a rerun reads it from the cache), and everything else
   the run charged, an object too large for `max_retained_bytes_per_document` that a rerun
   parses again or a section cut off by a chunk boundary included, is charged again only when
   the rerun does it.
   `max_objects_per_parse` counts per parse, so a rerun starts it at zero as it does today. A
   count that grows across runs could otherwise turn a read that succeeds on the whole file
   into `LimitExceeded`.
5. **Each `NeedData` makes progress.** A `NeedData` names only chunks not held at the time it
   is returned, and at least one of them. A supply that would add no chunk to the store is
   refused with `NoProgress`. No chunk the operation in progress still needs (point 6's pins)
   is evicted, so each rerun gets strictly further through the operation's reads than the one
   before, and an operation takes at most as many reruns as its run with every byte held
   makes reads (`FileBytes::read` calls): a chunk unpinned and evicted may be named again by a
   later read, so the chunk count is no bound.
6. **What stays in memory is bounded, and only `supply` evicts.**
   `FileBytes::supply(&mut self, chunk, bytes)` is the only way bytes enter the store. It
   checks the chunk index against the chunk count, `ceil(declared length / CHUNK)`, computed
   with checked arithmetic before any offset is (no `index × CHUNK` is formed for an index at
   or past the count, which a hostile host could make overflow `usize` on wasm32), and that the
   length is exactly `CHUNK` (or the exact remainder for the last chunk). Held chunks are
   charged through `jpdf-mem` against a new `Limits::max_resident_file_bytes` (default 64 MiB;
   P1 clamps it like every other field).
   - **The operation in progress pins the chunks it will read again.** A chunk it read is
     pinned until it ends, except that a chunk every reader of which in the operation is a
     value now in a cache is unpinned at once (a cached value is never read again, point 3):
     `open`'s page tree walk, which resolves and caches each page object, pins at a time only
     the chunks of the values it is still parsing, not every page's chunk. Every chunk a
     `NeedData` it returned named is pinned until it ends or that rule unpins it. A supply
     evicts the least recently read unpinned chunks first, and never a pinned one. The named
     chunks always fit beside the pinned ones (the next rule). A chunk the host supplies
     unasked (fetch-ahead) that can't fit without evicting a pinned chunk is refused with
     `NoRoom` and the store is unchanged: the cap is never passed, and the host may supply it
     again after the operation ends.
   - **An operation whose pins don't fit is `LimitExceeded`, in every run.** The run with
     every byte held keeps the same pins by the same rule. A starved run makes the same reads
     in the same order up to its `NeedData` (a cached result is never read again, and an
     uncached one is read from the same bytes), so its pins plus the named chunks are the pins
     the run with every byte held has after the same read. When they, as `CHUNK`s, would
     exceed `max_resident_file_bytes`, the operation returns
     `LimitExceeded("resident file bytes")`: in a starved run, as soon as a `NeedData` would
     name chunks that don't fit beside the pinned ones; in a run with every byte held, at the
     read that would pin past the cap. So the outcome depends on the file and the limits,
     never on arrival, and no run loops: a 100 MB image stream under the 64 MiB default is
     refused, in every run, instead of evicting its own first chunk forever, and so is a page
     whose uncached content streams add up to more, while a 300 MB file whose cached page
     objects are spread over every chunk opens.
   - Reads take `&self` and supply takes `&mut self`, so the borrow checker ensures that no
     chunk is evicted while a read borrows it. A read across a chunk boundary is copied into a
     buffer charged through `jpdf-mem` (at most the resident cap, by the rule above). A read
     within one chunk borrows it.
7. **The rebuild scan is the one resumable reader.** The scan of ADR 0040 reads the whole file
   forward. If it reran from its start, it would cost quadratic time and could never finish on
   a file larger than the resident cap. Instead it keeps its state (its position, the entries
   and trailers found, and its work count) in the document between supplies, and continues
   from its last committed position: the point after the last value it finished, where
   ADR 0040 resumes. When a run ends in `NeedData` in the middle of a value, the work count is
   set back to its value at that committed position, so the value's bytes are charged once,
   when it finishes. For point 4, the scan's state counts as a cache: each value it commits
   adds its bytes lexed and objects counted to the kept tally, so a run ending in `NeedData`
   keeps the charges of the values it committed and takes back only those of the value it
   was in. The scan pins only the chunks from its committed position on (chunks
   behind it may be evicted), and its reads are outside the pins of the operation that started
   it: when `open` falls back to the rebuild, its pins are released as the scan starts, and
   while the scan is in progress a rerun of `open` goes straight to the scan (the document
   holds the scan's state and the decision to rebuild), reading nothing before it; after the
   scan, `open` pins as point 6 says. In the run with every byte held the same holds. So the
   "operation" of point 6 is, for the scan, one value: a value whose chunks exceed the
   resident cap is `LimitExceeded` in every run. Its `NeedData` names the next chunks forward,
   at most `REBUILD_BATCH = 16` and at most the resident cap in chunks minus the chunks it
   holds pinned (at least one; when not even one fits, the value is `LimitExceeded` by the
   rule above), so a batch never evicts itself. Its result obeys
   point 4: it is the same as the scan of the whole file.
8. **The declared length and the bytes are untrusted, and the bytes must not change.**
   - The host declares the length once, at open. A length over `max_file_size` is
     `LimitExceeded`, and the lexing budget is sized from the declared length.
   - The store keeps a SHA-256 digest of each chunk the first time it is supplied, computed
     with the `Hasher` backend (`OwnCrypto` in crates/jpdf-backends/src/crypto.rs, ADR 0016).
     `jpdf-syntax` depends only on `jpdf-mem` and `jpdf-traits`, so `jpdf-engine` passes its
     `Hasher` to `FileBytes` at open, through the `jpdf-traits` trait (task 9).
   - Re-supplying an evicted chunk with different bytes is `SourceChanged`. The document is
     then poisoned (PLAN §2.1), because objects parsed earlier may not match the new bytes.
   - A remote file that changes between requests is caught there in the end. The native
     layer must also detect it earlier, with `ETag`/`If-Range` (Requirements on future
     callers).
9. **The engine never fetches.** `jpdf-engine` returns `NeedData` to its caller. The command
   protocol (M4) carries it as a response listing the chunk ranges, and the host answers with
   `SupplyData` commands, then repeats the command. The engine keeps PLAN §2.1's rule: it
   touches neither the file system nor the network.
   - `jpdf-cli` answers from the file it opened.
   - The web Worker answers from `File.slice`.
   - The macOS app answers from its file handle over XPC; the helper has no file entitlement.
   - A future remote source answers from HTTP range requests.

   A small file may be supplied whole at open (all chunks in one call), which keeps today's
   behavior and tests, except point 6's refusal of an operation whose chunks exceed the
   resident cap.
10. **Linearization only decides what to fetch, never what a file contains.** The
    linearization dictionary and hint tables (ISO 32000-2 Annex F) may decide which chunks are
    requested first. A first-page view is allowed only when that dictionary's `/L` equals the
    declared length, meaning no update was appended (Annex F). In that view, the first-page
    section's cross-reference resolves page 1's objects. The view is part of `open`, not an
    operation of its own: while `open` returns `NeedData` for the chain past the first-page
    section, its response may also carry the view, read under `open`'s `begin`, so no other
    `begin` interrupts `open` and point 5 bounds it. The view's chunks are not `open`'s pins:
    they are pinned only while the view is read, and when they don't fit beside `open`'s pins
    no view is returned, so the view never changes `open`'s pins or its point 6 count. Its
    result is **provisional**: a distinct result kind the caller can tell apart, outside the
    invariant, never cached as the page's result and never compared with a final one. The
    view writes no document state: the objects, object-stream tables and spans (the overlap
    map of crates/jpdf-syntax/src/xref.rs) it reads go into a cache of its own, and it charges
    a `LexBudget` of its own (bytes lexed, objects, the noted tolerances that
    `XrefDocument::recovery` reports) and a retained-bytes charge of its own, sized as the
    document's, all dropped when the full chain has been read. So nothing it parsed, noted or
    charged through the first-page cross-reference reaches a final result, `Recovery` or a
    document limit. Once the full chain has been read, the final result replaces it (a page
    whose objects resolve differently, or whose file the full chain sends to the rebuild with
    `Recovery`, is re-rendered), and that final result obeys the invariant. A hint table never
    supplies an object's offset that the cross-reference doesn't also give. A broken hint
    table changes only the fetch order, never a final result.

## The invariant
For any file F and any sequence of supplies, reruns and evictions that ends with every
operation returning something other than `NeedData`, each operation's final result (every
result but point 10's provisional first-page view) equals its result on F with every chunk
held, under the same limits (the resident cap then counts the chunks the operation reads, as
point 6 says). Every `NeedData` names at least one chunk not held when it was
returned. No code outside `FileBytes` reads the file's bytes.

## Enforcement
1. **Types.**
   - `XrefDocument` owns `FileBytes` and has no `&[u8]` of the file, so no reader can index the
     file except through `FileBytes::read`.
   - `NeedData` is a variant of `SyntaxError` that every `?` passes on.
   - `supply` takes `&mut self` while reads take `&self`, so eviction can't happen during a read.
   - `XrefDocument::stream_data` returns `Result<FileSlice, SyntaxError>`: a borrowed chunk or
     a charged copy, whose lifetime is tied to `&self`, not to the document, or `NeedData`
     (or `LimitExceeded`, point 6). A stream range past the declared length keeps today's
     reading (`unwrap_or_default`: empty data), never a `NeedData` for chunks that don't exist.

   What types cannot express: catching `NeedData` and trying something else. Enforcement 2
   and 3 check that, and reviewers (4) check what those miss.
2. **A lint:** `cargo xtask` fails, in `jpdf-syntax` and `jpdf-engine`, on
   - a `match` or `if let` arm that names `SyntaxError::NeedData` and does anything but return
     it unchanged (`Err(SyntaxError::NeedData(c)) => return Err(SyntaxError::NeedData(c))`, as
     `read_xref_stm` in crates/jpdf-syntax/src/xref.rs passes `LimitExceeded` on today),
     except in `jpdf-syntax`'s rebuild scan and in `jpdf-engine`'s supply loop;
   - a catch-all error arm (`Err(_)`, or `Err(e)` not returned unchanged) in a `match` with no
     earlier arm that returns `NeedData` unchanged, such as `read_xref_stm`'s `Err(_)` arm,
     which would turn a missing `/XRefStm` chunk into `XRefStmIgnored`.

   Test code (`#[cfg(test)]` modules and test files) is outside it. It reads syntax, not
   types, so it can't tell a `Result<_, SyntaxError>` from another
   error type. A site whose error is not a `SyntaxError` goes on the lint's allow list, by
   file and function, with that type as its reason; the list starts with today's three, each
   a `try_from` whose error is `TryFromIntError` (crates/jpdf-syntax/src/xref.rs:
   `Entry::compressed`, the `/XRefStm` offset in `XrefDocument::read`, the offset in
   `parse_section`). Rewriting a site to a combinator to get past the lint is what reviewers
   check (P27). It is an unprotected `xtask` lint, so no proposal is needed; see also "What
   broken implementations still pass".
3. **A measurement: the starved-source harness.** It runs every `jpdf-syntax` and
   `jpdf-engine` test fixture, the fuzz seeds, and the `smoke` corpus as follows:
   - It opens each file with an empty store, a resident cap of 4 chunks, and the chunks
     supplied in a seeded random order (forward, backward and shuffled seeds).
   - It supplies only what each `NeedData` names, and compares every result with the run with
     every chunk held under the same limits (an operation that point 6 refuses at 4 chunks is
     refused in both).
   - It runs each file a second time with the resident cap set to the chunks of the file's
     largest operation (measured on the run with every chunk held), so reads over many chunks
     are compared on their results, not only on point 6's refusal.
   - It fails on a difference, on a `NeedData` that names no missing chunk, or on more reruns
     of one operation than its run with every chunk held makes reads (point 5).

   It runs in CI with the project tests (`cargo xtask ci linux`), and the fuzz project gets a
   target that drives it from fuzz input.
4. **Reviewer vigilance:** P27 (docs/PRINCIPLES.md) is for what the lint and the harness don't
   see: a reader that asks for far more than it needs.

## Verification
- The starved-source harness checks points 2 to 7 over every fixture. It is checked itself by
  a test that breaks a reader on purpose: a reader that maps `NeedData` to `Malformed` must
  make the harness fail on at least one fixture.
- A known-answer test for point 8: re-supplying a changed chunk after eviction poisons the
  document.
- Exact-boundary tests (at the limit passes, one past fails) for every limit and refusal the
  design adds:
  - the declared length at `max_file_size` opens, one byte more is `LimitExceeded`;
  - a supply at the last chunk index is taken, at the chunk count is refused, and an index
    whose `index × CHUNK` would overflow `usize` (wasm32: 65,536) is refused without
    overflow; a chunk of exactly `CHUNK` bytes (the last chunk: exactly the remainder) is
    taken, one byte shorter or longer is refused;
  - `max_resident_file_bytes`: held chunks at the cap evict nothing, one chunk past evicts the
    least recently read unpinned chunk and never a pinned one; an operation whose pins fill
    the cap exactly finishes, one chunk more is `LimitExceeded` in the starved run and in the
    run with every chunk held alike;
  - P1 clamps `max_resident_file_bytes` like every other field (the `all_fields` tests in
    crates/jpdf-traits/src/limits.rs);
  - a supply of a chunk already held is `NoProgress`, and the store is unchanged after it;
  - at a 4-chunk cap with 3 chunks pinned and 1 named, the named chunk is taken and an unasked
    one is `NoRoom` with the store unchanged; with one unpinned chunk held, an unasked chunk
    evicts it;
  - a page whose two content streams each fit the cap and together fill it exactly renders in
    every run; with one chunk more in all, it is `LimitExceeded` in the starved run and in the
    run with every chunk held alike, and the starved run ends (point 3's operation unit);
  - with room for exactly 16 chunks beside the ones it pins, the rebuild scan's `NeedData`
    names 16; with room for 15, it names 15.
- Per-run charges (point 4): a fixture whose whole-file run ends exactly at the lexing budget,
  and one exactly at `max_objects_per_document`, each starved so that a parse ends in
  `NeedData` mid-object after the run resolved an object too large to cache, must give the
  whole-file result, not `LimitExceeded`.
- The first-page view (point 10): a linearized fixture whose first-page cross-reference and
  main cross-reference give one object different offsets (the first-page copy with a name
  escape, a noted tolerance) must give the final results and `Recovery` of the run with every
  chunk held, with no overlap error; and one whose run with every chunk held ends exactly at
  the lexing budget must not become `LimitExceeded` after its first-page view.
- Pins (point 6): `open` of a fixture whose cached page objects lie in more chunks than the
  cap holds, at a 4-chunk cap, opens in the starved run and in the run with every chunk held
  alike; and a rebuild fixture whose `open` holds pins when the scan starts gets the scan's
  16/15 batch boundary of the boundary tests above.
- Rebuild charges (point 7): a rebuild fixture whose run with every chunk held ends exactly at
  `max_objects_per_document`, and one with one object more, starved so that its runs stop
  between committed values, give the results of the run with every chunk held.
- Rebuild resumption: a starved run of the rebuild fixtures with a 4-chunk cap must finish
  with fewer than 2 × chunks supplies, and its result must equal the whole-file run; a fixture
  whose whole-file scan ends exactly at the scan's work bound, starved so that a run stops in
  the middle of a value, must give the same result (point 7's work count).

**What broken implementations still pass:**
- A reader whose first `NeedData` asks for every chunk of the file. The results are correct,
  but J-RD-26's "no byte past the first-page section" fails. The harness doesn't measure that;
  J-RD-26's engine read log and the bench do (M4).
- A store that keeps digests but never compares them on re-supply. The point 8 known-answer
  test catches that one. A remote file that changed before its first read of a given chunk is
  not caught by the digest at all. Only `If-Range` in the native layer catches it, and only
  the E2E tests of the remote-source journey check that.
- A reader that swallows `NeedData` without a `match` arm: `.ok()`, `.is_err()`,
  `.unwrap_or_default()`, `.map_err(..)` or another combinator on a `Result` whose error is a
  `SyntaxError`. The lint reads syntax and doesn't see it; the harness catches it only when a
  fixture, starved, reaches that call with a chunk missing, so a path no fixture reaches
  passes until reviewers (P27) or a fuzz run find it.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #1048 | kept: the design issue, closed by this ADR's PR | — |
| #1031 | kept, with Requirements on future callers point 1 | Written now; its scan must take point 7's resumable form. If it merges first, task 10 converts it |
| #1032 | kept, with Requirements on future callers point 1 | Wires the scan into the chain read; the chain read's `NeedData` passes through it |
| #999 | kept | A repair case: no new byte access beyond the reader's |
| #578 | kept | As #999 |
| #1037 | kept, with Requirements on future callers point 2 | Decodes object-stream data that will come from a `FileSlice` |
| #581 | kept, with Requirements on future callers point 2 | As #1037, for streams and strings |
| J-RD-26 | kept (journey, M4) | This ADR is the reader side of it; the first-page view is task 12 |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | `jpdf-syntax`: `FileBytes` (chunks, declared length, `read`, `supply` with the checked index and length checks of point 6, `NeedData`, `NoProgress`) and its unit tests and the boundary tests of its own checks (Verification: declared length, index, chunk length, `NoProgress`). No reader uses it yet. Estimate: about 350 lines of code, so 700 with tests. | #1048 |
| 2 | The fuzz target on the store alone (target, `jpdf-testgen` template and seeds, the xtask seed list, the nightly time budget). Estimate: about 300 lines. | task 1 |
| 3 | `jpdf-syntax` reader, part 1 of 2: the lexer and the parser's source read through `FileBytes` (the lexer's `data: &'a [u8]` and the `Keyword(&'a [u8])` it borrows become owned or chunk-borrowed tokens); `XrefDocument` owns `FileBytes` and loses `'a`; `begin` and `end` (point 3) and the snapshot, kept tally and restore of `used` and `objects` (point 4). Estimate: about 600 changed lines of crates/jpdf-syntax/src/lexer.rs and xref.rs plus 400 of tests, about 1,000 added. The session sizes it again before claiming and splits it further if it is over 1,500. | task 1 |
| 4 | `jpdf-syntax` reader, part 2 of 2: the chain read, the object-stream reader and `stream_data` (`Result<FileSlice, SyntaxError>`) pass `NeedData` on (`read_xref_stm`'s catch-all arm among them); `jpdf-engine::Document::open` takes a `FileBytes`; `jpdf-cli` supplies the file whole. Every existing test passes unchanged in meaning. Estimate: about 1,000 added. | task 3 |
| 5 | The starved-source harness (Enforcement 3) and its self-test (Verification). Estimate: about 500 lines of code, 1,000 with tests. | task 4 |
| 6 | The `cargo xtask` lint (Enforcement 2), its spec section and its tests. Estimate: about 300 lines of code, 700 in all. | task 4 |
| 7 | The fuzz target that drives the harness from fuzz input (as task 2's parts). Estimate: about 300 lines. | task 5 |
| 8 | The resident cap, pinning and eviction (`Limits::max_resident_file_bytes`, the `jpdf-mem` charge, point 6's `LimitExceeded`), and P8's derivation: `MemoryBudget::file` (crates/jpdf-syntax/src/budget.rs) counts `max_resident_file_bytes` for the chunks plus the same again for a cross-chunk copy (at most the cap, point 6) plus the digest table (32 bytes per chunk), instead of `max_file_size`. Estimate: about 1,000 added. | task 11 (so `jpdf-cli` answers `NeedData` before a cap can evict what it supplied) |
| 9 | The per-chunk digests, `SourceChanged` and poisoning (point 8), with `jpdf-engine` passing its `Hasher` to `FileBytes`. Estimate: about 600 added. | task 8 |
| 10 | The rebuild scan's resumable form (point 7: committed position, work count set back, batch capped by the resident cap, reads outside the enclosing operation's pins), or its conversion if #1031 merged before task 3. Estimate: about 1,000 added. | task 8 |
| 11 | `jpdf-engine` supply loop (`begin` and `end` around each operation, point 3) and `jpdf-cli` answering `NeedData` from its file by ranges, with an engine read log (the one J-RD-26 names). Estimate: about 800 added. | task 5 |
| 12 | Linearized first-page view (point 10). M4, with J-RD-26. | task 11 |

The command protocol's `NeedData` and `SupplyData` messages are not a task here: they land with
the protocol itself (M4), under Requirements on future callers point 3.

Each task issue carries `Designed in: #1048` and `Depends on:` lines
(ops/tick/design-technical.md step 5).

## What reviewers check against
P27, added to docs/PRINCIPLES.md by this ADR. Its text is there and is not repeated here,
so the two can't drift: the invariant above, enforced by Enforcement 1 to 3 (tasks 3 to 6)
and by reviewers for what those don't see.

## Requirements on future callers
1. **The rebuild scan (#1031, #1032)** keeps its state between calls as point 7 says: its
   position, what it found and its work count live in a value the document holds, and it
   continues from that position after a supply. If #1031 lands before task 3, it is written
   as a step function over a position with an input slice, so that task 10 only swaps the
   input.
2. **Every decoder of stream data** (filters #1037, decryption #581, later the content
   interpreter and image decoders) takes the stream's bytes as one input read through
   `stream_data`. It never reads further file bytes by offset, so a stream's `NeedData`
   happens once, before decoding starts.
3. **The command protocol (M4)** returns `NeedData` as a response that lists chunk ranges
   (start, length) by document handle. `SupplyData` carries one chunk per command, and the
   engine validates it as point 6 says. A cancelled job (`JobId`) drops a pending `NeedData`,
   and its chunks are never requested again for that job. The host finishes or cancels one
   operation on a document before it begins another (point 3).
4. **The native layers.**
   - They declare the length they actually know: `File.size` on web, the file handle's size
     on macOS, `Content-Length` of a validated 206 response for a remote file.
   - For a remote source, they send `If-Range` with the first response's `ETag` (or
     `Last-Modified`) on every later request. They treat a 200 response to a range request
     as "the file changed or ranges are unsupported", and handle it by downloading the whole
     file under `max_file_size` or by refusing, never by supplying parts of the 200 body as
     chunks.
   - They never parse the bytes (CONSTITUTION 6).
5. **Opening a PDF from a URL in the web app** needs its own design: the CSP `connect-src`
   change in apps/web/csp.ts (ADR 0002), the CORS limits of a static app with no backend
   (R11), and the privacy of range requests. It gets its own issue and journey. This ADR only
   makes it possible.

## Consequences
- **Easier:**
  - J-RD-26 gets its reader. The memory target becomes reachable: resident file bytes are
    capped, and the object cache is already capped by `max_retained_bytes_per_document`.
  - Every platform, the CLI included, uses one input path, so the starved-source harness
    tests the same code the apps run.
  - Remote files become a native-layer feature, not an engine change.
- **Harder:**
  - Every reader must pass `NeedData` on and must not keep per-run state outside what point
    4 restores.
  - Tasks 3 and 4 touch most of `jpdf-syntax` once.
  - Point 6 refuses files that open today: one operation that reads more than
    `max_resident_file_bytes` (64 MiB by default), such as a page with a 100 MB image stream
    or with content streams that add up to more, is `LimitExceeded("resident file bytes")`,
    though the file is within `max_file_size` and the decode limits. No caller can raise the
    cap past its default (P1), so reading such files needs a change of the default.
  - A rerun repeats parsing that had not reached the cache. The rebuild scan is spared by
    point 7, and other operations are bounded by point 5's progress rule (at most one rerun
    per read the operation makes). The bench measures
    the cost for files supplied whole (expected near zero: one rerun-free pass).
- **Not covered:**
  - This ADR does not make the reader fast on a slow network. Fetch-ahead policy (how many
    chunks to request beyond those named) belongs to the native layer and the first-page
    view (task 12).
  - A host that supplies wrong bytes on first supply is not detected. Those are just a
    hostile file, which the reader already handles.
  - It does not decide opening from a URL (Requirements on future callers point 5).
