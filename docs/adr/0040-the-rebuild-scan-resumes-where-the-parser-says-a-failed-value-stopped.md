# 40. The rebuild scan resumes where the parser says a failed value stopped, never at a byte count

Status: proposed (design issue #1001; escalated from #577 / PR #1000). Constrains the product
(`jpdf-syntax`'s lexer, parser and rebuild scan). A design ADR merges 24 hours after the latest
of: its PR marked ready, its last `ai-review` success, the owner's last `/release`, unless the
owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step 5). The owner's
`/approve` ends the window early.

## The problem class
ADR 0021 point 4 rebuilds the cross-reference by one forward scan for `N G obj` headers and
`trailer` dictionaries. The scan parses each value it finds. When a value fails (`Malformed`),
the scan has to pick where its keyword search starts again. specs/core/rebuild.md item 3 calls
these positions `search`, `lexed` and `floor`. The group:

- **#577** (Repair 1/2) and **PR #1000**, which built the scan. Rounds 1 to 4 and a final check
  ran on it, and the escalation comment on #577 holds the ledger. Rounds 1 to 3 converged on
  budgets, bounds and the engine readings. The resume point after a failed value then moved
  twice:
  - Round 4, **S4.1** [blocker, reproduced]: in `9 0 obj [` followed by
    `trailer << /Root 1 0 R /Encrypt 9 0 R >>`, the array's parse took `trailer` as its failing
    token. The scan resumed 3 bytes (`obj`'s length) before where the lexer stopped. That
    position was past the trailer's start, so the trailer was skipped and an encrypted file
    opened as plain. The fix in 7a4b0d8 moved the resume point to 7 bytes (`trailer`'s length)
    before where the lexer stopped.
  - Round 5, final check, **R5.1** [major, reproduced]: in `9 0 obj\n[ (1 0 obj) >>\n`, the
    lexer stops just after `>>`. The 7 bytes before that are `obj) >>`, so the search found an
    `obj` inside a string the failed value had already lexed. Object 1 was then redefined at
    the string, and a file that 33133a8 opened with 2 pages failed with
    `startxref not found`. **R5.2** [nit] is a long line in the same spec item.
- **#999** (Repair 1/2, part 2), **#578** (Repair 2/2) and **#588** (the rebuild cases of
  `cargo xtask limits`). These build on #577's scan and wait for it.

The class: **the scan derives where to resume from a byte count before the lexer's position.
Which bytes are safe to search again depends on the failing token: what kind it is, where it
starts and whether it lexed. The lexer reports none of these.**

## Why point fixes don't converge
- A count of 3 is enough for a failing `obj` (`9 0 obj [ 1 0 obj`). It misses a failing
  `trailer`, which is 7 bytes long (S4.1).
- A count of 7 is enough for both keywords. It also reaches back into the token before a
  failing one when that token is short: `)` and ` >>` add up to 4 bytes, so 3 bytes of a closed
  string are searched again (R5.1).
- No count is right for both. The bytes before the lexer's position can belong to the failing
  token, to white space or a comment before it, or to the tail of a complete string, name or
  number. A count can't tell these apart.
- The other parts of the fix can't tell them apart either. `Malformed`'s offset means different
  things for different errors. For a token the grammar rejects, it is the position before the
  white space that precedes the token (`Parser::next_in_container`). For a token that fails to
  lex, it is the token's first byte. `Lexer::reach` covers look-aheads, not the failing token.
  So the next round would have found the next shape: a string rejected as a dictionary key
  (`<< (1 0 obj) /X 1 >>`), or a hex string that fails on its first byte (`<trailer << … >>`).

The missing decision is **what the parser owes the scan when a value fails**. It should report
the point where the search resumes, decided by the kind of failure, as a value the scan can't
compute for itself.

## The invariant
When a value or trailer dictionary fails to parse with `Malformed`, the parser reports one
resume point, and the scan moves `search` and `lexed` to that point and to no other (`search`
never before the failed keyword's end, as now). The point depends on how the parse failed:

1. **The grammar rejected a keyword token** (`obj`, `trailer`, `endobj`, any regular run that
   isn't `true`, `false`, `null` or the tail of a reference): the keyword's first byte. A
   failing `obj` or `trailer` is found by the next search.
2. **The grammar rejected any other token that lexed** (a string, name or number where a
   dictionary key belongs, an unexpected `]` or `>>`, a `[` or `<<` as a key): the byte after
   that token's last byte.
3. **A token failed to lex** (an invalid or unterminated string, a lone `>`, a `)`, `{` or `}`):
   the first byte the token could not accept. That is the end of the file for an unterminated
   string.
4. **A stream's data has no `endstream` after it**: the data's first byte, as now.

Two things follow from these rules, and a reviewer can test each with one input:
- **No re-search inside a complete token.** No byte inside a string, name or number that
  lexed completely is searched again for `obj`, `trailer` or `%`.
- **No skipped keyword.** The bytes the failed parse did not accept, from the rejected token or
  the byte that failed to lex, are all searched.

The work bound of ADR 0021 point 4 gains no new term. Its derivation in specs/core/rebuild.md
(PR #1000's branch) already counts one search of the bytes `search` steps back over after a
failure, which were lexed in the failed value and never searched before. Rule 1 searches a
subset of those bytes again: the rejected keyword's own. Rules 2 and 4 search none of them, and
rule 3 searches only bytes no token accepted.

## Enforcement
1. **Types** (used). The parser's failure reports a `Resume` value. Only the lexer can build
   one, at a token boundary it saw. The scan's cursor takes a `Resume` after a failed value and
   has no other way to move `search` or `lexed` after a failure. The match that builds a
   `Resume` from a rejected token is exhaustive over `Token`, so a new token kind needs a
   decision under rules 1 and 2 to compile. No subtraction from a lexer position remains in the
   scan.
2. **Lint or gate** (not used). No lint can tell a resume point computed from a position from
   one the parser reported. The type in level 1 removes the API for it instead.
3. **Measurement** (used, already there). The scan's work-bound test (`BOUND` in
   `crates/jpdf-syntax/src/scan_tests.rs` on PR #1000's branch) measures bytes charged per byte
   on its mixed shapes, including a rejected-keyword mix. It must pass with the bound it has
   today.
4. **Reviewer vigilance**: P11's added check (below). It covers a new failure path of the
   parser or the scan that a future change adds outside the type, such as a new stream body
   rule.

## Verification
Task 1's unit tests build a `Resume` for each of rules 1 to 3. Task 2's scan tests open one file per rule
through the scan, each with a near miss that differs by the rule's condition, and assert the
whole outcome (pages or error, `Recovery`):
- rule 1: S4.1's `a_trailer_after_a_failed_object_is_read` and its unencrypted control,
  `9 0 obj [ 1 0 obj`, and `9 0 obj [ endobj` (no header is found);
- rule 2: R5.1's input (`9 0 obj\n[ (1 0 obj) >>\n` after a catalog 1 with 2 pages, opening
  with 2 pages), the same with a `trailer` after the array, `<< (1 0 obj) /X 1 >>` (a string
  rejected as a key), and `<< 1 0 obj` (the number `1` rejected as a key; the search
  resumes after it and object 1 is found);
- rule 3: `<trailer << /Root 1 0 R /Encrypt 9 0 R >>` (the hex string fails at `t`, the trailer
  is read and the file is refused as encrypted), and an unterminated `(` that runs to the end
  of the file;
- rule 4: the existing `stream_data_holds_no_trailer` rows and the stream with no `endstream`.

Mutation: for each rule, a mutant that moves its resume point by one byte either way must fail
at least one of these tests. Replacing `Resume` with the lexer's `pos()` must fail rules 1
and 3's tests, and a 7-byte step-back must fail rule 2's.

**What a broken implementation still passes:**
- A `Resume` built from `Malformed`'s offset for rule 1 instead of the keyword's first byte.
  That offset is the position before the white space and comments that precede the token. The
  scan skips a comment by its own rule, so both points find the same keywords.
- A resume point that is off by one on a lexer error path the scan tests don't reach, such as
  `>trailer` or `{trailer`. Task 1's unit tests cover each lexer error path, and the scan tests
  cover one input per rule.
- The reference look-ahead (`Lexer::reference_tail`) rewinds and never fails with `Malformed`,
  so a failure after it is rule 1's or rule 2's on a token lexed by the normal path.
  `9 0 obj [ 1 0 obj` covers it.
- A damaged file whose only catalog is in the bytes an unterminated string swallowed. That is
  a reading question, and the `wide` corpus run measures it (#583).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #577 | folded into tasks 2 and 3 (closed with a link to #1001) | its scope is unchanged; the resume rule is task 1's, and the code of PR #1000 is reused |
| PR #1000 | closed unmerged; its branch `t/577-repair-scan` stays as the starting point of tasks 2 and 3 | R5.1 needs a new rule, so it is not a split (no part converged on its own lines) |
| #999 | kept; `Depends on:` names #1001 now and task 3 once filed | it builds the used-entry trigger on task 3's `XrefDocument::rebuild` |
| #578 | kept; `Depends on:` names #1001 now and task 3 once filed | it extends the scan |
| #588 | kept; `Depends on:` names #1001 now and task 3 once filed | it measures the rebuild through `cargo xtask limits` |

The session that files the tasks (the `design-window` pick) replaces #1001 with task 3's number
on the `Depends on:` lines of #999, #578 and #588. If it doesn't, the Planner does
(ops/tick/planner.md step 2c, stale text). This keeps them from being picked when #1001 closes
and before the scan exists.

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | jpdf-syntax: the parser reports where a failed parse resumes (`Resume`, rules 1 to 3; the lexer records the failing token's first byte and kind); unit tests per rejected token kind and per lexer error path, each with its near miss. About 350 lines | #1001 |
| 2 | Repair 1/2, part 1a: the rebuild scan (`scan.rs`, its unit tests, the stream length check, specs/core/rebuild.md) from PR #1000's head b029922, with `Cursor::failed` taking a `Resume` (R5.1, R5.2 fixed) and the Verification fixtures of rules 1 to 4. About 1400 lines, most of it reviewed in PR #1000 | task 1 |
| 3 | Repair 1/2, part 1b: wire the scan into the chain read (`XrefDocument::rebuild`, the `Malformed` trigger and its `RebuildCause`) with the engine and CLI fixtures against qpdf, mutool and pdfinfo (`crates/jpdf-engine/tests/rebuild.rs`, exit 3 in specs/cli/jpdf-cli.md) from PR #1000's head. About 1150 lines | task 2 |

Tasks 2 and 3 carry #577's scope and acceptance tests. If one can't be tested without the
other's wiring, the Worker that claims it splits it again by ops/TICK.md §0.

## What reviewers check against
P11 (docs/PRINCIPLES.md) gains this decision and check:
- **Decided in:** ADR 0021; ADR 0040 for where the rebuild scan resumes after a failed value.
- **Reviewers check** (added): after a failed value, the scan moves its search only to the
  `Resume` the parser reports. Nothing in the scan steps back from a lexer position by a count.
  A new failure path of the parser or the scan has a rule in ADR 0040's list and a fixture
  with a near miss. No byte inside a complete string, name or number is searched again, and no
  byte the failed parse did not accept is skipped.

Paths: P11's, unchanged (`crates/jpdf-syntax/` among them).

## Requirements on future callers
- Any later scan that resynchronizes after a parse failure takes its point from `Resume`. This
  includes #578's object streams found by the scan and a future rebuild of a content stream.
- A new token kind or lexer error gives its `Resume` under rules 1 to 3, or this ADR gains a
  rule first.
- A new stream body rule (#578's broken `/Length` in an object stream) states its own resume
  point the way rule 4 does, with a fixture.

## Consequences
- Easier: the scan's position rules lose their arithmetic, and the next reviewer checks one
  type instead of a count against every token shape.
- Harder: the lexer carries the failing token's start and kind, which costs a few bytes and one
  branch per failure, never per token.
- Not covered: bytes swallowed by an unterminated string stay lost, as now. A definition or
  trailer inside them is not found, and #583's `wide` run measures whether that loses files the
  engines open. Which definition wins and which trailer decides the root stay ADR 0021's.
