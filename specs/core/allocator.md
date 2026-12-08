# The capped global allocator: `crates/jpdf-alloc` and its install in jpdf-cli

Area: engine
ISO 32000-2 clauses: none (process memory, not PDF syntax)
Journeys: none (no UI; protects every journey that opens an untrusted file)
Status: implemented

## Behavior
Issue #516, ADR 0017 task 7 (docs/adr/0017-memory-architecture.md §1, §4 and Verification;
principle P8). The owner's apply of #512 (PR #767) put the crate on main: `CappedAlloc`, the
`GlobalAlloc` over `std::alloc::System` in the protected `src/sys.rs` (CONSTITUTION 3's
allocator exception), with `new(cap)`, `lower_cap`, `cap`, `used` and `peak`. This task adds the
rest, none of it in `sys.rs`:

1. **`HARD_CAP`** (`H`) = 1536 MiB = 1 610 612 736 bytes, and **`MIB`** = 2^20, in
   `src/safe.rs` (`#![forbid(unsafe_code)]`), re-exported from `lib.rs` after
   `pub use sys::CappedAlloc;` (ops/judge/policy.py fixes `lib.rs`'s first lines; a comment
   keeps rustfmt from sorting the re-export above them).
2. **The gauge:** `impl jpdf_mem::Gauge for CappedAlloc` in `safe.rs`: `counted()` is `used()`
   and `hard_cap()` is `cap()`, so `jpdf-mem`'s soft cap `S = H − 128 MiB`
   (specs/core/memory-charging.md item 2) follows a lowered cap. Both are one atomic load: they
   never allocate and never call a meter (the `Gauge` rule).
