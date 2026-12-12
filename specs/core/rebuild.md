# Rebuild: the cross-reference rebuilt by one scan

Area: syntax (`crates/jpdf-syntax`: `scan.rs`, the chain read in `xref.rs`)
ISO 32000-2 clauses: §7.2.4 (comments), §7.3.10 (indirect objects), §7.3.8 (stream objects),
§7.5.4 to §7.5.6 (cross-reference table, trailer, incremental updates), §7.5.8.2
(cross-reference stream dictionary)
Journeys: none (no UI; ADR 0021 Requirements on future callers 5)
Status: implemented: the scan (items 2 to 5; #1031, ADR 0040 task 2), the chain read's trigger
(item 1) and the view (item 6; #1032, ADR 0040 task 3), the used-entry trigger (item 1, #999),
entries counted as read and `/Prev 0` (item 1, #1141), and the scan's resumable form inside
`jpdf-syntax` (item 7, #1161, part 1 of ADR 0045 task 11; the open's rerun from it is #1470).

Decided in ADR 0021 (points 2 to 5) and ADR 0040 (where the scan resumes after a failed value);
its resumable form in ADR 0045 (points 6 to 9) and ADR 0052 (Requirements on future callers point
1). P11 and P30 are the principles reviewers check. The report it sets is specs/core/recovery.md.

## Behavior
1. **Trigger.** A `Malformed` error from the `startxref` chain read of `XrefDocument::parse`
   and `XrefDocument::open` starts the rebuild, at most once per open (nothing reads the chain
   again after it), with the cause of the step that failed (`RebuildCause`, ADR 0021 point 2).
   Every `Malformed` the chain read returns comes from one of these steps
   (`XrefDocument::read_chain` sets the cause before each, and `parse_section` moves it from
   `NoSectionAtOffset` to `BadSection` once the offset holds a section):

   | Step | Cause |
   |---|---|
   | no `startxref` in the last 64 KiB | `NoStartxref` |
   | the `startxref` offset is not a number (or fails to lex), or is past the end | `NoSectionAtOffset` |
   | a `startxref` or `/Prev` offset that holds neither the `xref` keyword nor `N G obj` with a dictionary that parses and has `/Type /XRef` (a token that fails to lex, another keyword, an object whose dictionary fails to parse or has another type: `expected 'xref'`) | `NoSectionAtOffset` |
   | a section that fails to parse once it is one (after `xref`, or after a cross-reference stream's dictionary parsed): a table's subsections, entries or trailer (a subsection count larger than the entries that follow it fails at the first missing one, row 11); a stream dictionary's values (`/W`, `/Index`, `/Size`), its data or records; a `/Prev` that is not a non-negative integer | `BadSection` |
   | a `/Prev` that comes back to a section read | `PrevLoop` |
   | two sections that overlap | `SectionsOverlap` |

   **A subsection count is a claim** (ADR 0021 point 3, row 11; #1141). A table counts each
   entry against `max_xref_entries` once it has read and checked the entry, before keeping it,
   so a count alone never hits the limit: a count larger than the entries that follow fails at
   the first missing one (`invalid xref entry`, `BadSection`), whatever the count (one more,
   one past the default limit, 99 999 999), and the rebuild opens the file. A table that really
   holds more entries than the limit is `LimitExceeded` at the first entry past it, as before
   (final, point 3). Nothing is reserved from the count. A cross-reference stream's `/Index`
   count is charged once its records are found in its data, before they are read
   (specs/core/xref.md item 6): both readings charge only entries the file holds, and a count
   with too few behind it is `BadSection` in both (`invalid xref entry`, `cross-reference stream
   data too short`); they differ only in that a stream's subsection past the limit is refused
   before its records are read.

   **`/Prev 0`** (ADR 0021 point 2, row 6; #558 item 2; #1141). A `/Prev 0` where offset 0
   holds no section is read as no `/Prev`: the chain ends at the section that has it, with
   `Tolerance::PrevZero` (specs/core/recovery.md). Offset 0 gets the test of the
   `NoSectionAtOffset` row above, white space and comments before the token included
   (`OffsetBeforeToken`): it holds no section when there is neither `xref` nor a
   cross-reference stream's dictionary there (the file header, then an object: the usual case),
   and none new when the token past the white space and comments at offset 0 (charged, one skip)
   starts a section this chain already read (a file whose only table follows its header; compared
   by where each section's first token starts (its `xref` keyword, or a stream section's object number), not by the offset that reached it, so a
   `startxref` or `/Prev` at the white space before it counts, R2.1 of PR #1219): that
   section is the one with this `/Prev 0` or a newer one. What the look-ahead's lexer noted (a
   name escape, a repeated `/Type`) is taken back,
   and the bytes lexed and the objects parsed stay charged. Such a `/Prev 0` counts as no
   section against `max_xref_sections`. Where offset 0 reaches a section not read yet (a file
   without a header; a header, a binary comment line or a line break, then the original table, R1.1
   of PR #1219), `/Prev 0` is followed like any `/Prev`, as before #1141: it counts as a section, a
   section there that fails to parse is `BadSection`, and the section at offset 0 naming itself
   (or `startxref 0` at a header, whose section is read at offset 0 by `OffsetBeforeToken`, then
   `/Prev 0`) is a `PrevLoop`. Another `/Prev` or `startxref` offset that holds no section is
   still `NoSectionAtOffset`. A `/Prev 0` older than a selected `/Encrypt` value
   (`XrefDocument::open`) is read the same way, so that document now opens as encrypted where
   its `Malformed` older section was refused (`Unsupported("encrypted documents")`); `parse`
   refuses it at its `/Encrypt`, as before.

   A hybrid file's `/XRefStm` that can't be read is no error (`XRefStmIgnored`), so it starts
   nothing. A `LimitExceeded` or `Unsupported` error (encrypted documents, a filtered
   cross-reference stream, a stream section's offset before its object) is final and starts
   nothing (point 3). So is a `Malformed` older section after `open` has selected an
   `/Encrypt` value (`parse` refuses at that value): it is `Unsupported("encrypted
   documents")`, never rebuilt, so the selected value is never dropped (test
   `encrypted_tests::a_selected_encrypt_is_never_rebuilt_away`).

   **The used entry** (ADR 0021 point 2's second trigger; #999). A read of an object's header
   on the file's own cross-reference (a resolve, and the reads it makes on the way, such as an
   indirect `/Length`) that finds the in-use entry not holding its object marks the view as
   having missed an entry (`XrefDocument::missed_entry`); the read answers its `Malformed`
   error as before. An entry doesn't hold its object when its offset is inside
   an object or section the job read before (`indirect objects overlap`: by §7.3.10 objects
   don't overlap, so the bytes there aren't read; found only by an outer read's overlap check,
   specs/core/resolve-cache.md item 5, so since #1240 an indirect `/Length` read there is no
   miss), when the header there fails to lex, or when it isn't `N G obj`
   with the entry's number and generation (`object header does not match xref`), an offset at
   or past the end of the file included. Such an entry stays in use (past `u32`, kept as
   `u32::MAX`), where #78 read it as free (`OffsetPastEnd`, removed; ADR 0021 point 7). A
   limit met while reading the header is no miss. The report reads of specs/core/recovery.md
   item 4 go through `XrefDocument::resolve_for_report`, which keeps no miss, so a report read
   never switches the view, as that item says (test
   `recovery::the_report_reads_never_fail_the_open`).

   `jpdf_engine::Document::open` walks the view; when the walk ends `Ok` or `Malformed` with a miss
   kept, it drops the view, calls `XrefDocument::rebuild_used_entry` (the scan, items 2 to 5, with
   `RebuildCause::UsedEntry`) and walks the rebuilt view. When the scan finds no root,
   `rebuild_used_entry` answers `None` and the open answers what the first walk did, its pages and
   report or its error, as without the rebuild (ADR 0021 point 4: a file that can't be repaired
   reads as it did; test `a_rebuild_with_no_root_answers_the_first_walk`, a compressed page tree
   whose object stream's `/Length` misses). So does a first walk that ended `Ok` when the walk of
   the rebuilt view ends `Malformed` (test
   `a_rebuilt_walk_that_fails_after_an_ok_walk_answers_the_first`: the scan's fallback root names a
   compressed page tree): the open takes one whole view's answer, never objects of both. A walk,
   first or second, that ends at a limit or an unsupported feature is final (point 3; test
   `the_walk_ends_before_the_rebuild`, `walk-ok-then-unsupported`, and a `max_objects_per_job`
   one under what the rebuilt walk needs). A rebuilt view never keeps a miss, so the rebuild runs at
   most once, and nothing reads the view after `open` returns (point 5). An entry nothing reads is
   never checked, so a bad one changes nothing (ADR 0021 rows 4 and 10). `rebuild_used_entry`
   returns a view with no miss, or a rebuilt one, as it is, and refuses an encrypted one,
   `Unsupported("encrypted documents")`: the scan's view would drop its `/Encrypt`. Until #578 the
   scan reads no object stream and takes no `/Root` from a cross-reference stream dictionary, so
   when it does find a root, a compressed object is null in its view.
2. **Finding headers.** The scan searches forward from the file's first byte for the bytes `obj`,
   `trailer` and `%`, all in one pass (`Lexer::find_first_of_before`, which stops at each batch
   end of item 7 without changing what is found or charged). A `%` there starts a comment
   (§7.2.4): the search goes on after its line's end (the next CR or LF), and `floor` moves
   there, so an `obj` or `trailer` in a comment is no keyword and no header starts inside it.
   At an `obj`, it looks back for `N G`: white space, digits, white space, digits, each run at
   least one byte, at most `BATCH_BYTES` (1 MiB, item 7) for white space and at most 10 bytes
   for digits (a longer run heads nothing; `scan::tests::
   the_look_back_steps_over_one_batch_of_white_space`), preceded by the
   start of the file or a byte that is neither regular (§7.2.3) nor `/` (after `/` the digits
   are a name). It then lexes from that start: the tokens must be the integer `N` (a `u32`),
   the integer `G` (a `u16`) and the keyword `obj` ending where the found `obj` ends; anything
   else is not a header and the search goes on after the `obj`. A `trailer` is one when the byte
   before it is neither regular nor `/` and it lexes as the keyword `trailer`.
3. **Positions.** The scan keeps two positions. `search`: where the next search starts.
   `floor`: a header starts at or after it.
   - A value or trailer dictionary that parses and ends at `e` moves `floor` to `e`, and
     `search` to the furthest point its parse's look-aheads reached (the white space
     and comments after it), so a header inside it (in a string, in stream data) or in a comment
     right after it is not found.
   - One that fails (`Malformed`) moves `search` to the resume point the parser
     reports (`Resume`, ADR 0040) and to no other (`search` never before the failed keyword's
     end), and `floor` to the failed keyword's end. Nothing in the scan steps back from a
     lexer position by a count (`Cursor::failed`). The point, by how the value failed:
     1. the grammar rejected a keyword token (`obj`, `trailer`, any regular run that isn't
        `true`, `false`, `null` or a number): its first byte, so a rejected `obj` or `trailer`
        is read as the next header or trailer (`9 0 obj [ 1 0 obj`; `9 0 obj [ trailer << … >>`,
        S4.1);
     2. it rejected another token that lexed (a string or number where a key belongs, `[` or
        `<<` as a key, an unexpected `]` or `>>`), or a number lexed in full is out of range:
        the byte after that token, so a closed string is not searched again
        (`9 0 obj [ (1 0 obj) >>`, R5.1);
     3. a token failed to lex (an invalid hex string, a lone `>`, a `)`, `{` or `}`): the first
        byte it could not accept (`<trailer`, `>trailer`: the `t`);
     4. a reference whose parts read but don't fit (`-1 0 R`): the byte after the `R`;
     5. the file ends inside a value (an unterminated array, dictionary or string): the end of
        the file; bytes an unterminated string swallowed are lost;
     6. a stream body failed (§7.3.8; built by the stream body rule,
        `stream::read_body_within`): the first byte after `stream` the rule did not accept.
        That is the byte where the end-of-line marker is missing, after the spaces it stepped
        over (`stream  trailer`: the `t`); the data's first byte when no `endstream` follows
        it; and the byte after `stream` when the stream is refused without a search because an
        earlier one had no `endstream` (item 4; `stream::refused`).

     A point is at most the end of the file. So no byte inside a string, name or number that
     lexed in full, or inside a reference's parts, is searched again, and no byte from the
     point on is skipped. Objects after a failed value are found.
4. **Definitions.** Every header found is a definition of its number, recorded with the offset of
   its first digit; the last in file order wins, with its generation. A header whose value fails
   to parse is still the definition (a resolve of it is then that object's `Malformed`), as
   qpdf 12.4.2, mutool 1.28.6 and pdfinfo 26.11.0 read it (#1032's fixture
   `failed-later-definition`). A dictionary followed by `stream` has its body stepped over by
   #571's rule (specs/core/streams.md), with one bound: a direct `/Length` is trusted when the
   data it spans ends inside the file and is followed, after at most 4 bytes of white space, by
   `endstream` (`stream::read_body_within`); the check reads at most 13 bytes, all charged, so
   checking every stream stays linear even when many lengths point into one long run (S1.3).
   With more white space, or a length that is indirect (it can't be resolved before the table
   exists), not an integer, negative or not followed by `endstream`, the data runs to the
   first `endstream` after it. So stream data that holds `endstream` and a forged trailer is
   skipped when its direct length spans it (S2.1). A stream with no `endstream` after it is a
   failed value (item 3, rule 6), and since no later stream can end either, every later stream
   fails at once, without searching again.
5. **Trailer and root** (ADR 0021 point 4). Each `trailer` dictionary that parses gives its
   `/Root` when that is a reference (`Dict::get`: a lone `null` is no entry); the scan keeps the
   `/Root` of the newest `max_xref_sections` trailers (a ring: the oldest is dropped first). Every
   such dictionary takes a slot, one without a `/Root` reference too, so it drops the oldest. After
   the scan, the root is the first that holds:
   1. the newest kept `/Root` whose number's definition in the rebuilt table has its generation
      and is a dictionary with `/Type /Catalog` or a `/Pages` entry;
   2. the last definition in file order, still the one the table keeps for its number, that is a
      dictionary with `/Type /Catalog`;
   3. the last such definition that is a dictionary with a `/Pages` entry and no `/Type`.

   With none, the scan answers `None`, and the chain read's error is returned, so a file that
   can't be repaired fails as before the rebuild. The rebuilt trailer holds `/Root` alone.
   **Encryption** (ADR 0021 point 3, until #568's design; ADR 0022 point 5 over the scan's
   trailers): the trailers are the `trailer` dictionaries that parse and the dictionaries of
   streams with `/Type /XRef` (read before the stream's body), newest last in file order. Each
   entry is the one `Dict::get` reads (P22, #976: a repeated key's last entry, none when that
   is null), as in the chain read. When the newest trailer with an `/Encrypt` key has no value
   there (a null, alone or last) and the newest trailer's `/Root` is a reference (the chain
   read's test, `xref::root_is_ref`; a reference to object 0 is none, #871), the document is
   unencrypted and older `/Encrypt` values are not read (noted as
   `Tolerance::EncryptNullOverOlder` when one exists). Otherwise a null
   is no entry, and any `/Encrypt` value in any trailer makes the document
   `Unsupported("encrypted documents")`. The scan notes no `RepeatedKey` (item 6). Cross-reference streams and object streams are
   otherwise read as plain objects (#578).
6. **The view.** The rebuilt `XrefDocument` is a new value holding the scan's table and
   trailer, with `recovery().rebuild()` set to the cause; its table and trailer never change.
   The chain read's table, spans, trailer and tolerances are dropped when it fails, before the
   scan runs (one table alive at a time). The view starts with no spans, no cache and no object
   streams; it is never encrypted (`open` answers `Opened::Plain`). It keeps the lexing budget
   and the object count the chain read and the scan spent (Limits). Its report
   (specs/core/recovery.md) is the cause and the tolerances read from the view: the kinds the
   chain read and the scan's lexer noted are dropped with the chain's view, and only the scan's
   own `EncryptNullOverOlder` (item 5) and what later resolves note are kept (test
   `the_report_holds_what_the_view_reads`: a name escape in a trailer is dropped, one in the
   catalog the walk resolves is noted). After a used entry the view the first walk read is
   dropped the same way, with its table, trailer, spans, cache, object streams and the
   tolerances its reads noted, before the scan runs (test
   `a_used_entry_that_holds_no_object_starts_the_rebuild`: page 3's `NameEscape`, which only
   the first walk reads, is not in the report). The engine and the
   CLI read it as any document: `jpdf-cli info` prints its page count (exit 0).

7. **Resumable form** (ADR 0045 points 6 to 9; #1161). The scan runs over the `DocState` built
   at the decision to rebuild (`XrefDocument::rebuilt_by_scan`, both triggers of item 1), and
   keeps there, in `ScanState`, every value it holds from one step to the next: the definitions,
   the root candidates, the ring of trailer roots, the cursor (`search`, `floor`, the offset
   past which no stream can end, the trailers' `/Encrypt` record) and whether the search is
   inside a comment's line.
   - **Commit points.** After each step, the scan writes its continuation and makes a commit
     point (`DocState::commit`): after a value or a trailer (parsed or failed), an `obj` that
     heads nothing, a comment's `%` and its line's end, and each batch end the search reaches.
     Between two commit points it writes nothing of the continuation, so a run that ends in
     `NeedData`, restored to its last commit point (ADR 0045 point 4), finds the continuation
     as that commit point left it, and a rerun goes on from there.
   - **Batch ends** (ADR 0052 Requirements on future callers point 1). While the search passes
     bytes between values (a comment's line, white space, junk), it stops at every multiple of
     `BATCH_BYTES` = `REBUILD_BATCH` × `CHUNK` (1 MiB) and commits there, so the forward
     search makes no top-level comment or run of junk one segment, and the header look-back
     reads at most one batch of each of its two white-space runs (item 2), so an `obj` after a
     long run of white space adds at most about 2 MiB to its step (#1472). The offsets are
     fixed, so a starved run makes the same commit points as the run with every chunk held
     (point 7). A stop splits the search
     only: a keyword that starts before it and ends after it is found, and the bytes charged in
     all are those one search charges. A commit point inside a comment's line keeps the flag;
     the rerun searches for the line's end and moves `floor` there when it finds it (item 2).
     One value (an object or a trailer, with what it holds) is read between two commit points.
   - **The batch** (point 8). A `NeedData` of the scan names every chunk its read named, and the
     chunks not held among the `REBUILD_BATCH` = 16 from the first of them on, below the chunk
     count (`FileBytes::forward`): never a held chunk (point 9). ADR 0052 task 2 adds the term
     for the resident cap.
   - **The end.** Once the scan answers anything but `NeedData` its continuation is gone; on a
     view, after the kinds its lexer noted are dropped (item 6), the state is one more commit
     point.
   The engine begins no operation for `open` yet, so no commit point is kept across runs and a
   rerun of `open` starts over, as before; #1470 keeps the reader across runs and resumes the
   scan from its continuation (ADR 0045 point 6). The reader lint (specs/tooling/reader-lint.md
   item 6) allows the batch's `NeedData` arm in `scan`.

## Persistence
Read only. Writers (M5) and verifiers (M9) read `recovery()` as ADR 0021's Requirements on future
callers 2 to 4 say.

## Undo
None.

## Errors
No new error. The scan answers a view, `None` (no root), a limit, or `Unsupported("encrypted
documents")`; a `Malformed` value or trailer is stepped over, never answered. So a file whose chain
read is `Malformed` opens rebuilt (exit 0), or fails with the chain read's `Malformed` error when no
root is found (exit 2, as before the rebuild; after a used entry, the open answers what its first
walk did, item 1), with a limit (exit 2), with the refusal (exit 3), or with what the page walk
meets on the rebuilt view (a `Malformed` object, exit 2; an unsupported structure, exit 3).

## Limits
No new `Limits` field (ADR 0021 point 4). The tests named here are in
`crates/jpdf-syntax/src/scan_tests.rs` unless they say `scan::tests`.
- **Lexing budget.** Every byte the scan searches, looks back over or lexes is charged to the
  document's one budget, which the chain read has drawn from; the look-back's
  bytes are charged as read (`Lexer::charge_read`). The last search checks the budget, and the
  scan checks it once more before it answers (test `the_scan_answers_within_the_budget`: at
  exactly the bytes charged it answers, one less is `LimitExceeded("bytes lexed per
  document")`). The byte before a header's number and before `trailer` is charged when read
  (test `the_reads_before_a_keyword_are_charged`: one leading byte adds 3 and 2, with the same
  boundary). The look-back reads at most the bytes the budget has left plus one, so it stops
  at the budget, not after a long run (S2.2; test `scan::tests::the_look_back_stops_at_the_budget`:
  a 100 000-byte run at 0, 1 and 10 bytes left reads 1, 2 and 11 bytes; R3.1, test
  `scan::tests::the_scan_stops_the_look_back_at_the_budget`: through the scan, a budget the
  search spends at `obj` ends one byte past it, and with room the whole run is charged). The
  chain read's charges and objects are kept (test `the_rebuild_keeps_the_chain_reads_charges`:
  `parse` answers the rebuilt view at exactly the chain read's bytes plus the scan's, and at
  the least object limit the scan needs plus the chain read's objects; one under either is the
  limit). The used-entry rebuild keeps what the chain read and the reads before it spent too
  (test `the_used_entry_rebuild_keeps_what_was_spent`, the same boundaries). The tests
  `objects_nested_in_strings_are_rejected_as_overlapping` and
  `overlapping_objects_sharing_one_body_are_rejected` (`crates/jpdf-engine/tests/open.rs`)
  measure a whole open that rebuilds for an overlapping entry, at one size each: it answers at
  3 bytes lexed per byte of the file and reaches the limit at 2. One size can't tell linear
  work from superlinear work; the rebuild adds one scan, whose bound is the Work bound below.
- **Work bound.** The scan charges at most 9 bytes per byte of the file: at most 8 from the
  sum of what each step below can charge a byte, and under 1 more from the stream length
  checks, which can land on bytes already at their other maximums (R3.3):
  - one search at most once, the keyword search or a stream's search for its `endstream` (the
    search resumes after the stream). After a failure the search resumes at the `Resume` point,
    never before the end of the keyword it last found, and every byte from there on was lexed
    in the failed value, never searched before; no rule moves the search back over a byte it
    searched;
  - the one search of a stream with no `endstream` at most once more (only the first such
    stream searches; rule 6 resumes at its data's first byte);
  - the look-back at most twice (it stops at the first byte that is not white space or a
    digit, at the latest at the previous keyword the search found, so the regions two headers
    look back over never overlap, and each run's stop byte is read again by the next run);
  - lexing at most 4 times: once by the value or header that holds it, at most twice more by
    the reference look-aheads of the at most two integers before it (`N G R` reads two tokens
    past an integer), and once more after the value it was in failed, as a header's bytes or
    the keyword run of a header or trailer check (S2.3: `9 0 obj [` charges 4.4 bytes per byte
    after a stream with no `endstream`). That last term includes rule 1's: a rejected keyword
    that begins with `obj` or `trailer` (`9 0 obj [ 1 0 objXXXX…`, `9 0 obj [ trailerXXXX…`)
    is found at its first byte, and the header or trailer check lexes the whole run once more.
    A byte is in at most one such run: the next search starts after the matched `obj` or
    `trailer`, and every later match inside the run has a regular byte before it, so the
    look-back or the trailer's byte-before check refuses it without lexing. Rules 2 to 6
    resume at or after the end of every token the failed value lexed in full, so the only
    byte they lex again is the one that failed to lex (rules 3 and 6), once, by the token that
    starts there: the same term. So rule 1 adds no term to the old count, and the
    constant stays 9 (ADR 0040 asked whether it changes; the test below measures both runs);
  - a stream's length check at most 13 bytes (up to 4 of white space and the 9 compared with
    `endstream`, charged also when they differ) for an object of at least 27 bytes
    (`0 0 obj<</Length 0>>stream` and its end-of-line marker), under 1 per byte (test
    `a_missed_length_charges_its_check`: a length that lands on 2 spaces and `zz` charges 11
    more than the unusable `-1`, one that lands on `zz` 9 more, each at its exact budget).

  A comment's line is searched once; white space and comments a look-ahead steps over are not
  searched again. Test `the_scan_is_linear_on_hostile_shapes`: seventeen units (fake headers
  nested in unterminated strings, arrays and dictionaries, bare keywords, a stream with no
  `endstream`, closed strings, padded headers, comments, names spelling the keywords, and rule
  1's long keywords) at 500, 1000 and 1500 repeats add the same charge per 500 and stay under
  9 × their length; six mixes after a stream with no `endstream`, at one count each, stay
  under 9 × their length too. Test
  `stream_lengths_add_no_work`: streams whose direct `/Length` points into one white-space run
  stay under the bound, and add the same charge each time the stream count and the run grow
  together. The root choice lexes nothing, so it is outside the byte budget: it sorts the
  table (`O(n log n)`, `xref::newest_per_number`, the chain read's own sort), looks each kept
  trailer `/Root` (at most `max_xref_sections`) up by binary search, and merges the sorted kept
  offsets with the candidates in one pass (S2.4; test `scan::tests::the_fallbacks_take_one_merge`).
  With the chain read and the walk also drawing from the budget, such a shape can end at
  `LimitExceeded`: a wrongly rejected file, never a hang.
- **Entries.** Every header recorded counts against `max_xref_entries`, including a later
  definition of a number already seen (test `the_scan_keeps_to_the_limits`: 4 headers at a limit
  of 4 answer, at 3 `LimitExceeded("cross-reference entries")`). The chain read's table is
  dropped before the scan's is built (one table alive at a time, item 6).
- **Objects.** Every object the scan builds counts against `max_objects_per_job`, used or
  not (test `the_scan_counts_every_object_it_builds`: an unused `[1 2 3]` adds 4, at the least
  limit that answers and one under). Each parse has its usual per-parse limits (nesting depth,
  objects in one parse, string bytes); a limit met by any object is final, as everywhere.
- **Trailers.** At most `max_xref_sections` `/Root` references are kept (test
  `the_scan_keeps_to_the_limits`: the oldest trailer's root is chosen at 3, and is dropped at
  2; a newer trailer without `/Root` drops it at 1, and keeps it at 2).
- **Memory.** The table, the root-candidate marks (one per dictionary with `/Type /Catalog` or
  `/Pages`, at most one per definition), the ring and the fallbacks' kept offsets (one `u32`
  per kept entry, reserved once) grow through `jpdf-mem` (`mem::push`, `mem::with_capacity`);
  the table sort's scratch buffer is admitted as the chain read's is (one function,
  `xref::newest_per_number`; specs/core/syntax-memory.md item 4), and the offsets' sort is in
  place. One parsed object is alive at a time: each is dropped once its kind is read.
  Item 7's continuation is these same values, moved into `DocState`, not copied: each step
  clones only the cursor (two positions, an optional offset and three flags), and a commit
  point adds no copy of the table. A batch ask reserves at most the chunks its read named
  plus 16 indices; a refused reservation is final, like any other error, and drops the
  continuation.
- **Item 7's bounds.** A batch end costs one more budget checkpoint per 1 MiB the search passes
  and no byte charged twice (`input_tests::a_search_split_at_stops_charges_as_one`, at every
  stop step, with no needle and a budget of 9, and with `obj` nine bytes on: found at a budget
  of 9, `LimitExceeded` at 8, inside it). A batch names the read's own chunks and the chunks
  not held among the 16 from its first on, never one past the chunk count (the file's last
  three, 37 to 39, in `the_batch_names_the_chunks_forward`) and never a held one. Each
  rerun holds at least one more chunk, so a starved scan ends within as many asks as the file
  has chunks (`scan_starved`'s bound, fed one chunk at a time).

## Security
- **What it can be made to do.** An attacker who damages the chain, or an entry the open uses,
  switches the view to the scan's, which sees definitions no section lists (shadow attacks), as
  in qpdf and mutool (ADR 0021 Consequences): that is why the cause is in
  `recovery()`, and why ADR 0021 Requirement 4 never reads a signed revision through it. The scan
  picks between definitions of one number only by file order; nothing else chooses.
- **Where the search resumes** (ADR 0040). A failed value can't hide a trailer or a header from the
  scan, nor make it read one from inside a token that lexed: the point comes from the parser, by
  rule (item 3). Tests `a_trailer_at_the_resume_point_is_read` and
  `a_trailer_after_a_refused_stream_is_read`: for rules 1, 2, 3 and rule 6's data and end-of-line
  cases, a trailer with `/Encrypt` starts exactly at the point and refuses the file, and its near
  miss without `/Encrypt` takes that trailer's root; after a refused stream it starts one byte after
  the point (the end-of-line marker; `streamtrailer` would be one token), so the refusal's point is
  pinned by the header test's `%` case. Test `a_header_at_or_before_the_resume_point`: for rules 2,
  4, 5 and rule 6's data and refusal cases, a `1 0 obj` in a closed string, in a comment at the
  point or in the swallowed bytes is not a header, and for rule 1 the rejected `obj` is; each near
  miss differs by the rule's condition and gets the other answer. Each rule's point moved one byte
  later fails one of these tests (rule 5's point is the end of the file, where one byte later is the
  same point), the lexer's position in place of the point fails rules 1 and 3, and a 7-byte
  step-back fails R5.1.
- **Encryption.** A rebuilt document is never decrypted: any non-null `/Encrypt` the scan finds
  refuses it, unless item 5's newest null decides first, as it does for the chain read
  (on the safe side until #568's design says which `/Encrypt` a rebuilt document uses). A
  cross-reference stream's `/Encrypt` is read before its body, so a stream cut before its
  `endstream` is refused too. Not refused: a `trailer` dictionary that fails to parse, and a
  lone `/Encrypt null` in stream data whose length can't be trusted, which then decides as the
  newest trailer; `crates/jpdf-engine/tests/rebuild.rs` carries the engines' readings of each
  (`encrypt-in-failed-trailer`, the `forged-trailer-*` near misses; R1.3).
- **Resuming** (item 7). A rerun reads nothing the run with every chunk held doesn't, in the
  same order from the same commit point, so a host that supplies bytes in pieces gets the same
  view, charges and errors (ADR 0045 point 7; `a_starved_scan_answers_as_the_whole_scan`, and
  `a_starved_scan_fails_as_the_whole_scan` for the lexing budget spent past a batch end and in a
  value, the entry cap and an `/Encrypt` refusal). One exception: `LimitExceeded("memory")`
  from the allocator, since a starved run also allocates its asks (the list of a `NeedData`,
  and the batch's 16 more indices), which the run with every chunk held never does; such a
  refusal is final and drops the continuation (`a_refused_batch_is_final`). A header or
  trailer inside a comment line stopped at a batch end is still not read, since the flag is
  part of the commit point (the `long-comment` fixture). Hand-run mutants fail these tests: a
  commit point before a value is read (the rerun skips the header), a scan that starts over on
  each run (it asks for a chunk below its floor again), a refused batch returned without
  dropping the continuation, and a rebuild that starts no continuation.
- **Arithmetic.** Positions use `saturating_*` and `checked_*`; the next batch end is
  `(search / BATCH_BYTES + 1) × BATCH_BYTES`, saturating; an offset is converted to `u32`
  with `try_from` (files are at most `max_file_size`, 512 MiB by default). No product of input
  values is formed.
- **What broken implementation still passes?** A miss on a header read that no fixture makes
  during the walk (an object stream's own entry, read for a compressed kid); a scan that drops
  objects in a damaged region no fixture has (the `wide` run, #583, shows it as a lower open
  rate); a shape that is quadratic and that no test builds (it ends at the lexing budget,
  `LimitExceeded`); a resume point one byte
  early (the byte before each point can't start `obj`, `trailer` or `%`: ADR 0040's equivalent
  mutants); a rule 1 point at `Malformed`'s offset instead of the keyword's first byte (it is
  before the white space and comments that precede the keyword, which the scan skips by its
  own rule); a point wrong on a lexer path that only task 1's unit tests reach
  (`resume_tests.rs`).
- **Should-reject and near-miss pairs.** Each rule's trailer or header at its resume point
  (read, or not a header) against its near miss (above), and each limit at its bound and one
  under; the look-back's 10 digits against 11 (`scan::tests::the_look_back_reads_ten_digits`)
  and a forged trailer behind a length with 4 bytes of white space against 5
  (`scan::tests::the_length_check_steps_over_four_bytes`). Item 2, 4 and 5's other pairs
  (headers in strings, comments and stream data; the root rules; the encryption refusals;
  names) are `crates/jpdf-engine/tests/rebuild.rs`'s fixtures, through `Document::open` with
  the engines' readings.
- **Not seen by these tests:** allocation sizes beyond `jpdf-mem`'s accounting, and the time a
  500 MiB scan takes, which the `rebuild-` cases of `cargo xtask limits` measure under the
  judge's limits (specs/tooling/limits.md item 4, ADR 0021 task 2, #588).

## Accessibility
None.

## Platforms
Same everywhere (engine).

## Performance
A damaged file lexes much of itself again: the chain read up to its failure, the scan (about
once over the file for real files), and the walk on the rebuilt view. Measured by ADR 0021
task 2 (`cargo xtask limits`, #588) and the `wide` run (#583).

## Tests
- `crates/jpdf-syntax/src/scan_tests.rs`, calling the scan directly: ADR 0040's Verification
  inputs, one per rule and per case of rule 6, each with its near miss; the entry and trailer
  caps at the limit and one under; the work bound (with rule 1's long keywords and growing
  stream lengths), the budget boundary, the charged reads before keywords, the object count.
  `scan.rs`'s own tests: the look-back at the budget, the fallbacks' merge.
- `crates/jpdf-engine/tests/rebuild.rs`, through `Document::open`, each asserting the page
  count and the whole `Recovery` (or the error), with the qpdf 12.4.2, mutool 1.28.6 and
  pdfinfo 26.11.0 readings in its comment: ADR 0040's Verification inputs (tests
  `a_trailer_at_the_resume_point_is_read`, rules 1, 2, 3 and 6 with and without `/Encrypt`;
  `a_header_at_or_before_the_resume_point`, rules 2, 4, 5 and 6 with rule 1, 4 and 6's near
  misses); each cause of item 1 (`each_chain_cause_starts_the_rebuild`,
  `a_broken_cross_reference_stream_starts_the_rebuild`, and `crates/jpdf-engine/tests/open.rs`);
  item 2, 4 and 5's fixtures (definitions, roots, encryption, limits, comments and names,
  stream data). The used entry (#999): `a_used_entry_that_holds_no_object_starts_the_rebuild`
  (rows 3 and 5: an entry at another object's header, at the end of the file, past `u32`,
  inside an object read before, at a token that fails to lex, and the catalog's; the scan's
  later page tree replaces the table's, and the first walk's tolerance is dropped);
  `an_unused_bad_entry_changes_nothing` (rows 4 and 10); `the_walk_ends_before_the_rebuild`
  (a miss on an indirect `/Length` whose stream recovers, then a walk that ends `Ok`, at a kid
  that is not a dictionary, at a value that fails to parse, each rebuilt, and at a nested page
  tree, `Unsupported` and final; each near miss with the entry right);
  `a_rebuild_with_no_root_answers_the_first_walk` (the first walk's pages, and its error);
  `a_rebuilt_walk_that_fails_after_an_ok_walk_answers_the_first` (and, after a `Malformed`
  first walk, the rebuilt view's error). The
  engines differ on
  the used-entry fixtures, each test's comment says where: qpdf keeps the objects it read
  before it rebuilds, a merge point 2 rules out. #1141: `a_subsection_count_past_its_entries_is_damage`
  (row 11: a count one more than its entries, one past the default limit, 99 999 999, and one
  less, each rebuilt also under a limit of 5 entries; the intact file at a limit of 5 and 4);
  `prev_zero_reads_as_no_prev` (row 6: a table, a stream, an update's older section, a file
  without a header whose first object is at offset 0) and `prev_zero_at_a_section_is_followed`
  (its near misses: a section at offset 0, read, and broken, `BadSection`).
- `crates/jpdf-syntax/src/xref.rs` (#1141): `huge_subsection_count_is_damage_not_a_limit` and
  `default_entry_limit_is_exact` (the count at the default limit, seeded: the entry that reaches
  it kept, the next refused after it is read, in one subsection or the next; a count alone at a
  full counter is `Malformed`); `prev_zero_at_no_section_is_no_prev` (the header, an update, an
  object at offset 0 with a name escape and a repeated `/Type` taken back, `max_xref_sections`,
  `/Prev 1`, an encrypted trailer) and `prev_zero_at_a_section_is_followed` (the section read
  and counted against `max_xref_sections`, broken, and naming itself).
- `crates/jpdf-syntax/src/scan_tests.rs` `the_used_entry_rebuild_keeps_what_was_spent` and
  `the_used_entry_rebuild_runs_once_and_only_after_a_miss` (no miss, a report read's miss
  before and after a used one); `xref::tests::a_rebuilt_view_is_never_rebuilt` (a rebuilt view
  whose miss is set); `xref::tests::offset_at_end_of_file_stays_in_use` (no root: `None`);
  `encrypted_tests::an_encrypted_view_is_never_rebuilt_for_a_used_entry`;
  `crates/jpdf-engine/tests/open.rs` `xref_offset_past_end_of_file_starts_the_rebuild` and
  `out_of_range_xref_offset_starts_the_rebuild`.
- `crates/jpdf-syntax/src/scan_tests.rs` `the_rebuild_keeps_the_chain_reads_charges` (Limits).
  The chain read's own exit paths and budget checks are tested on the chain read alone
  (`xref::chain_only`), since a `Malformed` answer now starts the rebuild.
- `tools/jpdf-cli/tests/cli.rs`: a file cut after its `startxref` keyword exits 0 with its 3
  pages; a file whose rebuild refuses `/Encrypt` exits 3.
- Item 7 (#1161): `scan_tests::a_starved_scan_answers_as_the_whole_scan` (values over chunk
  boundaries, one that fails, a comment line over a batch end holding a header and a trailer
  just after it, junk over a batch end with a header whose `obj` straddles the next, and a
  comment whose line ends exactly at a batch end; each starved with every named chunk supplied
  and with only the first, against the scan with every chunk held: the same view, bytes charged
  and objects built; after each restore the continuation's position and the bytes charged
  never go back, and with the chunks before the floor dropped from the store no later ask names
  one), and a file whose newest trailer's `/Encrypt` is null after an older value
  (`EncryptNullOverOlder`); `scan_tests::a_starved_scan_fails_as_the_whole_scan` (the lexing
  budget spent in junk past a batch end and inside a value, the entry cap, an `/Encrypt` value
  past a batch end and one in chunk 0 before a missing chunk: the same error, bytes charged and
  objects built, and no continuation left); `scan_tests::skipped_bytes_commit_at_each_batch_end`
  (the continuation at the first and the second batch end, inside a comment and in junk, the
  bytes charged and the ask from there; a run that stops at its first read leaves the
  continuation the decision started; none after the end; a state with no continuation reads
  nothing, so every rebuild test runs through `rebuilt_by_scan`'s start);
  `scan_tests::a_refused_batch_is_final` (each charge of a run that stops at its first chunk,
  the batch's reservation included, refused in turn: `LimitExceeded("memory")`, no
  continuation);
  `input_tests::a_search_split_at_stops_charges_as_one` (every stop step, with a needle, a
  needle across a stop, none, and a budget that runs out); `input_tests::
  the_batch_names_the_chunks_forward` (16, a held one left out, the file's end, a read over 20
  chunks, chunks apart, a slice); `crates/jpdf-engine/tests/supply.rs`
  `a_starved_open_answers_as_the_whole_open` (`no-startxref` asks for chunks 0 and 1 at once).
