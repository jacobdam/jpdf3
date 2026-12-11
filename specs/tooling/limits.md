# Adversarial resource-limit harness (`cargo xtask limits`)

Area: tooling
ISO 32000-2 clauses: §7.3.4.2 (literal strings), §7.3.10 (indirect objects), §7.5.4–§7.5.6 (xref tables, trailer, incremental updates), §7.7.3 (page tree); the files are hostile, so most of them break these clauses on purpose
Journeys: none (development tool; issues #25, #517, #518 and #588, ADR 0017 §4, ADR 0021 task 2, specs/cli/jpdf-cli.md §Limits, ops/judge/CONTRACT.md §1)
Status: implemented

## Behavior
1. **Usage.**
   ```
   cargo xtask limits [--out DIR] [--mib N]
   ```
   - `--out DIR`: where `limits.json` and the work file go (default `target/xtask-out`).
   - `--mib N` (64 ≤ N ≤ 511, default 500): the target size of each attack file in MiB. 511 is
     the largest size under `jpdf-cli`'s 512 MiB `max_file_size`, so no file is refused by its
     size alone; at every value from 64 up every class reaches half its target (item 3).
   - Each flag at most once; an unknown flag, a missing value, a value out of range or not a
     plain decimal number is a usage error (exit 2) before anything runs.
   `cargo xtask nightly` runs the same cases at the default size (specs/tooling/nightly.md
   item 11), and `cargo xtask ci linux` and `cargo xtask ci macos` at 64
   (specs/tooling/ci-linux.md step 7, specs/tooling/ci-macos.md step 6).
2. **Build and limits.** `jpdf-cli` is built and checked exactly as the nightly does it
   (specs/tooling/nightly.md items 2 and 10: release, `--locked`, an executable file). The
   memory probe and wrapper are the nightly's (its item 6): on Linux every run is under
   `ulimit -v 2097152` (the judge's 2 GiB `RLIMIT_AS`), and a probe that fails there is a tool
   failure; elsewhere the runs go without it and `limits.json` says `"memory_limit_kib":null`.
   On macOS each run goes through `/usr/bin/time -l` instead (item 5), for its footprint.
   The bench watchdog is started before the runs (specs/tooling/bench.md item 7).
3. **Files.** For each case in item 4's order the generator streams one file to
   `DIR/work/limits.pdf` (through a 1 MiB buffer; the largest piece held in xtask's memory is
   one class's structural body, under 70 MiB). Its size must be at least half the target and at
   most 512 MiB; a file outside that range, a write error, or a file whose size on disk differs
   from the bytes written is a tool failure. The file is removed after its run, so at most one
   file of ≤ 512 MiB is on disk at a time.
4. **Cases** (T = the target size in bytes). Each hostile class is the scaled form of an
   engine test in crates/jpdf-engine/tests/open.rs; its counts stay under every limit except the
   one it is built to reach, so the expected error names the defence it checks.
   `memory-cap`, `cache-history`, `many-small` and `re-resolve` are ADR 0017 §4's memory
   cases (#517; `re-resolve`, macOS only, #518); the four `rebuild-` cases are ADR 0021 task
   2's (#588): each makes the rebuild scan (specs/core/rebuild.md) read the whole file.

   | id | file | expected |
   |---|---|---|
   | `nested-strings` | min(T/256, 600 000) page objects, each opening a literal string that holds the next object's header (open.rs `objects_nested_in_strings_are_rejected_as_overlapping`). The first kid's string is all later headers and closes, 600 000 × 45 bytes ≈ 26 MiB, under the 32 MiB string limit. The second kid's entry overlaps the first kid, a missed entry that starts the rebuild (#999; specs/core/rebuild.md item 1), whose view has no definition of it. | exit 2, `malformed PDF: page tree kid is not a dictionary` |
   | `shared-body` | min(T/1024, 100 000) kid headers on one comment line, all sharing one body with a string of min(T/2, 32 MiB − 4096) bytes (open.rs `overlapping_objects_sharing_one_body_are_rejected`); the overlap starts the rebuild, as in `nested-strings` | exit 2, `malformed PDF: page tree kid is not a dictionary` |
   | `stacked-prev` | 1000 xref sections (under the 1024-section limit), each trailer's `/Prev` pointing at the next section hidden inside its own string; min(T/2, 30 MiB) filler bytes in the innermost string (open.rs `overlapping_prev_sections_are_rejected`) | exit 2, `malformed PDF: cross-reference sections overlap` |
   | `xref-entries` | one xref subsection of about T/20 entries (26 M at 500 MiB, 3.3 M at 64 MiB), all over the 2^21-entry limit; refused at the entry past it, entries counting as read (#1141) | exit 2, `limit exceeded: cross-reference entries` |
   | `max-per-object` | max(1, ⌊T/P⌋) page pairs, P being one pair's two payloads (about 37.4 MiB): one page holding a string of 32 MiB − 4096 bytes, one holding a dictionary of 2^19 − 1024 entries (just under 2^20 objects in one parse); 13 pairs (486 MiB) at 500 MiB | exit 0 |
   | `dense-kids` | min(T/128, 1 000 000) distinct, non-overlapping pages (the page limit at 500 MiB), each padded with a string to about T/pages bytes | exit 0 |
   | `long-comment` | a one-page file whose catalog dictionary holds one comment line of about T bytes before `/Pages` | exit 0 |
   | `memory-cap` | `long-comment`'s file, run under `JPDF_MEM_CAP_MIB=129` (jpdf-cli's floor: the soft cap is 1 MiB, so the read of a 64 MiB file is already refused) | exit 2, `limit exceeded: memory` |
   | `cache-history` | #146's history: 16 array pages whose integer arrays double from 1024 items to 2^20 − 2048 (ten pages) and stay there (six), each array's vector growing by doubling while it is parsed and the page then held in the resolve cache; then string pages that double from 1 MiB to 32 MiB − 4096 bytes and stay there while they fit in T; a header comment pads the rest (about 7.3 M objects, under the 20 M per job) | exit 0 |
   | `many-small` | 19 pages, each one array of 2^20 − 2048 one-byte names (`/a`, two file bytes and one heap block each): about 19.9 M objects, the most whole pages under the 20 M objects-per-job limit, so the C allocator's per-block overhead, which the counter doesn't see, is largest per counted byte; a header comment pads to T | exit 0 |
   | `rebuild-entries` | no `startxref` and 2^21 headers (`max_xref_entries`): a one-page document (catalog, page tree, page) and then `N 0 obj null endobj` for N from 4 to 2^21, after a header comment that pads to T; the chain read finds no `startxref`, the scan records every header and takes the catalog as the root (specs/core/rebuild.md items 1 and 5) | exit 0 |
   | `rebuild-entries-over` | `rebuild-entries` with one header more (N to 2^21 + 1) | exit 2, `limit exceeded: cross-reference entries` |
   | `rebuild-strings` | no `startxref`: the one-page document, then string objects 4, 5, … to T, each a literal string of at most 32 MiB − 4096 bytes holding `3 0 obj (` k times and then k closing parentheses (balanced); a fake header the scan found would be the last definition of the page, a string | exit 0 |
   | `rebuild-used` | a valid chain whose entry for the page holds the page tree's offset (`2 0 obj`, a used entry whose header doesn't match, specs/core/rebuild.md item 1), the one-page document and then string objects of `u` bytes to T: the page walk's resolve misses, and the rebuild scans the whole file and keeps the trailer's `/Root` | exit 0 |
   | `re-resolve` (macOS only) | #165's re-resolve probe (ADR 0017 §4): 136 filler pages, each holding a string of 1 MiB − 4096 bytes (136 MiB, past the 128 MiB retained budget, so the resolve cache is full with less than one filler of room left), then 64 pages whose `/Type` is a reference to one string of 16 MiB + 64 KiB, which the page walk resolves once per page and, not fitting the cache, parses again each time; its buffer grows by doubling to 32 MiB, the buffer of #165's 2^20-slot object; a header comment pads to max(T, 320 MiB) | exit 0 |

   `nested-strings`, `shared-body`, `stacked-prev`, `cache-history`, `many-small` and
   `re-resolve` reach their target through a comment line after the header that the engine
   never lexes (objects are found through the xref): there the size stresses reading and
   holding the file, while the attack itself is the structure after it. The two
   `rebuild-entries` cases pad through such a comment too, which the scan reads once (it
   searches a comment's line for its end, specs/core/rebuild.md item 2). The other seven
   classes are their target size; `rebuild-strings` and `rebuild-used` lex it as strings.

   `re-resolve` is built to #165's measured profile whatever `--mib` is (ADR 0017 §4): at least
   64 resolves, where #165's growth of about 34 MB per resolve would pass the 2 GiB − 64 MiB
   ceiling. Two engine limits shape it. 64 parses of #165's 2^20-slot object would make 67 M
   objects, past the 20 M objects per job, so the object is a string (one object a
   parse). 64 parses of a 32 MiB string and the fillers would lex about 2184 MiB, past the
   lexing budget (4 × file + 1 MiB) of the largest file `jpdf-cli` reads (2049 MiB for
   512 MiB), so the string is half that and its buffer still grows to 32 MiB (`jpdf-mem` grows
   a vector by doubling). It lexes about 1164 MiB, under the budget of its 320 MiB minimum
   (1281 MiB).
   `jpdf-cli` can't lower the retained budget (#165's probe set it to 0), so the fillers fill
   it first (specs/core/resolve-cache.md item 2: an object is cached only while it fits, with
   no eviction). The object pages are untyped pages to the walk (a `/Type` that is not a name
   and no `/Kids`, specs/core/recovery.md), which the run doesn't check; the engine test does
   (item "Limits"). It runs on macOS only: on Linux the counted peak already covers what it
   measures, and #165 is about macOS libmalloc keeping freed buffers, which only the footprint
   shows. Measured for #518 on the Mac mini (macOS 26.5.1): a footprint of 1554 MB at 64
   against a counted peak of 502 MB, and 1743 MB at 500 against 691 MB, both under the ceiling,
   so the case passes. A one-off probe with 110 resolves in a 511 MiB file (the most its lexing
   budget allows) reached 1771 MB: the memory kept stayed about 1 GB over the counted peak
   instead of growing about 34 MB a resolve as #165's probe (10 resolves) measured.

   Not a case yet: #517's harness case for a moving reallocation (PR #551 R1.4,
   specs/core/memory-charging.md item 5), one vector that doubles past 128 MiB while the counted
   bytes are near `S`. No buffer on the `jpdf-cli info` path grows past 128 MiB today: the
   growing ones are bounded by the per-parse limits (2^20 objects of 32 bytes in one vector,
   32 MiB of string bytes), the 2^21 cross-reference entries (12 bytes each) and the
   1 000 000 pages (the page list and the set of pages seen), each to 32 MiB or less, and the
   file's bytes are held as 64 KiB chunks (#1260), none grown. The counter charges a
   reallocation's growth only, so the copy's overlap shows only in the OS peak, which every
   case checks. The case is #839, deferred until the first code that grows such a buffer
   (ADR 0017, Requirements on future callers 3).
5. **Runs and verdicts.** Each file gets one run (two when the first ends `over_footprint`,
   item 6), `jpdf-cli info <absolute path>` (on macOS
   `/usr/bin/time -l jpdf-cli info <absolute path>`: `time` exits with `jpdf-cli`'s code, and
   when a signal ended `jpdf-cli` it writes its lines and then ends by the same signal, so the
   run is still a `crash` with that `signal`), with
   the judge's 20 s `info` limit, through `jpdf_bench::engine::run_child_env` as in the nightly (its
   own process group, killed at the limit; stdin and stdout on the null device; the last 4 KiB
   of stderr kept, specs/tooling/nightly.md item 5), with `JPDF_MEM_REPORT=1` and, for
   `memory-cap`, `JPDF_MEM_CAP_MIB=129`; every other case runs with `JPDF_MEM_CAP_MIB` removed
   from the environment it inherits, so the caller's value can't lower its cap. The verdict:
   - `crash`: the run crashed (a signal, an exit code other than 0, 2 or 3, or a spawn failure);
   - `timeout`: killed at the time limit;
   - `pass`: an exit-0 case exited 0, or an exit-2 case exited 2 with `jpdf-cli: <expected text>`
     in its stderr;
   - `wrong_error`: an exit-2 case exited 2 with any other stderr;
   - `wrong_exit`: any other exit (0 where 2 is expected, 2 where 0 is, or 3).
   Running out of memory under the limit aborts `jpdf-cli` (SIGABRT), a `crash`.
6. **Memory** (ADR 0017 §4). The report is the last stderr line that starts with
   `jpdf-cli: memory: peak ` (specs/core/allocator.md item 5), read exactly:
   `jpdf-cli: memory: peak <P> bytes, cap <C> bytes`, then nothing, `, VmPeak <K> kB` or
   `, VmPeak unknown`, the numbers ASCII digits that fit a `u64` (`K` × 1024 too); any other
   shape is no report. The counted peak is `P`; the OS peak, on Linux, is `K` × 1024. On macOS
   the footprint is the last stderr line that ends with `  peak memory footprint` (two spaces),
   read exactly: spaces, then ASCII digits that fit a `u64`, then those words, nothing else
   (the line `/usr/bin/time -l` writes after the run, in bytes); any other shape is no
   footprint.
   **The baseline** `ops/metrics/limits-peaks.json` (in the repository the command runs from;
   at most 1 MiB):
   ```json
   {"schema": 3, "linux": {"64": {"nested-strings": {"counted": 105383936}, …}, "500": {…}},
    "macos-15": {"64": {"nested-strings": {"counted": 105435496, "footprint": 91522176}, …}},
    "macos-26": {"64": {"nested-strings": {"counted": 105384119, "footprint": 96649648}, …}, …}}
   ```
   The top-level members are `schema` (3) and the platforms: `linux`, and `macos-<major>` for
   each macOS major version measured, the major in ASCII digits without a leading zero and not
   0 (`macos-15`, `macos-26`); a platform's members are `--mib` values in ASCII digits without
   a leading zero; every member under one is a case with exactly `{"counted": N}` under `linux`
   and exactly `{"counted": N, "footprint": F}` (in that order) under a `macos-` key, each a
   plain `u64`. Anything else anywhere in the file (another schema, a missing one, another
   platform key, the bare `macos` of schema 2, `macos-0`, `macos-015`, a `--mib` key that isn't
   digits or has a leading zero (`00`, `064`), a string or negative number, another member, a
   `macos-` case without `footprint` or a `linux` one with it) is a tool failure, and so is a
   missing file. Schema 1 (#517) had no footprint; schema 2 (#518) had one `macos` key for every
   macOS version, though the hosted `macos-15` runner keeps far less after a free than macOS 26
   (#983, below). The host's platform is `linux` on Linux, and on macOS `macos-` and the major
   version that `/usr/bin/sw_vers -productVersion` prints, read exactly: `M`, `M.N` or `M.N.P`,
   then one optional newline and nothing else, `M` as in the key, `N` and `P` ASCII digits
   without a leading zero (`0` is one), at most 64 bytes; a `sw_vers` that can't start, exits
   non-zero or prints anything else is a tool failure. Another OS reads no entry. A case whose
   verdict is `pass` then gets the first of these that applies, in this order, or stays `pass`:
   - `no_report`: no report line, on Linux one without a `VmPeak` number, or on macOS no
     footprint line;
   - `wrong_cap`: the reported cap is not the one the case runs at (129 MiB for `memory-cap`,
     `H` = 1536 MiB for the others), so neither a wrong variable nor a raised default `H`
     passes;
   - `no_allocator`: a counted peak of 0 (the allocator isn't installed);
   - `over_ceiling`: an OS peak (on Linux the `VmPeak`, on macOS the footprint) over 2 GiB −
     64 MiB = 2 080 374 784 bytes (exactly that passes);
   - `no_baseline`: the baseline has an entry for the platform at this `--mib` but not the case;
   - `over_baseline`: a counted peak over `B + B / 10 + 1 MiB` for the case's baseline `B`
     (integer bytes, the division rounding down; exactly that passes);
   - `over_footprint`: on macOS, a footprint over `F + F / 4 + 16 MiB` for the case's baseline
     footprint `F` (the same integer rule): the counter sees only live bytes, and memory
     libmalloc keeps after a free (#165) shows only in the footprint, so it gets a wide
     tolerance of its own (ADR 0017 §4).

   A run that ends `over_footprint` is run once more on the same file, and the second run's
   verdict and memory status are the case's result (its exit, time, report, footprint and
   stderr too); the first run's footprint is kept as `footprint_first` (item 7). Only
   `over_footprint` runs again: the counted peak of the single-threaded run is the same on every
   run, so `over_baseline` and every other status are final on the first run. Why (#1452): the
   nightly ci run 48861204758 on the hosted `macos-15` runner measured `many-small`'s footprint
   at 449 121 664 bytes, over its limit, with its counted peak the same to the byte as the
   baseline run's, while five other runs of the same code on the same runner image measured
   316 to 326 MB, its rerun included. A regression that grows the footprint fails both runs; a
   one-run outlier like that one doesn't fail main. A footprint over its bound in only one of
   two runs passes (Limits, What broken implementation still passes). ADR 0017 §4 sets the
   bound and not how many runs measure it: this re-run is this spec's.
   With no entry for the platform at this `--mib` (a local run at another size, or a macOS
   version the file doesn't hold), the last three are not checked and stderr says so first. The
   committed file holds `linux` and `macos-26` at 64 and 500 and `macos-15` at 64 for every case
   (`re-resolve` under the `macos-` keys only). `macos-26` is schema 2's `macos`, renamed with
   its numbers unchanged: measured for #517 on Linux in a
   `rust:1.100.0` container (with the pinned 1.100.1 toolchain) and on the Mac mini (macOS
   26); the footprints, and `re-resolve`'s counted peaks, for #518 on the Mac mini (macOS
   26.5.1), where the other cases' counted peaks matched #517's to the byte. The four `rebuild-`
   cases' entries were measured for #588 the same way (Linux in a `rust:1.100.0` container on
   the Mac mini, macOS on the Mac mini, macOS 26.5.1); at 500 their Linux `VmPeak`s were 552 to
   565 MB and their footprints at most 1053 MB (`rebuild-strings` and `rebuild-used`), under the ceiling.
   `xref-entries`' four entries were measured again for #1141 the same way (Linux in the
   `rust:1.100.0` container, macOS on the Mac mini), each less the bytes every unchanged case of
   the same run read over its entry (12 on Linux; 2 at 64 and 4 at 500 on macOS: the work-file
   path): since #1141 a table's entries count against `max_xref_entries` as they are read (ADR
   0021 point 3), so the case reads 2^21 entries into the table before the next one is refused,
   where it was refused at its subsection count, and its counted peak grew by the table, about
   25.2 MB (to about the `rebuild-entries-over` peak, which holds the same 2^21 entries). The counted peak
   of this single-threaded run is the same on every run of one build with one work-file path
   (the Linux reruns measured matched to the byte), and three runs of each footprint at 64
   differed by at most 0.04 % (32 KiB of `nested-strings`' 96.6 MB); raising a baseline is
   like weakening an assertion, so the PR says why (CONSTITUTION 14). The hosted `macos-15`
   runner, where `ci macos` checks the baseline, keeps much less after a free: its footprints
   at 64 (run 47713636957) were from 70 % below the Mac mini's (`many-small` 220 MB,
   `re-resolve` 498 MB) to 2 % above (`memory-cap`). So `macos-15` at 64 (#983) is that
   runner's own: from the `limits.json` of the `ci macos` runs on the pushes to main
   48582793595, 48598817075, 48602186672, 48605509337 and 48612796328 (main 2026-12-10, every
   case `pass`), each case's counted peak (the same to the byte in all five) and its largest
   footprint of the five, which were at most 8.1 % apart (`max-per-object`; under 0.6 % for
   nine of the fifteen). Those counted peaks sit 1 031 (`memory-cap`) to 251 649 bytes
   (`re-resolve`) above `macos-26`'s because main grew since the `macos-26` entries were
   measured, not because of the runner: a run on the Mac mini (macOS 26.5.1) of main 897bfe7b,
   the commit of the newest of those runs, gave counted peaks under 100 bytes above
   `macos-15`'s for every case (33 to 61 with `--out target/scratch/lim`; the work-file path
   moves them). Since #1237 every production keeps its record (specs/core/resolve-cache.md,
   Memory: a check and an object per small value built, 24 bytes each, in a buffer that grows
   by doubling, then the record's exact copy at the production's end, and one record per cached
   value), which raised the counted peaks of `nested-strings`, `max-per-object`, `dense-kids`,
   `cache-history` and `many-small` (at 64 on Linux by 14.2, 50.3, 17.7, 50.2 and 108.9 MB):
   all but `dense-kids` past the counted rule at 64, `many-small` also at 500, and the
   `macos-26` footprints of `max-per-object`, `dense-kids` and `cache-history` at 64 and of
   `nested-strings` at 500 past the footprint rule (at 64 those footprints grew 1.6 to 5.5
   times the counted growth: `cache-history` by 276.3 MB); #1392 is to bring them down. Those
   five cases' entries were measured again at #1237's PR head, as a whole: `linux` at 64 and
   500 in the `rust:1.100.0` container on the Mac mini, `macos-26` at 64 and 500 on the Mac
   mini (macOS 26.5.1). `macos-15` can't be measured from a PR (`ci macos` runs on main
   only), so its counted entries for them are the Mac mini's at 64 (within 100 bytes of the
   runner's, above) and its footprints each the old entry plus the larger of the case's
   counted growth and its `macos-26` footprint growth at 64: an estimate, which the first
   `ci macos` run on main may still fail (then main is red, and its `limits.json` gives the
   numbers); #1393 replaces it with those runs' numbers.
