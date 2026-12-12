# Repeated dictionary keys: the engine table

Area: syntax (`crates/jpdf-cos/tests/`, measuring `crates/jpdf-syntax` and `crates/jpdf-cos`;
`crates/jpdf-crypt/tests/`, measuring `crates/jpdf-crypt`)
ISO 32000-2 clauses: §7.3.7 (dictionaries), §7.5.5 (trailer), §7.5.6 (incremental updates),
§7.7.2 (catalog), §7.7.3 (page tree), §7.6.2 Table 20 and §7.6.4 Table 21 (the encryption
dictionary), §7.6.5 (crypt filters), §14.4 (file identifiers)
Journeys: none (no UI; the reading of a malformed file)
Status: implemented (#974, part 1 of #739: the table, items 1 to 6; #975, part 2: the
encryption dictionary's rows, items 7 to 11; #976, part 3: the rule, item 12, and the
cross-reference stream rows; the rule's recovery kind is #1120, part 4; #1092: part 2's
files hold their page tree in an encrypted object stream, items 7 to 10)

Decided in ADR 0033 (Decision points 1 and 2) and P22: how a key that appears more than once in
a dictionary is read is one rule in jpdf-syntax, measured by its own P14 table. #739 owns the
rule; it is split in four parts: this table for the dictionaries jpdf-syntax and jpdf-cos
read (#974), the encryption dictionary's rows (#975), the rule (#976), and its recovery kind
(#1120).

## Behavior
Parts 1 and 2 changed no reading: they added the measurement and pinned what jpdf read then
(items 4 and 10). Part 3 reads every repeat as the tables show the engines do (item 12).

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
   | `xrefstm.Type` | object 10, an unfiltered cross-reference stream at `startxref`, the file's one section (no trailer; #976) | `/XRef` | `/Catalog` |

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
   - Each engine reads every repeat (the 8 shapes with two or more entries, 17 keys, 408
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
     reads as `a`). On the other 10, at least one engine reads `a` and `b` alike (their `a` and `b`
     rows show which; for one, no engine refuses `/Foo` as a `/Type` or `/N` or `9` as `/Size`), so
     there a repeat of `a` and `b` shows nothing about which entry that engine took; one with a null
     can still (qpdf reads `update.Prev` `a` and `b` alike but `an` as `n`, `x`): a reading tells
     two entries apart only where their one-entry rows read differently. On `xrefstm.Type` every
     engine shows page 103 for every shape, so its rows show that the files open, not which entry
     an engine took, and a probe that always reported 103 there would pass them. Not every engine
     rebuilds: qpdf, given a stream whose last `/Type` is not `/XRef`, prints "xref not found" and
     reconstructs (for a repeat, after warning "dictionary has duplicated key /Type; last
     occurrence overrides earlier ones"), while mutool 1.28.6 reads the stream's records whatever
     its `/Type` (S1.5 of PR #1121: a record it holds survives in `mutool show`). The script's
     `--xref` mode records this (S2.4 of PR #1121) in
     `crates/jpdf-cos/tests/engines/repeated_keys_xref.tsv`: on `xrefstm.Type` `a`, `b`, `ab` and
     `ba` with object 9's stream record made free at generation 7 (`xref_variant`, `9 0 obj`
     still in the body), qpdf lists object 9 in use (it rebuilt) for `b` and `ab` and leaves it
     out (it read the stream, whose free records it doesn't list) for `a` and `ba`, and mutool
     shows the free generation-7 record for all four.
     `the_xref_stream_type_decides_whether_the_stream_is_used` ties each file and pins the
     readings, and jpdf's: object 9 free for `a` and `ba`, in use for `b` and `ab` (the rebuild,
     #1032), as qpdf reads it. jpdf's whole readings of both orders are pinned (`JPDF_EXACT`).
   - A lone null reads as no entry in every engine and row, except pdfinfo's untyped kid with
     `/Kids null` (`0`, a page it could not read), which it reads unlike a kid with no `/Kids`
     (page 103).
   - Byte-identical files of different rows have identical readings (the base file is the `a`
     row of `trailer.Root`, `trailer.Root~str`, `trailer.Size`, `trailer.Size~int`,
     `catalog.Pages`, `catalog.Type`, `pages.Kids`, `pages.Count`, `pages.Type`, `page.Type`
     and `page.Type~pages`, and the `-` row of `trailer.Encrypt`), and the base file
     (`catalog.Pages` `a`) and the second catalog (`trailer.Root` `b`) read as the script's
     controls do.
4. **What jpdf read before #976** (item 12 is what it reads now). jpdf's reading is
   `XrefDocument::parse` then `jpdf_cos::flat_page_tree`: the page count and the tolerance kinds,
   or the error. It reads `a` and `b` differently on 15 of the 17 keys (all but `trailer.Encrypt`
   and `page.Kids`, whose `a` and `b` it refuses alike; `JPDF_DISTINGUISHED`), so there its
   reading of a repeat names the entry it took. Of the 16 keys' 128 repeat rows (part 1's), 91
   read unlike the file with their last entry alone (part 1's `JPDF_TODAY` listed them, each with
   the one-entry files jpdf read it as):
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
   #976 changed these 91 rows on purpose, from this table (item 12).
5. **Not this table's question:** how jpdf reads one entry (an update without `/Root`, a lone
   null, a missing object), where jpdf and the engines also differ on some rows (`update.Root`
   `-`: pdfinfo takes the base trailer's `/Root`, while jpdf, since ADR 0039 point 3, and qpdf
   and mutool fail). Each repeat row is
   compared with the one-entry files of the same key only.
6. **Keys left out, and where they are measured:**
   - the trailer's `/ID`: jpdf reads it only for an encrypted document, where it feeds the file
     key, so its rows are #975's (item 8's `trailer.ID`);
   - the trailer's `/XRefStm`: jpdf reads only whether it is there, to report
     `XRefStmIgnored`, and a repeat changes no page and no error, only that kind; #976 covers it
     with two fixtures of crates/jpdf-engine/tests/recovery.rs (`xrefstm-repeat-value-last`
     sets the kind, `xrefstm-repeat-null-last` doesn't);
   - a cross-reference stream dictionary's `/W`, `/Index`, `/Size` and `/Filter`: read through
     `Dict::get`, and its `/Type` is the table's `xrefstm.Type` (#976);
   - the newest trailer's `/Root` as the trailer `/Encrypt` check reads it (a reference
     qualifies a lone `/Encrypt null` over an older `/Encrypt`): a repeat matters only with
     that combination, which needs two revisions with `/Encrypt`, and
     crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv measures it (its `ref-null` and
     `null-ref` `/Root` rows, with its duplicate `/Encrypt` rows); since #976 the check reads it
     through `Dict::get`, and that test checks every such row against the row with its last
     entry alone, in each engine and in jpdf;
   - the keys jpdf-crypt reads (the encryption dictionary, its `/CF` and a `/CF` entry): #975
     (items 7 to 11);
   - `XrefDocument::open`'s selected `/Encrypt` value and first `/ID` element (`take_value`,
     `take_first_id`), which `jpdf_cos::flat_page_tree`'s path (`parse`) doesn't call: #975
     measures them (item 8's `trailer.Encrypt` and `trailer.ID`), and since #976 `take_value`
     moves out the entry `Dict::get` reads (the last);
   - the `Dict::get` calls in tests (`lexer.rs`, `boundary_tests.rs`, `xref.rs`).
7. **The encryption dictionary's script (#975).** `crates/jpdf-crypt/tests/engines/repeated_keys.py`
   builds one encrypted file per row and records how qpdf 12.4.2, mutool 1.28.6 and pdfinfo
   26.11.0 read it with the user password `user`, with the owner password `owner` and with no
   password, in `repeated_keys.tsv` next to it (the versions are its first line; a row is the
   key, the shape, the password, the `fnv` and the three readings). The shapes are item 1's. Each
   file is a one-page document (width 103) whose page tree (objects 2 and 3) is in an object
   stream (object 4) encrypted under the base dictionary's file key and crypt filter, with a
   cross-reference stream (object 10, not encrypted, ISO 32000-2 §7.6.2) as its trailer (#1092):
   an engine shows the page only where it decrypts that stream as the `a` values say, so a crypt
   filter key changes a reading wherever an engine applies it to a stream. The base file's
   trailer has `/Encrypt 9 0 R` and an `/ID` of two different strings; the `trailer.Encrypt`
   and `trailer.ID` rows vary those two entries (their `-` rows have none). Object 9 is a
   revision 4 dictionary (`r4`: `/V 4`, `/CF << /StdCF << /CFM /AESV2 /Length 16 >> >>`, `/StmF`
   and `/StrF` `/StdCF`); for `/Length`, which jpdf-crypt reads for `/V 2` only, a revision 3 one
   (`r3`: `/V 2`, 128 bits, RC4); and for the last 16 bytes of `/U`, which only revision 2
   compares, a revision 2 one (`r2`: `/V 1`, 40-bit RC4). The script computes `/O` and `/U`
   itself, by ISO 32000-2 §7.6.4.3.2 Algorithm 2 and §7.6.4.4 Algorithms 3 to 5, with hashlib's
   MD5 and its own RC4, so that both passwords open each base file, and encrypts the object
   stream by §7.6.3.2 Algorithm 1 with its own RC4 (`r3`, `r2`) or `openssl enc -aes-128-cbc`
   and a fixed IV (`r4`); it prints the three encrypted streams to stderr, and the test holds
   them as constants (`OBJSTM_R4`, `OBJSTM_R3`, `OBJSTM_R2`), tied by the `fnv`. The reader
   controls (Security) check that both passwords show the `r4` base file's page. A reading is
   item 2's: the page widths, `e` (the engine refused the password it was given, or asked for one) or `x` (an
   error, or no page). It is the page output, not whether the engine authenticated a password:
   an `x` can be a password the engine accepted with a stream it decrypted to other bytes (or
   didn't decrypt: the `trailer.Encrypt` `-` and `n` files name no encryption dictionary, and
   every engine shows no page of them). The files hold no encrypted string or embedded file, so
   `/StrF` and `/EFF` change a reading only where an engine checks them when it opens the
   file.
8. **The keys** are every key `dict::parse` in jpdf-crypt reads for revisions 2 to 4 (in the
   encryption dictionary, its `/CF`, and the `/CF` entry a filter name selects), and the two
   trailer entries `XrefDocument::open` selects for it (`take_value` for `/Encrypt`,
   `take_first_id` for `/ID`). Revision 2 reads a subset of the `r4` keys (no `/CF`, `/StmF`,
   `/StrF`, `/EFF` or `/EncryptMetadata`) by the same lookups; its one row of its own is `/U`,
   whose whole 32 bytes it compares.

   | Row key | Dictionary | `a` | `b` |
   |---|---|---|---|
   | `r4.Filter` | the `r4` encryption dictionary | `/Standard` | `/Foo` |
   | `r4.V` | same | `4` | `2` |
   | `r4.R` | same | `4` | `2` |
   | `r4.P` | same | `-4` | `-8` (another file key) |
   | `r4.O` | same | the computed `/O` | 32 bytes `11` (another file key) |
   | `r4.U` | same | the computed `/U` | 32 bytes `22` |
   | `r4.EncryptMetadata` | same (absent in the base file) | `true` | `false` (another file key) |
   | `r4.CF` | same | `<< /StdCF << /CFM /AESV2 /Length 16 >> >>` | `<< /StdCF << /CFM /V2 /Length 16 >> >>` (RC4) |
   | `r4.StmF` | same | `/StdCF` | `/Identity` |
   | `r4.StrF` | same | `/StdCF` | `/Foo` (not in `/CF`) |
   | `r4.EFF` | same (absent in the base file) | `/StdCF` | `/Foo` |
   | `cf.StdCF` | `r4`'s `/CF` | `<< /CFM /AESV2 /Length 16 >>` | `<< /CFM /V2 /Length 16 >>` (RC4) |
   | `stdcf.CFM` | the `/StdCF` entry of `r4`'s `/CF` | `/AESV2` | `/None` |
   | `stdcf.Length` | same | `16` | `5` |
   | `r3.Length` | the `r3` encryption dictionary | `128` | `40` (another file key) |
   | `r2.U` | the `r2` encryption dictionary | the computed `/U` | its first 16 bytes, then 16 bytes `33` |
   | `trailer.ID` | the trailer | `[<00…0f> <20…2f>]` | `[<10…1f> <30…3f>]` (another file key) |
   | `trailer.Encrypt` | same | `9 0 R` | `8 0 R` (object 9 with `/U` 32 bytes `22`) |

9. **What the table shows** (`crates/jpdf-crypt/tests/repeated_keys.rs` asserts each):
   - Each engine reads every repeat (18 keys, 8 shapes, 3 passwords: 1296 readings) as it reads
     the file with the last entry alone, a null included, as in item 3. For one engine, a
     repeat shows which entry it took only where that engine reads the one-entry files of the
     entries present (`a`, `b`, `n`) differently: qpdf reads `stdcf.CFM:an` with a password as
     `n` (`x`), though it reads `a` (`/AESV2`) and `b` (`/None`) alike (`103`). Where an engine
     reads all of them alike, any entry would give its reading (all 36 `r4.EFF` rows read as
     its `-` row in every engine).
   - On 29 key and password pairs (`DISTINGUISHED`) every engine reads `a` and `b`
     differently, so there `ab` never reads as `a`: `r4.Filter` with each password, and
     `r4.V`, `r4.R`, `r4.P`, `r4.O`, `r4.U`, `r4.EncryptMetadata`, `r4.CF`, `r4.StmF`,
     `cf.StdCF`, `r3.Length`, `r2.U`, `trailer.ID` and `trailer.Encrypt` with the user or the
     owner password. The object stream (item 7) adds `r4.V`, `r4.R`, `r4.CF`, `r4.StmF` and
     `cf.StdCF`: before #1092 the files held no stream, and on each of them at least one engine
     showed the page of `b` (all three for `/V 2` over `/R 4` and for the `r4.CF` and
     `cf.StdCF` `b` files, which named `/CFM /Foo` then). With no password no engine shows a
     page of any file now. On the other pairs at least one
     engine reads `a` and `b` alike: with no password, every engine refuses `a` and one at
     least refuses `b` too; with a password, all three show the page of `/EFF /Foo` (no
     embedded file), and qpdf that of `/StrF /Foo` (no encrypted string), `/CFM /None` and a
     `/StdCF` `/Length 5`. With revision 2, `r2.U:ab` is refused with both passwords by every
     engine and `r2.U:ba` opened.
   - The engines read 92 repeat rows differently from each other (`SPLIT`), each exactly as its
     last entry alone: they split on what a value means (with `/V` null or missing, qpdf and
     pdfinfo show no page and mutool refuses the password), not on which entry a repeat reads,
     as far as the first point shows it.
   - A lone null reads as no entry in every engine, row and password.
   - Byte-identical files read alike with each password: the base file is the `a` row of the
     `r4` keys but `/EncryptMetadata` and `/EFF` (their `-` row), of `cf.StdCF`, of both
     `stdcf` keys and of both `trailer` keys, and reads `103` with either password and `e` with
     none, as the script's controls do; `r4.CF` `b` is also `cf.StdCF` `b`.
10. **What jpdf read before #976** (item 12 is what it reads now). jpdf's reading is `XrefDocument::open`, then `jpdf_crypt::unlock`
   with the row's password: which password unlocked the file (`User`, `Owner`) and, since
   #1092, the stream and string crypt filters of its scheme, or the error.
   Each revision's base file and its `aa` repeat unlock as `User` with `user`, as `Owner` with
   `owner` (with `/AESV2` for `r4`, RC4 for `r3` and `r2`), and need a password with none.
   Since #1092 jpdf reads `a` and `b` differently on 42 key and password pairs
   (`JPDF_DISTINGUISHED`): the `b` of `/Filter`, `/V`, `/R`, `/StrF`, `/EFF` and `/StdCF`'s
   `/Length` is malformed or unsupported with every password; a `b` naming another filter jpdf
   supports (`/CF` and its `/StdCF` as RC4, `/StmF /Identity`, `/CFM /None`) unlocks to other
   filters with a password, and `ab` to `b`'s, `ba` to `a`'s
   (`jpdf_reads_the_crypt_filter_of_the_last_entry`); a `b` that changes the file key or the
   `/U` it is checked against (`/P`, `/O`, `/U` of `r4` and `r2`, `/EncryptMetadata`, `r3`'s
   `/Length`, `/ID`, `8 0 R`), only with a password (with none, `a` and `b` both need one).
   Before #976, on the files of that time (no object stream; the `b` of `/CF`, `/StmF`,
   `/CF`'s `/StdCF` and `/CFM` named `/Foo`):
   - on every key but `trailer.Encrypt`, a repeat whose first entry is `a` or `b` reads as the
     file with that entry alone, since `Dict::get` answers the first entry (so `r2.U:ab`
     unlocks, which every engine refuses);
   - a repeat whose first entry is null (`na`, `nn`) reads as `Dict::get`'s `Some(Null)`, the
     same for both shapes and every password: jpdf-crypt refuses it as a value of the wrong
     type (for `/U`, "/U not 32 bytes"; for `/V`, "an integer entry is not an integer";
     `NULL_FIRST` pins each key's error), as no one-entry file reads, and `take_first_id`
     reads it as no `/ID` ("encrypted document without a first /ID string"), as the `-` and `n`
     files read;
   - `XrefDocument::open` refuses every repeated trailer `/Encrypt`, `aa` included, as
     `Unsupported("duplicate /Encrypt key")`.
   So 319 of the 432 repeat rows read unlike their last entry alone (`JPDF_UNLIKE_LAST` pins the
   count per key); #976 changed them on purpose, from this table (item 12).
11. **PR #888's revision 5 and 6 rows.** `crates/jpdf-crypt/tests/engines/r56_repeats.txt`
   copies lines 74 to 85 of `crates/jpdf-crypt/probe/r56.txt` at fc026eb (branch
   `t/580-r6`), with the edit each row makes (`r56.py` lines 252 to 265 there): qpdf 12.4.2 and
   mutool 1.28.6, the user password only. Both engines refuse `udupwrong`, `odupwrong` and
   `u49dupwrong` (the last `/U` or `/O` is `/Wrong`), both open `udupright`, `udupsame`,
   `pdupsame`, `lengthdup`, `foodup`, `u49dupright`, `emnulldup` and `cfreorder`, and they split
   on `pdupwrong` (`/P -4 /P /Wrong`: qpdf refuses, mutool opens with a warning), as a last-entry
   reading and item 9 have it. Under item 12's rule jpdf reads each as its last entry, as the
   engines agree. jpdf-crypt refuses revisions 5 and 6 on main
   (`Unsupported("security handler revisions 5 and 6")`) before it reads `/P`, so `pdupwrong`
   is refused today by that gate, and the test checks the record, not jpdf. The revision 5 and 6
   handler (ADR 0033 task 1) must refuse it by its `/P`: the last entry, `/Wrong`, is not an
   integer, which jpdf-crypt refuses for revisions 2 to 4 (ADR 0033 Decision point 2).
12. **The rule (#976; P22, ADR 0033 Decision point 1).** `Dict::get` reads a key with more
   than one entry by its last entry, and answers no entry when that entry is null; it never
   answers `Some(Null)`, and it compares the stored keys with the looked-up name only,
   scanning from the last entry and stopping at the second match (`Dict::lookup`, which also
   tells a reporting read that the key repeats, `RepeatedKey`, #1120; at most the number of
   entries times the name's length). The other readings become this one:
   - `TrailerParts::fill_from` keeps the newest trailer's `/Root` when `Dict::get` reads a
     reference there (an older trailer's is not read, ADR 0039 point 3, #1011), and a trailer's
     `/Size` when it reads an integer; otherwise that trailer gives none, and for `/Size` an
     older one may, with `TrailerEntryFallback` (specs/core/recovery.md). It no longer walks the
     entries (so a repeat whose last entry is not usable is no entry, though an earlier one is:
     `update.Root:an` reads as `update.Root:n`, refused, which resolves S1.1 of PR #1121);
   - the trailer `/Encrypt` check reads `/Encrypt` and the newest trailer's `/Root` through
     `Dict::get`: a repeated `/Encrypt` is no longer `Unsupported("duplicate /Encrypt key")`,
     and a repeated `/Root` whose last entry is a reference qualifies the newest trailer's
     decision as one reference does; it still looks for an `/Encrypt` key, only to tell a
     trailer without one (`EncryptAbsentOverOlder`) from one whose last entry is null
     (`EncryptNullOverOlder`);
   - `take_value` moves out the entry `Dict::get` reads (the last), for the selected
     `/Encrypt` and `/ID`;
   - the rebuild scan (#1032, specs/core/rebuild.md item 5) reads each trailer's `/Encrypt` and
     the newest one's `/Root` the same way (`xref::root_is_ref`); its reads note no kind.
   Every repeat row of both tables reads in jpdf as the file with its last entry alone, as it
   does in each engine (`jpdf_reads_a_repeated_key_as_its_last_entry` in both tests: 136 rows
   in part 1's, 432 in part 2's), and every duplicate row of
   crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv reads, in each engine and in jpdf, as
   the row with its last entry alone. Where the engines split on a repeat (part 1's 31 `SPLIT`
   rows, part 2's 92 since #1092), they split as on its last entry alone, on what that value means, not
   on which entry they take, so the rule refuses no repeat of its own: such a row reads as jpdf
   reads its last entry (item 5's question, unchanged), and ADR 0025 point 3's exception is not
   used. A split repeat row that jpdf opens still meets ADR 0039's test for an exempt split
   (S1.2 of PR #1121; `split_repeats_jpdf_opens_meet_adr_0039` checks it row by row and pins the
   set): qpdf or two of the three engines show as many pages as jpdf opens, and no engine shows
   more. For `page.Kids:an`, `:nn` and `:abn` (an untyped kid whose last `/Kids` is null, read
   as a page with `UntypedPage`), qpdf and mutool show page 103 as jpdf does and pdfinfo shows
   only a page it could not read, item 3's one lone-null exception; with no `/Kids` all three
   show 103. A writer never writes a key twice (ADR 0033 Requirements on future callers).
   The tolerance's row is in specs/core/recovery.md; its kind is `RepeatedKey` (#1120).

## Persistence
Nothing is written. A writer never writes a key twice (ADR 0033 Requirements on future
callers; CONSTITUTION 17).

## Undo
None.

## Errors
None added. #976 removes `Unsupported("duplicate /Encrypt key")` (exit 3): a repeated trailer
`/Encrypt` is read by its last entry like any key. The test runs no engine: it reads the committed table. Rerunning the script needs
qpdf, mutool and pdfinfo on `PATH`; it stops with a message when its reader controls fail
(items 1 and 5 of Security).

## Limits
No `Limits` change and no new input path. Part 1's files are under 1 KiB, and its script runs
204 rows times 3 engines (about 3 s on the mini). Part 2's files are at most 1101 bytes
(`trailer.ID` `anb`; 1191 bytes since #1092's object stream), and its script runs 216 files times
3 passwords times 3 engines (about 15 s), and `openssl` once to encrypt the `r4` object
stream.

## Security
Parts 1 and 2 read nothing differently. What the table is for: the rule #976 writes from it
decides which entry of a repeated `/Encrypt`, `/Root` or `/Pages` the reader takes, and a
reading the engines don't share opens a file into a document another viewer shows differently
(a duplicate `/Root` naming two catalogs).

#976 (item 12) changes what is read, on purpose:
- **Newly accepted:** a file whose repeated key's last entry is usable where its first was not
  (`/Kids null /Kids [3 0 R]`, `/Prev null /Prev N`), and a repeated trailer `/Encrypt` whose last entry is null (the document is
  plain, as every engine reads it) or a value (selected by `open`, refused by `parse` as any
  encrypted document). Each such file is one the three engines open, and as they open it:
  the reading is theirs on every row measured, so jpdf shows no document another viewer
  doesn't (the "two catalogs" risk above is what the last-entry rule removes).
- **Newly refused:** a file whose repeated key's last entry is not usable where its first was
  (`/Root 1 0 R /Root 7` in a one-revision file, `/Kids [3 0 R] /Kids null`), which the
  engines read as that last entry too (refused, or repaired by a rebuild jpdf doesn't have yet,
  #577).
- **Limits:** none changed. `Dict::get` scans at most every entry once per lookup and allocates
  nothing; `fill_from` now makes two such lookups, and for each key it keeps a third scan
  (`take_value`, from the end, to move the value out), so at most four scans of a trailer,
  instead of walking the entries once with a checkpoint each, so a trailer of many junk entries reads no memory gauge there (the parse
  that built it was charged to the lexing budget and the memory limit, entry by entry).
  `take_value` scans from the end, as `Dict::get` does.
- **What broken implementation still passes?** A reading that matches the last entry on every
  shape the tables and unit tests build (up to three entries of two values and null, item 4 of
  the self-check below) and differs on another; a caller outside jpdf-syntax that adds its own
  repeated-key rule (P22, reviewer vigilance).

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
     the test builds for it, and the test checks the set of rows is exactly its 17 × 12.
  3. A "last entry" claim that holds because the values don't matter: the 7 keys of item 3 are
     checked to be read differently for `a` and `b` in every engine, and `ab` unlike `a`.
     Replacing `last` with the first entry fails the engine test (run by hand).
  4. A jpdf rule that holds whatever jpdf reads: `jpdf_reads_a_repeated_key_as_its_last_entry`
     compares every repeat row's whole reading (page count and tolerance kinds, or the error)
     with its last entry's, and `JPDF_DISTINGUISHED` pins the 15 keys where jpdf reads `a` and
     `b` differently, so there a first-entry or first-usable rule fails it (as 91 rows did
     before #976); `JPDF_EXACT` pins the whole reading of the rows #976 changed that no one-entry
     comparison names, and of `xrefstm.Type:ab` and `:ba`. A rule that reads a repeat like its
     last entry only on the shapes the table has (a fourth entry, another value type) still
     passes; the unit test `get_answers_the_last_entry_for_every_short_sequence` covers every
     sequence of up to three entries over two values and null.
  5. Part 2's script (#975) reads four control files with each password before any row, in
     the same two directories: the base file (`103` with `user` and with `owner`, `e` with none),
     the base file with a wrong `/U` (`e` with each), the base file with another AES IV (#1092:
     both passwords unlock it and its object stream decrypts to other bytes, so `x` with each
     and `e` with none) and a cut file (`x`), and stops if any engine reads one otherwise. So
     `/O` and `/U` that the script computed wrong, a reader that took a refused password for an
     error (or the reverse), or one that took an unlocked file with no readable page for a
     refused password, stop it.
  6. Part 2's table not made by its test's files, or a "last entry" claim that holds because
     the values don't matter: as in items 2 and 3, each row's `fnv` is checked, the rows are
     exactly 18 × 12 × 3, each reading cell is `e`, `x` or page widths and the versions line
     names the three engines with dotted versions, and `DISTINGUISHED` pins the 29 key and
     password pairs where every engine reads `a` and `b` differently, with `ab` unlike `a`
     there. Outside them, a repeat is evidence for an engine only where that engine reads the
     one-entry files of its entries differently (item 9).
  7. Part 2's pins of jpdf: `jpdf_reads_a_repeated_key_as_its_last_entry` checks every repeat
     row, with each password, against its last entry's file (before #976, part 2's tests pinned
     the first-entry reading instead: 319 rows unlike the last), and pins `r2.U:ab` (refused,
     `incorrect password`, as every engine refuses it) and `r2.U:ba` (as `a`);
     `jpdf_unlocks_the_base_files_by_password` pins the whole reading (`User`, `Owner`, a
     password required, and since #1092 the stream and string crypt filters: `AesV2` for `r4`,
     `Rc4` for `r3` and `r2`) of each base file and its `aa` repeat, so a reading that reported
     every unlock as `User` fails. A change that reads `a` and `b` alike still passes the row model
     (the one-entry readings are not this table's question, item 5);
     `jpdf_tells_a_from_b_on_the_keys_it_reads` catches it.
- **Secrets (P12):** part 2's test gives password text to `jpdf_crypt::unlock` only and reads
  back which password unlocked the file; it reads no key. The passwords and keys are test
  data of files we made.
- **Filters and rules:** the engine test's comparison is per engine, per key, per shape (and,
  in part 2, per password); the distinguished-key checks (the engines' and jpdf's), the split
  rows and the lone-null check each pin their exact set.
- **What the tests can't see:** whether the engines read keys this table leaves out (item 6)
  by the same rule; which entry of a repeated crypt filter key an engine takes where it shows
  both values' page alike (`/EFF` in all three; `/StrF`, `/CFM /None` and the `/StdCF`
  `/Length` in qpdf: the files hold no encrypted string or embedded file, item 7); how an
  engine decrypts a string; whether an engine authenticated a password or read the file as
  unencrypted (item 7); revision 5 and 6 keys beyond item 11's record. jpdf's reading is the
  password and the crypt filters `unlock` reports: jpdf decrypts no stream yet (no
  `Decryptor` outside tests implements it; crates/jpdf-syntax/src/encrypted.rs: #581 adds
  stream data, #576 object streams), so a handler that reports the last entry's filter but decrypts the object stream
  with another one, or with a wrong `/AESV2` object key, passes every jpdf test here; once one
  of them lands, jpdf's reading should take the page from its own page tree.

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
- `jpdf_tells_a_from_b_on_the_keys_it_reads` (the 15 keys where jpdf's own reading of `a`
  and `b` differs, so the row test below shows which entry jpdf took there)
- `jpdf_reads_a_repeated_key_as_its_last_entry` (#976; part 1's
  `jpdf_reads_a_repeated_key_as_its_last_entry_except_the_rows_part_3_changes` before it)
- `jpdf_readings_of_the_changed_rows_are_pinned` (#976; part 1's
  `jpdf_readings_the_letters_dont_name_are_pinned` before it)

Part 2, `crates/jpdf-crypt/tests/repeated_keys.rs`:
- `table_has_this_tests_rows_each_tied_to_its_file`
- `every_engine_reads_a_repeated_key_as_its_last_entry`
- `the_engines_split_on_a_repeat_only_where_they_split_on_its_last_entry`
- `every_engine_reads_a_lone_null_as_no_entry`
- `identical_files_read_alike`
- `jpdf_tells_a_from_b_on_the_keys_it_reads`
- `jpdf_reads_the_crypt_filter_of_the_last_entry` (#1092)
- `jpdf_reads_a_repeated_key_as_its_last_entry` (#976; it replaces
  `jpdf_reads_a_repeated_key_as_its_first_entry_today` and
  `jpdf_reads_these_repeat_rows_unlike_their_last_entry`)

#976, the rule: `crates/jpdf-syntax/src/object.rs` `get_reads_the_last_entry_and_a_null_as_no_entry`,
`get_answers_the_last_entry_for_every_short_sequence`; `crates/jpdf-syntax/src/boundary_tests.rs`
`dict_get_returns_the_last_duplicate_key`; `crates/jpdf-syntax/src/xref.rs`
`trailer_with_duplicate_keys_is_trimmed_to_two_entries`, `newest_trailer_with_encrypt_decides`,
`only_an_xref_stream_object_at_startxref_is_read_as_one` and
`only_an_xref_stream_object_at_prev_is_read_as_one` (the `/Type` repeats in both orders);
`crates/jpdf-syntax/src/encrypted_tests.rs` (the repeated `/Encrypt`, `/ID` and `/Root`);
`crates/jpdf-syntax/src/mem_tests.rs` `the_trailer_parts_charge_only_the_kept_keys`;
`crates/jpdf-syntax/tests/encrypt_trailers.rs` (`duplicates_read_as_their_last_entry`) and
`encrypt_chains.rs`; `crates/jpdf-engine/tests/open.rs` `a_duplicate_key_reads_as_its_last_entry`
and `null_trailer_values_are_no_entry`; `crates/jpdf-engine/tests/recovery.rs` (the
`duplicate-root-usable-last`, `update-duplicate-root-unusable-last` and `xrefstm-repeat-*`
fixtures); `crates/jpdf-filters/src/tests.rs` (`/F`, `/Filter` and `/DecodeParms` repeats);
`tools/jpdf-cli/tests/cli.rs` `engine_errors_map_to_their_exit_codes` (a kid's repeated
`/Type`, end to end).
- `jpdf_unlocks_the_base_files_by_password`
- `the_revision_5_and_6_rows_agree_but_pdupwrong`
