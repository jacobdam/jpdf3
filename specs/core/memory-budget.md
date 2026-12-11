# Process memory: the cap, the charging rule, the measurement

Area: engine
ISO 32000-2 clauses: none (process memory, not PDF syntax; the image inputs below are §7.4.7, JBIG2Decode and its globals)
Journeys: none (no UI; protects every journey that opens a large or hostile file)
Status: implemented

## Behavior
Issue #520, ADR 0017 task 11 (docs/adr/0017-memory-architecture.md; principle P8). The judge runs
`jpdf-cli` under a 2 GiB address-space limit (ops/judge/CONTRACT.md); running out is a crash.
From #109 to this issue, this spec answered "does a hostile file fit?" with a **model**:
`jpdf_syntax::MemoryBudget` summed persistent terms, phase terms, a heap high-water term and a
256 MiB reserve over the default `Limits`, and every review of it found another uncounted case
(ADR 0017, The problem class). ADR 0017 replaced the model with a cap at the allocator, one
charging path and a measurement. This issue deletes `MemoryBudget` (crates/jpdf-syntax/src/budget.rs:
the type, its constants `PROCESS_BUDGET_BYTES`, `RESERVE_*`, `SPAN_ENTRY_BYTES`,
`PAGE_WALK_BYTES`, `PARSE_OBJECT_BYTES`, and its tests) and the model's other tests
(`parse_object_bytes_bound_real_objects` in xref.rs, `charged_budgets_do_not_exceed_the_process_budget`
in limits.rs). The safety of the process's memory is never argued from a sum of limits again.

1. **The cap.** A process that holds the engine installs `jpdf_alloc::CappedAlloc` as its global
   allocator. It counts the bytes Rust's allocator has handed out and refuses (returns null) a
   request that would take the count past the hard cap `H` = 1536 MiB; a front end may lower `H`,
   never raise it (`JPDF_MEM_CAP_MIB` for `jpdf-cli`). The fuzz targets use 1024 MiB. Details:
   specs/core/allocator.md; the fuzz targets: specs/tooling/fuzz.md.
2. **The charging rule.** In the non-test code of the crates under `crates/` and of
   `tools/jpdf-cli`, every allocation whose size is a runtime value goes through `jpdf-mem`
   (specs/core/memory-charging.md), which refuses it once the counted bytes plus live
   reservations plus the request would pass the soft cap `S = H − 128 MiB`. Code that allocates
   on its own (a third-party decoder) runs inside an `admit` reservation of its per-call limits,
   and every loop over input that allocates calls `checkpoint()`. A refused charge is
   `LimitExceeded("memory")` in each crate's error type; `jpdf-cli` prints
   `jpdf-cli: limit exceeded: memory` and exits 2. The migrations are specs/core/syntax-memory.md
   and specs/core/runtime-memory.md; `cargo xtask mem-lint` (specs/tooling/mem-lint.md) refuses
   the std allocating methods it lists in that code. The allocator's own refusal at `H` makes an
   infallible allocation abort; that is reached only by an allocation outside the path, and it is
   a crash, which the measurement and the fuzzers report.
3. **The measurement.** `cargo xtask limits` (specs/tooling/limits.md) runs `jpdf-cli` on hostile
   cases and records each case's counted peak and OS peak. A case fails when its counted peak
   passes its baseline (`ops/metrics/limits-peaks.json`, per platform and `--mib`) by more than
   `baseline / 10 + 1 MiB`, when the counted peak is 0, on Linux when its OS peak passes
   2 GiB − 64 MiB, and on macOS when its footprint passes 2 GiB − 64 MiB or its baseline `F` by
   more than `F / 4 + 16 MiB`. It runs at `--mib 64` in `cargo xtask ci linux` on every PR and at 500 MiB in the
   nightly, and at `--mib 64` in `cargo xtask ci macos` on pushes to main. The nightly also
   replays each fuzz corpus without a sanitizer under `ulimit -v 2097152`
   (specs/tooling/nightly.md item 13). What no case reaches is a missing case, never a missing
   term (P8, the process rule).
