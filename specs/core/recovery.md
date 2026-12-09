# Recovery report

Area: syntax (`crates/jpdf-syntax`, with kinds from `crates/jpdf-cos` and `crates/jpdf-crypt`)
ISO 32000-2 clauses: §7.3.5 (names), §7.3.8.1 (stream objects), §7.5.4 (cross-reference
table), §7.5.5 (trailer), §7.5.6 (incremental updates), §7.5.8.4 (hybrid files), §7.6.4.2
(Table 21), §7.7.2 (catalog), §7.7.3 (page tree)
Journeys: none (no UI yet; ADR 0021 Requirements on future callers 5 leaves how the apps show a
repaired document to the first save flow)
Status: implemented (#587, ADR 0021 task 1); the rebuild started by the chain read
(#1032) and the one started by a used entry (#999) are implemented (specs/core/rebuild.md).
#999 removed `OffsetPastEnd` (ADR 0021 point 7); `RepeatedKey` is #1120 (part 4 of #739)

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
   the exhaustive enum `Tolerance` (16 kinds, `Tolerance::ALL`; bit 3, `OffsetPastEnd`'s until
   #999, is `RepeatedKey`'s), so the report is bounded and
   logs no object. `Recovery::is_intact()` is true when there is neither.
   - `XrefDocument::recovery()`: the kinds the cross-reference read applied, joined with those
     the lexer and the resolves so far applied (`NameEscape`, `OffsetBeforeToken`,
     `RepeatedKey`). A resolve
     that fails takes back what it noted, so only reads that succeeded report (test
     `a_failed_resolve_reports_no_tolerance`). The kinds noted by resolves are kept with the
     lexing budget (`LexBudget`), which every parse of the document shares; the view (entries,
     trailer) doesn't change.
   - `jpdf_cos::flat_page_tree(doc, limits)` returns the page count and the kinds its walk
     applied; `flat_page_count` returns the count alone, as before.
   - `jpdf_engine::Document::recovery()`: the syntax report taken after the page walk, with the
     walk's kinds added, fixed when `open` returns.
   - `jpdf_crypt`'s `Scheme::tolerances` holds its kind; no open calls the handler yet (#581
     wires it in and adds the kind to the document's report).
   - `jpdf-cli`'s output doesn't change (ops/judge/CONTRACT.md §1), nor its exit code, except
     for a file whose open item 4's resolves take over a limit (exit 2, as for any limit).
3. **A kind is set exactly when its tolerance changed what was read**: for the reading of the
   view, an entry overridden by a newer section's entry for the same number is not read
   (`past-end-replaced`), and a deviation that changes nothing (a `/Size` above the highest
   number, `/XRefStm null`) sets nothing. The exception is `RepeatedKey`: it is set for a
   repeated key a reporting read reads, whatever the entries' values, two equal ones included,
   since telling whether a repeat changed the reading would compare its values, which ADR 0033
   rules out (P22). The three stream rows (#796) have no kind yet, so
   they set nothing until #980 adds theirs.
4. **The walk reads three more entries** to report them: the catalog's `/Type`, and the page
   tree root's `/Type` and `/Count`, each resolved one hop when it is a reference, as the walk
   reads a kid's `/Type`. They are read after the kids have been walked, so a malformed tree
   fails with the error it gave before. A reference among them whose object is malformed (a
   header that doesn't match its entry, overlapping objects, a body that fails to parse) is read
   as a value that is not the expected one, so it sets the entry's kind and the open goes on,
   and a reference to a free or missing object is null, which sets it too. A limit met by one
   of these resolves (the lexing budget, objects per document, the memory limit) fails the
   open, as a limit met by the walk does (ADR 0017: a refused charge is never ignored); that is
   the only way these reads change an open's result.

### The tolerances
Engines: qpdf 12.4.2 (`qpdf --show-pages`, counting `page` lines, and `qpdf --check` for
warnings), mutool 1.28.6 (`mutool pages`, counting `<page` lines), pdfinfo 26.11.0
(`pdfinfo -l 100 -box`, counting `MediaBox` lines), run on 2026-12-06 on the fixtures of
`crates/jpdf-engine/tests/recovery.rs` (written out by the test's `cases()`; the script is not
committed). Each fixture is a 2-page file (catalog 1, root 2, pages 3 and 4); "2" means the
engine walks 2 pages, "warns" that it prints a warning or repairs. jpdf opens every fixture as
2 pages. Every row but eight was on main before ADR 0025 merged (2026-12-05), so it is listed
without an enumeration (ADR 0025 Requirements on future callers 1); a change to its pattern
adds its table. The two stream rows exempt by name in that requirement (PR #756's items 5 and
7, landed by #796) are listed the same way, with the fixtures of specs/core/streams.md's
consensus table. Four of the later rows carry their own evidence: the stream data start (#796)
its committed engine table `crates/jpdf-syntax/tests/engines/stream_start.tsv` and the test
that reads it (specs/core/streams.md item 4); `EncryptNullOverOlder` (#870) and
`EncryptAbsentOverOlder` (#1042) their committed engine table
`crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv` and the test that reads it, and
`PermissionsOutOfRange` (#882) the probe table of specs/core/security-handler.md item 7, whose
script and output are not committed yet (#881). `RepeatedKey` (#1120) changes no reading, so its
fixtures were not run through the engines; how they read a repeat is specs/core/repeated-keys.md's
table, for the keys its row names.
The FlateDecode Adler-32 row (#574) has no evidence yet: the Inflate backend ignores the
checksum, so jpdf-filters accepts it unmeasured, and #1006 measures it (specs/core/filters.md,
Consensus behavior); nothing on the open path decodes streams yet.

| Kind (crate) | Deviation and jpdf's reading | Fixture → engines | Near miss (sets nothing) |
|---|---|---|---|
| `StartxrefLayout` (syntax) | §7.5.5: the last lines are `startxref`, the offset and `%%EOF`. Set unless the keyword starts a line (or the file), and one end-of-line marker (CR, LF or CRLF) separates it from the decimal offset and the offset from `%%EOF`, after which at most one end-of-line marker ends the file. `startxref` is searched in the last 64 KiB and its offset read as a token. | `startxref-junk-after`, `-blank-lines`, `-no-eof`, `-one-line`, `-mid-line` → 2, 2, 2 | `startxref-crlf`, `startxref-no-final-eol` |
| `XrefEntryLayout` (syntax) | §7.5.4: each entry is a 20-byte record (10-digit offset, space, 5-digit generation, space, `n` or `f`, a 2-byte end-of-line `SP CR`, `SP LF` or `CR LF`), the first right after the subsection line's end-of-line marker and each next one right after the previous record. Set for any entry that isn't; entries are read as three tokens. | `entry-bare-lf`, `entry-bare-cr`, `entry-last-bare-lf` (only the last entry) → 2, 2 (mutool repairs), 2; `entry-padded-field` → 2 (qpdf warns), 2, 2; `entry-blank-line` → 2 (qpdf warns), 2 (mutool repairs), 2 | `entry-sp-lf`, `entry-sp-cr` |
| `OffsetBeforeToken` (syntax) | A `startxref`, `/Prev` or in-use entry offset at white space or a `%` before the `xref` keyword or the `N G obj` header it leads to (a stream section's header excepted: refused until #1027 measures it, specs/core/xref.md), which the reader skips as it skips white space between tokens. | `startxref-offset-at-eol` → 2 (qpdf warns "extraneous whitespace seen before xref"), 2, 2; `object-offset-at-eol` → 2, 2, 2 | `intact` |
| `TrailerEntryFallback` (syntax) | The `/Root` (a reference) or `/Size` (an integer) kept is not the newest trailer's first entry for that key: the newest has none, or its first one is not usable, and a later entry of that trailer or an older trailer gives it (§7.5.6; #78). | `update-no-root`, `update-root-integer` → 0 (qpdf: "unable to find /Root dictionary"), 1 (mutool errors), 2; `update-no-size` → 2 (qpdf reconstructs), 2 (mutool repairs), 2; `duplicate-root-unusable-first` → 2, 2, 2 | `update-with-root`, `duplicate-root-usable-first` |
| `SizeMissing` (syntax) | No trailer of the chain has an integer `/Size` (Table 15: required); nothing reads `/Size`. | `no-size`, `size-not-integer` → 2 (qpdf reconstructs), 2 (mutool repairs), 2 | `intact` |
| `SizeTooSmall` (syntax) | An in-use or compressed (type 2, #575) entry of the view whose number is the kept `/Size` or more (Table 15: one more than the highest number); the entry is read as listed (#558 item 3). | `size-top-entry` (`/Size 4`) → 2 (qpdf warns), 2 (mutool warns), 2; `size-below` (`/Size 3`) → 2 (qpdf warns), 2 (mutool repairs), 2 | `size-above` (`/Size 9`), `intact` (`/Size 5`) |
| `EncryptNullOverOlder` (syntax) | The newest trailer holds a lone `/Encrypt null` and has one `/Root` reference, which makes the document unencrypted (#861, ADR 0022 point 5); set when an older trailer of the chain has an `/Encrypt` value, which §7.3.7's reading would have refused. | `encrypt-null-over-older` → 2, 2, 2 (and `crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv`) | `encrypt-null-alone` |
| `EncryptAbsentOverOlder` (syntax) | §7.5.6: an update trailer repeats the previous trailer's entries. The newest trailer has no `/Encrypt` key and has one `/Root` reference, which makes the document unencrypted (the owner's ruling on #869, option 1; ADR 0022 point 5); set when an older trailer of the chain has an `/Encrypt` value: refused before #869, or plain with `EncryptNullOverOlder` when a middle trailer's lone null decided (it was the newest older trailer with an `/Encrypt` key). | `encrypt-absent-over-older` → 2, 2, 2 (and `crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv`) | `encrypt-absent-over-older-null` (the older trailer's lone null) |
| `XRefStmIgnored` (syntax) | A table's trailer has a non-null `/XRefStm` that isn't the offset of a readable unfiltered cross-reference stream (§7.5.8.4): an offset that holds none, is negative, past the end, inside a section read or at white space before a stream (#1027), a value that isn't an integer, a malformed stream, an indirect `/Length` (#1027), or a filtered one until #1024; the table is read alone, as before #575 (specs/core/xref.md, Hybrid files). A stream's own `/XRefStm` is not read and sets nothing. | `xrefstm` (an offset that holds no stream) → 2 (qpdf reconstructs), 2 (mutool repairs), 2; the cases of `a_hybrid_files_stream_comes_after_its_table` | `xrefstm-null`; a readable stream (H1 of specs/core/xref.md) |
| none yet, #980 (syntax) | The stream data start (specs/core/streams.md item 4, ADR 0025 point 5): §7.3.8.1 puts CRLF or LF after `stream`; the data also starts after `SP*` then CR LF, LF, CR, a single HT or FF whose next byte is not in W (HT, LF, VT, FF, CR, SP), or, after at least one SP, a single VT whose next byte is not in W. | `crates/jpdf-syntax/tests/engines/stream_start.tsv` (31,398 inputs): every accepted input starts where qpdf and mutool both start it | its split rows (a tab then a space, a NUL alone), refused as `Malformed` |
| none yet, #980 (syntax) | A usable `/Length` whose data is followed, after white space, by the bytes `endstream` with bytes glued after them (`endstreamendobj`); the data is the length's (specs/core/streams.md item 5; ADR 0025 point 3's exception). | its row in specs/core/streams.md's table → qpdf reads past the keyword (33 bytes), mutool the 23 | `endstream` followed by white space |
| none yet, #980 (syntax) | A `/Length` missing, not an integer, unusable, negative, past the end of the file, or not followed by `endstream`: the data runs to the first `endstream`, minus one end-of-line marker before it (specs/core/streams.md item 7; ADR 0021 point 7). | its rows in specs/core/streams.md's table → both engines recover | a usable `/Length` followed by `endstream` |
| `NameEscape` (syntax) | §7.3.5: `#` introduces two hexadecimal digits, and a name holds no 0 byte. A `#` not followed by two hexadecimal digits is kept as `#`; `#00` is read as a 0 byte. Set by the lexer, in any object or trailer read. | `name-stray-hash` (`/X#`), `name-one-hex-digit` (`/X#4`), `name-hash-non-hex` (`/X#zz`), `name-hash-00`, `name-in-trailer` → 2 (qpdf warns), 2, 2 (pdfinfo prints syntax errors for `/X#4`) | `name-escape` (`/X#23`), `name-hash-01` |
| `RepeatedKey` (syntax) | §7.3.7: a dictionary's keys are unique. A key with two or more entries, whatever their values, in a dictionary a reporting read reads it from; it is read by P22's rule (`Dict::lookup` answers what `Dict::get` answers, today the first entry, which #976 changes, and whether the key repeats, comparing stored keys with the looked-up name only). Noted by: the chain read's trailer reads (`/Root` and `/Size` in each trailer read while that entry is still missing, `/Prev`, `/XRefStm` in a table's trailer, an older trailer's `/Encrypt` once the newest has decided, the `/ID` beside the selected `/Encrypt` in `XrefDocument::open`); a cross-reference stream's `/Type`, `/Length`, `/Filter`, `/W`, `/Index` and, without `/Index`, `/Size`; in a resolve (taken back when it fails), a stream's `/Length` and an object stream's `/Type`, `/Filter`, `/N`, `/First` and `/Length`; the walk's catalog `/Pages` and `/Type`, root `/Type`, `/Kids` and `/Count`, each kid's `/Type`, and the `/Kids` of a kid whose `/Type` is not a name. Not noted: the rebuild scan's reads (its view replaces the chain's, specs/core/rebuild.md item 6), the newest trailer's `/Encrypt` repeat (refused), and jpdf-crypt's `Scheme::tolerances` and jpdf-filters' chain, which note it once they report on the open path (#581). | `repeat-trailer-size`, `duplicate-root-usable-first`, `repeat-update-root`, `repeat-update-prev`, `repeat-older-root-read` (with `TrailerEntryFallback`), `repeat-older-encrypt` (with `EncryptAbsentOverOlder`), `repeat-xrefstm`, `repeat-xref-type`, `-size`, `-w`, `-index`, `-filter`, `-length`, `repeat-objstm-type`, `-n`, `-first`, `-filter`, `-length`, `repeat-catalog-pages`, `-type`, `repeat-root-type`, `-kids`, `-count`, `repeat-kid-type`, `-kids` (with `UntypedPage`) → not run through the engines (the kind changes no reading). specs/core/repeated-keys.md's table (`crates/jpdf-cos/tests/engines/repeated_keys.tsv`) measures how they read a repeat for the trailer's `/Root`, `/Size` and `/Encrypt`, an update's `/Root` and `/Prev`, the catalog's `/Pages` and `/Type`, the root's `/Kids`, `/Count` and `/Type` and a kid's `/Type` and `/Kids`: each engine reads each repeat as its last entry alone, so `duplicate-root-usable-first` opens in jpdf and in none of them (below). `/XRefStm`, `/ID`, an older trailer's `/Root` and `/Encrypt` and the cross-reference and object stream keys are unmeasured | `repeat-older-root-size-unread` (an older trailer's repeats, not read), `repeat-unread-keys` (`/Lang`, `/X`, `/Parent`, `/Info`), `repeat-xref-unread`, `repeat-xref-index-once`, `repeat-objstm-unread`, `repeat-kid-kids-typed` (a typed kid's `/Kids`, not read), `stream-intact`, `hybrid-intact` |
| `CatalogType` (cos) | The catalog's `/Type` is not the name `Catalog` (§7.7.2); it decides nothing. | `catalog-untyped`, `catalog-typed-foo` → 2 (qpdf warns), 2, 2 | `catalog-type-indirect` (`/Type 5 0 R`, object 5 `/Catalog`) |
| `PageTreeRootType` (cos) | The root's `/Type` is not the name `Pages` (§7.7.3.2); it is read as a node because it has `/Kids` (PR #734). | `root-untyped`, `root-typed-page` → 2, 2 (mutool warns), 2 | `root-type-indirect` |
| `UntypedPage` (cos) | A kid without a name as `/Type` (absent, null or another type) and without a non-null `/Kids` is read as a page (§7.7.3.3; #78). | `kid-untyped`, `kid-type-null` → 2, 2 (mutool warns), 2 | `intact` |
| `PageCountMismatch` (cos) | The root's `/Count` (resolved one hop) is not an integer equal to the number of kids; the kids found win (§7.7.3.2). | `count-wrong` (`/Count 5`) → 2, an error ("Invalid number of pages"), 2; `count-missing` and `count-indirect-free` (a reference to a free object) → 2, 1 (error), 0; `count-real` (`2.0`) → 2, 2, 2 | `count-indirect` (`/Count 5 0 R`, object 5 `2`) |
| none yet, #1006 (filters) | §7.4.4.1 and RFC 1950: a zlib stream ends with the Adler-32 of its data. A FlateDecode stream whose Adler-32 is wrong decodes to its bytes (`jpdf_traits::Inflate` lets a backend ignore the checksum; the miniz adapter does). Not on the open path yet. | none yet (#1006) | the same stream with its Adler-32 (`damaged_streams` in `crates/jpdf-filters/tests/flate.rs` has both) |
| `PermissionsOutOfRange` (crypt) | `/P` outside the signed 32-bit range is read by its low 32 bits (§7.6.4.2; the table and probe in specs/core/security-handler.md item 7). Not on the open's path until #581. | `permissions_are_the_low_32_bits` rows marked `t` | its rows without `t` (`-4`, `2147483647`) |

Two fixtures set two kinds or none on purpose: `two-kinds` sets `StartxrefLayout` and
`CatalogType` together, and `intact` (the generator's own shape, `jpdf_testgen`'s layout) sets
none.

The rows where fewer than two engines read the fixture as jpdf does (`update-no-root`,
`update-root-integer`, `count-missing`, `count-indirect-free`, and `count-wrong` for mutool) are
older decisions (#78, PR #734) kept as they are; #932 asks whether to keep them.

A repeated key is read by P22's rule (`Dict::get`'s first entry, and `fill_from`'s first usable
entry for `/Root` and `/Size`); `RepeatedKey` reports that a key read repeats, not which entry
was read. The engines keep the last entry, so `duplicate-root-usable-first` (`/Root 1 0 R
/Root 7`) opens in jpdf and in none of them. #739 decides that reading (#976).
`crates/jpdf-cos/tests/repeated_keys.rs` checks the kind on each of the table's 192 files
(`jpdf_reports_each_repeat_it_reads`: set on each of the 103 repeat files jpdf opens from the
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
No new `Limits` field. The report is a 16-bit set plus one enum value: constant size, no
allocation. The layout checks read bytes the reader already read: `startxref_intact` the
bytes from the keyword to the end, inside the 64 KiB window `find_startxref` searches (that
search is not charged to the lexing budget, as before); `entry_is_record` at most 21 bytes
around each entry (the 18 before its keyword's end, the 2 after, and for a subsection's first
entry the byte before those 18), not charged either: constant work per entry, so at most
21 × `max_xref_entries` bytes per document. The `/Size` check is one pass over the deduplicated
entries (at most `max_xref_entries`), after the sort. Item 4's resolves go through
`XrefDocument::resolve` and its limits (lexing budget, objects per document, retained bytes,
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
- `RepeatedKey` (#1120): `Dict::lookup` scans the entries once, as `Dict::get` did, and stops
  at the key's second entry; it allocates nothing and does no arithmetic. `fill_from` counts
  each trailer's `/Root` and `/Size` entries in `u8`s with `saturating_add`. No limit changes
  and no read is added: each noting site reads the key it read before. Each site was checked
  by hand-reverting it to `Dict::get`: every one of the 22 reverts fails a test (the
  cross-reference stream's own `/Size` read only in
  `the_entries_read_notes_the_keys_it_reads_repeated`, since the trailer read of the same key
  notes a file's repeat first). What still passes: a reporting read added later that uses
  `Dict::get` (reviewer vigilance, P11, P22), and a repeat whose key no fixture repeats
  (`/ID` has its own test in jpdf-syntax, `the_id_is_the_encrypt_trailers_first_string`).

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
- `RepeatedKey` (#1120): `crates/jpdf-cos/tests/repeated_keys.rs`
  `jpdf_reports_each_repeat_it_reads`; `crates/jpdf-syntax/src/stream_tests.rs`
  `a_repeated_length_is_reported_by_a_resolve_that_succeeds`;
  `crates/jpdf-syntax/src/xref_stream_tests.rs`
  `the_entries_read_notes_the_keys_it_reads_repeated`; the `/ID` row of
  `crates/jpdf-syntax/src/encrypted_tests.rs` `the_id_is_the_encrypt_trailers_first_string`.
