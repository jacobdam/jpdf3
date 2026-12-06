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
   | `trailer.Encrypt` | same | `9 0 R` (no password opens it) | `99 0 R` (a missing object) |
   | `update.Root` | an update's trailer | `1 0 R` | `5 0 R` |
   | `update.Root~str` | same | `1 0 R` | `(x)` |
   | `update.Prev` | same | the base section's offset | `/N` |
   | `catalog.Pages` | the catalog | `2 0 R` | `6 0 R` (a second root) |
   | `catalog.Type` | same | `/Catalog` | `/Foo` |
   | `pages.Kids` | the page tree root | `[3 0 R]` | `[4 0 R]` (a second page) |
   | `pages.Count` | same | `1` | `2` |
   | `pages.Type` | same | `/Pages` | `/Foo` |
   | `page.Type` | the root's kid | `/Page` | `/Foo` |
   | `page.Kids` | an untyped kid | `[4 0 R]` | `[]` |

   Page 3 is 103 wide, page 4 104, and an update rewrites page 3 at 113, so a reading names
   the entry an engine took: it is the page widths in page order, `e` (the engine asks for a
   password), `x` (an error, or no page), or a width of `0` where pdfinfo reports a page of
   0 x 0 pts that it couldn't read (it takes the page count from `/Count`: `pages.Kids` `-`,
   `page.Kids` `n`, `pages.Count` `b` as `103,0`).
3. **What the table shows** (`crates/jpdf-cos/tests/repeated_keys.rs` asserts each):
   - Each engine reads every repeat (the 8 shapes with two or more entries, 14 keys, 336
     readings) as it reads the file with the last entry alone, a null included. The engines
     never split on a repeat. A null last entry reads as that key's lone null.
   - On 6 keys (`trailer.Root`, `trailer.Root~str`, `trailer.Encrypt`, `update.Root`,
     `catalog.Pages`, `pages.Kids`) all three engines read `a` and `b` differently, so there
     the table tells the last entry from the first in every engine (`ab` never reads as `a`).
     On the other 8, at least one engine reads `a` and `b` alike (their `a` and `b` rows show
     which; no engine refuses another `/Type` or `/Size`, for one), so a repeat shows nothing
     about that engine there.
   - A lone null reads as no entry in every engine and row, except pdfinfo's untyped kid with
     `/Kids null` (page size 0), which it reads unlike a kid with no `/Kids` (page 103).
4. **What jpdf reads today.** jpdf's reading is `XrefDocument::parse` then
   `jpdf_cos::flat_page_tree`: the page count and the tolerance kinds, or the error. Of the 112
   repeat rows, 79 read unlike the file with their last entry alone (`JPDF_TODAY` lists them,
   each with the one-entry files jpdf reads it as):
   - `Dict::get` answers the first entry, a null included, so `ab` reads as `a` on every key
     where jpdf reads `a` and `b` differently;
   - with a first null and a repeat, `Dict::get` answers `Some(Null)` (#558 kept it), so
     `update.Prev:na` and `:nn` fail as `/Prev` `/N` does ("/Prev is not an integer");
   - `fill_from` keeps the first `/Root` that is a reference and the first `/Size` that is an
     integer, skipping a null or another type with `TrailerEntryFallback`;
   - the trailer `/Encrypt` check (`parse`) refuses the first trailer of the chain, newest
     first, where `Dict::get` answers something, unless a newer lone `/Encrypt null` decided
     (#861), so `an`, `nn` and `abn` are refused although every engine opens them.
   #976 changes these 79 rows on purpose, from this table.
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
   - a cross-reference stream dictionary's `/Type` (`is_xref_stream`): jpdf refuses every
     cross-reference stream for now (#78), so either answer is a refusal;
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
No `Limits` change and no new input path. The files are under 1 KiB. The script runs 168 rows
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
  1. A script whose engine readers misread an output: the script first reads five control
     files (103, 104, 113, `e`, `x`) in a directory named after the diagnostic lines and in one
     whose path is over 255 bytes, as `encrypt_trailers.py` does, and stops if any reads
     wrong. A reader that only breaks on a shape the controls lack (two pages, a page size of
     0) still passes; the committed rows with `103,0` and `0` show those shapes are read.
  2. A table not made by this test's files: each row's `fnv` must equal the FNV-1a of the file
     the test builds for it, and the test checks the set of rows is exactly its 14 × 12.
  3. A "last entry" claim that holds because the values don't matter: the 6 keys of item 3 are
     checked to be read differently for `a` and `b` in every engine, and `ab` unlike `a`.
     Replacing `last` with the first entry fails the engine test (run by hand).
  4. A jpdf pin that holds whatever jpdf reads: `JPDF_TODAY` is compared in full, so a row
     that comes to read as its last entry, or as other one-entry files than it lists, fails
     it. A row whose reading changes to another one that matches the same one-entry files
     (another error text no one-entry file gives) still passes.
- **Filters and rules:** the engine test's comparison is per engine, per key, per shape; the
  distinguished-key check and the lone-null check each pin their exact set.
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
- `jpdf_tells_a_from_b_on_the_keys_it_reads` (the 12 keys where jpdf's own reading of `a`
  and `b` differs, so the row test above shows which entry jpdf took there)
- `jpdf_reads_a_repeated_key_as_its_last_entry_except_the_rows_part_3_changes`
