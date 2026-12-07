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
   rerun only redoes the work after the last cached result. There is one exception, the
   rebuild scan (point 7).
4. **The result never depends on how the bytes arrived.** The same file gives the same result
   for every operation (objects, errors, `Recovery`, `retained_bytes` after the final run)
   whatever chunks were supplied up front, in what order, and how many reruns it took.
   Budgets that are charged per run (the lexing budget, `max_objects_per_parse`) are restored
   when a run ends in `NeedData`, as `XrefDocument::resolve` already restores the lexing budget
   on a failed parse. Counts that grow across runs can then never turn a successful read into
   `LimitExceeded`.
5. **Each `NeedData` makes progress.** A `NeedData` names only chunks not held at the time it
   is returned, and at least one of them. A supply that would add no chunk to the store is
   refused with `NoProgress`. So the number of reruns is bounded by the file's chunk count,
   times the evictions of point 6.
6. **What stays in memory is bounded, and only `supply` evicts.**
   `FileBytes::supply(&mut self, chunk, bytes)` is the only way bytes enter the store. It
   checks that the chunk index is within the declared length, and that the length is exactly
   `CHUNK` (or the exact remainder for the last chunk). Held chunks are charged through
   `jpdf-mem` against a new `Limits::max_resident_file_bytes` (default 64 MiB; P1 clamps it
   like every other field). When a supply would exceed it, the least recently read chunks are
   evicted first. Reads take `&self` and supply takes `&mut self`, so the borrow checker
   ensures that no chunk is evicted while an operation is reading it. A read across a chunk
   boundary is copied into a buffer charged through `jpdf-mem`. A read within one chunk
   borrows it.
7. **The rebuild scan is the one resumable reader.** The scan of ADR 0040 reads the whole file
   forward. If it reran from its start, it would cost quadratic time and could never finish on
   a file larger than the resident cap. Instead it keeps its state (its position, the entries
   and trailers found, and its work count) in the document between supplies, and continues
   from that position. Its `NeedData` names the next chunks forward, up to a batch of
   `REBUILD_BATCH = 16` chunks. Chunks behind its position may be evicted. Its result obeys
   point 4: it is the same as the scan of the whole file.
