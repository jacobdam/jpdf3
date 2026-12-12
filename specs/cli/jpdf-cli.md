# jpdf-cli (M0 stub)

Area: engine
ISO 32000-2 clauses: §7.2 (lexical conventions), §7.3 (objects), §7.5.4 (cross-reference table),
§7.5.5 (file trailer), §7.5.6 (incremental updates), §7.7.2 (document catalog), §7.7.3 (page tree)
Journeys: none (headless tool used by the judge and tests; ops/judge/CONTRACT.md §1)
Status: implemented

## Behavior
`tools/jpdf-cli` (package `jpdf-cli`, binary `target/release/jpdf-cli`) parses every command and
flag of CONTRACT §1:

| command | required flags | optional |
|---|---|---|
| `info FILE` | – | `--password` |
| `render FILE` | `--page N --dpi D --out OUT` | `--password` |
| `text FILE` | `--page N` | `--password` |
| `annotate FILE` | `--out --page --kind highlight --rect --color --save incremental` | – |
| `rewrite FILE` | `--out --mode full` | – |
| `encrypt FILE` | `--out --user-password --owner-password` | – |
| `fill FILE` | `--out --field --value` | – |
| `redact FILE` | `--out --page --rect` | – |
| `sign FILE` | `--out --p12 --p12-password --field` | – |
| `verify-signatures FILE` | – | – |

Argument validation (all failures exit **2** with one line on stderr, nothing on stdout):
- unknown command, unknown flag, flag without value, repeated flag, missing required flag,
  missing or extra positional argument (an unknown flag is named as given, quoted:
  `info: unknown flag "--foo"`; a flag given as `--name=value`, which is unknown, is named only
  up to its `=`: `info: unknown flag "--password=…"`);
- `--page`: integer in 1..=4294967295; `--dpi`: integer 1..=2400; `--rect`: four finite numbers `x0,y0,x1,y1`;
  `--color`: three integers 0..=255; `--kind` must be `highlight`; `--save` must be
  `incremental`; `--mode` must be `full`.

After validation every command except `info` exits **3** (not implemented) without reading FILE.

