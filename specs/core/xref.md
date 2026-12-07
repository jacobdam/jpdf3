# Cross-reference streams and hybrid files

Area: syntax
ISO 32000-2 clauses: §7.5.8 (cross-reference streams), §7.5.8.4 (hybrid-reference files),
§7.5.6 (updates), §7.5.7 (compressed objects' generation), §7.3.10 (null references)
Journeys: none directly (every journey opens a file; most files written since PDF 1.5 have a
cross-reference stream)
Status: implemented (part 1 of #575: unfiltered streams; #1024 decodes filtered ones)

## Behavior
`XrefDocument::parse` and `open` (crates/jpdf-syntax/src/xref.rs) read the `startxref` offset,
then each `/Prev`. At each offset there is a section: a classic table (`xref`, §7.5.4) or,
since #575, a cross-reference stream (crates/jpdf-syntax/src/xref_stream.rs).

1. **What is a stream section.** At a `startxref` or `/Prev` offset, an integer, then `G obj`,
   then a dictionary whose `/Type` (read by `Dict::get`, P22) is the name `XRef`. Anything else
   there is `Malformed("expected 'xref'")` at the offset, as before (#78); bytes that fail to
   lex or parse in this look-ahead are that answer too, and a limit met in it is the limit. An
   offset at white space or a comment before a stream's `N G obj` is `Unsupported("cross-reference
   stream offset before its object")`: `OffsetBeforeToken` has no engine table for streams yet
   (#1027), and every stream section was refused before #575 (this one as `Malformed("expected
   'xref'")`, which, unlike `Unsupported`, becomes a rebuild cause with #577).
2. **The body.** After the dictionary, the keyword `stream` (else `Malformed("cross-reference
   stream without data")`), then the body read as every stream's is (specs/core/streams.md:
   end-of-line after `stream`, a usable `/Length` followed by `endstream`, else the first
   `endstream`). §7.5.8.2 makes every value of this dictionary direct; a `/Length` that is a
   reference is not resolved and is `Unsupported("indirect /Length of a cross-reference
   stream")` until #1027 measures how the engines read it.
3. **The filter.** `/Filter` absent, null or `[]`: the data is read as it is. Anything else is
   `Unsupported("filtered cross-reference streams")` (exit 3) until #1024 decodes the data
   through the filter pipeline (jpdf-filters, FlateDecode with its predictor the common case).
   Part 1 needs no decoder: jpdf-syntax doesn't depend on jpdf-filters, and #1024 decides how
   the decoder reaches the open.
4. **`/W`** (§7.5.8.2): exactly three integers, each from 0 to 8 (`MAX_FIELD_WIDTH`: a field is
   read into a `u64`), the second not 0 (it has no default). Anything else is
   `Malformed("invalid /W in cross-reference stream")`. A first width of 0 makes every entry
   type 1; a third of 0 makes a type 1 entry's generation 0, and a type 2 entry malformed (its
   index has no default).
5. **`/Index`**: absent or null, `[0 Size]`, with `/Size` a non-negative integer (else
   `Malformed("cross-reference stream without /Size")`). Otherwise an array of an even number of
   integers, pairs `start count`, `start` in `u32` and `count` non-negative (else
   `Malformed("invalid /Index in cross-reference stream")`). Object numbers run from `start`;
   one past `u32::MAX` is `Malformed("object number out of range")`, as in a table.
6. **The data length.** Each subsection's `count × record` bytes must be there
   (`Malformed("cross-reference stream data too short")`); then its count is added to the
   document's entry count (against `max_xref_entries`), before its records are read, so a count
   only stands for records the data holds (R3.1 of PR #1026). After the last subsection no
   byte may be left (`Malformed("cross-reference stream data too long")`): qpdf reads a file with
   two bytes over with a warning ("wrong size"), and mutool and pdfinfo report its one page
   with no message, so it is a candidate tolerance, measured on every neighbour in #1025 before
   any kind is added (P14). One byte short makes qpdf reconstruct the file; mutool and pdfinfo
   report its page with no message.
7. **Entries** (§7.5.8.3, Table 18), each field big-endian:
   - type 0: free (fields 2 and 3 not read);
   - type 1: in use at field 2 with generation field 3 (more than 65535 is `Malformed("invalid
     cross-reference stream entry")`, as a table's generation past `u16` is malformed); an
     offset at or past the end of the file, or past `u32`, is read as free with
     `OffsetPastEnd`, exactly as a table's entry is;
   - type 2: object `field 3` of the object stream `field 2` (a stream number past `u32` is
     malformed). Resolving it is `Unsupported("compressed objects")` until #576; only a
     reference of generation 0 matches it (§7.5.7), any other generation is null. An index past
     65535 is kept as a kind of its own, unsupported the same way, so no file fails to open on
     it (#576 decides it). A stream object whose indirect `/Length` is compressed is
     `Unsupported` too, not a length to recover;
   - any other type: free, a reference to the null object (§7.5.8.3).
   `Entry` stays 12 bytes (`kind` in the padding), so the memory model is unchanged.
8. **The trailer.** The stream's dictionary is the section's trailer (§7.5.8.2): `/Root`,
   `/Size`, `/Prev`, `/Encrypt` and `/ID` are read from it by the same code as a table's
   trailer, so `/Prev` chains mix tables and streams in either direction, the newest entry for
   a number wins, and loops and overlapping sections are malformed.
9. **Encryption** (ADR 0022 point 5): the stream itself is never encrypted (§7.6.2) and is read
   before any handler. An `/Encrypt` reference to a compressed object is `Malformed("/Encrypt in
   an object stream")`; a reference among the encryption dictionary's values to one is
   `Malformed("/Encrypt references an object in an object stream")`.

### Hybrid files
A table section whose trailer has `/XRefStm` (§7.5.8.4). The reader looks in the table, then in
the stream at `/XRefStm`, then through `/Prev`: the stream's entries are appended right after
the table's, so after the stable sort a table entry wins over the stream's for the same number.
The engines, probed with hand-built unfiltered files (qpdf 12.4.2, mutool 1.28.6, pdfinfo 26.11.0, on
2026-12-07):

| Case | qpdf | mutool | pdfinfo | jpdf |
|---|---|---|---|---|
| H1: object 4 only in the stream | the stream's | the stream's | the stream's | the stream's |
| H2: object 4 free in the table (`f`, generation 0 or 65535), in use in the stream | null | null | rebuilds, reads another definition | null |
| H3: object 4 in use in both, at different offsets | the table's | the table's | the table's | the table's |
| H1 with `/XRefStm` one byte early (at the newline before the header) | the stream's | the stream's | the stream's | null, `XRefStmIgnored` (refused until #1027 measures the neighbours) |

The stream's dictionary is not a trailer: its `/Prev`, `/Root` and other entries are not read.
Once read, it counts as a section against `max_xref_sections` (an ignored one counts nothing)
and its span joins the sections'. A stream an older table's `/XRefStm` names again (an update
that copies the trailer) is not read again: its entries are already in, ahead of that table's,
and it counts once. An `/XRefStm` that is not a readable unfiltered stream (negative, not an
integer, past the end, inside a section read, at bytes that are not a cross-reference stream,
at white space before one, a malformed stream, an indirect `/Length`, a filtered one until
#1024) leaves the entries, spans and noted tolerances as they were and sets `XRefStmIgnored`:
the table is read alone, as every hybrid file was before #575 (the existing tolerance,
specs/core/recovery.md). The records a failed stream counted stay counted against
`max_xref_entries`, so that limit bounds every record read in the document, and an offset that
failed is not tried again when an older table names it (R2.1 of PR #1026). A limit met while
reading it fails the open. A stream section's own `/XRefStm` is not read.

## Persistence
Read only. Writing cross-reference streams is M6 (PLAN §8, qpdf's object and xref streams on
write).

## Undo
None.

## Errors
Every error above is a `SyntaxError`: `Malformed` (exit 2) with the section's offset,
`Unsupported` (exit 3) for a filtered stream and for a compressed object's resolve,
`LimitExceeded` (exit 2). `jpdf-cli info` on a file whose only section is an unfiltered stream
prints its pages. A `Malformed` chain read is a rebuild cause once #577 lands (ADR 0021 point 2).

## Limits
- `max_xref_entries`: every subsection of every section, tables and streams, counted before its
  records are read (a stream's once they are found in its data). Tests: `the_entry_limit_counts_streams_and_tables` (7 opens, 6 fails, over a
  stream on a table; a count of 2^21 − 2 with no data behind it is short data, charged nothing) and
  `a_hybrid_stream_that_is_filtered_or_over_a_limit` (4 opens, 3 fails).
- `max_xref_sections`: `/Prev` sections plus distinct `/XRefStm` streams read. Tests:
  `a_hybrid_stream_that_is_filtered_or_over_a_limit` (2 opens, 1 fails),
  `a_stream_named_twice_is_read_once` (3 opens, 2 fails), `an_ignored_xrefstm_counts_nothing`
  (an ignored `/XRefStm` opens at 1; a failed stream's records stay counted: 6 opens, 5 fails;
  named by two tables, it is read once: 6 still opens).
- The lexing budget: the look-ahead, `stream`, the body's end search; the data is not lexed but
  read at constant work per record. Test: `the_stream_read_is_inside_the_lexing_budget` (one
  row per exit: no end-of-line, no `endstream`, bad `/W`, filtered, opens; each at `n − 1` and
  `n`), and the look-ahead's rows in `section_offset_look_ahead_is_inside_the_lexing_budget`.
- Field widths: 8 bytes at most (the `[8 8 8]` row reads, each 9 fails).
- Memory: records are pushed through `jpdf-mem` as a table's are (`mem::push`); no buffer is
  allocated for the data (it is a slice of the file). Test:
  `the_xref_stream_read_propagates_a_refusal` (every gauge read refused in turn, in a stream
  file and a hybrid file).

## Security
Self-check:
- Arithmetic: `count × record` and the cursor are `checked_mul`/`checked_add` against the data
  length; the entry count `checked_add` against `max_xref_entries`; object numbers
  `checked_add` in `u32`; the width sum is at most 24; a field is at most 8 bytes, folded into a
  `u64` without overflow; offsets, stream numbers and generations go through `try_from`.
- What broken implementation still passes? One that read records past the data (the short row
  fails), that ignored `/Index` (two subsections, `index_pairs_are_checked`), that let a stream
  entry override a table entry (H2, H3), that kept a failed `/XRefStm`'s first records (the
  `data too long` hybrid case, whose first record would make object 4 resolve), that read type
  2 as in use (`entry_types_resolve_as_table_18_says`), or that counted compressed entries
  out of `/Size`'s check (`compressed_entries_are_objects_for_size_and_lengths`).
- Each term of the readers: every `/W` shape, `/Index` shape, entry type and field range, data
  length and `/Filter` value has a rejecting row and an accepting neighbour in
  crates/jpdf-syntax/src/xref_stream_tests.rs.
- A hostile file can't make the reader decode anything (no filter runs in part 1), nor read
  outside the file (the body is a checked range; records are slices of it).
- Not seen by these tests: real-world streams, which are filtered (#1024's corpus check).

## Accessibility
None.

## Platforms
Same on every platform: the engine reads bytes.

## Performance
Constant work per record, no copy of the data. Not measured separately: the corpus run covers
it once #1024 makes real files reach it.

## Tests
crates/jpdf-syntax/src/xref_stream_tests.rs (one test per set above), the updated look-ahead
tests in crates/jpdf-syntax/src/xref.rs, `the_xref_stream_read_propagates_a_refusal` in
crates/jpdf-syntax/src/mem_tests.rs, crates/jpdf-engine/tests/open.rs
(`startxref_at_a_non_xref_object_is_malformed`, `hybrid_file_is_read_through_its_table`) and
tools/jpdf-cli/tests/cli.rs (an unfiltered stream file opens; a filtered one is exit 3).
