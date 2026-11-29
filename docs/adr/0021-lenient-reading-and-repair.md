# 21. Every lenient read decides on its own what to recover, so each one is a new review

Status: proposed (design issue #567, queued by the Planner on 2026-11-29, ops/TICK.md §9 step 3,
design ahead for M1, and step 2a, an issue group). A design ADR merges 24 hours after the latest
of: its PR marked ready, its last `ai-review` success, the owner's last `/release`, unless the
owner comments `/hold` (ADR 0011 §7; ops/TICK.md §8 step 5). The owner's `/approve` ends the
window early.

## The problem class
CONSTITUTION 17 says read leniently and write strictly. PLAN.md §8 puts **repair** in M1, and
PLAN.md's risk table says real-world files break the spec constantly. ISO 32000-2 doesn't say
how a reader rebuilds a damaged cross-reference, so what jpdf recovers from has been decided one
case at a time:

- **#78** (audit 0001; PR #540, merged): five lenient reads, each with its own rule: update
  trailers that omit `/Root` or `/Size`, page leaves without `/Type`, xref offsets past the end
  of the file read as free, what sits at a `startxref` offset, hybrid files read from the table
  only. PR #540 ran 7 review rounds (rounds 1 to 4, a final check, a Design ruling and a design
  final check, then a final check). Its second reviewer found the budget or limit handling of
  one more exit path per round (S2.1, S3.1, S5.1, cited in the comment in `parse_section`,
  crates/jpdf-syntax/src/xref.rs; ops/LESSONS.md, Engine & security).
- **#556**: the lexing budget is overshot by up to 3 bytes on several token paths, with a
  success result; a 65-byte generation token reads as a plain integer at the top level of an
  object.
- **#558**: a `null` trailer value isn't read as absent (`/Encrypt null` gives exit 3), `/Prev 0`
  is fatal, `/Size` is stored but never applied.
- **#555**: an indirect `/Kids` is rejected (it is valid); the catalog and the `/Pages` node are
  never type- or cycle-checked, so lenient shape inference accepts a catalog as its own page.
- **#559**: behaviors of the same parser that no test pins (item 15: whether an older trailer's
  `/Encrypt` counts is unspecified).
- **#26**: the per-document object budget is the ceiling for very large documents; **#545**: a
  doc comment of the budget accessor PR #542 added.
- Filed with this issue for M1: **#571** (stream objects, with recovery when `/Length` is
  wrong), **#575** (cross-reference streams, hybrid files), **#576** (object streams), **#577**
  and **#578** (repair: rebuild the cross-reference by scanning, "following the rules the design
  in #567 sets").

The class: **the reader has no rule for which damage it recovers from, how, at what cost, and
how a caller learns of it.** Each lenient read picks locally between failing, reading null and
guessing, and each review asks again what a consensus engine does there. Repair, the largest
leniency, is about to be built on the same footing.

## Why point fixes don't converge
- PR #540 fixed each read where it was found. Each fix added an exit path (a look-ahead that
  classifies bytes, an early `Unsupported` or `Malformed`) whose bytes the lexing budget hadn't
  checked, and the next round found the next path. #556 found three more in code #540 didn't
  touch. The missing decision is a budget rule that covers every answer, not one more check.
- #78 item 3 chose "an offset past the end reads as free"; #577 will choose "an offset that
  doesn't hold its object starts a rebuild". Both are lenient, they disagree for the same input,
  and nothing says which wins.
- Nothing says whether a rebuilt view may replace part of a readable cross-reference, so #577
  and #578 would each pick a merge rule, and no one decides what a repaired file means for the
  writers of M5 (`annotate --save incremental`, ops/judge/CONTRACT.md §1) and the verifiers of
  M9 (`verify-signatures`, shadow attacks), whose code doesn't exist yet.
- No caller can tell a repaired document from an intact one, so no later layer can act on the
  difference.

