# Stream filters: the decode pipeline

Area: syntax
ISO 32000-2 clauses: §7.3.8.2 (`/Filter`, `/DecodeParms`, `/F`; Table 5), §7.4.1 (standard
filters, Table 6), §7.4.2 (ASCIIHexDecode), §7.4.3 (ASCII85Decode), §7.4.4.2 (LZWDecode),
§7.4.4.3 and Table 8 (LZWDecode and FlateDecode parameters), §7.4.4.4 (predictors), §7.4.5
(RunLengthDecode), §8.9.7 (the inline-image abbreviations, Table 92)
Journeys: none directly (no UI); every journey that shows page content needs it (content
streams, fonts and images are filtered)
Status: implemented (parts 1 and 2 of 3: issues #572 and #573; FlateDecode is #574)

## Behavior
Issue #572 (PLAN.md §8, M1 "all filters"). Before it, `crates/jpdf-filters` was an empty crate
root. A stream's raw bytes come from `XrefDocument::stream_data` (specs/core/streams.md); this
crate decodes them. Nothing on the open path or in `jpdf-cli` calls it yet.

1. **The chain** (`jpdf_filters::chain(&Dict) -> Result<Chain, FilterError>`). Reads the stream
   dictionary through `Dict::get`, with a null answer read as no entry (§7.3.7). So a repeated
   key reads as the dictionary rebuilt from `Dict::get`'s answer (P22): `/F null /F /x` has no
   `/F` (the first entry, a null, is the answer), as `/F null` has none:
   - `/F` present (the data is in an external file, §7.3.8.2): `Unsupported`. jpdf never opens
     another file (CONSTITUTION 7).
   - `/Filter` absent or null: no filter. A name: one filter. An array: its names in order, the
     first decoding first; an empty array is no filter. More than `MAX_FILTERS` (16) names:
     `LimitExceeded("filters per stream")`. A reference, as the value or as an array element:
     `Unsupported("indirect /Filter")`. Any other value or element (a string, a number, null
     inside the array): `Malformed`. A name that is not one of Table 6's ten full names
     (case-sensitive): `Malformed("unknown filter name")`. Table 92's abbreviations (`AHx`,
     `Fl`, ...) are valid only in inline images, so a stream that uses one names an unknown
     filter. `Crypt` anywhere but first (§7.4.10): `Malformed`, as soon as it is read.
   - `/DecodeParms` is read only when the chain has a filter. Absent or null: every filter has
     its defaults. A dictionary: the only filter's parameters; with two or more filters,
     `Malformed`. An array, only when `/Filter` is an array: one entry per filter, each a
     dictionary or null; another length is `Malformed`, and so is an array after a `/Filter`
     name (Table 5: a single filter takes its dictionary itself). A reference, as the value or
     as an element: `Unsupported("indirect /DecodeParms")`. Any other value or element:
     `Malformed`.
   - The chain is a fixed array of `MAX_FILTERS` stages (filter and parameter dictionary,
     borrowed from the dictionary): reading it allocates nothing.