4. **The per-call bounds that stay** (ADR 0017 §2). `Limits` bounds the work and the output of
   one call, one parse, one job or one document (P1, P2); those fields no longer need to sum to
   2 GiB, and none goes up (CONSTITUTION 4). Two bounds the model introduced stay, since deleting
   either would loosen a limit:
   - the shared allowance of one image decode's inputs, `Limits::image_input_budget()` with
     `ImageInputBudget::charge_output` (#168, #187; Requirements on future code below);
   - the resolve cache's charge per allocator chunk, `alloc_bytes` in xref.rs (an 8-byte header,
     rounded up to 16, at least 32 bytes; specs/core/resolve-cache.md): with a charge per
     requested byte, the same 128 MiB retained budget would keep up to 32 times more one-byte
     allocations.
5. **Lowered defaults.** The defaults #109 and #146 lowered for the model stay lowered
   (CONSTITUTION 4 forbids only raising), pinned as literals with every other default the model
   summed (`lowered_defaults_are_pinned`):

   | Field | Before | Now | Lowered by |
   |---|---|---|---|
   | `max_objects_per_parse` | 2 000 000 | 1 048 576 (2^20) | #109; 2^20 still holds a flat `/Kids` of `max_pages` references (`per_parse_objects_hold_a_flat_page_tree`) |
   | `max_xref_entries` | 10 000 000 | 2 097 152 (2^21) | #109 (2^22), #146 |
   | `max_raster_working_bytes` | 1 GiB | 256 MiB | #109 (512 MiB), #146 |
   | `max_canvas_pixels` | 2^24 | 2^22 (a 2048 × 2048 tile) | #109 (2^23), #146 |
   | `max_retained_bytes_per_document` | 256 MiB | 128 MiB | #146 |
   | `max_string_bytes_per_parse` | 64 MiB | 32 MiB | #146 |
   | `max_decoded_bytes_per_stream` | 256 MiB | 128 MiB | #146 |

   The others the model summed are pinned at their values: `max_file_size` 512 MiB,
   `max_xref_sections` 1024, `max_pages` 1 000 000, `max_decode_working_bytes` 256 MiB. What the
   lowered values cost: objects past the smaller resolve cache are parsed again on every resolve,
   charged to the job's lexing budget, so such a file hits `LimitExceeded` from that budget
   sooner; an image whose output passes 128 MiB (7 000 × 7 000 RGB, 147 MB) is refused even when
   its working memory would fit.
6. **Gate.** No decode or raster phase runs on the jpdf-cli path until the first decode or raster
   phase adds its own hostile cases to the limits harness (for decode: #146's history with a
   maximal decode after it, a JBIG2 decode with page data and globals at their caps) and passes
   them on Linux and macOS, in the PR that changes the dependency gate's allowed set (ADR 0017,
   Requirements on future callers 3). #146 closed with the parse-only measurement (#517, the
   harness's `cache-history` case); the gate stays. Today parse is the only phase on that path.
   `tools/jpdf-cli/tests/dependency_gate.rs` enforces it on the package graph Cargo resolves for
   jpdf-cli (specs/tooling/cli-dependency-gate.md). It sees packages, not code: decode or raster
   code written inside an allowed crate still passes it.

