# 45. A reader run that stops for missing bytes keeps only what a resumable reader committed, so no read needs the whole file in memory

Status: proposed (design issue #1066; escalated from #1048 / PR #1049, which proposed ADR 0042
and reached the review cap; ADR 0042 never merged and this ADR takes its place). Constrains the
product (`jpdf-syntax`'s reader input and state, `jpdf-cos`'s page tree walk, `jpdf-engine`'s
open, the command protocol and the native layers that answer it). A design ADR merges 24 hours
after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step
5). The owner's `/approve` ends the window early.

## The problem class
PLAN §5 lists "progressive loading of web-optimized files; byte-range requests" and promises
peak memory "never proportional to file size for linearized reading". Journey J-RD-26 (M4,
specs/journeys/reader.md) opens a linearized 2,000-page, 300 MB fixture, renders page 1
"before any byte past that section is read (engine read log)", and checks that peak engine
memory does not grow with file size.

The reader built so far takes the whole file:
- `jpdf_engine::Document::open(bytes: &[u8], limits)` (crates/jpdf-engine/src/lib.rs).
- `XrefDocument<'a>` holds `data: &'a [u8]` (crates/jpdf-syntax/src/xref.rs);
  `LexBudget::new(data.len(), limits)` sizes the lexing budget from it.
- `XrefDocument::stream_data` returns `&'a [u8]`, a slice of the whole file; the object-stream
  reader (crates/jpdf-syntax/src/objstm.rs) and the stream length read work on such slices.

