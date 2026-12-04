# 25. A tolerance accepts a closed set of shapes, measured against the engines on all its neighbors

Status: proposed (design issue #757; escalated from #571 / PR #756). A design ADR merges 24
hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/TICK.md §8 step 5). The
owner's `/approve` ends the window early.

## The problem class
ADR 0021 point 1 admits a **tolerance** (a deviation from ISO 32000-2 with one reading) only
with its reading, the reference engines that read it so, a fixture and its nearest miss. That
rule says what evidence a tolerance needs. It doesn't say which inputs that evidence covers.
So a tolerance gets written as a rule over a class of bytes ("a tab or form feed stands in for
the end-of-line marker"), while its evidence is a few sampled fixtures. Each reviewer then
probes the shape next to a sampled one and finds the engines splitting there.

- **PR #756 (#571, stream objects).** Item 4 of its spec (`specs/core/streams.md` on the PR
  branch) decides which bytes between the keyword `stream` and the data mark the data's start
  (§7.3.8.1 allows only CRLF or LF). Four of its five rounds had a finding on that one rule:
  R1.3 (no marker: qpdf reads `(ab)`, mutool drops the first byte), R1.7 (a tab and then LF),
  S4.1 (a lone tab or form feed, which both engines accept), and R5.1 in the final check (a tab
  or form feed followed by more white space, which the engines split on). The PR reached the
  cap and went to design on R5.1 alone. The rest of the PR had converged: rounds 4 and 5
  confirmed every other fix.
- **PR #740 (#558, trailer nulls).** Its rule "a `null` entry is no entry" also changed what
  the lookup does with duplicate keys, and each round found another duplicate-key shape the PR
  now read differently from the old lookup or from the engines (S1.1, S3.1, S4.1; R4.1 on the
  text claiming none). That PR waits on the owner's answer to its own design question.

**The probe (this session, 2026-12-04, qpdf 12.4.2 and mutool 1.28.6).** For every sequence of
0 to 3 bytes drawn from Table 1's six white-space bytes (NUL, HT, LF, FF, CR, SP) between
`stream` and 23 data bytes, with `/Length 23`, both engines' raw stream data was read and the
byte where each starts the data compared: 259 sequences. The engines agree on the start for 124
of them and split on 135. PR #756 at 76b36ac accepts all 124 and also accepts **48 of the 135**
split sequences (every tab or form feed followed by HT, FF or SP, and longer runs that start
so). R5.1's four fixtures are four of those 48. A tab or form feed followed by NUL is not one:
both engines start the data at the NUL.

The class: **a tolerance's accepted set is chosen by generalizing from samples, so it is never
known to match the engines on the inputs next to the samples.**

## Why point fixes don't converge
Each fix moved the accepted set by the one shape the last reviewer found. R1.3's fix refused
every missing marker, which also refused the lone tab that both engines accept (S4.1). S4.1's
fix accepted a tab or form feed unless CR or LF follows, which also accepted the 48 split
sequences (R5.1). The next narrowing, "unless any white space follows", would refuse a tab
followed by NUL, which both engines accept, and so on. A sampled fixture shows that the engines
agree or split on that one input. It says nothing about the input that differs from it by one
byte, and the set of inputs one byte away is what a reviewer reaches for next. Nothing in ADR
0021 asks for those inputs to be covered, so each round covered one more.

The missing decision: **which inputs a tolerance's evidence must cover, and what the code does
with every input in that range.**

## Decision
1. **A tolerance is a closed set.** Its spec states the accepted inputs as an exact pattern over
   named bytes or values (a grammar, or a finite list), and the code accepts exactly that set.
   An input outside it is read strictly: the spec's reading, or `Malformed`. No rule is
   written as "any X" unless every X was measured (point 2).
2. **The evidence is an enumeration of the neighborhood, not a sample.** The neighborhood is
   every input that differs from an accepted shape only in the places the rule looks at, over
   the values each place can take, up to the rule's look-ahead plus one. For a rule over a run
   of bytes, that is every sequence of up to L bytes over the byte classes the rule
   distinguishes (for white space, all six Table 1 bytes), where L is the longest fixed part of
   the pattern plus one. Each sequence is followed in turn by a regular byte, a delimiter and
   `%`, and once more after any unbounded part of the pattern repeated eight times. Each
   input's reading by both reference engines is recorded by a committed script, with the engine
   versions in its output header.
