# 39. An exempt tolerance stays while qpdf or most engines read it so and it hides no page

Status: proposed (design issue #932, queued by the Planner on 2026-12-07, ops/tick/planner.md
step 2). Product: it decides which lenient reads the engine keeps (P11, P14). A design ADR
merges 24 hours after the latest of: its PR marked ready, its last `ai-review` success, the
owner's last `/release`, unless the owner comments `/hold` (ADR 0011 §7;
ops/tick/design-technical.md step 5). The owner's `/approve` ends the window early.
Amended 2026-12-07 (#1053, the owner's ruling, option 1): PLAN.md §8 moved "the `wide` corpus
opens ≥ 99.5% of what qpdf opens" from M1's exit criteria to M4's tolerance checkpoint; the
two places below that cite it as M1's exit criterion now read it as that checkpoint, and their
reasoning is unchanged.
Amended 2026-12-09 (#976, P22, ADR 0033): a repeated key is read by its last entry, so point
3's "later usable `/Root` or `/Size` entry of the newest trailer after an unusable first one"
is gone: `/Root 7 /Root 1 0 R` is that trailer's own `/Root` (`duplicate-root-usable-last`,
reported as `RepeatedKey`), `/Root 1 0 R /Root 7` has no `/Root` and is refused as
`update-root-integer` is, and `TrailerEntryFallback` is only `/Size` from an older trailer.
Amended 2026-12-10 (#995, wording only): point 1 (a)'s same-object test names a trailer's
`/Root`; `/Size`, an integer, is judged by (a)'s main clause (point 3 keeps `update-no-size`
because every engine opens it). No decision changes.

## The problem class
#932 (found while listing the tolerances on main for #587, PR #931): five fixtures of
`crates/jpdf-engine/tests/recovery.rs` open in jpdf as 2 pages, while at most one of the
three engines on their rows of `specs/core/recovery.md` reads them that way:

- `TrailerEntryFallback`, the older-trailer `/Root` part (#78, audit 0001, PR #540): an update
  trailer with `/Size` and `/Prev` but no `/Root` (`update-no-root`) or a `/Root` that is not a
  reference (`update-root-integer`, `/Root 7`) takes `/Root` from the older trailer. #78 asked
  for it saying that §7.5.6 asks an update's trailer to repeat the earlier entries and that
  "real writers omit" them, with no sample and no engine run.
- `PageCountMismatch` (since 6f20ad1, PR #24, the first `jpdf-cli` page count, "/Count
  mismatch read leniently"; kept by PR #734 for #555): the root's `/Count` missing
  (`count-missing`), a reference to a free object (`count-indirect-free`) or wrong
  (`count-wrong`, `/Count 5` with 2 kids); the kids found win. No engine was run on it then.

All five predate ADR 0025, so its Requirements on future callers 1 exempts them by name: they
keep their rows without an enumeration until their pattern changes. ADR 0025 point 3 refuses
an input the engines split on, but only for a new or changed pattern; ADR 0021 point 1
admits a tolerance "with the reference engines that read it so"; CONSTITUTION 17 says to
"accept broken real-world files the way consensus engines do". None of them says whether an
exempt reading that the engines split on, or agree to refuse, stays, nor what a change to one
must then enumerate. So #587 listed the rows as they were and asked (#932); the next listing,
audit or engine upgrade would ask again.

The class: **an exempt tolerance has no rule for when the engines' readings are reason to
remove it, or to keep it.**

### The probe (this session, 2026-12-07)
qpdf 12.4.2 (`qpdf --show-pages`, its exit status and `qpdf --check`), mutool 1.28.6
(`mutool pages` and `mutool info`), pdfinfo 26.11.0 (`pdfinfo` and `pdfinfo -l 100 -box`), run
as external programs (CONSTITUTION 16) on the fixtures written byte for byte as `cases()`
writes them (a scratch script, not committed), plus neighbors not in `cases()`:
`count-wrong-low` (`/Count 1`), `/Count 0`, `/Count -1`, `/Count 3` (each with 2 kids) and the
update trailers `/Size 5 /Root null` and a direct catalog dictionary as `/Root` (naming the
older page tree, or a page tree of 3 pages the update adds). "Shows" counts the pages an engine
lists without a failure for that page. jpdf is `jpdf-cli info` on main at 5971167.

| Fixture | jpdf | qpdf | mutool | pdfinfo |
|---|---|---|---|---|
| `update-no-root`, `update-root-integer`, `/Root null` | 2 | fails: "unable to find /Root dictionary" (exit 2) | fails: "non-page object in page tree", then "cannot find page tree"; shows none | 2 |
| an update trailer `/Size 5 /Root << /Type /Catalog /Pages 2 0 R >>` (the older catalog's page tree) | 2 | 2 | 2 | 2 |
| an update trailer `/Size 9 /Root << /Type /Catalog /Pages 5 0 R >>`, the update adding object 5, a page tree of 3 pages (300 x 300) | the older 2 | the update's 3 | the update's 3 | the older 2 |
| `count-missing`, `count-indirect-free` | 2 | 2 | fails: "too many kids in page tree", then "cannot find page 0"; shows none | fails: "Page count in top-level pages object is wrong type (null)"; shows none |
| `/Count 0` | 2 | 2 | fails as for `count-missing`; shows none | fails: "Invalid page count 0"; shows none |
| `/Count -1` | 2 | 2 | fails: "Invalid number of pages"; shows none | fails: "Invalid page count -1"; shows none |
| `count-wrong` (`/Count 5`), `/Count 3` | 2 | 2 | reports 5 (3) ("Document claims to have 5 pages, but only has 2"); lists pages 1 and 2, then fails at page 3 | `Pages: 5` (3); shows 2, fails on each later page |
| `count-wrong-low` (`/Count 1`) | 2 | 2 | 1 ("too many kids in page tree", slow lookup) | 1 (`Pages: 1`) |
| near misses `intact`, `update-with-root`, `count-indirect`, `count-real` | 2 | 2 | 2 | 2 |

Six engine cells of `specs/core/recovery.md` are wrong: mutool on `update-no-root`,
`update-root-integer`, `count-missing` and `count-indirect-free` is recorded as 1 page (it
prints one `<page pagenum="0">` element for its failure and shows none); mutool on
`count-wrong` as the error "Invalid number of pages" (which it prints for `/Count -1`); and
pdfinfo on `count-wrong` as 2 (it reports 5 pages and fails on 3 of them). Task 1 corrects
them.

## Why point fixes don't converge
Each row can be flipped on its own, and each flip is a point decision with no rule behind it:

- Making the `/Count` rows `Malformed` refuses files qpdf opens. PLAN.md §8's M1 exit
  criterion counts each one (the `wide` corpus opens ≥ 99.5% of what qpdf opens), and ADR 0021
  point 2's rebuild doesn't start on a page tree error, so they would fail outright. Following
  mutool and pdfinfo instead (their `/Count` as the page count) gives no reading jpdf could
  copy: they fail, report pages they can't show, or, on `count-wrong-low`, hide a page qpdf
  shows.
- Keeping the `/Root` rows because pdfinfo opens them, or removing them because qpdf and
  mutool don't, is the same choice made the other way, with nothing to say which engines
  count.
- Applying ADR 0025 point 3 to every exempt row would refuse every split input, which ADR 0025
  avoided ("enumerating it now would reopen a decision no finding questions"); and applying it
  to an exempt row only when its pattern changes (ADR 0025 Requirements on future callers 2)
  means that removing one bad input refuses all the split inputs kept so far.

The missing decision: **which engine readings keep an exempt reading, and what a change that
removes inputs from one must enumerate.**

## Decision
1. **An exempt tolerance keeps an input while three things hold.** A tolerance exempt by ADR
   0025 Requirements on future callers 1 keeps its reading on an input of its pattern while:
   - (a) **qpdf or most engines read it so:** qpdf, or a majority of the engines on its row of
     `specs/core/recovery.md` (today qpdf, mutool and pdfinfo), give jpdf's reading (for a page
     tree, the same pages, read from the same page objects; for a trailer's `/Root`, the same
     catalog object);
   - (b) **one reading:** it never chooses between two objects for one reference (ADR 0021
     point 1, already true of every listed tolerance);
   - (c) **it hides no page:** every page an engine on its row shows, jpdf shows too.
   An input on which (a), (b) or (c) fails is read strictly (the spec's reading or
   `Malformed`).
   - Why (a): CONSTITUTION 17 asks to accept broken files "the way consensus engines do"; a
     reading most row engines share is that consensus. The qpdf leg puts qpdf over a majority,
     and it can only matter where the majority refuses the file or shows fewer pages than
     qpdf (a majority that shows qpdf's pages reads it as qpdf does). Following such a
     majority is ruled out by two rules this project already has, not by a new reading of
     CONSTITUTION 17: a refusal of a file qpdf opens is what PLAN.md §8's M1 exit criterion
     counts against the product (it opens ≥ 99.5% of what qpdf opens), and showing fewer pages
     than qpdf shows hides a page, which (c) forbids. So on `count-missing`, `/Count 0` and
     `/Count -1`, where mutool and pdfinfo agree on showing no page, and on `count-wrong-low`,
     where they agree on 1 page, jpdf keeps qpdf's 2. One engine other than qpdf is not
     enough: that is a reading, not a consensus, and no plan measures jpdf against it.
   - Why (c): a page that one viewer shows and another hides is how a file shows different
     content to different readers. When jpdf opens a file, showing every page any row engine
     shows keeps such content visible, and the tolerance's kind in `recovery()` (ADR 0021
     point 6) tells a writer or verifier that the file departed from the spec. A refusal shows
     nothing to anyone, so it hides nothing in this sense.
2. **A change that only removes inputs keeps the exemption for the rest.** A change to an
   exempt tolerance's pattern after which it accepts no input it didn't accept before (inputs
   are only removed and read strictly) needs no ADR 0025 enumeration; it names each removed
   input on which (a), (b) or (c) fails, with the engine runs. A change that accepts any new
   input is a widened tolerance (ADR 0025 Requirements on future callers 2): it gets its
   enumeration, ADR 0025 point 3 decides the new inputs, and point 1 here decides the inputs it
   kept. This amends ADR 0025 Requirements on future callers 2 for exempt tolerances only;
   every tolerance admitted after ADR 0025 is decided by ADR 0025 alone.
3. **Applied to #932.**
   - **`PageCountMismatch` stays, unchanged.** On `count-missing`, `count-indirect-free`,
     `count-wrong` and the neighbors `/Count 0`, `/Count -1`, `/Count 1` and `/Count 3`: (a)
     qpdf shows the same 2 pages; (b) `/Count` names no object to choose
     (`count-indirect-free`'s reference is read one hop and decides nothing); (c) jpdf shows
     the 2 pages, and mutool and pdfinfo show 2, 1 or none.
   - **The older-trailer `/Root` fallback is removed.** `/Root` is read from the newest
     trailer of the chain only, and a newest trailer without a `/Root` reference gives
     `trailer /Root is not a reference` (exit 2), the error a chain with no `/Root` gives
     today. On an update trailer whose `/Root` is absent, `null`, or a value other than a
     reference or a dictionary (`update-no-root`, `update-root-integer`, `/Root null`, and the
     string, boolean, real, name and array rows of
     `crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv` with no `/Encrypt` anywhere,
     which read `x x u`), (a) fails: qpdf and mutool, the majority and qpdf itself, find no
     `/Root`; only pdfinfo opens them. On an update trailer whose `/Root` is a direct
     dictionary, qpdf and mutool read that dictionary as the catalog, and jpdf (with pdfinfo)
     the older trailer's catalog, so (a) fails on every such input: the catalog jpdf reads is
     another object than the one qpdf and mutool read. With `/Pages 2 0 R` the page objects
     agree, because the dictionary names the older catalog's page tree, but the catalog
     doesn't; when the dictionary names another page tree, the pages differ too (the probe's
     3-page row, where (c) fails as well: jpdf hides the 3 pages qpdf and mutool show). By
     point 2 this only removes inputs, so it needs no enumeration.
     `TrailerEntryFallback` keeps its other parts: `/Size` from an older trailer
     (`update-no-size`, which every engine opens) and a later usable `/Root` or `/Size` entry of
     the newest trailer after an unusable first one (`duplicate-root-unusable-first`, P22's
     reading, #739). This removes the `/Root` half of ADR 0021 point 7's "an update trailer
     without `/Root` or `/Size`, taken from an older trailer".
4. **Not decided here.** #869 (an update trailer without `/Encrypt` over an older one) is a
   refusal, not a tolerance's reading, and waits on the owner's answer to its own question; a
   `/Root` repeated in one trailer is P22's rule (ADR 0033, #739). The rebuild's trailer rule
   (ADR 0021 point 4: `/Root` from the newest trailer whose `/Root` resolves) is the scan's, not
   a tolerance, and a newest trailer without `/Root` is no rebuild cause (it fails in
   jpdf-cos, after the chain read), so this decision doesn't change it. Reading a direct
   dictionary `/Root` as the catalog, as qpdf and mutool do, would accept a new input (jpdf
   refuses it in a one-trailer file today): a widening for ADR 0025 to decide.

## The invariant
For every tolerance that ADR 0025 Requirements on future callers 1 exempts and that
`specs/core/recovery.md` lists, on every input of its pattern that jpdf accepts: qpdf, or a
majority of the engines on its row, read the input as jpdf does; the reading picks one object
per reference; and every page an engine on its row shows, jpdf shows. A reviewer can say "this
row breaks it" for a concrete input: one that jpdf opens while qpdf and most row engines read
it otherwise, or one where an engine shows a page jpdf doesn't.

## Enforcement
1. **Types:** none. What other programs show is a fact about them; no API can encode it.
2. **A lint or gate:** none. Running the engines in CI would need them on the judge's runner
   (a protected change), and an exempt row has no committed engine table (ADR 0025
   Requirements on future callers 1).
3. **A measurement:** in part. `each_tolerance_sets_exactly_its_kind`
   (`crates/jpdf-engine/tests/recovery.rs`) asserts jpdf's side on every listed fixture (the
   page count and exactly its kinds), so a change that removes or narrows a reading fails it
   unless the PR changes the test, and with it the row (P11, P14). Task 1 adds the `/Count`
   neighbors above as fixtures and the `/Root` inputs as refusals. The engines' side is the
   hand-run cells of the row, rerun by the session that questions a row.
4. **Reviewer vigilance:** P14's amended entry (below): a PR that removes inputs from an exempt
   tolerance names each one on which (a), (b) or (c) fails, with the engine runs; one that
   cites only that the engines split is a finding.

## Verification
- Today: the probe table above, and `each_tolerance_sets_exactly_its_kind` on main, which
  passes with the five fixtures at 2 pages. After task 1 it pins the `/Count` neighbors at 2
  pages with `PageCountMismatch` (`/Count 1` is the input on which (c) keeps the reading), the
  three `/Root` inputs and the two direct-dictionary updates as refused.
- Rerunning: the scratch script writes each fixture from `cases()`'s shapes and runs the three
  engines; a session that questions a row reruns the engines on that row's fixtures and near
  misses and records the commands and versions on the row (specs/core/recovery.md's Engines
  paragraph).
- What broken implementation still passes: an engine cell recorded wrongly (the six cells
  above stood on main from #587 until this probe), since no committed script regenerates
  them; an input of a pattern that no fixture has, on which (a) or (c) fails; a newer engine
  version that reads a fixture differently, which only a rerun shows; and a reading that shows
  the right number of pages but reads another object for one of them, since the test and
  `jpdf-cli info` compare counts only.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #932 | closed by this ADR's PR | Its question is answered by Decision point 3: keep the `/Count` readings, remove the older-trailer `/Root` fallback (task 1). |
| #78 | closed (PR #540); its `/Root` item reversed by task 1 | Its fallback fails (a): qpdf and mutool find no `/Root` (point 3). Its `/Size` item stays. |
| #555 | closed (PR #734), kept as decided | The `/Count` reading meets (a) to (c) (point 3). |
| #587 | closed (PR #931), kept | Its spec's paragraph naming #932, and the six engine cells the probe found wrong, are task 1's. |
| #869 | kept, not decided here | A refusal of an older `/Encrypt`, waiting on the owner (point 4). |
| #739 | kept, not decided here | A repeated `/Root` is P22's (point 4). |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | `/Root` from the newest trailer only, and the recovery rows after ADR 0039: `TrailerParts::fill_from` (`crates/jpdf-syntax/src/xref.rs`) takes `/Root` only from the newest trailer of the chain (its first usable entry, as now), so `update-no-root`, `update-root-integer`, an update trailer's `/Root null` and a direct-dictionary `/Root` in an update are refused with `trailer /Root is not a reference` (exit 2), without changing which error comes first for an encrypted file; `TrailerEntryFallback` keeps the `/Size` fallback and the in-trailer case. Tests: those inputs in `crates/jpdf-engine/tests/recovery.rs` as refusals (the direct dictionary both naming the older page tree and naming a page tree the update adds); `null_values_in_update_trailers` in `crates/jpdf-engine/tests/open.rs` given `/Root 1 0 R` in its updates that take `/Prev` to the first section (object 1 is only there, so they still test that `/Prev` is read; not their expected results flipped, CONSTITUTION 14), with the trailers that rely on an absent `/Root` (the `/Encrypt null` update of the encrypted base, the `/Prev null` near miss) unchanged; `update_trailer_without_root_uses_the_older_root` (`crates/jpdf-engine/tests/open.rs`) and `update_trailer_takes_missing_entries_from_older_trailers` (`crates/jpdf-syntax/src/xref.rs`), whose `/Root` cases change from the older root to the refusal, renamed and with the PR saying why (ADR 0039 Decision point 3; CONSTITUTION 14), their `/Size` cases kept; and `/Count 0`, `/Count -1`, `/Count 1` and `/Count 3` (2 kids) as fixtures that set exactly `PageCountMismatch` at 2 pages. Specs: `specs/core/recovery.md`'s two rows (the `/Root` inputs out of `TrailerEntryFallback`, the six engine cells corrected from ADR 0039's probe table, the new `/Count` fixtures), its Engines paragraph saying how each engine's shown pages are counted (mutool prints `<page pagenum="0">` when it fails; pdfinfo's `Pages:` is the root's `/Count`), and the paragraph naming #932 replaced by ADR 0039's rule; `specs/cli/jpdf-cli.md`'s "Update trailers that omit entries" item (only `/Size` comes from an older trailer; no "real writers" claim without a sample) and any other line of it or of `specs/core/` that says `/Root` comes from an older trailer; the doc comments that say so (`TrailerParts::fill_from`'s "real writers leave `/Root` out (#78)", the two tests' doc comments, the module doc of `crates/jpdf-syntax/tests/encrypt_trailers.rs`). About 250 lines. M1. | #932 |

## What reviewers check against
P14, amended by this ADR: the invariant's last three sentences, the "Decided in" line, the
"Enforced by" line's last sentence and the "Reviewers check" line's last clause are new.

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
>   keeps an input of its pattern while qpdf, or a majority of the engines on its row of
>   `specs/core/recovery.md`, read it as jpdf does, the reading picks one object per
>   reference, and jpdf shows every page an engine on its row shows (ADR 0039); any other
>   input is read strictly. A change that only removes inputs from an exempt tolerance keeps
>   the exemption for the rest, with no enumeration. A change that accepts a new input is
>   enumerated: ADR 0025 point 3 decides the new inputs, ADR 0039 the kept ones.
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
>   removes inputs from an exempt tolerance names each one on which ADR 0039's three
>   conditions fail, with the engine runs, not only that the engines split.
> - **Paths:** unchanged.

## Requirements on future callers
1. **A session that questions an exempt row** (a listing, an audit, an engine upgrade, a new
   engine on a row) reruns the row's engines on its fixtures, near misses and the neighbors it
   suspects, applies Decision point 1 to each input, and records the commands and versions on
   the row; it files a change only for an input on which (a), (b) or (c) fails.
2. **A fourth engine** added to a row (PDFium, pdf.js) counts for (a)'s majority and for (c)
   once its readings are recorded with its version; the session that adds it applies point 1
   to every input of every row it adds it to.
3. **Writers and verifiers** (M5, M6, M9) treat a kept exempt tolerance like any other: its
   kind in `recovery()` is a departure from ISO 32000-2, and a writer writes the strict form
   (ADR 0025 Requirements on future callers 3; an incremental update repeats `/Root` and
   `/Size` in its trailer, §7.5.6).

## Consequences
- Easier: an exempt row questioned again has a rule a session can apply from engine runs; the
  `/Count` files stay open, as qpdf opens them, so the M1 open rate against qpdf keeps them;
  `/Root` is read the way qpdf and mutool read it.
- Harder: a file whose update trailer leaves `/Root` out now exits 2 where it opened, as it does
  in qpdf and mutool; pdfinfo still opens it. A file whose update trailer holds a direct catalog
  dictionary as `/Root` also exits 2, though all three engines open it when the dictionary names
  the older page tree, until a widening reads the dictionary (point 4). Bringing the fallback
  back for a missing `/Root` would accept new inputs, a widening that ADR 0025 point 3 decides
  (Decision point 2), and it refuses a split input, so it would take a new design. An exempt
  reading kept by qpdf alone (`count-missing`) stands against two engines that fail on it.
- Not covered: tolerances admitted after ADR 0025 (P14 decides them); readings that hide or
  swap an object other than a page, which (c) and the page-count test don't see; and the
  engines' cells of exempt rows, which no committed script regenerates (Verification).
