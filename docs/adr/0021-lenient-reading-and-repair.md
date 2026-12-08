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
26.11.0 (`pdfinfo`) as external programs (CONSTITUTION 16), on 2026-11-29; rows 10 and 11 were
added after review round 1 of PR #584:

| Case | qpdf | mutool | poppler |
|---|---|---|---|
| 1. no xref, no trailer; `/Pages` defined twice, the later one with 2 kids | 2 pages | 2 | fails |
| 2. the same, the earlier one with 2 kids | 1 page | 1 | fails |
| 3. valid xref; one entry points at another object's header | rebuilds, 2 | rebuilds, 2 | rebuilds, 2 |
| 4. valid xref; an unused entry's offset past the end | no rebuild | rebuilds | no rebuild |
| 5. valid xref; a used entry's offset past the end, the object elsewhere in the file | rebuilds on use, 2 | rebuilds, 2 | 2, no warning |
| 6. a one-section file with `/Prev 0` | 2, no warning about it | rebuilds, 2 | 2 |
| 7. valid xref plus a later definition of `/Pages` (1 kid) that no xref lists | 2 (xref) | 2 (xref) | 2 (xref) |
| 8. no xref; two trailers, the newer one's `/Root` has 2 pages | 2 | 2 | 2 |
| 9. no xref, no trailer; a `/Type /Catalog` object | 2 | 2 | fails |
| 10. row 7 plus an unused entry past the end | 2 (xref) | 1 (rebuilt) | 2 (xref) |
| 11. a valid file whose subsection header claims `0 99999999` | rebuilds, 2 | rebuilds, 2 | 2, with a syntax error |

So, where the engines agree: the last definition of a number in file order wins; the newest
trailer's `/Root` wins, and a catalog object is the fallback; a readable cross-reference is used
as is, even when the file holds an unlisted later definition; an entry that is *used* and
doesn't hold its object starts a rebuild; and a subsection count the table can't hold is damage,
not a size. They disagree on an *unused* bad entry and on `/Prev 0`: qpdf and poppler keep the
cross-reference (rows 4, 6 and 10), mutool rebuilds. This ADR follows qpdf and poppler, the
majority, which also keeps the view of a readable cross-reference that serves the open.

## Decision
1. **Two kinds of leniency, and nothing else.** Every deviation from ISO 32000-2 that the reader
   accepts is either a **tolerance** or the **rebuild**. Anything else is `Malformed`.
   - A **tolerance** is a deviation with one reading given the file's own cross-reference data:
     it never chooses between two objects for one reference. It is admitted only when it is
     listed in `specs/core/recovery.md` (task 1) with that reading, the reference engines that
     read it so (run as external programs on its fixture, with versions), its fixture and its
     nearest miss. Bytes the reader never looks at are not tolerances: what follows an object's
     value (so a missing `endobj`) and the file header (§7.5.2: the reader doesn't check for
     `%PDF-`, so a file without one is read like any other). A value the spec defines (a `null`
     entry is no entry, §7.3.7; an integer with leading zeros, §7.3.3) is not a tolerance either.
   - The **rebuild** is one forward scan of the file that replaces the whole cross-reference view
     (points 2 to 5).