3. **jpdf-cli installs it:** `#[global_allocator] static ALLOC: CappedAlloc =
   CappedAlloc::new(HARD_CAP)` in `tools/jpdf-cli/src/main.rs`. `main`, before it reads any
   argument:
   1. reads `JPDF_MEM_CAP_MIB` (item 4), and `JPDF_MEM_REPORT` only once the cap's value is
      valid, so with both malformed the cap's message is shown; each value is dropped as soon
      as it is parsed, before the cap moves. std copies each value (`std::env::var_os`) as it
      copies each argument: counted by the allocator, outside `jpdf-mem`, and bounded only by
      the OS's limits on the environment (on Linux and macOS, the same `ARG_MAX` that bounds
      the arguments). A long value (leading zeros) raises the live count by its length while
      it is held, so it raises the reported peak only when nothing later in the run goes
      higher;
   2. on a malformed value: the usage error, exit 2, and nothing else (no argument or file is
      read and no report is written);
   3. otherwise lowers the cap (`lower_cap`) and installs `ALLOC` as `jpdf-mem`'s gauge
      (`jpdf_mem::install`), then runs the command as before (specs/cli/jpdf-cli.md);
   4. with the report on, writes the report line (item 5) after the run, whatever its result.

   There is one thread when the cap moves, so no charge is in flight while it does (the race of
   #777 needs a second thread).
4. **The variables:**
   - `JPDF_MEM_CAP_MIB`: unset is `H`. A value of ASCII digits only (no sign, space, unit or
     other digit system; leading zeros allowed) naming at least **129** MiB is that many MiB,
     and a value above 1536 (however long: the parse saturates) is `H`. Anything else (empty,
     below 129, any other byte, not UTF-8) is the usage error
     `JPDF_MEM_CAP_MIB: expected a whole number of MiB, at least 129`. The floor keeps `S` at
     1 MiB or more, so the 128 MiB between `S` and the cap stays whole: it is where std's own
     copies (the argument list, which std copies before `jpdf-mem` sees it) and other
     allocations outside `jpdf-mem` fit (ADR 0017 §2). Below it, `S` would be 0 and those
     copies could reach the cap itself, where an infallible allocation aborts.
   - `JPDF_MEM_REPORT`: unset is off, exactly `1` is on; any other value (empty, `0`, `01`,
     ` 1`, `true`) is the usage error `JPDF_MEM_REPORT: expected 1`.
5. **The report** (one stderr line, after the failure line when the run failed):
   `jpdf-cli: memory: peak <P> bytes, cap <C> bytes`, where `P` is `ALLOC.peak()` and `C` is
   `ALLOC.cap()`. `P` is the high-water mark of the bytes the allocator charged: `sys.rs`
   charges a request before it calls `System`, and a request `System` itself refuses (an
   address-space limit below the cap) is charged and released again, so it can raise `P`
   without ever being handed out; on such a run `P` can be above `VmPeak`. On Linux followed by
   `, VmPeak <K> kB`, the `VmPeak:` line of `/proc/self/status`, read through a 16 KiB stack
   buffer, or `, VmPeak unknown` when the file
   can't be read or the line is missing, cut by the buffer's end, or not `VmPeak:`, spaces or
   tabs, digits and ` kB`. A read that fills the buffer keeps only its whole lines (up to its
   last newline), so a `VmPeak` line the buffer's end cuts is `unknown`, never a shorter
   number. Writing the line uses no heap buffer (`write!` to unbuffered stderr, the stack
   buffer), so `P` is the run's peak. `cargo xtask limits` reads it on every case
   (specs/tooling/limits.md item 6).
6. **The dependency gate:** `jpdf-alloc` joins the allowed set of
   `tools/jpdf-cli/tests/dependency_gate.rs` (specs/tooling/cli-dependency-gate.md). It depends
   only on `jpdf-mem` and holds no decode or raster code. The gate checks which packages are in
   jpdf-cli's graph and where they compile from, not which allowed crate depends on which: a
   new dependency of `jpdf-alloc` on another allowed crate is a reviewer check.

## Persistence
None: process memory only.

## Undo
Not applicable.

## Errors
| condition | exit | stderr |
|---|---|---|
| `JPDF_MEM_CAP_MIB` malformed or below 129 | 2 | `jpdf-cli: JPDF_MEM_CAP_MIB: expected a whole number of MiB, at least 129` |
| `JPDF_MEM_REPORT` other than unset or `1` | 2 | `jpdf-cli: JPDF_MEM_REPORT: expected 1` |
| a `jpdf-mem` charge refused under the (lowered) cap | 2 | `jpdf-cli: limit exceeded: memory` (task 5's mapping) |
| the allocator's own refusal at the cap, on an infallible allocation | abort | std's `memory allocation of N bytes failed`: a bug (ADR 0017 §2), each one a `crash` issue |

## Limits
- `H` = 1536 MiB; a front end lowers it, never raises it (`lower_cap` takes the minimum). Exact
  boundaries: `cap.rs` (alloc, realloc and alloc_zeroed up to the cap pass and one byte more is
  refused, at `H` and at a lowered cap; alloc_zeroed in child processes) and `memory.rs`
  (`1536` is `H`, `1537` and any larger number, however many digits, is `H`, `1535` is
  `H − 1 MiB`, `129` passes and `128` fails; `1537x` fails).
- `S = H − 128 MiB` is jpdf-mem's (specs/core/memory-charging.md); `cap.rs` checks it through
  this gauge at `S` and `S + 1`.

## Security
- Arithmetic: the MiB parse saturates (`saturating_mul`, `saturating_add`) and then clamps to
  `H`, so no value wraps to a small cap; the `VmPeak` parse is checked (`checked_mul`,
  `checked_add`) and an overflow is `unknown`. The counting arithmetic is `sys.rs`'s (owner's).
- What a broken implementation still passes:
  - a gauge that reports a constant or a stale count: `cap.rs` compares `counted()` with
    `used()`, checks `S` and `S + 1` against the live count, and again with 1 MiB more held
    (`counted()` 1 MiB higher, the room 1 MiB smaller) and after its free; cargo-mutants on the
    crate: 16 mutants, 16 caught (the 12 of audit 0008 and 4 of the gauge);
  - a jpdf-cli that never installs the allocator or the gauge: `memory.rs` reads the report
    (a peak above the file's size, a cap that follows the variable) and fails a valid file
    under `JPDF_MEM_CAP_MIB=129` with `limit exceeded: memory` while `160` passes it;
  - a report reading the wrong `/proc` number: on Linux, a `mem.rs` unit test requires the
    reader's `VmPeak` to lie between two full reads of `/proc/self/status` around it (the value
    only grows), and `memory.rs` requires it in bytes to be at least the counted peak; the line
    is tested exactly with `VmPeak`, with `unknown` and with none. Not reached by any test: the
    `Interrupted` retry of the read, and a real `/proc/self/status` over 16 KiB.
- Each rule of the variables has a should-reject and a near-miss case (`mem.rs` unit tests,
  `memory.rs`): `128`/`129`, `1536`/`1537`/`1537x`, `0`/`01`/`1` for the report, every listed
  malformed shape against `0160` (leading zeros pass).
- What these tests can't see: allocations outside the counter (the C allocator's overhead,
  stacks); `cargo xtask limits` measures them through `VmPeak` on Linux (specs/tooling/limits.md).

## Accessibility
Not applicable (no UI).

