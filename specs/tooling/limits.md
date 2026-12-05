# Adversarial resource-limit harness (`cargo xtask limits`)

Area: tooling
ISO 32000-2 clauses: §7.3.4.2 (literal strings), §7.3.10 (indirect objects), §7.5.4–§7.5.6 (xref tables, trailer, incremental updates), §7.7.3 (page tree); the files are hostile, so most of them break these clauses on purpose
Journeys: none (development tool; issues #25 and #517, ADR 0017 §4, specs/cli/jpdf-cli.md §Limits, ops/judge/CONTRACT.md §1)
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
   item 11), and `cargo xtask ci linux` at 64 (specs/tooling/ci-linux.md step 7).
2. **Build and limits.** `jpdf-cli` is built and checked exactly as the nightly does it
   (specs/tooling/nightly.md items 2 and 10: release, `--locked`, an executable file). The
   memory probe and wrapper are the nightly's (its item 6): on Linux every run is under
   `ulimit -v 2097152` (the judge's 2 GiB `RLIMIT_AS`), and a probe that fails there is a tool
   failure; elsewhere the runs go without it and `limits.json` says `"memory_limit_kib":null`.
   The bench watchdog is started before the runs (specs/tooling/bench.md item 7).
3. **Files.** For each case in item 4's order the generator streams one file to
   `DIR/work/limits.pdf` (through a 1 MiB buffer; the largest piece held in xtask's memory is
   one class's structural body, under 70 MiB). Its size must be at least half the target and at
   most 512 MiB; a file outside that range, a write error, or a file whose size on disk differs
   from the bytes written is a tool failure. The file is removed after its run, so at most one
   file of ≤ 512 MiB is on disk at a time.
4. **Cases** (T = the target size in bytes). Each hostile class is the scaled form of an
   engine test in crates/jpdf-engine/tests/open.rs; its counts stay under every limit except the
   one it is built to reach, so the expected error names the defence it checks. The last
   three are ADR 0017 §4's memory cases (#517).

   | id | file | expected |
   |---|---|---|
   | `nested-strings` | min(T/256, 600 000) page objects, each opening a literal string that holds the next object's header (open.rs `objects_nested_in_strings_are_rejected_as_overlapping`). The first kid's string is all later headers and closes, 600 000 × 45 bytes ≈ 26 MiB, under the 32 MiB string limit. | exit 2, `malformed PDF: indirect objects overlap` |
   | `shared-body` | min(T/1024, 100 000) kid headers on one comment line, all sharing one body with a string of min(T/2, 32 MiB − 4096) bytes (open.rs `overlapping_objects_sharing_one_body_are_rejected`) | exit 2, `malformed PDF: indirect objects overlap` |
   | `stacked-prev` | 1000 xref sections (under the 1024-section limit), each trailer's `/Prev` pointing at the next section hidden inside its own string; min(T/2, 30 MiB) filler bytes in the innermost string (open.rs `overlapping_prev_sections_are_rejected`) | exit 2, `malformed PDF: cross-reference sections overlap` |
   | `xref-entries` | one xref subsection of about T/20 entries (26 M at 500 MiB, 3.3 M at 64 MiB), all over the 2^21-entry limit | exit 2, `limit exceeded: cross-reference entries` |
   | `max-per-object` | max(1, ⌊T/P⌋) page pairs, P being one pair's two payloads (about 37.4 MiB): one page holding a string of 32 MiB − 4096 bytes, one holding a dictionary of 2^19 − 1024 entries (just under 2^20 objects in one parse); 13 pairs (486 MiB) at 500 MiB | exit 0 |
   | `dense-kids` | min(T/128, 1 000 000) distinct, non-overlapping pages (the page limit at 500 MiB), each padded with a string to about T/pages bytes | exit 0 |
   | `long-comment` | a one-page file whose catalog dictionary holds one comment line of about T bytes before `/Pages` | exit 0 |
   | `memory-cap` | `long-comment`'s file, run under `JPDF_MEM_CAP_MIB=129` (jpdf-cli's floor: the soft cap is 1 MiB, so the read of a 64 MiB file is already refused) | exit 2, `limit exceeded: memory` |
   | `cache-history` | #146's history: 16 array pages whose integer arrays double from 1024 items to 2^20 − 2048 (ten pages) and stay there (six), each array's vector growing by doubling while it is parsed and the page then held in the resolve cache; then string pages that double from 1 MiB to 32 MiB − 4096 bytes and stay there while they fit in T; a header comment pads the rest (about 7.3 M objects, under the 20 M per document) | exit 0 |
   | `many-small` | 19 pages, each one array of 2^20 − 2048 one-byte names (`/a`, two file bytes and one heap block each): about 19.9 M objects, the most whole pages under the 20 M objects-per-document limit, so the C allocator's per-block overhead, which the counter doesn't see, is largest per counted byte; a header comment pads to T | exit 0 |

   `nested-strings`, `shared-body`, `stacked-prev`, `cache-history` and `many-small` reach their
   target through a comment line after the header that the engine never lexes (objects are found
   through the xref): there the size stresses reading and holding the file, while the attack
   itself is the structure after it. The other five classes are their target size.

   Not a case yet: #517's harness case for a moving reallocation (PR #551 R1.4,
   specs/core/memory-charging.md item 5), one vector that doubles past 128 MiB while the counted
   bytes are near `S`. No buffer on the `jpdf-cli info` path grows past 128 MiB today: the
   growing ones are bounded by the per-parse limits (2^20 objects of 32 bytes in one vector,
   32 MiB of string bytes), the 2^21 cross-reference entries (12 bytes each) and the
   1 000 000 pages (the page list and the set of pages seen), each to 32 MiB or less, and the
   file buffer is reserved at the file's size, not grown. The counter charges a
   reallocation's growth only, so the copy's overlap shows only in the OS peak, which every
   case checks. The case is #839, deferred until the first code that grows such a buffer
   (ADR 0017, Requirements on future callers 3).