2. **Precedence: the file's cross-reference serves the open unless it can't; then the scan
   replaces all of it.** Two triggers, both during `jpdf_engine::Document::open`:
   - **The chain read fails.** `XrefDocument::parse` reads the `startxref` chain as today, and a
     `Malformed` error from it starts the rebuild inside `parse`. Causes: no `startxref`; a
     `startxref` or `/Prev` offset that holds no section; a section that fails to parse
     (including a subsection whose count is larger than the entries that follow it, row 11); a
     `/Prev` loop; overlapping sections. `/Prev 0` where offset 0 holds no section (the usual
     case: the file header is there) is not a cause: it is read as no `/Prev` (a tolerance,
     row 6; #558 item 2). When offset 0 does hold a section (a file without a header), `/Prev 0`
     is followed like any other `/Prev`, as on main today.
   - **An entry the open uses doesn't hold its object.** When a `resolve` made by the open (the
     catalog, the page tree; later milestones add what their open resolves) finds no `N G obj`
     with the entry's number and generation at the entry's offset, an offset at or past the end
     included, the engine drops the document and calls the rebuild (`XrefDocument::rebuild`,
     #577), carrying the lexing budget already spent, then runs the open's walk again on the
     rebuilt view. This supersedes #78 item 3 for used entries; an unused entry is never
     checked, so a bad one changes nothing (row 4).

   Otherwise the file's cross-reference is the view, and no scan runs: a later definition that
   no section lists stays hidden, as in every engine above (rows 7 and 10). After a rebuild its
   table and trailer are the whole view, never merged with the sections that did read. An
   entry of type 2 (#575, #576) is used through its object stream, whose own entry is the one
   checked; an index that doesn't hold its object is `Malformed` for that object only.
3. **Limits and unsupported features are final.** A `LimitExceeded` or `Unsupported` error never
   starts the rebuild: a scan after it would spend the limit twice (CONSTITUTION 4).
   `max_xref_entries` counts entries as they are read, so a subsection count alone never hits
   it (that is row 11's damage, point 2); a table that really holds more entries than the limit
   is `LimitExceeded`, as today. Until #568's design rules otherwise, a document with a
   non-`null` `/Encrypt` in any trailer the chain or the scan finds is
   `Unsupported("encrypted documents")` (#559 item 15). Reading `/Encrypt null` as absent is a
   change from main, where it is refused today (#558 item 1). Amended 2026-12-05 (#861): ADR
   0022 point 5 now decides which trailer counts, the newest with an `/Encrypt` key (in the
   scan, the last in file order first), so a lone `/Encrypt null` there, when the newest
   trailer has exactly one `/Root` key whose value is a reference (since #976, whose `/Root`
   is a reference as `Dict::get` reads it, P22), leaves older `/Encrypt` unread.
   Amended 2026-12-07 (#869, option 1): the newest trailer decides, so no `/Encrypt` key there,
   with that `/Root`, leaves older `/Encrypt` unread too (ADR 0022 point 5).
4. **The scan.** At most once per open: a repair of a repair never runs.
   - It finds `N G obj` headers, parses each object it finds once and continues after the
     object's end (stream data skipped by #571's rule), so a header inside an object that
     parsed (in a string, in stream data) isn't found. The last definition of a number in file
     order wins, with its generation.
   - Trailer: `/Root` from the newest `trailer` dictionary (or, with #578, cross-reference stream
     dictionary) whose `/Root` resolves in the rebuilt table to a dictionary that has `/Type
     /Catalog` or a `/Pages` entry; else the last object in file order with `/Type /Catalog`;
     else the last dictionary with a `/Pages` entry and no `/Type`. The scan keeps the `/Root`
     of at most the newest `max_xref_sections` trailers it finds (the oldest is dropped first).
     With no `/Root`, the error that started the rebuild is returned, so a file that can't be
     repaired fails as it does today.
   - Bounds, all existing ones and no new `Limits` field: every byte it lexes or searches (for
     `endstream`) is charged to the document's one lexing budget (`lex_budget_factor`,
     `lex_budget_slack`), which the chain read and the first walk have already drawn from; its
     own table starts empty, after the chain's table is dropped (one table alive at a time), and
     every header it records counts against `max_xref_entries` (all headers, not only distinct
     numbers); every object it builds counts against `max_objects_per_document`; each parse has
     its usual per-parse limits; its containers go through `jpdf-mem` once ADR 0017 task 4
     (#513) has migrated jpdf-syntax (P8).
   - Its work is linear in the file's size: it lexes or searches each byte a bounded number of
     times, including where an object fails to parse and the scan resumes (an unterminated
     string or dictionary, fake headers nested in each other). #577's spec states the rule and
     the constant and tests them. A shape that breaks the bound still ends at the budget with
     `LimitExceeded`, never a hang.
   - **The budget covers every answer** (#556): every `Ok` that the chain read, the scan or
     `resolve` returns comes after a budget check covering every byte it lexed.
5. **One view per document, fixed once open returns.** The rebuild happens only during `open`;
   an `XrefDocument`'s entries and trailer never change after it is built (`resolve` takes
   `&self`, and neither is behind a `Cell` or `RefCell`), so a rebuild is a new value, never an
   edit. After `open` returns, a reference whose entry doesn't hold its object, or a body that
   fails to parse after its header matched, is that object's `Malformed` error, never a new
   scan. This differs from qpdf, which rebuilds whenever a bad entry is first used; #583's
   `wide` run shows whether real files need more than the open's own walk.
6. **The report.** `XrefDocument::recovery()` and `jpdf_engine::Document::recovery()` return a
   `Recovery`: the rebuild's cause (none, or one of point 2's), and the set of tolerance kinds
   seen, one bit per kind of one exhaustive enum (bounded: no per-object log). Each layer
   (jpdf-syntax, jpdf-cos, later the filters) adds its own kinds; a kind is set exactly when its
   tolerance changed what was read. `jpdf-cli`'s stdout and exit codes don't change
   (ops/judge/CONTRACT.md §1): a damaged file that the rebuild opens exits 0.
7. **The tolerances on main today**, which task 1 lists and records, after reading the reader
   for any it misses here: `startxref` found in the last 64 KiB with bytes after it; xref
   entries read as three tokens, not as fixed 20-byte records (an entry ended by a bare LF, a
   short or padded field); an update trailer without `/Root` or `/Size`, taken from an older
   trailer; `/Size` lower than an in-use entry's number, the entry read as listed (#558 item 3);
   a page-tree kid without `/Type` inferred from its shape; a `/Count` that disagrees with the
   kids; an in-use offset past the end read as free (until #577, which removes this tolerance:
   such an entry stays in use, a resolve of it during the open starts the rebuild, point 2, one
   after the open is `Malformed`, point 5, and an entry nothing resolves has no effect); a
   hybrid file's `/XRefStm` ignored (until #575 merges it, §7.5.8.4).
   New ones come with their issues: `/Prev 0` read as no `/Prev` when offset 0 holds no section
   (#577, point 2); a stream
   `/Length` recovered by searching for `endstream` (#571); any shape #555 admits for the
   catalog or the `/Pages` node. A kid that is the catalog or one of its own ancestors is
   `Malformed` (#555). A key repeated in a dictionary (§7.3.7 says keys are unique) is read
   by its last entry, and as no entry when that entry is null, in every dictionary the
   reader reads (#739, recorded here as it asks; decided by #976 from the engine tables of
   specs/core/repeated-keys.md, under ADR 0033 and P22): qpdf, mutool and pdfinfo read every
   measured repeat so. Its row is in specs/core/recovery.md, and its kind comes with #1120.

## The invariant
For every input, `Document::open` returns an error or a document whose view is one of: the
file's own cross-reference, when the chain reads and every entry the open used holds its
object, with no rebuild cause in `recovery()`; or the scan's view, with the cause set. The two
views are never mixed, a view doesn't change once open returns, and the rebuild runs at most
once. Every tolerance the reader applies is listed in `specs/core/recovery.md` and sets its bit
in `recovery()`; no other deviation from ISO 32000-2 is read. All of it is bounded by limits
that existed before the rebuild, and every answer comes after a lexing-budget check of every
byte lexed for it.

## Enforcement
1. **Types:** `XrefDocument`'s entries and trailer are plain fields set only when it is built,
   and every method after that takes `&self`, so `resolve` can't change the view (point 5; true
   on main today: the cache, the spans and the retained count are the only interior-mutable
   fields, with the lexing budget). A rebuild returns a new `XrefDocument`. `Recovery`'s
   tolerance set is built from one exhaustive enum, so a new kind must be named, and the cause is
   one enum value, not a flag per site.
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
  nothing. #577: one fixture per cause of point 2, each asserting the cause; rows 4, 7 and 10
  (an unused bad entry and an unlisted later definition keep the xref's view); row 6's `/Prev
  0` and its near miss, a headerless file with a section at offset 0 that `/Prev 0` reaches;
  row 11's subsection count; an untyped catalog with a `/Pages` entry found by the scan; a
  file the scan can't repair, which returns the error that started the rebuild; the
  `max_xref_sections` trailer cap at the cap and one past (the oldest dropped); each other
  bound at the limit and one past; the scan's bytes, read through the `#[cfg(test)]` budget
  accessor (`read_state`), within the bound #577's spec states, on fake nested headers, long
  strings and unterminated objects.
- Expected results of the rebuild fixtures come from qpdf and mutool run on them, with the
  command and version in the test's comment (as the table above).
- What broken implementation still passes: a tolerance applied without being listed or
  recorded, on an input no fixture has (reviewer vigilance only); a scan that drops objects in
  a damaged region no fixture has (the `wide` run shows it as a lower open rate, not a failure
  of any test); a scan that is quadratic on a shape the harness doesn't build (the budget
  turns it into `LimitExceeded`, exit 2: a wrongly rejected file, not a crash); and an open
  whose walk misses an object it later needs (point 5: that object fails alone).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #78 | closed (PR #540) | Its five reads are point 7's tolerances; item 3 (offset past the end read as free) is removed by #577: a used entry past the end starts the rebuild (point 2), one resolved after the open is `Malformed` (point 5). |
| #555 | kept | An indirect `/Kids` is valid, not a tolerance; the catalog and node shapes it admits follow point 1 and are listed in task 1's spec; a kid that is the catalog or an ancestor is `Malformed` (point 7). |
| #556 | kept | Item 1 is point 4's "the budget covers every answer"; item 2 is a point fix. |
| #558 | kept | Item 1 is spec (§7.3.7), not a tolerance; item 2 (`/Prev 0`) is read as no `/Prev` when offset 0 holds no section, built and tested in #577 with the near miss of a section at offset 0 (point 2); item 3 is a tolerance on main (point 7). |
| #559 | kept | Test strength; item 15 is answered by point 3 until #568 rules. |
| #26 | kept | The scan builds every object in the file, not only those the walk resolves, so a rebuilt document can spend far more of `max_objects_per_document` than an intact one; no limit changes here (Consequences). |
| #545 | kept | A doc comment; unchanged. |
| #571 | kept | Its `/Length` recovery is a tolerance (point 7) with a bound from `Limits`; the scan skips stream data by its rule. |
| #575 | kept | Cross-reference streams are a read of the file's own cross-reference, not repair; a stream that fails to parse at a `startxref` or `/Prev` offset is a rebuild cause (point 2). |
| #576 | kept | Type 2 entries are used through their object stream's entry; a bad index is `Malformed` for that object (point 2). |
| #577 | kept, scope set here | It builds points 2 to 5 (both triggers, the entry count of point 3, `/Prev 0`, the scan and `XrefDocument::rebuild`), and depends on task 1 for the report (added to its `Depends on:` line when the tasks are filed). |
| #578 | kept | It extends the scan to object streams and cross-reference streams under the same rules. |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Recovery report: `Recovery` (the rebuild cause, no cause set yet, and the tolerance set of one exhaustive enum) in jpdf-syntax, `XrefDocument::recovery()` and `jpdf_engine::Document::recovery()`, with jpdf-cos adding its kinds; every tolerance of point 7 that is on main records its kind, and any other deviation the reader accepts today is found by reading it and either listed or made `Malformed` with a test; `specs/core/recovery.md` from specs/_TEMPLATE.md with point 1's admission rule and one row per tolerance (reading, engines and versions, fixture, near miss), and specs/cli/jpdf-cli.md's lenient list pointing to it. Tests: each tolerance's fixture and near miss assert the whole `Recovery`; an intact file reports none. About 500 lines. M1. | #567 |
| 2 | `cargo xtask limits` rebuild cases: a file of about 500 MiB with no `startxref` and `max_xref_entries` headers, one at `max_xref_entries` + 1, fake headers nested in strings, and a used entry whose header doesn't match, which starts a full-file scan, each within the judge's 2 GiB and 20 s, exit 0 or 2 (specs/tooling/limits.md). About 300 lines. M1. | #577 |

When the tasks are filed (ops/TICK.md §8 step 5), the same session adds task 1 to #577's
`Depends on:` line and comments on #577 that its scope is points 2 to 5 of this ADR.

## What reviewers check against
P11 (added by this ADR):

> **P11. Lenient reads are listed tolerances or the one rebuild; one view per document**
> - **Invariant:** every deviation from ISO 32000-2 the reader accepts is either a tolerance
>   listed in `specs/core/recovery.md` (one reading, never a choice between two objects for one
>   reference) that sets its kind in `recovery()`, or the rebuild. The file's cross-reference is
>   the view unless the chain read fails with `Malformed` or an entry that `Document::open` uses
>   doesn't hold its object; then one forward scan, at most once per open, replaces the whole
>   view and is never merged with the sections that did read. An unused bad entry changes
>   nothing. `LimitExceeded` and `Unsupported` never start the rebuild. A view doesn't change
>   once `open` returns. The rebuild uses only limits that existed before it (the one lexing
>   budget, carried over; `max_xref_entries` for every header found, with one table alive at a
>   time; `max_objects_per_document`; the per-parse limits; `jpdf-mem`), its work is linear in
>   the file's size, and every answer comes after a lexing-budget check of every byte lexed for
>   it.
> - **Decided in:** ADR 0021.
> - **Enforced by:** nothing yet beyond the types on main (the entries and trailer of
>   `XrefDocument` are set only when it is built, and its methods take `&self`); ADR 0021's tasks
>   add the rest. Then: the `Recovery` type, one exhaustive enum of tolerance kinds and one
>   rebuild cause (types, task 1); rebuild cases in `cargo xtask limits` (measurement, task 2);
>   #583's `wide` run against qpdf's open rate. No lint can tell a lenient read from a strict
>   one, so the rest is reviewer vigilance.
> - **Reviewers check:** a read that accepts a deviation has its row in `specs/core/recovery.md`,
>   its enum kind, a fixture that sets exactly that kind and a near miss that sets none (each
>   asserting the whole `Recovery`); nothing chooses between two definitions of one object
>   outside the rebuild; the rebuild is started only by a `Malformed` chain read or a bad entry
>   the open used, never by a limit or unsupported error or by an unused entry, never after
>   `open` returns, and its table and trailer replace the chain's, never merge with them; it adds
>   no `Limits` field and no budget of its own; each new exit path checks the lexing budget
>   before it answers; a writer or verifier that reads a document checks `recovery()` as ADR
>   0021's Requirements on future callers say (an incremental update is strict or refused, and a
>   signed revision is never read through the rebuilt view).
> - **Paths:** `crates/jpdf-syntax/`, `crates/jpdf-cos/`, `crates/jpdf-engine/`,
>   `crates/jpdf-filters/`, `crates/jpdf-write/`, `crates/jpdf-edit/`, `crates/jpdf-sign/`,
>   `specs/core/recovery.md`, `specs/core/streams.md`, `specs/core/xref.md`,
>   `specs/cli/jpdf-cli.md`.

## Requirements on future callers
1. **A new tolerance** (any crate) comes with its row in `specs/core/recovery.md`, its kind in
   the enum, a fixture that sets exactly that kind and its near miss, and the engines that read
   it so. A recovery that could select between two objects for one reference is not a
   tolerance: it is `Malformed` or part of the rebuild.
2. **Writers (M5, jpdf-write).** An incremental update must be strict (CONSTITUTION 17):
   §7.5.6 requires its trailer's `/Prev` to give the previous section. So for a document whose
   `recovery()` has a rebuild cause: when the chain read failed (no readable newest section), an
   incremental update is refused with a typed error (exit 2; CONTRACT `annotate --save
   incremental` grades it "allowed, not a pass"); when the rebuild came from a used entry (the
   newest section reads), the update's `/Prev` gives that section and its own section lists
   every in-use object of the repaired view, so no reference depends on the wrong entries.
   Either way, reopening the output gives the same object for every reference the caller saw,
   and the output passes `qpdf --check`. A full rewrite writes only the repaired view and is a
   strict file, which reports no recovery when reopened.
3. **Redaction (CONTRACT `redact`).** "Removed from every earlier revision" also covers object
   definitions only the scan finds (no section lists them): a redaction of a rebuilt document
   writes a full rewrite, never an update that leaves them in the file.
4. **Signature verification (M9, jpdf-sign).** The signed content of a signature is the revision
   its byte range covers, read through that revision's own cross-reference chain, never the
   rebuilt view: the scan sees definitions that no revision lists (rows 7 and 10, the shape of
   shadow attacks), and a damaged entry the open uses switches the whole view to them. When a
   signed revision's chain needs the rebuild, or the open rebuilt the document, the verifier
   says so and doesn't report the signature as unmodified or as covering the whole document.
5. **Front ends and bindings** expose `recovery()` wherever they expose an opened document: a
   rebuilt view can differ from what a reader that keeps the cross-reference shows (mutool's
   row 10 against qpdf's and poppler's). How the apps show a repaired document to the user is a
   product question for the session that builds the first save flow.
6. **Decryption (#568).** The design of the security handler says which `/Encrypt` a rebuilt
   document uses (the trailer that gave `/Root`, the newest one, or a refusal); until it does,
   point 3 applies.

## Consequences
- Easier: #577 and #578 have their triggers, precedence, bounds and report decided; a reviewer
  can say "this read isn't in recovery.md" or "this scan merges with the chain" for a concrete
  input; M5 and M9 can tell a rebuilt document from an intact one.
- Harder: an open that rebuilds walks twice (the first walk up to the bad entry, then the walk
  on the rebuilt view), and a rebuilt document lexes much of the file again (the chain read,
  the scan, the second walk's resolves), and the scan builds every object in the file. A large
  damaged file can reach the lexing budget or `max_objects_per_document` (#26) and exit 2 where
  it would fit if intact; #583's `wide` run measures whether real files do, and raising either
  limit is its own PR that says why (CONSTITUTION 4 and 14). An attacker who damages an entry
  the open uses switches the view to the scan's, as in qpdf and mutool; Requirements 4 and 5 are
  why that view is reported, never trusted for signatures.
- Not covered: a bad entry used only after open (point 5: that object fails, where qpdf would
  rebuild); content-stream and font leniency (later milestones), which follow point 1's rule
  once they exist; and how the apps tell the user that a file was repaired (point 5 of the
  Requirements).
