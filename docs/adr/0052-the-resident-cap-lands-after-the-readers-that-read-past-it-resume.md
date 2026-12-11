# 0052. The resident cap lands after the readers that read past it resume

Status: proposed (design issue #1160, ADR 0045 task 10, queued by the worker session of
2026-12-12 that sized it: comment
https://github.com/jacobdam/jpdf3/issues/1160#issuecomment-7630342912). Constrains the product
(the order of ADR 0045's tasks and what the resident-cap tasks must keep). A design ADR merges
24 hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's
last `/release`, unless the owner comments `/hold` (ADR 0011 §7;
ops/tick/design-technical.md step 5).

**Amends ADR 0045:** its task order (task 10, the cap, now lands after tasks 11 and 12, and
before tasks 6 and 13), its task 10, replaced by this ADR's tasks 1 to 3 (its `MemoryBudget`
terms by task 3, since PR #1291 deleted that type), and point 8's rebuild batch, which task 11
writes without the cap term, and point 6's scan commit points, to which task 11 adds commit
points inside the bytes the scan skips (both in Requirements on future callers point 1). Every
other point of ADR 0045 stands; where they differ, this ADR decides.

## The problem class
ADR 0045 orders its tasks so that task 10 (#1160: `Limits::max_resident_file_bytes`, the
segment pins, eviction, `NoRoom` and point 8's `LimitExceeded("resident file bytes")`) lands
before task 11 (#1161, the rebuild scan's commit points) and task 12 (#1162, the page tree
walk's commit points); both say `Depends on: #1160`, and task 13 (#1163, the digests) too.
Point 8's refusal counts the chunks of one segment, the reads between two commit points. Until
tasks 11 and 12 land, `open` has one commit point, its start (crates/jpdf-engine/src/lib.rs,
`open_store`: "the rerun reads the store again from the open's start, its only commit point"),
so the whole open is one segment. Task 10 landed first would refuse every open that reads more
than 64 MiB of distinct chunks, which ADR 0045 point 8 says opens ("a 300 MB file whose page
objects are spread over every chunk opens: the walk's segments are one node each") and its
Consequences don't list (they name only the chain read and a scan value with an unusable
`/Length`).

Measured against the generators of `cargo xtask limits` (specs/tooling/limits.md item 4), at the
nightly's default 500 MiB: `max-per-object` puts 13 page pairs in the file, each page
dictionary holding a 32 MiB − 4096 string or a 2^19 − 1024 entry dictionary inline
(xtask/src/limits.rs, `max_per_object`), and the walk resolves every page, so the open's one
segment reads about 486 MiB; `dense-kids` pads every page inline, and the walk reads the whole
file; the four `rebuild-` cases make the scan read the whole file, and `nested-strings`,
`shared-body` and `stacked-prev` start the rebuild too (an overlap, specs/core/rebuild.md item
1), whose scan reads their header comment of up to about T bytes. Each expects exit 0 or its own
error and would get `limit exceeded: resident file bytes`. A second finding (#1260, PR #1434, on
#1160 and #1435): `jpdf-cli`'s read-ahead floor is the whole file (`READ_AHEAD_FLOOR` in
tools/jpdf-cli/src/supply.rs), so past the cap its first answer would evict the chunks it had
just supplied.

The class: **a limit that counts per segment lands before the segments exist**, so it counts the
whole operation and refuses work the design says it allows.

## Why point fixes don't converge
No fix inside task 10 reaches both of ADR 0045's statements. Keeping the 64 MiB default refuses
the files above until tasks 11 and 12 land, and changes seven or more limits-harness
expectations to a refusal, which CONSTITUTION 14 allows only with a reason, while real files
over 64 MiB stop opening in the meantime. Raising the default, or not refusing, breaks point 8
(P1 clamps the cap to its default; a segment that evicts its own chunks reruns forever).
Changing the CLI's read-ahead alone doesn't help: the refusal is the store's, whatever the host
supplies. The missing decision is the order: the cap can only count segments once the readers
that read past it in one operation have commit points.

## The invariant
1. **The resident cap's refusal and eviction act on the stores `jpdf-engine` builds only once
   every reader `open` runs that can read more than `max_resident_file_bytes` in one operation
   has commit points**: the rebuild scan (#1161) and the page tree walk (#1162). Then the only
   reads refused are a single value larger than the cap (an object, with any comment inside it)
   and the cases ADR 0045's Consequences name (the chain read; a scan value with an unusable
   `/Length`). Bytes the rebuild scan passes between values (a comment, whitespace, junk) are
   never one segment past the cap (Requirements on future callers point 1), so refusing an open
   for them breaks this invariant.
2. **The cap is turned on once, with every expected result of `cargo xtask limits` at 64 and 500
   MiB kept,** except a case whose largest segment, read from its generator, exceeds the cap;
   each such case is named with that segment in specs/tooling/limits.md and expects `limit
   exceeded: resident file bytes` from then on. Today that is `long-comment` alone: its catalog
   object holds one comment of about T bytes (xtask/src/limits.rs, `long_comment`).

For a reviewer: a PR that makes an engine store refuse or evict while `open_store` still has one
commit point breaks (1); a scan that refuses `rebuild-entries` at 500 MiB for its header comment
breaks (1); a cap PR that changes a limits expectation other than `long-comment`'s, or without
naming the segment over the cap, breaks (2).

## Enforcement
1. **Types:** none for the order. A type can't say "lands after"; the order is in the issues'
   `Depends on:` lines, which the scheduler reads (ops/TICK.md §2 rule i). Task 1 keeps the
   store's cap off in every store the engine builds (a constructor only tests call), so its
   merge alone changes no open.
2. **A lint or gate:** none that catches an early cap. The Linux CI runs of the limits harness
   at `--mib 64` can't: every case file there is at most 64 MiB, the default cap, so no segment
   exceeds it whatever the commit points. The nightly at 500 MiB, and `re-resolve` (320 MiB) in
   `ci macos` on pushes to main, see it only after a merge. So invariant (1) is kept by the
   `Depends on:` lines, task 2's hand-run measurement at 500 MiB, and the reviewer.
3. **A measurement:** task 2 runs the limits harness at 64 and 500 MiB on one machine, on main
   and on its branch, with every case's result in its PR description (invariant (2)). After
   it, ADR 0045 task 6's starved-source harness (#1164, ordered after task 2 here) measures the
   cap in starved runs.
4. **Reviewer vigilance:** P30's reviewers (docs/PRINCIPLES.md) check the order through this
   ADR's tasks table and its two invariants; no new principle entry.

## Verification
- Task 1's unit tests are ADR 0045 Verification's cap cases on a store with the cap on: a
  segment whose chunks fill the cap exactly finishes and one chunk more is `LimitExceeded`,
  through a starved supply sequence and with every chunk held; held chunks at the cap evict
  nothing and one past evicts the least recently read unpinned chunk, never a pinned one; at a
  4-chunk cap with 3 chunks pinned and 1 named, the named chunk is taken and an unasked one is
  `NoRoom` with the store unchanged, and with one unpinned chunk held an unasked chunk evicts it.
- Task 2's PR shows `cargo xtask limits --mib 64` and `--mib 500` before and after, every case
  keeping its result but `long-comment` at 500 (invariant (2)), and a test that the scan's
  batch is cut at the cap (point 8).
- What a broken implementation still passes: a cap that counts only the chunks the current run
  read, not the segment's (a starved run then refuses later than the run with every chunk held).
  The limits harness supplies whole files and can't see it, nor can task 1's tests if they drive
  only one run per segment; ADR 0045 task 6's starved-source harness (#1164, after task 2) and
  its Verification cases catch it.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #1160 | closed by this ADR's PR; its work is tasks 1 to 3 below | the design issue; its body orders it before #1161 and #1162 |
| #1161 | kept | its `Depends on: #1160` is met when this ADR merges; it lands before the cap, with point 8's batch as `REBUILD_BATCH` chunks forward and Requirements on future callers point 1 |
| #1162 | kept | its `Depends on: #1160` is met when this ADR merges; it needs `DocState` (ADR 0045 task 3, merged), not the cap |
| #1163 | kept, after task 2 | the digests matter only once a chunk can be evicted and supplied again; the session that files this ADR's tasks adds `Depends on: #<task 2>` on its own line to #1163's body (tagged, no owner comment on it) |
| #1164 | kept, after task 2 | its harness opens files under "a resident cap of 4 chunks", and its `Depends on: #1161, #1162` no longer waits for the cap once #1160 closes; the session that files this ADR's tasks adds `Depends on: #<task 2>` on its own line to #1164's body (tagged, no owner comment on it) |
| #1435 | kept, before task 2 | it lowers the CLI's read-ahead floor once #1161 and #1162 land; task 2 depends on it so it measures the floor #1435 chose, and task 2's own read-ahead stop (at the cap or on `NoRoom`) is what keeps the cap from meeting a whole-file floor, whatever #1435 decides |
| #1260 | kept (closed) | its finding on #1160 (the whole-file read-ahead floor past the cap) is task 2's CLI item |

## Tasks
| # | Task (one issue, one PR, at most one new trait family, tool or crate) | Size (ops/TICK.md §0's estimate and split bound) | Depends on |
|---|---|---|---|
| 1 | Resident cap 1/3: ADR 0045 point 8 in `FileBytes` alone, off in every store the engine builds: a constructor taking a resident cap in chunks (only tests call it), the segment's pins and the recency (outside `DocState`), a method that ends the segment, eviction of the least recently read unpinned chunk in `supply`, `SupplyError::NoRoom` for an unasked chunk that would evict a pin, `LimitExceeded("resident file bytes")` when the segment's chunks plus the next read's exceed the cap; this ADR's Verification unit tests; specs/core/file-bytes.md. | about 400 lines of code, 900 in all | #1160, #1161, #1162 |
| 2 | Resident cap 2/3: the cap on: `Limits::max_resident_file_bytes` (64 MiB, P1's clamp and `all_fields` tests) passed to every store the engine builds; the segment ended at each commit point, `end` and `cancel`; the scan batch's cap term and its refusal (point 8); `jpdf-engine` passing `NoRoom` on; `jpdf-cli`'s read-ahead stopping at the cap or on `NoRoom`; specs/core/supply-loop.md, specs/cli/jpdf-cli.md (Reading FILE step 4) and specs/tooling/limits.md (`long-comment` at sizes past the cap); the limits harness at 64 and 500 MiB (invariant (2)). | about 250 lines of code, 650 in all | task 1, #1435 |
| 3 | Resident cap 3/3: P8's side (specs/core/memory-budget.md): the resident chunks, a cross-chunk copy and the undo log (ADR 0045 point 4's bound) as named limits-harness cases with their baselines, in place of ADR 0045 task 10's `MemoryBudget` terms, which PR #1291 deleted (P8: no model). | about 200 lines of code, 450 in all | task 2 |

Each task issue carries `Designed in: #1160` and `Depends on:` lines
(ops/tick/design-technical.md step 5).

## What reviewers check against
No principle entry is added or changed. P30 (docs/PRINCIPLES.md, ADR 0045) governs
`crates/jpdf-syntax/`, `crates/jpdf-cos/` and `crates/jpdf-engine/`; P8 governs the memory
side; reviewers of tasks 1 to 3 and of #1161 check this ADR's invariants and Verification with
them.

## Requirements on future callers
1. **The rebuild scan (#1161)** lands with point 8's batch as `REBUILD_BATCH` chunks forward,
   with no cap term; task 2 adds "at most the cap in chunks minus the chunks the segment has
   read" and its refusal. The scan also makes a commit point at least once per batch while it
   passes bytes between values (a comment line, whitespace, junk it skips), at the position it
   would resume from. A commit point inside a comment's line keeps a flag that it is inside the
   comment, and the rerun moves `floor` to the line's end when it finds it (specs/core/rebuild.md
   item 2), so a rerun from it finds no header the run with every chunk held would not (P30):
   `shared-body` holds such headers on one comment line. So a top-level comment never makes one
   segment: the `rebuild-` cases, `nested-strings`, `shared-body` and `stacked-prev` keep their
   results under the cap (invariant (1)).
2. **The page tree walk (#1162)** keeps one node per segment, as ADR 0045 point 6 says, so
   `max-per-object` and `dense-kids` at 500 MiB keep opening under the cap.
3. **A new reader `open` runs** before task 2 lands reads within invariant (1), or names its
   segments in its own ADR, as ADR 0045 point 6 asks.

## Consequences
- **Easier:** the cap is turned on over segments that exist, so ADR 0045 point 8's account of
  what opens holds from its first day, and the limits harness changes only where a single value
  is over the cap.
- **Harder:** until task 2 lands, nothing bounds the chunks a host supplies (as on main today):
  `jpdf-cli` holds the whole file, up to `max_file_size`, as it does now. Tasks 11 and 12 are
  written without eviction, so their tests can't show a rerun after an eviction; ADR 0045 task
  6's harness, after task 2, does. The scan's commit points inside skipped bytes (Requirements
  point 1) add work to #1161 that ADR 0045 didn't ask for.
- **Not covered:** the chain read over more than the cap and a scan value with an unusable
  `/Length` stay refused, as ADR 0045's Consequences say; `long-comment` at 500 MiB becomes a
  refusal (one catalog object of about 500 MiB).
