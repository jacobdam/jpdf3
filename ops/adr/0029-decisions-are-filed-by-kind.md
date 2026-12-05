# 0029. Decisions are filed by the kind of what they constrain: product or process

Status: proposed (design issue #829; written in the owner's interactive session of 2026-12-05
at the owner's request, which asked for one PR holding this ADR and its implementation and for
the owner to run its review, not ops/tick/design-technical.md's tasks and window). A process
decision: it constrains where the design records live and what a Design: technical session
loads; it also constrains the product, since its lint (`xtask/src/decisions.rs`) is `tooling`
code and it sets what `docs/adr/` holds, so docs/adr/README.md lists it (PR #832 R3.1). Amends ADR 0001 (where an ADR is recorded), ADR 0011 §6 (one principles file) and ADR
0028's P17 (`Paths:`), and supersedes the ADR carve-outs of ops/areas.toml. Touches no
protected path: no file under `ops/judge/`, `ops/driver/` or `.github/` names `docs/adr/` or
`PRINCIPLES` (measured on origin/main at 25e3099).

## The problem class
The design records mix two kinds of decision: the PDF product (engine, apps, their tooling) and
the process that builds it (the scheduler, sessions, reviews, retros, capacity, the judge).
`ops/areas.toml` tells the two apart by `kind`; the records did not. Measured on origin/main at
25e3099 (#824 merged as #828):
- **docs/PRINCIPLES.md contradicted its scope.** Its header said each entry is "an invariant of
  the product's code or its `cargo xtask` tooling", but 7 of its 16 entries (P5, P6, P7, P9,
  P10, P16, P17: 19,591 bytes) are process; the 9 product entries (P1–P4, P8, P11–P14) are
  20,632 bytes, the header 1,245; 41,468 in all.
- **A Design: technical session loaded both kinds.** `next-session`'s `DESIGN_LOAD` gave every
  design pick all of docs/PRINCIPLES.md, whatever its ADR decides: the problem ADR 0028 fixed
  for ops/TICK.md, one level up. Its fixed load (ops/tick/design-technical.md 17,792 bytes, its
  spec 6,769, the template 2,878, ADR 0010 8,837, ADR 0011 §5 3,935, the principles 41,468) was
  81,679 bytes before the issue and its ledgers.
- **ops/areas.toml misfiled ADRs by a hand-kept list.** `docs/adr/` belonged to the `product`
  area, with ADR 0010, ADR 0011 and the template carved out to `process`. ADRs 0001, 0009,
  0012, 0014, 0015, 0018, 0019, 0020, 0027 and 0028 are process decisions owned as product
  files, so their PRs were laned as product changes (ops/tick/review.md, Lanes: PR #822's round
  1 answered `lane: strict, because docs/PRINCIPLES.md (owned by the product area engine)`
  for a process ADR).
- **References.** Live files named the 12 process ADRs and the template by `docs/adr/` path 34
  times in 13 files, and a process principle as `docs/PRINCIPLES.md P<n>` 4 times; records
  (journals, retros, audits, ADRs) named them 17 times in 15 files. No protected file names
  either.

The class: a design record's home said nothing about its kind, so a session loaded, and a
reviewer laned, by a home that was wrong for half the records.

## Why point fixes don't converge
Each carve-out in ops/areas.toml fixed one file (ADR 0010, ADR 0011, the template), and every
later process ADR (0012, 0014, 0015, 0018, 0019, 0020, 0027, 0028) landed in the product area
because nobody added the next line: a hand-kept exception list drifts, the lesson ADR 0028 drew
for restated rules. A `Kind:` field in each ADR with no move would need the same carve-outs for
the area of each file (areas own paths, not fields) and a second loader for the principles. The
missing decision is the rule that a decision's home follows its kind, so the area that owns a
path already knows the kind of every record under it.

## The invariant
1. **The rule.** A decision's kind is the kind (ops/areas.toml) of what it constrains. A
   decision that constrains both kinds is filed by what it mainly constrains, and the other
   folder's index names it (its cross-kind table: docs/adr/README.md for a
   process ADR, ops/adr/README.md for a product ADR; the moved ADRs carry it in their Kind column).
2. **The layout.** Product ADRs are `docs/adr/NNNN-<title>.md` and product principles
   docs/PRINCIPLES.md; process ADRs are `ops/adr/NNNN-<title>.md` and process principles
   ops/PRINCIPLES.md. The design template is `ops/adr/_TEMPLATE-design.md`: it is the form of
   a session's output, whichever kind the ADR decides. `ops/` already belongs to the `process`
   area, so ops/areas.toml lists no ADR path.
3. **Stable names.** ADR numbers form one sequence across both folders and principle IDs one
   sequence across both files; none is renumbered or reused, and a new one takes the next
   after the highest in either home or in an open PR (no file keeps that list: it would go
   stale and make a PR of one kind edit the other kind's index). `ADR NNNN` and `P<n>` stay
   valid wherever the record is. Each folder's README.md lists its ADRs; docs/adr/README.md
   also lists each process ADR this ADR moved out of it (0001–0028) by its `ops/adr/` path, so
   a record's old `docs/adr/` path resolves there. A later process ADR that constrains only the
   process is listed only in ops/adr/README.md, so its PR changes no product-area file (PR #832
   R1.1); one that also constrains the product gets a row in docs/adr/README.md's "Other
   process ADRs that also constrain the product" table too (clause 1), and a product ADR that
   also constrains the process one in ops/adr/README.md's "Product ADRs that also constrain the
   process" table. Live files name the current path;
   records (ops/PRINCIPLES.md P17's list: journals, pending lessons, retros, audits, numbered
   ADRs, `ops/proposals/`) keep the paths they were written with.
4. **Loading by kind.** A Design: technical session loads the principles file of its issue's
   area kind (for a `needs-design` PR, of the issue it closes); both when that kind is unknown
   (no linked issue, no listed `area:` label or more than one) or when the decision constrains
   both kinds. Workers and the reviewer brief keep choosing entries by `Paths:`, from both
   files.

Checkable from outside: `ls docs/adr ops/adr` shows no number twice; `git grep 'docs/adr/0011'`
outside the records finds nothing; the `Load:` list of `cargo xtask next-session` for a design
issue labeled `area:engine` names docs/PRINCIPLES.md and not ops/PRINCIPLES.md.

### Classification
Every ADR and principle on origin/main at 25e3099, by what it constrains:

| Record | Kind | Why |
|---|---|---|
| ADR 0001 | process | it decides how decisions are recorded and which instructions win; its spec-ambiguity order constrains the product, so docs/adr/README.md names it |
| ADR 0002–0008 | product | web and macOS E2E IDs and site, limits, fuzz project, Arlington model, limit clamping |
| ADR 0009 | process | severity labels, the scheduler's rule d and the owner-preview gate are process; its table grades threats to what ships, so docs/adr/README.md names it |
| ADR 0010–0012 | process | review rounds, session types and the scheduler, the light lane |
| ADR 0013 | product | it constrains `cargo xtask` tools that build and test the product (`nightly`, `ci`, `admit`: the `tooling` area); P4 with it |
| ADR 0014 | process | tests of protected files and the proposal life cycle (`ops/protected-tests/`, `ops/proposals/`); its runner is `tooling` code, so docs/adr/README.md names it; P5 with it |
| ADR 0015 | process | the Planner's reruns |
| ADR 0016, 0017 | product | backend selection, the memory architecture |
| ADR 0018–0020 | process | the retro, a milestone's exit path and lanes (P9 with it: it constrains how the Planner and labels order work, not the product), the owner feed |
| ADR 0021–0025 | product | lenient reading, the security handler, corpus rows, read-gate fixtures, tolerances |
| ADR 0026 | process (held by open PR #795) | it constrains the judge's checks (`ops/judge/`, the guard, CI), the `judge` area; see Requirements on future callers |
| ADR 0027, 0028 | process | the capacity split, instruction loading |
| P1–P4, P8, P11–P14 | product | docs/PRINCIPLES.md |
| P5–P7, P9, P10, P16, P17 | process | ops/PRINCIPLES.md |
| P15 | process (held by open PR #795) | as ADR 0026 |
| P18 | process | this ADR (process; also product, as ADR 0029: its lint and `docs/adr/`) |

## Enforcement
1. **Types:** none: the records are text, and a path can't carry a kind the compiler sees.
2. **A lint:** `cargo xtask check-instructions`, already a step of `cargo xtask ci linux`,
   adds `xtask/src/decisions.rs` (specs/tooling/check-instructions.md item 6): an ADR number in
   both folders; an index missing an ADR of its folder, or docs/adr/README.md missing a moved
   process ADR's `ops/adr/` path; a principle ID in both files; in a live file, a `docs/adr/<x>` or
   `ops/adr/<x>` reference to an ADR number that folder doesn't hold, or to a `_`-file or index
   that doesn't exist, and a `<file> P<n>` reference to a principle that file doesn't define.
   No CI file changes: the step exists. `cargo xtask next-session` routes by kind (clause 4),
   tested by `xtask/tests/next_session.rs` (`KIND_CASES`, both design picks).
3. **A measurement:** the fixed load of a design session, below (Verification); the retro's
   `cargo xtask metrics` already reports tokens per session type (ADR 0028).
4. **Reviewer vigilance:** which kind a decision constrains (ops/PRINCIPLES.md P18, Reviewers
   check): no lint can read what a text constrains.

## Verification
- `cargo xtask check-instructions` on this PR's tree: `ok`; before the references were
  rewritten it reported each stale one (ops/PRINCIPLES.md's `docs/adr/0009` and template
  paths, the missing indexes, and this ADR's spec reference before the ADR existed).
- `decisions` unit tests: a clean base and one case per problem, each giving exactly its line,
  with near misses (records, relative `../../ops/adr/` links, `xdocs/adr/`, placeholders such
  as `docs/adr/NNNN-title.md`).
- The design pick tests: no `area:` label → both files; `area:engine` → docs/PRINCIPLES.md;
  `area:process` and `area:records` → ops/PRINCIPLES.md; two labels → both.
- Load measured on this PR's tree (bytes): the fixed load of a design session is 63,388 for a
  product issue and 65,463 for a process issue, against 81,679 for every issue before (−22%
  and −20%). The other files grew to say the new rule: ops/tick/design-technical.md to 18,426,
  its spec to 6,985, the template to 3,406, the two principles headers together to 2,904, and
  P18 adds 2,548 to ops/PRINCIPLES.md. A session that loads both files (unknown kind, or a
  decision that crosses the line) reads 87,262, 7% more than before. (Measured at the commit
  that answers round 2 of PR #832; any later edit to these files moves them.)

What broken implementation still passes: a decision filed under the wrong kind (a product ADR
in `ops/adr/` with its index row) passes every check; so does a reference that names neither a
number nor a `_`-file (`docs/adr/` alone), a principle cited as `P<n>` without its file, and a
new number that an open PR already holds (the lint sees only the tree). A design session that reads the other
principles file when its decision crosses the line is instruction, not code.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #829 | closed by this PR | it asked for this ADR; the owner asked for its implementation in the same PR |
| #824 | kept (closed, merged as #828) | the dependency #829 named: it edited P17's `Paths:`, `DESIGN_LOAD`, CLAUDE.md and the lessons layout this ADR builds on |
| #795 (PR) | kept | it holds ADR 0026 and P15, which no other PR may take; Requirements on future callers |

## Tasks
None filed: the owner asked for the decision and its implementation in one PR (#829, the
owner's interactive session of 2026-12-05). This PR moves the 12 process ADRs and the template
to `ops/adr/` (contents unchanged: they are records), splits docs/PRINCIPLES.md into its product
entries and ops/PRINCIPLES.md, adds P18 and both indexes, drops the ADR carve-outs of
ops/areas.toml, rewrites the live references (CLAUDE.md's Decisions convention, AUTOMATION.md,
PLAN.md, ops/TICK.md, the `ops/tick/` design-technical, review, worker, planner and record
files, the template, `ops/protected-tests/manifest.toml`, the specs of design-technical,
next-session, check-instructions, issue-lint and protected-tests, and the `xtask` sources and
tests), routes `DESIGN_LOAD` by kind and adds the lint.

Named as later steps, not decided here:
- the same split for `xtask/` and `specs/tooling/` (the scheduler, metrics, dashboard and
  issue-lint code and specs are carved out of `tooling` path by path): it moves code the judge
  calls and changes `cargo xtask` routing, so it needs its own design issue;
- a separate repository for the process: CONSTITUTION 2 keeps every agent action in this
  repository, so it is the owner's decision alone.

## What reviewers check against
P18 (new, ops/PRINCIPLES.md):

> **P18. A decision is filed by the kind of what it constrains; numbers and IDs span both
> homes.** Every numbered ADR and every principle sits in the home of the kind of what it
> constrains [...]. ADR numbers form one sequence across both folders and principle IDs one
> sequence across both files [...]. A live file names an ADR, a folder's `_`-file or index, or
> a principle (`<file> P<n>`) in the home that holds it; records keep the paths they were
> written with.

Paths: `docs/adr/`, `ops/adr/`, `docs/PRINCIPLES.md`, `ops/PRINCIPLES.md`,
`xtask/src/decisions.rs`, `ops/areas.toml`. P17's `Paths:` and P16's now name
`ops/adr/_TEMPLATE-design.md` and `ops/adr/0009-…`; the other moved entries are unchanged.

## Requirements on future callers
- **PR #795** (ADR 0026, P15), open as this merges: it conflicts with this PR in
  docs/PRINCIPLES.md. Its decision constrains the judge (the `judge` area, kind `process`), so
  the session that merges main into it files the ADR as `ops/adr/0026-<title>.md` with its row
  in ops/adr/README.md (not in docs/adr/README.md: it was never there), and P15 in
  ops/PRINCIPLES.md; if it reads the decision as product, it says why in the PR.
- A new ADR or principle takes the next number or ID across both homes and the open PRs; a
  design PR names its kind in its Status line, and one that constrains both kinds adds a row
  to the other folder's index (that edit is the other kind's file, which is the point: both
  sides see it).
- A new session type or file that loads principles loads the file of its kind, and both only
  when its decision crosses the line (clause 4).
- A future area whose paths include `docs/adr/` or `ops/adr/` keeps the rule: the folder, not a
  carve-out, says the kind.

## Consequences
- A design session of one kind reads 20–22% fewer bytes before its issue (one that loads both
  reads 7% more); a process ADR PR that constrains only the process is laned by the
  process area that owns `ops/`, a product ADR PR by `product`.
- A reader of an old record follows `docs/adr/<file>` to docs/adr/README.md for a moved ADR, a
  step more than before; GitHub relative links inside the moved ADRs to product ADRs (and
  back) no longer resolve, since records are not rewritten.
- Writing a decision that spans both kinds needs a judgment call (what it mainly constrains)
  and a row in the other index.
- Not covered: the kind of a decision is not machine-checked; `xtask/` and `specs/tooling/`
  still mix both kinds (Tasks, later steps).
