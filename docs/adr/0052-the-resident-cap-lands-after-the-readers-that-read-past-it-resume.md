# 0052. The resident cap lands after the readers that read past it resume

Status: proposed (design issue #1160, ADR 0045 task 10, queued by the worker session of
2026-12-12 that sized it: comment
https://github.com/jacobdam/jpdf3/issues/1160#issuecomment-7630342912). Constrains the product
(the order of ADR 0045's tasks and what the resident-cap task must keep). A design ADR merges
24 hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's
last `/release`, unless the owner comments `/hold` (ADR 0011 §7;
ops/tick/design-technical.md step 5).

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
file; the four `rebuild-` cases make the scan read the whole file. Each expects exit 0 (or its
own limit) and would get `limit exceeded: resident file bytes`. A second finding (#1260, PR
#1434, on #1160 and #1435): `jpdf-cli`'s read-ahead floor is the whole file
(`READ_AHEAD_FLOOR` in tools/jpdf-cli/src/supply.rs), so past the cap its first answer would
evict the chunks it had just supplied.

The class: **a limit that counts per segment lands before the segments exist**, so it counts the
whole operation and refuses work the design says it allows.

## Why point fixes don't converge
No fix inside task 10 reaches both of ADR 0045's statements. Keeping the 64 MiB default refuses
the files above until tasks 11 and 12 land, and changes four or more limits-harness
expectations from "opens" to a refusal, which CONSTITUTION 14 allows only with a reason, while
real files over 64 MiB stop opening in the meantime. Raising the default, or not refusing,
breaks point 8 (P1 clamps the cap to its default; a segment that evicts its own chunks reruns
forever). Changing the CLI's read-ahead alone doesn't help: the refusal is the store's, whatever
the host supplies. The missing decision is the order: the cap can only count segments once the
readers that read past it in one operation have commit points.

## The invariant
1. **The resident cap's refusal and eviction exist on main only once every reader `open` runs
   that can read more than `max_resident_file_bytes` in one operation has commit points**: the
   rebuild scan (#1161) and the page tree walk (#1162). The only reads still refused then are a
   single value larger than the cap (an object, a comment inside one) and the cases ADR 0045's
   Consequences name (the chain read; a scan value with an unusable `/Length`).
2. **The cap lands once, with every expected result of `cargo xtask limits` at 64 and 500 MiB
   kept,** except a case whose largest segment, read from its generator, exceeds the cap; each
   such case is named with that segment in specs/tooling/limits.md and expects `limit exceeded:
   resident file bytes` from then on.

For a reviewer: a PR that adds `max_resident_file_bytes`'s refusal while `open_store` still has
one commit point breaks (1); a cap PR that changes a limits expectation without naming the
segment over the cap breaks (2).

## Enforcement
1. **Types:** none. A type can't say "lands after"; the task order is in the issues'
   `Depends on:` lines, which the scheduler reads (ops/TICK.md §2 rule i).
2. **A lint or gate:** none new. `cargo xtask ci linux` and `ci macos` run the limits harness at
   64 MiB and the nightly at 500 (specs/tooling/limits.md item 1): a cap that lands too early
   fails there unless an expectation is changed, which (2) forbids without the named segment.
3. **A measurement:** the limits harness, run by the cap task at 64 and 500 MiB on one machine
   against main, with the results in its PR description (task 1 below). The starved-source
   harness (ADR 0045 task 6) measures the cap after it lands.
4. **Reviewer vigilance:** P30's reviewers (docs/PRINCIPLES.md) check the order through this
   ADR's tasks table; no new principle entry.

## Verification
- Task 1's PR runs `cargo xtask limits --mib 64` and `--mib 500` before and after its change and
  shows every case's result. Cases whose largest segment is over the cap at 500 MiB, read from
  the generators today: `long-comment`, whose catalog holds one comment of about T bytes
  (xtask/src/limits.rs, `long_comment`), and any `rebuild-` case whose padding comment the scan
  of task 11 reads between two commit points (Requirements on future callers point 1). Every
  other case keeps its result.
- What a broken implementation still passes: a cap that counts only the chunks the current run
  read, not the segment's (a starved run then refuses later than the run with every chunk held).
  The limits harness supplies whole files and can't see it; ADR 0045 task 6's starved-source
  harness and its Verification cases (a segment filling the cap exactly finishes, one chunk more
  is refused, in both runs) catch it.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #1160 | closed by this ADR's PR; its work is task 1 and task 2 below | the design issue; its body orders it before #1161 and #1162 |
| #1161 | kept | its `Depends on: #1160` is met when this ADR merges; it lands before the cap, and point 8's batch is `REBUILD_BATCH` chunks forward until then (Requirements on future callers point 1) |
| #1162 | kept | its `Depends on: #1160` is met when this ADR merges; it needs `DocState` (ADR 0045 task 3, merged), not the cap |
| #1163 | kept, after task 1 | the digests matter only once a chunk can be evicted and supplied again; this ADR's PR changes nothing in it, and the session that files task 1 adds `Depends on: #<task 1>` on its own line to #1163's body (tagged, no owner comment on it) |
| #1435 | kept, before task 1 | it lowers the CLI's read-ahead floor once #1161 and #1162 land; task 1 depends on it, so the cap never meets a whole-file floor |

## Tasks
| # | Task (one issue, one PR, at most one new trait family, tool or crate) | Size (ops/TICK.md §0's estimate and split bound) | Depends on |
|---|---|---|---|
| 1 | Resident cap 1/2: ADR 0045 point 8 in `FileBytes` and its callers: `Limits::max_resident_file_bytes` (64 MiB, P1's clamp and `all_fields` tests), the segment's pins and the recency (outside `DocState`), ended at each commit point, `end` and `cancel`; eviction of the least recently read unpinned chunk in `supply`; `SupplyError::NoRoom` for an unasked chunk that would evict a pin; `LimitExceeded("resident file bytes")` when the segment's chunks plus the next read's exceed the cap; the scan batch's cap term (point 8); `jpdf-cli`'s read-ahead stopping at the cap or on `NoRoom`; specs/core/file-bytes.md and specs/core/supply-loop.md; the limits harness at 64 and 500 MiB with this ADR's invariant (2) and Verification. | about 500 lines of code, 1,050 in all | #1160, #1161, #1162, #1435 |
| 2 | Resident cap 2/2: P8's side (specs/core/memory-budget.md): the resident chunks, a cross-chunk copy and the undo log (ADR 0045 point 4's bound) as named limits-harness cases with their baselines, in place of ADR 0045 task 10's `MemoryBudget` terms, which PR #1291 deleted (P8: no model). | about 200 lines of code, 450 in all | task 1 |

Each task issue carries `Designed in: #1160` and `Depends on:` lines
(ops/tick/design-technical.md step 5).

## What reviewers check against
No principle entry is added or changed. P30 (docs/PRINCIPLES.md, ADR 0045) governs
`crates/jpdf-syntax/`, `crates/jpdf-cos/` and `crates/jpdf-engine/`; P8 governs the memory
side; reviewers of tasks 1 and 2 check this ADR's invariant and Verification with them.

## Requirements on future callers
1. **The rebuild scan (#1161)** lands with point 8's batch as `REBUILD_BATCH` chunks forward,
   with no cap term; task 1 adds "at most the cap in chunks minus the chunks the segment has
   read" and its refusal. The scan says in its spec which bytes between two of its commit points
   it reads (a comment or junk between values is one segment unless it commits inside it), so
   task 1 can name the `rebuild-` cases its cap refuses.
2. **The page tree walk (#1162)** keeps one node per segment, as ADR 0045 point 6 says, so
   `max-per-object` and `dense-kids` at 500 MiB keep opening under the cap.
3. **A new reader `open` runs** before task 1 lands reads within invariant (1), or names its
   segments in its own ADR, as ADR 0045 point 6 asks.

## Consequences
- **Easier:** the cap lands on segments that exist, so ADR 0045 point 8's account of what opens
  holds from its first day, and the limits harness changes only where a single segment is over
  the cap.
- **Harder:** until task 1 lands, nothing bounds the chunks a host supplies (as on main today):
  `jpdf-cli` holds the whole file, up to `max_file_size`, as it does now. Tasks 11 and 12 are
  written without eviction, so their tests can't show a rerun after an eviction; ADR 0045 task
  6's harness, after task 1, does.
- **Not covered:** the chain read over more than the cap and a scan value with an unusable
  `/Length` stay refused, as ADR 0045's Consequences say; `long-comment` at 500 MiB becomes such
  a refusal (one catalog object of about 500 MiB).
