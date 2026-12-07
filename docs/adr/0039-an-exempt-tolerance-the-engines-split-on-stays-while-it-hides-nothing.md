# 39. An exempt tolerance the engines split on stays while an engine reads it so and it hides nothing an engine shows

Status: proposed (design issue #932, queued by the Planner on 2026-12-07, ops/tick/planner.md
step 2). Product: it decides which lenient reads the engine keeps (P11, P14). A design ADR
merges 24 hours after the latest of: its PR marked ready, its last `ai-review` success, the
owner's last `/release`, unless the owner comments `/hold` (ADR 0011 §7;
ops/tick/design-technical.md step 5). The owner's `/approve` ends the window early.

## The problem class
#932 (found while listing the tolerances on main for #587, PR #931): five fixtures of
`crates/jpdf-engine/tests/recovery.rs` open in jpdf as 2 pages, while at most one of the
three engines on their rows of `specs/core/recovery.md` reads them that way:

- `TrailerEntryFallback`, the `/Root` part (#78, audit 0001): an update trailer with `/Size`
  and `/Prev` but no `/Root` (`update-no-root`) or a `/Root` that is not a reference
  (`update-root-integer`, `/Root 7`) takes `/Root` from the older trailer. #78 asked for this
  saying that §7.5.6 asks an update's trailer to repeat the earlier entries and that "real
  writers omit" them; no engine was run on it then.
- `PageCountMismatch` (#78, #555 and PR #734): the root's `/Count` missing
  (`count-missing`), a reference to a free object (`count-indirect-free`) or wrong
  (`count-wrong`, `/Count 5` with 2 kids); the kids found win.

All five predate ADR 0025, so its Requirements on future callers 1 exempts them by name: they
keep their rows without an enumeration until their pattern changes. ADR 0025 point 3 refuses
an input the engines split on, but only for a new or changed pattern; ADR 0021 point 1
admits a tolerance "with the reference engines that read it so"; CONSTITUTION 17 says to read
broken files "the way consensus engines do". None of them says whether an exempt reading that
the engines split on, or agree to refuse, stays. So #587 listed the rows as they were and
asked (#932); the next listing, audit or engine upgrade would ask again.

The class: **an exempt tolerance has no rule for when the engines' disagreement with it is
reason to remove it.**

### The probe (this session, 2026-12-07)
qpdf 12.4.2 (`qpdf --show-pages`, its exit status and `qpdf --check`), mutool 1.28.6
(`mutool pages` and `mutool info`), pdfinfo 26.11.0 (`pdfinfo` and `pdfinfo -l 100 -box`), run
as external programs (CONSTITUTION 16) on the fixtures written byte for byte as `cases()`
writes them (a scratch script, not committed), plus one new neighbor, `count-wrong-low`
(`/Count 1` with 2 kids). "Shows" counts the pages an engine lists without a failure for that
page. jpdf is `jpdf-cli info` on main at 5971167.

| Fixture | jpdf | qpdf | mutool | pdfinfo |
|---|---|---|---|---|
| `update-no-root`, `update-root-integer` | 2 | fails: "unable to find /Root dictionary" (exit 2) | fails: "non-page object in page tree", then "cannot find page tree"; shows none | 2 |
| `count-missing`, `count-indirect-free` | 2 | 2 | fails: "too many kids in page tree", then "cannot find page 0"; shows none | fails: "Page count in top-level pages object is wrong type (null)"; shows none |
| `count-wrong` (`/Count 5`) | 2 | 2 | reports 5 ("Document claims to have 5 pages, but only has 2"); shows 2, pages 3 to 5 fail | `Pages: 5`; shows 2, pages 3 to 5 fail |
| `count-wrong-low` (`/Count 1`, new) | 2 | 2 | 1 ("too many kids in page tree", slow lookup) | 1 (`Pages: 1`) |
| near misses `intact`, `update-with-root`, `count-indirect`, `count-real` | 2 | 2 | 2 | 2 |

Two cells of `specs/core/recovery.md` are wrong: mutool on `update-no-root`,
`update-root-integer`, `count-missing` and `count-indirect-free` is recorded as 1 page (it
prints one `<page pagenum="0">` element for its failure and shows none), and pdfinfo on
`count-wrong` as 2 (it reports 5 pages and fails on 3 of them). Task 1 corrects them.

## Why point fixes don't converge
Each row can be flipped on its own, and each flip is a point decision with no rule behind it:

- Making the `/Count` rows `Malformed` refuses three files qpdf opens. PLAN.md §8's M1 exit
  criterion counts that (the `wide` corpus opens ≥ 99.5% of what qpdf opens), and ADR 0021
  point 2's rebuild doesn't start on a page tree error, so they would fail outright. Following
  mutool and pdfinfo instead (their `/Count` as the page count) has no single reading: they
  report 5 pages and show 2 on `count-wrong`, and on `count-wrong-low` both hide the second
  page that qpdf and jpdf show.
- Making the `/Root` rows `Malformed` follows qpdf and mutool and refuses a file pdfinfo opens.
  A missing `/Root` fails in jpdf-cos (`trailer /Root is not a reference`), after the chain
  read, so it is no rebuild cause either (ADR 0021 point 2). The rule it would drop is the one
  ADR 0021 point 4 gives the scan: `/Root` from the newest trailer whose `/Root` resolves to a
  catalog.
- Either choice, made row by row, leaves the next exempt row that an engine disagrees with
  (an engine upgrade, a fourth engine on a row, a neighbor like `count-wrong-low`) to the same
  question. Applying ADR 0025 point 3 to the exempt rows would refuse every split input, and
  ADR 0025 exempted them because "enumerating it now would reopen a decision no finding
  questions".

The missing decision: **what finding removes an exempt reading**, as opposed to what admits a
new one (ADR 0025 point 3).

## Decision
1. **An exempt tolerance stays while three things hold.** A tolerance exempt by ADR 0025
   Requirements on future callers 1 keeps its reading, whether the engines split on it or
   agree on a different reading (a refusal included), while, on its fixture and every neighbor
   measured for it:
   - (a) **an engine reads it so:** at least one engine on its row of `specs/core/recovery.md`
     (today qpdf, mutool and pdfinfo) gives jpdf's reading: for a page tree, the same pages in
     the same order;
   - (b) **one reading:** it never chooses between two objects for one reference (ADR 0021
     point 1, already true of every listed tolerance);
   - (c) **it hides nothing:** every page or object that an engine on its row shows, jpdf
     shows too.
2. **A finding that (a), (b) or (c) is false on an input removes the reading for that
   input**: its pattern is narrowed to leave the input out, which is a change to its pattern,
   so the tolerance gets its ADR 0025 enumeration and table in the same PR (ADR 0025
   Requirements on future callers 2), or the tolerance is removed (`Malformed`). The engines
   splitting, or agreeing to refuse, is not by itself such a finding.
   - Why (a): it keeps CONSTITUTION 17's "the way consensus engines do" from turning into a
     reading no engine has; an exempt reading was admitted with engine evidence (ADR 0021
     point 1), and (a) asks that the evidence stay true.
   - Why (c): a page that one viewer shows and another hides is how a file shows different
     content to different readers. Showing what every engine shows keeps such content visible,
     and the tolerance's kind in `recovery()` (ADR 0021 point 6) tells a writer or verifier
     that the file departed from the spec.
   - Why not ADR 0025 point 3 here: point 3 decides what a new or changed pattern may admit,
     where refusing a split input costs nothing that works today. An exempt reading is read,
     tested and reported now; removing it while (a) to (c) hold makes jpdf refuse or show less
     than an engine does, with no input on which the reading is harmful.
3. **Applied to #932: all five readings stay, with no code change.**
   - `count-missing`, `count-indirect-free`, `count-wrong`: (a) qpdf shows the same 2 pages;
     (b) `/Count` names no object to choose (`count-indirect-free`'s reference is read one hop
     and decides nothing); (c) jpdf shows the 2 pages qpdf shows, and mutool and pdfinfo show
     2 or none. The neighbor `count-wrong-low`, already in `PageCountMismatch`'s pattern ("not
     an integer equal to the number of kids"), also meets all three: qpdf shows 2, and jpdf
     shows the page that mutool and pdfinfo hide.
   - `update-no-root`, `update-root-integer`: (a) pdfinfo shows the same 2 pages; (b) the
     older trailer's `/Root` is one reference, and the update's section still overrides the
     objects it lists (object 4); (c) jpdf shows the 2 pages pdfinfo shows, and qpdf and
     mutool show none.
4. **Not decided here.** #869 (an update trailer without `/Encrypt` over an older one) is a
   refusal, not a tolerance's reading, and waits on the owner's answer to its own question; a
   `/Root` repeated in one trailer (`duplicate-root-*`) is P22's rule (ADR 0033, #739); the
   `/Size` fallback (`update-no-size`) is read the same way by every engine, so it has no
   question.

## The invariant
For every tolerance that ADR 0025 Requirements on future callers 1 exempts and that
`specs/core/recovery.md` lists, on its fixture and each neighbor measured for it: at least
one engine on its row reads the input as jpdf does, the reading picks one object per
reference, and every page or object an engine on its row shows, jpdf shows. A reviewer can say
"this row breaks it" for a concrete input: one where no row engine shows jpdf's pages, or one
where an engine shows a page jpdf doesn't.

## Enforcement
1. **Types:** none. What other programs show is a fact about them; no API can encode it.
2. **A lint or gate:** none. Running the engines in CI would need them on the judge's runner
   (a protected change), and an exempt row has no committed engine table (ADR 0025
   Requirements on future callers 1).
3. **A measurement:** in part. `each_tolerance_sets_exactly_its_kind`
   (`crates/jpdf-engine/tests/recovery.rs`) asserts jpdf's side on every listed fixture (2
   pages, exactly its kinds), so a change that removes or narrows one of the five readings
   fails it unless the PR changes the test, and with it the row (P11, P14). Task 1 adds
   `count-wrong-low`. The engines' side is the hand-run cells of the row, rerun by the session
   that questions a row.
4. **Reviewer vigilance:** P14's amended entry (below): a PR that removes or narrows an exempt
   reading names the input on which (a), (b) or (c) fails, with the engine runs; one that
   cites only that the engines split is a finding.

## Verification
- Today: the probe table above, and `each_tolerance_sets_exactly_its_kind` on main, which
  passes with the five fixtures at 2 pages. Task 1's `count-wrong-low` row pins the neighbor
  on which (c) is the reason to keep the reading.
- Rerunning: the scratch script writes each fixture from `cases()`'s shapes and runs the three
  engines; a session that questions a row reruns the engines on that row's fixtures and near
  misses and records the commands and versions on the row (specs/core/recovery.md's Engines
  paragraph).
- What broken implementation still passes: an engine cell recorded wrongly (the four mutool
  cells and the pdfinfo cell above stood on main from #587 until this probe), since no
  committed script regenerates them; a neighbor nobody measured on which (a) or (c) fails; a
  newer engine version that reads a fixture differently, which only a rerun shows; and a
  reading that hides an object (not a page) that no fixture exercises.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #932 | closed by this ADR's PR | Its question is answered by Decision point 3: keep all five readings. |
| #78 | closed (PR #540), kept as decided | Its `/Root` fallback meets (a) to (c) (point 3); its "real writers omit" claim had no sample, and none is needed: pdfinfo reads it so. |
| #555 | closed (PR #734), kept as decided | The `/Count` reading meets (a) to (c) (point 3). |
| #587 | closed (PR #931), kept | Its spec's paragraph naming #932, and the engine cells the probe found wrong, are task 1's. |
| #869 | kept, not decided here | A refusal of an older `/Encrypt`, waiting on the owner (point 4). |
| #739 | kept, not decided here | A repeated `/Root` is P22's (point 4). |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Recovery spec and fixtures after ADR 0039: in `specs/core/recovery.md`, correct the `TrailerEntryFallback` and `PageCountMismatch` rows' engine cells from ADR 0039's probe table (mutool shows no page on `update-no-root`, `update-root-integer`, `count-missing` and `count-indirect-free`; mutool and pdfinfo report 5 pages on `count-wrong` and show 2); make the Engines paragraph say how each engine's pages are counted so a failure line is not counted as a page (mutool prints `<page pagenum="0">` when it fails; pdfinfo's `Pages:` is the root's `/Count`); replace the paragraph naming #932 with ADR 0039's rule and its result for the five rows; add `count-wrong-low` (`/Count 1` with 2 kids; qpdf 2, mutool 1, pdfinfo 1) to `cases()` in `crates/jpdf-engine/tests/recovery.rs`, setting exactly `PageCountMismatch` at 2 pages, and to the row. About 50 lines. M1. | #932 |

## What reviewers check against
P14 (amended by this ADR; the added sentences are the invariant's last two and the
"Reviewers check" line's last one):

> **P14. A tolerance accepts a closed set, measured against the engines on all its neighbors**
> - **Invariant:** every tolerance (P11) added or changed after ADR 0025 states its accepted
>   inputs as an exact pattern, and within its neighborhood (every input that differs from an
>   accepted shape in the places the rule reads, up to the rule's look-ahead plus one, over one
>   value of each class that either reference engine or the rule distinguishes, the classes
>   found by sweeping all 256 byte values, or ADR 0025's value list, at each place) the reader
>   accepts exactly the inputs on which the engines agree, with their reading, plus a split
>   input only where ADR 0025 point 3's framing exception picks one engine's reading, with that
>   engine's reading. The engines' readings come from a committed script and its committed
>   output, with the engine versions. Only the tolerances ADR 0025's Requirements on future
>   callers 1 exempts by name (those on main at its merge, ADR 0021 point 7's list, PR #756's
>   item 5 and PR #740's reading) keep their rows without one, until a change to their
>   pattern. The "key twice" value of ADR 0025's list is P22's: measured once by the
>   repeated-key rule's table, not in each tolerance's table (ADR 0033). An exempt tolerance
>   keeps its reading, whether the engines split on it or agree on another (a refusal
>   included), while on its fixture and each neighbor measured for it an engine on its row of
>   `specs/core/recovery.md` reads it so, it picks one object per reference, and jpdf shows
>   every page or object an engine on its row shows (ADR 0039). An input on which one of these
>   fails is removed from it by a pattern change, with its enumeration, or by making the
>   tolerance `Malformed`.
> - **Decided in:** ADR 0025; ADR 0039 (exempt tolerances).
> - **Enforced by:** nothing yet; ADR 0025 task 1 adds the first table and test (stream data
>   start). Then: per tolerance, a table-driven test that reads the committed engine output and
>   checks every neighborhood input (measurement). That a new tolerance has one is reviewer
>   vigilance. For an exempt tolerance, `each_tolerance_sets_exactly_its_kind` pins jpdf's
>   reading on its fixtures; the engine cells of its row are hand-run (ADR 0039).
> - **Reviewers check:** a lenient read states its pattern exactly, with no "any X" that the
>   table doesn't cover; its byte classes come from the 256-value sweep through both engines,
>   not from ISO 32000-2's tables; the neighborhood enumerates one value of each class at each
>   place up to the look-ahead plus one, with each terminator class and the unbounded parts
>   repeated; the table is the committed script's output (rerun it on a few inputs); the test
>   takes expected outcomes from the table, not from the pattern; a split input is accepted only
>   under ADR 0025 point 3's exception, naming the engine whose reading it takes; a PR that
>   removes or narrows an exempt tolerance names the input on which ADR 0039's three
>   conditions fail, with the engine runs, not only that the engines split.
> - **Paths:** unchanged.

## Requirements on future callers
1. **A session that questions an exempt row** (a listing, an audit, an engine upgrade, a new
   engine on a row) reruns the row's engines on its fixture and near misses, applies Decision
   point 1, and records the commands and versions on the row; it files a change only for an
   input on which (a), (b) or (c) fails.
2. **A fourth engine** added to a row (PDFium, pdf.js) counts for (a) and (c) like the others
   once its readings are recorded with its version; adding one can only make (c) stricter and
   (a) easier, so the session that adds it applies point 1 to every row it adds it to.
3. **Writers and verifiers** (M5, M6, M9) treat a kept exempt tolerance like any other: its
   kind in `recovery()` is a departure from ISO 32000-2, and a writer writes the strict form
   (ADR 0025 Requirements on future callers 3; an incremental update repeats `/Root` and
   `/Size` in its trailer, §7.5.6).

## Consequences
- Easier: an exempt row questioned again has a rule a session can apply from engine runs; the
  five rows of #932 stay as they are, and the M1 open rate against qpdf keeps the `/Count`
  files.
- Harder: an exempt row is kept on weaker evidence than a new tolerance (one engine against
  ADR 0025 point 3's agreement of two), so jpdf opens files that qpdf and mutool both refuse
  (`update-no-root`); the kind bit is what marks them.
- Not covered: tolerances admitted after ADR 0025 (P14 decides them); readings that hide an
  object other than a page, until a fixture exercises one; and the engines' cells of exempt
  rows, which no committed script regenerates (Verification).