**Requirements on future code.** ADR 0017's Requirements on future callers (every binary that
holds the engine installs `CappedAlloc`, a front end with several documents shares one cap,
backend adapters inside reservations, threads with a set stack size) hold as written there. This
list is the living rest of them (P8: a review finding about code that doesn't exist yet is
answered here or there, or added here in the same PR):
- **Phase outputs that outlive their phase are charged to `retained`, or dropped first.**
  `XrefDocument::resolve` returns an uncached `Arc` when the cache is full. A caller that keeps it
  past the call that needed it (a stream dictionary held while its stream decodes, a decoded
  content stream held while it is interpreted and rendered) charges it to the resolve cache's
  retained budget (one counter, #138) or drops it first. The page walk drops every handle before
  the next resolve.
- `jpdf-filters`: an output buffer never reallocates past the output cap. It reserves the cap (or
  a known length) up front or writes in fixed chunks, so it never holds 1.5 × the cap during a
  reallocation. FlateDecode's buffer is the miniz adapter's, which meets this with a known
  length (#1008): a first buffer from the input's length, and for a longer output a counting
  pass that allocates nothing, then one buffer of the counted length; it never grows a buffer
  (specs/core/backend-flate.md, Limits; specs/core/filters.md, Memory). Another `Inflate` a
  caller passes must meet it too (specs/core/filters.md, Requirements on future callers).
- **The inputs of one image decode share one 128 MiB allowance** (#168, audit 0003 CX.12).
  `Jbig2Decoder::decode` takes the page data and the decoded `/JBIG2Globals` at once. If each
  could fill the per-stream cap (both through Flate, say), one decode call would hold two caps of
  input (256 MiB) beside the decoder's 256 MiB of working bytes, where the per-call bound is one
  cap. So the caller (the future `jpdf-filters` image path) takes `Limits::image_input_budget()`
  once per image decode and runs each input's filter chain one stage at a time:
  - decryption is a stage like the filters: the cipher call gets the capped `DecodeLimits` too,
    and its output is charged like any stage output; a buffer the first stage reads that is
    already allocated (a cached decoded stream) is charged before the first stage runs;
  - every stage, the cipher included, keeps the **capacity** of its output buffer (and any
    buffers it holds at once while producing it) within the capped `max_output_bytes`, not just
    the bytes it returns: a cipher that checks the length and then grows a `Vec` block by block
    could hold more. Today's `DecodeLimits` checks are on lengths (the returned bytes; for
    AES-CBC decryption also the ciphertext) and don't bound buffer capacity; the image path's
    adapters must be checked against this at the exact cap when they land (#231);
  - each stage gets `ImageInputBudget::cap` applied to its `DecodeLimits`, so it fails with
    `LimitExceeded` before outgrowing what the buffers still alive left (the page data while the
    globals decode, an earlier stage's output while the next stage grows);
  - after the stage, the caller drops the stage's input buffer and gives its charge back with
    `ImageInputBudget::release` (clamped to the allowance). Release comes first (PR #232 R1.1):
    the output's capacity was already within the cap while the input was alive, so dropping the
    input first gives the copy the input's room too. With a 100-byte allowance, a 50-byte input
    and an output of capacity 50 holding 40, charging first leaves no room for the copy (50 stay
    charged for the rest of the chain); releasing first lets it copy and leaves 60;
  - then it charges the output with `ImageInputBudget::charge_output` (#187), which takes the
    `Vec` itself and charges its **capacity**, not its length (a 10-byte output left in a buffer
    reserved at the cap would otherwise hide 128 MiB, PR #186 R1.1). It gives spare capacity back
    only by copying the bytes into a new buffer of their length, and only when that length also
    fits in what remains after the capacity is charged: the old buffer's capacity and the new
    one's requested length are both charged before the new one is allocated (any capacity beyond
    the request is charged right after, or the copy is dropped). When the copy doesn't fit, the
    buffer keeps its whole capacity charged and the next stages get less room (a later stage
    that needs more than its reduced cap fails with `LimitExceeded`, never over the allowance).
    So on the image path a stage grows its output in chunks, never reserving the cap
    speculatively: a stage reserved at the whole allowance that wrote less leaves the rest of the
    chain nothing. A length the file declares (`/DL`) is an untrusted hint, not a known length (a
    stream can declare `/DL 134217728` and decode to ten bytes). Only a size the engine computed
    and checked against the limits may be reserved up front, and only for a stage whose output
    is the image samples themselves (the last stage of the chain, so never an earlier Flate or
    decryption stage, nor the Flate stage before `/JBIG2Decode` or `/DCTDecode`, whose output is
    encoded data): the decoded image size in bytes, ceil(width × components × bits per component
    / 8) × height (rows padded to whole bytes), computed with checked arithmetic after the image
    limits. A predictor stage's input size follows its own `/DecodeParms` (`/Columns`,
    `/Colors`, `/BitsPerComponent`, plus one tag byte per row for the PNG predictors; TIFF
    Predictor 2 adds none), not the image dictionary, so it grows in chunks like any other stage.
    A chunked output that must become one slice is copied into a buffer whose length the caller
    charges with `charge` **before allocating it**, alongside the chunks still alive (any
    capacity beyond the request is charged right after, and the buffer dropped if that doesn't
    fit); each chunk is released once dropped. That buffer is the stage's output and is already
    charged by its whole capacity, so the caller doesn't pass it to `charge_output` (that would
    charge it twice and refuse later stages early).

  So between stages every decoded buffer alive during the image decode is within the allowance.
  The copy that gives spare capacity back is inside the allowance too (#187): `charge_output`
  charges the new buffer at its requested length before allocating it, so the old buffer (at most
  what remained) and the new one together never pass it (an allocation larger than requested is
  charged only after it exists and dropped if the extra doesn't fit; std's `Vec<u8>` never
  returns one). It never calls `Vec::shrink_to_fit`, whose reallocation may copy uncharged and
  aborts the process if it fails; a failed `try_reserve_exact` just keeps the old buffer. Counted
  are requested capacities. An input held in its own buffer is charged even when it is cached (a
  cached globals stream is then counted in `retained` too: conservative). An input that borrows
  the file bytes (no filter before the image filter, no encryption) holds no buffer and is not
  charged, so the slices the decoder gets can be longer than 128 MiB together; the allowance
  bounds the buffers, not the slices. Single-input decoders (DCT, JPX, CCITT) follow the same
  steps for every allocating stage of their chain; at the backend call only the final input's
  charge is still live. Its buffers also go through `jpdf-mem`, so the process cap applies on
  top. `ImageInputBudget` and its tests exist, the call site does not, so the review of the JBIG2
  caller (M2, #231) must check it.
- `jpdf-render` and rasterizer adapters: geometry memory that grows with input (flattened edges,
  curve subdivision, dash output up to `max_path_segments`, the display-list commands) counts
  within `max_raster_working_bytes`. `jpdf-render` passes the adapter the working-bytes limit
  minus what its display list and geometry hold, and picks tiles small enough that `check_scene`
  passes. Decoded images a display list borrows are charged to `retained`.
- Font loading: a cached face charges its program (at most `max_font_program_bytes`, 64 MiB) to
  `retained`.
- A new structure that grows with input allocates through `jpdf-mem` (P8) and, if it lives as long
  as the document, is bounded by a `Limits` field or charged to `retained`. It gets no term
  anywhere: the measurement decides whether it fits.

## Persistence
Nothing is persisted.

## Undo
Not applicable.

## Errors
A refused charge: `LimitExceeded("memory")` (CLI exit 2, `jpdf-cli: limit exceeded: memory`).
The lowered defaults' errors: a file with more than 2 097 152 xref entries fails with
`LimitExceeded("cross-reference entries")` (exit 2); an object with more than 32 MiB of decoded
string and name bytes with `LimitExceeded("string bytes in one object")` (exit 2). A render target
larger than 2^22 pixels or over 256 MiB of working bytes, and a stream whose output passes
128 MiB, fail with `BackendError::LimitExceeded`. Once the image decode path exists, an image
decode whose decoded input buffers would hold more than 128 MiB between stages fails with
`BackendError::LimitExceeded` (#168): either a stage stops at the reduced cap (with its own
message, e.g. `"output"`) or `ImageInputBudget::charge` refuses a capacity larger than what
remains, with `"decoded bytes of one image decode's inputs"` (`charge` or `charge_output`). A
stage output whose spare capacity can't be copied out within the allowance is kept whole, so a
later stage of the same image may fail with one of these errors where a shrink would have let it
through (#187). Deleting the model changes no error and no exit code: it ran only in tests.

## Limits
- The cap, the soft cap and their exact-boundary tests: specs/core/allocator.md (`H`,
  `JPDF_MEM_CAP_MIB`) and specs/core/memory-charging.md (`S`, with a fake gauge). The
  measurement's failure rules and their exact-boundary tests: specs/tooling/limits.md.
- The lowered defaults (Behavior item 5):
  - `default_entry_limit_is_exact` (xref.rs): with the default limits and the document's entry
    count seeded below 2 097 152, the entry that reaches the limit is read and kept and the next
    is refused with the limit error after it is read, before it is kept, in one subsection or the
    next.
  - `default_canvas_limit_is_exact` (raster.rs): `check_scene` with `RasterLimits::default()`
    passes 2^22 pixels (2048 × 2048 and 2^22 × 1) and refuses 2^22 + 1 (and 2049 × 2048).
  - `default_working_bytes_limit_is_exact` (raster.rs): a 2048 × 2048 canvas with 15 layers is
    exactly 256 MiB and passes; one more clip is refused.
  - `default_string_bytes_limit_is_exact` (xref.rs): with the default limits, an array of two
    16 MiB strings (one literal, one hex) parses; with one more hex byte it is refused with
    `LimitExceeded("string bytes in one object")`.
  - `default_objects_per_parse_limit_is_exact` (xref.rs): with the default limits, an array plus
    2^20 − 1 integers (2^20 objects) parses and one integer more is refused.
    `flat_page_tree_at_max_pages_fits_one_parse` (xref.rs) parses a `/Pages` dictionary with
    1 000 000 references under the defaults.
  - `page_limit_boundary_opens_at_the_limit` (crates/jpdf-engine/tests/open.rs): 5 kids open with
    `max_pages` 5; `page_limit_is_enforced` refuses 5 with 4.
  - `max_retained_bytes_per_document` and `max_decoded_bytes_per_stream` have no exact-boundary
    test **at their default value**: their defaults are pinned as literals in
    `lowered_defaults_are_pinned` (limits.rs), the at-limit and one-past behavior is tested with
    explicit limits (`retained_budget_boundary_for_one_object` at the cost and one byte less, the
    decode suites' output-cap checks), and the check reads the field the same way whatever its
    value.
- The shared image-input allowance (#168): `default_image_input_allowance_is_exact` (limits.rs)
  charges 64 MiB of page data plus 64 MiB of globals (the whole 128 MiB) and then refuses one byte
  more; 64 MiB plus 64 MiB + 1 is refused. `image_inputs_share_one_allowance` checks the same with
  an explicit 100-byte allowance in both orders (60 + 40 and 40 + 60 pass, 60 + 41 and 41 + 60
  fail, a refused charge takes nothing), and `image_input_cap_lowers_only_the_output_cap` checks
  that the next stage gets only what remains (equal caps stay unchanged, odd counts: 69 charged,
  a cap of 31 stays 31, 32 comes down to 31) and that every other field passes through.
  `image_input_budget_charges_capacity`: a first input charged at a 100-byte capacity leaves a
  0-byte cap and refuses 1 byte; charged at 10 it leaves exactly 90.
  `image_input_budget_release_returns_dropped_stages`: with a 30-byte stage alive the next stage
  may reach 70, not 71; releasing it gives back 30, not 31; releases in either order give back
  exactly what was charged; over-release clamps at the allowance, also when it would pass it by
  exactly one byte. `ImageInputBudget::charge` subtracts with `checked_sub` and refuses on
  underflow, so a `usize::MAX` length is refused and charges nothing
  (`image_input_budget_saturates`, which also fills a `usize::MAX` allowance exactly).
- `charge_output` (#187): `charge_output_copies_only_when_both_buffers_fit` gives spare capacity
  back at exactly the room the copy needs (capacity 100 holding 10 bytes, 110 remaining: copied,
  100 left) and keeps the buffer one byte short of it (109: capacity 100 stays charged, 9 left).
  `charge_output_boundaries`: a buffer of exactly what remains is charged, one byte more is
  refused untouched and charges nothing; a full buffer is not copied; an empty one with spare
  capacity gives all of it back. `charge_output_charges_capacity_not_length`: 10 bytes at
  capacity 100 take the whole 100-byte allowance. `charge_output_in_a_two_stage_chain` runs the
  stage cycle above, release first: the R1.1 example copies and leaves 60, and charging before the
  release would leave 50.
- `alloc_bytes` saturates (`u64`): a saturated input rounds down to 0xFFFF_FFFF_FFFF_FFF0
  (unreachable, since a capacity never exceeds `isize::MAX`); `alloc_bytes_follow_glibc_chunks`
  pins the minimum, the header and the rounding at their boundaries (24 → 32, 25 → 48) and the
  saturation; `retained_cost_counts_every_allocation` pins the cost of each object kind as literals.

## Security
- Threat: a hostile file that drives every limit to its maximum at once must not exhaust the
  address space (a crash). Under the cap it ends with `LimitExceeded("memory")` (exit 2) once the
  charged bytes reach `S`; what passes outside the charging path, and what the allocator holds
  that the counter doesn't see (fragmentation, per-block overhead, retention after a free), is
  bounded only by the 512 MiB below 2 GiB and checked by the measurement's OS-peak and footprint
  rules on the cases it runs.
- Self-check:
  - Arithmetic: `ImageInputBudget` uses `checked_sub` (a refusal on underflow) and clamps
    releases; `alloc_bytes` is `saturating_*` on `u64`. The inputs are limits and capacities, not
    file data, but loose caller limits could be huge.
  - What broken implementation still passes? For the kept bounds: hand mutants of
    `ImageInputBudget` (cap raises instead of lowering, cap fills the other fields from the
    defaults, charge saturates instead of refusing, charge forgets to subtract, allowance doubled,
    release unclamped, release does nothing, release resets to the allowance, cap returns 0 when
    the caps are equal) each fail at least one test. The type is neither `Copy` nor `Clone`, so a
    charge on a copy can't be lost. Hand mutants of `charge_output` (charge the length, never
    copy, copy without the fit check, copy a full buffer, skip or ignore the capacity charge,
    forget to release the old buffer or release its length, keep the old buffer after the copy,
    charge the copy's whole capacity twice) each fail at least one test. The copy's allocation
    refused by the meter is tested (`mem_tests::the_output_copy_needs_its_length_exactly`,
    specs/core/runtime-memory.md); std's own refusal there takes the same branch but has no seam.
    Still passing: a caller that never uses the budget (decodes globals with plain
    `decode_limits`), calls `charge` with a length instead of `charge_output`, or releases a
    buffer it still holds (no caller exists yet; the JBIG2 caller's review checks it, #231); the
    two fallback paths where the copy's allocation returns more capacity than asked for (std
    returns exactly the request) or the copy's `extend_from_slice` fails (audit 0007 AC.4, #637):
    a version that skips the `release(len)` on either path passes every test. A mutant that leaks
    the old buffer (`mem::forget` instead of dropping it) while releasing its charge passes the
    unit tests; the harness would see such a leak only on a path one of its cases runs, and only
    past that case's baseline tolerance (no case runs this code: no caller exists yet).
  - The deleted model: its tests pinned arithmetic, not memory; no check of what runs reads
    `MemoryBudget` (it ran only in jpdf-syntax's tests), so deleting it loosens no limit. The
    defaults it summed stay pinned as literals (`lowered_defaults_are_pinned` now also pins
    `max_file_size`, `max_objects_per_parse`, `max_xref_sections` and `max_pages`), so raising
    one still fails a test.
  - What the tests can't see: an allocation history no harness case or fuzz input reaches; it is a
    missing case (ADR 0017, Not covered), and a finding about it with no measurement is a minor
    whose fix is a new harness case (P8, the process rule).
- Known gap: `read_capped` in jpdf-cli reserves the size from `stat`. A file that grows during the
  read (below `max_file_size`) makes the buffer grow through the charged `try_reserve`
  (`read_to_end` before #514), whose new capacity is the largest of the length needed, twice the
  old one and 8 bytes. While std reallocates, the old buffer is alive too, so the read holds at
  most `max + max(2 × max, 8)` bytes at the reallocation peak (specs/core/runtime-memory.md,
  Security): up to 3 × `max_file_size`, since 3 × holds for any limit of 4 bytes or more. The
  growth passes the meter, so past `S` it is refused with `LimitExceeded("memory")`. It needs a
  local attacker who can write to the file while we read it. Tracked in #141.

## Accessibility
Not applicable.

## Platforms
The cap and the charging path are the same on every target; the measurement runs on Linux (OS
peak) and macOS (footprint), and the macOS job runs on pushes to main only, so a macOS-only
regression is found after the merge (ADR 0017 §4). `alloc_bytes` follows glibc's chunks; macOS
and wasm allocators differ, and the charge is a cache policy there, not a measure of memory.

## Performance
Deleting the model costs nothing at run time (it ran only in tests). `alloc_bytes` adds a few
integer operations per allocation counted by `retained_cost`, which already walks the object once.

## Tests
- crates/jpdf-traits/src/limits.rs: `lowered_defaults_are_pinned` (now also `max_file_size`,
  `max_objects_per_parse`, `max_xref_sections`, `max_pages`), `per_parse_objects_hold_a_flat_page_tree`,
  `default_raster_limits_fit_the_working_bytes` (`check_scene`'s formula within the working
  bytes); `image_inputs_share_one_allowance`, `default_image_input_allowance_is_exact`,
  `image_input_cap_lowers_only_the_output_cap`, `image_input_budget_saturates`,
  `image_input_budget_charges_capacity`, `image_input_budget_release_returns_dropped_stages`
  (#168); `charge_output_charges_capacity_not_length`, `charge_output_copies_only_when_both_buffers_fit`,
  `charge_output_boundaries`, `charge_output_in_a_two_stage_chain` (#187).
- crates/jpdf-syntax/src/xref.rs: `default_entry_limit_is_exact`, `default_string_bytes_limit_is_exact`,
  `default_objects_per_parse_limit_is_exact`, `flat_page_tree_at_max_pages_fits_one_parse`,
  `trailer_with_duplicate_keys_is_trimmed_to_two_entries`, `alloc_bytes_follow_glibc_chunks`,
  `retained_cost_counts_every_allocation`, `retained_budget_boundary_for_one_object`.
- crates/jpdf-traits/src/raster.rs: `default_canvas_limit_is_exact`, `default_working_bytes_limit_is_exact`.
- crates/jpdf-engine/tests/open.rs: `page_limit_boundary_opens_at_the_limit`, `page_limit_is_enforced`.
- tools/jpdf-cli/tests/dependency_gate.rs: the Gate (#154; specs/tooling/cli-dependency-gate.md).
- The cap, the charging path, the lint and the measurement: the Tests sections of
  specs/core/allocator.md, specs/core/memory-charging.md, specs/core/syntax-memory.md,
  specs/core/runtime-memory.md, specs/tooling/mem-lint.md and specs/tooling/limits.md.