2. **The pipeline** (`jpdf_filters::decode(&Chain, raw, &Limits, &mut DecodeBudget) ->
   Result<Decoded, FilterError>`). Runs the stages in order:
   - ASCIIHexDecode, ASCII85Decode, RunLengthDecode and LZWDecode are decoded (item 3).
     LZWDecode's parameters are read (item 4) before its stage runs, and its predictor, if any,
     runs as a step of the same stage (item 4).
   - The first image filter (CCITTFaxDecode, JBIG2Decode, DCTDecode, JPXDecode) stops the
     pipeline. `Decoded::rest` holds it and every stage after it, with their parameters, and
     `Decoded::data` holds the bytes decoded so far: M2 decodes them with the image's own
     dictionary (#447 to #450).
   - FlateDecode is `Unsupported` until #574 adds it; Crypt is `Unsupported` until the
     security handler's crypt filters (#581).
   - With no stage run (an empty chain, or an image filter first), `data` borrows the raw bytes
     and nothing is charged.
   - Each decoding stage runs its decoder twice over its input with the same code: a counting
     pass that keeps no output and stops as soon as the count would pass the stage's cap, then
     a filling pass into a buffer allocated at exactly the counted length. In between, the
     count is charged to the document's budget, then the buffer is allocated through
     `jpdf-mem`. The previous stage's buffer is dropped once the new one is written.
3. **The decoders.** Each follows its clause exactly; what follows its end-of-data marker is not
   read. Every deviation is `Malformed` with the offset in the stage's input (no tolerance yet:
   see Consensus behavior).
   - **ASCIIHexDecode** (§7.4.2): pairs of hexadecimal digits (`0`–`9`, `a`–`f`, `A`–`F`), white
     space (Table 1: NUL, HT, LF, FF, CR, SP) ignored anywhere, `>` ends the data. An odd final
     digit is followed by an implied `0` (`4>` gives 0x40). `Malformed`: any other byte (VT,
     0x0B, included), or no `>`.
   - **ASCII85Decode** (§7.4.3): five characters `!` (0) to `u` (84) give four bytes, base 85
     with the first character most significant; `z` in place of a whole group gives four zero
     bytes; white space ignored; `~>` ends the data. A final partial group of n characters (2 to
     4) is padded with `u` and gives its first n − 1 bytes. `Malformed`: any other byte, `z`
     inside a group, a group or padded final group above
     2³² − 1, a final group of one character, `~` not followed at once by `>`, or no `~>`. A
     leading `<~` is refused by these rules: `<` is a base-85 digit, so `<~5l~>` is "~ not
     followed by >" at offset 1.
   - **RunLengthDecode** (§7.4.5): a length byte L; for L in 0–127 the next L + 1 bytes are
     copied; for L in 129–255 the next byte is repeated 257 − L times; L = 128 ends the data.
   `Malformed`: a run cut short by the end of the input, or no 128.
   - **LZWDecode** (§7.4.4.2): codes packed high-order bit first. 256 clears the table, 257
     ends the data (what follows is not read), 0 to 255 are single bytes, and entries from 258
     on are added as the data is read: each code read after another (since the start or a
     clear) adds the previous code's string followed by the first byte of this code's string.
     A code below the next free entry outputs its string; the code equal to it (the "KwKwK"
     case) outputs the previous code's string plus that string's first byte. Codes are 9 bits
     wide, 10 from the code after entry 511 is created, 11 after 1023 and 12 after 2047, never
     more; `/EarlyChange 1` (the default) makes each change one code earlier. The decoder
     creates an entry one code after the encoder does, so it reads 10-bit codes once it holds
     511 entries with `/EarlyChange 1` and 512 with 0 (`lzw::width`). `Malformed` (offset: the
     byte holding the code's first bit, or the input's length for a missing 257): a code past
     the table (above the next free entry, or equal to it with no code before it since the
     start or a clear), a code that would add an entry to a full table (entry 4095 is the
     last) instead of a 256, or no 257 before the input ends, a last code cut short included.
