# Cross-reference streams, hybrid files and object streams

Area: syntax
ISO 32000-2 clauses: §7.5.8 (cross-reference streams), §7.5.8.4 (hybrid-reference files),
§7.5.6 (updates), §7.5.7 (object streams), §7.3.10 (null references)
Journeys: none directly (every journey opens a file; most files written since PDF 1.5 have a
cross-reference stream)
Status: implemented (part 1 of #575: unfiltered streams; #1024 decodes filtered ones. Part 1
of #576: unfiltered object streams; #1037 decodes filtered and encrypted ones)

## Behavior
`XrefDocument::parse` and `open` (crates/jpdf-syntax/src/xref.rs) read the `startxref` offset,
then each `/Prev`. At each offset there is a section: a classic table (`xref`, §7.5.4) or,
since #575, a cross-reference stream (crates/jpdf-syntax/src/xref_stream.rs).

1. **What is a stream section.** At a `startxref` or `/Prev` offset, an integer, then `G obj`,
   then a dictionary whose `/Type` (read by `Dict::get`, P22) is the name `XRef`. Anything else
   there is `Malformed("expected 'xref'")` at the offset, as before (#78); bytes that fail to
   lex or parse in this look-ahead are that answer too, and a limit met in it is the limit.
   **An offset before the header** (#1027, P14; engine table
   crates/jpdf-syntax/tests/engines/xref_stream_offsets.tsv, 15,048 `prefix` rows: the 256
   byte values and every sequence of 0 to 3 bytes over 13 classes, with and without eight
   leading spaces,
   at a `startxref`, `/Prev` and `/XRefStm` offset). Table 1 white space (NUL, HT, LF, FF, CR,
   SP), any run of it, between the offset and the header is stepped over, as qpdf 12.4.2,
   mutool 1.28.6 and pdfinfo 26.11.0 all do at the three offset kinds, and noted
   (`OffsetBeforeToken`; the section's start, and its span's, is the header's first byte, where
   the stream's own entry points and which a `/Prev 0` is compared by; another offset before the
   same header overlaps it, `SectionsOverlap`). A comment there, alone or after white space, is
   `Malformed("comment before a cross-reference stream's object")` at the offset, a cause of
   `NoSectionAtOffset` (so a `/Prev 0` at a file header followed by a stream is read as no
   `/Prev`, `PrevZero`, as qpdf and pdfinfo read it; at `/XRefStm`, `XRefStmIgnored`): mutool repairs the file and qpdf steps over the comment,
   so there is no consensus (ADR 0025 point 3), unlike before a table's `xref`, where they
   agree. Every other byte there (VT, a delimiter, a regular byte) is where the engines repair
   or split and the reader finds no section, as before. Bytes that lex into one integer with
   the header's number (`05`, `+5`, `15`) are not before the header: they are its number. Every
   row the engines read past white space is a stream whose own records list that number in
   use, and where the number is another they split (`  15 0 obj`) or both repair
   (`        1115 0 obj`); and they split on a signed number past white space (` +5 0 obj`,
   which the records list as 5). So past white space a stream section whose header's number is
   signed, or which its records don't list in use, is `Malformed("cross-reference stream past
   white space without its own unsigned number")` (`BadSection`, or `XRefStmIgnored`). That
   check is narrower than the engines' reading, not a copy of it: they also read a stream past
   white space whose own record is free (R2.1 of PR #1498), which the reader refuses; it looks
   at the record's number and kind only, so an in-use own record whose offset is elsewhere
   (past the end, say) is read (S3.3). Measuring those shapes is part of #1499. At the offset itself the number is
   compared with nothing, as before #1027: of those rows (`+5`, `-5`, `15`, `1115`) the
   engines agree on a read only for leading zeros; mutool repairs every other one and qpdf
   reads some (`15`, `+5`) and repairs others (`-5`, `1115`), where both repair and the
   reader reads (#1499).
2. **The body.** After the dictionary, the keyword `stream` (else `Malformed("cross-reference
   stream without data")`), then the body read as every stream's is (specs/core/streams.md:
   end-of-line after `stream`, a usable `/Length` followed by `endstream`, else the first
   `endstream`). §7.5.8.2 makes every value of this dictionary direct; a `/Length` that is a
   reference is never resolved (#1027, the same table's `length` rows: a reference to the
   right length, one short, one over, past the end, 0, -1, a real, a name, null, another
   reference, a free object, a missing object, a wrong generation, the stream itself). At a
   `startxref` or `/Prev` offset a stream whose entries read reads exactly as with no
   `/Length` (`StreamLengthRecovered`), as all three engines read every one of those shapes
   (each warns). Every stream under an indirect `/Length` whose entries fail to read (any
   `Malformed` of items 4 to 6: a byte past the last record, which the engines read past, but
   also a bad `/W`, `/Index` or entry, or short data) stays
   `Unsupported("indirect /Length of a cross-reference stream")` as before #1027, where the
   same stream with no `/Length` is `Malformed`, which the chain's recovery rules handle
   (specs/core/rebuild.md, the guard for a selected `/Encrypt` included): unmeasured, it is
   refused, never a cause to rebuild to what may be another definition (S1.3, R3.1 of PR #1498; #1501 measures the
   bytes past the records). At an `/XRefStm` offset
   qpdf fails to recover the data and reconstructs the file while mutool and pdfinfo read the
   stream, so it is `Unsupported("indirect /Length of a cross-reference stream")` there
   (`XRefStmIgnored`). qpdf splits the same way at `/XRefStm` on every direct `/Length` whose
   data had to be found by its `endstream` (the `absent`, `direct-name` and `direct-short`
   rows), so there a stream is read only when its `/Length` is a direct integer that spans its
   data; anything else is `Unsupported("cross-reference stream at /XRefStm without a usable
   /Length")` (`XRefStmIgnored`; #1500 sweeps the rest of that neighbourhood). At `startxref`
   and `/Prev` the engines agree on `absent` and `direct-name` and split on `direct-short`,
   which the reader rebuilds from, as before.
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
   only stands for records the data holds (R3.1 of PR #1026). Bytes left after the last
   subsection's records, when `/Index` has a subsection and each lists an entry (a count of
   at least 1), are not read, and the read notes `XrefStreamDataLong` (#1025,
   specs/core/recovery.md). With a subsection of count 0, or `/Index []`, they are
   `Malformed("cross-reference stream data too long")`, as all were before #1025; so are they
   when the data is not what the `/Length` spans (the `endstream` search found it,
   `StreamLengthRecovered`, specs/core/streams.md item 7), a shape the table has no row of
   (the judge's smoke run of PR #1371 found one, `data_length_must_cover_the_records`). The engine
   table `crates/jpdf-cos/tests/engines/xref_stream_long.tsv` (P14; 877 inputs: from one byte
   short to 100 bytes over; the bytes over zero, 0xFF, records of an object no section lists,
   and each value of one byte; `/Index` absent, one subsection, two, one under a larger
   `/Size`, a gap, a count of 0 last and first, and none; in the `startxref` section, a `/Prev`
   section and a hybrid `/XRefStm`) shows:
   - bytes over, every subsection listing an entry (616 inputs): qpdf (with the warning
     "Cross-reference stream data has the wrong size", and under the larger `/Size` outside a
     `/Prev` file one that `/Size` is not one past the highest object) and mutool (with no
     message) list exactly the entries of the records and no more, and show the page, as
     pdfinfo does with no message;
   - bytes over, a count of 0 or no subsection (216 inputs): qpdf reconstructs the file and
     mutool reads the records, a split, so refused;
   - the exact length: the engines agree where each subsection lists an entry (15 inputs;
     qpdf warns only of the larger `/Size`, twice), and split on a count of 0 and on `/Index []` (9 inputs), which jpdf
     reads as before (#1372);
   - one byte short (21 inputs): qpdf reconstructs the file; mutool reads on, and the two
     split on 18 inputs and agree on the 3 of the `gap` shape. It stays malformed, as before
     (#1373: as a hybrid `/XRefStm` that leaves the page unlisted where the engines show it).

   Filtered streams are measured once #1024 decodes them.
7. **Entries** (§7.5.8.3, Table 18), each field big-endian:
   - type 0: free (fields 2 and 3 not read);
   - type 1: in use at field 2 with generation field 3 (more than 65535 is `Malformed("invalid
     cross-reference stream entry")`, as a table's generation past `u16` is malformed); an
     offset at or past the end of the file stays in use (past `u32`, kept as `u32::MAX`),
     exactly as a table's entry does: a resolve of it finds no object (specs/core/rebuild.md
     item 1; #999);
   - type 2: object `field 3` of the object stream `field 2` (a stream number past `u32` is
     malformed), resolved as Object streams below says; only a reference of generation 0
     matches it (§7.5.7), any other generation is null. An index past 65535 is kept as a kind
     of its own, so no file fails to open on it, and resolving it is `Unsupported("object
     stream index past 65535")` (`Entry` keeps the index in 16 bits);
   - any other type: free, a reference to the null object (§7.5.8.3).
   `Entry` stays 12 bytes (`kind` in the padding), so the entry table's size is unchanged.
8. **The trailer.** The stream's dictionary is the section's trailer (§7.5.8.2): `/Root`,
   `/Size`, `/Prev`, `/Encrypt` and `/ID` are read from it by the same code as a table's
   trailer, so `/Prev` chains mix tables and streams in either direction, the newest entry for
   a number wins, and loops and overlapping sections are malformed.
9. **Encryption** (ADR 0022 point 5): the stream itself is never encrypted (§7.6.2) and is read
   before any handler. An `/Encrypt` reference to a compressed object is `Malformed("/Encrypt in
   an object stream")`; a reference among the encryption dictionary's values to one is
   `Malformed("/Encrypt references an object in an object stream")`. Any other compressed
   object of an encrypted document is `Unsupported("compressed objects in an encrypted
   document")`, with or without a handler: its object stream's data is encrypted (§7.6.2) and
   needs the decoding step of #1037.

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
| H1 with `/XRefStm` one byte early (at the newline before the header) | the stream's | the stream's | the stream's | the stream's, `OffsetBeforeToken` (#1027; item 1 has the neighbours) |

The stream's dictionary is not a trailer: its `/Prev`, `/Root` and other entries are not read.
Once read, it counts as a section against `max_xref_sections` (an ignored one counts nothing)
and its span joins the sections'. A `/Prev` that names the same stream (`/XRefStm S /Prev S`,
#1028) reaches that section: its dictionary is then read as an older trailer, its `/Prev`
followed, as qpdf and mutool read it (they read `/XRefStm S /Prev S` as `/Prev S` alone, and
follow the stream's `/Prev` only under a `/Prev` to it: crates/jpdf-syntax/tests/engines/
prev_xrefstm.tsv, 2026-12-12). It is not read again when the trailer whose `/XRefStm` read the
stream also names it as `/Prev`: that read keeps the section and the `/Prev` step takes it, so
the stream counts once against `max_xref_sections`, its records once against
`max_xref_entries`, and its bytes and objects once against the lexing budget and
`max_objects_per_job`; its entries, already in after the table's, are not added again. At most
one kept section is held, until the next step. A `/Prev` from another trailer to a stream an
`/XRefStm` read (an older table's `/Prev` naming a newer table's stream, that older table's own
`/XRefStm` naming it too or not, since an offset tried once is not read again) reads it again
and counts it twice, as before #1028 (#1504). Only the newest trailer's `/Root` is read (ADR
0039 point 3), so a stream dictionary's `/Root` lends none to a table without one, as qpdf finds
none (pdfinfo reads it, mutool shows no page). A stream an older table's `/XRefStm` names
again (an update that copies the trailer) is not read again: its entries are already in, ahead
of that table's, and it counts once. An `/XRefStm` that is not a readable unfiltered stream
(negative, not an integer, past the end, inside a section read, at bytes that are not a
cross-reference stream, at a comment before one, past white space without its own unsigned
number (item 1), a malformed stream, a `/Length` that isn't a direct integer spanning the data
(item 2), a filtered one until
#1024) leaves the entries, spans and noted tolerances as they were and sets `XRefStmIgnored`:
the table is read alone, as every hybrid file was before #575 (the existing tolerance,
specs/core/recovery.md). The records a failed stream counted stay counted against
`max_xref_entries`, so that limit bounds every record read in the document, and an offset that
failed is not tried again when an older table names it (R2.1 of PR #1026). A limit met while
reading it fails the open. A stream section's own `/XRefStm` is not read.

### Object streams
`XrefDocument::resolve` of a type 2 entry, object `i` of the object stream `S`
(crates/jpdf-syntax/src/objstm.rs; §7.5.7). Every answer below is the resolve's; none fails the
open.

1. **The object stream** is the object `S 0 R` at a type 1 entry. It is read for its table on
   a path of its own, whether or not a resolve cached `S` (so item 7's `/Length` rule holds
   whatever was resolved before, R1.1 of PR #1036): its header, dictionary and body as a stream
   object's, checking no span and not cached. A compressed resolve appends `S`'s span as a
   span event, which its outer read checks and adds to the tally when it ends
   (specs/core/resolve-cache.md item 5; taken back with the read if it fails), so an overlap of
   `S` and a type 1 object is found whichever of the two a job reads first: the later read is `Malformed("indirect objects overlap")` (R2.1, R3.2 of PR #1036); a failed compressed resolve and a
   `/Length` read record nothing, as an in-use `/Length`'s read records nothing
   (specs/core/streams.md item 6). `S` at a type 2 entry, `S` itself included, is
   `Malformed("object stream in an object stream")`; a free or missing `S` is
   `Malformed("object stream not found")`, both at offset 0 (the entry has no place in the
   file). A value that is not a dictionary followed by `stream` is `Malformed("object stream is
   not a stream")` at `S`'s offset.
2. **Its dictionary:** `/Type` (read by `Dict::get`, P22) does not decide whether the stream is
   read: §7.5.7 Table 16 requires the name `ObjStm`, and any other value is read alike and noted as
   `ObjStmType` (specs/core/recovery.md; #1038). The engine table
   `crates/jpdf-syntax/tests/engines/objstm_type.tsv` (P14; 22 inputs: `/Type /ObjStm`, absent,
   null, `/XRef`, `/objstm`, `/ObjSt`, `/ObjStmX`, the empty name, `/Obj#53tm`, a literal and a hex
   string, an integer, a real, a boolean, an array, a dictionary, and references to `/ObjStm`, to
   `null`, past `/Size`, to the object stream itself, to object 6 in it and to the catalog) shows
   qpdf and mutool read object 6 alike and all three engines show one page (qpdf lists it as object
   3, mutool and pdfinfo give its media box) on every row, qpdf warning that the stream "has wrong
   type" wherever `/Type`, resolved, is not `/ObjStm`, and of a loop for `6 0 R`; so every input is
   agreed, and `jpdf_reads_every_object_stream_type_as_the_engines_do` checks jpdf reads each the
   same, noting the kind on every row but `/ObjStm` and `/Obj#53tm` (a reference is not followed,
   so `7 0 R` to `/ObjStm` notes it too). A repeated `/Type` is read by P22's rule (its last
   entry); the repeated-key table doesn't measure it, but the `cases()` fixtures of
   specs/core/recovery.md's `ObjStmType` row (`repeat-objstm-type`, `-type-first`, `-type-last`,
   `-type-null-last`), run by hand on 2026-12-12, show the three engines read both pages on each
   and qpdf warns of the wrong type exactly where the last entry is not `/ObjStm`. `/Filter`
   absent, null or `[]`, else `Unsupported("filtered object streams")` until #1037. `/N` and
   `/First` non-negative integers, `/First` at most the data's length, else `Malformed("invalid /N
   in object stream")` / `Malformed("invalid /First in object stream")`; all at `S`'s offset.
3. **The offset table:** `/N` pairs of integers, lexed from the data's start with nothing past
   `/First` in view: each a non-negative integer, the number in `u32` (else
   `Malformed("invalid object stream offset table")`, also when the pairs run out before
   `/First`). Each offset, from `/First`, must be before the data's end (`Malformed("object
   stream offset past its data")`) and past the offset before it (`Malformed("object stream
   offsets not increasing")`: §7.5.7 says the offsets are in increasing order, and qpdf,
   mutool and pdfinfo all fail on a file whose table lists them out of order, probed on
   2026-12-07). The table is read once per object stream and cached (item 6).
4. **The entry against the table:** `i` at least `/N` is `Malformed("object stream index past
   /N")` at `S`'s offset; a table number at `i` that is not the object's is `Malformed("object
   stream does not hold the object")` at that object's offset.
5. **The object** is parsed from its offset, with the lexer seeing nothing past the next
   object's offset (or the data's end for the last one): two objects with no white space
   between them are two objects. The slot holds that one value, then only white space and
   comments: a value cut by the next offset is malformed, and any token after the value (a
   reference cut after its generation, other bytes, `stream` after a dictionary, which §7.5.7
   puts in no object stream) is `Malformed("object stream slot holds more than one value")` at
   the slot's start. No deviation is read leniently, so no tolerance is added (P11). The value
   goes through no handler (item 9 above) and is cached as any object is
   (specs/core/resolve-cache.md).
6. **The table cache.** The offset tables read so far are kept by `S`, charged to
   `max_retained_bytes_per_document` with the object cache, each as a cached object is: the entry
   overhead, the `Arc` holding the table and the pairs by capacity (`Table::retained_cost`). A
   table that doesn't fit is not kept, and each compressed resolve in `S` then reads it again. A
   compressed resolve that fails records no span (item 1) and takes back the kinds it noted, the
   table's included; the table it read stays cached as the value it is, with its record
   (specs/core/resolve-cache.md item 1), so the next resolve through it replays the record's kinds
   (specs/core/syntax-memory.md item 5).
7. **Lengths.** A stream's indirect `/Length` that is compressed is read through its object
   stream as the object is, and neither the value nor the table it read is cached: an integer is
   the length, another value is unusable as an in-use one is (what its read noted is taken
   back), and an error reading it is the stream's error, not a length to recover. An object
   stream's own `/Length` in an object stream is `Malformed("object stream /Length in an object
   stream")` at `S`'s offset when its table is read (§7.5.7 forbids it), cached or not, so
   reading a length reaches at most one object stream. `S` resolved as an object is a stream
   like any other: its compressed `/Length` is read.
8. **Not read:** `/Extends` (§7.5.7: it names the collection a stream belongs to; the
   cross-reference entry says where each object is, so no chain is followed and none can
   loop).

## Persistence
Read only. Writing cross-reference streams is M6 (PLAN §8, qpdf's object and xref streams on
write).

## Undo
None.

## Errors
Every error above is a `SyntaxError`: `Malformed` (exit 2) with the section's offset,
`Unsupported` (exit 3) for a filtered stream, a filtered object stream, a compressed object of
an encrypted document and an object stream index past 65535, `LimitExceeded` (exit 2). The
errors of a compressed object's resolve are the resolve's: they fail the open only when
`Document::open` needs the object (`jpdf-cli info` on a file whose catalog is in a filtered
object stream is exit 3). `jpdf-cli info` on a file whose only section is an unfiltered stream
prints its pages, and so does one whose catalog, page tree and page are in an unfiltered
object stream. A `Malformed` chain read is a rebuild cause once #577 lands (ADR 0021 point 2).

## Limits
- `max_xref_entries`: every entry of every section, tables and streams: a stream's subsection
  counted once its records are found in its data, before they are read, and a table's entries
  one at a time as each is read (#1141, specs/core/rebuild.md item 1), so in both a count
  stands only for entries the file holds. Tests: `the_entry_limit_counts_streams_and_tables` (7 opens, 6 fails, over a
  stream on a table; a count of 2^21 − 2 with no data behind it is short data, charged nothing),
  `a_hybrid_stream_that_is_filtered_or_over_a_limit` (4 opens, 3 fails),
  `the_shared_stream_counts_once` (crates/jpdf-syntax/tests/prev_xrefstm.rs: a stream that
  `/XRefStm S /Prev S` names, its records counted once: 8 or 10 open, 7 or 9 fail) and
  `a_prev_from_another_trailer_reads_the_stream_again` (a stream a `/Prev` from another trailer
  reaches, its records counted again, #1504: 10 opens, 9 fails).
- `max_xref_sections`: `/Prev` sections plus distinct `/XRefStm` streams read (a `/Prev 0`
  read as no `/Prev` is no section, #1141), a stream counted once when the trailer whose
  `/XRefStm` read it also names it as `/Prev` (#1028), and twice when a `/Prev` from another
  trailer reaches it (#1504). Tests: `the_shared_stream_counts_once` (2 or 3 open, 1 or 2 fail),
  `a_prev_from_another_trailer_reads_the_stream_again` (5 opens, 4 fails),
  `a_hybrid_stream_that_is_filtered_or_over_a_limit` (2 opens, 1 fails),
  `a_stream_named_twice_is_read_once` (3 opens, 2 fails), `an_ignored_xrefstm_counts_nothing`
  (an ignored `/XRefStm` opens at 1; a failed stream's records stay counted: 6 opens, 5 fails;
  named by two tables, it is read once: 6 still opens).
- The lexing budget: the look-ahead, `stream`, the body's end search; the data is not lexed but
  read at constant work per record. Test: `the_stream_read_is_inside_the_lexing_budget` (one
  row per exit: no end-of-line, no `endstream`, bad `/W`, filtered, opens; each at `n − 1` and
  `n`), and the look-ahead's rows in `section_offset_look_ahead_is_inside_the_lexing_budget`.
  A stream that the trailer whose `/XRefStm` read it also names as `/Prev` is lexed once, its
  bytes against the budget and its objects against `max_objects_per_job` (#1028):
  `the_shared_stream_is_lexed_once` (crates/jpdf-syntax/tests/prev_xrefstm.rs; each at `n − 1`
  and `n`: against the `prev` twin, the `stm` twin for `-` and `root`, and pinned minima for
  `prev` and `both`). A `/Prev` from another trailer lexes it again (#1504), and an older
  trailer's repeated `/XRefStm S` costs only its key: `a_prev_from_another_trailer_reads_the_stream_again`.
- Field widths: 8 bytes at most (the `[8 8 8]` row reads, each 9 fails).
- Memory: records are pushed through `jpdf-mem` as a table's are (`mem::push`); no buffer is
  allocated for the data (it is a slice of the file). Test:
  `the_xref_stream_read_propagates_a_refusal` (every gauge read refused in turn, in a stream
  file and a hybrid file).
- Object streams: the table read and each object's parse are lexed, so they charge the lexing
  budget, checked before each answer (a refused memory charge answers as it is), and each
  object counts against `max_objects_per_job`. A slot ends at the next offset, so the
  objects of one object stream are lexed at most once each while their table and values stay
  cached; past the retained limit a table is lexed again per resolve, which the lexing budget
  bounds. Both budgets are per job (ADR 0046 point 2; specs/core/job-tally.md): each job
  starts at zero, and `Document::open` is one job. The pairs vector grows as pairs are read (a huge `/N` allocates nothing until its
  integers are there). Tests: `the_compressed_resolve_is_inside_the_document_limits` (four
  exits, each at `n` and `n − 1` lexed bytes; the object limit at the limit and one under),
  `the_table_is_cached_within_the_retained_limit` (at the limit, one under, one under the
  table), `the_compressed_resolve_propagates_a_refusal` (every gauge read of the resolve
  refused in turn, alone).

## Security
Self-check:
- Arithmetic: `count × record` and the cursor are `checked_mul`/`checked_add` against the data
  length; the entry count `checked_add` against `max_xref_entries`; object numbers
  `checked_add` in `u32`; the width sum is at most 24; a field is at most 8 bytes, folded into a
  `u64` without overflow; offsets, stream numbers and generations go through `try_from`.
- What broken implementation still passes? One that read records past the data (the short row
  fails), that ignored `/Index` (two subsections, `index_pairs_are_checked`), that let a stream
  entry override a table entry (H2, H3), that kept a failed `/XRefStm`'s first records (the
  `late` hybrid case, whose first record would make object 4 resolve), that read type
  2 as in use (`entry_types_resolve_as_table_18_says`), or that counted compressed entries
  out of `/Size`'s check (`compressed_entries_are_objects_for_size_and_lengths`).
- Each term of the readers: every `/W` shape, `/Index` shape, entry type and field range, data
  length and `/Filter` value has a rejecting row and an accepting neighbour in
  crates/jpdf-syntax/src/xref_stream_tests.rs.
- A hostile file can't make the reader decode anything (no filter runs in part 1), nor read
  outside the file (the body is a checked range; records are slices of it).
- Object streams: `/N`, `/First`, the pairs, the index and the slot bounds are `usize`/`u32`
  through `try_from` and `checked_add`; every slot is inside the stream's data, which is inside
  the file. What broken implementation still passes? One that read past `/First` for pairs
  (the `/First 4` row with a fifth integer after it), let a slot run into the next object or
  hold a second token (the `(ab`, `1 0`, `xx` and `stream` rows), accepted equal or decreasing
  offsets, ignored the table's number, kept a failed resolve's table, object stream or noted
  tolerances (`the_table_is_cached_within_the_retained_limit`,
  `a_failed_compressed_resolve_keeps_no_state`), cached a length read's table or kept an
  unusable one's noted kinds (`a_length_read_caches_no_table`,
  `an_unusable_compressed_length_notes_nothing`), let an object overlap the object stream
  (`an_object_inside_the_object_stream_overlaps_it_in_either_order`), or followed an object stream's compressed `/Length`, in
  either resolve order (`lengths_are_read_through_object_streams`,
  `an_object_streams_own_length_is_refused_in_any_order`).
  A hostile file can't make the reader decode anything in part 1 (no filter runs; a filtered
  or encrypted object stream is `Unsupported`).
- Items 1 and 2's measured readings (#1027): the white space before a stream section's header
  is stepped over by the lexer, each byte charged as any token's (`skip_whitespace` before
  the first token), so a run of it is bounded by the lexing budget; the comment check looks
  at the one byte the next token starts with; `white_space_before_a_stream_section_is_charged`
  (crates/jpdf-syntax/src/xref.rs) pins the charge at the exact budget. What broken
  implementation still passes? One that checked the header's number past white space against
  something other than the stream's own in-use records that agrees with them on every table
  row (each row's stream lists only objects 0 to 5), or that read the header-number rows at
  the offset itself otherwise (the known gap of #1499 is pinned to today's reading), or a
  `/Length` shape at `/XRefStm` outside the table's (#1500).
  crates/jpdf-syntax/tests/xref_stream_offsets.rs fails a reader that accepts a comment,
  rejects white space, skips no `OffsetBeforeToken` note, drops the note of a read
  `/XRefStm`, reads a stream past white space whose records don't list its number, refuses
  an indirect `/Length` at `startxref` or `/Prev`, or reads one, or a recovered direct one, at
  `/XRefStm` (each checked by hand), or one whose stream object doesn't resolve past white
  space; it also checks that every row is the script's input, once, in its order;
  `a_prev_zero_back_to_a_stream_past_white_space_ends_the_chain` fails one that keeps the
  offset rather than the header as the section's start, and
  `a_prev_zero_at_a_header_before_a_stream_is_no_prev` one that rebuilds there.
- Not seen by these tests: real-world streams, which are filtered (#1024's and #1037's corpus
  checks).

## Accessibility
None.

## Platforms
Same on every platform: the engine reads bytes.

## Performance
Constant work per record, no copy of the data. Not measured separately: the corpus run covers
it once #1024 makes real files reach it.

## Tests
crates/jpdf-syntax/src/xref_stream_tests.rs (one test per set above),
crates/jpdf-syntax/tests/xref_stream_offsets.rs (items 1 and 2's offsets and indirect lengths
against the engine table, every row, and `measured_stream_readings`), the updated look-ahead
tests in crates/jpdf-syntax/src/xref.rs, `the_xref_stream_read_propagates_a_refusal` in
crates/jpdf-syntax/src/mem_tests.rs, crates/jpdf-engine/tests/open.rs
(`startxref_at_a_non_xref_object_is_malformed`, `hybrid_file_is_read_through_its_table`) and
tools/jpdf-cli/tests/cli.rs (an unfiltered stream file opens; a filtered one is exit 3; the
same with the catalog in an object stream), crates/jpdf-syntax/src/objstm_tests.rs (one test per
item of Object streams) and `the_compressed_resolve_propagates_a_refusal`. Item 6's bytes left
over: `data_length_must_cover_the_records` and the `long` case of
`a_hybrid_files_stream_comes_after_its_table` (xref_stream_tests.rs), and
crates/jpdf-cos/tests/xref_stream_long.rs, which reads every row of the engine table (#1025).
A `/Prev` to the `/XRefStm` stream: crates/jpdf-syntax/tests/prev_xrefstm.rs reads every row of
its engine table and pins the counts at the limits (#1028), and a `/Prev` from another
trailer reading the stream again (`a_prev_from_another_trailer_reads_the_stream_again`, #1504).