`info`: the CLI opens FILE and answers the engine's open (`jpdf_engine::Opening`) with the
chunks of FILE it asks for (Reading FILE, below; #1260). On success it prints
`{"pages": N}` and a newline and exits 0. The engine currently understands only:
- a classic cross-reference table found through the last `startxref` in the final 64 KiB
  (§7.5.5; trailing junk is tolerated), with `/Prev` chains (§7.5.6);
- when that chain read is malformed (no `startxref`, an offset that holds no section, a section
  that fails to parse, a `/Prev` loop, overlapping sections), the cross-reference rebuilt by one
  scan of the file (specs/core/rebuild.md, ADR 0021, ADR 0040; #1032): a file it repairs exits
  0 with the rebuilt view's page count; one whose scan finds an `/Encrypt` value it refuses is
  `not implemented: encrypted documents` (exit 3); one it can't repair (no root found) fails
  with the chain read's error (exit 2), as before the rebuild. The malformed answers named
  below for the chain read are the rebuild's start: each is the answer only when the rebuild
  finds no root;
- an unencrypted document: the trailers of the `/Prev` chain are checked newest first, each
  once its section has parsed and passed the overlap check, and the newest trailer decides
  (#861, the owner's ruling on #842, option 1; #869, the owner's ruling, option 1;
  docs/adr/0022-standard-security-handler-boundary.md point 5). Each trailer entry is read as
  `Dict::get` reads it (below: a repeated key's last entry, none when that is null; P22,
  #976). A non-null `/Encrypt` value there is `not implemented: encrypted documents`
  (exit 3). No `/Encrypt` value there (no key, or a null, alone or as the last entry), when
  that trailer's `/Root` is a reference, makes the document unencrypted (`/Root 0 0 R` is no
  reference here: an object number is positive, §7.3.10, and pdfinfo reads it as no `/Root`,
  #871; a reference to a missing object, or with a generation its object doesn't have, is
  one, not resolved here):
  older trailers' `/Encrypt` are not read, and the older revisions' objects are read as they
  are written, undecrypted. These are lenient reads that follow qpdf, mutool and pdfinfo
  (CONSTITUTION 17): by §7.5.6 an update trailer repeats the previous trailer's entries, and
  by §7.3.7 a null is no entry. The `/Root` gate is jpdf's; the measured case behind it is the
  newest trailer's `/Root 1 0 R`, where all three open the file unencrypted whenever that
  trailer has no `/Encrypt` value, whatever the older trailers hold. The engine table under
  Security, not this paragraph, is the account of how each engine reads every other shape.
  Without that `/Root` the newest trailer decides nothing, and the newest older trailer with
  an `/Encrypt` value is read as before #869: a null there is no entry, as §7.3.7 says, and
  a value there is refused (exit 3). For a newest `/Root` that is absent, null,
  `/Root 1 0 R /Root null` or a value of another type than a reference or a dictionary, the
  engines split (qpdf and mutool find no `/Root`, and pdfinfo reads an older `/Encrypt`); for
  a direct catalog dictionary qpdf and mutool open the file unencrypted and pdfinfo reads the
  older `/Encrypt`. `/Root null /Root 1 0 R` is read as `/Root 1 0 R`, as the engines read it
  (before #976 the newest trailer decided only with exactly one `/Root` key). An error met first (a limit, a malformed section, a section that overlaps
  an earlier one) is reported instead, and the sections older than a deciding newest trailer
  are still read and checked the same way;
- a catalog `/Pages` node whose `/Kids` are all distinct `/Page` leaves (§7.7.3). A
  `/Count` that disagrees with the kids is read leniently (CONSTITUTION 17): the number of
  kids found wins; a missing or non-integer `/Count` is ignored the same way. The catalog's
  `/Type` and the root's `/Type` and `/Count` are read, after the kids, for the recovery report
  only (specs/core/recovery.md, Behavior item 4): a reference among them is resolved one hop,
  one whose object is malformed sets its kind and the open goes on, and a limit met by that
  resolve fails the open as any limit does.
- **Indirect values in the page tree** (§7.3.10, #555). The root's `/Kids` may be a reference to
  an array object, and each kid's `/Type` a reference to a name; each is resolved one hop (an
  object whose value is itself a reference is not followed again, so a `/Kids` that resolves to
  `5 0 R` is not an array, and a `/Type` that does is not a name). A reference to a free or
  missing object, or with another generation than its xref entry's, is null (tested for the
  root's `/Kids` and a kid's `/Type` and `/Kids`, #735). What it resolves to is checked like a
  direct value: an indirect `/Kids` that is not an array is `page tree /Kids is not an array`,
  and `max_pages` applies to it. A kid's `/Kids` is resolved only when its `/Type` doesn't
  decide the kind (the lenient read below), so a reference to null there is no entry.
- **The catalog is not a page tree node** (§7.7.2, #555): a catalog whose `/Pages` is itself is
  `catalog is its own page tree root`, and a kid that is the catalog is `page tree kid is the
  catalog` (both malformed, exit 2). qpdf and pdfinfo count 0 pages for these files and mutool
  reports an error, so no reference engine counts the catalog as a page. The catalog's own
  `/Type` is not required (a tolerance, `CatalogType` in specs/core/recovery.md): qpdf,
  mutool and pdfinfo all open a catalog typed `/Foo` or untyped
  (qpdf with a warning), so reading it leniently loses nothing (CONSTITUTION 17).
- **The page tree root's `/Type` decides nothing** (§7.7.3.2 requires `/Pages`; a tolerance,
  `PageTreeRootType` in specs/core/recovery.md): the root is read as an intermediate node
  because it has `/Kids`, whatever its `/Type`. qpdf, mutool
  and pdfinfo all count the kids of a root typed `/Page`, `/Catalog` or `/Foo` (mutool with a
  warning for the last two), so rejecting them would not read leniently (CONSTITUTION 17,
  PR #734 R1.1).

Lenient reads (CONSTITUTION 17, #78; audit 0001). specs/core/recovery.md lists every
tolerance the reader applies, with its kind in `Document::recovery()`, its fixture, its near
miss and how qpdf, mutool and pdfinfo read it (ADR 0021 points 1 and 7); this list explains
those a user of the CLI meets. The report changes no output and no exit code, except for a
file whose open the report's own resolves (the catalog's `/Type` and the root's `/Type` and
`/Count` as references, above) take over a limit: that file writes nothing to stdout and exits
2 with `limit exceeded: …` on stderr, as for any limit (specs/core/recovery.md, Behavior
item 4).
- **Update trailers that omit entries.** §7.5.6 says an update's trailer should repeat the
  previous trailer's entries. While walking `/Prev`, the engine keeps the `/Size` (an integer)
  of the newest trailer that has a usable one, so `<< /Root 1 0 R /Prev N >>` takes `/Size`
  from the older trailer, as qpdf, mutool and pdfinfo open it. `/Root` (a reference) comes from
  the newest trailer only (ADR 0039 point 3, which removed the older-trailer `/Root` #78 added):
  an update trailer whose `/Root` is absent, `null`, another non-reference value or a direct
  dictionary exits 2 with `trailer /Root is not a reference`. For the first three, qpdf and
  mutool find no `/Root` there (pdfinfo opens it); a direct dictionary qpdf and mutool read as
  the catalog, where the older trailer's `/Root` was another object, so that reading was not
  theirs either (reading the dictionary itself would accept a new input, ADR 0039 point 4).
- **Page leaves without `/Type`.** A kid whose `/Type` is missing or not a name is inferred
  from its shape: with a non-null `/Kids` entry it is an intermediate node (so exit 3, `nested
  page trees`), without one (or with `/Kids null`, which §7.3.7 makes the same as no entry) a page. A kid whose `/Type` is a name other than `/Page` or `/Pages`
  stays malformed (`page tree kid has no valid /Type`). So any dictionary without `/Type`
  and `/Kids` counts as a page, `<< >>` and `<< /Subtype /Link >>` included (audit 0007
  AC.5): qpdf counts both as one page, and no stricter inference (requiring `/Parent`, say)
  has a reference engine behind it.
- **Offsets past the end of the file.** An in-use xref entry (`n`) whose offset is at or
  beyond the file's length, or beyond `u32`, stays in use (#999; until then it was read as
  free). An entry the open uses that doesn't hold its object, there or anywhere, starts the
  rebuild (specs/core/rebuild.md item 1); one nothing resolves changes nothing.
- **`startxref` (or `/Prev`) not at `xref`.** An indirect object `N G obj << … /Type /XRef … >>`
  at that offset is a cross-reference stream (§7.5.8), read as specs/core/xref.md says (#575):
  one with a `/Filter` is `not implemented: filtered cross-reference streams` (exit 3) until
  the engine attaches a decoder (ADR 0049 task 3; #1024 added the seam), and a malformed one
  is exit 2. Anything else there (an integer
  that starts no object, another object, bytes that fail to lex or parse at or after that
  offset, other bytes) is malformed: `expected 'xref'` at that offset, which starts the rebuild
  (above; exit 2 with that error when it finds no root). A limit hit
  while reading that object (nesting depth, string bytes, the lexing budget) is reported as
  that limit, exit 2.
- **A null value is no entry** (§7.3.7, #558). `Dict::get` returns no entry for a key whose
  entry has the direct value `null`. Keys are unique in a well-formed dictionary (§7.3.7); a
  repeated key is read by its last entry, null or not, as qpdf, mutool and pdfinfo read every
  repeat of specs/core/repeated-keys.md's tables (P22, #976; before it, the first entry won).
  So `/Kids null /Kids [3 0 R]` is `[3 0 R]` and `/Kids [3 0 R] /Kids null` no `/Kids` (`page
  tree /Kids is not an array`), and `/Encrypt null /Encrypt null` is no `/Encrypt`. Every
  reader of an entry's value goes through `Dict::get`, `TrailerParts::fill_from` included: it
  keeps the newest trailer's `/Root` when `Dict::get` reads a reference there (ADR 0039 point
  3: an older trailer's `/Root` is not read) and a trailer's `/Size` when it reads an integer,
  else takes `/Size` from an older trailer, so `/Root (x) /Root 1 0 R` takes `1 0 R` and
  `/Root 1 0 R /Root (x)` none; the `/Encrypt` check also looks for the key itself, only to
  tell a trailer without it from one whose last entry is null (the report's kind). In a file
  with one trailer, `/Encrypt null` is an unencrypted document and `/Prev null` ends the
  `/Prev` chain, as qpdf, mutool and pdfinfo read them (each opens both files as 1 page,
  unencrypted). `/Encrypt null /Encrypt 9 0 R` is `encrypted documents` (exit 3) and
  `/Encrypt 9 0 R /Encrypt null` unencrypted; `/Prev N /Prev null` ends the chain and
  `/Prev null /Prev (x)` is `/Prev is not an integer`: a bad section, which since #1032 starts
  the rebuild (exit 0 when it repairs the file, as for the one-page files of
  `crates/jpdf-engine/tests/open.rs`; exit 3 when the scan finds an `/Encrypt` value it
  refuses; exit 2 with the chain read's error when it finds no root). An update's lone
  `/Encrypt null` in the newest trailer, with its `/Root` reference, over an older trailer's
  non-null `/Encrypt` is an unencrypted document (#861; exit 3 before it), as the three
  engines open it; without that `/Root`, it is still exit 3. Likewise, an update without
  `/Encrypt`, with its `/Root` reference, over an older non-null `/Encrypt`, whatever trailers
  lie between, is an unencrypted document (#869, the owner's ruling, option 1; exit 3 before
  it, unless a lone null between decided); without that `/Root`, it is still exit 3. A newest
  `/Encrypt 9 0 R` over an older `/Encrypt null` is still exit 3, and so is a duplicate
  `/Encrypt` key whose last entry is a value in the trailer that decides. An indirect
  `/Encrypt` is not resolved: any reference counts as present (exit 3), even one to a free
  object, which the three engines open as unencrypted. Refusing is the safer answer until
  encryption is read (M1, PLAN §8).
- **Hybrid files** (§7.5.8.4: a classic table whose trailer has `/XRefStm`). The stream's
  entries come after the table's and before `/Prev`'s, so a table entry wins (#575;
  specs/core/xref.md, Hybrid files). An `/XRefStm` that isn't a readable unfiltered stream is
  ignored, and the table is read alone, as before #575; until ADR 0049 task 3 decodes filtered
  streams on the engine's path, that is most hybrid files, whose objects listed only in the
  stream resolve to null.

`--password` is accepted and ignored for unencrypted files.

Reading FILE (#77), in order:
1. `stat` the path (following symlinks). Anything but a regular file (FIFO, socket, character
   or block device, directory) is refused: `cannot read "FILE": not a regular file`. A size above
   `Limits::max_file_size` is refused: `limit exceeded: file size`. Neither case opens the file.
2. Open it with `O_NONBLOCK`, so if the path was swapped for a FIFO after step 1 the open
   still returns at once; on Linux also `O_NOCTTY`, so a swapped-in terminal never becomes the
   controlling terminal (`jpdf_fsio::open_nonblocking`, specs/tooling/fsio.md, which lists the
   values per target). Other targets (mips, sparc, … use different values) open with plain
   flags and rely on step 1 alone. Step 1's checks run again on the opened
   file (`fstat`).
3. **The supply loop** (ADR 0045 point 11 and task 9; specs/core/supply-loop.md;
   `tools/jpdf-cli/src/supply.rs`, #1260). The CLI declares the file's length, the size step 2's
   `fstat` read, to an empty store (`FileBytes::new`) and runs the open on it. Each
   `NeedData` is answered by reading the byte ranges of the chunks it names (`chunk_span`:
   64 KiB each, the last one shorter) from the opened file, each with one seek and one
   `read_exact` into a 64 KiB stack buffer, and supplying each to the store, which copies it,
   charged through `jpdf-mem`; then the open runs again. Nothing else of the file is read: a
   region that neither a read of the open nor the read-ahead (step 4) reaches, such as a
   comment after the header or an object nothing references, is never read or held (while
   the floor is the whole file, step 4, the read-ahead reaches every chunk).
4. **Read-ahead.** Each run starts the open over (until ADR 0045 tasks 11 and 12, #1161 and
   #1162, give the rebuild scan and the page tree walk commit points), so answering one chunk
   at a time would make a read of the whole file, the rebuild scan's, quadratic in the chunk
   count. Each answer therefore supplies the chunks named, then the chunks not held after the
   last one named, in ascending order, then those from chunk 0, until it has supplied
   `max(chunks named, chunks held before it, floor − chunks held before it)` or every chunk is
   held. So the first answer brings the store to the floor or the whole file, each answer at
   least doubles the chunks held or holds every chunk, and an open of a non-empty file takes at most
   `1 + ceil(log2(ceil(chunk count / floor)))` answers for a positive floor (1 when the file
   has at most `floor` chunks), each followed by one rerun; an empty file has no chunk, so its
   one run reads nothing and it takes no answer. The bound is on
   the reruns, not on the bytes read: the read-ahead reads chunks the open may never need, and
   every chunk is read at most once.
   **The floor is the whole file** (`READ_AHEAD_FLOOR` = `usize::MAX` chunks) until the open
   can resume: for a non-empty file the first run stops at once at the `startxref` window, the
   answer supplies every chunk, and the second run is the open with every chunk held, unless
   the answer fails (a copy the memory cap refuses, an I/O error), which ends the open with
   that error and no second run. So
   `info` reads the whole file, once, and costs what it did before #1260. ADR 0045 point 11
   lets a small file be supplied whole; supplying every file whole, up to `max_file_size`, is
   an interim choice past that, which the measurements below support, until #1435 lowers the
   floor. The unit tests run the doubling at floors of 1 and 8 chunks.
   **Why** (#1260, measured with `cargo xtask limits` on the Mac mini, macOS 26.5.1, against
   main 2f1719bd on the same machine, whose 15 cases all pass at 64 and 500 MiB): a rerun
   after the open has parsed large objects costs that parse's time again, and libmalloc keeps
   the memory each earlier run freed, which the macOS footprint counts. Counted peaks against
   main's, in every run below: at most 0.44 MB above (the per-chunk copies; the last item gives
   the whole-file floor's per size), except `memory-cap`'s (about 0.99 MB above, last
   item) and those of cases whose unread chunks were never held, which fell: `re-resolve` by
   67 MB under doubling at 64 MiB, and under the 64 MiB floor at 500 MiB `xref-entries`,
   `many-small` and `re-resolve` by 457, 390 and 256 MB.
   - Doubling alone (floor 1, about 11 answers for 1024 chunks), at 64 MiB: 7 of 15 cases
     `over_footprint` (`many-small` 1539 MB against main's 739 MB, `cache-history` 1001 MB
     against 331 MB), times 1.5 to 3.5 times main's (`cache-history` 2230 ms against 647 ms).
   - Growth factors of 4, 8 and 16 per answer instead of 2, at 64 MiB: 3, 2 and 2 cases
     `over_footprint` (`stacked-prev` and `cache-history` in each).
   - Every chunk at the first answer, at 64 MiB: every case passes, footprints and times as
     main's.
   - A floor of 64 MiB (1024 chunks) with doubling above it, at 500 MiB: `cache-history`
     `over_ceiling` (2324 MB, past 2 GiB − 64 MiB; main 1259 MB), and `max-per-object`,
     `rebuild-strings` and `rebuild-used` `over_footprint` (1739, 1526 and 1526 MB against
     main's 1349, 1053 and 1053 MB); times up to 2.4 times main's (`cache-history` 7667 ms
     against 3177 ms).
   - The whole file at the first answer (this floor), at 64 and 500 MiB: every case passes,
     times within 10 % of main's, footprints within 1 % of main's (`cache-history` at 500 MiB
     20 % below), every counted peak but `memory-cap`'s 28 to 49 KB above main's at 64 MiB
     (246 KB for `re-resolve`, whose generator pads it to `max(target, 320 MiB)`: 320 MiB at `--mib 64`) and 374 to 385 KB at 500: each chunk is now an allocation of its own (`FileBytes::supply`'s copy and its
     `Arc`) where `from_vec`'s chunks shared one buffer, and the first `NeedData` adds the read
     log. `memory-cap`'s counted peak rose from about 2 KB to about 0.99 MB (994 632 bytes at
     64 MiB, 985 737 at 500), under its baseline's tolerance (`B + B / 10 + 1 MiB`): chunks are
     supplied until a copy would pass the 1 MiB soft cap, where main refused the whole file's
     buffer at once.

   Lowering the floor waits for #1161 and #1162 (#1435), measured the same way at both sizes.
5. **I/O errors.** A chunk read that meets the end of the file first (the file shrank after
   step 2) is `cannot read "FILE": the file shrank while it was read`, exit 2; any other I/O
   error of a seek or a read is `cannot read "FILE": <io error>`, exit 2. An interrupted read
   is retried (`read_exact`). A file that grew after step 2 is read at the length declared:
   the bytes past it are never read. A supply the store refuses for memory is
   `limit exceeded: memory`; one it refuses for anything else can't happen (the span is the
   store's own and the chunk not held) and would be `cannot read "FILE": <its text>`.

Reading from a pipe (`/dev/stdin`, `<(…)`) is therefore refused with exit 2; CONTRACT §1 always
passes a regular file path.

The engine never touches the file system; only the CLI does.

**Environment** (memory; specs/core/allocator.md, ADR 0017 task 7, #516). jpdf-cli's global
allocator is `jpdf_alloc::CappedAlloc` at the hard cap `H` = 1536 MiB. Before any argument is
read:
- `JPDF_MEM_CAP_MIB=<MiB>` lowers the cap: ASCII digits naming at least 129 MiB; a value above
  1536 is 1536 (never raised). Anything else is a usage error (exit 2, below), before the
  arguments or the file are read.
- `JPDF_MEM_REPORT=1` writes one more stderr line after the run, whatever its result:
  `jpdf-cli: memory: peak <P> bytes, cap <C> bytes`, plus `, VmPeak <K> kB` on Linux
  (`, VmPeak unknown` if `/proc/self/status` has none). Unset is off; any other value is a
  usage error. This is the one case where a failing run prints two stderr lines.

## Persistence
No output files. Nothing to persist.

## Undo
Not applicable (read-only).

## Errors
| condition | exit | stderr |
|---|---|---|
| bad arguments | 2 | `jpdf-cli: <reason>` |
| FILE missing/unreadable | 2 | `jpdf-cli: cannot read "FILE": <io error>` |
| FILE not a regular file (FIFO, device, directory, socket) | 2 | `jpdf-cli: cannot read "FILE": not a regular file` |
| FILE larger than `max_file_size` | 2 | `jpdf-cli: limit exceeded: file size` |
| FILE shorter than its size at open (it shrank while it was read) | 2 | `jpdf-cli: cannot read "FILE": the file shrank while it was read` |
| malformed file (no `startxref`, bad xref, … that the rebuild can't repair; object header mismatch, overlapping objects, bad page tree, …) | 2 | `jpdf-cli: malformed PDF: <what>[ at byte <offset>]` (offset when the lexer knows it) |
| a limit exceeded | 2 | `jpdf-cli: limit exceeded: <which>` |
| `JPDF_MEM_CAP_MIB` malformed or below 129 | 2 | `jpdf-cli: JPDF_MEM_CAP_MIB: expected a whole number of MiB, at least 129` |
| `JPDF_MEM_REPORT` set to anything but `1` | 2 | `jpdf-cli: JPDF_MEM_REPORT: expected 1` |
| unsupported structure (xref stream, a non-null `/Encrypt` or a duplicate `/Encrypt` key in the trailer that decides, read without an earlier error: the newest, or an older one when the newest decides nothing (Behavior); nested page tree) | 3 | `jpdf-cli: not implemented: <what>` |
| any non-`info` command | 3 | `jpdf-cli: not implemented: <command>` |

Every failure prints exactly one line (#557), followed by the memory report only when
`JPDF_MEM_REPORT=1` asks for it (Environment). A message shows user text (a path, an unknown
command, flag or extra argument) quoted the way Rust's debug formatting (`{:?}`) shows it: `"`, `\`, line
breaks, other control characters and bytes that are not UTF-8 come out escaped (`\n`, `\r`,
`\u{2028}`, `\xFF`). The line writer then escapes, char by char, whatever `char::escape_debug`
escapes and is still left in the message, except `"`, `'` and `\` (line breaks, other control
characters, U+2028/U+2029, format characters such as U+202E), so an OS error text or a message
that forgets the quoting can't print a second line or a terminal escape sequence. No message
shows a flag's value (passwords included): a value given as its own argument is never echoed,
and a `--name=value` argument is named only up to its first `=` (only the name is formatted,
so the value is never copied, and the name keeps its `{:?}` escapes: `"--bad\xFF=…"` for a
byte that is not UTF-8 on Unix, `"--bad\u{d800}=…"` for an unpaired surrogate on Windows (the
UTF-16 units before the `=`, rebuilt as an `OsString`), `"--bad\"=…"` for a `"` right before
the `=`; on other targets a sequence that is not UTF-8 shows as U+FFFD; in the unknown-flag and the
not-valid-UTF-8 messages, and in the unknown-command message when it comes before the command:
`unknown command "--password=…"`). Other arguments are shown in full.

No other exit code is ever produced; panics are bugs (no `catch_unwind` that would hide them
from the judge).

## Limits
The nightly checks these at scale: `cargo xtask limits` (specs/tooling/limits.md, #25) builds seven
hostile files of about 500 MiB and runs `info` on each under the judge's 2 GiB `RLIMIT_AS` and 20 s
limit.

`jpdf_syntax::Limits` (re-exported by `jpdf-engine`), defaults. `Document::open` clamps the limits it
is given to these defaults, so a caller can only tighten them (specs/core/limits-ceiling.md):
- `max_file_size` 512 MiB (checked by the CLI from `stat` before opening and again on the
  opened file, and by the engine on the length the CLI declares). Boundary test: a write-only sparse
  file of exactly 512 MiB passes the size check (the open then fails with "Permission
  denied"); 512 MiB + 1 is refused with the limit error without being opened;
- `max_nesting_depth` 256 for arrays/dictionaries (stack-overflow guard);
- `max_objects_per_parse` 1 048 576 (2^20) objects produced while parsing one indirect object
  (memory bound for huge arrays/dictionaries; lowered from 2 000 000 by #109 for the memory
  model ADR 0017 retired; the lowered value stays, specs/core/memory-budget.md);
- `max_objects_per_job` 20 000 000 objects across all parses of the command's one job
  (ADR 0046 point 2: each command is one job, specs/core/job-tally.md; time bound: `[]` is 2 bytes
  but costs an allocation). This is the effective ceiling for very large documents: 1 M
  pages with > 20 objects per page dictionary exit 2 even though `max_pages` allows them.
  Scaling it with the page count is a follow-up;
- `max_string_bytes_per_parse` 32 MiB (64 MiB before #146, specs/core/memory-budget.md) of decoded string and name bytes per indirect object (memory
  bound; the reference look-ahead never decodes strings). Exact for every token kind (#113): a
  total of exactly the limit parses, one decoded byte more is refused. Each finished name, hex or
  literal string is checked as a whole, so a name's last byte and an odd hex string's implied
  trailing 0 count too (they used to slip past the in-loop checks, 1 byte per token). The in-loop
  checks stay: they are the memory bound, stopping a long token mid-scan at most one byte past
  the room. Boundary tests: `string_room_is_exact_for_every_token_kind`,
  `string_room_is_shared_and_exact_across_tokens`; `string_room_stops_the_scan_early` shows an
  over-long string, name or hex string fails after ≤ 16 lexed bytes, not at its end.
- `max_xref_entries` 2 097 152 (2^21) across all sections (lowered from 10 000 000 by #109
  and from 2^22 by #146 for the memory model ADR 0017 retired; the lowered value stays,
  specs/core/memory-budget.md);
- `max_xref_sections` 1 024 sections, so 1 023 `/Prev` hops (plus cycle detection on offsets);
- `max_pages` 1 000 000 kids;
- no overlapping indirect objects or xref sections: each parsed section's and resolved object's
  byte span is recorded, and one that starts inside, or extends over, an earlier one is
  malformed (exit 2). Objects in
  well-formed files never overlap (§7.3.10, §7.5.3); hostile files overlap them so that many
  references re-parse the same expensive bytes (e.g. 600 kids sharing one 2 M-entry body: 30 s
  before this check). Total object parsing is therefore about one pass over the file;
- lexing budget: at most `4 × file size + 1 MiB` bytes lexed per job
  (`lex_budget_factor`, `lex_budget_slack`), charged per byte inside the lexer (including
  reference look-ahead that is re-read), so it fails mid-scan. The limit is exact: the lexer
  checks the budget before each token and again before it returns one (and before the
  reference look-ahead answers), and before it returns a malformed-token error (`>x`, `<z`
  charge a byte after their last check), so no token, object or malformed-token error that
  the lexer reads is answered once a byte lexed for it went past the budget (the budget's error
  is the answer then; a resolve that lexes nothing, such as a free or missing object read as
  null, or a cached one, still answers after an earlier budget error;
  another limit error the lexer already hit, such as the string room, is returned as it is):
  a source that lexes `n` bytes parses with a budget of `n` and fails with `n - 1`, for every
  token kind (#556: `[`, `]`, `<<`, `>>`, a name's last byte or `#xx` and a string's closing
  `)` or `>` used to be charged after the last check, so a value or a trailer could be
  answered up to 3 bytes over). Legitimate files need ≤ 3×
  (integer arrays re-read look-ahead tokens; a test shows they fit in 3× with no slack).
  The reference look-ahead (`num gen R`, §7.3.10) is bounded (#113): it reads a generation token
  of at most 64 bytes and a third token of exactly `R`, and stops at either bound (it steps over
  at most that many bytes and peeks at one more).
  A generation fits `u16` (5 digits); 64 bytes leaves ample room for a sign and zero padding, so
  padded generations still read leniently. A longer generation token is deliberately not a
  reference. Inside an array, `[7 000…(65 bytes)…3 R]` is malformed (`R` is then an
  unexpected keyword); as a dictionary value (`<</K 7 000…3 R>>`) the long integer is read as
  the next key, which is malformed too (`dictionary key is not a name`); as the top-level value
  of an indirect object, `1 0 obj 7 000…(65 bytes)…3 R` resolves to the integer `7`: the
  look-ahead steps over the space and 64 bytes of the candidate generation, rewinds, and
  `resolve` takes the integer as the value, since `endobj` is not required and nothing parses
  past the value (`long_generation_token_in_every_position`, #556;
  with a 64-byte generation all three are the reference `7 3 R`). No real
  producer pads that far, and an unbounded look-ahead is the cost #113 removed. So a long token
  after an integer is lexed and classified once, as itself, not up to 3 times. Whitespace and
  comment runs, which the look-ahead also rewinds over, are scanned once too: the lexer
  remembers the last two runs it skipped (start and end), and a later skip from the same start
  jumps to the end (boundary tests `generation_token_length_boundary`,
  `reference_look_ahead_is_bounded`, `whitespace_and_comments_are_scanned_once`).
  Measured lexing speed ≈ 400 MB/s, so the worst case for a 512 MiB file is ≈ 5 s, under the
  20 s `info` limit. Hostile files can overlap objects or xref
  sections (an object hidden inside another's string, a `/Prev` pointing into the trailer's own
  string); without a global budget, resolving them rescans the same bytes and time grows
  quadratically.

Memory: the CLI holds the file as the store's 64 KiB chunks, each copied once from a stack
buffer and charged as it is supplied (Reading FILE; a refused copy ends the open with some
chunks held, never the file whole); xref entries are
packed into a sorted `Vec` of 12-byte records (newest entry per object number); the stored
trailer keeps one usable `/Root`, from the newest trailer only (ADR 0039 point 3), and one usable `/Size`, from the newest trailer in the `/Prev` chain that has one (#78; at most 2 entries, since #109); the
page-tree walk keeps at most one uncached parsed object alive. Since #107 the resolve cache
(specs/core/resolve-cache.md) keeps every resolved object that fits
`max_retained_bytes_per_document`, so the catalog, `/Pages` and the kid dictionaries can stay
alive for the whole walk, within that budget. The process's memory is capped at the allocator and
measured, not modelled (specs/core/memory-budget.md, ADR 0017).
Measured before #109 lowered the defaults (Linux, release, real `ulimit -v 2097152` as in the
judge): every adversarial file
from review — 512 MiB with 10 M xref entries and four maximal objects, 500 MiB nested
strings, overlapping objects/sections, 600 kids sharing one 2 M-object body — finishes with
exit 0 or 2 in ≤ 3.4 s (1 000 `/Prev` sections over one 2 M-name trailer: 36 s before
section spans were checked; 127 dense non-overlapping kids: 9.9 s before the per-document
object budget). macOS peak footprint for the worst one: 1.31 GB.
Long number tokens (#113; macOS, release, `/usr/bin/time`, 2026-11-21, before → after the
bounded look-ahead): a 534 MB `[1 1 000…0]` 5.9 s → 2.4 s; `[1 1 1.000…1]` of the same size
4.6 s → 1.75 s; eight 63 MiB zero-integers in one array 5.3 s → 2.4 s. Audit 0002 had
measured 6.84 s for the first one.

All input-derived arithmetic is checked, and `clippy::arithmetic_side_effects` is denied in
the root `Cargo.toml`'s `[workspace.lints.clippy]` (#105), which every root workspace member
inherits (the judge's policy check requires `[lints] workspace = true` in each), so any
arithmetic the lint flags, in any target of any member (libraries, binaries, unit and
integration tests, `xtask`, the tools), fails CI's
`cargo clippy --workspace --all-targets --locked -- -D warnings` (not `cargo build`). The
lint skips what it can evaluate as a constant (`NOW - 60`) and some non-constant
expressions (`300 + i` over `0..9` in `xtask/tests/next_session.rs` passes it). The crate roots
of `jpdf-syntax`, `jpdf-cos`, `jpdf-engine` and `jpdf-cli` also keep their own `#![deny]`
from #77. The fuzz project (`fuzz/`) is its own
workspace and is not covered. Integers are exactly `i64::MIN..=i64::MAX` (§7.3.3 leaves the range
to the implementation; Annex C recommends at least 32 bits); one past either end is malformed
(boundary test `integer_range_boundaries`). Number tokens are never copied: reals are parsed
in place from the input slice, so a 290 M-digit real costs no memory beyond the file (it
used to allocate a copy the size of the token, outside every budget). Its bytes are charged
to the lexing budget like any other token. Malformed `/Prev` values (§7.5.5) are matched by
reference and rejected without cloning (a huge `/Prev` array used to be deep-copied first).
Work is linear in file size: the lexing budget bounds total lexing to 4× the file.

## Security
Self-check (#77):
- Arithmetic: the lint above makes the arithmetic it flags a CI clippy error in every
  workspace member;
  integer accumulation uses `checked_mul`/`checked_add`/`checked_sub`, octal escapes are at
  most three digits (≤ 0o777, saturating ops that never saturate).
- What broken implementation still passes? A CLI that opens before checking the size fails
  `oversized_file_is_rejected_before_opening` (write-only file: "Permission denied" instead of
  the limit); as root only that ordering half is skipped, the limit message is still checked.
  A CLI that blocks on FIFOs fails `fifo_and_devices_exit_2_without_blocking` (20 s timeout).
  A wrong `O_NONBLOCK` value, a `check_metadata` that accepts an opened FIFO, or
  `jpdf_fsio::OPEN_FLAGS` `None` where `OPEN_FLAGS_KNOWN` is `true` (macOS and the listed
  Linux architectures) fails `open_never_blocks_on_a_fifo` (Linux in CI; macOS locally, because the macOS CI job runs no
  Rust tests). An `i64::MIN` regression fails `integer_range_boundaries`.
  The supply loop (#1260): an answer without its read-ahead fails
  `each_answer_at_least_doubles_the_chunks_held` (40 and 64 chunks take one answer per
  chunk) and `unread_chunks_are_never_read` (chunk 1 is read ahead); one without the floor
  fails both (the real floor's cases take more than one answer) and
  `the_read_ahead_wraps_and_skips_held_chunks` (floor 5), as does one without the doubling; a
  read-ahead that supplies a held chunk fails all three (the store refuses it, `chunk already
  supplied`); one that doesn't wrap to chunk 0 fails the last three too (hand mutants, #1260);
  reading chunks the open didn't ask for below the floor fails `unread_chunks_are_never_read`; an early end shown as the
  I/O error's text fails `a_file_that_shrank_is_cannot_read`; a read that gives up on an
  interrupted call fails `an_interrupted_read_is_retried_and_another_error_is_cannot_read`; a
  chunk read without its memory checkpoint fails `reading_checkpoints_every_chunk`.
  One stderr line (#557): showing the path or the unknown flag with `{}` instead of `{:?}`
  (the missing-file, not-a-regular-file or unknown-flag message) fails
  `user_text_with_a_line_break_stays_on_one_line` (LF, CR and U+2028 in each); a line writer
  that skips the escaping, or misses control characters or U+2028/U+2029, fails
  `report_escapes_line_breaks_and_control_characters`. Showing a `--name=value` argument in
  full in the unknown-flag, the not-valid-UTF-8 or the unknown-command message fails
  `a_flag_value_after_equals_is_never_shown`; so does dropping every trailing `"` of the name
  instead of its closing quote (a stray `\` before `=`, #738). On Windows, a lossy name (U+FFFD
  for an unpaired surrogate) fails `a_windows_flag_name_keeps_its_surrogate_escape`, which no CI
  runner builds or runs: #738 checked that it builds with
  `cargo check --tests --target x86_64-pc-windows-gnu`.
  String room (#113): dropping the whole-token check, or making it off by one either way,
  fails the two `string_room_*` tests (each token kind at the limit and one past; the strict
  version also fails the older room tests). Dropping the in-loop room checks (keeping only the
  whole-token one, so a hostile token is decoded in full first) fails
  `string_room_stops_the_scan_early`. An unbounded generation or `R` look-ahead fails
  `reference_look_ahead_is_bounded` (bytes lexed ≤ input + 68); a generation bound of 63 or 65
  fails `generation_token_length_boundary`, and a scan bound 40 bytes looser than the constant
  also fails the bytes-lexed test. Dropping the skip memo, or keeping only one entry, fails
  `whitespace_and_comments_are_scanned_once`. Still passing: an `R` bound of 2 instead of 1
  (equivalent: a 2-byte run is never `R`), and a scan bound up to 3 bytes looser than the
  constant (inside the bytes-lexed slack; the length-boundary test catches it). The look-ahead
  test counts lexed bytes, not classify passes; classifying happens only on a run the bounded
  scan returned, so it is ≤ 64 bytes.
  Still passing: deleting the `fstat` re-check call in `open_file` (a swap between `stat`
  and `open` is a race no test can stage deterministically; both halves it combines are tested
  on their own), and dropping the pre-open FIFO check (the non-blocking open + `fstat` give the
  same message).
- What the tests can't see: allocations. Nothing asserts that reals and `/Prev` are not
  copied (a counting global allocator is banned by CONSTITUTION 3); review covers it, and the
  adversarial memory harness (#25) is the long-term check. The 4 GiB sparse-file case is
  covered by the ordering test above instead of an RSS measurement.
- Lenient reads (#78). What broken implementation still passes? Taking `/Root` from an
  older trailer (the reading #78 added and ADR 0039 point 3 removed) fails
  `update_trailer_takes_only_size_from_older_trailers` (its first, third, fourth and fifth
  cases),
  `update_trailer_without_root_is_refused` and `root_comes_from_the_newest_trailer_only`;
  taking `/Size` from the oldest trailer instead of the newest fails the first of them; `<=` instead of `<` at the end-of-file offset fails both offset tests
  (offset `len`); treating any `/Type` name, or any `N G obj` without the dictionary check, as
  a stream fails the startxref tests; inferring every untyped kid as a page fails the kid test's
  untyped `/Kids` cases (each checked by a hand mutant before review). Still passing: an
  untyped kid whose `/Kids` is any non-null value is an intermediate node (`/Kids 5` too, which is
  then reported as `nested page trees`, exit 3, rather than malformed); the stricter answer
  would need the nested-tree walk, which doesn't exist yet.
  #555: each of these fails a test (checked by hand mutants before review): dropping the
  catalog-is-root or the kid-is-catalog check; following a reference a second time; reading
  an indirect value as missing, or as a non-null value without resolving it; treating
  `/Kids null` behind a reference as present; resolving an indirect `/Kids` without
  `max_pages`; inferring every untyped kid as a node; resolving a typed kid's `/Kids` too.
  Still passing: the "one uncached object at a time" order, which no test observes (review
  covers it).
  #558: these fail a test (checked by hand mutants before review): `Dict::get` returning a
  lone null (the code before #558: `get_reads_a_null_value_as_no_entry`,
  `null_trailer_values_are_no_entry`, `null_values_in_update_trailers`); skipping every null
  and returning the first non-null value (round 1's rule, which accepted duplicates refused
  before, S3.1: the unit test, `null_first_duplicate_reads_as_before`,
  `null_values_in_update_trailers` and `only_an_xref_stream_object_at_prev_is_unsupported`);
  returning `None` whenever the first entry is null, even with a duplicate after it (the unit
  test, `null_trailer_values_are_no_entry`'s duplicate rows,
  `null_values_in_update_trailers`); `None` when every entry for the key is null (round 3's
  rule, cc49b4b; the unit test and the two all-null rows of
  `null_trailer_values_are_no_entry`, R5.2). The change adds no arithmetic and no allocation:
  `get` is one linear scan over the entries, as before. #976 replaced the first-entry rule
  these mutants were judged against with the last entry (P22): its tests are
  `get_reads_the_last_entry_and_a_null_as_no_entry` (which replaces
  `get_reads_a_null_value_as_no_entry`), `get_answers_the_last_entry_for_every_short_sequence`
  and `a_duplicate_key_reads_as_its_last_entry` (which replaces
  `null_first_duplicate_reads_as_before`), and the engine tables of
  specs/core/repeated-keys.md. Under that rule round 3's answer holds again (a last null is no
  entry), and its opposite, answering the null for an all-null duplicate as #558's merged code
  did, fails `get_reads_the_last_entry_and_a_null_as_no_entry`,
  `get_answers_the_last_entry_for_every_short_sequence`, the two all-null rows of
  `null_trailer_values_are_no_entry`, `a_newer_null_encrypt_decides_in_the_scan`,
  `newest_trailer_with_encrypt_decides` and `trailer_encrypt_reading_matches_the_engine_table`
  (a hand mutant, #741). The `/Root` reads of the stored trailer (crates/jpdf-cos/src/lib.rs,
  fuzz/fuzz_targets/syntax_resolve.rs) see no null, since `fill_from` keeps none. Before #976,
  the other callers of `Dict::get` (the catalog's `/Pages`, a page tree node's `/Kids` and
  `/Type`, the xref-stream check's `/Type`) answered as before #558, for a lone null since
  none of them accepts a null, and for a null-first duplicate since the first entry then won;
  `null_first_duplicate_reads_as_before` had one null-first row per caller (now
  `a_duplicate_key_reads_as_its_last_entry`, with both orders), and the `/Prev`-offset
  classification had one in `only_an_xref_stream_object_at_prev_is_unsupported`.
  #861: what an update's `/Encrypt null` lets through is what the three reference engines
  read too: the older revisions' objects as they are written, so an older revision that a
  producer did encrypt reads as ciphertext, never as decrypted text, and no password is asked.
  Nothing is decrypted and no key is derived, so no secret is involved (ADR 0022 point 3).
  #869 lets through the same for an update without `/Encrypt`, read the same way by the three
  engines, and its mutants fail a test too (checked by hand): never deciding on a missing key
  (the code before #869) fails `newest_trailer_with_encrypt_decides`,
  `encrypt_comes_from_the_newest_trailer`, `null_values_in_update_trailers` and the engine
  table; deciding on a missing key without the `/Root` check fails all four; reporting
  `EncryptNullOverOlder` for it, or no tolerance, fails `encrypt_comes_from_the_newest_trailer`
  and `each_tolerance_sets_exactly_its_kind`. Only the newest trailer can decide: with its one
  `/Root` reference it always ends the choice (a value is selected or refused, no value
  decides), so no older trailer meets the `/Root` check.
  These fail a test (hand mutants, run again after #869): never setting the decision (the
  code before #861) and checking every trailer again after it
  (`newest_trailer_with_encrypt_decides`, `null_values_in_update_trailers` and the engine
  table); counting the keys that start with `Encrypt` (`encrypt_comes_from_the_newest_trailer`,
  its `/EncryptX` rows); deciding without the `/Root` check and deciding on the first `/Root`
  entry of a duplicate key (`newest_trailer_with_encrypt_decides`,
  `encrypt_comes_from_the_newest_trailer` and `trailer_encrypt_reading_matches_the_engine_table`;
  the first also `null_values_in_update_trailers`); taking `/Root 0 0 R` as a reference (the
  code before #871) fails `newest_trailer_with_encrypt_decides`,
  `a_root_to_object_zero_decides_nothing` (the rebuild scan's) and the engine table, and no
  other test in the workspace. Since #869 the decision has no key gate and
  no older trailer can decide (above), so the #861 mutants "treating any trailer as having the
  key" and "deciding in an older trailer" no longer exist as distinct code. The check adds no
  allocation and at most three linear scans over a trailer's entries (the key count, its value,
  `/Root`); the older sections are still parsed, so every limit and the overlap check apply to
  them as before (after a deciding null and after a deciding missing key: the section and entry
  limits at 2 and 1, and an overlapping older section, in `newest_trailer_with_encrypt_decides`).
  The engine table: crates/jpdf-syntax/tests/engines/encrypt_trailers.py writes
  `encrypt_trailers.tsv` beside it (qpdf 12.4.2, mutool 1.28.6, pdfinfo 26.11.0, run on
  2026-12-05, and again on 2026-12-10 for #871's three `/Root` shapes, with every earlier row
  unchanged). Its classifiers match each engine's own lines, an authentication error or a
  document opened encrypted with the empty password, and the script stops unless they read
  three control files right (a plain file, one no password opens, one encrypted with the
  empty user password), both in a directory named after the diagnostic lines and in one whose
  path is over 255 bytes long. mutool runs from the file's directory with its base name, since
  mutool 1.28.6 cuts its diagnostic line at 255 bytes (S5.1 of PR #870). One row per file:
  two-revision files for each pair of 14 `/Encrypt` shapes (absent, a lone null, a reference
  to a `/Standard` dictionary no password opens, a reference to a missing object, a boolean,
  an integer, a real, a string, a name, an array, a dictionary, and three duplicate-key
  forms) in the older trailer and the update, times 16 shapes of the update's `/Root` (the
  catalog reference `1 0 R`, absent, null, the key twice in each order, a second reference
  `2 0 R`, the catalog as a direct dictionary, a boolean, an integer, a real, a string, a
  name and an array, and since #871 three references no engine resolves to the catalog:
  `0 0 R`, `99 0 R` to a missing object and `1 1 R` with a generation object 1 doesn't have),
  3136 files; and three-revision files with a middle update (its own `/Root` reference) for
  the first three shapes in each trailer, times the 16 `/Root` shapes, 432 files.
  `trailer_encrypt_reading_matches_the_engine_table` (crates/jpdf-syntax/tests/encrypt_trailers.rs)
  builds the same files (the table's `fnv` column, FNV-1a of the file, ties them), checks
  that the table holds exactly the expected set of combinations, once each, and checks the reader against the table: no file it
  opens is read as encrypted by any engine, and every file it refuses is exit 3. Two
  revisions with the update's `/Root 1 0 R`: it opens every file all three engines
  open unencrypted and no other, except the refusals listed in the test, each with its
  reason (an update whose `/Encrypt` is
  a reference to a missing object, not resolved, above; until #976, an update with
  `/Encrypt null /Encrypt null` or `/Encrypt 9 0 R /Encrypt null`, where the engines keep the
  last entry and the reader kept the first). Every row with a duplicate `/Encrypt` or `/Root`
  key reads, in each engine and in jpdf, as the row with its last entry alone (#976), so the
  groups below go by the `/Root` that lookup reads: `/Root null /Root 1 0 R` is in the
  `/Root 1 0 R` group, and `/Root 1 0 R /Root null` in the null one. Two revisions with any
  other `/Root`: with an older real `/Encrypt` and the update's lone null, the engines split
  (or, for `2 0 R`, all three fail). Three revisions with the newest `/Root 1 0 R`: it opens exactly the
  files all three engines open unencrypted (four of them were refused before #869). Every other row
  is pinned too (S5.3 of PR #870), in two and three revisions: with the newest `/Root 2 0 R` (one
  reference, which no engine opens: `x x x`, or `e e e` for an `/Encrypt 9 0 R` there, alone
  or after a null), `/Root 99 0 R` or `/Root 1 1 R` (#871: no engine reads these as encrypted
  either, but for that same `e e e`), the reader answers as for the same row with
  `/Root 1 0 R`; with any other newest `/Root`, `0 0 R` included (pdfinfo reads an older
  `/Encrypt 9 0 R` there, `x x e`, so a reader that took it as a reference fails the first
  check), it opens a file exactly when no trailer has an `/Encrypt` value (no key, or a null
  last entry). When that newest `/Root` is not a reference at all, the reader keeps no
  `/Root` then (an older trailer's is not read, ADR 0039 point 3), so `info` exits 2 on it.
  It keeps `/Root 0 0 R`, `99 0 R` and `1 1 R` as they are, and `info` exits 2 on each of
  their opened files (the catalog is not a dictionary). The counts
  are pinned as a second check (112 and 344 in two revisions, 178 in three; 112, 216 and 134
  before #871's rows; 28, 72 and 124 before #976). Here "opens" is the cross-reference
  read, `XrefDocument::parse`: with `/Root 2 0 R`, the page tree node, `info` then exits 2 (no
  catalog `/Pages`).
  The xref-stream check parses one object at the section offset through the normal `Parser`, so
  every per-parse limit and the lexing budget apply to it, the bytes of its last token included:
  the lexer checks the budget before each token and before it returns a token or a
  malformed-token error (#556), and the section-offset classification still checks it once
  more, as a guard that no test observes (since #556 no input reaches it with the budget
  spent; #776), before any answer (the stream, a header mismatch, a dictionary that fails
  to parse, a first token that fails to lex, a keyword), so none of these answers is given with
  the budget spent; a limit error that the lexer or parser already returned (nesting depth,
  string bytes) comes back unchanged (`12 0 obj [` with depth 0 and a 12-byte budget, exactly
  the bytes up to `[`, is `nesting depth`; with the default depth it is the budget's error at
  the next byte; since #556 the lexer refuses the `[` itself with an 11-byte budget). It adds
  no arithmetic. A look-ahead that maps every error to
  `expected 'xref'` (a limit too) fails the startxref unit test's nesting-depth case, and one
  that passes malformed errors through fails its truncated-input cases. The end-of-file comparison is between a
  `u32` widened to `usize` and the slice length, with no arithmetic.
- Residual: once opened, the descriptor is fixed, so a swap after the `fstat` changes nothing;
  a swap between `stat` and `open` opens non-blocking and the `fstat` check refuses it.

Input is hostile. No `unwrap`/`expect`/panicking index on input-derived data; recursion depth is
bounded; offsets from the file are bounds-checked; `/Prev` loops are detected. No PDF content is
executed. The CLI prints only the page count, never file content.

## Accessibility
Not applicable (headless tool). Messages are plain text on stderr.

## Platforms
Same on Linux and macOS. Not shipped in the apps.

## Performance
`info` on the smoke corpus must stay far below the judge's 20 s limit. It reads each chunk the
open asks for, and those the read-ahead adds, at most once (today every chunk, once: the
floor is the whole file), and runs the open at most `2 + ceil(log2(ceil(chunk count /
floor)))` times for a non-empty file, twice today (Reading FILE step 4), each run repeating the open up to its first missing
chunk; the walk resolves only the catalog, the page-tree root and its kids, plus, one hop each, the root's
indirect `/Kids`, a kid's indirect `/Type`, and an untyped kid's indirect `/Kids` (#555).
Each is resolved after the handle to the dictionary holding it is dropped, so the walk still
holds at most one uncached parsed object.

## Tests
- `tools/jpdf-cli/src/supply_tests.rs` (#1260, Reading FILE steps 3 to 5, over in-memory
  files that record each chunk read): `unread_chunks_are_never_read` (a 41-chunk file with its
  objects in chunk 0 and its table in chunk 40: floor 1 reads chunks 39, 40, 0 and 1 and the
  read log is 39, 40, 0; the real floor reads it whole in one answer),
  `the_read_ahead_floor_is_the_whole_file`, `each_answer_at_least_doubles_the_chunks_held` (files the
  rebuild scan reads whole, at floors 1, 8 and the real one: at most `1 + ceil(log2(ceil(chunks /
  floor)))` answers, every chunk read once, the answer `open_vec`'s),
  `the_read_ahead_wraps_and_skips_held_chunks`,
  `an_interrupted_read_is_retried_and_another_error_is_cannot_read`,
  `the_read_ahead_starts_after_an_interior_chunk`, `a_failed_seek_is_cannot_read`,
  `a_file_that_shrank_is_cannot_read` (cut by 1 byte, a chunk and all but 1 byte, and an end
  met in a read-ahead chunk), `no_read_passes_the_declared_length` (a file that grew, and one
  at its length, are read to exactly the declared length). The fixture can return short reads,
  so the I/O errors come first and after part of a chunk.
- `tools/jpdf-cli/tests/memory.rs` and the `mem.rs` unit tests: the Environment variables
  (specs/core/allocator.md, Tests).
- `tools/jpdf-cli/tests/cli.rs`: every contract command with valid flags exits 3; argument errors
  exit 2 with empty stdout; `info` on generated minimal PDFs prints the right count; empty,
  garbage and truncated files exit 2 or 3; an oversized (sparse, write-only) file is refused
  before opening, with the exact-boundary case; a FIFO, a directory, `/dev/null` and `/dev/zero`
  exit 2 at once with "not a regular file"; a missing file, an unknown flag and a directory
  whose name holds LF, CR or U+2028 each print exactly one stderr line with the text quoted
  and escaped (#557); `--password=<marker>` (and the other password flags, and a non-UTF-8
  value after `=`, `--p12=` and `--out=`, and `--password=`, `--p12-password=` and a non-UTF-8 `--password=`
  value before the command) never shows the
  marker, which holds a second `=`, on stderr; a byte that is not UTF-8 before the `=` stays
  `\xFF`, and a `"` before it stays `\"` after the command and before it (#738); a missing
  path with a `0xFF` byte and an LF shows them as `\xFF` and `\n` on one line. Tests remove their FIFO, directory and sparse files.
- `tools/jpdf-cli/tests/dependency_gate.rs`: the #146 phase gate on the resolved dependency
  graph (only parse-only crates; specs/tooling/cli-dependency-gate.md, #154).
- `tools/jpdf-cli/src/main.rs` unit tests: the non-blocking open (`jpdf-fsio`, which has its
  own FIFO test) returns at once on a FIFO and the opened-file check refuses it; the stderr line escapes every C0 and C1
  control character, DEL, U+2028, U+2029, U+202E and U+200B and leaves other text (non-ASCII,
  quotes, backslashes) as it is (#557); the not-a-regular-file message shows a `0xFF` byte of
  the path as `\xFF`.
- `crates/jpdf-syntax/src/boundary_tests.rs` (#556): the lexing budget at `n` and `n - 1` for
  sources that end on each token kind (`[]`, `<<>>`, `/A#41`, `/AB`, `(x)`, `<41>`, `<4>`, `[1]`,
  `7 `, `7 0 `, `7 0 R`, `<</K []>>`, each with its byte count pinned), the string-then-end case
  `(xx)`, the lexer errors `>x` and `<z` (malformed at their budget, the budget's error one byte
  under), and through `XrefDocument` the trailer parse and `resolve` at their exact budgets; the
  65-byte generation token in an array, a dictionary value and an indirect object's top level,
  with the 64-byte near miss. Dropping the check before `next_token` returns fails the first two;
  dropping the one before the reference look-ahead rewinds fails the `7 0 ` case; dropping the one
  before a malformed-token error fails the `>x`/`<z` test and
  `malformed_startxref_token_after_a_spent_budget_is_the_budget_error` (`startxref\n>`,
  `startxref\n(` and `startxref\n<`, read by the lexer alone); an opening `[` or `<<` returned
  unchecked fails `opening_delimiter_tokens_are_checked` (`next_token` at 1 and 0, 2 and 1 bytes,
  `<<` also with input after it, spaced, compact and before a comment). The `XrefDocument` byte
  counts are pinned (85 after the trailer, 119 after `resolve`). The xref section-offset test pins
  the 11-byte `12 0 obj [` case as the budget's error, and `12 0 obj /AB`, `/ABC`, `(ABC)` and
  `(A\101C)` with 1 byte of string room at a 13-byte budget (both limits spent; the last three
  stop in the scan loop's room check) as the room's error: another limit error is returned as it
  is. `resolves_that_lex_nothing_answer_after_a_budget_error`: after a budget error, a cached, a
  missing and a free reference still resolve (the cached value, null, null) and charge nothing.
- `crates/jpdf-syntax/src/lexer.rs` unit tests: `i64` range boundaries, every real shape
  (`5.`, `.5`, `+.5`, `-3.`, `-0.`), 1 MB-digit reals, non-numbers, octal and hex escapes;
  string room at the limit and one past for names (with `#xx`), even and odd hex strings and
  literal strings (escape or EOL last), shared across tokens; the generation-token length
  boundary (64 bytes is a reference, 65 is not, with the exact error); a 100 001-byte integer,
  real or keyword after `1 1` lexes in one pass plus at most 68 bytes; 100 000-byte whitespace
  and comment runs between integers, or inside `num gen R`, lex in one pass plus 8 bytes (#113).
- `crates/jpdf-engine/tests/open.rs`: page counts for 0/1/3/50 pages, `/Prev` updates, `/Prev`
  loops, lenient `/Count`, deep nesting, overflow numbers, unsupported structures, file-size and
  page limits, objects nested in strings and kids sharing one body (overlap
  rejection, then the rebuild a missed entry starts, #999),
  overlapping `/Prev` sections (rejected), per-document object budget, out-of-range xref offsets
  (`out_of_range_xref_offset_starts_the_rebuild`, #999).
  The lenient reads of #78, each with its near miss: `update_trailer_without_root_uses_the_older_root`
  (no usable `/Root` anywhere stays malformed), `kid_without_type_is_inferred_from_its_shape` (a
  wrong `/Type` name stays malformed), `xref_offset_past_end_of_file_starts_the_rebuild` (#999,
  which removed #78's reading as free: offsets `len`, `len + 1`, `u32::MAX` and `len - 1` start
  the rebuild, which finds the page),
  `startxref_at_a_non_xref_object_is_malformed` (an `/XRef` stream object stays unsupported),
  #555's page tree checks: `indirect_kids_array_is_resolved` (the issue's file, an empty and a
  duplicate array, a non-reference kid, four values that are not an array, one of them a
  reference to the array, a missing object, and `max_pages` at the limit and one past),
  `indirect_kid_entries_are_resolved` (an indirect `/Page`, `/Pages` and `/Foo`, an indirect
  `/Page` next to `/Kids`, a string, null, a reference and a missing object as `/Type`, each
  with and without `/Kids`, an untyped kid's indirect `/Kids`: null, missing, an array, an
  integer, and a `/Kids` reference to an object that doesn't parse, which fails only the
  untyped kid, since a typed kid's `/Kids` is never resolved),
  `catalog_and_page_tree_root_are_checked` (the issue's first two files, a catalog that is its
  own root with a kid, a typed catalog as a later kid, seven roots that all open, among them
  `/Page`, the issue's third file, `/Catalog`, `/Foo`, a string and an indirect `/Type`, an
  untyped and a `/Foo` catalog), `untyped_kid_without_kids_counts_as_a_page` (AC.5's `<< >>` and
  `<< /Subtype /Link >>`),
  `hybrid_file_is_read_through_its_table` (`/XRefStm` points at a real cross-reference stream
  that marks object 3 free and lists object 4 as compressed in a real object stream, in two
  fixtures: with both pages in use in the table, the object stream holds an intermediate
  `/Pages` node as object 4, so an override would lose page 3 or report nested page trees, and
  the count is 2; with object 4's table record a complete free record, the object stream holds
  a complete page as object 4, so filling the free slot would count 2 pages, and the kid stays
  null).
- `crates/jpdf-syntax/src/xref.rs` unit tests for #78: `update_trailer_takes_missing_entries_from_older_trailers`
  (five old/new trailer pairs, the kept entries, their order and exact capacity),
  `only_an_xref_stream_object_at_startxref_is_unsupported` and `..._at_prev_is_unsupported`
  (one `/XRef` dictionary against thirteen near misses: another `/Type`, a string `XRef`, another
  key, an array, `12 0 R`, a non-integer generation, a keyword, a lone integer, a bare
  dictionary, and four that fail to lex or parse: a truncated dictionary, an unterminated
  string after the integer and as the first token, a non-name key; the `/Prev` test repeats
  the two unterminated strings, and one after leading whitespace, at offsets 9 and 19, each
  answer naming the section offset; plus limit
  cases that stay limit errors: nesting depth in the dictionary, string bytes in the first,
  second and third token),
  `section_offset_look_ahead_is_inside_the_lexing_budget` (seven outcomes, each at the exact
  number of bytes it lexes and one byte under it: the stream at 28, a header mismatch at 9, a
  dictionary that fails to parse at 22, a non-dictionary object at 22, a keyword at 6, a first
  token that fails to lex (a lone `>`) at 3, a token after the integer that fails to lex
  (`12 0 >`) at 8), `offset_at_end_of_file_reads_as_free` (the same
  offset boundary at the xref layer).
- #559 (tests that kill named one-line mutants): `crates/jpdf-syntax/src/boundary_tests.rs`
  `dict_get_returns_the_last_duplicate_key` (the first before #976), `dictionary_keys_are_charged_to_the_string_room`
  (two keys of 4 bytes fit a room of 4, a fifth key byte in either key does not; a repeated key
  is charged again: `A`, `B`, `B` fit a room of 3 and a `C` after them does not, #750),
  `lexing_budget_stops_whitespace_and_comment_runs_mid_scan` (a 1 000-byte run of each Table 1 white-space byte (#750) and a comment
  stop after exactly 10 and 11 lexed bytes at budgets of 9 and 10; a 10-byte input whose run of
  each kind comes before a name parses at 10 and fails at 9, a boundary the name's checks set), `literal_string_escape_table` (Table 3's `\n`, `\r`, `\t`,
  `\b`, `\f`, `\(`, `\)`, `\\` and one octal escape, three unknown escapes (`\q`, `\8`, `\9`), and the continuation after
  LF, CR and CR LF), `character_classes_separate_tokens` (NUL, tab, LF, FF, CR and space
  separate integers; a comment ends at CR; `%` ends an integer and a name, and right after `/` leaves the empty name (#750), `(` a regular run),
  `reference_numbers_are_exact_at_their_type_edges` (`4294967295 65535 R` and `0 0 R` are
  references, as are `1 -0 R` and `1 -00 R`; `4294967296 0 R`, `1 65536 R` and `1 -1 R` invalid); the
  duplicate-key test also pins `<< /K null /K 1 >>` to 1 and `<< /K 1 /K null >>` to no entry, and the empty key of
  `<< / 1 / 2 >>` to 2 (#750), and
  the key-room test a nested dictionary's keys, directly and inside an array;
  `crates/jpdf-syntax/src/xref.rs` `xref_entry_limit_counts_every_section` (2 + 1 entries: a limit
  of 3 parses, 2 is refused, also with an empty `0 0` subsection at the end of the newer section
  or the start of the older one (#750); chains of 3 to 6 one-entry sections: a limit of `n`
  parses, `n - 1` is refused),
  `prev_that_is_not_an_offset_is_malformed` (a string, a real, a name, an array, a dictionary,
  `true`, `false` and a reference, plus a negative `/Prev`, and `false` in the older trailer of two at its section's offset 9 (#750); `/Prev null` is no entry since #558),
  `newest_trailer_with_encrypt_decides` (`/Encrypt` in the older and in the newer of two
  trailers, a newer `/Encrypt` over an older null and a newer null over an older `/Encrypt`;
  three-trailer chains with each trailer absent, a lone null, a reference, a duplicate key or
  another key's null; a middle null under a newest trailer without `/Encrypt`, with and
  without the newest trailer's `/Root 1 0 R`; a newest trailer without `/Encrypt` with its
  `/Root 1 0 R` over an older reference, duplicate key or null, alone and with a middle
  trailer (#869), and without it; a newer null or a newer trailer without `/Encrypt`
  whose trailer's `/Root` is absent, null, a string, an integer or a duplicate key in either
  order; an older trailer's malformed `/Prev` after a newer null; the section and entry
  limits at 2 and 1 after a newer null; an older `/Encrypt` trailer whose string encloses the
  newer section is the overlap error, with and without a newer deciding null);
  `crates/jpdf-syntax/tests/encrypt_trailers.rs` `trailer_encrypt_reading_matches_the_engine_table`
  (the 1338 files of the engine table, Security);
  `tools/jpdf-cli/tests/cli.rs` `engine_errors_map_to_their_exit_codes` (`/Encrypt`, a nested
  page tree and a cross-reference stream (a complete one-page file whose only section is a
  cross-reference stream with `/Root`, `/Size`, `/W` and an entry for each object) exit 3, the nesting depth limit and a kid with `/Type /Foo` exit 2, each with its
  exact stderr line, and a kid `<< /Type /Page /Type /Pages >>` counts as one page) and
  `dpi_and_color_bounds_are_exact` (`--dpi` 1 and 2400 accepted, 0 and 2401 refused; `--color`
  `0,0,0`, `255,255,255` and `1,2,3` (#750) accepted, two components, four, a trailing comma, and `-1` or
  `256` in each of the three positions refused).
- Deterministic property test (seeded xorshift; the workspace has no admitted `proptest` yet,
  see #16): thousands of random byte strings and mutated/truncated valid files never panic.
- E2E test IDs: none.