The M1 readers in flight or queued are all written against that input: the rebuild scan
(#1031, #1032, ADR 0040), its repair cases (#999, #578), object streams with filters and
encryption (#1037), and decryption of strings and streams (#581).

Design issue #1048 proposed ADR 0042 in PR #1049: the document owns a chunked byte store, a read
of a missing byte returns `NeedData`, the host supplies the chunks and reruns the operation, and
the result never depends on how the bytes arrived. Its ledger (rounds 1 to 4 and the final
check, linked from the `escalated to design: PR #1049` comment on #1048) shows the class this ADR
answers: **a run that stops for missing bytes writes state, and each rule that said which state
it keeps was incomplete.**

## Why point fixes don't converge
ADR 0042 let a run that ends in `NeedData` keep the work it put in a cache and take back the
rest, piece by piece:
- Round 1 (R1.3) and round 2 (R2.2): the lexing budget's `used` and `objects` were charged again
  on every rerun; the fix took back the charges of uncached work.
- Round 3 (R3.2): the first-page view wrote noted tolerances and charges into the document's
  `LexBudget`; the fix gave the view a budget of its own (which round 4's R4.5 then found
  missing from P8's memory derivation, #1056).
- Round 3 (R3.4): the tally counted nested cached work twice; the fix made charges exclusive.
- Round 4 (R4.1, blocker): the scan's committed values lost their charges; the fix tallied them.
- The final check: R4.1 still open (the run that decides to rebuild loses the chain read's
  charges, because the decision is kept but its cost is not), and R5.1 (an object-stream table
  that `XrefDocument::compressed` takes back out of the cache stays tallied).

Each fix listed one more kind of state. The document has more (the object cache, the
object-stream tables, the spans of crates/jpdf-syntax/src/xref.rs, `retained`, `noted`, the
sections read, the rebuild decision, the scan's position), and a reader written later adds its
own. The pins and the operation unit drew the same pattern (R1.1, R2.1, R3.1, R3.3, R4.2, R4.3,
R5.2, R5.3): pins were kept per value, so the scan, the page tree walk, the first-page view and
an interleaved operation each needed their own exception.

The missing decision is **one rule for all state a run writes**, not a list of what it keeps,
and **where a rerun may resume**.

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
3. **An operation is one engine call, run until it ends.** An operation is one `jpdf-engine`
   call the host makes (`open`, a page's content read, a `resolve` the host asks for). The
   engine brackets it: `XrefDocument::begin(op)` before its first run, `end()` once a run
   returns something other than `NeedData`, `cancel()` when the host drops it. A run that
   returns `NeedData` is followed, after the host supplies chunks, by a rerun of the same
   operation. A document has one operation in progress at a time: `begin` with another `op`
   while one is in progress cancels it first (point 5), so the host finishes or cancels one
   operation before it begins another (Requirements on future callers point 3).
   `XrefDocument` holds the `FileBytes` and the current view of the file: the cross-reference
   entries and trailer `open` read, or, once `open` decides to rebuild, the rebuilt ones (ADR
   0021 points 2 and 5, P11).
4. **A run that ends in `NeedData` leaves the document as it was at its last commit point.**
   All state a run can write lives in one value, `DocState`, which `XrefDocument` owns: every
   cache (objects, object-stream tables, cross-reference sections), the spans, `retained`, the
   lexing budget's `used`, `objects` and `noted`, `Recovery`, the rebuild decision and every
   resumable reader's continuation (point 6). Every other field of `XrefDocument` is set when
   its view is built and never written again, except the chunk store's chunks, pins and recency
   (point 8), which no restore touches. When a run ends in `NeedData`, `DocState`
   is put back to what it was at the operation's last commit point: the operation's `begin`, or
   the last commit point a resumable reader made in it (point 6). Nothing else is kept; the chunk
   store alone keeps what was supplied. So a rerun repeats exactly the work since that point and
   charges it once, whatever kind of state the work wrote: this rule has no list of kinds.
   The engine restores `DocState` from an undo log of the writes made since the last commit
   point, charged through `jpdf-mem` and emptied at each commit point, at `end` and at
   `cancel`. It records net changes against the commit point, never operations: every
   counter's value at the commit point, once (a counter written per byte or token adds nothing
   to it), and, for each key of a map of `DocState` written since the commit point, once, at
   its first write, what the key held at the commit point: nothing (the key is removed on
   restore) or the value it held then (put back on restore). A key inserted and removed again
   since the commit point, however often (`XrefDocument::compressed` with `cache` unset takes
   its object-stream table back out), stays one entry that keeps no value. So the log holds at
   most one entry per distinct key, and the values it keeps are values the maps held at the
   commit point, already counted in `retained` then. The keys are object numbers, object-stream
   numbers and the offsets of entries the view lists (bounded by `max_xref_entries`), sections
   (`max_xref_sections`) and the walk's nodes (`max_pages`). Task 10 adds that term to P8's
   derivation. A run that ends otherwise
   (a value or another error) keeps its writes, as today: `LexBudget::restore`'s rule for a
   failed resolve is unchanged.
5. **A cancelled operation is a run that is never rerun.** `cancel` puts `DocState` back to
   its last commit point, as a run ending in `NeedData` does, and ends the operation. Only
   `open` has commit points (point 6), and a cancelled `open` leaves no document: the host
   drops it. Every other operation goes back to its `begin`, so it is as if it had never
   begun, and a host that interleaves operations gets the results of the operations it
   finished, in the order it finished them.
6. **Only a resumable reader has commit points, and a rerun resumes at the last one.** A
   resumable reader keeps its continuation in `DocState` and continues from it after a supply,
   instead of starting over. There are two:
   - **The rebuild scan** (ADR 0040), which reads the whole file forward: a commit point at the
     decision to rebuild and after each value the scan finishes, at the position where ADR 0040
     resumes. The decision builds the new view as ADR 0021 points 2 and 5 say: it drops the old
     view and every cache, span and walk continuation of it, keeps the counters with every
     charge the operation made up to it (P11's one lexing budget, carried over, so the failed
     chain read stays charged once) and the noted tolerances, and starts the scan; the old
     view's caches are never read again. After the scan, `open` reads the catalog and walks
     the page tree from the start on the rebuilt view, as ADR 0021 does.
   - **The page tree walk** (`jpdf_cos::flat_page_tree`, which `Document::open` runs), which
     resolves every page object: a commit point after each node it finishes. Its continuation
     is every value the walk holds from one node to the next: the pending kids, the set of
     nodes seen (the "page tree node appears twice" check, with its `PAGE_WALK_BYTES` charge),
     the root and `/Pages` references, the counts, the tolerances so far and the entries it
     reads before the loop and checks after it. Task 12 lists them from the code. They are
     plain values of `jpdf-syntax` types in a `DocState` field that `jpdf-cos` reads and writes
     through `XrefDocument` methods, so the walk keeps no state of its own between runs.

   A rerun of an operation with a commit point starts at its last commit point and runs nothing
   before it: `open` during a scan goes straight to the scan's position, and after the scan
   straight to the work after it. Every other reader reruns from the operation's start and
   finds in the caches what an earlier commit point kept. A new reader that reads more than
   `max_resident_file_bytes` in one operation must be made resumable in the same way, by an ADR
   that names its commit points.
7. **The result never depends on how the bytes arrived.** A run is deterministic: given the same
   `DocState` and the same bytes, it makes the same reads in the same order. A starved run and
   the run with every byte held start each segment (the reads between two commit points) from
   the same `DocState`, because point 4 puts a starved run back to it, and so they make the
   same reads, writes and charges in it, the starved one only stopping earlier. So every
   operation's result (objects, errors, `Recovery`, `retained_bytes`, the counts) equals the
   result with every chunk held, and each piece of work is charged once in the segment that
   finishes it.
   `max_objects_per_parse` counts per parse, as today.
8. **What stays in memory is bounded, and only `supply` evicts.**
   `FileBytes::supply(&mut self, chunk, bytes)` is the only way bytes enter the store. It checks
   the chunk index against the chunk count, `ceil(declared length / CHUNK)`, computed with
   checked arithmetic before any offset is (no `index × CHUNK` is formed for an index at or past
   the count, which a hostile host could make overflow `usize` on wasm32), and that the length
   is exactly `CHUNK` (or the exact remainder for the last chunk). Held chunks are charged
   through `jpdf-mem` against a new `Limits::max_resident_file_bytes` (default 64 MiB; P1 clamps
   it like every other field).
   - **The pins are the segment's chunks.** Every chunk the current segment has read is pinned
     until the segment ends (a commit point, `end` or `cancel`), and so is every chunk its
     latest `NeedData` named until the segment's reads pass it: a named chunk the next read
     skips (the scan skipping stream data by a usable `/Length`) is unpinned then. A supply
     evicts the least recently read unpinned chunks first and never a pinned one. The pins and
     the recency are the chunk store's own state, outside `DocState`, so no restore (point 4)
     drops them: a run that ends in `NeedData` keeps its segment's chunks pinned. A chunk the host supplies unasked (fetch-ahead) that can't fit without evicting a
     pinned chunk is refused with `NoRoom` and the store is unchanged.
   - **A segment whose chunks don't fit is `LimitExceeded`, in every run.** When the chunks a
     segment has read plus those its next read needs would exceed `max_resident_file_bytes` as
     `CHUNK`s, the operation returns `LimitExceeded("resident file bytes")`: in the run with
     every byte held at that read, and in a starved run at the `NeedData` that would name them
     (point 7: the segment's reads are the same in both). A 100 MB image stream under the 64 MiB
     default is refused in every run instead of evicting its own first chunk forever, and so is
     a page whose content streams add up to more. A 300 MB file whose page objects are spread
     over every chunk opens: the walk's segments are one node each.
   - **The rebuild scan's `NeedData`** names the next chunks forward from its read, at most
     `REBUILD_BATCH = 16` and at most the cap in chunks minus the chunks the segment has read
     (at least one; when not even one fits, the read needs a chunk past the cap, so the value is
     `LimitExceeded` by the rule above, in every run), so a batch never evicts its own
     segment's reads.
   - Reads take `&self` and supply takes `&mut self`, so the borrow checker ensures that no
     chunk is evicted while a read borrows it. A read across a chunk boundary is copied into a
     buffer charged through `jpdf-mem` (at most the resident cap, by the rule above). A read
     within one chunk borrows it.
9. **Each `NeedData` makes progress, and reruns are bounded.** A `NeedData` names only chunks
   not held when it is returned, and at least one. A supply that adds no chunk is refused with
   `NoProgress`. A segment's chunks are pinned (point 8), so every rerun of a segment holds
   strictly more of the chunks it reads than the run before: a segment takes at most as many
   `NeedData` as it reads distinct chunks, and an uninterrupted operation at most the sum of that
   over its segments in the run with every byte held. A scan batch counts its chunks, so a read
   over several batches is within the bound.
10. **The declared length and the bytes are untrusted, and the bytes must not change.**
    - The host declares the length once, at open. A length over `max_file_size` is
      `LimitExceeded`, and the lexing budget is sized from the declared length.
    - The store keeps a SHA-256 digest of each chunk the first time it is supplied, computed
      with the `Hasher` backend (`OwnCrypto` in crates/jpdf-backends/src/crypto.rs, ADR 0016),
      which `jpdf-engine` passes to `FileBytes` at open through the `jpdf-traits` trait.
    - Re-supplying an evicted chunk with different bytes is `SourceChanged`, and the document
      is then poisoned (PLAN §2.1), because objects parsed earlier may not match the new bytes.
    - A remote file that changes between requests is caught there in the end; the native layer
      must also detect it earlier, with `ETag`/`If-Range` (Requirements on future callers).
11. **The engine never fetches.** `jpdf-engine` returns `NeedData` to its caller. The command
    protocol (M4) carries it as a response listing the chunk ranges, and the host answers with
    `SupplyData` commands, then repeats the command. The engine touches neither the file system
    nor the network (PLAN §2.1). `jpdf-cli` answers from the file it opened, the web Worker
    from `File.slice`, the macOS app from its file handle over XPC (the helper has no file
    entitlement), and a future remote source from HTTP range requests. A small file may be
    supplied whole at open, which keeps today's behavior, except point 8's refusal of a segment
    whose chunks exceed the resident cap.
12. **Linearization decides only what to fetch, and the first-page view is not decided here.**
    The linearization dictionary and hint tables (ISO 32000-2 Annex F) may decide which chunks
    the host requests first; a hint table never supplies an offset and never changes a result.
    A provisional first-page view (J-RD-26's page 1 before the full chain is read) needs state
    outside `DocState` and runs while `open` is in progress, so it needs its own design before
    J-RD-26's work starts (Requirements on future callers point 6).

## The invariant
For any file F and any sequence of supplies, reruns, evictions and cancels, each operation that
ends (returns something other than `NeedData`) gives the result it gives on F with every chunk
held, run after the same operations that ended before it, under the same limits, except `LimitExceeded("memory")`: P8's cap is shared by the whole process,
so chunks held and copies can reach it differently. A run that ends in `NeedData`, and a cancel,
leave `DocState` as it was at its operation's last commit point. Every `NeedData` names at least one chunk not held
when it was returned. No code outside `FileBytes` reads the file's bytes.

## Enforcement
1. **Types.**
   - `XrefDocument` owns `FileBytes` and has no `&[u8]` of the file, so no reader can index the
     file except through `FileBytes::read`.
   - `NeedData` is a variant of `SyntaxError` that every `?` passes on.
   - All interior-mutable state of `XrefDocument` (every `Cell` and `RefCell`) is a field of
     `DocState`, except the chunk store's pins and recency (point 8), and `DocState`'s fields are private to one module whose writes all go through
     methods that append to the undo log. A write that skips the log has to be added to that
     module, where reviewers look (P30).
   - `supply` takes `&mut self` while reads take `&self`, so eviction can't happen during a read.
   - `XrefDocument::stream_data` returns `Result<FileSlice, SyntaxError>`: a borrowed chunk or a
     charged copy, tied to `&self`, or `NeedData` (or `LimitExceeded`). A stream range past the
     declared length keeps today's reading (empty data), never a `NeedData` for chunks that
     don't exist.

   What types cannot express: catching `NeedData`, a `DocState` method that writes without
   logging, a reader with a commit point the ADR doesn't name. Enforcement 2 and 3 check what
   they can, and reviewers (4) the rest.
2. **A lint:** `cargo xtask` fails, in `jpdf-syntax`, `jpdf-cos` and `jpdf-engine`, on
   - a `match` or `if let` arm that names `SyntaxError::NeedData` and does anything but return
     it unchanged, except in the engine's supply loop;
   - a catch-all error arm (`Err(_)`, or `Err(e)` not returned unchanged) in a `match` with no
     earlier arm that returns `NeedData` unchanged, such as `read_xref_stm`'s `Err(_)` arm in
     crates/jpdf-syntax/src/xref.rs, which would turn a missing `/XRefStm` chunk into
     `XRefStmIgnored`;
   - a `Cell` or `RefCell` field in `jpdf-syntax` or `jpdf-cos` outside `DocState`'s module and
     `FileBytes`'s module (task 3 moves `LexBudget`'s counters and `XrefDocument`'s `spans`,
     `cache`, `retained`, `objstms` and `loading_objstm` into `DocState`; `FileBytes` holds the
     pins and recency, which point 8 keeps outside the restore).

   Test code (`#[cfg(test)]` modules and test files) is outside it. It reads syntax, not types,
   so a site whose error is not a `SyntaxError` (today's three `try_from` sites in
   crates/jpdf-syntax/src/xref.rs, whose error is `TryFromIntError`) goes on its allow list, by
   file and function, with that type as its reason. It is an unprotected `xtask` lint, so no
   proposal is needed.
3. **A measurement: the starved-source harness.** It runs every `jpdf-syntax`, `jpdf-cos` and
   `jpdf-engine` test fixture, the fuzz seeds and the `smoke` corpus:
   - It opens each file with an empty store, a resident cap of 4 chunks, and supplies only what
     each `NeedData` names, in a seeded order (forward, backward and shuffled seeds), and
     compares every operation's result and every count `DocState` reports (`used`, `objects`,
     `noted`, `retained`, `Recovery`) with the run with every chunk held under the same limits.
   - After every run that ends in `NeedData`, and after a cancel, it compares `DocState` with a
     copy taken at the operation's last commit point. A test build
     of `DocState` derives `PartialEq` for this.
   - It runs each file a second time with the cap set to the largest segment of the run with
     every chunk held, so reads over many chunks are compared on their results, not only on
     point 8's refusal, and a third time cancelling each operation but `open` after its first
     `NeedData` and running it again.
   - It fails on a difference, on a `NeedData` that names no missing chunk, or on more
     `NeedData` in a segment than that segment reads distinct chunks (point 9).

   It runs in CI with the project tests (`cargo xtask ci linux`), and the fuzz project gets a
   target that drives it from fuzz input.
4. **Reviewer vigilance:** P30 (docs/PRINCIPLES.md) is for what the types, the lint and the
   harness don't see: a write that skips the log, a combinator that swallows `NeedData`, a
   reader that asks for far more than it needs.

## Verification
- The harness checks points 2 to 9 over every fixture. It is checked itself by tests that break
  the reader on purpose: a reader that maps `NeedData` to `Malformed`, and a `DocState` write
  that skips the undo log (a test-only method), must each make the harness fail on at least one
  fixture.
- A known-answer test for point 10: re-supplying a changed chunk after eviction poisons the
  document.
- Per-state fixtures, each starved so that a run ends in `NeedData` right after the write named,
  and each giving the result and counts of the run with every chunk held: a run whose
  whole-file result ends exactly at the lexing budget, and one exactly at
  `max_objects_per_document`, after (a) an object too large to cache, (b) a compressed
  `/Length` whose object-stream table `XrefDocument::compressed` takes back out of the cache
  (R5.1), (c) a name-escape tolerance noted in a resolve, (d) the chain read that sends the file
  to the rebuild (R4.1: the whole-file run fails only because of the chain read's bytes), and
  (e) a rebuild stopped between committed values and in the middle of a value.
- Exact-boundary tests (at the limit passes, one past fails) for every limit and refusal the
  design adds:
  - the declared length at `max_file_size` opens, one byte more is `LimitExceeded`;
  - a supply at the last chunk index is taken, at the chunk count is refused, and an index whose
    `index × CHUNK` would overflow `usize` (wasm32: 65,536) is refused without overflow; a chunk
    of exactly `CHUNK` bytes (the last chunk: exactly the remainder) is taken, one byte shorter
    or longer is refused;
  - `max_resident_file_bytes`: a segment whose chunks fill the cap exactly finishes, one chunk
    more is `LimitExceeded` in the starved run and in the run with every chunk held alike; held
    chunks at the cap evict nothing, one past evicts the least recently read unpinned chunk and
    never a pinned one;
  - P1 clamps `max_resident_file_bytes` like every other field (the `all_fields` tests in
    crates/jpdf-traits/src/limits.rs);
  - a supply of a chunk already held is `NoProgress`, and the store is unchanged after it;
  - at a 4-chunk cap with 3 chunks pinned and 1 named, the named chunk is taken and an unasked
    one is `NoRoom` with the store unchanged; with one unpinned chunk held, an unasked chunk
    evicts it;
  - with room for exactly 16 chunks beside the segment's pins, the rebuild scan's `NeedData`
    names 16; with room for 15, it names 15; a scan value over 40 chunks at a 48-chunk cap
    finishes within point 9's bound; at a 4-chunk cap, a scan value that skips stream data by
    its `/Length` from c0 to `endstream` in c9 is read in the starved run as in the run with
    every chunk held (the named chunks it skips are unpinned).
- The page tree walk: `open` of a fixture whose page objects lie in more chunks than the cap,
  at a 4-chunk cap, opens in the starved run and in the run with every chunk held alike, with
  the same page count and tolerances.
- The page tree walk's continuation: `/Kids [3 0 R 4 0 R 3 0 R]` with nodes 3 and 4 in
  different chunks, starved so that a run stops at node 4, gives the run with every chunk
  held's `Malformed("page tree node appears twice")`.
- The rebuild decision: a file whose page 3 the walk caches from the cross-reference before
  node 4 sends it to the rebuild, while a later unlisted definition of 3 exists, resolves 3 as
  the rebuilt view does, starved and with every chunk held.
- Cancel: on an opened document, a page read cancelled after its first `NeedData`, then another
  page's read, gives the same results and counts as on a document where the first read was
  never begun.

**What broken implementations still pass:**
- A reader whose first `NeedData` asks for every chunk of the file. The results are correct,
  but J-RD-26's "no byte past the first-page section" fails. The harness doesn't measure that;
  J-RD-26's engine read log and the bench do (M4).
- A store that keeps digests but never compares them on re-supply: the point 10 known-answer
  test catches it. A remote file that changed before its first read of a given chunk is not
  caught by the digest; only `If-Range` in the native layer catches it, checked by the E2E
  tests of the remote-source journey.
- A reader that swallows `NeedData` through a combinator (`.ok()`, `.is_err()`,
  `.unwrap_or_default()`, `.map_err(..)`) on a `Result` whose error is a `SyntaxError`: the lint
  reads syntax and doesn't see it; the harness catches it only when a starved fixture reaches
  that call with a chunk missing.
- A `DocState` method that writes without logging, on a path no fixture starves: the harness's
  `DocState` comparison catches it only where a fixture stops a run after that write.
- A resumable reader whose continuation leaves out a value it holds between commit points (the
  walk's set of nodes seen, say): the `DocState` comparison can't see a value that isn't in
  `DocState`, so only a fixture whose dependency crosses a starved boundary catches it.
- A reader that keeps state outside `XrefDocument` (a local `static`, a value the engine holds
  between runs): neither the lint nor the comparison sees it; reviewers (P30) do.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #1048 | folded into #1066 (closed with a link to it) | Its ADR 0042 PR #1049 reached the review cap; this ADR replaces it |
| #1066 | kept: the design issue, closed by this ADR's PR | — |
| #1056 | superseded (closed with a link to this ADR when it merges) | It counted the first-page view's own budget, which leaves this design (point 12) |
| #1031 | kept, with Requirements on future callers point 1 | Its scan must take point 6's resumable form; if it merges first, task 11 converts it |
| #1032 | kept, with Requirements on future callers point 1 | Wires the scan into the chain read; the chain read's `NeedData` passes through it |
| #999 | kept | A repair case: no new byte access beyond the reader's |
| #578 | kept | As #999 |
| #1037 | kept, with Requirements on future callers point 2 | Decodes object-stream data that will come from a `FileSlice` |
| #581 | kept, with Requirements on future callers point 2 | As #1037, for streams and strings |
| #1055 | closed, folded into design issue #1068 | Its ADR 0043 (PR #1059, closed unmerged) proposed to amend ADR 0042, which this ADR replaces; ADR 0046 (PR #1069, merged; design issue #1068) takes its place, under Requirements on future callers point 8 |
| J-RD-26 | kept (journey, M4) | This ADR is its reader; its first-page view needs the design of Requirements point 6 |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | `jpdf-syntax`: `FileBytes` (chunks, declared length, `read`, `supply` with point 8's checked index and length checks, `NeedData`, `NoProgress`), its unit tests and the boundary tests of its own checks. No reader uses it yet. Estimate: about 350 lines of code, 700 with tests. | #1066 |
| 2 | The fuzz target on the store alone (target, `jpdf-testgen` template and seeds, the xtask seed list, the nightly time budget). Estimate: about 300 lines. | task 1 |
| 3 | `jpdf-syntax`: `DocState` (point 4): every `Cell` and `RefCell` of `XrefDocument` moved into it, its write methods and undo log charged through `jpdf-mem`, `begin`, `end`, `cancel` and the commit-point and restore methods, with tests that restore after each kind of write. Behavior unchanged (no `NeedData` yet). Estimate: about 450 lines of code, 900 with tests. | #1066 |
| 4 | `jpdf-syntax` reader, part 1 of 2: the lexer and the parser read through `FileBytes` (the lexer's `data: &'a [u8]` and the `Keyword(&'a [u8])` it borrows become owned or chunk-borrowed tokens); `XrefDocument` owns `FileBytes` and loses `'a`. Estimate: about 1,000 added; the session sizes it again before claiming. | tasks 1 and 3 |
| 5 | `jpdf-syntax` reader, part 2 of 2: the chain read, the object-stream reader and `stream_data` (`Result<FileSlice, SyntaxError>`) pass `NeedData` on (`read_xref_stm`'s catch-all arm among them), and a run ending in `NeedData` restores `DocState` (point 4); `jpdf-engine::Document::open` takes a `FileBytes`; `jpdf-cli` supplies the file whole. Every existing test passes unchanged in meaning. Estimate: about 1,000 added. | task 4 |
| 6 | The starved-source harness (Enforcement 3), its self-tests and the per-state fixtures (Verification). It lands after the cap, the pins and both resumable readers it measures. Estimate: about 500 lines of code, 1,000 with tests. | tasks 11 and 12 |
| 7 | The `cargo xtask` lint (Enforcement 2), its spec section and its tests. Estimate: about 300 lines of code, 700 in all. | task 5 |
| 8 | The fuzz target that drives the harness from fuzz input (as task 2's parts). Estimate: about 300 lines. | task 6 |
| 9 | `jpdf-engine` supply loop (`begin`, `end` and `cancel` around each operation) and `jpdf-cli` answering `NeedData` from its file by ranges, with an engine read log (the one J-RD-26 names). Estimate: about 800 added. | task 5 |
| 10 | The resident cap, segment pins and eviction (`Limits::max_resident_file_bytes`, the `jpdf-mem` charge, point 8's `LimitExceeded` and `NoRoom`), and P8's derivation: `MemoryBudget::file` (crates/jpdf-syntax/src/budget.rs) counts `max_resident_file_bytes` for the chunks plus the same again for a cross-chunk copy plus the digest table (32 bytes per chunk) instead of `max_file_size`, and `MemoryBudget::retained` counts the undo log (point 4's bound), with a boundary test. Estimate: about 1,000 added. | task 9 (so `jpdf-cli` answers `NeedData` before a cap can evict what it supplied) |
| 11 | The rebuild scan's resumable form (point 6: its commit points, its continuation in `DocState`, the batch of point 8), or its conversion if #1031 merged before task 4. Estimate: about 1,000 added. | task 10 |
| 12 | The page tree walk's resumable form (point 6: `jpdf_cos::flat_page_tree` keeps its whole continuation in `DocState`, a commit point per node) and its fixtures. Estimate: about 700 added. | task 10 |
| 13 | The per-chunk digests, `SourceChanged` and poisoning (point 10), with `jpdf-engine` passing its `Hasher` to `FileBytes`. Estimate: about 600 added. | task 10 |

The command protocol's `NeedData` and `SupplyData` messages are not a task here: they land with
the protocol itself (M4), under Requirements on future callers point 3.

Each task issue carries `Designed in: #1048` and `Depends on:` lines
(ops/tick/design-technical.md step 5).

## What reviewers check against
P30, added to docs/PRINCIPLES.md by this ADR. Its text is there and is not repeated here, so
the two can't drift: the invariant above, enforced by Enforcement 1 to 3 (tasks 3 to 7) and by
reviewers for what those don't see.

## Requirements on future callers
1. **The rebuild scan (#1031, #1032)** keeps its position, what it found and its work count in
   a value that task 11 moves into `DocState`, and continues from that position after a supply.
   If #1031 lands before task 4, it is written as a step function over a position with an
   input slice, so that task 11 only swaps the input and adds the commit points.
2. **Every decoder of stream data** (filters #1037, decryption #581, later the content
   interpreter and image decoders) takes the stream's bytes as one input read through
   `stream_data`. It never reads further file bytes by offset, so a stream's `NeedData` happens
   once, before decoding starts.
3. **The command protocol (M4)** returns `NeedData` as a response that lists chunk ranges
   (start, length) by document handle. `SupplyData` carries one chunk per command, and the
   engine validates it as point 8 says. A cancelled job (`JobId`) cancels its operation
   (point 5), and its chunks are never requested again for that job. The host finishes or
   cancels one operation on a document before it begins another.
4. **The native layers.**
   - They declare the length they actually know: `File.size` on web, the file handle's size on
     macOS, `Content-Length` of a validated 206 response for a remote file.
   - For a remote source, they send `If-Range` with the first response's `ETag` (or
     `Last-Modified`) on every later request, and treat a 200 response to a range request as
     "the file changed or ranges are unsupported": they download the whole file under
     `max_file_size` or refuse, never supply parts of the 200 body as chunks.
   - They never parse the bytes (CONSTITUTION 6).
5. **Opening a PDF from a URL in the web app** needs its own design: the CSP `connect-src`
   change in apps/web/csp.ts (ADR 0002), the CORS limits of a static app with no backend (R11),
   and the privacy of range requests. It gets its own issue and journey.
6. **The first-page view and a page read during `open`** (J-RD-26: page 1 before the full chain
   is read, then page 1,900 while the load is held) need a design before J-RD-26's work starts.
   It must keep this ADR's invariant for every final result: a provisional result is a distinct
   kind, never cached as a final one, and whatever state it reads or writes is outside
   `DocState` or restored by point 4 or 5, with its memory in P8's derivation (the concern of
   #1056).
7. **A new reader** that one operation can make read more than `max_resident_file_bytes` is
   made resumable by an ADR that names its commit points (point 6); until then such a file is
   `LimitExceeded`.

8. **ADR 0043 (PR #1059, closed unmerged; design issue #1055, folded into #1068)** was written
   on ADR 0042 and proposed to amend its point 4; ADR 0046 (PR #1069, merged; design issue
   #1068) takes its place. ADR 0043 cites ADR 0042 points 3 to 7; read against this ADR they
   are points 3, 4, 9, 8 and 6. On three decisions the two differ, and ADR 0046 point 9 (or any
   later document-lifetime design) says for each which one holds, as an amendment of this ADR's
   point: (a) history: ADR 0043 point 3 makes a job's result independent of the jobs before
   it, which is stronger than this invariant's "run after the same operations that ended
   before it" and compatible with it; (b) budgets: ADR 0043 point 2 keeps the lexing budget
   and object count per job, in a job value `begin` creates, where this ADR keeps them per
   document in `DocState` (a job value would be part of `DocState` for point 4's restore); (c)
   cancel: ADR 0043 point 5 keeps a cancelled job's finished values cached, where this ADR's
   point 5 restores them away. Where ADR 0046 amends a point, its text holds over this ADR's.

## Consequences
- **Easier:**
  - One rule covers every kind of state, the kinds a later reader adds included: a review of a
    new reader checks that its writes go through `DocState`, not which of them a stopped run
    keeps.
  - The resident cap and the progress bound count one thing, the current segment's chunks.
  - Every platform, the CLI included, uses one input path, so the harness tests the same code
    the apps run. Remote files become a native-layer feature, not an engine change.
- **Harder:**
  - Tasks 3 to 5 touch most of `jpdf-syntax` once, and task 12 changes `jpdf-cos`'s walk.
  - The undo log costs memory and time on every write, also for a file supplied whole (one
    entry per distinct key written since the commit point, point 4; task 10 counts it in P8's
    derivation).
  - A rerun repeats all work since the last commit point that no cache holds; point 9 bounds the
    reruns, and the bench measures the cost for files supplied whole (expected near zero).
  - Point 8 refuses files that open today: a segment that reads more than
    `max_resident_file_bytes` (64 MiB by default), such as a page with a 100 MB image stream or
    content streams that add up to more, is `LimitExceeded("resident file bytes")`, though the
    file is within `max_file_size`. No caller can raise the cap past its default (P1). Whole
    opens are refused too: `open`'s first segment, the chain read with no commit point, whose
    sections and `/XRefStm`s lie over more chunks than the cap; and a rebuild scan value whose
    `/Length` is unusable, so that its search for `endstream` crosses more than 64 MiB of
    stream data, which ADR 0040's scan rebuilds today.
- **Not covered:**
  - J-RD-26's first-page view and its page jump during `open` (Requirements point 6), so this
    ADR alone does not give J-RD-26 its reader.
  - Speed on a slow network: fetch-ahead policy belongs to the native layer.
  - A host that supplies wrong bytes on first supply: those are just a hostile file.
  - Opening from a URL (Requirements on future callers point 5).
