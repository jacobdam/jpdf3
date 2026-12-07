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
2. **Finding headers.** The scan searches forward from the file's first byte for the bytes `obj`
   and `trailer`, both in one pass (`Lexer::find_first_of`). At an `obj`, it looks back for
   `N G`: white space, digits, white space, digits, each run at least one byte and at most 32
   (white space) or 10 (digits) bytes, preceded by the start of the file or a byte that is not
   regular (§7.2.3). It then lexes from that start: the tokens must be the integer `N` (a `u32`),
   the integer `G` (a `u16`) and the keyword `obj` ending where the found `obj` ends; anything
   else is not a header and the search goes on after the `obj`. A `trailer` is one when the byte
   before it is not regular and it lexes as the keyword `trailer`.
3. **Positions.** The scan keeps three positions. `lexed`: bytes before it are never lexed again
   for a value. `search`: where the next search starts. `floor`: a header starts at or after it.
   - A value or trailer dictionary that parses and ends at `e` moves `floor` to `e`, and
     `lexed` and `search` to the furthest point its parse's look-aheads reached (the white space
     and comments after it), so a header inside it (in a string, in stream data) or in a comment
     right after it is not found.
   - One that fails (`Malformed`) with the lexer at `r` moves `lexed` to `r`, `search` to
     `r − 3` (but never before the failed keyword's end), and `floor` to the failed keyword's end.
     So an `obj` that was the failing token (`9 0 obj [ 1 0 obj`) starts the next header, and a
     header nested in an unterminated string, array or dictionary is not lexed a second time:
     everything up to where the parse stopped is lost, objects after it are found.
   - A `trailer` before `lexed` is skipped.
4. **Definitions.** Every header found is a definition of its number, recorded with the offset of
   its first digit; the last in file order wins, with its generation. A header whose value fails
   to parse is still the definition (a resolve of it is then that object's `Malformed`), as
   qpdf 12.4.2, mutool 1.28.6 and pdfinfo 26.11.0 read it (they fail on `failed-later-definition`).
   A dictionary followed by `stream` has its body stepped over by #571's rule
   (specs/core/streams.md) with its `/Length` read as unusable: the data runs to the first
   `endstream` after it. A direct `/Length` is not probed, since probing it at a later offset can
   look over the same bytes once per stream (S1.3); an indirect one can't be read yet. A stream with no
   `endstream` after it is a failed value, and since no later stream can end either, every later
   stream fails at once, without searching again.
5. **Trailer and root** (ADR 0021 point 4). Each `trailer` dictionary that parses gives its
   `/Root` when that is a reference (`Dict::get`: a lone `null` is no entry); the scan keeps the
   `/Root` of the newest `max_xref_sections` trailers (a ring: the oldest is dropped first). After
   the scan, the root is the first that holds:
   1. the newest kept `/Root` whose number's definition in the rebuilt table has its generation
      and is a dictionary with `/Type /Catalog` or a `/Pages` entry;
   2. the last definition in file order, still the one the table keeps for its number, that is a
      dictionary with `/Type /Catalog`;
   3. the last such definition that is a dictionary with a `/Pages` entry and no `/Type`.

   With none, the chain read's error is returned, so a file that can't be repaired fails as
   before #577. The rebuilt trailer holds `/Root` alone. **Encryption** (ADR 0021 point 3, until
   #568's design): a `trailer` dictionary with `/Encrypt`, or a stream whose dictionary has
   `/Type /XRef` and `/Encrypt`, is `Unsupported("encrypted documents")` (a null value is no
   entry). Cross-reference streams and object streams are otherwise read as plain objects (#578).
6. **The view.** The rebuilt `XrefDocument` is a new value: the scan's table and trailer, no
   spans, no cache, no tolerances from the chain read or the scan (the report holds only what is
   read from the rebuilt view, specs/core/recovery.md), and `recovery().rebuild()` set to the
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
  charged it opens, one less is `LimitExceeded("bytes lexed per document")`).
- **Work bound.** The scan charges at most 4 bytes per byte of the file: a byte between objects
  is searched once (twice for the at most 3 bytes `search` steps back after a failure), and when
  it is part of a header it is looked back over once and lexed once more; a byte inside a value
  is lexed once (the reference and `stream` look-aheads after a value step over a white-space
  and comment run, and the search resumes after it, so only the short tokens they rewind over,
  bounded by the lexer's look-ahead caps, are lexed again); a stream with no `endstream` charges the rest of the file once, and
  only the first such stream searches. Test `the_scan_is_linear_on_hostile_shapes`: ten shapes
  (fake headers nested in unterminated strings, arrays and dictionaries, bare `obj` and
  `trailer`, streams with no `endstream`, values ending before a fake header, closed strings,
  headers padded to the look-back's longest runs, values followed by a comment to the end of
  the file's one line) at 500, 1000 and 1500 repeats add the same
  charge per 500, and stay under 4 × their length; so does a stream with no `endstream` followed
  by padded headers. With the chain read and the walk also drawing from the budget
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
  at 2).
- **Memory.** The table, the root-candidate marks (one per dictionary with `/Type /Catalog` or
  `/Pages`, at most one per definition) and the ring grow through `jpdf-mem` (`mem::push`); the
  sort's scratch buffer is admitted as the chain read's is (specs/core/syntax-memory.md item 4).
  One parsed object is alive at a time: each is dropped once its kind is read.

## Security
- **What it can be made to do.** An attacker who damages the chain switches the view to the
  scan's, which sees definitions no section lists (shadow attacks): that is why the cause is in
  `recovery()`, and why ADR 0021 Requirement 4 never reads a signed revision through it. The scan
  picks between definitions of one number only by file order; nothing else chooses.
- **Encryption.** A rebuilt document is never decrypted: any `/Encrypt` the scan finds refuses
  it. qpdf and mutool read the four `the_scan_refuses_encrypt` files as unencrypted; the refusal
  is on the safe side until #568's design says which `/Encrypt` a rebuilt document uses. A
  cross-reference stream's `/Encrypt` is read before its body, so a stream cut before its
  `endstream` is refused too. Not refused: a `trailer` dictionary that fails to parse (a file
  cut inside it) is stepped over even when it held `/Encrypt`, so such a file opens as plain,
  as qpdf and mutool read it (pdfinfo reads it as encrypted; R1.3).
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
  `/Encrypt null` and a non-`/XRef` stream with `/Encrypt` (opened); a file with no root anywhere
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
  a failed later definition; the encryption refusals and their near misses; the entry and
  trailer caps at the limit and one past. Each asserts the whole `Recovery`, and each fixture's
  qpdf, mutool and pdfinfo readings are in its comment (`JPDF_REBUILD_DUMP=<dir>` writes them).
- `crates/jpdf-syntax/src/scan_tests.rs`: the work bound, the budget boundary, the object count.
- Changed (each says why in its comment): `open.rs` `prev_loop_starts_the_rebuild`,
  `startxref_at_a_non_xref_object_starts_the_rebuild`, `null_trailer_values_are_no_entry`,
  `null_values_in_update_trailers`; `jpdf-cli` `a_file_cut_after_its_objects_is_rebuilt` (moved
  out of `bad_input_files_exit_2_or_3`); the chain read's own exit-path and budget tests in
  `xref.rs`, `boundary_tests.rs` and `encrypted_tests.rs` now call the chain read alone
  (`chain_only`), since a `Malformed` answer now starts the rebuild, and where it matters also
  assert what the full read now answers.
