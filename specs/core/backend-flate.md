# Flate backend adapter (miniz_oxide)

Area: core (`crates/jpdf-backends`)
ISO 32000-2 clauses: §7.4.4 (FlateDecode); RFC 1950 (zlib), RFC 1951 (deflate)
Journeys: none directly (every journey that opens a file with Flate streams, and every save
that compresses, goes through it once the filters use it)
Status: implemented (#446)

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
   zlib header parsed for `FlateFormat::Zlib` and not for `Raw`, and `IGNORE_ADLER32`. The buffer starts
   at `min(cap, max(4096, 2 × input length))` zero bytes; when the decoder reports more output
   and the buffer is below the cap, the buffer's capacity grows to exactly `min(cap, max(2 ×
   length, length + 1, 4096))` bytes (`jpdf_mem::try_reserve_exact`, a reallocation of the
   buffer itself), the new room is zero-filled, and decoding resumes where it stopped. Statuses:

   | miniz_oxide status | result |
   |---|---|
   | `Done` | `Ok`, `DecodeStatus::Complete` |
   | `NeedsMoreInput`, `FailedCannotMakeProgress`, with output | `Ok`, `DecodeStatus::Truncated`, the bytes decoded so far |
   | the same, no output | `Err(Truncated)` |
   | `HasMoreOutput`, buffer at the cap | the probe below: `Err(LimitExceeded("output"))` if it writes a byte, else the row of its status |
   | `HasMoreOutput`, buffer below the cap | grow and continue |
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
   before input). So when `HasMoreOutput` comes at the cap, the adapter runs a clone of the
   decoder state, with the rest of the input, on a one-byte output slot on the stack
   (miniz_oxide's wrapping mode): a written byte (a literal, or the next byte of a copy the
   full buffer cut off, which miniz_oxide resumes in its copy state whatever the distance)
   means output past the cap (`LimitExceeded`), and so does a `Failed` probe, defensively (no
   test input reaches it); otherwise its status is the answer (`Truncated` for a cut stored block,
   `Complete` for a stream that ends exactly at the cap). A truncated stream whose decoded
   bytes equal the cap is therefore `Ok(Truncated)`. The probe decodes at most one byte past
   the cap and allocates nothing.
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
  fails with `LimitExceeded("output")` as soon as the decoder or compressor would pass it. The
  output buffer's **capacity**, not only its length, stays within the cap (ADR 0017
  Requirements on future callers, item 4): every buffer is allocated at an exact length no
  larger than the cap, through `jpdf_mem::try_filled` (inflate) or `try_with_capacity`
  (deflate) and grown by `jpdf_mem::try_reserve_exact`, never by std's amortized growth. Exact-boundary tests: the cap equal to the output
  length passes with capacity within it, one below fails, for sizes 0 to 300 000 across the
  growth steps, in both formats and both directions (Tests). A cap of 0 accepts only empty
  inflate output; deflate always writes at least one byte, so it fails.
- **Capacity of a result** below the cap is at most `max(first buffer, 2 × output length)`:
  each growth doubles a full buffer.
- **Growth step:** the adapter holds one output buffer at a time and grows it by reallocation
  (`jpdf_mem::try_reserve_exact`, which charges the growth); it never builds a second buffer
  and copies. A moving reallocation briefly holds the old and the new allocation inside the
  allocator; that is allocator behavior, which the measurement covers (P8;
  specs/core/memory-charging.md item 5).
- **Reservations (ADR 0017 Requirements on future callers, item 4):** the adapter's output
  buffers are its own allocations, each charged through `jpdf-mem` when it grows, so the soft
  cap refuses the growth that would pass it. The reservation covers what miniz_oxide allocates
  itself: nothing for inflate (`decompress` allocates nothing, so no reservation is taken), the
  compressor's heap for deflate (below). Output is not reserved up front, which would charge
  the cap for every small stream.
- **Working memory** is a constant: the decompressor's 10 504 bytes of state are on the stack
  (miniz_oxide 0.8.9, 64-bit, twice while the at-cap probe runs on a clone, whose output is
  one byte on the stack) and `decompress` allocates nothing; the compressor's heap buffers
  (253 614 bytes in 0.8.9 by its source: the dictionary, hash chain and table, local output
  buffer and Huffman tables) are admitted first with `jpdf_mem::admit(320 KiB)` for the whole
  call, and the 65 712-byte `CompressorOxide` value is boxed through `jpdf_mem::try_box`. The
  320 KiB is read from the source, not measured; a version bump re-reads it.
- **Loop bound:** each pass of the inflate loop returns or at least doubles the buffer up to the
  cap, so it runs at most about `log2(cap / 4096) + 2` times; each pass calls
  `jpdf_mem::checkpoint()`, and a gauge that passes the soft cap at any one pass's checkpoint
  ends the call there with `LimitExceeded("memory")` (tests/flate_memory.rs). Deflate is one
  call.
- **Charges, in order** (each read of the gauge is one charge; tests/flate_memory.rs refuses
  each one alone at one byte short of its size and grants it at exactly its size, and pins the
  number of reads per call): deflate admits the 320 KiB, boxes the compressor (its 65 712
  bytes on 64-bit targets, with the 320 KiB still held), creates the output buffer (the
  320 KiB still held), and grows it on a push that doesn't fit (a push that fills it exactly
  doesn't grow it); inflate creates the first buffer, then on each pass checkpoints and, when
  the decoder has more output and the buffer is below the cap, grows the buffer.
- **Bombs:** 1 GiB of zeros (6.5 MiB of fixed-Huffman input) and 16 MiB of zeros deflated at
  `Best`, each under a 64 KiB cap, end with `LimitExceeded` (the conformance suite's
  `flate.large_bomb` and `flate.zip_bomb`). The suite sees only that variant (and, indirectly,
  that the call didn't run out of memory or time); that the adapter stops at the cap and holds
  no more than the cap of output follows from its structure (the buffer is the decoder's only
  output space, and a full buffer at the cap returns), not from a test that counts bytes.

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
    lengths) but not the capacity tests here; one that maps every level to 6 passes the round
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
    it, Behavior item 2), and so are deflate's `BadParam` arm and `Done` guard (item 3).
  - Filters, gates, parsers: none added; the status table above has one test per row the
    adapter can reach (`Done`, truncated with and without output, `HasMoreOutput` at the cap,
    `Failed`).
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
(specs/tooling/bench.md). The output copy on growth costs at most twice the output in bytes
copied.

## Tests
- `crates/jpdf-backends/src/flate/tests.rs`:
  - `passes_the_flate_conformance_suite`: `jpdf_traits::conformance::flate::run` for both traits;
  - `inflate_capacity_stays_within_the_cap_at_the_exact_boundary`,
    `deflate_capacity_stays_within_the_cap_at_the_exact_boundary`: at the cap passes with
    capacity ≤ cap, one below fails, for sizes 0, 1, 4095, 4096, 4097, 8193, 20 000, 65 537 and
    300 000 (inflate) and 0, 1, 5000, 70 000 and 300 000 (deflate), text and noise, both formats;
  - `inflate_capacity_is_bounded_by_the_output_when_the_cap_is_large`;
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
  equal to the output); inflate of 20 000 zeros (8 reads: the 4096-byte first buffer, the
  checkpoints of four passes, growths of 4096, 8192 and 16 384 bytes) and of 3000 bytes of
  noise (a first buffer twice the input).
- `tools/jpdf-testgen/src/flate.rs`: the template's stored-block layout byte for byte, and the
  seeds' stream fingerprints, both read once with CPython's `zlib.decompress(…, -15)`.
- Fuzz: `fuzz/fuzz_targets/backend_flate.rs` (specs/tooling/fuzz.md): raw, zlib and templated
  inflate under a 1 MiB cap (a result with capacity over the cap is a crash), then a deflate
  round trip that must return the input. `cargo xtask fuzz --seconds 20 --target
  backend_flate` reached 1677 edges from the 4 seeds (789 at start), with no crash. When the
  templated stream decodes completely to `n` bytes (`n` ≥ 1, at most about 264 KB for a
  4096-byte input), it is inflated again at the cap `n` (must be the same bytes, capacity
  within `n`) and `n − 1` (must be `LimitExceeded("output")`).