## Reference-engine evidence
Generated files (a script in the session's scratch directory, not committed), run through
qpdf 12.4.2 (`qpdf --show-npages`, `qpdf --check`), mutool 1.28.6 (`mutool info`) and poppler
26.11.0 (`pdfinfo`) as external programs (CONSTITUTION 16), on 2026-11-29:

| Case | qpdf | mutool | poppler |
|---|---|---|---|
| no xref; `/Pages` defined twice, the later one with 2 kids | 2 pages | 2 | fails |
| the same, the earlier one with 2 kids | 1 page | 1 | fails |
| valid xref; one entry points at another object's header | rebuilds, 2 | rebuilds, 2 | rebuilds, 2 |
| valid xref; an unused entry's offset past the end | no rebuild | rebuilds | no rebuild |
| valid xref; a used entry's offset past the end, the object elsewhere in the file | rebuilds on use, 2 | rebuilds, 2 | 2, no warning |
| a one-section file with `/Prev 0` | warns, 2 | rebuilds, 2 | 2 |
| valid xref plus a later definition of `/Pages` (1 kid) that no xref lists | 2 (xref) | 2 (xref) | 2 (xref) |
| no xref; two trailers, the newer one's `/Root` has 2 pages | 2 | 2 | 2 |
| no xref, no trailer; a `/Type /Catalog` object | 2 | 2 | fails |

So, where the engines agree: the last definition of a number in file order wins; the newest
trailer's `/Root` wins, and a catalog object is the fallback; a readable cross-reference is used
as is, even when the file holds an unlisted later definition; and an entry whose offset doesn't
hold its object starts a rebuild. qpdf rebuilds when the bad entry is used, mutool when the file
is opened (it rebuilt for an unused entry too).

## Decision
1. **Two kinds of leniency, and nothing else.** Every deviation from ISO 32000-2 that the reader
   accepts is either a **tolerance** or the **rebuild**. Anything else is `Malformed`.
   - A **tolerance** is a deviation with one reading given the file's own cross-reference data:
     it never chooses between two objects for one reference. It is admitted only when it is
     listed in `specs/core/recovery.md` (task 1) with that reading, the reference engines that
     read it so (run as external programs on its fixture, with versions), its fixture and its
     nearest miss. Bytes the reader never reads (what follows an object's value, so a missing
     `endobj`) are not tolerances. A value the spec defines (a `null` entry is no entry,
     §7.3.7; an integer with leading zeros, §7.3.3) is not a tolerance either.
   - The **rebuild** is one forward scan of the file that replaces the whole cross-reference view
     (points 2 to 5).
2. **Precedence: a readable cross-reference is used as is; otherwise the scan replaces all of
   it.** `XrefDocument::parse` reads the `startxref` chain as today. It then checks every
   in-use entry: its offset must hold `N G obj` with the entry's number and generation, read in
   at most 64 bytes from the offset (an offset at or past the end fails; this supersedes #78
   item 3 once #577 lands). When the chain reads without a `Malformed` error and every check
   passes, the file's cross-reference is the view, and no scan runs: a later definition that no
   section lists stays hidden, as in every engine above. When either fails, the rebuild runs,
   and its table and trailer are the whole view: it is never merged with the sections that did
   read. Causes: no `startxref`; a `startxref` or `/Prev` offset that holds no section
   (`/Prev 0` included, #558 item 2), a section that fails to parse, a `/Prev` loop, overlapping
   sections; an entry that fails its check. An entry of type 2 (#575, #576) is checked through
   its object stream's own entry, and an index that doesn't hold its object is `Malformed` for
   that object only.
3. **Limits and unsupported features are final.** `LimitExceeded` and `Unsupported` from the
   chain read never start the rebuild (a scan after a limit error would spend the limit twice,
   CONSTITUTION 4). Until #568's design rules otherwise, a document with a non-`null` `/Encrypt`
   in any trailer the chain or the scan finds is `Unsupported("encrypted documents")`, as the
   chain read treats every trailer today (#559 item 15).
4. **The scan.** At most once per document, inside `parse`: a repair of a repair never runs.
   - It finds `N G obj` headers, parses each object it finds once and continues after the
     object's end (stream data skipped by #571's rule), so a header inside an object that
     parsed (in a string, in stream data) isn't found. The last definition of a number in file
     order wins, with its generation.
   - Trailer: `/Root` from the newest `trailer` dictionary (or, with #578, cross-reference stream
     dictionary) whose `/Root` resolves in the rebuilt table to a dictionary with `/Type
     /Catalog`, else the last such object in file order. The scan keeps the `/Root` of at most
     the newest `max_xref_sections` trailers it finds. With none, `parse` returns the chain
     read's error, so a file that can't be repaired fails as it does today.
   - Bounds, all existing ones and no new `Limits` field: every byte it lexes or searches (for
     `endstream`) is charged to the document's one lexing budget (`lex_budget_factor`,
     `lex_budget_slack`), which the chain read and the checks have already drawn from; every
     header it records counts against `max_xref_entries` (all headers, not only distinct
     numbers); every object it builds counts against `max_objects_per_document`; each parse has
     its usual per-parse limits; its containers go through `jpdf-mem` once ADR 0017 task 4
     (#513) has migrated jpdf-syntax (P8).
   - Its work is linear in the file's size: it lexes or searches each byte a bounded number of
     times, including where an object fails to parse and the scan resumes (an unterminated
     string or dictionary, fake headers nested in each other). #577's spec states the rule and
     the constant and tests them. A shape that breaks the bound still ends at the budget with
     `LimitExceeded`, never a hang.
   - **The budget covers every answer** (#556): every `Ok` that the chain read, a check, the scan
     or `resolve` returns comes after a budget check covering every byte it lexed.
5. **One view per document, fixed at open.** The rebuild happens inside `parse` only; after
   `parse` returns, the entries and the trailer never change (`resolve` takes `&self`, and
   neither is behind a `Cell` or `RefCell`). A body that fails to parse after its header
   matched is that object's `Malformed` error, never a new scan.
6. **The report.** `XrefDocument::recovery()` and `jpdf_engine::Document::recovery()` return a
   `Recovery`: the rebuild's cause (none, or one of point 2's), and the set of tolerance kinds
   seen, one bit per kind of one exhaustive enum (bounded: no per-object log). Each layer
   (jpdf-syntax, jpdf-cos, later the filters) adds its own kinds; a kind is set exactly when its
   tolerance changed what was read. `jpdf-cli`'s stdout and exit codes don't change
   (ops/judge/CONTRACT.md §1): a damaged file that the rebuild opens exits 0.
7. **The tolerances on main today**, which task 1 lists and records: `startxref` found in the
   last 64 KiB with bytes after it; an update trailer without `/Root` or `/Size`, taken from an
   older trailer; a page-tree kid without `/Type` inferred from its shape; a `/Count` that
   disagrees with the kids; an in-use offset past the end read as free (until #577 replaces it
   by point 2's check); a hybrid file's `/XRefStm` ignored (until #575 merges it, §7.5.8.4). New
   ones come with their issues: `/Size` lower than an in-use entry's number, read as listed
   (#558 item 3; the task checks qpdf and mutool); a stream `/Length` recovered by searching for
   `endstream` (#571); any shape #555 admits for the catalog or the `/Pages` node. A kid that is
   the catalog or one of its own ancestors is `Malformed` (#555).

## The invariant
For every input, `XrefDocument::parse` returns one of: an error; the file's own cross-reference
view, when the chain reads and every in-use entry holds its header, with `recovery().rebuilt`
unset; or the scan's view, with the cause set. The two views are never mixed, the view doesn't
change after `parse`, and the rebuild runs at most once. Every tolerance the reader applies is
listed in `specs/core/recovery.md` and sets its bit in `recovery()`; no other deviation from
ISO 32000-2 is read. All of it is bounded by limits that existed before the rebuild, and every
answer comes after a lexing-budget check of every byte lexed for it.

## Enforcement
1. **Types:** `XrefDocument`'s entries and trailer are plain fields set only in `parse`, and every
   method after it takes `&self`, so `resolve` can't change the view (point 5; true on main
   today: the cache, the spans and the retained count are the only interior-mutable fields, with
   the lexing budget). `Recovery`'s tolerance set is built from
   one exhaustive enum, so a new kind must be named, and the cause is one enum value, not a
   flag per site.
2. **A lint or gate:** none. Whether code reads a deviation leniently can't be detected
   mechanically. The lexing budget, which fails mid-scan, is the hard bound on work (point 4).
3. **A measurement:** task 2 adds rebuild cases to `cargo xtask limits` (specs/tooling/limits.md:
   about 500 MiB hostile files under the judge's 2 GiB and 20 s limits), and #583's `wide` run
   measures the open rate against qpdf's (PLAN.md §8's M1 exit criteria), which is where a
   tolerance or a rebuild rule that real files need shows up.
4. **Reviewer vigilance:** P11 in docs/PRINCIPLES.md.

## Verification
- Task 1: each listed tolerance has a fixture that sets exactly its bit and a near miss that
  sets none (assert the whole `Recovery`, not one bit), plus a test that an intact file reports
  nothing. #577: one fixture per cause of point 2, each asserting the cause; a file with a
  readable xref and an unlisted later definition, which must keep the xref's view (the
  table's case above); the `/Prev 0` file (#558); a file the scan can't repair, which must
  return the chain read's error; each bound at the limit and one past; the scan's bytes, read
  through the `#[cfg(test)]` budget accessor (`read_state`), within the bound #577's spec
  states, on fake nested headers, long strings and unterminated objects.
- Expected results of the rebuild fixtures come from qpdf and mutool run on them, with the
  command and version in the test's comment (as the table above).
- What broken implementation still passes: a tolerance applied without being listed or
  recorded, on an input no fixture has (reviewer vigilance only); a scan that drops objects in
  a damaged region no fixture has (the `wide` run shows it as a lower open rate, not a failure
  of any test); a scan that is quadratic on a shape the harness doesn't build (the budget
  turns it into `LimitExceeded`, exit 2: a wrongly rejected file, not a crash); and the
  64-byte header window, which rebuilds a file whose header is padded past it (the rebuild
  still opens it).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #555 | kept | An indirect `/Kids` is valid, not a tolerance; the catalog and node shapes it admits follow point 1 and are listed in task 1's spec; a kid that is the catalog or an ancestor is `Malformed` (point 7). |
| #556 | kept | Item 1 is point 4's "the budget covers every answer"; item 2 is a point fix. |
| #558 | kept | Item 1 is spec (§7.3.7), not a tolerance; item 2 (`/Prev 0`) is a rebuild cause and is tested in #577 (point 2); item 3 is a tolerance (point 7). |
| #559 | kept | Test strength; item 15 is answered by point 3 until #568 rules. |
| #26 | kept | The rebuild charges `max_objects_per_document`, so a rebuilt document spends about twice as much of it; no limit changes here (Consequences). |
| #545 | kept | A doc comment; unchanged. |
| #571 | kept | Its `/Length` recovery is a tolerance (point 7) with a bound from `Limits`; the scan skips stream data by its rule. |
| #575 | kept | Cross-reference streams are a read of the file's own cross-reference, not repair; a stream that fails to parse at a `startxref` or `/Prev` offset is a rebuild cause (point 2). |
| #576 | kept | Type 2 entries are checked through their object stream's entry; a bad index is `Malformed` for that object (point 2). |
| #577 | kept, scope set here | It builds point 2's checks and points 3 to 5, and depends on task 1 for the report (added to its `Depends on:` line when the tasks are filed). |
| #578 | kept | It extends the scan to object streams and cross-reference streams under the same rules. |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Recovery report: `Recovery` (the rebuild cause, no cause set yet, and the tolerance set of one exhaustive enum) in jpdf-syntax, `XrefDocument::recovery()` and `jpdf_engine::Document::recovery()`, with jpdf-cos adding its kinds; every tolerance of point 7 that is on main records its kind; `specs/core/recovery.md` from specs/_TEMPLATE.md with point 1's admission rule and one row per tolerance (reading, engines and versions, fixture, near miss), and specs/cli/jpdf-cli.md's lenient list pointing to it. Tests: each tolerance's fixture and near miss assert the whole `Recovery`; an intact file reports none. About 500 lines. M1. | #567 |
| 2 | `cargo xtask limits` rebuild cases: a file of about 500 MiB with no `startxref` and `max_xref_entries` headers, one at `max_xref_entries` + 1, fake headers nested in strings, and a header mismatch that starts a full-file scan, each within the judge's 2 GiB and 20 s, exit 0 or 2 (specs/tooling/limits.md). About 300 lines. M1. | #577 |

When the tasks are filed (ops/TICK.md §8 step 5), the same session adds task 1 to #577's
`Depends on:` line and comments on #577 that its scope is point 2's checks and points 3 to 5 of
this ADR.

## What reviewers check against
P11 (added by this ADR):

> **P11. Lenient reads are listed tolerances or the one rebuild; one view per document**
> - **Invariant:** every deviation from ISO 32000-2 the reader accepts is either a tolerance
>   listed in `specs/core/recovery.md` (one reading, never a choice between two objects for one
>   reference) that sets its kind in `recovery()`, or the rebuild. A readable cross-reference
>   whose in-use entries all hold their object headers is used as is; otherwise one forward scan,
>   inside `XrefDocument::parse`, at most once per document, replaces the whole view and is never
>   merged with the sections that did read. `LimitExceeded` and `Unsupported` never start it. The
>   view doesn't change after `parse`. The rebuild uses only limits that existed before it (the
>   one lexing budget, `max_xref_entries` for every header found, `max_objects_per_document`,
>   the per-parse limits, `jpdf-mem`), its work is linear in the file's size, and every answer
>   comes after a lexing-budget check of every byte lexed for it.
> - **Decided in:** ADR 0021.
> - **Enforced by:** nothing yet beyond the types on main (the entries and trailer of
>   `XrefDocument` are set only in `parse`, and its methods take `&self`); ADR 0021's tasks add
>   the rest. Then: the `Recovery` type, one exhaustive enum of tolerance kinds and one rebuild
>   cause (types, task 1); rebuild cases in `cargo xtask limits` (measurement, task 2); #583's
>   `wide` run against qpdf's open rate. No lint can tell a lenient read from a strict one, so
>   the rest is reviewer vigilance.
> - **Reviewers check:** a read that accepts a deviation has its row in `specs/core/recovery.md`,
>   its enum kind, a fixture that sets exactly that kind and a near miss that sets none (each
>   asserting the whole `Recovery`); nothing chooses between two definitions of one object
>   outside the rebuild; the rebuild is not started by a limit or unsupported error, runs only in
>   `parse`, and its table and trailer replace the chain's, never merge with them; it adds no
>   `Limits` field and no budget of its own; each new exit path checks the lexing budget before
>   it answers; a writer or verifier that reads a document checks `recovery()` as ADR 0021's
>   Requirements on future callers say (an incremental update or signed revision never relies on
>   the rebuilt view).
> - **Paths:** `crates/jpdf-syntax/`, `crates/jpdf-cos/`, `crates/jpdf-engine/`,
>   `crates/jpdf-filters/`, `crates/jpdf-write/`, `crates/jpdf-edit/`, `crates/jpdf-sign/`,
>   `specs/core/recovery.md`, `specs/core/streams.md`, `specs/core/xref.md`,
>   `specs/cli/jpdf-cli.md`.

## Requirements on future callers
1. **A new tolerance** (any crate) comes with its row in `specs/core/recovery.md`, its kind in
   the enum, a fixture that sets exactly that kind and its near miss, and the engines that read
   it so. A recovery that could select between two objects for one reference is not a
   tolerance: it is `Malformed` or part of the rebuild.
2. **Writers (M5, jpdf-write).** An incremental update of a document whose `recovery()` has a
   rebuild cause never relies on the reader repeating our repair for the objects it writes or
   keeps: reopening the output must give the same object for every reference the caller saw,
   and the update's section must list every in-use object of the repaired view, since an older
   section is known to be unreadable or wrong. Whether such an update is written or refused with
   a typed error (CONTRACT `annotate --save incremental` needs `FILE bytes + incremental
   update`) is the M5 writer's design; its output is checked with `qpdf --check`. A full
   rewrite writes only the repaired view and is a strict file, which reports no recovery when
   reopened.
3. **Redaction (CONTRACT `redact`).** "Removed from every earlier revision" also covers object
   definitions only the scan finds (no section lists them): a redaction of a rebuilt document
   writes a full rewrite, never an update that leaves them in the file.
4. **Signature verification (M9, jpdf-sign).** The signed content of a signature is the revision
   its byte range covers, read through that revision's own cross-reference chain, never the
   rebuilt view: the scan sees definitions that no revision lists (the hidden-definition case
   above, the shape of shadow attacks). When a signed revision's chain needs the rebuild, the
   verifier says so and doesn't report it as unmodified or as covering the whole document.
5. **Front ends and bindings** expose `recovery()` wherever they expose an opened document. How
   the apps show a repaired document to the user is a product question for the session that
   builds the first save flow.
6. **Decryption (#568).** The design of the security handler says which `/Encrypt` a rebuilt
   document uses (the trailer that gave `/Root`, the newest one, or a refusal); until it does,
   point 3 applies.

## Consequences
- Easier: #577 and #578 have their precedence, bounds and report decided; a reviewer can say
  "this read isn't in recovery.md" or "this scan merges with the chain" for a concrete input;
  M5 and M9 can tell a rebuilt document from an intact one.
- Harder: checking every in-use entry at open costs up to 64 lexed bytes per entry, up to
  128 MiB of the lexing budget at the default 2^21 entries; a file with an unused bad entry is
  rebuilt where qpdf wouldn't (mutool does). A rebuilt document lexes much of the file twice
  (the chain read and checks, then the scan, then the page walk's resolves), so a large damaged
  file can reach the lexing budget or `max_objects_per_document` (#26) and exit 2 where it would
  fit if intact; #583's `wide` run measures whether real files do, and raising either limit is
  its own PR that says why (CONSTITUTION 4 and 14).
- Not covered: content-stream and font leniency (later milestones), which follow point 1's rule
  once they exist; and how the apps tell the user that a file was repaired (point 5 of the
  Requirements).