3. **Admitted = the inputs on which the engines agree.** An input is in the set when both
   engines give the same reading, where "the same" ignores only what ISO 32000-2 itself says
   isn't content (§7.3.8.1: the end-of-line marker before `endstream`). An input the engines
   split on is refused, unless ISO 32000-2 or the file's own framing picks one of the two
   readings, independently of the reading it picks (a `/Length` whose end is followed by
   `endstream`: PR #756's spec items 5 and 7). The spec names that witness on the row. The
   start of a stream's data is fixed before the length is read (PR #756 S2.2), so the length
   is no witness for the start: a start the engines split on is refused.
4. **The test reads the measurement, not the rule.** One table-driven test per tolerance runs
   every neighborhood input of point 2 through the reader and asserts, for each, accepted or
   refused, and for an accepted one its reading, with the expected outcome taken from the
   committed engine table. The test doesn't re-derive the outcome from the code's pattern, so
   a pattern that is wrong for some input fails it.
5. **Applied to #571.** The start of a stream's data is `SP*` followed by one of: CR LF, LF,
   CR, or a single HT or FF whose next byte is not HT, LF, FF, CR or SP. Everything else
   between `stream` and the data is `Malformed("no end-of-line marker after stream")`. On the
   259 sequences of the probe (each followed by the data, a regular byte) this accepts exactly
   the 124 the engines agree on and refuses the 135 they split on; task 1's test adds the other
   terminators and the repeated spaces of point 2. PR #756's other readings (items 2, 3 and 5 to 8 of its spec) are kept as
   rounds 4 and 5 confirmed them. Task 1 re-lands the PR with this rule and point 4's test.

## The invariant
For every tolerance, the set of inputs the reader accepts within the tolerance's neighborhood
(point 2) equals the set its committed engine table marks as agreed, or as split with a named
witness (point 3), and for each accepted input the reader's reading equals the table's. A
concrete input in the neighborhood that the reader accepts where the table says split (or
refuses where it says agreed) breaks it.

## Enforcement
1. **Types:** none. Which inputs the engines agree on is a fact about other programs; no API
   can encode it.
2. **A lint or gate:** none. No check can tell a tolerance from strict code, or find a
   tolerance's neighborhood, without reading it (P11 says the same of lenient reads). A CI gate
   that ran the engines would need them on the judge's runner, a protected change, and the
   committed table already captures their output.
3. **A measurement:** the main level. The committed engine table is the measurement, and point
   4's test checks the reader against it on every run of `cargo nextest`. Rerunning the
   script with new engine versions and diffing the table shows drift.
4. **Reviewer vigilance:** P14's "Reviewers check" line: the pattern is exact, the
   neighborhood is what point 2 says, the table was generated by the committed script, and the
   test reads it.

## Verification
Task 1's test, with the probe table of this session as its data, fails for PR #756 at 76b36ac
(48 inputs accepted where the table says split) and passes for point 5's rule. A hand mutant
that drops any one alternative of the pattern (CR alone, HT, FF, the `SP*` prefix) or widens
the HT/FF guard by one byte class flips at least one of the 259 inputs, so it fails.

What broken implementation still passes: one that is wrong only outside the neighborhood (for
a byte run, a sequence longer than L that isn't an unbounded part repeated, or bytes after the
first terminator); one that matches a table the script generated wrongly (a reviewer reruns
the script on its fixtures and spot-checks a split input by hand with both engines); and one
that matches the table on these engine versions while newer versions read differently, which
only a rerun shows.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #571 | folded into task 1 | Its scope is task 1's. PR #756 closes unmerged, and task 1 starts from its branch at 76b36ac. |
| #558 | kept | PR #740 waits on the owner's answer to its design question; nothing here changes its code. Its duplicate-key reading gets its `specs/core/recovery.md` row under #587, which Requirements on future callers 1 covers. |
| #587 | kept | ADR 0021 task 1 lists every tolerance on main; Requirements on future callers 1 says what each row carries. |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Syntax: stream objects (ISO 32000-2 §7.3.8), #571's scope, re-landed from PR #756's branch at 76b36ac with point 5's start rule: `skip_stream_eol`'s HT/FF guard refuses a next byte of HT, LF, FF, CR or SP; the spec's item 4, its table (R5.1's four fixtures as split rows, a tab then NUL as an agreed row) and its reading rule say so, and the comment in `lexer.rs` no longer claims the engines agree on any white space after a tab. Point 4's test: the probe script (point 2, the 259 white-space sequences of length 0 to 3, each followed by a regular byte, `(` and `%`, and each again after eight leading spaces) and its committed output as test data, and one table-driven test in jpdf-syntax that reads that output and checks every input's acceptance and data start. R5.2's line wrapping. About 1300 added lines, most of them PR #756's; the engine table is generated data. M1. | #757 |

When the tasks are filed (ops/TICK.md §8 step 5), the filing session comments on #587 with
Requirements on future callers 1.

## What reviewers check against
P14 (added by this ADR):

> **P14. A tolerance accepts a closed set, measured against the engines on all its neighbors**
> - **Invariant:** every tolerance (P11) states its accepted inputs as an exact pattern, and
>   within its neighborhood (every input that differs from an accepted shape in the places the
>   rule looks at, over all values each place can take, up to the rule's look-ahead plus one)
>   the reader accepts exactly the inputs on which the reference engines agree, plus those
>   split inputs whose reading ISO 32000-2 or the file's own framing picks independently, with
>   the reading the engines give. The engines' readings come from a committed script and its
>   committed output, with the engine versions.
> - **Decided in:** ADR 0025.
> - **Enforced by:** nothing yet; ADR 0025 task 1 adds the first table and test (stream data
>   start). Then: per tolerance, a table-driven test that reads the committed engine output and
>   checks every neighborhood input (measurement). That a new tolerance has one is reviewer
>   vigilance.
> - **Reviewers check:** a lenient read states its pattern exactly, with no "any X" that the
>   table doesn't cover; the neighborhood enumerates every byte class or value the rule
>   distinguishes up to its look-ahead plus one, with each terminator class and the unbounded
>   parts repeated; the table is the committed script's output (rerun it on a few inputs); the
>   test takes expected outcomes from the table, not from the pattern; a split input is
>   accepted only with a named witness that doesn't depend on the reading it picks.
> - **Paths:** `crates/jpdf-syntax/`, `crates/jpdf-cos/`, `crates/jpdf-engine/`,
>   `crates/jpdf-filters/`, `specs/core/recovery.md`, `specs/core/streams.md`,
>   `specs/core/xref.md`, `specs/cli/jpdf-cli.md`.

## Requirements on future callers
1. **Every tolerance row** in `specs/core/recovery.md` (#587, and every later tolerance in any
   crate) gives the tolerance's exact pattern, its neighborhood, the script and committed
   engine table for it, and the test that reads the table, as points 1 to 4 say. A tolerance
   whose neighborhood can't be enumerated in a test that runs in seconds (a rule over
   arbitrary values, not a few byte classes) narrows its pattern until it can, or is
   `Malformed`.
2. **A widened tolerance** (any change to an accepted pattern) reruns the script and updates
   the table and the test in the same PR.
3. **A writer** (M5, M6) never relies on a tolerance: it writes the strict form (CONSTITUTION
   17; PR #756's Persistence section: CRLF or LF after `stream`).

## Consequences
- Easier: a tolerance's review checks a table against a script's output instead of probing
  shapes by hand, so a reviewer who finds a neighbor the table misses has found a gap in the
  enumeration, which is fixed by widening it, not by moving the rule by one shape.
- Harder: each tolerance costs a probe script, a generated table and a test, and needs qpdf
  and mutool on the machine that regenerates the table (they are already used as external
  programs for testing, CONSTITUTION 16).
- Not covered: inputs outside the neighborhood (see Verification); engines other than qpdf and
  mutool (PDFium, pdf.js, Poppler), which a row may add; and the choice of reading for an
  agreed input that ISO 32000-2 calls invalid, which stays ADR 0021's.
