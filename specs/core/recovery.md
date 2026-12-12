# Recovery report

Area: syntax (`crates/jpdf-syntax`, with kinds from `crates/jpdf-cos`, `crates/jpdf-crypt` and
`crates/jpdf-filters`)
ISO 32000-2 clauses: §7.3.5 (names), §7.3.8.1 (stream objects), §7.5.4 (cross-reference
table), §7.5.5 (trailer), §7.5.6 (incremental updates), §7.5.8.4 (hybrid files), §7.6.4.2
(Table 21), §7.7.2 (catalog), §7.7.3 (page tree)
Journeys: none (no UI yet; ADR 0021 Requirements on future callers 5 leaves how the apps show a
repaired document to the first save flow)
Status: implemented (#587, ADR 0021 task 1); the rebuild started by the chain read
(#1032) and the one started by a used entry (#999) are implemented (specs/core/rebuild.md).
#999 removed `OffsetPastEnd` (ADR 0021 point 7); `RepeatedKey` is #1120 (part 4 of #739);
`PrevZero` is #1141; the three stream kinds are #980; `FilterEodMissing` is #985;
`XrefStreamDataLong` is #1025; `ObjStmType` is #1038

Decided in ADR 0021 (points 1, 6 and 7); P11 is the principle reviewers check, P14 and ADR 0025
the evidence a new or changed tolerance needs, P22 the reading of a repeated key.

## Behavior
1. **Admission rule** (ADR 0021 point 1). Every deviation from ISO 32000-2 the reader accepts
   is a **tolerance** listed in the table below, or the **rebuild** (specs/core/rebuild.md).
   Anything else is
   `Malformed`. A tolerance has one reading given the file's own cross-reference data: it never
   chooses between two objects for one reference. Bytes and entries the reader never looks at
   are not tolerances: what follows an object's value (a missing `endobj`), the file header
   (§7.5.2), and the entries no reader reads yet (a page's `/Parent`, `/MediaBox` or
   `/Resources`, the trailer's `/ID` of a document without `/Encrypt`). A value ISO 32000-2
   defines is not one either: a `null` entry is no entry (§7.3.7), an integer with leading
   zeros or a sign (§7.3.3), an unknown escape in a literal string (§7.3.4.2: the backslash is
   ignored), an odd final digit of a hexadecimal string (§7.3.4.3), white space and comments
   between tokens (§7.2.3, §7.2.4).
2. **The report.** `jpdf_syntax::Recovery` holds the rebuild's cause (`RebuildCause`, the causes
   of ADR 0021 point 2; set when the scan's view replaced the file's cross-reference, and
   then the kinds the chain read and the scan's lexer noted are dropped with the chain's view,
   specs/core/rebuild.md item 6) and a `Tolerances` set: one bit per kind of
   the exhaustive enum `Tolerance` (27 kinds, `Tolerance::ALL`; bit 3, `OffsetPastEnd`'s until
   #999, is `RepeatedKey`'s; bit 16, `PrevZero`'s, made the set a `u32`, #1141; bits 22 to 24
   are the stream kinds, #980; bit 25 `FilterEodMissing`, #985; bit 26 `XrefStreamDataLong`,
   #1025), so the report is bounded and
   logs no object. `Recovery::is_intact()` is true when there is neither.
   - `XrefDocument::recovery()`: the kinds the cross-reference read applied, joined with those
     the lexer and the resolves so far applied (`NameEscape`, `OffsetBeforeToken`,
     `RepeatedKey`, and the stream kinds, which a cross-reference stream's read in the chain
     notes too). What the chain read's lexer and stream reads noted is kept with the view once
     the chain is read, so a new job keeps it (#980, PR #1320 R1.1;
     `the_chain_reads_stream_kinds_stay_with_the_view`). A resolve
     that fails takes back what it noted, so only reads that succeeded report (test
     `a_failed_resolve_reports_no_tolerance`). The kinds noted by resolves are kept in the job's
     tally with the lexing budget (`LexBudget`), which every parse of the job shares; the view
     (entries, trailer) doesn't change. A new job starts with no kind noted, so kinds noted
     after `open` go with the later job's result (ADR 0046 point 6; specs/core/job-tally.md
     item 7), while `Document::recovery` stays what the open's job noted.
   - `jpdf_cos::flat_page_tree(doc, limits)` returns the page count and the kinds its walk
     applied; `flat_page_count` returns the count alone, as before.
   - `jpdf_engine::Document::recovery()`: the syntax report taken after the page walk, with the
     walk's kinds added, fixed when `open` returns.
   - `jpdf_crypt`'s `Scheme::tolerances` holds its kind; no open calls the handler yet (#581
     wires it in and adds the kind to the document's report).
   - `jpdf_filters`' `Decoded::tolerances` holds the kinds the decode's stages applied
     (specs/core/filters.md); nothing on the open's path decodes a stream yet, so no document
     report holds them.
   - `jpdf-cli`'s output doesn't change (ops/judge/CONTRACT.md §1), nor its exit code, except
     for a file whose open item 4's resolves take over a limit (exit 2, as for any limit).
3. **A kind is set exactly when its tolerance changed what was read**: for the reading of the
   view, an entry overridden by a newer section's entry for the same number is not read
   (`past-end-replaced`), and a deviation that changes nothing (a `/Size` above the highest
   number, `/XRefStm null`) sets nothing. The exception is `RepeatedKey`: it is set for a
   repeated key a reporting read reads, whatever the entries' values, two equal ones included,
   since telling whether a repeat changed the reading would compare its values, which ADR 0033
   rules out (P22). The three stream kinds (#980) are noted where `stream::read_body` reads a
   body: by a resolve (a stream, an object stream's body) and by the chain read of a
   cross-reference stream. `StreamDataStart` is set for every start it accepts other than CR LF
   or LF right after `stream`; `EndstreamGlued` for a regular byte (§7.2.3) right after the
   `endstream` a usable `/Length` reaches (white space, a delimiter or the end of the file there
   ends the keyword and sets nothing); `StreamLengthRecovered` whenever the data was searched
   for (specs/core/streams.md item 7). A search's `endstream` sets no `EndstreamGlued`, whatever
   follows it: the search's own kind covers that reading. An `/XRefStm` stream read and then
   ignored takes its kinds back with the rest of its read
   (`an_ignored_xrefstm_takes_back_its_stream_kinds`). The rebuild scan's stream reads may note
   `StreamDataStart` and `StreamLengthRecovered`, which are dropped with the chain's view
   (specs/core/rebuild.md item 6); the scan makes no `EndstreamGlued` check.
4. **The walk reads three more entries** to report them: the catalog's `/Type`, and the page
   tree root's `/Type` and `/Count`, each resolved one hop when it is a reference, as the walk
   reads a kid's `/Type`. They are read after the kids have been walked, so a malformed tree
   fails with the error it gave before. A reference among them whose object is malformed (a
   header that doesn't match its entry, overlapping objects, a body that fails to parse) is read
   as a value that is not the expected one, so it sets the entry's kind and the open goes on,
   and a reference to a free or missing object is null, which sets it too. A limit met by one
   of these resolves (the lexing budget, objects per job, the memory limit) fails the
   open, as a limit met by the walk does (ADR 0017: a refused charge is never ignored); that is
   the only way these reads change an open's result.

### The tolerances
Engines: qpdf 12.4.2 (`qpdf --show-pages`, counting `page` lines, and `qpdf --check` for
warnings), mutool 1.28.6 (`mutool pages`, counting `<page` lines), pdfinfo 26.11.0
(`pdfinfo -l 100 -box`, counting `MediaBox` lines), run on 2026-12-06 (and on 2026-12-07 for
ADR 0039's probe: the `/Count` and trailer `/Root` cells, with `mutool info` and pdfinfo's
`Pages:` line too) on the fixtures of
`crates/jpdf-engine/tests/recovery.rs` (written out by the test's `cases()`; the script is not
committed). Each fixture is a 2-page file (catalog 1, root 2, pages 3 and 4); "2" means the
engine shows 2 pages, each without a failure for that page, "none" that it shows no page,
"2 of 5" that it reports 5 and shows 2, and "warns" that it prints a warning or repairs. An
engine's own count is not what it shows: mutool prints one `<page pagenum="0">` element when it
fails, which shows no page, and pdfinfo's `Pages:` line is the root's `/Count`, whatever the
kids. jpdf opens every fixture of `cases()` as 2 pages; the inputs listed as refused are
`root_comes_from_the_newest_trailer_only`'s. Every row but eleven was on main before ADR 0025 merged (2026-12-05), so it is listed
without an enumeration (ADR 0025 Requirements on future callers 1); a change to its pattern
adds its table. The two stream rows exempt by name in that requirement (PR #756's items 5 and
7, landed by #796) are listed the same way, with the fixtures of specs/core/streams.md's
consensus table. Four of the later rows carry their own evidence: the stream data start (#796)
its committed engine table `crates/jpdf-syntax/tests/engines/stream_start.tsv` and the test
that reads it (specs/core/streams.md item 4); `EncryptNullOverOlder` (#870) and
`EncryptAbsentOverOlder` (#1042) their committed engine table
`crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv` and the test that reads it, and
`PermissionsOutOfRange` (#882), `UserFieldShort` and the `/V2` and `/AESV2` readings of
`CryptFilterLength` (#881) their committed engine table `crates/jpdf-crypt/tests/engines/r234.tsv`
and the test that reads it, `r234_table`; `PasswordFieldLong`, `OwnerFieldShort`,
`PermsLength` and the `/AESV3` reading of `CryptFilterLength` (#912) their committed engine table
`crates/jpdf-crypt/tests/engines/r56_tolerances.tsv` and the test that reads it, `r56_table`
(specs/core/security-handler.md item 7). `RepeatedKey` (#1120) changes no reading, so its
fixtures were not run through the engines for it (some were for another row, which says
so); how they read a repeat is specs/core/repeated-keys.md's
table, for the keys its row names. `PrevZero` (#1141) is exempt by name (ADR 0025 Requirements
on future callers 1, ADR 0021 row 6), so it is listed without an enumeration; its fixtures
were run on 2026-12-09, those of `crates/jpdf-engine/tests/rebuild.rs` through
`JPDF_REBUILD_DUMP` and the two of `cases()` written out by hand.
The FlateDecode Adler-32 row (#574) is measured and not agreed: #1006's Flate engine table
(`crates/jpdf-filters/tests/engines/flate.tsv`, specs/core/filters.md) shows qpdf reading a
wrong checksum and mutool warning on it, so P14 doesn't admit it; the Inflate backend ignores
the checksum, so jpdf-filters still accepts it, until #1356 refuses it. Nothing on the open path
decodes streams yet. `FilterEodMissing` (#985)
carries its committed engine table `crates/jpdf-filters/tests/engines/filters.tsv` and the test
that reads it, `rows_read_as_iso_or_where_both_engines_agree` (specs/core/filters.md, The engine
table); its fixtures are the table's rows, not `cases()`. `XrefStreamDataLong` (#1025) carries
its committed engine table `crates/jpdf-cos/tests/engines/xref_stream_long.tsv` and the test
that reads it, `a_long_stream_is_read_as_both_engines_read_it` (specs/core/xref.md item 6); its
two `cases()` fixtures were run by hand on 2026-12-11. `ObjStmType` (#1038) carries its
committed engine table `crates/jpdf-syntax/tests/engines/objstm_type.tsv` and the test that
reads it, `jpdf_reads_every_object_stream_type_as_the_engines_do` (specs/core/xref.md, Object
streams item 2); its five `cases()` fixtures and `repeat-objstm-type` were run by hand on
2026-12-12.

| Kind (crate) | Deviation and jpdf's reading | Fixture → engines | Near miss (sets nothing) |
|---|---|---|---|
| `StartxrefLayout` (syntax) | §7.5.5: the last lines are `startxref`, the offset and `%%EOF`. Set unless the keyword starts a line (or the file), and one end-of-line marker (CR, LF or CRLF) separates it from the decimal offset and the offset from `%%EOF`, after which at most one end-of-line marker ends the file. `startxref` is searched in the last 64 KiB and its offset read as a token. | `startxref-junk-after`, `-blank-lines`, `-no-eof`, `-one-line`, `-mid-line` → 2, 2, 2 | `startxref-crlf`, `startxref-no-final-eol` |
| `XrefEntryLayout` (syntax) | §7.5.4: each entry is a 20-byte record (10-digit offset, space, 5-digit generation, space, `n` or `f`, a 2-byte end-of-line `SP CR`, `SP LF` or `CR LF`), the first right after the subsection line's end-of-line marker and each next one right after the previous record. Set for any entry that isn't; entries are read as three tokens. | `entry-bare-lf`, `entry-bare-cr`, `entry-last-bare-lf` (only the last entry) → 2, 2 (mutool repairs), 2; `entry-padded-field` → 2 (qpdf warns), 2, 2; `entry-blank-line` → 2 (qpdf warns), 2 (mutool repairs), 2 | `entry-sp-lf`, `entry-sp-cr` |
| `OffsetBeforeToken` (syntax) | A `startxref`, `/Prev` or in-use entry offset at white space or a `%` before the `xref` keyword or the `N G obj` header it leads to (before a stream section's header, white space only: a comment there holds no section, #1027, specs/core/xref.md item 1; and a `/Prev 0` whose token there starts a section already read, read as no `/Prev`, `PrevZero`), which the reader skips as it skips white space between tokens. | `startxref-offset-at-eol` → 2 (qpdf warns "extraneous whitespace seen before xref"), 2, 2; `object-offset-at-eol` → 2, 2, 2; a stream section's: crates/jpdf-syntax/tests/engines/xref_stream_offsets.tsv (qpdf, mutool and pdfinfo read the stream after any run of Table 1 white space at a `startxref`, `/Prev` or `/XRefStm` offset; after a comment mutool repairs) | `intact`; a comment before a stream section's header (`NoSectionAtOffset`, or `XRefStmIgnored`) |
| `TrailerEntryFallback` (syntax) | The `/Size` (an integer) kept is not the newest trailer's own: the newest has none usable (its entry as `Dict::get` reads it, P22: absent, null, or another type), and an older trailer gives it (§7.5.6; #78). `/Root` comes from the newest trailer only (ADR 0039 point 3): an update trailer whose `/Root` (as `Dict::get` reads it) is absent, not a reference or a direct dictionary is refused with `trailer /Root is not a reference` (`root_comes_from_the_newest_trailer_only`). | `update-no-size` → 2 (qpdf reconstructs), 2 (mutool repairs), 2 | `update-with-root`, `duplicate-root-usable-last` (`/Root 7 /Root 1 0 R` in one trailer, `RepeatedKey`) → 2 (qpdf warns of the duplicate), 2, 2; refused since ADR 0039: `update-no-root`, `update-root-integer`, `/Root null` → none (qpdf: "unable to find /Root dictionary", exit 2), none (mutool: "non-page object in page tree", then "cannot find page tree"), 2; `update-duplicate-root-unusable-last` (`/Root 1 0 R /Root 7`) → none (qpdf: "last occurrence overrides earlier ones", then "unable to find /Root dictionary"), none (mutool, a failed page-zero marker only), 2, as `update-root-integer`; a direct catalog dictionary naming the older page tree → 2, 2, 2, or a page tree of 3 pages the update adds → 3, 3, 2 (the older tree) |
| `SizeMissing` (syntax) | No trailer of the chain has an integer `/Size` (Table 15: required); nothing reads `/Size`. | `no-size`, `size-not-integer` → 2 (qpdf reconstructs), 2 (mutool repairs), 2 | `intact` |
| `SizeTooSmall` (syntax) | An in-use or compressed (type 2, #575) entry of the view whose number is the kept `/Size` or more (Table 15: one more than the highest number); the entry is read as listed (#558 item 3). | `size-top-entry` (`/Size 4`) → 2 (qpdf warns), 2 (mutool warns), 2; `size-below` (`/Size 3`) → 2 (qpdf warns), 2 (mutool repairs), 2 | `size-above` (`/Size 9`), `intact` (`/Size 5`) |
| `EncryptNullOverOlder` (syntax) | The newest trailer's `/Encrypt` is null (alone, or as the last entry of a repeated key, P22) and its `/Root` is a reference, which makes the document unencrypted (#861, ADR 0022 point 5); set when an older trailer of the chain has an `/Encrypt` value, which §7.3.7's reading would have refused. | `encrypt-null-over-older` → 2, 2, 2 (and `crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv`) | `encrypt-null-alone` |
| `EncryptAbsentOverOlder` (syntax) | §7.5.6: an update trailer repeats the previous trailer's entries. The newest trailer has no `/Encrypt` key and its `/Root` is a reference, which makes the document unencrypted (the owner's ruling on #869, option 1; ADR 0022 point 5); set when an older trailer of the chain has an `/Encrypt` value: refused before #869, or plain with `EncryptNullOverOlder` when a middle trailer's lone null decided (it was the newest older trailer with an `/Encrypt` key). | `encrypt-absent-over-older` → 2, 2, 2 (and `crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv`) | `encrypt-absent-over-older-null` (the older trailer's lone null) |
| `XRefStmIgnored` (syntax) | A table's trailer has a non-null `/XRefStm` that isn't the offset of a readable unfiltered cross-reference stream (§7.5.8.4): an offset that holds none, is negative, past the end, inside a section read or at a comment before a stream (#1027: qpdf steps over it, mutool repairs), a value that isn't an integer, a malformed stream, a `/Length` that isn't a direct integer spanning the data, indirect or recovered (#1027: qpdf reconstructs, mutool and pdfinfo read the stream), or a filtered one until #1024; the table is read alone, as before #575 (specs/core/xref.md, Hybrid files). A stream's own `/XRefStm` is not read and sets nothing. | `xrefstm` (an offset that holds no stream) → 2 (qpdf reconstructs), 2 (mutool repairs), 2; `xrefstm-repeat-value-last` (`/XRefStm null /XRefStm 3`, P22) → 2 (qpdf reconstructs), 2 (mutool repairs), 2; the cases of `a_hybrid_files_stream_comes_after_its_table` | `xrefstm-null`, `xrefstm-repeat-null-last` (`/XRefStm 3 /XRefStm null`) → 2 (qpdf warns of the duplicate), 2, 2; a readable stream (H1 of specs/core/xref.md) |
| `XrefStreamDataLong` (syntax) | §7.5.8.2 and §7.5.8.3: a cross-reference stream's data is its records, `count × (w1 + w2 + w3)` bytes for each `/Index` subsection. When `/Index` has a subsection and each has a count of at least 1 and the data is what its `/Length` spans, data with one or more bytes after the last subsection's records, whatever their values, is read by its records; the bytes after them are not read (specs/core/xref.md item 6). In the `startxref` section, a `/Prev` section and a hybrid file's `/XRefStm`, unfiltered (filtered ones are #1024's). | `crates/jpdf-cos/tests/engines/xref_stream_long.tsv` (877 inputs; its 616 over-length rows of the five shapes whose subsections each list an entry: 1 to 100 bytes over, zero, 0xFF and record-shaped fills, the 256 values of one byte, `/Index` absent, one subsection, two, one under a larger `/Size` and a gap, three sections): qpdf (warns "Cross-reference stream data has the wrong size") and mutool list the same entries, those of the records, and show 1 page, as pdfinfo does; `cases()`' `xref-stream-data-long` and `xrefstm-data-long` (`/Length 50` over 49 bytes, taking in the LF before `endstream`) → 2 (qpdf warns), 2, 2 | the table's exact-length rows; its over-length rows with a subsection of count 0 or `/Index []` (qpdf reconstructs, mutool reads the records), refused as `Malformed("cross-reference stream data too long")`; over-length data the `endstream` search found (`StreamLengthRecovered`, not in the table; `data_length_must_cover_the_records`), refused as too long; its rows one byte short (qpdf reconstructs; split on all but the gap shape, #1373), refused as `Malformed("cross-reference stream data too short")`; each refusal is a rebuild, or `XRefStmIgnored` for an `/XRefStm` |
| `ObjStmType` (syntax) | §7.5.7, Table 16: an object stream's dictionary has `/Type /ObjStm`. Any other `/Type`, as `Dict::get` reads it (P22): absent, null, another name, a string, a number, a boolean, an array, a dictionary or a reference (not followed, so one to `/ObjStm` too), is read as an object stream all the same; its `/Filter`, `/N` and `/First` are checked as before (specs/core/xref.md, Object streams item 2). Noted in the table's read, so a resolve that fails takes it back and a resolve through the cached table notes it again. | `crates/jpdf-syntax/tests/engines/objstm_type.tsv` (22 inputs, the `/Type` shapes of specs/core/xref.md's item 2): qpdf (warns "supposed object stream 5 has wrong type" where `/Type`, resolved, is not `/ObjStm`) and mutool read the compressed object 6 alike, and all three engines show one page: qpdf lists it as `3 0 R`, mutool and pdfinfo give it the media box `[0 0 13 17]`; `cases()`' `objstm-type-missing` (`/Type` renamed `/Xype`), `objstm-type-xref` (`/Type /XRef`), `repeat-objstm-type-last` (`/Type /ObjStm ... /Type /XRef`, P22's last entry) and `repeat-objstm-type-null-last` (`... /Type null`), both with `RepeatedKey` → 2 (qpdf warns), 2, 2 | `stream-intact`, `repeat-objstm-type` (`/Type /ObjStm`, its last entry) and `repeat-objstm-type-first` (`/Type /XRef ... /Type /ObjStm`), both with `RepeatedKey` only → 2 (qpdf warns of the duplicate and no wrong type; like `stream-intact`, it also repairs both pages' missing `/Resources`), 2, 2; the table's `/Type /ObjStm` and `/Type /Obj#53tm` rows |
| `StreamDataStart` (syntax) | The stream data start (specs/core/streams.md item 4, ADR 0025 point 5): §7.3.8.1 puts CRLF or LF after `stream`; the data also starts after `SP*` then CR LF, LF, CR, a single HT or FF whose next byte is not in W (HT, LF, VT, FF, CR, SP), or, after at least one SP, a single VT whose next byte is not in W. Set for every accepted start but CR LF or LF right after `stream`. | `crates/jpdf-syntax/tests/engines/stream_start.tsv` (31,398 inputs): every accepted input starts where qpdf and mutool both start it, and reports the kind exactly when its start is not CR LF or LF right after `stream` (`the_data_starts_where_both_engines_start_it`); `cases()`' `stream-start-cr`, `stream-start-space-lf` (object stream), `stream-start-xref-cr` (cross-reference stream) are shapes of that table, not run through the engines | `stream-intact` (LF), `stream-start-crlf`; the table's 3,677 rows that start with LF or CR LF report no `StreamDataStart` (some report `StreamLengthRecovered`: after LF CR the CR is data, and the table's `/Length 23` ends before it does); its split rows (a tab then a space, a NUL alone), refused as `Malformed` |
| `EndstreamGlued` (syntax) | A usable `/Length` whose data is followed, after white space, by the bytes `endstream` with a regular byte (§7.2.3) right after them (`endstreamendobj`); the data is the length's (specs/core/streams.md item 5; ADR 0025 point 3's exception). | its row in specs/core/streams.md's table → qpdf reads past the keyword (33 bytes), mutool the 23; `cases()`' `stream-endstream-glued` (`endstreamxendobj`, object stream) and `-glued-xref` (`endstreamendobj`, cross-reference stream), not run through the engines | `stream-intact` (white space after `endstream`); `stream-endstream-delimiter` (`endstream%`: a delimiter ends the keyword, §7.2.3; not run through the engines) |
| `StreamLengthRecovered` (syntax) | A `/Length` missing, not an integer, unusable, negative, past the end of the file, or not followed by `endstream`, or a cross-reference stream's indirect `/Length` at a `startxref` or `/Prev` offset, which is never resolved, when its entries read (a `Malformed` of its entries, past the body read, is `Unsupported` under it; #1027, specs/core/xref.md item 2): the data runs to the first `endstream`, minus one end-of-line marker before it (specs/core/streams.md item 7; ADR 0021 point 7). | its rows in specs/core/streams.md's table → both engines recover, except a too-long `/Length` that ends inside the file (`/Length 28`), where mutool reads to the end of the file and jpdf follows qpdf, which stops at the first `endstream`; `cases()`' `stream-length-missing` (object stream) and `stream-length-long-xref` (`/Length 59` over 49 bytes, cross-reference stream), not run through the engines | `stream-intact` (a usable `/Length` followed by `endstream`) |
| `NameEscape` (syntax) | §7.3.5: `#` introduces two hexadecimal digits, and a name holds no 0 byte. A `#` not followed by two hexadecimal digits is kept as `#`; `#00` is read as a 0 byte. Set by the lexer, in any object or trailer read. | `name-stray-hash` (`/X#`), `name-one-hex-digit` (`/X#4`), `name-hash-non-hex` (`/X#zz`), `name-hash-00`, `name-in-trailer` → 2 (qpdf warns), 2, 2 (pdfinfo prints syntax errors for `/X#4`) | `name-escape` (`/X#23`), `name-hash-01` |
| `RepeatedKey` (syntax) | §7.3.7: a dictionary's keys are unique. A key with two or more entries, whatever their values, in a dictionary a reporting read reads it from; it is read by P22's rule (`Dict::lookup` answers what `Dict::get` answers, the last entry since #976, and whether the key repeats, comparing stored keys with the looked-up name only). Noted by: the chain read's trailer reads (`/Root` in the newest trailer, the only one read for it since ADR 0039 point 3; `/Size` in each trailer read while that entry is still missing, `/Prev`, `/XRefStm` in a table's trailer, each trailer's `/Encrypt` up to a selected value (the newest's included, and an older one's once the newest has decided), the `/ID` beside the selected `/Encrypt` in `XrefDocument::open`); a cross-reference stream's `/Type`, `/Length`, `/Filter`, `/W`, `/Index` and, without `/Index`, `/Size`; in a resolve (taken back when it fails), a stream's `/Length` and an object stream's `/Type`, `/Filter`, `/N`, `/First` and `/Length`; the walk's catalog `/Pages` and `/Type`, root `/Type`, `/Kids` and `/Count`, each kid's `/Type`, and the `/Kids` of a kid whose `/Type` is not a name. Not noted: the rebuild scan's reads (its view replaces the chain's, specs/core/rebuild.md item 6), and jpdf-crypt's `Scheme::tolerances` and jpdf-filters' chain, which note it once they report on the open path (#581). | `repeat-trailer-size`, `duplicate-root-usable-last`, `repeat-update-root`, `repeat-update-prev`, `repeat-older-size-read` (with `TrailerEntryFallback`), `repeat-older-encrypt` (with `EncryptAbsentOverOlder`), `repeat-xrefstm`, `repeat-xref-type`, `-size`, `-w`, `-index`, `-filter`, `-length`, `repeat-objstm-n`, `-first`, `-filter`, `-length`, `repeat-catalog-pages`, `-pages-null-first` (newly read since #976), `-type`, `repeat-root-type`, `-kids`, `-kids-null-first` (likewise), `-count`, `repeat-kid-type`, `-kids` (with `UntypedPage`) → not run through the engines (the kind changes no reading). `repeat-objstm-type`, `-type-first`, `-type-last` and `-type-null-last` (the last two with `ObjStmType`) were run through the engines by hand for `ObjStmType`'s row. specs/core/repeated-keys.md's table (`crates/jpdf-cos/tests/engines/repeated_keys.tsv`) measures how they read a repeat for the trailer's `/Root`, `/Size` and `/Encrypt`, an update's `/Root` and `/Prev`, the catalog's `/Pages` and `/Type`, the root's `/Kids`, `/Count` and `/Type` and a kid's `/Type` and `/Kids`: each engine reads each repeat as its last entry alone, as jpdf does (below). `/XRefStm`, `/ID`, an older trailer's `/Size` and `/Encrypt`, the cross-reference stream keys but `/Type` (whose `a`, `b`, `ab` and `ba` rows are `crates/jpdf-cos/tests/engines/repeated_keys_xref.tsv`, specs/core/repeated-keys.md) and the object stream keys but `/Type` (whose four fixtures above were run by hand for `ObjStmType`'s row) are unmeasured | `repeat-older-root-size-unread` (an older trailer's repeats, not read), `repeat-unread-keys` (`/Lang`, `/X`, `/Parent`, `/Info`), `repeat-xref-unread`, `repeat-xref-index-once`, `repeat-objstm-unread`, `repeat-kid-kids-typed` (a typed kid's `/Kids`, not read), `stream-intact`, `hybrid-intact` |
| `PrevZero` (syntax) | §7.5.5: `/Prev` is the offset of the previous section. A `/Prev 0` (in a table's trailer or a cross-reference stream's dictionary) where offset 0 holds no section is read as no `/Prev`: the chain ends at the section that has it (ADR 0021 point 2, row 6, with qpdf and poppler against mutool's repair; #558 item 2). Offset 0 holds no section when neither `xref` nor a cross-reference stream's dictionary is there, past any white space and comments, or when the token there starts a section the chain already read (specs/core/rebuild.md item 1), or when a cross-reference stream comes after a comment there (the file header; a comment before a stream holds no section, #1027, specs/core/xref.md item 1). | `prev-zero`, `prev-zero-stream` (`cases()`) → 2 (no warning about it), 2 (mutool: "invalid offset for previous xref section", repairs), 2; rebuild.rs `prev-zero`, `prev-zero-stream`, `prev-zero-update` → the same; `prev-zero-object-at-0` (no header, object 1 at offset 0) → none (qpdf: "can't find PDF header", then "unable to find /Root dictionary", as for that file without `/Prev 0`), 2 (mutool repairs), 2 | a section at offset 0 not read yet that `/Prev 0` reaches is followed: in a file without a header (`prev-zero-section-at-0`, opens intact), or past a header, a binary comment line or a line break (`prev-zero-table-after-header`, `-binary-line`, `-line-break`, `OffsetBeforeToken`; same engine readings) and one there that fails to parse is `BadSection` (`prev-zero-bad-section-at-0`, rebuilt): no engine follows it (qpdf fails, no header; mutool repairs, 2; pdfinfo reconstructs, 2); `/Prev 0` back to a section read at offset 0 is `PrevLoop` |
| `CatalogType` (cos) | The catalog's `/Type` is not the name `Catalog` (§7.7.2); it decides nothing. | `catalog-untyped`, `catalog-typed-foo` → 2 (qpdf warns), 2, 2 | `catalog-type-indirect` (`/Type 5 0 R`, object 5 `/Catalog`) |
| `PageTreeRootType` (cos) | The root's `/Type` is not the name `Pages` (§7.7.3.2); it is read as a node because it has `/Kids` (PR #734). | `root-untyped`, `root-typed-page` → 2, 2 (mutool warns), 2 | `root-type-indirect` |
| `UntypedPage` (cos) | A kid without a name as `/Type` (absent, null or another type) and without a non-null `/Kids` is read as a page (§7.7.3.3; #78). | `kid-untyped`, `kid-type-null` → 2, 2 (mutool warns), 2 | `intact` |
| `PageCountMismatch` (cos) | The root's `/Count` (resolved one hop) is not an integer equal to the number of kids; the kids found win (§7.7.3.2). Kept on every fixture by ADR 0039 point 3: qpdf shows the same 2 pages. | `count-wrong` (`/Count 5`), `count-wrong-3` (`/Count 3`) → 2, 2 of 5 (3) ("Document claims to have 5 pages, but only has 2", then fails at page 3), 2 of 5 (3) (`Pages: 5`, fails on each later page); `count-missing` and `count-indirect-free` (a reference to a free object) → 2, none ("too many kids in page tree", then "cannot find page 0"), none ("Page count in top-level pages object is wrong type (null)"); `count-zero` (`/Count 0`) → 2, none (as `count-missing`), none ("Invalid page count 0"); `count-negative` (`/Count -1`) → 2, none ("Invalid number of pages"), none ("Invalid page count -1"); `count-wrong-low` (`/Count 1`) → 2, 1 ("too many kids in page tree"), 1 (`Pages: 1`); `count-real` (`2.0`) → 2, 2, 2 | `count-indirect` (`/Count 5 0 R`, object 5 `2`) |
| none, to be refused by #1356 (filters) | §7.4.4.1 and RFC 1950: a zlib stream ends with the Adler-32 of its data. A FlateDecode stream whose Adler-32 is wrong decodes to its bytes (`jpdf_traits::Inflate` lets a backend ignore the checksum; the miniz adapter does). Not on the open path yet. Not agreed (#1006's Flate engine table: qpdf reads it, mutool warns). | `flate-adler` rows of `crates/jpdf-filters/tests/engines/flate.tsv` | the same stream with its Adler-32 (`damaged_streams` in `crates/jpdf-filters/tests/flate.rs` has both) |
| `FilterEodMissing` (filters) | §7.4.2: ASCIIHexDecode data ends at `>`. Data with no `>` is read to its end when it ends after a whole number of pairs, holds no NUL, and no stage of the chain has a parameter dictionary; an empty input reads as empty. Not on the open path yet. | the engine table's agreed rows where ISO refuses (1,097) → qpdf and mutool decode each to the same bytes, which jpdf gives | `44>`; refused, the engines split: `444` (qpdf pads a 0, mutool drops the digit), `44\x00` (qpdf refuses the NUL), `41` with `/DecodeParms << >>` (qpdf doesn't decode it) |
| `PermissionsOutOfRange` (crypt) | `/P` outside the signed 32-bit range is read by its low 32 bits (§7.6.4.2; the table and probe in specs/core/security-handler.md item 7). Not on the open's path until #581. | `r234_table`'s nine `/P` rows outside that range (from 2147483648 to 2^63 − 1 and from -2147483649 to -2^63) → both open with the user and the owner password to the key of the low 32 bits, the content stream decrypted to its text; `permissions_are_the_low_32_bits` rows marked `t` | its rows without `t` (`-4`, `2147483647`, `-2147483648`); `1.5` (`Malformed`; the engines split) |
| `PasswordFieldLong` (crypt) | §7.6.4.4 Table 21: a revision 5 or 6 `/O` and `/U` are 48 bytes. One of 49 bytes up to `MAX_AES_FIELD_BYTES` (32 MiB, the parser's default string limit) is read by its leading 48 (ADR 0022 point 11). Not on the open's path until #581. | `r56_table`'s `/O` and `/U` rows of 49 to 66 bytes and the 1024-byte and 8 MiB tails, each all 0 and all 0xFF → qpdf and mutool open each with the user and the owner password | the 48-byte rows; a `/U` of 47 bytes (`Malformed`) |
| `OwnerFieldShort` (crypt) | §7.6.4.4 Table 21: a revision 5 or 6 `/O` is 48 bytes. One of exactly 32 bytes is read as having no owner password: the user password unlocks, the owner password doesn't. Not on the open's path until #581. | `r56_table`'s 32-byte `/O` rows → both open with the user password and refuse the owner password | `/O` of 31 and 33 bytes (`Malformed`; the engines split) |
| `PermsLength` (crypt) | §7.6.4.4 Table 21: a revision 5 or 6 `/Perms` is 16 bytes. One of 17 to 33 bytes is checked by its leading 16; a shorter one is not checked (`NotChecked`, `/P` applies). Not on the open's path until #581. | `r56_table`'s `/Perms` rows of 0 to 15 and 17 to 33 bytes → both open with the user and the owner password (qpdf warns below 16) | the 16-byte rows; a 34-byte `/Perms` (`Malformed`) |
| `CryptFilterLength` (crypt) | §7.6.5 Table 25: an `/AESV3` crypt filter's `/Length` is 32 (or 256), a `/V2` or `/AESV2` one 16. Any value its engine table marks agreed (specs/core/security-handler.md item 7: for `/AESV3`, -1 to 40, the multiples of 8 from 48 to 1024, six extremes, ten reals; for `/V2` and `/AESV2`, 128, 16.0, 128.0 and a stream; for both, any name, string, array, dictionary or boolean) is read as no `/Length`: the file key is 32 bytes for `/V 5`, 16 for `/V 4`. Not on the open's path until #581. | `r56_table`'s `/Length` rows → both open with no password and the owner password, the content stream decrypted to its text; `r234_table`'s `/Length` rows → both open with the user and the owner password, the content stream decrypted | `/AESV3` `/Length` 32, 256, absent or null; 41 (`Unsupported`; the engines split); `/V2` and `/AESV2` `/Length` 16, absent or null; 5, 40 and 16.5 (`Unsupported`; the engines split) |
| `UserFieldShort` (crypt) | §7.6.4.4 Table 21: a revision 3 or 4 `/U` is 32 bytes. One of 16 to 31 bytes is read by its leading 16, the bytes Algorithm 6 compares. Not on the open's path until #581. | `r234_table`'s `/U` rows of 16 to 31 bytes of `r3`, `r4rc4` and `r4aes` → both open with the user and the owner password (mutool warns), the content stream decrypted | the 32-byte rows; a 15-byte `/U`, a revision 2 `/U` of 16 to 31 bytes and a 33-byte one (`Malformed`; both engines refuse) |

Two fixtures set two kinds or none on purpose: `two-kinds` sets `StartxrefLayout` and
`CatalogType` together, and `intact` (the generator's own shape, `jpdf_testgen`'s layout) sets
none.

A row listed without an enumeration (ADR 0025 Requirements on future callers 1) keeps an input
of its pattern while qpdf, or a majority of the engines on its row, read it as jpdf does, the
reading picks one object per reference, and jpdf shows every page an engine on its row shows;
any other input is read strictly (ADR 0039 point 1, P14). By that rule `PageCountMismatch` keeps
all its fixtures, where mutool and pdfinfo show fewer pages or none and qpdf shows jpdf's 2, and
`TrailerEntryFallback` lost its older-trailer `/Root` (ADR 0039 point 3): qpdf and mutool find
no `/Root` in `update-no-root`, and read a direct dictionary `/Root` as the catalog where jpdf
read the older trailer's. A session that questions such a row reruns its engines on its
fixtures and near misses and records the commands and versions here (ADR 0039 Requirements on
future callers 1).

A repeated key is read by P22's one rule, `Dict::get`'s (#739, #976): the last entry, and no
entry when that is null, for every dictionary the reader reads, `fill_from`'s `/Root` and
`/Size`, the trailer `/Encrypt` and `/ID` and the rebuild scan's trailers included. ISO
32000-2 §7.3.7 says keys are unique, so this is a tolerance: `RepeatedKey` (#1120) reports
that a key read repeats, not which entry was read. Its evidence is the engine tables of
specs/core/repeated-keys.md: qpdf, mutool and pdfinfo read every repeat of every row as the
file with its last entry alone (1,704 readings; the cross-reference stream's `/Type` rows show
the page each engine reads but not which entry it took), and jpdf reads every repeat row as its
last entry alone (`jpdf_reads_a_repeated_key_as_its_last_entry` in both tests). Where the
engines split on a repeat, they split as on its last entry alone, on what that value means, so
the rule refuses no repeat of its own (ADR 0025 point 3 needs no exception); the reading of
that one entry is the one-entry rule's question, unchanged.
`crates/jpdf-cos/tests/repeated_keys.rs` checks the kind on each of the table's 204 files
(`jpdf_reports_each_repeat_it_reads`: set on each of the 90 repeat files jpdf opens from the
chain's view, never on a one-entry file or a rebuilt one) and leaves it out of the reading it
compares between a repeat and its one-entry files.

## Persistence
Nothing is written. The report lives with the opened `Document`. ADR 0021 Requirements on
future callers 2 to 4 say what writers, redaction and signature verification must do with it.

## Undo
Not applicable.

## Errors
None new. The three entries item 4 adds to the walk fail the open only with a limit their
resolve meets (`limit exceeded: …`, exit 2).

## Limits
No new `Limits` field. The report is a 32-bit set plus one enum value: constant size, no
allocation. `EndstreamGlued`'s check looks at the one byte after `endstream`, not charged (as
item 4 of specs/core/streams.md looks at the byte after a tab); like any read it can ask for
that byte's chunk (`NeedData`, `a_glued_check_into_a_missing_chunk_is_need_data`). The rebuild
scan's check at a usable length's end makes no glued check, so it still reads at most its gap
and `endstream` (`the_scans_length_check_makes_no_glued_check`). The layout checks read bytes the reader already read: `startxref_intact` the
bytes from the keyword to the end, inside the 64 KiB window `find_startxref` searches (that
search is not charged to the lexing budget, as before); `entry_is_record` at most 21 bytes
around each entry (the 18 before its keyword's end, the 2 after, and for a subsection's first
entry the byte before those 18), not charged either: constant work per entry, so at most
21 × `max_xref_entries` bytes per document. The `/Size` check is one pass over the deduplicated
entries (at most `max_xref_entries`), after the sort. Item 4's resolves go through
`XrefDocument::resolve` and its limits (lexing budget, objects per job, retained bytes,
`jpdf-mem`).

## Security
- **What could be abused:** the report is information for later layers (ADR 0021
  Requirements 2 to 5); nothing reads it to decide anything yet, so a wrong bit misleads no
  code today. A reader that applied a tolerance without its bit would hide a deviation from a
  future writer or verifier; the fixture test asserts the whole report for every fixture.
- Arithmetic: `entry_is_record` uses `checked_sub`, `checked_add` and `saturating_add`;
  `startxref_intact` `checked_sub`; no other arithmetic on input values.
- **What broken implementation still passes?** A tolerance applied on an input no fixture has
  (reviewer vigilance, P11); a layout check that accepts a record shape no fixture covers
  (the fixtures cover a bare LF, a bare CR, a padded field and a blank line); a kind set by a resolve after `open` returns is in `XrefDocument::recovery()`
  but not in the document's report, which is fixed (by design, ADR 0021 point 5).
- Each kind is pinned both ways: `each_tolerance_sets_exactly_its_kind` compares the whole
  `Recovery`, so a check replaced by `true` sets its kind on its near miss and the intact file,
  and one replaced by `false` misses its fixture; `every_kind_has_a_fixture` fails for a kind
  no fixture sets.
- A run where nothing was checked: `intact` must report nothing and every listed fixture must
  open as 2 pages, so a fixture that fails earlier than its tolerance fails the test.
- `RepeatedKey` (#1120): `Dict::lookup` scans the entries once from the last, as `Dict::get`
  does, and stops at the key's second match; it allocates nothing and does no arithmetic.
  `fill_from` calls `Dict::lookup` once for each key it reads (#976). No limit changes
  and no read is added: each noting site reads the key it read before. Each site was checked
  by hand-reverting it to `Dict::get`: every one of the 22 reverts fails a test (the
  cross-reference stream's own `/Size` read only in
  `the_entries_read_notes_the_keys_it_reads_repeated`, since the trailer read of the same key
  notes a file's repeat first). What still passes: a reporting read added later that uses
  `Dict::get` (reviewer vigilance, P11, P22), and a repeat whose key no fixture repeats
  (`/ID` has its own test in jpdf-syntax, `the_id_is_the_encrypt_trailers_first_string`).
- The stream kinds (#980): each noting site was checked by hand-reverting it (the start's note,
  the glued note, the recovered note, a lone CR or spaces read as the marker, a glued check
  that takes any byte): each revert fails a test. What still passes: a stream reading added
  later outside `stream::read_body` (reviewer vigilance, P11).

## Accessibility
Not applicable (no UI).

## Platforms
The same on every platform: the report comes from `jpdf-engine`. Bindings expose it when they
expose an opened document (ADR 0021 Requirements on future callers 5).

## Performance
Two linear passes over the entries after the sort, and constant work per entry and per name
escape; no measurable change.

## Tests
- `crates/jpdf-engine/tests/recovery.rs`: `each_tolerance_sets_exactly_its_kind` (every fixture
  of the table, with its page count and its whole `Recovery`), `every_kind_has_a_fixture`,
  `the_report_reads_never_fail_the_open` (item 4).
- `crates/jpdf-syntax/src/xref.rs`: `a_failed_resolve_reports_no_tolerance`,
  `startxref_must_point_inside_the_file` (the layout answer).
- `crates/jpdf-syntax/src/recovery.rs`: `every_kind_has_its_own_bit`.
- `crates/jpdf-crypt/src/tests.rs`: `permissions_are_the_low_32_bits` (the `t` column).
- The stream kinds (#980): `crates/jpdf-syntax/src/stream_tests.rs`
  `each_stream_reading_notes_its_kind`, `a_failed_stream_resolve_notes_no_stream_kind`,
  `only_crlf_or_lf_right_after_stream_is_the_marker`, `only_a_regular_byte_glues_to_endstream`;
  `the_scans_length_check_makes_no_glued_check`; `crates/jpdf-syntax/src/need_data_tests.rs`
  `a_glued_check_into_a_missing_chunk_is_need_data`; `crates/jpdf-syntax/src/xref_stream_tests.rs`
  `the_chain_reads_stream_kinds_stay_with_the_view`, `an_ignored_xrefstm_takes_back_its_stream_kinds`;
  `crates/jpdf-syntax/tests/stream_start.rs` `the_data_starts_where_both_engines_start_it` (the start's kind on every row); the
  `stream-*` fixtures of `cases()`.
- `RepeatedKey` (#1120): `crates/jpdf-cos/tests/repeated_keys.rs`
  `jpdf_reports_each_repeat_it_reads`; `crates/jpdf-syntax/src/stream_tests.rs`
  `a_repeated_length_is_reported_by_a_resolve_that_succeeds`;
  `crates/jpdf-syntax/src/xref_stream_tests.rs`
  `the_entries_read_notes_the_keys_it_reads_repeated`; the `/ID` row of
  `crates/jpdf-syntax/src/encrypted_tests.rs` `the_id_is_the_encrypt_trailers_first_string`.