5. **Runs and verdicts.** Each file gets one run, `jpdf-cli info <absolute path>`, with the
   judge's 20 s `info` limit, through `jpdf_bench::engine::run_child_env` as in the nightly (its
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
   shape is no report. The counted peak is `P`; the OS peak, on Linux, is `K` × 1024.
   **The baseline** `ops/metrics/limits-peaks.json` (in the repository the command runs from;
   at most 1 MiB):
   ```json
   {"schema": 1, "linux": {"64": {"nested-strings": {"counted": 105383936}, …}, "500": {…}},
    "macos": {…}}
   ```
   The top-level members are `schema` (1) and the platforms `linux` and `macos`; a platform's
   members are `--mib` values in ASCII digits without a leading zero; every member under one is a
   case with exactly `{"counted": N}`, `N` a plain `u64`. Anything else anywhere in the file
   (another schema, a missing one, another platform key, a `--mib` key that isn't digits or has a
   leading zero (`00`, `064`), a string or negative number, another member) is a tool failure,
   and so is a missing file. The host's platform is `linux` or `macos` (another OS reads no
   entry). A case whose verdict is `pass` then gets the first of these that applies, in this
   order, or stays `pass`:
   - `no_report`: no report line, or on Linux one without a `VmPeak` number;
   - `wrong_cap`: the reported cap is not the one the case runs at (129 MiB for `memory-cap`,
     `H` = 1536 MiB for the others), so neither a wrong variable nor a raised default `H`
     passes;
   - `no_allocator`: a counted peak of 0 (the allocator isn't installed);
   - `over_ceiling`: on Linux, an OS peak over 2 GiB − 64 MiB = 2 080 374 784 bytes (exactly
     that passes);
   - `no_baseline`: the baseline has an entry for the platform at this `--mib` but not the case;
   - `over_baseline`: a counted peak over `B + B / 10 + 1 MiB` for the case's baseline `B`
     (integer bytes, the division rounding down; exactly that passes).
   With no entry for the platform at this `--mib` (a local run at another size), the last two
   are not checked and stderr says so first. The committed file holds `linux` and `macos` at 64
   and 500 for every case, measured for #517 on Linux in a `rust:1.100.0` container (with the
   pinned 1.100.1 toolchain) and on the Mac mini (macOS 26). The counted peak of this
   single-threaded run is the same on every run of one build with one work-file path (the
   Linux reruns measured matched to the byte); raising a baseline is like weakening an assertion, so the PR says why (CONSTITUTION 14). The macOS footprint and its rules are ADR
   0017 task 9's.
7. **Results** `DIR/limits.json` (written to `limits.json.tmp`, then renamed; keys in this
   order):
   ```json
   {"schema":2,"target_bytes":524288000,"memory_limit_kib":2097152,"time_limit_ms":20000,
    "platform":"linux","baseline":true,"failed":0,
    "cases":[{"id":"nested-strings","bytes":524288000,"status":"pass","exit":2,"signal":null,"ms":444,
              "counted_peak":618219009,"os_peak":627470336,"baseline":618219009}, …]}
   ```
   `baseline` (top level) says whether the baseline had the platform's entry at this size;
   `counted_peak` and `os_peak` are null without a report (or, for `os_peak`, without a
   `VmPeak` number), and a case's `baseline` is null when there is none for it. `failed`
   counts cases whose status isn't `pass`; those cases also carry `stderr` (lossy UTF-8, or
   `cannot start jpdf-cli`). stderr gets one line per case (with its counted peak and
   baseline) and a summary line.
