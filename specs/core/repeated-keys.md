# Repeated dictionary keys: the engine table

Area: syntax (`crates/jpdf-cos/tests/`, measuring `crates/jpdf-syntax` and `crates/jpdf-cos`)
ISO 32000-2 clauses: §7.3.7 (dictionaries), §7.5.5 (trailer), §7.5.6 (incremental updates),
§7.7.2 (catalog), §7.7.3 (page tree)
Journeys: none (no UI; the reading of a malformed file)
Status: implemented (#974, part 1 of #739: the table; the rule is #976)

Decided in ADR 0033 (Decision points 1 and 2) and P22: how a key that appears more than once in
a dictionary is read is one rule in jpdf-syntax, measured by its own P14 table. #739 owns the
rule; it is split in three parts: this table for the dictionaries jpdf-syntax and jpdf-cos
read (#974), the encryption dictionary's rows (#975), and the rule (#976).

## Behavior
This part changes no reading. It adds a measurement and pins what jpdf reads today.

1. **The script.** `crates/jpdf-cos/tests/engines/repeated_keys.py` builds one file per row and
   records how qpdf 12.4.2, mutool 1.28.6 and pdfinfo 26.11.0 read it, in
   `repeated_keys.tsv` (the versions are its first line). A row is a key in its dictionary
   (`trailer.Root`, `pages.Kids`, …) and a repeat shape: `-` no entry, else one letter per
   entry in file order, `a` and `b` the key's two values and `n` null. The shapes are `-`, `a`,
   `b`, `n`, `aa`, `ab`, `ba`, `na`, `an`, `nn`, `anb` and `abn`.
2. **The keys** are every key a `Dict::get` caller outside tests, `TrailerParts::fill_from` or
   the trailer `/Encrypt` check reads, except those item 6 leaves out:

   | Row key | Dictionary | `a` | `b` |
   |---|---|---|---|
   | `trailer.Root` | the trailer of a one-revision file | `1 0 R` | `5 0 R` (a second catalog) |
   | `trailer.Root~str` | same | `1 0 R` | `(x)` (not a reference, which `fill_from` skips) |
   | `trailer.Size` | same | `10` | `/N` |
   | `trailer.Size~int` | same | `10` | `9` (object 9 is in use: too small) |
   | `trailer.Encrypt` | same | `9 0 R` (no password opens it) | `99 0 R` (a missing object) |
   | `update.Root` | an update's trailer (the base trailer's `/Root` is `5 0 R`) | `1 0 R` | `5 0 R` |
   | `update.Root~str` | same | `1 0 R` | `(x)` |
   | `update.Prev` | same | the base section's offset | `/N` |
   | `catalog.Pages` | the catalog | `2 0 R` | `6 0 R` (a second root) |
   | `catalog.Type` | same | `/Catalog` | `/Foo` |
   | `pages.Kids` | the page tree root | `[3 0 R]` | `[4 0 R]` (a second page) |
   | `pages.Count` | same | `1` | `2` |
   | `pages.Type` | same | `/Pages` | `/Foo` |
   | `page.Type` | the root's kid | `/Page` | `/Foo` |
   | `page.Type~pages` | same | `/Page` | `/Pages` |
   | `page.Kids` | an untyped kid | `[4 0 R]` | `[]` |

   Page 3 is 103 wide, page 4 104, and an update rewrites page 3 at 113; the base trailer of an
   update names the second catalog (page 4), so a reader that falls back to it is told from one that
   takes the update's `1 0 R`. A reading is the outcome an engine shows; it tells apart two values
   whose one-entry rows read differently (item 3), and never two entries holding the same value or
   two values that read alike (in `trailer.Root~str:anb`, `x` is what both the null and `(x)` give).
   It is the page widths in page order, `e` (the engine asks for a password), `x` (an error, or no
   page), or a width of `0`: pdfinfo's size line (0 x 0 pts) for a page it could not read, a
   placeholder, not a page it selected. pdfinfo takes the page count from `/Count`, so it prints one
   for each page it counts and doesn't find. With the root's `/Kids` null or missing (`pages.Kids`
   `-` and `n`) or an untyped kid's `/Kids` null (`page.Kids` `n`) it also prints "Kids object (page
   1) is wrong type (null)"; an untyped kid with no `/Kids` (`page.Kids` `-`) is a page to it
   (`103`); with an empty `/Kids` (`page.Kids` `b`) or a `/Count` above the kids found
   (`pages.Count` `b`, read as `103,0`) it prints no message. One of the script's controls is the
   `pages.Kids` `-` file.
