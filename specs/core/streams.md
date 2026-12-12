# Stream objects

Area: syntax
ISO 32000-2 clauses: §7.3.8 (stream objects), §7.3.8.1 (`stream`, end-of-line markers,
`endstream`), §7.3.8.2 (`/Length`, direct or indirect), §7.3.10 (indirect objects)
Journeys: none directly (no UI); every journey that shows page content needs it (content streams,
images, fonts, object and cross-reference streams all start here)
Status: implemented

## Behavior
Issue #571 (PLAN.md §8, M1 "objects"). Before it, `XrefDocument::resolve` read only the value
of an indirect object, so a stream object resolved to its dictionary and its data was lost.

1. **The type.** `Object::Stream(Box<Stream>)`, with `Stream { dict: Dict, data: Range<usize> }`:
   the stream dictionary and the byte range of the raw (still encoded) data in the file. The data
   is not copied and not decoded; filters (§7.4) are later issues. The box keeps `Object` at 32
   bytes. `Object::as_stream` returns it; `as_dict` stays `None` for a stream (a caller that
   wants a stream's dictionary asks for the stream).
2. **Where streams come from.** Only `XrefDocument::resolve`: §7.3.8.1 says every stream is an
   indirect object. After the object's value, if the value is a dictionary and the next token
   (after white space and comments) is exactly the keyword `stream`, the object is a stream. The
   look-ahead charges at most 6 bytes of that token and looks at one more to see that it ends,
   so a long token there is not scanned; when it is not `stream`, the position goes back to the
   value's end, so the object's span is what it was before #571. A non-dictionary value
   followed by `stream` is that value (`[ ] stream` is an array).
3. **`XrefDocument::stream_data(&Stream) -> &[u8]`** returns the data's bytes from the file.
   A `Stream` from another document gives the bytes of this file in that range, or an empty
   slice when the range is out of bounds or backwards; it never panics.
4. **Data start** (§7.3.8.1: `stream` is followed by CRLF or LF). This is checked before an
   indirect `/Length` is read (item 6), so a stream without a marker is refused even when its
   length object would hit a limit (`a_missing_marker_is_found_before_the_length_is_read`).
   Read leniently exactly where the reference engines agree (ADR 0025 point 5). Let W be HT,
   LF, VT, FF, CR and SP. The data starts after `SP*` followed by one of: CR LF; LF; CR; a
   single HT or FF whose next byte is not in W; or, after at least one SP, a single VT whose
   next byte is not in W. Everything else after the spaces (data right after `stream`, a NUL,
   a tab or form feed followed by any byte of W, a VT followed by one) is read two ways by the
   engines (the table below, and the engine table under it), so the object is
   `Malformed("no end-of-line marker after stream")` at the byte where the marker was expected
   (the reading rule under the table). A regular byte right after `stream`, VT included,
   continues the keyword (`streamBT` is one token, §7.2.3), so that object is no stream
   (item 2). This start is a tolerance (P14) with its engine table: item 4's row in
   specs/core/recovery.md. Every accepted start but CR LF or LF right after `stream` reports
   `Tolerance::StreamDataStart` (#980).
5. **Data end, with a usable `/Length`.** `/Length` is used when it is an integer `n >= 0`
   (directly, or the value of the indirect object it references, item 6), the data
   `start..start + n` ends inside the file, and the bytes after it are any white space (Table 1)
   and then the bytes `endstream`, whatever follows them (`endstreamendobj` is accepted; no
   byte after them is read for the data). The data is then exactly `start..start + n`, even
   when it holds the bytes `endstream`. A regular byte right after them (§7.2.3: the keyword
   runs on) reports `Tolerance::EndstreamGlued` (#980); that one byte is looked at, not charged,
   and the rebuild scan's check doesn't look at it (specs/core/rebuild.md item 4).
6. **Indirect `/Length`** (§7.3.8.2). The referenced object's value is parsed (header checked;
   no overlap check, which only an outer read makes, specs/core/resolve-cache.md item 5)
   **without** looking for a stream body after it. So reading a length never
   reads another stream, and a length that names the stream itself, or names a stream whose own
   length names the first, can't recurse: each is a dictionary, not an integer, so it is
   unusable. A reference to the stream itself is answered without parsing anything. In an
   encrypted document the value goes through the handler (`Decryptor::decrypt_object`, ADR
   0022 point 7) as any parsed object does, and a handler error other than `Malformed` fails
   the stream's resolve. The value appends no span event and is not cached, an integer
   included: the stream's resolve may still fail, and a failed resolve leaves no span and no
   cache entry (specs/core/syntax-memory.md item 5); what the read noted (`OffsetBeforeToken`)
   is taken back with the stream's notes if it fails, and when the value is unusable. A later
   resolve of the length object parses it again. A free, missing or
   generation-mismatched reference (null, §7.3.10), a value that is not an integer (a real, a
   string, a reference, a dictionary), and a `Malformed` object (a header that doesn't match)
   are unusable. A `LimitExceeded` error while reading it is returned for the
   stream (limits are final, ADR 0021 point 3).
7. **Data end, recovered.** When `/Length` is missing, not an integer, unusable (item 6),
   negative, past the end of the file, or not followed by `endstream`, the data runs from its
   start to the first `endstream` after it, minus one end-of-line marker (CRLF, LF or CR) right
   before that keyword if it lies inside the data (§7.3.8.1 says the marker before `endstream`
   is not data). Only one marker is removed: `data\n\nendstream` keeps one LF. No `endstream`
   between the data's start and the end of the file is `Malformed("stream without endstream")`
   at the data's start. The dictionary is kept as written (its `/Length` is not corrected).
   A body read this way reports `Tolerance::StreamLengthRecovered` (#980).
8. **The object's span** runs from its header to just after `endstream` (an `endobj` is not
   required, as before). The data is inside the span, so an object listed at an offset inside a
   stream's data overlaps the stream (`Malformed("indirect objects overlap")`) in either resolve
   order within a job, as any two overlapping objects do.

### Consensus behavior (CONSTITUTION 17)
Each fixture below is object 4 (a page's `/Contents`) of a small file written by a script; its
raw data was read with `qpdf --show-object=4 --raw-stream-data` (qpdf 12.4.2) and
`mutool show -b <file> 4` (mutool 1.28.6), on 2026-12-04. The data is `BT /F1 12 Tf (Hi) Tj ET`
(23 bytes).

| Fixture | qpdf 12.4.2 | mutool 1.28.6 | jpdf (#571) |
|---|---|---|---|
| `/Length 23`, LF, CRLF, lone CR after `stream` | the 23 bytes | the 23 bytes | the 23 bytes (item 4) |
| spaces, then LF after `stream` | the 23 bytes | the 23 bytes | the 23 bytes (item 4) |
| `/Length 23`, `endstream` glued to the data | the 23 bytes | the 23 bytes | the 23 bytes (item 5) |
| `/Length 23`, `endstreamendobj` after the LF | 33 bytes, past the LF into `endstreamendobj` | the 23 bytes | the 23 bytes (item 5) |
| `/Length 34` over `endstreamx ` and the 23 bytes, then LF and `endstreamendobj` | 44 bytes (the data, the LF and `endstream`) | the 34 bytes | the 34 bytes (item 5) |
| no marker: `/Length 4`, `stream(ab)` or `stream  (ab)` | `(ab)` | `ab)` and the LF (drops the first byte) | `Malformed` (item 4) |
| `/Length 23`, a tab then LF after `stream` | the 23 bytes | the LF and the 23 bytes | `Malformed` (item 4) |
| `/Length 23`, a tab, a form feed, or a space and a tab, then the data | the 23 bytes | the 23 bytes | the 23 bytes (item 4) |
| `/Length 23`, a NUL then the data | the NUL, the 23 bytes and the LF (25) | the 23 bytes | `Malformed` (item 4) |
| a tab or form feed, then a tab, a form feed or a space, then the data (PR #756's R5.1) | starts after both bytes | starts after the first, so the data begins with the second | `Malformed` (item 4) |
| a tab then VT, then the data | starts after both bytes | starts after the tab | `Malformed` (item 4) |
| a tab then NUL, then the data | starts at the NUL | starts at the NUL | starts at the NUL (item 4) |
| a space then VT, then the data | starts after the VT | starts after the VT | starts after the VT (item 4) |
| `/Length` missing, a real, negative, past the end of the file, too short, or the stream itself | recovers, keeps the LF before `endstream` | recovers, removes the LF | recovers, removes the LF (item 7) |
| `/Length 28` (too long, inside the file, no `endstream` there) | recovers (24 bytes, keeps the LF) | warns "Length incorrect" and reads 204 bytes, to the end of the file | recovers, 23 bytes (item 7) |
| `/Length 5 0 R`, object 5 is `23` | the 23 bytes | the 23 bytes | the 23 bytes (item 6) |
| `stream` with the data glued on (`streamBT`) | not a stream | not a stream | not a stream (one token, item 2) |
| no `endstream` anywhere after the data: `/Length 28`, the data, then `\nendobj junk\nendobj` | 24 bytes | 206 bytes, to the end of the file | `Malformed` (item 7) |
| the same, `/Length 23`, the data, then `\nendstrea` and `\nendobj` | 33 bytes | 203 bytes, to the end of the file | `Malformed` (item 7) |

**The reading rule.** A stream is read when the file marks both ends of its data: the start
by an end-of-line marker after `stream` (after spaces), the end by `endstream`, either right
after a usable `/Length` or, when the length is unusable, the first one after the start
(item 7); a tab or form feed, or a VT after a space, before the data counts as the start's
mark where both engines read it so (item 4). A shape that lacks either mark (one of item 4's
refused starts, or no `endstream` after the data) is `Malformed`: for each one tested, the
engines read it differently (the table's rows), so there is no consensus to follow
(CONSTITUTION 17), and refusing reads nothing wrong. Where the engines differ on a marked
shape, we take the
reading that keeps to those marks:
- In the recovered rows, qpdf stops at the same `endstream` we do and keeps the end-of-line
  marker before it; we remove the marker, as §7.3.8.1 says (it is not data) and as mutool does
  where it recovers. On a too-long length that ends inside the file, mutool doesn't recover
  (it warns and reads to the end of the file); we follow qpdf, since a length that doesn't end
  at `endstream` is wrong and its bytes are not trusted.
- After a trusted length followed by `endstreamendobj`, mutool stops at that `endstream` and
  qpdf reads past it (33 and 44 bytes in the table). We follow mutool: the length and the
  `endstream` bytes right after it agree on where the data ends, and qpdf's reading runs into
  the keyword itself.

**The engine table (ADR 0025 points 2 and 4).** `crates/jpdf-syntax/tests/engines/stream_start.py`
builds item 4's neighborhood and records where qpdf 12.4.2 and mutool 1.28.6 start the data
(`tests/engines/stream_start.tsv`, 31,398 inputs, run on 2026-12-06): every one of the 256 byte
values after each of the 57 prefixes of 0 to 2 bytes over the six Table 1 bytes and VT
(14,592), and every sequence of 0 to 4 of those seven bytes (2,801), each followed by the data
with a regular first byte, `(` and `%`, and each again after eight spaces (16,806). The
engines agree on 1,084 of the 2,801 plain sequences, as ADR 0025 counted. The test
`the_data_starts_where_both_engines_start_it` (`crates/jpdf-syntax/tests/stream_start.rs`)
reads every row through `resolve` and asserts the table's outcome, not item 4's pattern: an
input both engines start at one offset starts there; any other is `Malformed`; one whose first
byte after `stream` is regular (3,489 rows) is no stream, and the engines never agree on those.
Rerun the script when an engine version changes and diff the table.

**ADR 0021, ADR 0025 and P11, P14.** Three readings here are tolerances. Item 4's start is new
(ADR 0025 point 5) and carries the engine table above. Item 7's recovered length (ADR 0021
point 7) and item 5's `endstream` with bytes glued after it (`endstreamendobj`: a token ends at
a delimiter or white space, §7.2.3; mutool reads it so, qpdf doesn't; ADR 0025 point 3's
framing exception) are exempt by name (ADR 0025 Requirements on future callers 1) and keep the
fixtures of the table above. Each has its row and its kind in specs/core/recovery.md (#980:
`StreamDataStart`, `EndstreamGlued`, `StreamLengthRecovered`), noted by the read and taken
back when the resolve fails.

## Persistence
Nothing is written. Writing streams (M6) writes `/Length` as the data's real length, directly,
with an EOL after `stream` and before `endstream` (read leniently, write strictly).

## Undo
Not applicable.

## Errors
- `Malformed("no end-of-line marker after stream", <offset>)`: item 4.
- `Malformed("stream without endstream", <data start>)`: no `endstream` after the data's start
  when `/Length` is unusable (item 7).
- `Malformed("indirect objects overlap", …)`: as before, now with spans that cover stream data
  (item 8).
- `LimitExceeded("bytes lexed per job")`: the search, the look-ahead or a length's parse
  ran out of the lexing budget (Limits, below).
No new error variant. The CLI maps them as before (`Malformed` → exit 1, `LimitExceeded` → exit
2; ops/judge/CONTRACT.md §1).

## Limits
No new `Limits` field (ADR 0021 point 4: the search is charged to the one lexing budget).
- **Lexing budget** (`Limits::lex_budget`: `lex_budget_factor × file size + lex_budget_slack`,
  per job, specs/core/job-tally.md). Charged: the look-ahead after a dictionary (item 2), the spaces and marker
  after `stream`, the white space and `endstream` after a usable length, every byte the search
  reads (up to and including the `endstream` it finds, or to the end of the file), and the
  length object's header and value. **Not charged:** data covered by a usable length, which is
  skipped, not read. The search never reads past what the budget has left: a search whose
  `endstream` would end past it fails with the budget's error, so a remaining budget of exactly
  the bytes up to the end of `endstream` passes. A search that reaches the end of the file with
  exactly the budget left answers `Malformed`, one byte less is `LimitExceeded`. Every answer
  comes after a budget check of every byte lexed for it (#556).
  Exact-boundary tests: `stream_reads_are_inside_the_lexing_budget` (direct length, indirect
  length, a wrong length recovered, a missing length recovered: the total at the budget passes,
  one byte less fails), `a_stream_without_endstream_is_malformed` (a search to the end of the
  file, pinned to charge each byte from the header to the end once),
  `xref_document_lex_budget_is_exact` (a plain dictionary's look-ahead: 7 bytes, `\nendobj`).
- **Repeated searches.** A recovered stream's span covers the bytes its search read, so a
  second stream whose header lies in them fails the overlap check before it searches. Streams
  whose headers lie before another's data and whose searches cross it are each charged in
  full; the per-document budget bounds the total (a hostile file ends with `LimitExceeded`,
  never a hang).
- **Length lookups.** Each stream parses at most one other object for its length, without
  that object's body. A length object is never cached by that read, so many streams naming
  one large object re-parse it, each charged to the lexing budget (as any uncached
  resolve is, specs/core/resolve-cache.md).
- **Retained bytes** (`max_retained_bytes_per_document`): a cached stream costs its box
  (`size_of::<Stream>()` = 40 bytes, a 48-byte chunk) and its dictionary's buffers; the data is
  not owned (`retained_cost_counts_every_allocation`).
- **Arithmetic:** `start + n` is `checked_add` after `usize::try_from` (a negative `n` fails the
  conversion, `i64::MAX` and past-the-end values fail the bounds filter); positions move by
  `saturating_add` and stay `<= data.len()`; the marker strip uses `checked_sub`.
- Recursion: none. A length lookup parses a value without a stream body, so its depth is the
  value's (bounded by `max_nesting_depth`).

## Security
- Hostile lengths: negative, `i64::MIN`, `i64::MAX`, past the end of the file, a real, a name,
  a string, null, the stream itself, a free, missing or wrong-generation object, a chained
  reference, a stream, a malformed object: each has a case in
  `an_unusable_length_is_recovered_by_searching_for_endstream` or
  `an_indirect_length_is_used_when_it_is_an_integer`, and none panics or recurses.
- Mutually referencing lengths: `lengths_that_name_streams_do_not_recurse`, both orders.
- A stream can't hide objects: its span covers its data (item 8,
  `an_object_inside_stream_data_overlaps_the_stream`).

Self-check:
- Arithmetic on input-derived values: `usize::try_from(n)`, `start.checked_add(n)` and the
  bound `end <= data.len()`; no product. Positions use `saturating_add` and slices use `get`.
- What broken implementation still passes? A reader that always trusts `/Length` fails the
  too-long and too-short cases; one that always searches fails
  `a_length_followed_by_endstream_is_trusted` (the data holds `endstream`) and the indirect
  case; one that doesn't strip the marker, or strips two, fails the recovered cases and the
  `\n\n` case; one that charges the data or not the search fails the budget test's two
  asserts; one whose search reads past the budget, or charges one byte more at the end of the
  file, fails the exact-boundary pairs (cargo-mutants on `Lexer::find` found the second, now
  killed by the pinned total). A reader that follows a length into a stream body is not seen
  as a wrong answer by these tests unless it recurses (the mutual-reference test would
  overflow the stack).
- After a trusted length, `endstream` may have `endobj` glued to it (the data, which holds the
  bytes `endstream`, is kept whole), and item 4 refuses a missing marker:
  `a_length_followed_by_endstream_is_trusted`, `data_starts_after_each_end_of_line_marker`.
  The look-ahead's bound and the self-reference's zero parse are pinned by charge:
  `the_stream_look_ahead_reads_a_bounded_part_of_the_next_token`,
  `a_length_naming_its_own_stream_parses_nothing`,
  `a_missing_marker_is_found_before_the_length_is_read`,
  `spaces_after_the_stream_keyword_are_charged`.
- The look-ahead's near misses: `streamx`, `stream1`, `% stream` (a comment), `(stream)`, and
  `stream` after an array or an integer are not streams; `stream` after a comment or glued to
  `>>` is (`only_a_dictionary_followed_by_the_stream_keyword_is_a_stream`).
- What these tests can't see: memory of the boxed `Stream` beyond the retained-cost model
  (measured by the limits harness once ADR 0017's tasks land, P8); real-file shapes beyond the
  fixtures (the fuzz target `syntax_resolve` now calls `stream_data` on every stream).

## Accessibility
Not applicable (no UI).

## Platforms
Same on every platform (pure Rust in jpdf-syntax).

## Performance
A stream with a usable length costs a few dozen lexed bytes whatever its data size (the data is
skipped). A recovered one costs one pass over its data. Measured by the budget test's
`resolve < 100` bytes for 4 KiB of data.

## Tests
`crates/jpdf-syntax/src/stream_tests.rs`: `data_starts_after_each_end_of_line_marker`,
`a_length_followed_by_endstream_is_trusted`,
`an_unusable_length_is_recovered_by_searching_for_endstream`,
`an_indirect_length_is_used_when_it_is_an_integer`, `lengths_that_name_streams_do_not_recurse`,
`a_stream_without_endstream_is_malformed`,
`only_a_dictionary_followed_by_the_stream_keyword_is_a_stream`,
`an_object_inside_stream_data_overlaps_the_stream`, `stream_reads_are_inside_the_lexing_budget`,
`stream_data_out_of_range_is_empty`, `the_stream_look_ahead_reads_a_bounded_part_of_the_next_token`,
`a_length_naming_its_own_stream_parses_nothing`,
`a_missing_marker_is_found_before_the_length_is_read`,
`spaces_after_the_stream_keyword_are_charged`, `a_failed_stream_leaves_its_length_object_unread`,
`a_tab_then_nul_starts_the_data_at_the_nul`, `a_vertical_tab_needs_a_space_before_it` (the VT
guard on the lexer: through `resolve` a VT right after `stream` continues the keyword), and the
kinds (#980): `only_crlf_or_lf_right_after_stream_is_the_marker`,
`each_stream_reading_notes_its_kind`, `a_failed_stream_resolve_notes_no_stream_kind`,
`only_a_regular_byte_glues_to_endstream`.
`crates/jpdf-syntax/tests/stream_start.rs`: `the_data_starts_where_both_engines_start_it`
(the engine table). `crates/jpdf-syntax/src/encrypted_tests.rs`:
`the_handler_sees_a_streams_indirect_length`. `crates/jpdf-syntax/src/mem_tests.rs`:
`a_refusal_at_any_check_is_the_memory_limit` (its fixture has a stream with an indirect length:
the `Box` and the length's read). `crates/jpdf-syntax/src/stream.rs`:
`strip_eol_removes_one_marker_inside_the_data_only`. `crates/jpdf-syntax/src/xref.rs`:
`retained_cost_counts_every_allocation` (the stream case). Fuzz: `syntax_resolve`
(specs/tooling/fuzz.md).