7. **Results** `DIR/limits.json` (written to `limits.json.tmp`, then renamed; keys in this
   order):
   ```json
   {"schema":4,"target_bytes":524288000,"memory_limit_kib":2097152,"time_limit_ms":20000,
    "platform":"linux","baseline":true,"failed":0,
    "cases":[{"id":"nested-strings","bytes":524288000,"status":"pass","exit":2,"signal":null,"ms":444,
              "counted_peak":618219009,"os_peak":627470336,"baseline":618219009,
              "footprint":null,"footprint_baseline":null,"footprint_first":null}, …]}
   ```
   `platform` is the host's baseline key (item 6: `linux`, `macos-26`, …); `baseline` (top
   level) says whether the baseline had the platform's entry at this size;
   `counted_peak` and `os_peak` are null without a report (or, for `os_peak`, without a
   `VmPeak` number), and a case's `baseline` is null when there is none for it. `footprint` is
   the macOS footprint (null without one, and off macOS) and `footprint_baseline` its baseline
   (null without one). `footprint_first` is the first run's footprint when that run was
   `over_footprint` and the case ran again (item 6), else null. Schema 2 (#517) had no
   footprints, and schema 3 (#518) no `footprint_first`. `failed`
   counts cases whose status isn't `pass`; those cases also carry `stderr` (lossy UTF-8, or
   `cannot start jpdf-cli`). stderr gets one line per case (with its counted peak and
   baseline, and on macOS its footprint and footprint baseline, then `, first run's footprint F`
   when it ran again) and a summary line.
8. **Exit codes:** 2 usage; 1 a tool failure (no `tools/jpdf-cli/Cargo.toml` under the
   working directory, build, probe, watchdog, on macOS the version from `sw_vers`, the baseline
   file missing, unreadable, over 1 MiB or malformed, work directory, a file write
   or size, writing `limits.json`); 4 a case did not pass; 0 every case passed. A tool failure
   in a case stops the run before the later cases, and nothing is written.

## Persistence
`DIR/limits.json` only; the work file is removed after each run. The baseline is read, never
written: it is updated by hand from a run's `limits.json`.

## Undo
Not applicable.

## Errors
As item 8. Messages start with `xtask: limits:` (from the nightly, `xtask: nightly: limits:`).

## Limits
- `--mib` 64–511: boundary tests at 64 and 511 pass, 63 and 512 fail (`parses_flags_and_defaults`,
  `usage_errors`).
- The size check: exactly T/2 and exactly 512 MiB pass, one byte past either fails
  (`the_size_check_is_exact_at_both_ends`); every class meets it at 64, 500 and 511 MiB
  (`every_case_reaches_its_size_at_the_bounds`, which also generates at 75, 76 and 79 MiB, where a
  `max-per-object` count of ⌊T/40 MiB⌋ fell short: PR #349 R1.1); `max_per_object_fits_at_every_size`
  checks that class's count at every `--mib` from 64 to 511.
- The engine limits each class sits under or over are the defaults in specs/cli/jpdf-cli.md
  §Limits; `default_size_parameters_sit_where_the_spec_says` pins the counts item 4 derives
  from them at 500 MiB. If a default changes, a class may hit a different limit first: its
  verdict becomes `wrong_error` or `wrong_exit`, and the case is updated with the change.
- `cache-history` and `many-small` sit under the objects limits (2^20 per parse, 20 M per
  document; `the_small_object_classes_sit_under_the_object_limits`): many-small's 19 pages fit and
  20 would not; `every_case_ends_as_expected_on_the_engine` opens both at 64 MiB.
- The memory rules (item 6) at their exact boundaries (`memory_rules_hold_at_their_exact_boundaries`,
  ADR 0017 Verification): a counted peak of exactly `B + B / 10 + 1 MiB` passes and one byte
  more is `over_baseline`, for `B` = 19 and 1 000 000 009 (not divisible by 10, so a rounding up
  fails); an OS peak of exactly 2 GiB − 64 MiB passes on Linux and one byte more is
  `over_ceiling`, which off Linux is not checked; a counted peak of 0 is `no_allocator` and 1
  passes; and end to end through the fake `jpdf-cli` (`run_with_a_fake_cli_writes_the_results`),
  `memory-cap`'s peak at exactly its baseline's limit passes and with the baseline one byte
  lower is `over_baseline`. The macOS rules (`macos_footprint_rules_hold_at_their_exact_boundaries`):
  a footprint of exactly 2 GiB − 64 MiB passes and one byte more is `over_ceiling`; a
  footprint of exactly `F + F / 4 + 16 MiB` passes and one byte more is `over_footprint`, for
  `F` = 19 and 1 000 000 003 (not divisible by 4); no footprint is `no_report`; neither is read
  on Linux; and the order (`over_ceiling`, then `over_baseline`, then `over_footprint`). End to
  end on macOS through the real `/usr/bin/time -l`, `run_with_a_fake_cli_writes_the_results`
  reads a footprint for every run and makes `memory-cap` (Perl holding 64 MB) `over_footprint`
  against a footprint baseline of 1. The footprint line
  (`the_footprint_line_is_parsed_exactly`): the real `time -l` block parses, one space
  before the words, a tab, a sign, a group separator, a trailing word or space, or 2^64 is no
  footprint. The re-run (`an_over_footprint_case_runs_again_once`, item 6): a first footprint
  of 16 MiB + 1 over a footprint baseline of 0 runs the case again, and a second footprint of
  exactly 16 MiB passes with the first kept, while one over again is `over_footprint` with both
  kept and no third run, and a second run that exits 3 is `wrong_exit` with its exit and
  stderr; in each the case's time is the second run's; a first footprint of exactly 16 MiB runs
  once; and an `over_baseline` run with the footprint over too runs once. End to end on macOS,
  `run_with_a_fake_cli_writes_the_results`' `memory-cap`, over a footprint baseline of 1 on
  both runs, keeps its first footprint in the result and in `limits.json`. The lookup under
  the wrong platform or `--mib` key
  (`baselines_are_keyed_by_platform_and_target`: `macos-15` and `macos-26` each get their own
  entry, and `macos-14`, `macos-27` and the bare `macos` none; it also refuses another platform
  key (`macos`, `macos-`, `macos-0`, `macos-015`, `macos-26.5`, `Macos-26`, a space or a
  non-ASCII digit in it, a major over `u64`), a `--mib` key that isn't digits, schemas 1, 2 and
  4, a `macos-` case without a footprint or with its members swapped, and a `linux` case with
  one). The host's key (`the_macos_version_gives_the_platform_key`): `15`, `15.0`, `15.7.4`,
  `26.5.1` and either with one newline give `macos-15` or `macos-26`; `0`, a leading zero in
  any part (`015.0`, `15.01`), an empty part, a fourth part, a sign, a letter, a space, a tab,
  a carriage return, two newlines, a non-ASCII digit or a major over `u64` are refused; a
  missing version is a failure on macOS and not read on Linux or another OS; and on a macOS
  host the real `sw_vers` gives a key of 11 or more. The baseline file: exactly 1 MiB is read, one
  byte more is a tool failure, and so is no file
  (`the_baseline_file_is_capped_at_one_mib_and_required`). The reported cap: exactly the
  case's passes, one byte either way is `wrong_cap`.
- `re-resolve` (item 4): `re_resolve_sizes_sit_where_the_spec_says` checks the sizes against
  the defaults (the fillers past the 128 MiB retained budget, the object between 16 and 32 MiB,
  what the file lexes under the budget of its 320 MiB minimum and within 10 % of it, the object
  count far under the document limit, and the file at max(T, 320 MiB) at 64, 319, 320, 321,
  500 and 511 MiB). `re_resolve_parses_its_object_once_per_page` builds the same structure
  scaled down (72 fillers of 60 KiB, an object of 1 MiB + 4 KiB, 64 resolves) and opens it on
  the engine with the retained budget lowered to 4 MiB (an unoptimized engine would take
  minutes on the release sizes): with a lexing budget of `L + 62 × n + 64 × 4096` (`L` the
  unpadded file, `n` the object's string) the open is refused for the bytes it lexed, which
  63 parses can't do, since every other object is lexed once; in a file 1 MiB longer it opens
  with every page and the one tolerance `untyped-page`; with a retained budget of 64 MiB the
  object is cached and the tight budget is enough. The release sizes on the release engine
  are the run's: its counted peak (502 MB at 64 on the Mac mini: the 320 MiB file, the 128 MiB
  cache and the object) shows the cache full and the object parsed.
- The rebuild cases (`the_rebuild_classes_take_their_trigger`): `rebuild-entries` has exactly
  `max_xref_entries`' default headers (2^21, asserted against `Limits::default()`) and
  `rebuild-entries-over` one more, and neither has `startxref`; at 4 MiB `rebuild-entries` and
  `rebuild-strings` open with one page and the rebuild cause `NoStartxref`, `rebuild-strings`
  with its fake headers in one string, and `rebuild-used` with one page and `UsedEntry`. The
  near misses: `rebuild-strings` with its first fake header's opening parenthesis removed
  (and one close, so the rest stays balanced) is refused with `malformed PDF: page tree kid is
  not a dictionary`, so a fake header the scan found would change the verdict; `rebuild-used`
  with the page's entry holding the page's own offset opens with no rebuild.
  `every_case_ends_as_expected_on_the_engine` refuses `rebuild-entries-over` with its error and
  opens the other three at 64 MiB.
- Loops: the generators loop over counts derived from T (at most about 26 M xref entries,
  written 4096 at a time) and over fixed counts; none reads input. The report parser reads the
  kept 4 KiB of stderr; the baseline parser is `jpdf_testgen::json`'s (depth-bounded).
- Time: about 12 s for the first seven cases at 500 MiB on a Linux dev machine (writing 3.5 GB
  plus the runs); the three memory cases add about 3.5 s of runs (2.3 s, 1.3 s and 0.02 s in a
  Linux container on the Mac mini). The four `rebuild-` cases add about 10 s of runs at 500
  (3.1 s, 3.1 s, 2.0 s and 1.9 s in that container; 3.5 s, 3.5 s, 1.8 s and 1.9 s on the Mac
  mini), and about 2 s at 64 (#588). Each run is bounded by its 20 s limit; on macOS a case
  whose first run ends `over_footprint` runs once more (item 6), so a run takes at most one
  more run per case.

## Security
- Inputs: the two flags, the baseline file (a repository file, parsed strictly: item 6) and
  `jpdf-cli`'s stderr (its report line, parsed exactly; on macOS `time`'s footprint line,
  parsed exactly, the last one in the kept 4 KiB, after `jpdf-cli`'s own lines). The files are generated, never read from the corpus, so the
  sealed corpus is never touched (CONSTITUTION 13). `DIR` is the caller's; the work file's path
  is absolute, so it never starts with `-` as an argument.
- Arithmetic: the sizes are `u64` from `--mib` ≤ 511 times 1 MiB (≤ 2^29), products of small
  constants; overflow panics in every profile (`overflow-checks = true`), and offsets use
  saturating adds.
- What broken implementation still passes?
  - A `jpdf-cli` that exits 2 for every file fails the exit-0 cases; one that prints one fixed
    error fails the cases expecting another (`run_with_a_fake_cli_writes_the_results`); one
    that exits 0 for everything fails the four exit-2 cases. The expected text must follow the
    `jpdf-cli: ` prefix (`verdicts_follow_the_spec`).
  - An exit-0 case checks the exit code only, not the page count: a `jpdf-cli` that exits 0
    without reading the file passes those three. The page counts are the engine tests' job;
    `the_valid_classes_have_their_page_counts` checks that the generated files have them.
  - A generator that stops building its attack (for example kids that no longer overlap) is
    caught at 64 MiB by `every_case_ends_as_expected_on_the_engine`, which runs the engine
    in-process on every case's file (`re-resolve`'s structure has its own engine test, item
    "Limits") and needs every verdict to be `pass`; a generator that writes a small file fails
    the size check.
  - A run where nothing was checked: every case must produce a verdict, and a case that can't
    be generated is a tool failure, never a pass.
  - A `jpdf-cli` without the allocator (a counted peak of 0) or without the report fails every
    exit-0 and exit-2 case that otherwise passed (`no_allocator`, `no_report`); one that leaks
    or grows fails its baseline; one that ignores `JPDF_MEM_CAP_MIB` opens `memory-cap`'s valid
    file (`wrong_exit`); one that aborts at the cap is a `crash`. The fake `jpdf-cli` exits 9
    unless `JPDF_MEM_REPORT` is `1` and `JPDF_MEM_CAP_MIB` is `129` for `memory-cap` and unset
    otherwise, so the variables the harness passes are pinned; that an inherited
    `JPDF_MEM_CAP_MIB` is removed is not (a test can't set the variable in its own process:
    `std::env::set_var` needs code CONSTITUTION 3 bans): reviewer vigilance.
  - A baseline lookup that ignores the platform or the `--mib` key fails
    `baselines_are_keyed_by_platform_and_target`; a committed file that loses a case or an entry
    the CI runs need fails `the_committed_baseline_covers_every_case` (`linux` and `macos-26`
    at 64 and 500, `macos-15` at 64, `re-resolve` under the `macos-` keys only, and a footprint
    for every case there).
  - A macOS host keyed by something other than its own major version (a minor version, the
    bare `macos`, a version text read loosely) fails
    `the_macos_version_gives_the_platform_key`; what `sw_vers` prints on a version that isn't
    released yet is not seen: such a host has no entry, records without checking, and says so.
  - Still passing: a hostile allocation history that no case reproduces (ADR 0017
    Verification), and a counted peak that grows by less than 10 % + 1 MiB.
  - A `jpdf-cli` without the rebuild exits 2 on the three exit-0 `rebuild-` cases
    (`wrong_exit`); a scan that searched inside a closed string would find `rebuild-strings`'
    fake headers and exit 2 (`wrong_exit`, the near miss above); a scan that counted one header too few
    or too many against `max_xref_entries` fails one of the `rebuild-entries` pair. Still
    passing: a rebuild that opens the three files with the wrong page, since the run checks
    the exit code only (the page counts and causes are the tests' job, above).
  - On macOS, a `time` that writes no footprint line makes every case `no_report`; a
    footprint parsed from another line (the maximum resident set size) fails
    `the_footprint_line_is_parsed_exactly`. A `re-resolve` whose object came to fit the cache
    (fewer fillers, a smaller object) fails `re_resolve_parses_its_object_once_per_page` at the
    scaled sizes and `re_resolve_sizes_sit_where_the_spec_says` at the release ones.
  - Still passing on macOS: a footprint that grows by less than a quarter + 16 MiB,
    libmalloc retention on a path no case takes, and a footprint over its bound in one run of
    two (retention that depends on allocator or runner state and shows only now and then),
    since an `over_footprint` run runs again and the second run decides (item 6).
- What the tests can't see: the real peaks and times under the release build. The `ci linux`
  run at 64 MiB on each PR and the nightly at 500 MiB (both on Linux under the 2 GiB limit)
  measure them against the baseline and the ceiling; `ci macos` at 64 MiB on pushes to main
  measures the macOS counted peaks and footprints, on the hosted `macos-15` runner, against
  its own `macos-15` entry. When GitHub moves the `macos-15` label to a later major version,
  the runner has no entry and records without checking until one is measured.

## Accessibility
Not applicable (developer tool).

## Platforms
Linux applies the 2 GiB limit; macOS refuses `RLIMIT_AS`, so there the runs go without it
(item 2) and the OS peak is the footprint from `/usr/bin/time -l` (`jpdf-cli`'s report has no
`VmPeak` there; ADR 0017 task 9, #518), and `re-resolve` runs. Another host reads no OS peak
and has no baseline entry. The judge runs on Linux. The baseline is per platform, and on macOS
per major version (item 6): the committed `linux` and `macos-26` entries, measured on one
build, differ in their counted peaks by a few hundred bytes (the work file's path and the
platform's runtime: 183 bytes for nine cases, 202 for the four `rebuild-` cases and 234 for
`memory-cap`), which the 1 MiB term
covers. `macos-15`'s counted peaks were measured on a later main and sit 1 031 to 251 649
bytes above `macos-26`'s (item 6).

## Performance
About 16 s at 500 MiB, about 5 s at 64 (item "Limits"), before the four `rebuild-` cases,
which add their runs and the writing of 2 GB at 500 (256 MiB at 64). On macOS `re-resolve`
adds the writing of a file of about max(T, 320 MiB) (320 MiB at 64, 500 MiB at 500) and about 1 s
of run at 64. Its run at 64 took 12 to 13 s on the Mac mini and 14 to 19 s on hosted
`macos-15` (3 timeouts at the 20 s limit in 4 runs there on 2026-12-11) until #1456 lexed a
literal string's plain bytes a span at a time (specs/core/syntax-memory.md item 3); 0.9 s on
the Mac mini since. Disk: one file of ≤ 512 MiB at a time.

## Tests
`xtask/src/limits/tests.rs`: `parses_flags_and_defaults`, `usage_errors`,
`every_case_ends_as_expected_on_the_engine`, `the_valid_classes_have_their_page_counts`,
`dense_kids_opens_at_the_page_limit`, `entry_bytes_matches_the_formatted_entries`,
`default_size_parameters_sit_where_the_spec_says`, `max_per_object_fits_at_every_size`,
`every_case_reaches_its_size_at_the_bounds`,
`the_size_check_is_exact_at_both_ends`, `verdicts_follow_the_spec`,
`each_file_is_fresh_and_removed_after_its_run`, `an_unwritable_file_is_a_tool_failure`,
`results_json_has_the_spec_shape`, `run_with_a_fake_cli_writes_the_results`,
`the_cases_are_the_spec_list`, `the_small_object_classes_sit_under_the_object_limits`,
`the_report_line_is_parsed_exactly`, `memory_rules_hold_at_their_exact_boundaries`,
`macos_footprint_rules_hold_at_their_exact_boundaries`, `an_over_footprint_case_runs_again_once`,
`the_footprint_line_is_parsed_exactly`,
`runs_go_through_time_on_macos_only`, `re_resolve_parses_its_object_once_per_page`,
`re_resolve_sizes_sit_where_the_spec_says`, `the_rebuild_classes_take_their_trigger`,
`baselines_are_keyed_by_platform_and_target`, `the_macos_version_gives_the_platform_key`,
`the_committed_baseline_covers_every_case`. The
`ci linux` step: `xtask/src/ci_linux.rs` `limits_outcomes` and the step order tests; the
`ci macos` step: `xtask/src/ci_macos/tests.rs` (specs/tooling/ci-macos.md, Tests). The nightly's exit
codes with the limits cases: `xtask/src/nightly/tests/driver.rs`
`exit_codes_with_the_limits_cases` (specs/tooling/nightly.md items 10 and 15).