3. **What the table shows** (`crates/jpdf-cos/tests/repeated_keys.rs` asserts each):
   - Each engine reads every repeat (the 8 shapes with two or more entries, 16 keys, 384
     readings) as it reads the file with the last entry alone, a null included: for the values
     the table holds (item 2), no engine reads a repeat by another rule. That is a claim per
     engine, not that the engines agree with each other.
   - The engines read 31 repeat rows differently from each other (`SPLIT` pins them, among them
     `update.Prev:ab` as `113`, `x`, `113` and `page.Type~pages:ab` as `103`, `x`, `103`). Each
     splits exactly as its last entry alone does: the engines split on what that value means (for
     example, mutool refuses an unreadable `/Prev` and a kid typed `/Pages`; pdfinfo reads past an
     update with no usable `/Root`), never on which entry a repeat reads. #976 applies ADR 0033's
     rule for a split to these rows.
   - On 7 keys (`trailer.Root`, `trailer.Root~str`, `trailer.Encrypt`, `update.Root`,
     `update.Root~str`, `catalog.Pages`, `pages.Kids`) all three engines read `a` and `b`
     differently, so there the table tells the last entry from the first in every engine (`ab` never
     reads as `a`). On the other 9, at least one engine reads `a` and `b` alike (their `a` and `b`
     rows show which; for one, no engine refuses `/Foo` as a `/Type` or `/N` or `9` as `/Size`), so
     there a repeat of `a` and `b` shows nothing about which entry that engine took; one with a null
     can still (qpdf reads `update.Prev` `a` and `b` alike but `an` as `n`, `x`): a reading tells
     two entries apart only where their one-entry rows read differently.
   - A lone null reads as no entry in every engine and row, except pdfinfo's untyped kid with
     `/Kids null` (`0`, a page it could not read), which it reads unlike a kid with no `/Kids`
     (page 103).
   - Byte-identical files of different rows have identical readings (the base file is the `a`
     row of `trailer.Root`, `trailer.Root~str`, `trailer.Size`, `trailer.Size~int`,
     `catalog.Pages`, `catalog.Type`, `pages.Kids`, `pages.Count`, `pages.Type`, `page.Type`
     and `page.Type~pages`, and the `-` row of `trailer.Encrypt`), and the base file
     (`catalog.Pages` `a`) and the second catalog (`trailer.Root` `b`) read as the script's
     controls do.
