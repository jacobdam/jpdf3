# Flate backend adapter (miniz_oxide)

Area: core (`crates/jpdf-backends`)
ISO 32000-2 clauses: §7.4.4 (FlateDecode); RFC 1950 (zlib), RFC 1951 (deflate)
Journeys: none directly (every journey that opens a file with Flate streams, and every save
that compresses, goes through it once the filters use it)
Status: implemented (#446; the inflate buffer never grows since #1008)

## Behavior
1. **`jpdf_backends::MinizFlate`** implements `jpdf_traits::Inflate` and
   `jpdf_traits::Deflate` (specs/core/backend-traits.md) with `miniz_oxide = "=0.8.9"`, the
   version and default features `cargo xtask admit` admitted (ADR 0016 decision 1; admission
   rule 5: an exact pin, a bump is admitted again). It is behind the Cargo feature
   `miniz-oxide` (PLAN §3: one feature per adapter), which is in `jpdf-backends`' default
   features so the workspace test run builds and tests it. The struct holds no state; each call
   builds its own (de)compressor. Nothing calls it yet outside its tests and the fuzz target:
   the FlateDecode filter of `jpdf-filters` is later work.
2. **Inflate** uses miniz_oxide's low-level `inflate::core::decompress` with a non-wrapping
   output buffer that the adapter owns (the decoded bytes are the back-reference window), the
   zlib header parsed for `FlateFormat::Zlib` and not for `Raw`, and `IGNORE_ADLER32`. The
   buffer never grows (#1008; specs/core/memory-budget.md, the requirement on jpdf-filters):
   1. **First buffer:** `min(cap, max(4096, 2 × input length))` zero bytes, decoded into in one
      `decompress` call. A stream that ends, is cut short or fails there is answered from it.
   2. **Counting pass**, when the stream has more output than the first buffer and the first
      buffer is below the cap: the first buffer is dropped, and the input is decoded again from
      the start into a 32 KiB window on the stack (deflate's largest distance, RFC 1951
      §3.2.5), counting the bytes and keeping none. The window is non-wrapping until it is
      first full, so a distance past the start of the output fails there as in the buffer
      (miniz_oxide checks it only in non-wrapping mode); after 32 768 bytes no distance can
      reach past the start, and the window wraps (miniz_oxide's wrapping mode). A count past
      the cap ends the call with `Err(LimitExceeded("output"))` at once, so an over-cap stream
      never allocates more than the first buffer. A `Failed` count is `Malformed`; otherwise
      the count is the output's exact length `n` (complete or truncated).
   3. **Exact buffer:** one buffer of `n` zero bytes, decoded into as in step 1 with `n` as its
      cap. Inflate is deterministic, so it gets the counted bytes and status; were the stream
      to have more output, the probe would make it `Err(LimitExceeded("output"))`.

   Statuses of a buffer's decode (steps 1 and 3):

   | miniz_oxide status | result |
   |---|---|
   | `Done` | `Ok`, `DecodeStatus::Complete` |
   | `NeedsMoreInput`, `FailedCannotMakeProgress`, with output | `Ok`, `DecodeStatus::Truncated`, the bytes decoded so far |
   | the same, no output | `Err(Truncated)` |
   | `HasMoreOutput` (the buffer is full) | the probe below; if it writes a byte: `Err(LimitExceeded("output"))` for a buffer at the cap, else the counting pass; otherwise the row of its status |
   | `Failed` (bad block type, code lengths, distance too far back, bad zlib header, …) | `Err(Malformed("invalid flate data"))` |
   | `Adler32Mismatch` (not returned while `IGNORE_ADLER32` is set) | `Err(Malformed("flate Adler-32 mismatch"))` |
   | `BadParam` (not returned for these flags) | `Err(InvalidArgument("flate decompressor parameters"))` |

   The Adler-32 trailer of a zlib stream is still read: without it the stream is truncated
   (the trait's rule). A wrong checksum is ignored and the bytes are the same, which the trait
   allows and consensus readers do. Corrupt data is `Malformed` with no salvage: the trait
   promises salvage for truncation only. `HAS_MORE_INPUT` is not set (the whole input is one
   slice): with it, miniz_oxide reports any truncated stream that fills the buffer exactly as
   `HasMoreOutput`. Without it, a Huffman block cut short is `FailedCannotMakeProgress`, but a
   stored block cut short still reports `HasMoreOutput` on a full buffer (it checks for room
   before input). So when `HasMoreOutput` comes on a full buffer, the adapter runs a clone of
   the decoder state, with the rest of the input, on a one-byte output slot on the stack
   (miniz_oxide's wrapping mode): a written byte (a literal, or the next byte of a copy the
   full buffer cut off, which miniz_oxide resumes in its copy state whatever the distance)
   means output past the buffer, and so does a `Failed` probe, defensively (no test input
   reaches it); otherwise its status is the answer (`Truncated` for a cut stored block,
   `Complete` for a stream that ends exactly at the buffer's end, so a stream that fills its
   first buffer exactly needs no counting pass). A truncated stream whose decoded bytes equal
   the cap is therefore `Ok(Truncated)`. The probe decodes at most one byte past the buffer
   and allocates nothing. The counting pass needs no probe: its window always has room after
   a wrap, so a full window's `HasMoreOutput` just continues. Its `HasMoreOutput` with room
   left (not returned by miniz_oxide 0.8.9) is `Malformed`, defensively, so the loop can't
   spin; no test reaches it.
   `usage` is `DecodeUsage::default()` (Inflate doesn't charge work).
3. **Deflate** uses `deflate::core::compress_to_output` with `TDEFLFlush::Finish` on a
   compressor built by `create_comp_flags_from_zip_params(level, window_bits, 0)`: window
   bits 15 (zlib header and Adler-32 trailer) for `Zlib`, −15 (bare deflate) for `Raw`; levels
   `Fastest` 1, `Default` 6, `Best` 9 (zlib's numbers). Each compressed chunk goes to a
   callback that appends it to the adapter's buffer; a chunk that would take the output past
   the cap stops the compressor and the call returns `Err(LimitExceeded("output"))`. The output
   for an input, format and level doesn't depend on the limits. A stop with no refusal
   (`Okay`, or `Done` short of the input) is `Err(InvalidArgument("flate compressor stopped
   early"))`, `BadParam` is `Err(InvalidArgument("flate compressor parameters"))`. Neither is
   reached: miniz_oxide 0.8.9 returns `BadParam` only to a compressor that was already called
   (after a return other than `Okay`, or a `Finish` followed by another flush), and each call
   builds a fresh one, and `Finish` returns `Done` only once
   all the input is read. They are defensive, and no test decides them (the mutants deleting
   the `BadParam` arm and replacing the `Done` guard with `true` survive).

## Persistence
Not applicable (no state). Streams written by `Deflate` are standard zlib or deflate: the
round trip through `Inflate` is tested, and two inputs' streams at every level and format were
read back once by CPython's `zlib` and are pinned by fingerprint (Tests).

## Undo
Not applicable.

## Errors
The mapping in Behavior items 2 and 3, plus `Err(LimitExceeded("memory"))` for any refused
`jpdf-mem` charge (ADR 0017 §2). Callers map `BackendError` into their own errors (P2).

## Limits
- **`max_output_bytes`** (the only `DecodeLimits` field Flate reads): output longer than the cap
  fails with `LimitExceeded("output")` as soon as the decoder or compressor would pass it (the
  counting pass at most one window call past it: up to 32 KiB decoded into the window, no
  memory). The output buffer's **capacity**, not only its length, stays within the cap (ADR 0017
  Requirements on future callers, item 4): every buffer is allocated at an exact length no
  larger than the cap, through `jpdf_mem::try_filled` (inflate) or `try_with_capacity`
  (deflate), never by std's amortized growth; an inflate buffer is never grown, a deflate
  buffer is grown by `jpdf_mem::try_reserve_exact`. Exact-boundary tests: the cap equal to the
  output length passes with capacity within it, one below fails, for sizes 0 to 1 MiB across
  the first buffer and the counting window's first fill and wraps, in both formats and both
  directions (Tests). A cap of 0 accepts only empty inflate output; deflate always writes at
  least one byte, so it fails.
- **Capacity of an inflate result** is the first buffer when the output fits in it, else
  exactly the output's length (`inflate_never_grows_its_buffer`).
- **No reallocation (inflate; specs/core/memory-budget.md, the requirement on jpdf-filters):**
  the adapter holds at most one output buffer at a time and never grows one: the first buffer
  is dropped before the counting pass (it is local to `fill`, which returns before `count`
  runs), and the exact buffer is allocated after it. The allocator peak in
  tests/flate_memory.rs checks that the two buffers are never alive at once; it can't see the
  drop's order against the counting pass, whose window is on the stack, and no test pins that
  order (it changes no heap peak: the pass allocates nothing). So an
  inflate call holds at most one buffer of at most the cap (beside the caller's input), never
  the 1.5 to 2 times the cap a doubling growth held while a reallocation moved it. The cost is
  time: a stream past its first buffer is decoded up to three times (Performance). Deflate
  (the writer's, not on the read path) still grows its buffer by an exact reallocation of the
  buffer itself (`jpdf_mem::try_reserve_exact`, which charges the growth), and a moving
  reallocation briefly holds the old and the new allocation inside the allocator; that is
  allocator behavior, which the measurement covers (P8; specs/core/memory-charging.md item 5).
- **Reservations (ADR 0017 Requirements on future callers, item 4):** the adapter's output
  buffers are its own allocations, each charged through `jpdf-mem` when it is created (and,
  for deflate, when it grows), so the soft cap refuses the allocation that would pass it. The
  reservation covers what miniz_oxide allocates itself: nothing for inflate (`decompress`
  allocates nothing, so no reservation is taken), the compressor's heap for deflate (below).
  Output is not reserved up front, which would charge the cap for every small stream.
- **Working memory** is a constant: the decompressor's 10 504 bytes of state are on the stack
  (miniz_oxide 0.8.9, 64-bit, twice while the probe runs on a clone, whose output is one byte
  on the stack), the counting pass's 32 KiB window is on the stack, and `decompress` allocates
  nothing; the compressor's heap buffers
  (253 614 bytes in 0.8.9 by its source: the dictionary, hash chain and table, local output
  buffer and Huffman tables) are admitted first with `jpdf_mem::admit(320 KiB)` for the whole
  call, and the 65 712-byte `CompressorOxide` value is boxed through `jpdf_mem::try_box`. The
  320 KiB is read from the source, not measured; a version bump re-reads it.
- **Loop bound:** each buffer is decoded in one `decompress` call. The counting pass loops once
  per window: a pass that continues filled the window to its end (32 768 bytes after the
  first), and a count past the cap returns, so it runs at most `cap / 32 768 + 2` times. It
  allocates nothing, so it has no `jpdf_mem::checkpoint()`. Deflate is one call.
- **Charges, in order** (each read of the gauge is one charge; tests/flate_memory.rs refuses
  each one alone at one byte short of its size and grants it at exactly its size, and pins the
  number of reads per call): deflate admits the 320 KiB, boxes the compressor (its 65 712
  bytes on 64-bit targets, with the 320 KiB still held), creates the output buffer (the
  320 KiB still held), and grows it when a chunk doesn't fit (a chunk that fills it exactly
  doesn't grow it); inflate creates the first buffer and, when the output passes it and the
  count is within the cap, the exact buffer (the first already dropped). An inflate past the
  cap whose first buffer is below it reads the gauge once: the counting pass refuses it before
  any second buffer.
- **Bombs:** 1 GiB of zeros (6.5 MiB of fixed-Huffman input) and 16 MiB of zeros deflated at
  `Best`, each under a 64 KiB cap, end with `LimitExceeded` (the conformance suite's
  `flate.large_bomb` and `flate.zip_bomb`). The suite sees only that variant (and, indirectly,
  that the call didn't run out of memory or time). That a bomb allocates only its first buffer
  is pinned by tests/flate_memory.rs (20 000 zeros at a cap of 19 999: one gauge read); that
  the decoding stops within a window of the cap follows from the counting loop's structure, not
  from a test that counts bytes.

## Security
- **Panics:** the adapter's own code uses no indexing, `unwrap` or unchecked arithmetic (the
  workspace lints deny them); sizes use `saturating_*` and `checked_add`. miniz_oxide is
  `forbid(unsafe_code)`-clean as admitted (`cargo xtask admit`: unsafe ok) and is called only
  through `decompress` and `compress_to_output`; its internal panics, if any, are not caught
  here, and the conformance suite (which catches and reports them) plus the fuzz target look for
  them.
- **Self-check:**
  - Arithmetic on input-derived values: `first_len` and `grown_len` saturate; `push_capped`
    uses `checked_add` before comparing with the cap; positions add with `saturating_add`
    (`read` and `written` are bounded by the slices).
  - What broken implementation still passes? An adapter that collects all of the output and
    checks the length after decoding passes the length checks but not `flate.large_bomb`
    (1 GiB of output); one that decodes everything into a reused window and only then reports
    `LimitExceeded` passes it too (no test counts the bytes decoded before the refusal); one that
    lets std's `Vec` growth double past the cap passes the conformance suite (it reads
    lengths) but not the capacity tests here; one that grows its inflate buffer by exact
    doubling within the cap (the adapter before #1008) passes the suite too, but not
    `inflate_never_grows_its_buffer` (capacity equal to the output) nor tests/flate_memory.rs
    (two gauge reads, one for a refusal past the cap); one that keeps its first buffer alive
    through the counting pass and the exact decode makes the same charges (the fake gauge counts
    reads, not bytes held) but fails tests/flate_memory.rs's allocator peak (PR #1370 R1.1:
    29.4 MB against a bound of 24.1 MB); one whose counting pass wraps its window
    from the start counts a copy from before the output's start as zeros and passes every
    length test, but not `the_counting_pass_refuses_a_distance_past_the_start` (`Malformed`,
    not `LimitExceeded`, at a cap below the output; checked by that mutant); one that maps every level to 6 passes the round
    trips but not `compression_levels_differ`; one that treats a cap of 0 as unlimited fails
    the suite's zero probe and `a_zero_cap_accepts_only_empty_output`; one that returns
    `Complete` for a stream cut in the Adler-32 trailer fails `flate.truncated_salvage`.
    Not seen by any test: the admitted working bytes being too small for what miniz_oxide
    allocates. tests/flate_memory.rs pins the admission's size (320 KiB, refused one byte past
    it), not that it covers the compressor's real heap use; audit 0008's reviewer measured
    `CompressorOxide::new` with `jpdf_alloc::CappedAlloc` in a scratch binary at 253 614 heap
    bytes plus the 65 712-byte box, at levels 1, 6 and 9 in both formats, inside it. A test
    that measures it through `CappedAlloc`, so that a miniz_oxide bump that grows it fails, is
    #1281. The inflate flags' `|` replaced with `^` is an equivalent mutant (the flags are
    the disjoint bits 4 and 64). The probe's `Failed` branch is undecided (no input reaches
    it, Behavior item 2), and so are the counting pass's `HasMoreOutput` with room left (item
    2), the exact buffer's `None` (a buffer at its own cap answers `LimitExceeded` itself, so
    the `ok_or` after it is not reached), and deflate's `BadParam` arm and `Done` guard (item
    3).
  - Filters, gates, parsers: none added; the status table above has one test per row the
    adapter can reach (`Done`, truncated with and without output, `HasMoreOutput` at the cap
    and below it, `Failed`), and the counting pass one per way it ends (complete, truncated,
    `Failed` before the window's first fill, past the cap: Tests).
- **Supply chain:** the first third-party crates in the root lockfile, `miniz_oxide 0.8.9` and
  `adler2 2.0.1`, both covered by the imported audits in `supply-chain/imports.lock` (#565);
  `cargo vet --locked` and `cargo deny check` pass. They enter only through `jpdf-backends`
  (P3).

## Accessibility
Not applicable.

## Platforms
The same on every target; the fuzz target runs on Linux (the judge) and macOS (locally).

## Performance
No budget of its own yet: the FlateDecode filter that uses it will be measured by the bench
(specs/tooling/bench.md). A stream whose output fits its first buffer (twice the input,
at least 4 KiB: most incompressible data, small streams) is decoded once. Any other is decoded
up to three times: into the first buffer, the counting pass (the whole output) and the exact
buffer (the output again), so it decodes at most the first buffer plus twice the output; one
past the cap decodes the first buffer plus at most the cap and one 32 KiB window. All of it is
linear, with no copy of decoded bytes (#1008 traded this time for the memory bound, as the
issue allowed). The first buffer and the exact buffer are zero-filled before decoding.

## Tests
- `crates/jpdf-backends/src/flate/tests.rs`:
  - `passes_the_flate_conformance_suite`: `jpdf_traits::conformance::flate::run` for both traits;
  - `inflate_capacity_stays_within_the_cap_at_the_exact_boundary`,
    `deflate_capacity_stays_within_the_cap_at_the_exact_boundary`: at the cap passes with
    capacity ≤ cap, one below fails, for sizes 0, 1, 4095, 4096, 4097, 8193, 20 000, 65 537 and
    300 000 (inflate) and 0, 1, 5000, 70 000 and 300 000 (deflate), text and noise, both formats;
  - `inflate_never_grows_its_buffer`: zeros, text and noise of 10, 4096, 4097, 32 767,
    32 768, 32 769, 65 536, 65 537, 100 000 and 1 MiB bytes, both formats, at no cap and at the
    cap equal to the output: the right bytes, capacity exactly the output's length when the
    output passes the first buffer (zeros and text, asserted to take the counting pass), else
    the first buffer; one below the output is `LimitExceeded("output")`;
  - `the_counting_pass_refuses_a_distance_past_the_start`: a copy from 9806, 20 000 and
    32 768 bytes back at output position 9805 (past the 4096-byte first buffer, before the
    window's first fill) is `Malformed` at no cap, at the cap of the valid stream's 30 703 bytes
    and at 15 000; its neighbor from exactly 9805 back decodes to the model's bytes with
    capacity 30 703, and is `LimitExceeded` at 15 000; after 40 000 stored bytes, copies from
    32 768 and 32 767 back through the wrap decode to the model's 92 116 bytes;
  - `every_cut_counts_what_the_second_pass_decodes`: every cut of 70 000 bytes of text and of
    zeros (outputs past the window included): a prefix of the plaintext, the same at the cap
    equal to it, `LimitExceeded` one below;
  - `deflate_output_is_what_an_independent_inflater_read`: fingerprints of `Deflate`'s output
    for 3000 bytes of text and 1000 of noise, both formats, all three levels, each stream
    decoded once by CPython's `zlib` back to its input;
  - `inflate_errors_map_to_their_variants` (a CM of 7 with a valid FCHECK, next to the same
    header with CM 8), `inflate_salvages_a_truncated_stream_and_tolerates_a_bad_checksum`
    (including truncated streams whose output equals the cap: a Huffman block at caps 10, 11
    and 1 MiB and over the cap at 9; stored blocks cut short, raw and zlib, LEN 2 after 1 byte
    and LEN 5000 after 4096, at n, n + 1 and 1 MiB, over the cap at n − 1; every 7th cut of
    9000 bytes of noise and of text at the cap equal to its output; output past the cap with a
    distance-1 copy, a long-distance copy and a literal pending, at caps 0, 1, n/2 and n − 1,
    complete at n; a hand sweep of every cap below the output for three streams at two levels
    found no cap where the probe's `Failed` branch decides),
    `a_zero_cap_accepts_only_empty_output`, `compression_levels_differ`, `sizes_grow_within_the_cap`,
    `a_refused_charge_is_a_memory_limit`; `inflate_errors_map_to_their_variants` also checks
    that `Failed` with the buffer already at the cap (caps 1 and 2) is still `Malformed`, so
    the probe runs only for `HasMoreOutput`;
  - `the_fuzz_template_decodes_to_its_ops`: the fuzz template's streams decode to what a
    direct model of its ops computes, or are `Malformed` when a copy reaches too far back.
- `crates/jpdf-backends/tests/flate_memory.rs` (its own binary, with an installed fake gauge,
  soft cap 1 GiB): `each_flate_charge_is_refused_one_byte_past_its_size`, every charge in
  Limits' order, each refused alone one byte past its size (the call ends at that gauge read)
  and granted at exactly its size (same output as with no limit, same number of reads):
  deflate of 10 001 bytes of text (reads 1 to 3: 320 KiB, 320 KiB + the box, 320 KiB + the
  10 000-byte buffer), of 30 000 bytes of noise (read 4: the growth of 30 000 bytes, with the
  320 KiB held) and of an input whose output exactly fills the first buffer (3 reads, capacity
  equal to the output); inflate of 20 000 zeros (2 reads: the 4096-byte first buffer, then
  the exact 20 000-byte buffer after the counting pass; the same at a cap of 20 000, and one
  read, `LimitExceeded("output")`, at 19 999), of 4096 zeros (they fill the first buffer
  exactly: one read, no counting pass) and 4097 (two reads), and of 3000 bytes of noise (a
  first buffer twice the input, one read). First, with `jpdf_alloc::CappedAlloc` as the
  binary's global allocator: 3 MiB of noise in stored blocks then 16 MiB of deflated zeros (an
  input of about 3 MiB, a first buffer of about 6 MiB, an output of 19 MiB, capacity exactly
  19 MiB) raise the allocator's peak to at least what is live before the call (the input) plus
  the output and less than that plus 1 MiB, so the first buffer is not alive beside the exact one (the earlier peak is
  checked to be below that bound first).
- `tools/jpdf-testgen/src/flate.rs`: the template's stored-block layout byte for byte, and the
  seeds' stream fingerprints, both read once with CPython's `zlib.decompress(…, -15)`.
- Fuzz: `fuzz/fuzz_targets/backend_flate.rs` (specs/tooling/fuzz.md): raw, zlib and templated
  inflate under a 1 MiB cap (a result with capacity over the cap is a crash), then a deflate
  round trip that must return the input. `cargo xtask fuzz --seconds 20 --target
  backend_flate` reached 1677 edges from the 4 seeds (789 at start), with no crash. When the
  templated stream decodes completely to `n` bytes (`n` ≥ 1, at most about 264 KB for a
  4096-byte input), it is inflated again at the cap `n` (must be the same bytes, capacity
  within `n`) and `n − 1` (must be `LimitExceeded("output")`).
