# 0032. A test binary without libtest takes a closed argument set, and every allocator call in a counter test is checked by the next read

Status: proposed (design issue #886; escalated from #883 / PR #885). Kind: product (the
tests of `crates/jpdf-alloc`, area `engine`; docs/PRINCIPLES.md P21). A design ADR merges 24
hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step 5).

## The problem class
One issue and one PR:
- #883: `crates/jpdf-alloc/tests/count.rs` failed once in a workspace run. It installs
  `CappedAlloc` as the binary's global allocator and compares exact differences of the
  process-wide counter around single allocator calls. Under libtest, another thread of the
  process (most likely libtest's main thread) sometimes allocated between two reads: PR #885
  reproduced 5 failures in 19 000 runs on macOS with 32 to 48 runs at once, with and without
  `--test-threads=1`.
- PR #885 ([round 1](https://github.com/jacobdam/jpdf3/pull/885#issuecomment-7445761013),
  [2](https://github.com/jacobdam/jpdf3/pull/885#issuecomment-7445878383),
  [3](https://github.com/jacobdam/jpdf3/pull/885#issuecomment-7446018170),
  [4](https://github.com/jacobdam/jpdf3/pull/885#issuecomment-7446164791) triage; the final
  check: [first reviewer](https://github.com/jacobdam/jpdf3/pull/885#issuecomment-7446213994),
  [second reviewer](https://github.com/jacobdam/jpdf3/pull/885#issuecomment-7446242285); the
  [escalation](https://github.com/jacobdam/jpdf3/issues/883#issuecomment-7446258229) on #883). Round 1 dropped a retry,
  which could pass a size-dependent miscount (S1.1), and made the binary `harness = false`, so
  that its `main` runs the checks on the process's only thread. The flake itself was then fixed
  and measured (0 failures in 20 000 runs at 48 at once).

Every later finding was of one of two kinds:
1. **The command line.** Without libtest, the binary reads its own arguments, and its comments
   and the PR said it takes "the part of libtest's command line that Cargo and nextest use"
   while accepting more of it. Each round found one more argument it read differently from
   stable libtest: `--skip --ignored X` (S2.1), values libtest refuses (S3.2), `--ignored` with
   `--include-ignored`, `--format json` without `-Z unstable-options` (S4.2), and in the final
   check `-Z unstable-options` itself, which stable refuses and the binary accepted.
2. **Unread allocator calls.** The fixed-size sweep added in round 4 (S4.1) made several
   allocator calls between two reads of the peak; a peak lowered by a free was then restored by
   the next allocation, or taken as the next case's baseline, and passed (S5.1).

The class: **a test that replaces libtest has no stated contract for its command line, and a
counter test has no stated rule for which reads follow which calls**, so reviewers grade both
against "whatever libtest does" and "whatever a mutant could hide", and each fix covers one more
case.

## Why point fixes don't converge
- The CLI: round 2 rewrote the parser as one pass, round 3 added value checks, round 4 added
  `-Z unstable-options` gating; each fix emulated one more piece of libtest's parser, and the
  next round compared another piece. Stable libtest's command line has dozens of options, some
  of them gated by toolchain channel, so emulation has no last case. The missing decision is
  which arguments the binary must take at all: a binary that takes only what its runners pass
  and refuses the rest has a finite contract.
- The reads: round 4 added sizes, and round 5 found that the new code read the counter after
  some calls but not others. The old `steps` function reads after every call; nothing said that
  this is a requirement, so the new code was free to batch reads. The missing decision is the
  rule itself: a read of both values after every allocator call, checked exactly.

## The invariant
1. **A closed argument set.** A test binary in this workspace declared with `harness = false`
   takes only these arguments, in any order and number: a filter (an argument that does not
   start with `-`), `--list`, `--format terse` (or `--format=terse`), `--ignored`, `--exact` and
   `--nocapture`. These are what the pinned tools pass on their own: `cargo test` (cargo 1.100.1)
   passes only the filters and options its user gives (nothing for `cargo test` or `cargo test -q`); `cargo nextest`
   (0.9.152) lists with `--list --format terse` and `--list --format terse --ignored`, and runs a
   test with `--exact <name> --nocapture`, plus `--ignored` for an ignored one (probed on a
   scratch `harness = false` crate, 2026-12-05). Any other argument (another option, another
   `--format` value, `--`, `-Z`, `--help`) makes the binary print an error naming that argument
   and exit with 101 before any check runs.
   Within the set: a test is selected unless `--ignored` is given (the binary has no ignored
   tests), and, when there are filters, only if one of them matches its name (holds it as a
   substring, or equals it under `--exact`). `--list` prints `<name>: test` for each selected
   test, one per line and nothing else on stdout, and exits 0. Without `--list`, the binary runs
   the selected tests and exits 0 only if every check of every one passed; a run that selects no
   test exits 0. A behavior of libtest outside the set is not a requirement.
2. **Every allocator call is checked by the next read.** In `crates/jpdf-alloc/tests/count.rs`
   (and in any test that later moves under this ADR, Requirements on future callers; not in
   `cap.rs`, which keeps libtest and reads the peak only once, at the cap),
   between the test's first and last read of the counter,
   every allocator call the test makes (setup calls included, such as a block allocated and
   freed to raise the peak) is followed, before the next allocator call, by a read of both
   `used()` and `peak()`. Each value read is compared exactly with the value the call must give:
   the count equal to the count read before the call plus the call's change (the block's size,
   minus it for a free, or the realloc's difference), and the peak equal to the larger of the
   peak read before the call and that expected count. Both expected values come only from the
   reads before the call and the call's size. Nothing between two reads allocates except
   the one call, and the checks run on the process's only thread.

## Enforcement
1. **Types:** in part. The task gives the test one helper that makes a single allocator call
   between two reads and returns them with the expected change (for example `measure(change,
   || ...)`), so a step is written as one call to it. Types can't forbid an allocation outside the
   helper: any std call may allocate, and a `harness = false` file is ordinary Rust.
2. **A lint or gate:** a test of the argument reader (below) runs in every `cargo nextest` run
   CI makes, and CI's nextest run fails if the binary breaks nextest's list or run protocol
   (a list nextest can't read is an error). No lint for invariant 2: it would be a text scan of
   Rust source, which can always be bypassed (P15; the owner's ruling on #151).
3. **A measurement:** mutation. `CappedAlloc`'s counting (`charge`, `release`, `used`,
   `peak`) is in the protected `crates/jpdf-alloc/src/sys.rs`, which no agent writes, not even
   as a scratch copy (the guard blocks any path ending in it). `cargo mutants` on jpdf-alloc
   mutates it in its own copy outside the checkout, and every mutant it makes must fail
   `count.rs` or `cap.rs` (16 of 16 caught when #516 merged, journal 2026-12-05/1325). That
   catches a wrong amount or a missed update; whether it makes a "peak lowered on a release"
   mutant depends on the tool, so invariant 2 does not rest on it.
4. **Reviewer vigilance:** P21's "Reviewers check" for an allocator call with no read after it,
   and for an argument handled outside the set.

## Verification
- The argument reader lives in one module of the test directory, which the `harness = false`
  binary includes, and which a libtest test file of the same crate also includes and checks,
  table-driven: every argument of the set alone and combined (nextest's four argument lists
  exactly, filters with and without `--exact`, `--ignored` with `--list`), and refused
  arguments (`-Z unstable-options`, `--format json`, `--test-threads=1`, `--skip x`, `--`,
  `--help`, `-q`), each refused. That table can't show what `main` does with the result, so
  the binary also checks itself: after its last counter read, it runs its own executable
  (`std::env::current_exe`) as a child twice, with `-Z unstable-options` (the child must exit
  101 and print no line of a check) and with `--list --format terse` (exactly
  `<name>: test` on stdout, exit 0), and fails if either differs. The task also runs the
  binary under `cargo nextest list` (one test listed), `cargo nextest run` and `cargo test`,
  and once with a check edited in a scratch copy to expect a wrong value (exit 1, the check
  named on stderr), and records all four runs in its PR.
- Invariant 2: `cargo mutants` on jpdf-alloc catches every mutant it makes, and the task's PR
  states both counts (made and caught). It also runs `cargo mutants` on jpdf-alloc with
  `count.rs` as the only test and states both counts of that run: `cap.rs` catches many of the
  same mutants on its own, so only the run without it shows a `main` that returns success after
  a failed check, as a drop in its caught count (a mutant that makes the allocator refuse aborts the
  process and counts as caught whatever `main` returns), against the count it states with a
  correct `main`. Because no agent can write a hand mutant of `sys.rs`, the structure is
  what holds the rest: every step goes through the one helper, which reads both values right
  after its call and checks them against values computed from the reads before it; a reviewer
  checks that no allocator call in the checks is made outside it (P21).
- What broken code still passes: a miscount only at sizes the test never uses (the size list
  is finite); a miscount that depends on the process's history in a way neither `steps` nor
  the fixed sizes reproduces; an allocator call made outside the helper, if review misses it;
  a `main` that runs the checks before reading its arguments only when the argument is one
  neither the self-check nor the table uses; and a `main` that exits 0 after a failed check, if
  a later change makes it so: the seeded run and the `count.rs`-only mutation run show it only
  when task 1 merges, and nothing on CI runs them again.
  A future Cargo or nextest that passes a new argument makes the binary fail with 101 (a loud
  failure, never a silent pass).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #883 | folded into task 1 (closed with a link to #886) | The flake is fixed by PR #885's approach, redone under invariants 1 and 2. |
| PR #885 | closed unmerged | Its open findings (round 5's `-Z` case, S5.1) are both answered by the invariants; its branch at d002f3d may be task 1's starting point. |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | `crates/jpdf-alloc/tests/count.rs` without libtest, under ADR 0032 (#883's flake): the binary from PR #885 (d002f3d: `harness = false`, the peak floors, the fixed sizes) with its argument reader reduced to invariant 1's set, in a module of `tests/` that a libtest table test of the crate also checks; the binary's self-check of its own two child runs (Verification); every allocator call followed by a checked read of both values (invariant 2), setup calls included; specs/core/allocator.md's Tests updated; P21's "Enforced by" updated; the counts of both `cargo mutants` runs on jpdf-alloc (all tests, and `count.rs` alone) and the four runs of Verification stated in the PR. About 750 lines. | #886 |

## What reviewers check against
P21, added to docs/PRINCIPLES.md:

> ## P21. A test binary without libtest takes a closed argument set; the counter test checks a read after every allocator call
> - **Invariant:** a test target declared with `harness = false` takes only filters, `--list`,
>   `--format terse` (or `--format=terse`), `--ignored`, `--exact` and `--nocapture` (what `cargo
>   test` and `cargo nextest` pass on their own), refuses any other argument with exit 101 before
>   any check runs, and exits 0 only when every check of every selected test passed or no test
>   was selected. In `crates/jpdf-alloc/tests/count.rs` (and any test that later moves under ADR
>   0032), every allocator call between the first and last read of the process-wide allocation
>   counter is followed, before the next call, by a read of the count and the peak, each
>   compared exactly with the count read before the call plus the call's change, and the larger
>   of the peak read before the call and that count. `crates/jpdf-alloc/tests/cap.rs` is outside
>   this second sentence: it keeps libtest and doesn't read both values after every call (it reads
>   the peak once, at the cap), measured stable under load (ADR 0032, Requirements on future callers).
> - **Decided in:** ADR 0032.
> - **Enforced by:** nothing yet; ADR 0032 task 1 adds the argument reader's table test and the
>   binary's self-check of its own child runs (a gate: both run in CI's nextest run), and the
>   one helper every step of `count.rs` goes through (types, in part). `cargo mutants` on
>   jpdf-alloc is the measurement. That no allocator call is made outside the helper, and that
>   `main` reads its arguments before any check, is reviewer vigilance.
> - **Reviewers check:** no argument outside the set is accepted, and every one outside it exits
>   101 before a check runs (`main` reads the arguments first); a difference from libtest outside
>   the set is not a finding unless the binary exits 0 for it; a failed check exits non-zero;
>   every allocator call in `count.rs`'s checks (setup calls included) is followed by a read of
>   both values before the next call, each checked exactly against values from the reads before
>   it; no retry of a counter check.
> - **Paths:** `crates/jpdf-alloc/tests/`, `specs/core/allocator.md`, `**/Cargo.toml`.

It governs the paths its `Paths:` line names.

## Requirements on future callers
- A new `harness = false` test target (in any crate, `tools/` or `xtask/`) uses the same argument
  reader, or one with the same set and the same table test; it never grows toward libtest's
  command line. A runner that needs a new argument (a new Cargo or nextest version) adds it to
  the set in a PR that names the tool, its version and the probe that showed the argument.
- A new test that compares exact values of the process-wide counter runs without libtest, under
  invariant 2. `crates/jpdf-alloc/tests/cap.rs` is the one exception and keeps libtest: its exact reads come after
  its child processes and none of 1 500 runs failed under the load that failed `count.rs`
  (PR #885). If it ever fails the same way, it moves under this ADR rather than getting a
  retry.
- A retry is never the fix for a counter test's miscount: it can pass a real, size-dependent
  miscount (PR #885 S1.1).

## Consequences
- Easier: a reviewer grades the binary's command line against a list of seven argument forms,
  not against libtest; a difference from libtest outside the set is not a finding unless the
  binary exits 0 for it.
- Harder: `cargo test --workspace -- <another libtest option>` (`--test-threads=1`, `--skip x`)
  fails on `count.rs` with 101. That is deliberate: the binary can't honor the option, and a
  loud failure is better than a silent pass. Run such a command with `--exclude jpdf-alloc`, or
  through nextest, which passes only the set.
- Until task 1 merges, `count.rs` on main keeps libtest and can still fail as in #883; the
  judge's nextest profile retries a failed test once (`.config/nextest.toml`, `retries = 1`).
- Not covered: allocations by code the test doesn't call (none exist on the process's only
  thread after the arguments are read), and a miscount at sizes the test doesn't use.