4. **What jpdf reads today.** jpdf's reading is `XrefDocument::parse` then
   `jpdf_cos::flat_page_tree`: the page count and the tolerance kinds, or the error. It reads `a`
   and `b` differently on 14 of the 16 keys (all but `trailer.Encrypt` and `page.Kids`, whose `a`
   and `b` it refuses alike), so there its reading of a repeat names the entry it took. Of the 128
   repeat rows, 91 read unlike the file with their last entry alone (`JPDF_TODAY` lists them, each
   with the one-entry files jpdf reads it as):
   - `Dict::get` answers the first entry, a null included, so `ab` reads as `a` on every key
     where jpdf reads `a` and `b` differently;
   - with a first null and a repeat, `Dict::get` answers `Some(Null)` (#558 kept it), so
     `update.Prev:na` and `:nn` fail as `/Prev` `/N` does ("/Prev is not an integer");
   - `fill_from` keeps the first `/Root` that is a reference and the first `/Size` that is an
     integer, skipping a null or another type; when it keeps an entry after skipping one it adds
     `TrailerEntryFallback`, so a repeat whose first entry is skipped and a later one usable reads
     as that usable one with the kind added (`*`, no one-entry file reads so; with no usable `/Size`
     in the chain, as in `trailer.Size~int:nn`, it keeps none and the open reports `SizeMissing`
     alone (with no usable `/Root`, as in `trailer.Root:nn`, the page-tree read fails: trailer
     /Root is not a reference); `JPDF_EXACT` pins the whole reading of each `*` row, and of the
     `trailer.Size~int` `a`, `b`, `ab`, `ba` and `na` rows, where the size kept decides
     `SizeTooSmall`; its other rows are checked only by the comparisons with the one-entry rows);
   - the trailer `/Encrypt` check (`parse`) refuses the first trailer of the chain, newest
     first, where `Dict::get` answers something, unless the newest trailer decided (a lone
     `/Encrypt null` or, since #869, no `/Encrypt` key, with one `/Root` reference, #861), so
     `an`, `nn` and `abn` are refused although every engine opens them.
   #976 changes these 91 rows on purpose, from this table.
5. **Not this table's question:** how jpdf reads one entry (an update without `/Root`, a lone
   null, a missing object), where jpdf and the engines also differ on some rows (`update.Root`
   `-`: jpdf takes the base trailer's `/Root`, qpdf and mutool fail). Each repeat row is
   compared with the one-entry files of the same key only.
6. **Keys left out, and where they are measured:**
   - the trailer's `/ID`: jpdf reads it only for an encrypted document, where it feeds the file
     key, so its rows are #975's, with the encryption dictionary's;
   - the trailer's `/XRefStm`: jpdf reads only whether it is there, to report
     `XRefStmIgnored`, and a repeat changes no page and no error, only that kind; #976 covers it
     with the rule's own test;
   - a cross-reference stream dictionary's `/Type` (`xref_stream::stream_dict`): since #575
     `/Type /XRef /Type /Catalog` at the `startxref` offset is read as a cross-reference stream
     and the reverse order is `Malformed("expected 'xref'")`, and only the second may lead to
     the rebuild (#577, P11); its `/W`, `/Index`, `/Size` and `/Filter` are read through
     `Dict::get` as well. Measuring it needs a cross-reference stream fixture the engines read;
     #976 adds those rows with the typed-error assertions for both orders (its issue says so);
   - the newest trailer's `/Root` entries as the trailer `/Encrypt` check counts them (one
     reference qualifies a lone `/Encrypt null` over an older `/Encrypt`): a repeat matters
     only with that combination, which needs two revisions with `/Encrypt`, and
     crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv measures it (its `ref-null` and
     `null-ref` `/Root` rows); #976 makes it one rule with `Dict::get`;
   - the keys jpdf-crypt reads (the encryption dictionary, its `/CF` and a `/CF` entry): #975;
   - `XrefDocument::open`'s selected `/Encrypt` value and first `/ID` element (`take_value`,
     `take_first_id`), which `jpdf_cos::flat_page_tree`'s path (`parse`) doesn't call: #975
     and #976;
   - the `Dict::get` calls in tests (`lexer.rs`, `boundary_tests.rs`, `xref.rs`).

## Persistence
Nothing is written. A writer never writes a key twice (ADR 0033 Requirements on future
callers; CONSTITUTION 17).

## Undo
None.

## Errors
None added. The test runs no engine: it reads the committed table. Rerunning the script needs
qpdf, mutool and pdfinfo on `PATH`; it stops with a message when its reader controls fail
(item 1 of Security).

## Limits
No `Limits` change and no new input path. The files are under 1 KiB. The script runs 192 rows
times 3 engines (about 3 s on the mini).

## Security
Nothing is read differently, so nothing new is accepted or refused. What the table is for:
the rule #976 writes from it decides which entry of a repeated `/Encrypt`, `/Root` or
`/Pages` the reader takes, and a reading the engines don't share opens a file into a document
another viewer shows differently (a duplicate `/Root` naming two catalogs).

Self-check:
- **Arithmetic:** none in product code. The test's FNV-1a uses `wrapping_mul`, as
  `encrypt_trailers.rs` does.
- **What broken checker still passes?**
  1. A script whose engine readers misread an output: the script first reads six control files (103,
     104, 113, `e`, `x`, and `x`, `x`, `0` for a root with no `/Kids`) in a directory named after
     the diagnostic lines and in one whose path is over 255 bytes, as `encrypt_trailers.py` does,
     and stops if any reads wrong. A reader that only breaks on a shape the controls lack (two
     pages) still passes; the committed rows with `103,0` show that shape is read. A reading swapped
     in the table for one row key fails `identical_files_read_alike` when that row's file is shared
     with another key's row (S1.8 of PR #977); one swapped consistently in every row of a file and
     its sharers still passes, unless it also breaks another assertion (the base file's and the
     second catalog's readings are pinned, and the last-entry, split and distinguished-key checks
     read the same rows).
  2. A table not made by this test's files: each row's `fnv` must equal the FNV-1a of the file
     the test builds for it, and the test checks the set of rows is exactly its 16 × 12.
  3. A "last entry" claim that holds because the values don't matter: the 7 keys of item 3 are
     checked to be read differently for `a` and `b` in every engine, and `ab` unlike `a`.
     Replacing `last` with the first entry fails the engine test (run by hand).
  4. A jpdf pin that holds whatever jpdf reads: `JPDF_TODAY` is compared in full, so a row
     that comes to read as its last entry, or as other one-entry files than it lists, fails
     it. A row whose reading changes to another one that matches the same one-entry files
     (another error text no one-entry file gives) still passes.
- **Filters and rules:** the engine test's comparison is per engine, per key, per shape; the
  distinguished-key checks (the engines' and jpdf's), the split rows and the lone-null check
  each pin their exact set.
- **What the tests can't see:** whether the engines read keys this table leaves out (item 6)
  by the same rule; the encryption dictionary (#975).

## Accessibility
None.

## Platforms
The test is platform independent. The script was run on macOS (Homebrew qpdf, mutool and
poppler).

## Performance
None.

## Tests
- `table_has_this_tests_rows_each_tied_to_its_file`
- `every_engine_reads_a_repeated_key_as_its_last_entry`
- `every_engine_reads_a_lone_null_as_no_entry_but_one`
- `the_engines_split_on_a_repeat_only_where_they_split_on_its_last_entry`
- `identical_files_read_alike`
- `jpdf_tells_a_from_b_on_the_keys_it_reads` (the 14 keys where jpdf's own reading of `a`
  and `b` differs, so the row test below shows which entry jpdf took there)
- `jpdf_reads_a_repeated_key_as_its_last_entry_except_the_rows_part_3_changes`
- `jpdf_readings_the_letters_dont_name_are_pinned`
