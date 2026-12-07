# Stream filters: the decode pipeline

Area: syntax
ISO 32000-2 clauses: §7.3.8.2 (`/Filter`, `/DecodeParms`, `/F`; Table 5), §7.4.1 (standard
filters, Table 6), §7.4.2 (ASCIIHexDecode), §7.4.3 (ASCII85Decode), §7.4.5 (RunLengthDecode),
§8.9.7 (the inline-image abbreviations, Table 92)
Journeys: none directly (no UI); every journey that shows page content needs it (content
streams, fonts and images are filtered)
Status: implemented (part 1 of 3: issue #572; FlateDecode, LZWDecode and the predictors are
#573 and #574)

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
   - ASCIIHexDecode, ASCII85Decode and RunLengthDecode are decoded (item 3).
   - The first image filter (CCITTFaxDecode, JBIG2Decode, DCTDecode, JPXDecode) stops the
     pipeline. `Decoded::rest` holds it and every stage after it, with their parameters, and
     `Decoded::data` holds the bytes decoded so far: M2 decodes them with the image's own
     dictionary (#447 to #450).
   - FlateDecode and LZWDecode are `Unsupported` until #573 and #574 add them; Crypt is
     `Unsupported` until the security handler's crypt filters (#581).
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
4. **`DecodeBudget`** holds what is left of `Limits::max_decoded_bytes_per_document` for one
   document (`DecodeBudget::new(&limits)`, kept by the caller across calls; neither `Copy` nor
   `Clone`, so a charge can't be lost on a copy).

### Consensus behavior (CONSTITUTION 17)
Real files break these encodings (a missing EOD marker, a leading `<~`, a RunLength stream cut
short, a `/DecodeParms` array of the wrong length, an abbreviated filter name). Each lenient
reading is a tolerance (P11), which P14 (ADR 0025) admits only as an exact pattern measured
against qpdf and mutool over its whole neighborhood, with a committed script and table. This
part ships none: every such input is `Malformed`, and the measurement is #985. Refusing is
safe meanwhile, since nothing on the open path decodes yet. Issue #572's text asked for `<~` to
be read leniently; it is refused here for that reason (ADR 0025; the same choice as PR #947's
lesson, ops/lessons/engine.md).

## Persistence
Read-only: nothing is written. The writer (M6) encodes with its own filters.

## Undo
None (read-only).

## Errors
`FilterError` (typed, hand-written `Display`, no `Box<dyn Error>`):
- `Malformed { what, offset }`: the dictionary (offset 0) or a stage's input (the offset in that
  stage's input) breaks §7.3.8.2 or §7.4. `what` names the filter and the rule.
- `LimitExceeded(which)`: `"filters per stream"`, `"decoded bytes per stream"`,
  `"decoded bytes per document"` or `"memory"`.
- `Unsupported(what)`: `/F`, an indirect `/Filter` or `/DecodeParms`, FlateDecode, LZWDecode,
  Crypt.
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
  whole output compared, and n − 1), `the_count_stops_at_the_cap_before_reading_further`.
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
  decodes a 2-byte output, 1 byte is `LimitExceeded("memory")` after the charge).
- **Chain length:** `MAX_FILTERS` (16) stages; 16 passes, 17 is `LimitExceeded`
  (`chain_length_at_the_bound_and_one_past`). Not a `Limits` field: it bounds a fixed array,
  and each stage's output is already charged to the document budget.
- **Memory (P8, ADR 0017):** the one runtime-sized allocation is each stage's output buffer,
  through `jpdf-mem` (`mem::zeroed`, `try_filled`, exact capacity), refused with
  `LimitExceeded("memory")`. It never grows (no reallocation, specs/core/memory-budget.md's
  requirement on jpdf-filters) and its capacity equals its length (checked in
  `stages_run_in_order_and_each_output_is_charged`). At most two stage buffers are alive at
  once (a stage's input and its output), each within the per-stream cap (128 MiB at the
  defaults), so 256 MiB together. That fits the decode phase's 384 MiB term only because no
  image decoder runs during the pipeline; the image path keeps every allocated input and
  intermediate buffer within the shared 128 MiB allowance instead, while an input borrowed
  from the file is not charged, as `ImageInputBudget` says (Requirements on future callers).
  The decoder loops allocate nothing (the filling pass writes into the buffer), so they need no
  `checkpoint()`. The raw bytes are borrowed from the file.
- **Time:** each pass is linear in its input (a repeat run is counted, not looped byte by byte,
  in the counting pass). The first stage reads the raw bytes (at most the file); each later
  stage reads the output of the stage before it, which can be many times the file but is at most
  the per-stream cap. So one call reads at most the file plus `MAX_FILTERS` − 1 per-stream caps,
  twice; the document budget bounds the output across calls, not the input read (Per document).
- **Arithmetic:** the crate denies `clippy::arithmetic_side_effects`; counts use
  `checked_add`, offsets `saturating_add` within the input's length, and an ASCII85 group is
  computed in `u64` (at most 85⁵ − 1 < 2³³).

### Requirements on future callers
- **The image path (M2)** runs each image input's stages with `Limits::image_input_budget()`
  (specs/core/memory-budget.md: all inputs of one image decode share one allowance). It adds a
  cap parameter to `decode` (or a stage-at-a-time call) that lowers each stage's cap to
  `ImageInputBudget::cap`, and charges each output with `ImageInputBudget::charge_output`; the
  exact-capacity output here already meets "grow in chunks, never reserve speculatively".
- **FlateDecode and LZWDecode** (#573, #574) are stages in the same loop, charged the same way;
  a stage whose output length is not known before it runs (Flate through `jpdf_traits::Inflate`)
  gets the stage cap as its `DecodeLimits::max_output_bytes` and charges its output's capacity.
- **Crypt and decryption** (#581): decrypted output is charged as a stage's output (P12).
- **A caller with a resolver** (jpdf-cos) that wants indirect `/Filter` or `/DecodeParms` values
  resolves them into a direct dictionary first; this crate never resolves.
- **A lenient reading** of any item 3 rule comes with its P14 table (Consensus behavior).

## Security
- Hostile bytes reach only the three decoders and the chain reader; both are safe Rust with no
  panicking index (`get`, `get_mut`, iterators), no `unwrap` or `expect`.
- **Arithmetic:** `Count::add` uses `checked_add` and compares with the cap; `Fill::next`
  uses `checked_add` and `get_mut` (a fill past the counted length is an error, not a panic);
  RunLength offsets use `saturating_add` and are read through `get`; the ASCII85 group cannot
  overflow `u64`. No product of three factors.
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
  - A memory refusal swallowed: `a_refused_allocation_is_the_memory_limit_after_the_charge`
    installs a gauge that refuses every charge and expects `LimitExceeded("memory")`; a
    production build that charged another meter than the process's fails
    `tests/global_meter.rs`.
- **Near misses:** each refusal row has an accepted neighbor that differs in the place the rule
  reads (`4>` vs `4g>`, `5sb~>` vs `5~>`, `z~>` vs `5z~>`, `5l~>` vs `5l~ >`, `s8W-!` vs
  `s8W-"`, `\x80` vs empty, `\x00a\x80` vs `\x00a`, a dictionary `/DecodeParms` with one filter
  vs two, an array of the right length vs one short and one long, an array after a one-name
  `/Filter` array vs after a name, `/F null` vs `/F /x`, `/F null /F /x` vs `/F /x`, `Crypt`
  first vs second).
- **What these tests can't see:** the process's real allocations (covered by `jpdf-mem`'s
  admission and, once the pipeline is on the jpdf-cli path, the limits harness, P8); inputs the
  tables don't list are #986's fuzz target's.

## Accessibility
None (no UI).

## Platforms
Same on every platform; the crate has no platform code (the document budget is `u64`, as
`Limits` has it, and a count is converted with `u64::try_from`).

## Performance
Two linear passes per stage plus one zero-fill of the output; no reallocation. Not measured
yet: the decoders are not on any hot path until content streams are decoded (M3).

## Tests
- `crates/jpdf-filters/src/tests.rs`: the chain (`filter_entry_shapes`, `decode_parms_shapes`,
  `chain_length_at_the_bound_and_one_past`,
  `every_standard_filter_is_read_by_its_full_name_only`); each decoder's accepted and refused
  inputs (`ascii_hex`, `ascii85` with vectors from CPython's `base64.a85encode`, `run_length`);
  the pipeline and its limits (the tests named in Limits,
  `the_first_image_filter_stops_the_pipeline`, `filters_not_decoded_yet_are_unsupported`,
  `an_empty_chain_borrows_the_raw_bytes_and_charges_nothing`, `errors_display`).
- `crates/jpdf-filters/src/mem.rs`: every `MemError` is `LimitExceeded("memory")`.
- `crates/jpdf-filters/tests/global_meter.rs`: the public API under the process's gauge.
- Fuzz: #986 (part 2 of #572) adds the `filters` target, with a structure template that
  encodes the fuzz bytes with each filter and checks they decode back at their exact output cap.
