# 24. A compiled-read gate pins each configuration cell and each coverage clause with a fixture

Status: proposed (design issue #658; escalated from #225 / PR #656). A design ADR merges 24
hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/TICK.md §8 step 5).

## The problem class
PR #656 (#225, from #115 item 1) adds the third not-shipped check of specs/tooling/arlington.md
item 10: `tools/arlington/tests/shipped_reads.rs` runs `cargo check` on every shipped package
and requires each file rustc's dep-info lists to lie inside the reading unit's own package. It
reached the 4-round cap of ADR 0010, and its round 5 final check reported R5.1, with S4.3 still
open, so ops/TICK.md §4 step 6 sent it to design. The ledger is linked from the escalation
comment on #225 (https://github.com/jacobdam/jpdf3/issues/225#issuecomment-7255474323):
rounds 1 to 4 on PR #656, then the round 5 final check
(https://github.com/jacobdam/jpdf3/pull/656#issuecomment-7255463236 and
https://github.com/jacobdam/jpdf3/pull/656#issuecomment-7255463526).

The check's code converged by round 4: the read cap, the non-blocking open, the dep-info
parser, the crate-root and member controls and the per-unit failure arms were fixed with a
test, some over two or three rounds (the member control: S1.3, S2.4, S3.2; the FIFO handling:
S1.1, S2.2, R2.2; the cap test: R1.2, R2.1), and no finding on them was open at round 4 except
those deferred to #657 (R2.1, R2.2, S2.1, R1.6). Two kinds of finding were still drawing
majors in round 4, and they are the class:

1. **The coverage text.** The "Not seen" list of item 10, and the sentences about the check's
   own limitations, drew a finding in every round: R1.1 and S1.2 (code that the checked builds
   don't compile), R1.4, S2.5, S3.3, R4.1, S4.2 and R5.1 (where a copy of a vendored TSV goes
   unseen), R3.1 and S4.1 (what a FIFO in the cache does). Ten findings, seven of them majors
   for a false statement.
2. **The configuration cells.** The check runs a cross product: two profiles (dev, release),
   three feature modes (`--all-features`, the default features, `--no-default-features`) and
   two package-set modes (all shipped packages together, and each package alone, one run per
   package), 12 cells. R1.1 and
   S1.2 found missing profiles and feature modes, S2.3 the missing standalone set, S3.1 and
   S4.3 fixtures that more than one cell compiles, so a mutant that drops one cell passes
   every test. S4.3 is open: the final check accepted its regrade to minor and the second
   reviewer rejected it ("stays major").

Both are one class: **a claim about what a layered, configuration-dependent check sees, stated
in prose or tested by a fixture that several configurations satisfy, so the claim is argued
per round instead of run.**

## Why point fixes don't converge
- **The text.** "Not seen" describes the complement of three mechanisms at once: the word
  scan, the blob-id scan (both in `tools/arlington/tests/model.rs`, which skip a crate's
  top-level `tests` and `target`) and the compiled check (which allows any read inside the
  reading unit's own package). Each fix reworded a clause by reasoning about one mechanism,
  and the next reviewer built an input through another: S3.3's fix said a whole copy under
  `crates/` is flagged by its blob id, which R4.1 and S4.2 broke with a copy in `tests/`; the
  round 4 fix dropped the "own package" condition, which R5.1 broke with a read from another
  package's `tests/`. The FIFO sentence went from a borrowed security exclusion (R3.1) to an
  untested claim about every cargo build (S4.1). No round ran the input a clause is about, so
  each wording was as good as the reviewer's model of the scans.
- **The cells.** Each fix added an axis (round 1: profiles and feature modes; round 2: the
  standalone set) or a fixture for one, and each fixture was compiled by more than one cell:
  the six round 1 cases run in a one-package workspace, where the joint and the standalone run
  are the same build; round 2's `leaf` read compiled in both standalone default and
  no-default builds (S3.1); round 3's `leaf` read compiles in the standalone default build of
  both profiles (S4.3). The missing decision is what "the check runs cell X" means as a test:
  until each cell has a read that only it compiles, dropping that cell is invisible, and the
  next reviewer finds the next such cell.

## The invariant
1. The compiled check runs a fixed, named set of **cells**, each a profile, a feature mode and
   a package set. For each cell, a fixture read that **only that cell compiles** gives exactly
   one finding, and the same read gives no finding when that cell alone is skipped. A cell for
   which no such read exists is subsumed by the others: it is not run, and the spec says which
   cells cover it.
2. Each clause of item 10's "Not seen" list and each limitation sentence of item 10 (the text
   whose findings didn't converge; the clauses of what each check finds keep the tests the
   spec's Tests section names) names an input case, the item 10 checks it is about, and the
   fixture that runs it. Item 10 has four checks: the resolved-graph check (`cargo tree -i
   jpdf-arlington`), the word scan, the blob-id scan and the compiled check. A clause about
   a case none of them sees names all four; one about a case outside the graph check's input
   (no shipped crate depends on `jpdf-arlington`) names the other three. The fixture runs the
   checks the clause names on one fixture tree: a "Not seen" clause is pinned by a fixture
   with no finding, and its nearest seen neighbour by one with a finding. A clause that no
   fixture can build says so in the text, with the reason (such as what the linker reads,
   since `check` doesn't link), and claims nothing more. Until task 2 merges, item 10's text
   as task 1 leaves it is exempt from this point (not from being true).

So R5.1's case is two fixtures: a whole TSV copy in a crate's own `tests/`, read by that crate
(no finding), and the same copy read from another package (one finding).

## Enforcement
1. **Types.** The cells are a type in the test file, a product of three enums (profile, feature
   mode, package set), and the check iterates that type's list. The test that pins the cells
   maps each cell to its fixture read with an exhaustive `match` (no wildcard arm), so adding
   an axis value does not compile until its arm exists, asserts that the mapped files are
   distinct (so a new arm can't reuse another cell's read), and pins the number of cells as a
   literal (12), not from the implementation's list (as S1.7 pinned the cap).
2. **A gate.** The fixtures are `cargo nextest` tests of `jpdf-arlington`, which `cargo xtask
   ci` and CI run; no protected file changes. A coverage-text fixture runs the scans and the
   graph check of `model.rs` and the compiled check on one tree, so they must be callable
   from one test binary on a given root (a shared `tests/` module, for example; at
   `be0d54b` the graph check is tied to `repo_root()`); that move changes no assertion.
3. **A measurement:** none; the property is which inputs give a finding, which the fixtures
   assert directly.
4. **Reviewer vigilance.** No type ties a prose clause to a test, so the spec names each
   clause's fixture by its test name, and P13's "Reviewers check" line asks for it.

## Verification
- **The cells.** One fixture workspace: shipped packages `a` and `l`, and two dependencies
  outside the shipped set, `j` and `z`. Each of the 12 reads is of a different outside file
  (`<profile>-<set>-<mode>.txt`) under `cfg(all(<p>, …))`, with `<p>` `debug_assertions`
  (dev) or `not(debug_assertions)` (release):
  - `j` has features `a`, `l`, `d`, `x`; `a` depends on `j/a` and `l` on `j/l`, always;
    `a`'s default feature `ad` enables `j/d`, and its other feature `ax` enables `j/x`. The
    joint reads are in `j`: all features `all(a, l, d, x)`, default `all(a, l, d,
    not(x))`, no default `all(a, l, not(d), not(x))`. No standalone build has both `j/a`
    and `j/l`.
  - `z` has features `d`, `x`, `zf`; `a` depends on `z/zf` always, `l` on plain `z`; `l`'s
    default feature `ld` enables `z/d`, and its other feature `lx` enables `z/x`. The
    standalone reads are in `z`: all features `all(d, x, not(zf))`, default `all(d, not(x),
    not(zf))`, no default `all(not(d), not(x), not(zf))`. Every build that includes `a`
    turns on `zf`.

  The reads sit in dependencies, not in `l` itself, because `--all-features` on `l` turns on
  every feature of `l`, so a `not` of one of `l`'s own features compiles in no all-features
  cell (round 1 of PR #659 reproduced that). Checked by hand on 2026-11-29 with cargo
  1.100.1 and resolver 3: each joint run and each standalone run of `l` (12 builds) reads
  exactly its own cell's file, and each of the 6 standalone runs of `a` reads none. The test
  runs each cell on its own and asserts it reports exactly its own file, then runs the whole
  check and asserts all 12. So a check that drops, merges or mislabels any one cell fails, and
  a fixture that two cells compile fails the single-cell run. That is 18 `cargo check` runs
  for the single cells and 18 for the whole check (6 × (1 + 2)), on four tiny crates; their
  time is not measured (PR #656's whole suite took about 8 s, as its round 2 and 4 reviewers
  report).
- **The text.** Each "Not seen" fixture asserts the empty result of the checks its clause
  names, and its
  neighbour asserts the one finding; closing a gap later fails its "Not seen" fixture, so the
  text and the code change together.
- **What broken implementation still passes:** a cell run with other flags that compile the
  same code on these fixtures (a release cell built as dev with `-C debug-assertions=off`),
  which is equivalent for what the check claims; a standalone mode that skips some packages
  but still builds `l` alone (by name, or by position: with the package list `a, l`,
  `.chunks(1).skip(1)` keeps `l`, while `packages[..1].chunks(1)` drops it and fails); a gap
  that no clause names,
  since the fixtures pin the clauses written, not every input (the reviewer's check below);
  and feature combinations outside the three modes, which the text lists as not seen.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #225 | superseded (closed as folded into #658, linking this ADR) | its work is tasks 1 and 2, which start from PR #656's reviewed diff |
| #657 | kept | R2.1, R2.2, S2.1 and R1.6 are test-strength and hardening items on the same file that this ADR doesn't decide; S4.3, added to it in round 4, is task 1's. The Planner orders it after task 1 (§9 step 2c). Its S2.1 fix (a fresh target directory or a timeout) decides the FIFO clause: task 2 marks that clause as one no fixture builds, with #657 as the reason, and #657's PR then removes the clause or gives it a fixture |
| #115 | kept (closed) | the source of #225; nothing left in it |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Arlington not-shipped check 2, redone to ADR 0024, part 1 of 2: PR #656's diff at its last reviewed commit `be0d54b` (branch `t/225-depinfo`), with the 12 cells as a type and the per-cell fixture workspace of Verification (closes S4.3). Item 10's coverage text ("Not seen" and the limitations) stays as it is at `be0d54b`, except that the whole-copy clause, which R5.1 and round 2 of PR #659 showed false, is replaced by one that names which checks miss the copy and points to the graph check's own bullet without restating it: "a whole copy, read only by its own lib or bin target through a path without the word "arlington" (which the word scan finds in a scanned reader), in a directory the word and blob scan doesn't walk (its bullet above lists what it walks), such as a crate's top-level `tests` or a `tools/` crate's: the word, blob and compiled checks don't see it, and only the resolved-graph check (its bullet above) can fail on that tree". Task 2 rewrites the rest, and P13 exempts the text task 1 leaves from naming fixtures until then. Strict lane, as #225's PR was. About 850 lines from PR #656 plus 250 to 350 for the cells (an estimate) | #658 |
| 2 | Arlington not-shipped check 2, part 2 of 2: item 10's "Not seen" list and limitation sentences rewritten as clauses that each name their checks and fixture (closes R5.1, scoped to the checks it is about, so a copy the graph check flags is not called unseen), the scans and the graph check of `model.rs` made callable on a fixture root from a module both test files share, and a "Not seen" fixture and a seen neighbour per clause (invariant 2). At `be0d54b` that text has about ten clauses (an edited copy, an embedded copy, a whole copy in an unwalked directory, another target, another feature combination, another profile setting, `cfg(test)`, a hard link, the linker, the first registry build script or proc-macro) and two limitation sentences (the FIFO in cargo's target directory, and the scan's "assumes a stable checkout: a file swapped for a symlink after the walk is followed", which is likely one no fixture builds, a race being the reason), so about 20 fixtures. About 150 lines for the move and 400 to 600 for the fixtures and the spec (an estimate) | #658, task 1 |

Two tasks, because one would pass ops/TICK.md §0's 1500-line cap (about 1650 to 1950 added
lines by these estimates).

Each task carries `Designed in: #225` and `Depends on: #658` (task 2 also names task 1), as
ops/TICK.md §8 step 5 says, so a task's PR over the 4-round review cap goes to the owner (§4
step 6's Exception).

## What reviewers check against
P13 in docs/PRINCIPLES.md, added by this ADR: "A gate's configuration cells and coverage
clauses each have a fixture". Its invariant is points 1 and 2 above, and its "Reviewers check"
line reads:

> a new configuration, axis value or package-set mode of the check has its cell and a read
> only it compiles (a read that two cells compile pins neither); a changed or new "Not seen"
> clause or limitation sentence in item 10 names its checks and its fixture pair, and the pair
> runs those checks (item 10's text as task 1 leaves it is exempt until ADR 0024's task 2
> merges); a closed gap turns its "Not seen" fixture into a seen one in the same PR; a sentence
> about what cargo or rustc does states only what the fixture or a command recorded in the PR
> reproduced.

Paths: `tools/arlington/tests/`, `specs/tooling/arlington.md`.

## Requirements on future callers
- A later axis of the compiled check (another target triple, a feature combination beyond
  the three modes) adds its values to the cell type and a fixture read per new cell, or
  states why a cell is subsumed.
- Once task 2 has merged, a change to item 10's "Not seen" list or limitation sentences (a new
  scan, a skipped directory, a gap closed) changes their fixtures in the same PR: a new clause
  gets its pair, a closed gap turns its "Not seen" fixture into a seen one.
- A limitation sentence about another tool (cargo, rustc) states only what was reproduced, by
  the fixture or a command recorded in the PR, never a general claim about that tool.

## Consequences
- Easier: a reviewer of item 10 checks a clause by reading its fixture, not by modelling three
  scans; a mutant that drops a cell fails a named test; the next axis (a target triple) has an
  obvious place to go.
- Harder: every coverage clause costs a fixture pair, and the cells test adds 36 cargo runs;
  the scans and the graph check move into a module both test files share.
- Not covered: inputs that no clause names (the text claims nothing about them, and a reviewer
  still has to notice a missing clause); whether the check's gaps matter (item 10 says that
  changing the rule needs the owner); the cargo-cache FIFO hang and the read-path tests, which
  stay in #657.