8. **Exit codes:** 2 usage; 1 a tool failure (no `tools/jpdf-cli/Cargo.toml` under the
   working directory, build, probe, watchdog, the baseline file missing, unreadable, over
   1 MiB or malformed, work directory, a file write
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
  lower is `over_baseline`. The lookup under the wrong platform or `--mib` key
  (`baselines_are_keyed_by_platform_and_target`, which also refuses another platform key and a
  `--mib` key that isn't digits). The baseline file: exactly 1 MiB is read, one byte more is a
  tool failure, and so is no file (`the_baseline_file_is_capped_at_one_mib_and_required`). The
  reported cap: exactly the case's passes, one byte either way is `wrong_cap`.
- Loops: the generators loop over counts derived from T (at most about 26 M xref entries,
  written 4096 at a time) and over fixed counts; none reads input. The report parser reads the
  kept 4 KiB of stderr; the baseline parser is `jpdf_testgen::json`'s (depth-bounded).
- Time: about 12 s for the first seven cases at 500 MiB on a Linux dev machine (writing 3.5 GB
  plus the runs); the three memory cases add about 3.5 s of runs (2.3 s, 1.3 s and 0.02 s in a
  Linux container on the Mac mini). Each run is bounded by its 20 s limit.

## Security
- Inputs: the two flags, the baseline file (a repository file, parsed strictly: item 6) and
  `jpdf-cli`'s stderr (its report line, parsed exactly). The files are generated, never read from the corpus, so the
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
    in-process on every case's file and needs every verdict to be `pass`; a generator that
    writes a small file fails the size check.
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
    the CI runs need fails `the_committed_baseline_covers_every_case` (linux and macos at 64 and
    500).
  - Still passing: a hostile allocation history that no case reproduces (ADR 0017
    Verification), and a counted peak that grows by less than 10 % + 1 MiB.
- What the tests can't see: the real peaks and times under the release build. The `ci linux`
  run at 64 MiB on each PR and the nightly at 500 MiB (both on Linux under the 2 GiB limit)
  measure them against the baseline and the ceiling.

## Accessibility
Not applicable (developer tool).

## Platforms
Linux applies the 2 GiB limit; macOS refuses `RLIMIT_AS`, so there the runs go without it
(item 2) and the OS peak is not read (`jpdf-cli`'s report has no `VmPeak` there; the footprint
is ADR 0017 task 9's). The judge runs on Linux. The baseline is per platform: the counted peaks
of the two differ by a few hundred bytes (the work file's path and the platform's runtime:
183 bytes for nine cases and 234 for `memory-cap` in the committed file), which the 1 MiB term
covers.

## Performance
About 16 s at 500 MiB, about 5 s at 64 (item "Limits"). Disk: one file of ≤ 512 MiB at a time.

## Tests
`xtask/src/limits/tests.rs`: `parses_flags_and_defaults`, `usage_errors`,
`every_case_ends_as_expected_on_the_engine`, `the_valid_classes_have_their_page_counts`,
`default_size_parameters_sit_where_the_spec_says`, `max_per_object_fits_at_every_size`,
`every_case_reaches_its_size_at_the_bounds`,
`the_size_check_is_exact_at_both_ends`, `verdicts_follow_the_spec`,
`each_file_is_fresh_and_removed_after_its_run`, `an_unwritable_file_is_a_tool_failure`,
`results_json_has_the_spec_shape`, `run_with_a_fake_cli_writes_the_results`,
`the_cases_are_the_spec_list`, `the_small_object_classes_sit_under_the_object_limits`,
`the_report_line_is_parsed_exactly`, `memory_rules_hold_at_their_exact_boundaries`,
`baselines_are_keyed_by_platform_and_target`, `the_committed_baseline_covers_every_case`. The
`ci linux` step: `xtask/src/ci_linux.rs` `limits_outcomes` and the step order tests. The nightly's exit
codes with the limits cases: `xtask/src/nightly/tests/driver.rs`
`exit_codes_with_the_limits_cases` (specs/tooling/nightly.md items 10 and 15).