8. **The declared length and the bytes are untrusted, and the bytes must not change.**
   - The host declares the length once, at open. A length over `max_file_size` is
     `LimitExceeded`, and the lexing budget is sized from the declared length.
   - The store keeps a SHA-256 digest of each chunk the first time it is supplied, computed
     with the `Hasher` backend (`jpdf-crypt`'s implementation, ADR 0016).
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
   behavior and tests.
10. **Linearization only decides what to fetch, never what a file contains.** The
    linearization dictionary and hint tables (ISO 32000-2 Annex F) may decide which chunks are
    requested first. A first-page view is allowed only when that dictionary's `/L` equals the
    declared length, meaning no update was appended (Annex F). In that view, the first-page
    section's cross-reference resolves page 1's objects. Once the full chain has been read, it
    replaces that view, and a page whose objects resolve differently is re-rendered. A hint
    table never supplies an object's offset that the cross-reference doesn't also give. A
    broken hint table changes only the fetch order, never a result.

## The invariant
For any file F and any sequence of supplies, reruns and evictions that ends with every
operation returning something other than `NeedData`, each operation's result equals its result
on F supplied whole at open. Every `NeedData` names at least one chunk not held when it was
returned. No code outside `FileBytes` reads the file's bytes.

## Enforcement
1. **Types.**
   - `XrefDocument` owns `FileBytes` and has no `&[u8]` of the file, so no reader can index the
     file except through `FileBytes::read`.
   - `NeedData` is a variant of `SyntaxError` that every `?` passes on.
   - `supply` takes `&mut self` while reads take `&self`, so eviction can't happen during a read.
   - `XrefDocument::stream_data` returns a `FileSlice`, a borrowed chunk or a charged copy,
     whose lifetime is tied to `&self`, not to the document.

   What types cannot express: catching `NeedData` and trying something else. That is checked
   at level 4.
2. **A lint:** `cargo xtask` fails on a `match` or `if let` arm that names
   `SyntaxError::NeedData` anywhere except in `jpdf-syntax`'s rebuild scan and in
   `jpdf-engine`'s supply loop (an unprotected `xtask` lint, so no proposal is needed).
3. **A measurement: the starved-source harness.** It runs every `jpdf-syntax` and
   `jpdf-engine` test fixture, the fuzz seeds, and the `smoke` corpus as follows:
   - It opens each file with an empty store, a resident cap of 4 chunks, and the chunks
     supplied in a seeded random order (forward, backward and shuffled seeds).
   - It supplies only what each `NeedData` names, and compares every result with the
     whole-file run.
   - It fails on a difference, on a `NeedData` that names no missing chunk, or on more reruns
     than `chunks × (evictions + 1)`.

   It runs in CI with the project tests (`cargo xtask ci linux`), and the fuzz project gets a
   target that drives it from fuzz input.
4. **Reviewer vigilance:** P27 (docs/PRINCIPLES.md) is for what the lint and the harness don't
   see: a reader that asks for far more than it needs.

## Verification
- The starved-source harness checks points 2 to 7 over every fixture. It is checked itself by
  a test that breaks a reader on purpose: a reader that maps `NeedData` to `Malformed` must
  make the harness fail on at least one fixture.
- A known-answer test for point 8: re-supplying a changed chunk after eviction poisons the
  document, and a supply of a wrong length or out of range is refused.
- Rebuild resumption: a starved run of the rebuild fixtures with a 4-chunk cap must finish
  with fewer than 2 × chunks supplies, and its result must equal the whole-file run.

**What broken implementations still pass:**
- A reader whose first `NeedData` asks for every chunk of the file. The results are correct,
  but J-RD-26's "no byte past the first-page section" fails. The harness doesn't measure that;
  J-RD-26's engine read log and the bench do (M4).
- A store that keeps digests but never compares them on re-supply. The point 8 known-answer
  test catches that one. A remote file that changed before its first read of a given chunk is
  not caught by the digest at all. Only `If-Range` in the native layer catches it, and only
  the E2E tests of the remote-source journey check that.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #1048 | kept: the design issue, closed by this ADR's PR | — |
| #1031 | kept, with Requirements on future callers point 1 | Written now; its scan must take point 7's resumable form. If it merges first, task 4 converts it |
| #1032 | kept, with Requirements on future callers point 1 | Wires the scan into the chain read; the chain read's `NeedData` passes through it |
| #999 | kept | A repair case: no new byte access beyond the reader's |
| #578 | kept | As #999 |
| #1037 | kept, with Requirements on future callers point 2 | Decodes object-stream data that will come from a `FileSlice` |
| #581 | kept, with Requirements on future callers point 2 | As #1037, for streams and strings |
| J-RD-26 | kept (journey, M4) | This ADR is the reader side of it; the first-page view is task 6 |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | `jpdf-syntax`: `FileBytes` (chunks, declared length, `read`, `supply` with the length and range checks, `NeedData`, `NoProgress`), unit tests and a fuzz target on the store alone. No reader uses it yet. | #1048 |
| 2 | `jpdf-syntax`: `XrefDocument` owns `FileBytes` and loses `'a`; the lexer, chain read, object-stream reader and `stream_data` read through it (`FileSlice`); per-run budgets restored on `NeedData` (point 4); `jpdf-engine::Document::open` takes a `FileBytes`; `jpdf-cli` supplies the file whole. Every existing test passes unchanged in meaning. | task 1 |
| 3 | The starved-source harness (Enforcement 3), its self-test, its fuzz target, and the `cargo xtask` lint (Enforcement 2). | task 2 |
| 4 | The resident cap and eviction (`Limits::max_resident_file_bytes`, the `jpdf-mem` charge), the per-chunk digests and `SourceChanged` (point 8), and the rebuild scan's resumable form (point 7) if #1031 merged before task 2. | task 3 |
| 5 | `jpdf-engine` supply loop and `jpdf-cli` answering `NeedData` from its file by ranges, with an engine read log (the one J-RD-26 names). | task 3 |
| 6 | Linearized first-page view (point 10). M4, with J-RD-26. | task 5 |

The command protocol's `NeedData` and `SupplyData` messages are not a task here: they land with
the protocol itself (M4), under Requirements on future callers point 3.

Each task issue carries `Designed in: #1048` and `Depends on:` lines
(ops/tick/design-technical.md step 5).

## What reviewers check against
P27, added to docs/PRINCIPLES.md by this ADR:

> **P27. The reader reads only through `FileBytes`, passes `NeedData` on, and gives one result
> however the bytes arrive.**
> - **Invariant:** ADR 0042's invariant.
> - **Decided in:** ADR 0042.
> - **Enforced by:** types (`XrefDocument` owns `FileBytes`), the `cargo xtask` lint on
>   `NeedData` arms, and the starved-source harness (ADR 0042 tasks 2 and 3); reviewer
>   vigilance for what they don't see.
> - **Reviewers check:** no reader holds or builds a `&[u8]` or `Vec<u8>` of the whole file;
>   no code catches `NeedData` outside the rebuild scan and the engine's supply loop; a new
>   per-run count is restored when a run ends in `NeedData`; a `NeedData` names only the
>   chunks of the range being read (or, for the rebuild scan, its next batch), never the whole
>   file; linearization data decides only fetch order.
> - **Paths:** `crates/jpdf-syntax/`, `crates/jpdf-engine/`, `tools/jpdf-cli/`,
>   `bindings/`, `specs/core/`.

## Requirements on future callers
1. **The rebuild scan (#1031, #1032)** keeps its state between calls as point 7 says: its
   position, what it found and its work count live in a value the document holds, and it
   continues from that position after a supply. If #1031 lands before task 2, it is written
   as a step function over a position with an input slice, so that task 4 only swaps the
   input.
2. **Every decoder of stream data** (filters #1037, decryption #581, later the content
   interpreter and image decoders) takes the stream's bytes as one input read through
   `stream_data`. It never reads further file bytes by offset, so a stream's `NeedData`
   happens once, before decoding starts.
3. **The command protocol (M4)** returns `NeedData` as a response that lists chunk ranges
   (start, length) by document handle. `SupplyData` carries one chunk per command, and the
   engine validates it as point 6 says. A cancelled job (`JobId`) drops a pending `NeedData`,
   and its chunks are never requested again for that job.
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
  - Task 2 touches most of `jpdf-syntax` once.
  - A rerun repeats parsing that had not reached the cache. The rebuild scan is spared by
    point 7, and other operations are bounded by point 5's progress rule. The bench measures
    the cost for files supplied whole (expected near zero: one rerun-free pass).
- **Not covered:**
  - This ADR does not make the reader fast on a slow network. Fetch-ahead policy (how many
    chunks to request beyond those named) belongs to the native layer and the first-page
    view (task 6).
  - A host that supplies wrong bytes on first supply is not detected. Those are just a
    hostile file, which the reader already handles.
  - It does not decide opening from a URL (Requirements on future callers point 5).