4. **Parameters and predictors** (LZWDecode now; FlateDecode's #574 reads the same):
   - **Table 8's entries** are read from the stage's `/DecodeParms` dictionary (none: every
     default), each through `Dict::get` with a null answer read as no entry: `/Predictor` 1, 2
     or 10 to 15 (default 1), `/Colors` 1 or more (default 1), `/BitsPerComponent` 1, 2, 4, 8
     or 16 (default 8), `/Columns` 1 or more (default 1), `/EarlyChange` 0 or 1 (default 1).
     Every entry is checked, also when `/Predictor` 1 leaves the layout entries unused. A value
     out of range is `Malformed` naming the entry, another type than an integer `Malformed`
     ("/DecodeParms entry is not an integer"), a reference `Unsupported("indirect /DecodeParms
     entry")`. Other keys are not read. The entries are read before the stage's data, so a bad
     entry is reported whatever the data.
   - **The row layout** (§7.4.4.4): a row is `/Columns` sample groups of `/Colors` samples of
     `/BitsPerComponent` bits, rounded up to a whole byte, computed in `u64` with checked
     multiplication. A PNG input row has one more byte, its algorithm byte, first. A row whose
     size passes `u64` or `usize` is longer than any input. The output length is a whole
     number of rows times the row size, so no row-sized buffer exists: the only allocation is
     the output, after its count is checked against the cap.
   - **The predictor step** runs on LZWDecode's output with the same sequence as a stage
     (count up to the cap, charge, allocate exactly, fill), its cap taken after LZWDecode's
     charge. `Malformed` (offsets in LZWDecode's output): a PNG row whose algorithm byte is
     above 4 (its offset), or a last row cut short, a row longer than the whole output
     included (the offset of its first byte). An empty input gives an empty output, whatever
     the row size.
   - **PNG** (`/Predictor` 10 to 15; the value only says PNG, each row's first byte picks its
     algorithm): 0 None, 1 Sub, 2 Up, 3 Average, 4 Paeth, as the PNG specification defines
     them, with a left distance of one sample group's bytes rounded up, at least 1, and a zero
     row above the first. Arithmetic is modulo 256; Paeth's ties go to the left byte, then the
     byte above.
   - **TIFF** (`/Predictor` 2): in each row, each sample from the `/Colors`-th on adds the
     sample `/Colors` before it, modulo 2^`/BitsPerComponent` (16-bit samples are big-endian).
     The bits after a row's last sample are set to zero: qpdf 12.4.2 and mutool 1.28.6 both
     output them so (2026-12-07, checked by hand; the probe is not committed, and #997's
     committed script will cover it), and ISO 32000-2 gives them no value.
5. **`DecodeBudget`** holds what is left of `Limits::max_decoded_bytes_per_document` for one
   document (`DecodeBudget::new(&limits)`, kept by the caller across calls; neither `Copy` nor
   `Clone`, so a charge can't be lost on a copy).

### Consensus behavior (CONSTITUTION 17)
Real files break these encodings (a missing EOD marker, a leading `<~`, a RunLength stream cut
short, a `/DecodeParms` array of the wrong length, an abbreviated filter name). Each lenient
reading is a tolerance (P11), which P14 (ADR 0025) admits only as an exact pattern measured
against qpdf and mutool over its whole neighborhood, with a committed script and table. This
part ships none: every such input is `Malformed`, and the measurement is #985. Refusing is
safe meanwhile, since nothing on the open path decodes yet. The same holds for LZWDecode and the
predictors (part 2): a missing 257, a code past the table, a full table with no 256, a PNG
algorithm byte above 4, a last row cut short and an out-of-range or mistyped Table 8 entry are
`Malformed`, and their measurement is #997. Issue #573's text asked for a code past the table to
be read as the consensus engines do; it is refused for the same reason. Every accepted input in
the tests that qpdf and mutool were run on (tests_lzw.rs names them) is read as both engines read
it. Issue #572's text asked for `<~` to
be read leniently; it is refused here for that reason (ADR 0025; the same choice as PR #947's
lesson, ops/lessons/engine.md).

## Persistence
Read-only: nothing is written. The writer (M6) encodes with its own filters.

## Undo
None (read-only).

## Errors
`FilterError` (typed, hand-written `Display`, no `Box<dyn Error>`):
- `Malformed { what, offset }`: the dictionary (offset 0) or a stage's input (the offset in that
  stage's input; for a predictor, in LZWDecode's output) breaks §7.3.8.2 or §7.4. `what` names
  the filter and the rule.
- `LimitExceeded(which)`: `"filters per stream"`, `"decoded bytes per stream"`,
  `"decoded bytes per document"` or `"memory"`.
- `Unsupported(what)`: `/F`, an indirect `/Filter` or `/DecodeParms`, an indirect entry of a
  `/DecodeParms` dictionary that is read (item 4), FlateDecode, Crypt.
No message holds stream bytes. The engine maps these to its own errors when it calls the
pipeline (not yet).

## Limits
- **Per stream, per stage:** a stage's output is at most `Limits::decode_limits(remaining)
  .max_output_bytes`, the smaller of `max_decoded_bytes_per_stream` and what the document
  budget has left. The counting pass stops at that cap before the buffer exists (so a bomb is
  read only up to the byte that passes it), and the error names the limit that set the cap: the
  per-stream one when it is the smaller or equal, else the document's. Tests:
  `each_decoder_at_the_output_caps_and_one_past` (each decoder at n and n − 1 for both limits,
  and the tie), `a_later_stage_has_the_per_stream_cap_too` (the second stage of a chain at n,
  whole output compared, and n − 1), `the_count_stops_at_the_cap_before_reading_further`,
  `the_lzw_count_stops_at_the_cap` (LZWDecode's cap before a bad code, and the code before the
  cap). The predictor step's cap is taken after LZWDecode's charge:
  `the_predictor_step_is_charged_and_capped` (8 LZWDecode bytes then 6 predicted bytes: a
  document budget of 14 decodes with nothing left, 13 fails at the predictor, 7 at LZWDecode;
  per-stream caps of 8 and 7; no predictor charges 8 only). The predictor's output is never
  longer than its input, so it can exceed only the document budget's cap, and its refusal
  always names the document limit.
- **Per document:** every stage's output is charged to `DecodeBudget` before its buffer is
  allocated, so `max_decoded_bytes_per_document` bounds the bytes all of the document's stages
  produce, across calls and stages. It charges output only: input a stage reads without output
  (white space) costs nothing, so the input read across calls is bounded only by how often the
  caller decodes (each call reads at most `MAX_FILTERS` stage inputs twice, Time). A stage
  that fails after its count keeps its charge (a refused allocation) and the stages before it
  keep theirs; a stage over its cap is refused before any allocation or charge. Tests:
  `the_document_budget_spans_stages_and_calls`, `a_malformed_stage_keeps_the_charges_before_it`,
  `a_refused_allocation_is_the_memory_limit_after_the_charge` (over the cap with a gauge that
  refuses every allocation and counts its reads: the cap's error, no gauge read and nothing
  charged; under the cap, the memory error after a read), and
  `crates/jpdf-filters/tests/global_meter.rs` (the process's meter: a soft cap of 2 bytes
  decodes a 2-byte output, 1 byte is `LimitExceeded("memory")` after the charge), and
  `a_refused_predictor_allocation_is_the_memory_limit` (a gauge refusing only its second read,
  the predictor's buffer: the memory error after exactly 2 reads; without the predictor, 1).
- **Chain length:** `MAX_FILTERS` (16) stages; 16 passes, 17 is `LimitExceeded`
  (`chain_length_at_the_bound_and_one_past`). Not a `Limits` field: it bounds a fixed array,
  and each stage's output is already charged to the document budget.
- **Memory (P8, ADR 0017):** the one runtime-sized allocation is each stage's output buffer, through
  `jpdf-mem` (`mem::zeroed`, `try_filled`, exact capacity), refused with `LimitExceeded("memory")`.
  It never grows (no reallocation, specs/core/memory-budget.md's requirement on jpdf-filters) and
  its capacity equals its length (checked in `stages_run_in_order_and_each_output_is_charged`). The
  predictor step's output is allocated the same way. At most two stage buffers are alive at once (a
  stage's input and its output; for LZWDecode with a predictor, LZWDecode's input is dropped before
  the predictor's output is allocated, so its input and output, then its output and the
  predictor's), each within the per-stream cap (128 MiB at the defaults), so 256 MiB together. That
  fits the decode phase's 384 MiB term only because no image decoder runs during the pipeline; the
  image path keeps every allocated input and intermediate buffer within the shared 128 MiB allowance
  instead, while an input borrowed from the file is not charged, as `ImageInputBudget` says
  (Requirements on future callers). The decoder loops allocate nothing (the filling pass writes into
  the buffer), so they need no `checkpoint()`. LZWDecode's code table and string buffer are fixed
  arrays on the stack (4096 entries of 5 bytes, and 4096 bytes: 24 KiB), and the predictors keep no
  row buffer (the row above is read from the output). The raw bytes are borrowed from the file.
- **Time:** each pass is linear in its input and output (a repeat run is counted, not looped byte by
  byte, in the counting pass; an LZW code's string is rebuilt by walking its entries, one step per
  output byte, and the counting pass stops at the first string that passes its cap, at most 3839
  bytes of work past it; a predictor step reads each input byte once, a TIFF sample twice). The
  first stage reads the raw bytes (at most the file); each later stage reads the output of the stage
  before it, which can be many times the file but is at most the per-stream cap. So one call reads
  at most the file plus `MAX_FILTERS` − 1 per-stream caps, twice; the document budget bounds the
  output across calls, not the input read (Per document).
- **Arithmetic:** the crate denies `clippy::arithmetic_side_effects`; counts use
  `checked_add`, offsets `saturating_add` within the input's length, an ASCII85 group is
  computed in `u64` (at most 85⁵ − 1 < 2³³), the LZW bit reader holds at most 19 bits in a
  `u32`, and a predictor row's size is `checked_mul` in `u64` (item 4).

### Requirements on future callers
- **The image path (M2)** runs each image input's stages with `Limits::image_input_budget()`
  (specs/core/memory-budget.md: all inputs of one image decode share one allowance). It adds a
  cap parameter to `decode` (or a stage-at-a-time call) that lowers each stage's cap to
  `ImageInputBudget::cap`, and charges each output with `ImageInputBudget::charge_output`; the
  exact-capacity output here already meets "grow in chunks, never reserve speculatively".
- **FlateDecode** (#574) is a stage in the same loop, charged the same way; its output length
  is not known before it runs (Flate through `jpdf_traits::Inflate`), so it gets the stage cap
  as its `DecodeLimits::max_output_bytes` and charges its output's capacity. It reads its
  parameters with `predict::parms` (`/EarlyChange` unused) and runs the predictor step after
  it as LZWDecode does.
- **Crypt and decryption** (#581): decrypted output is charged as a stage's output (P12).
- **A caller with a resolver** (jpdf-cos) that wants indirect `/Filter` or `/DecodeParms` values
  resolves them into a direct dictionary first; this crate never resolves.
- **A lenient reading** of any item 3 or item 4 rule comes with its P14 table (Consensus
  behavior; #985, #997).

## Security
- Hostile bytes reach only the four decoders, the predictors and the chain and parameter
  readers; all are safe Rust with no panicking index (`get`, `get_mut`, iterators, chunks of a
  checked nonzero size), no `unwrap` or `expect`.
- **Arithmetic:** `Count::add` uses `checked_add` and compares with the cap; `Fill::next`
  uses `checked_add` and `get_mut` (a fill past the counted length is an error, not a panic);
  RunLength offsets use `saturating_add` and are read through `get`; the ASCII85 group cannot
  overflow `u64`. The predictor row size is the one product of three factors
  (`/Colors` × `/BitsPerComponent` × `/Columns`), each `checked_mul`; past `u64` or `usize` the
  row is longer than any input (`png_row_errors`'s `Columns` 2⁶² and `i64::MAX` rows).
- **What broken implementation still passes?**
  - A decoder that ignores its end-of-data marker and reads on: caught by the "what follows is
    not read" rows (`41>zz`, `5l~>garbage`, `\x01ab\xfec\x80rest`).
  - Counting and filling that disagree (a sink writing more or fewer bytes than it counted):
    both passes run the same parsing code and only the sinks' `put` and `repeat` differ;
    every accepted row and the stage-2 at-cap row compare the whole output.
  - A cap checked after allocating, or on the wrong side by one: each decoder has an at-cap
    and a one-below row for both limits; the early-stop test fails if the count reads past the
    cap (it would report the later `Malformed`).
  - A document budget not charged, charged once per call instead of per stage, or not kept
    across calls: `the_document_budget_spans_stages_and_calls` (stage 2 refused after stage 1's
    charge, a later call refused at 0, the remaining value pinned with literals).
  - A wrong limit name in the error: the tie row pins the per-stream name, the document rows
    the document's.
  - Filters run in reverse order: `stages_run_in_order_and_each_output_is_charged` runs both
    orders and gets different, pinned outputs.
  - The image stop returning only the image filter, or dropping or shifting parameters: the
    test checks `rest` after an ASCIIHexDecode stage against literal stages (DCTDecode with
    `<< /Q 1 >>`, then FlateDecode with `<< /R 1 >>`), and against the whole chain for each of
    the four image filters first.
  - LZW widths off by one code, or `/EarlyChange` ignored: `code_widths_at_each_change` pins
    each change and the code before it for both values, and
    `round_trips_through_every_width_and_a_full_table` decodes 40 000 bytes through every
    width and two table clears for each value, the encoder's output pinned by size and FNV-1a
    and decoded by qpdf too; read with the other `/EarlyChange`, neither gives the data back.
  - The KwKwK code mishandled, or allowed right after a clear: `the_next_free_code`.
  - A full table that silently stops adding entries, or refuses a table that just filled: the
    encoder without clears, at every prefix around the fill point, is refused exactly when it
    writes a code past a full table (`a_full_table_needs_a_clear` asserts both kinds occur).
  - A PNG algorithm with the wrong neighbor, a wrong left distance, or Paeth's ties in another
    order: `png_algorithms`, `png_left_distance`, `paeth_picks` (each answer and both ties).
  - A TIFF predictor that crosses rows, mishandles the 16-bit carry or sub-byte samples, or
    keeps padding bits: `tiff_predictor` (each depth, the carry both ways, padding).
  - A predictor step not charged, or capped before LZWDecode's charge:
    `the_predictor_step_is_charged_and_capped`.
  - A memory refusal swallowed: `a_refused_allocation_is_the_memory_limit_after_the_charge`
    installs a gauge that refuses every charge and expects `LimitExceeded("memory")`; a
    production build that charged another meter than the process's fails
    `tests/global_meter.rs`.
- **Near misses:** each refusal row has an accepted neighbor that differs in the place the rule
  reads (`4>` vs `4g>`, `5sb~>` vs `5~>`, `z~>` vs `5z~>`, `5l~>` vs `5l~ >`, `s8W-!` vs
  `s8W-"`, `\x80` vs empty, `\x00a\x80` vs `\x00a`, a dictionary `/DecodeParms` with one filter
  vs two, an array of the right length vs one short and one long, an array after a one-name
  `/Filter` array vs after a name, `/F null` vs `/F /x`, `/F null /F /x` vs `/F /x`, `Crypt`
  first vs second; for part 2: codes 258 then 257 vs 65, 258, 257; 65, 259 vs 65, 258; 65, 66,
  260 vs 65, 66, 258; a clear then 258 vs 65 then 258; the ISO example cut by one byte vs whole;
  algorithm byte 5 vs 4; rows of 7 vs 8 bytes; and each Table 8 value at its range's edges:
  `/Predictor` 0, 1, 2, 3, 9, 10, 15, 16; `/Colors` and `/Columns` 0 vs 1;
  `/BitsPerComponent` 0, 1, 2, 3, 4, 8, 16, 32; `/EarlyChange` −1, 0, 1, 2).
- **What these tests can't see:** the process's real allocations (covered by `jpdf-mem`'s
  admission and, once the pipeline is on the jpdf-cli path, the limits harness, P8); inputs the
  tables don't list are #986's fuzz target's, and LZWDecode's and the predictors' are #996's.

## Accessibility
None (no UI).

## Platforms
Same on every platform; the crate has no platform code (the document budget is `u64`, as
`Limits` has it, and a count is converted with `u64::try_from`).

## Performance
Two linear passes per stage plus one zero-fill of the output; no reallocation. The predictor
step is a second such stage over LZWDecode's output. Not measured
yet: the decoders are not on any hot path until content streams are decoded (M3).

## Tests
- `crates/jpdf-filters/src/tests.rs`: the chain (`filter_entry_shapes`, `decode_parms_shapes`,
  `chain_length_at_the_bound_and_one_past`,
  `every_standard_filter_is_read_by_its_full_name_only`); each decoder's accepted and refused
  inputs (`ascii_hex`, `ascii85` with vectors from CPython's `base64.a85encode`, `run_length`);
  the pipeline and its limits (the tests named in Limits,
  `the_first_image_filter_stops_the_pipeline`, `filters_not_decoded_yet_are_unsupported`,
  `an_empty_chain_borrows_the_raw_bytes_and_charges_nothing`, `errors_display`).
- `crates/jpdf-filters/src/tests_lzw.rs`: LZWDecode (`the_iso_example_decodes`, §7.4.4.2's
  example; `code_widths_at_each_change`; `round_trips_through_every_width_and_a_full_table`;
  `the_next_free_code`; `no_eod_is_malformed`; `a_full_table_needs_a_clear`;
  `early_change_values`), Table 8 (`decode_parms_entries`), the predictors (`png_algorithms`,
  `paeth_picks`, `png_left_distance`, `png_row_errors`, `tiff_predictor`) and their limits (the
  tests named in Limits). The test LZW encoder writes each code at the width the decoder reads
  it with; its outputs and the predictor rows were checked against qpdf 12.4.2 and mutool
  1.28.6 on 2026-12-07 (the tests' comments say which), by hand: the probe is not committed,
  and #997's committed script will cover these readings too.
- `crates/jpdf-filters/src/mem.rs`: every `MemError` is `LimitExceeded("memory")`.
- `crates/jpdf-filters/tests/global_meter.rs`: the public API under the process's gauge.
- Fuzz: #986 (part 2 of #572) adds the `filters` target, with a structure template that
  encodes the fuzz bytes with each filter and checks they decode back at their exact output cap;
  #996 (part 2 of #573) adds LZWDecode and the predictors to it.