## Platforms
`VmPeak` is Linux-only (`/proc`); elsewhere the report ends after the cap. macOS's footprint is
to be measured by `cargo xtask limits` with `/usr/bin/time -l` (task 9), not by jpdf-cli. The macOS
helper and the web worker install `CappedAlloc` in later tasks (ADR 0017, Requirements on
future callers 1). The fuzz targets install it at `FUZZ_CAP` (1024 MiB, exported beside
`HARD_CAP`; ADR 0017 §1, #519) with its gauge (specs/tooling/fuzz.md item 2).

## Performance
Each allocation adds a few atomic operations (`sys.rs`). The report reads `/proc/self/status`
once, only when asked for.

## Tests
- `crates/jpdf-alloc/tests/count.rs` and `tests/cap.rs`: each installs `CappedAlloc` as the test
  binary's global allocator and holds exactly one test, so that no second test allocates beside
  it while it reads the counter. Another thread (most likely libtest's) still can: under load, 5
  runs of `count.rs` under libtest in 19 000 failed that way (#883). So `count.rs` has no libtest
  (`harness = false`; ADR 0032, P21). Its `main` reads its arguments first, through
  `tests/args/mod.rs`: filters, `--list`, `--format terse` (or `--format=terse`), `--ignored`,
  `--exact` and `--nocapture`, in any order and number, and nothing else (any other argument, a
  `--format` other than `terse`, or one that isn't UTF-8, exits 101 before any check). `--list`
  prints `every_method_is_counted_exactly: test` when the test is selected (not under
  `--ignored`; with filters, only when one matches, as a substring or exactly under `--exact`).
  Then it runs the checks on the process's only thread, and exits 0 only if every one passed (1,
  the check named on stderr, otherwise; 0 when it selects nothing). Every allocator call of the
  checks, setup calls included, goes through one helper (`Meter::call`) that reads the count and
  the peak right after the call and compares them exactly with the count read before plus the
  call's change, and the larger of the peak read before and that count. The steps: alloc,
  dealloc, alloc_zeroed, an alloc under the peak, realloc up and down, each that sets a new peak
  asking for the room below the old peak plus 100, 200 or 300 bytes; run three times, after a
  setup block of 0, 8 KiB and 64 KiB allocated and freed, so the blocks are at least that
  large. Those sizes depend on the process's history, so the same methods then run for fixed
  sizes: every power of two from 16 bytes to 1 MiB, one byte less and one more, and the three
  sizes seen under libtest (6 706, 10 645, 10 725). After its last read, the binary runs itself
  five times as a child: with `-Z unstable-options` it must exit 101 with nothing on stdout and
  only the argument's error on stderr; with `--list --format terse` print exactly the line above
  and exit 0 with nothing on stderr; with `--ignored` added print nothing and exit 0; and with a
  stdout whose reader is closed, `--list --format terse` must exit 1 with nothing on stderr and
  `--exact every_method_is_counted_exactly` exit 1 with its failure line on stderr (its output
  goes through writes that can fail, so a failed write to stdout makes it exit 1, not panic; a
  listing that selects nothing writes nothing and exits 0; the write of the final `ok` line is
  not tested). What `--list` prints comes from `Args::listing`, which the table checks, so a
  regression inside it that lists the test under `--ignored` (nextest would then skip it as
  ignored) fails there even when the run is skipped; that `main` writes exactly what it
  returns for the parsed arguments is reviewer vigilance (P21). The checks print `running 1 test`
  before their first read, so the `-Z` child's empty stdout shows that `main` refused the argument
  before calling `checks`; that every counter read is reached only through `checks`, after the
  arguments, is reviewer vigilance (P21). The children run with `JPDF_ALLOC_COUNT_CHILD` set and
  skip their own self-check, so a `main` that ran the checks first can't spawn without end.
  `tests/args_table.rs` (libtest, no counter) checks the argument reader, table-driven: each
  argument alone and combined, nextest's four argument lists exactly, filters with and without
  `--exact`, the listing of each `--list` line, and arguments outside the set (each alone, before
  and after a taken one, with exactly the error naming it; of two, the first). `cap.rs` keeps
  libtest (ADR 0032, Requirements on future callers): its exact reads come after its child
  processes, and no run failed at the load that failed `count.rs` (0 in 1 500). `cap.rs`: the cap
  is `H`; the gauge's two values and jpdf-mem's `S` and `S + 1` through it; alloc and realloc at
  `H` and `H + 1` (a refusal charges nothing and leaves the block); alloc_zeroed up to the cap and
  one byte past it in two child processes of the same test (at `H`, and at a cap lowered to 64 MiB
  above the count), each of which must abort with std's message naming the refused size (`SIGABRT`
  on Unix); `lower_cap` above the cap changes nothing; a cap lowered below the count refuses one
  byte, lets a shrink pass (a refused shrink would abort) and then passes exactly up to the new
  cap, for alloc and for realloc. The steps at `H` reserve address space and never write it.
- `crates/jpdf-alloc/src/safe.rs`: `H` is 1536 MiB.
- `tools/jpdf-cli/src/mem.rs` unit tests: the cap's clamp and floor, every malformed shape
  (also not UTF-8), the report variable, the cap read first (the report variable unread after
  a bad cap), the report line exactly in its three forms, the `VmPeak` parser on each shape
  (cut, missing, wrong unit, overflow), a line cut by a full buffer, and on Linux the reader
  against the kernel's own value.
- `tools/jpdf-cli/tests/memory.rs`: the report at the full cap; the cap variable through the
  report; a lowered cap failing a valid 2 MiB file with `limit exceeded: memory` and the report
  after the failure line; malformed values failing before the file is read (the file is
  missing, so a read would say `cannot read`), with no report. Its files are in fresh
  directories under Cargo's per-target temporary directory, removed after each test. The
  other jpdf-cli tests (`cli.rs`, `messages.rs`) remove both variables from the binary's
  environment.
- `tools/jpdf-cli/tests/dependency_gate.rs`: the allowed set includes `jpdf-alloc`.
