# Rebuild: the cross-reference rebuilt by one scan

Area: syntax (`crates/jpdf-syntax`: `scan.rs`, the chain read in `xref.rs`)
ISO 32000-2 clauses: §7.3.10 (indirect objects), §7.3.8 (stream objects), §7.5.4 to §7.5.6
(cross-reference table, trailer, incremental updates), §7.5.8.2 (cross-reference stream
dictionary)
Journeys: none (no UI; ADR 0021 Requirements on future callers 5)
Status: implemented for the chain-read trigger (#577); the used-entry trigger, entries counted
as read and `/Prev 0` are #999

Decided in ADR 0021 (points 2 to 5); P11 is the principle reviewers check. The report it sets is
specs/core/recovery.md.

## Behavior
1. **Trigger.** `XrefDocument::parse` and `XrefDocument::open` read the `startxref` chain as
   before. A `Malformed` error from the chain read starts the rebuild, with the cause of the step
   that failed (`RebuildCause`, ADR 0021 point 2):

   | Step | Cause |
   |---|---|
   | no `startxref` in the last 64 KiB | `NoStartxref` |
   | the `startxref` offset is not a number, or is past the end | `NoSectionAtOffset` |
   | a `startxref` or `/Prev` offset whose first token is not `xref` (nor a cross-reference stream) | `NoSectionAtOffset` |
   | a section that fails to parse after its `xref`, a `/Prev` that is not a non-negative integer | `BadSection` |
   | a `/Prev` that comes back to a section read | `PrevLoop` |
   | two sections that overlap | `SectionsOverlap` |

   A `LimitExceeded` or `Unsupported` error (cross-reference streams, encrypted documents) is
   final and starts nothing (ADR 0021 point 3). The rebuild runs at most once per open: nothing
   reads the chain again after it. `RebuildCause::UsedEntry` is set by no reader yet (#999).
2. **Finding headers.** The scan searches forward from the file's first byte for the bytes `obj`,
   `trailer` and `%`, all in one pass (`Lexer::find_first_of`). A `%` there starts a comment
   (§7.2.4): the search goes on after its line's end (the next CR or LF), and `floor` moves
   there, so an `obj` or `trailer` in a comment is no keyword and no header starts inside it.
   At an `obj`, it looks back for `N G`: white space, digits, white space, digits, each run at
   least one byte, any length for white space and at most 10 bytes for digits, preceded by the
   start of the file or a byte that is neither regular (§7.2.3) nor `/` (after `/` the digits
   are a name). It then lexes from that start: the tokens must be the integer `N` (a `u32`),
   the integer `G` (a `u16`) and the keyword `obj` ending where the found `obj` ends; anything
   else is not a header and the search goes on after the `obj`. A `trailer` is one when the byte
   before it is neither regular nor `/` and it lexes as the keyword `trailer`.
3. **Positions.** The scan keeps three positions. `lexed`: bytes before it are never lexed again
   for a value. `search`: where the next search starts. `floor`: a header starts at or after it.
   - A value or trailer dictionary that parses and ends at `e` moves `floor` to `e`, and
     `lexed` and `search` to the furthest point its parse's look-aheads reached (the white space
     and comments after it), so a header inside it (in a string, in stream data) or in a comment
     right after it is not found.
   - One that fails (`Malformed`) with the lexer at `r` moves `lexed` and `search` to `r − 7`
     (but `search` never before the failed keyword's end; `lexed` to the end of a look-ahead's
     run when that is earlier), and `floor` to the failed keyword's end. So an `obj` or a
     `trailer` that was the failing token (`9 0 obj [ 1 0 obj`; `9 0 obj [ trailer << … >>`,
     S4.1, test `a_trailer_after_a_failed_object_is_read`) starts the next header or is read
     as a trailer, and a header nested in an unterminated string, array or dictionary is not lexed a second time:
     everything up to where the parse stopped is lost, objects after it are found.
   - A `trailer` before `lexed` is skipped.
4. **Definitions.** Every header found is a definition of its number, recorded with the offset of
   its first digit; the last in file order wins, with its generation. A header whose value fails
   to parse is still the definition (a resolve of it is then that object's `Malformed`), as
   qpdf 12.4.2, mutool 1.28.6 and pdfinfo 26.11.0 read it (they fail on `failed-later-definition`).
   A dictionary followed by `stream` has its body stepped over by #571's rule
   (specs/core/streams.md), with one bound: a direct `/Length` is trusted when the data it
   spans ends inside the file and is followed, after at most 4 bytes of white space, by
   `endstream` (`stream::read_body_within`); the check reads at most 13 bytes, all charged, so
   checking every stream stays linear even when many lengths point into one long run (S1.3).
   With more white space, or a length that is indirect (it can't be resolved before the table
   exists), not an integer, negative or not followed by `endstream`, the data runs to the
   first `endstream` after it. So stream data that holds `endstream` and a forged trailer is
   skipped when its direct length spans it (S2.1). A stream with no
   `endstream` after it is a failed value, and since no later stream can end either, every later
   stream fails at once, without searching again.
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

   With none, the chain read's error is returned, so a file that can't be repaired fails as
   before #577. The rebuilt trailer holds `/Root` alone. **Encryption** (ADR 0021 point 3, until
   #568's design; ADR 0022 point 5 over the scan's trailers): the trailers are the `trailer`
   dictionaries that parse and the dictionaries of streams with `/Type /XRef` (read before the
   stream's body), newest last in file order. When the newest trailer with an `/Encrypt` key
   holds it once with a `null` value and the newest trailer has exactly one `/Root` key, whose
   value is a reference (the chain read's test, `xref::one_root_ref`), the document is unencrypted and older `/Encrypt` values are not read
   (noted as `Tolerance::EncryptNullOverOlder` when one exists). Otherwise a null is no entry,
   and any non-null `/Encrypt` value, or the key twice, in any trailer makes the document
   `Unsupported("encrypted documents")`. Cross-reference streams and object streams are otherwise read as plain objects (#578).
6. **The view.** The rebuilt `XrefDocument` is a new value: the scan's table and trailer, no
   spans, no cache, no tolerances from the chain read or the scan's parses (the report holds only
   what is read from the rebuilt view, specs/core/recovery.md, and item 5's
   `EncryptNullOverOlder`), and `recovery().rebuild()` set to the
   cause. It carries the chain read's lexing budget. Its table and trailer never change.
   `XrefDocument::open` returns it as `Opened::Plain`. `jpdf-cli`'s stdout and exit codes don't
   change for intact files; a damaged file the rebuild opens exits 0 (ADR 0021 point 6).

## Persistence
Read only. Writers (M5) and verifiers (M9) read `recovery()` as ADR 0021's Requirements on future
callers 2 to 4 say.

## Undo
None.

## Errors
No new error. A rebuilt file opens (exit 0) or fails with the chain read's `Malformed` error
(exit 2, as before #577), a limit (exit 2), or `Unsupported("encrypted documents")` (exit 3). A
file whose page tree the rebuilt view can't walk fails with the walk's error.

## Limits
No new `Limits` field (ADR 0021 point 4).
- **Lexing budget.** Every byte the scan searches, looks back over or lexes is charged to the
  document's one budget, which the chain read has drawn from; the look-back's bytes are charged
  as read (`Lexer::charge_read`). The last search checks the budget, and the scan checks it once
  more before it answers (test `the_rebuild_answers_within_the_budget`: at exactly the bytes
  charged it opens, one less is `LimitExceeded("bytes lexed per document")`). The byte before a
  header's number and before `trailer` is charged when read (test
  `the_reads_before_a_keyword_are_charged`: one leading byte adds 3 and 2, with the same
  boundary). The look-back reads at most the bytes the budget has left plus one, so it stops
  at the budget, not after a long run (S2.2; test `scan::tests::the_look_back_stops_at_the_budget`:
  a 100 000-byte run at 0, 1 and 10 bytes left reads 1, 2 and 11 bytes; R3.1, test
  `scan::tests::the_scan_stops_the_look_back_at_the_budget`: through the scan, a budget the
  search spends at `obj` ends one byte past it, and with room the whole run is charged). The chain read's
  charges and objects are kept (test `the_rebuild_keeps_the_chain_reads_charges`: a `/Prev`
  loop that read its section charges exactly that section's 63 bytes from `xref` to `>>` more
  than the same bytes with an unreachable `startxref`, each file opens at its charge and fails
  one byte under, and it needs exactly 3 more objects; S2.5).
- **Work bound.** The scan charges at most 9 bytes per byte of the file: at most 8 from the
  sum of what each step below can charge a byte, and under 1 more from the stream length
  checks, which can land on bytes already at their other maximums (R3.3): one search at most once, the keyword search or a stream's search for
  its `endstream` (the search resumes after the stream; the at most 7 bytes `search` steps
  back after a failure were lexed in the failed value, never searched before); the one search
  of a stream with no `endstream` at most once more (only the first such stream searches); the
  look-back at most twice (it stops at the first byte that is not white space or a digit, at
  the latest at the previous keyword the search found, so the regions two headers look back
  over never overlap, and each run's stop byte is read again by the next run); lexing at most
  4 times: once by the value or header that holds it, at most twice more by the reference
  look-aheads of the at most two integers before it (`N G R` reads two tokens past an
  integer), and once more as a header's bytes after the value they were in failed (S2.3:
  `9 0 obj [` charges 4.4 bytes per byte after a stream with no `endstream`, past the 4 this
  spec stated before); and a stream's length check at most 13 bytes (up to 4 of white space and the
  9 compared with `endstream`, charged also when they differ) for an object of at least 27 bytes
  (`0 0 obj<</Length 0>>stream` and its end-of-line marker), under 1 per byte (test
  `a_missed_length_charges_its_check`: a length that lands on 2 spaces and `zz` charges 11
  more than the unusable `-1`, one that lands on `zz` 9 more, each at its exact budget). A
  comment's line is searched once; white space and comments a look-ahead steps over are not
  searched again. Test `the_scan_is_linear_on_hostile_shapes`: fifteen units (fake headers
  nested in unterminated strings, arrays and dictionaries, bare `obj` and `trailer`, a stream
  with no `endstream`, values ending before a fake header, a closed string, a header padded with
  64-byte white-space runs, two values followed by a comment to the end of the file's one line,
  a fake header in a comment, and names spelling `trailer`, `obj` and a header's number) at
  500, 1000 and 1500 repeats add the same charge per 500, and stay under 9 × their length; so
  do four mixes after a stream with no `endstream`: padded headers, failed arrays, references
  and integer runs. Test `stream_lengths_add_no_work`: streams whose direct `/Length` points
  into one white-space run stay under the bound, and add the same charge each time the stream
  count and the run grow together. The root choice after the scan lexes nothing, so it is
  outside the byte budget: it sorts the table (`O(n log n)` for `n` headers, at most
  `max_xref_entries`, the chain read's own sort), looks each kept trailer `/Root` (at most
  `max_xref_sections`) up by binary search, and for the fallbacks sorts the kept offsets once
  and merges them with the candidates in one pass (S2.4; test
  `scan::tests::the_fallbacks_take_one_merge`: 5000 replaced candidates take at most one step
  each). With the chain read and the walk also drawing from the budget
  (`lex_budget_factor` 4 by default), such a shape can end at `LimitExceeded`: a wrongly
  rejected file, never a hang.
- **Entries.** Every header recorded counts against `max_xref_entries`, including a later
  definition of a number already seen (test `the_scan_keeps_to_the_limits`: 4 headers at a limit
  of 4 open, at 3 `LimitExceeded("cross-reference entries")`). The chain read's table is dropped
  before the scan's is built (one table alive at a time).
- **Objects.** Every object the scan builds counts against `max_objects_per_document`, used or
  not (test `the_scan_counts_every_object_it_builds`: an unused `[1 2 3]` adds 4, at the least
  limit that opens and one under). Each parse has its usual per-parse limits (nesting depth,
  objects in one parse, string bytes); a limit met by any object is final, as everywhere.
- **Trailers.** At most `max_xref_sections` `/Root` references are kept (test
  `the_scan_keeps_to_the_limits`: the oldest trailer's root opens the file at 3, and is dropped
  at 2; test `a_trailer_without_root_takes_a_slot`: a newer trailer without `/Root` drops it at
  1).
- **Memory.** The table, the root-candidate marks (one per dictionary with `/Type /Catalog` or
  `/Pages`, at most one per definition), the ring and the fallbacks' kept offsets (one `u32`
  per kept entry, reserved once) grow through `jpdf-mem` (`mem::push`, `mem::with_capacity`);
  the table sort's scratch buffer is admitted as the chain read's is
  (specs/core/syntax-memory.md item 4), and the offsets' sort is in place.
  One parsed object is alive at a time: each is dropped once its kind is read.

## Security
- **What it can be made to do.** An attacker who damages the chain switches the view to the
  scan's, which sees definitions no section lists (shadow attacks): that is why the cause is in
  `recovery()`, and why ADR 0021 Requirement 4 never reads a signed revision through it. The scan
  picks between definitions of one number only by file order; nothing else chooses.
- **Encryption.** A rebuilt document is never decrypted: any non-null `/Encrypt` the scan finds
  refuses it, unless item 5's newest lone null decides first, as it does for the chain read.
  qpdf and mutool read the five `the_scan_refuses_encrypt` files as 1 page; the refusal
  is on the safe side until #568's design says which `/Encrypt` a rebuilt document uses. A
  cross-reference stream's `/Encrypt` is read before its body, so a stream cut before its
  `endstream` is refused too. Not refused: a `trailer` dictionary that fails to parse (a file
  cut inside it) is stepped over even when it held `/Encrypt`, so such a file opens as plain,
  as qpdf and mutool read it (pdfinfo reads it as encrypted; R1.3). Also not refused: a trailer
  with a lone `/Encrypt null` in stream data whose length can't be trusted (indirect, wrong, or
  more than 4 bytes of white space before `endstream`), which, read as the newest trailer,
  decides over an older value (`stream_data_holds_no_trailer`'s near misses; the three engines
  read those files as unencrypted too, and mutool never reads the forged trailer).
- **Arithmetic.** Positions use `saturating_*` and `checked_*`; an offset is converted to `u32`
  with `try_from` (files are at most `max_file_size`, 512 MiB by default). No product of input
  values is formed.
- **What broken implementation still passes?** A scan that drops objects in a damaged region no
  fixture has (the `wide` run, #583, shows it as a lower open rate); a shape that is quadratic and
  that no test builds (it ends at the lexing budget, `LimitExceeded`); a cause mapped wrongly for a
  `Malformed` error no test produces (each step of item 1's table has one fixture in
  `each_chain_cause_starts_the_rebuild` and the tests that changed in `open.rs`).
- **Should-reject and near-miss pairs.** Header inside a parsed string or stream data (not found)
  against a header after a failed array (found); a trailer `/Root` naming a page (passed over)
  against one naming a catalog (used); an untyped dictionary with `/Pages` (a root) against one
  with another `/Type` (not); `/Encrypt` in a trailer or an `/XRef` stream (refused) against
  `/Encrypt null` and a non-`/XRef` stream with `/Encrypt` (opened); a newer lone null with one
  `/Root` over an older value (opened) against no `/Root`, two `/Root`, the null twice and a newer
  value, a `/Root` that is not a reference, and a newer `/XRef` stream without `/Root` (refused);
  a newest `/XRef` stream's lone null (opened); a forged trailer in stream data whose direct
  length ends at `endstream` after 0 or 4 bytes of white space (skipped) against 5 bytes, a
  wrong length and an indirect one (read); a header or `trailer` in a comment or after `/`
  (not found) against the same right after the comment's line or a name (found); 33
  white-space bytes in either place of a header and a 10-digit number or generation (found)
  against 11 digits (not); a file with no root anywhere
  or a dangling `/Root` (the chain read's error) against the same file with a catalog.
- **Not seen by these tests:** allocation sizes beyond `jpdf-mem`'s accounting, and the time a
  500 MiB scan takes (ADR 0021 task 2 adds the rebuild cases to `cargo xtask limits`).

## Accessibility
None.

## Platforms
Same everywhere (engine).

## Performance
A damaged file lexes much of itself again: the chain read up to its failure, the scan (about
once over the file for real files), and the walk on the rebuilt view. Measured by ADR 0021
task 2 (`cargo xtask limits`) and the `wide` run (#583).

## Tests
- `crates/jpdf-engine/tests/rebuild.rs`: each cause of item 1's table; ADR 0021 rows 1, 2, 8 and
  9 (last definition wins, newest trailer, the catalog fallback); the three root rules and their
  near misses; files with no root; headers in strings, in stream data and after a failed object;
  a failed later definition; the encryption refusals, the newer lone null (`/XRef` streams
  included) and their near misses; a forged trailer in stream data and the length check's
  bounds; comments and names; the look-back's white-space and digit bounds; a readable table
  over a later unlisted definition, and the scan's view once only the chain is damaged; the
  entry and trailer caps at the limit and one past, and a trailer without `/Root` in the ring. Each asserts the whole `Recovery`, and each fixture's
  qpdf, mutool and pdfinfo readings are in its comment (`JPDF_REBUILD_DUMP=<dir>` writes them).
- `crates/jpdf-syntax/src/scan_tests.rs`: the work bound (with growing stream lengths), the
  budget boundary, the charged reads before keywords, the chain read's charges and objects
  kept, the object count. `scan.rs`'s own tests: the look-back at the budget, the fallbacks'
  merge.
- Changed (each says why in its comment): `open.rs` `prev_loop_starts_the_rebuild`,
  `startxref_at_a_non_xref_object_starts_the_rebuild`, `null_trailer_values_are_no_entry`,
  `null_values_in_update_trailers`; `jpdf-cli` `a_file_cut_after_its_objects_is_rebuilt` (moved
  out of `bad_input_files_exit_2_or_3`); the chain read's own exit-path and budget tests in
  `xref.rs`, `boundary_tests.rs` and `encrypted_tests.rs` now call the chain read alone
  (`chain_only`), since a `Malformed` answer now starts the rebuild, and where it matters also
  assert what the full read now answers (`newest_trailer_with_encrypt_decides`: the full read of
  a chain whose older trailer's `/Prev` is the string `(x)`, behind a newer lone null, now
  returns the chain read's `/Prev is not an integer`, since the scan applies the null too and
  the file has no object 1; S2.9).
