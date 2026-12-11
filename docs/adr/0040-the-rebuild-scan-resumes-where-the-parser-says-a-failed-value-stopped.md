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
  token, to white space or a comment before it, or to the tail of a complete string or number.
  A count can't tell these apart.
- The other parts of the fix can't tell them apart either. `Malformed`'s offset means different
  things for different errors. For a token the grammar rejects, it is the position before the
  white space that precedes the token (`Parser::next_in_container`). For a token that fails to
  lex, it is the token's first byte, except for a hex string, where it is the byte after `<`
  (`Lexer::hex_string`). `Lexer::reach` covers look-aheads, not the failing token.
  So the next round would have found the next shape: a string rejected as a dictionary key
  (`<< (1 0 obj) /X 1 >>`), or a hex string that fails on its first byte (`<trailer << … >>`).

The missing decision is **what the parser owes the scan when a value fails**. It should report
the point where the search resumes, decided by the kind of failure, as a value the scan can't
compute for itself.

## The invariant
When a value or trailer dictionary fails to parse with `Malformed`, the parser reports one
resume point, and the scan moves `search` and `lexed` to that point and to no other (`search`
never before the failed keyword's end, as now). Every `Malformed` path of the parser, the
lexer and the stream body rule has one of these rules, decided by how the parse failed:

1. **The grammar rejected a keyword token** (`obj`, `trailer`, `endobj`, any regular run that
   isn't `true`, `false`, `null` or a number): the keyword's first byte. A failing `obj` or
   `trailer` is found by the next search.
2. **The grammar rejected any other token that lexed, or a regular run lexed in full is out of
   range** (a string or number where a dictionary key belongs, a `[` or `<<` as a key, an
   unexpected `]` or `>>`, `integer out of range`, `real number out of range`, and
   `invalid real number`, which the lexer can't reach after its numeric check): the byte after
   that token's last byte. A name is never rejected: it is a valid key and a valid value.
3. **A token failed to lex** (an invalid hex string, a lone `>`, a `)`, `{` or `}`):
   the first byte the token could not accept. For `<trailer` that is the `t`; for `>trailer`,
   the `t` after the `>`; for `)`, `{` or `}`, that byte itself.
4. **A reference whose parts read but don't fit** (`invalid object reference`: `-1 0 R`,
   `1 70000 R`; the look-ahead has read `G R` and not rewound): the byte after the `R`.
5. **The end of the file inside a value** (`unexpected end of file`, `unterminated array`,
   `unterminated dictionary`, and an unterminated string, whose last byte is the file's): the
   end of the file. Nothing is left to search.
6. **A stream body failed** (ISO 32000-2 §7.3.8): the first byte after `stream` that the body
   rule did not accept. That is the data's first byte when the data has no `endstream` after
   it; the byte where the end-of-line marker was missing (`stream  trailer`: the `t`); and the
   byte after `stream` when the stream is refused without a search because an earlier stream
   had no `endstream` (`no_endstream_from`, specs/core/rebuild.md item 4). Today the scan
   resumes 7 bytes before each of these points (`Cursor::failed`), which searches only bytes
   that can't start a keyword, so the effect is the same.

Two things follow from these rules, and a reviewer can test each with one input:
- **No re-search inside a complete token.** No byte inside a string, name or number that
  lexed completely, or inside a reference's parts, is searched again for `obj`, `trailer` or
  `%`. No rule resumes inside a name, and a name holds no white space or delimiter, so no header
  or trailer can be found in one.
- **No skipped keyword.** Every byte after the rejected token (rules 2 and 4), from the
  rejected keyword's first byte (rule 1), or from the byte that failed (rules 3 and 6) is
  searched.

The work bound of ADR 0021 point 4 stays linear, with one named term. Its derivation in
specs/core/rebuild.md (PR #1000's branch) already counts one search of the bytes `search`
steps back over after a failure, which were lexed in the failed value and never searched
before. Rule 1 searches a subset of those bytes again: the rejected keyword's own. Rules 2, 4
and 5 search none of them, and rules 3 and 6 search only bytes no token accepted. Rule 1 also
lexes once more a rejected keyword that begins with `obj` or `trailer` (`9 0 obj [ 1 0 objXXXX…`,
`9 0 obj [ trailerXXXX…`): the next search finds it at its first byte, and the header or
trailer check lexes the whole run. The 7-byte step-back never did that for a keyword longer
than 7 bytes. Each byte is lexed at most once this way. A header or trailer check that refuses
the run doesn't move `lexed`, but the next search starts after the matched `obj` or `trailer`,
and every later match inside the run has a regular byte before it, so the look-back
(`header_start`) or the trailer's byte-before check refuses it without lexing. So the term is
at most 1 per byte. Task 2 names it in the derivation and shows whether the
bound's constant changes.

## Enforcement
1. **Types** (used). The parser's failure reports a `Resume` value. Only the lexer and the
   stream body rule can build one, through one constructor per rule (an enum with six variants),
   each at a point it saw. The scan's cursor takes a `Resume` after a failed value and has no
   other way to move `search` or `lexed` after a failure. Every `Malformed` the parser returns
   carries a `Resume`, so a new failure path has to pick a rule to compile. No subtraction
   from a lexer position remains in the scan.
2. **Lint or gate** (not used). No lint can tell a resume point computed from a position from
   one the parser reported. The type in level 1 removes the API for it instead.
3. **Measurement** (used). The scan's work-bound test (`BOUND` in
   `crates/jpdf-syntax/src/scan_tests.rs` on PR #1000's branch) measures bytes charged per byte
   on its mixed shapes. Task 2 adds a long rejected keyword that begins with `obj` and one that
   begins with `trailer` to its shapes (rule 1's lexing term).
4. **Reviewer vigilance**: P11's added check (below). It covers a failure path that a future
   change adds outside the type, such as a new stream body rule.

## Verification
Task 1's unit tests build a `Resume` for each of rules 1 to 5, one per rejected token kind and
per lexer error path, each with a near miss. Task 2's scan tests call the scan directly on one
file per rule and assert its result (the entries kept, the root chosen, or the error), each with
a near miss that differs by the rule's condition. For each rule but rule 5, and for each case
of rule 6, at least one file has a keyword (`trailer` with `/Encrypt`, or `obj`) or a `%`
starting exactly at the resume point, so a point one byte late skips it:
- rule 1: S4.1's input (`9 0 obj [` then `trailer << /Root 1 0 R /Encrypt 9 0 R >>`, refused as
  encrypted; its control without `/Encrypt` takes the trailer's root), and `9 0 obj [ 1 0 obj`
  (object 1 is found);
- rule 2: `9 0 obj [ >>trailer << /Root 1 0 R /Encrypt 9 0 R >>` and
  `9 0 obj << (x)trailer << /Root 1 0 R /Encrypt 9 0 R >>` (refused as encrypted), R5.1's input
  (`9 0 obj\n[ (1 0 obj) >>\n` after a catalog 1 with 2 pages: the catalog stays the kept
  definition of 1), and `<< (1 0 obj) /X 1 >>` (a string rejected as a key, not searched);
- rule 3: `9 0 obj <trailer << /Root 1 0 R /Encrypt 9 0 R >>` and
  `9 0 obj >trailer << /Root 1 0 R /Encrypt 9 0 R >>` (refused as encrypted);
- rule 4: `9 0 obj [ -1 0 R% 1 0 obj (x)\n` after a catalog 1 (the comment is skipped and the
  catalog stays the kept definition of 1; resuming one byte late finds the `obj` in it);
- rule 5: `9 0 obj [ (1 0 obj)` at the end of the file, after a catalog 1 (`unterminated
  array`; the `obj` in the closed string is in the last 7 bytes, so a 7-byte step-back or a
  point at the `[` redefines 1, and the catalog must stay the kept definition), and an
  unterminated `(` that runs to the end of the file and ends with ` 1 0 obj`, after a catalog 1
  (`9 0 obj (x 1 0 obj`: a step-back of 3 bytes or more finds that `obj`, and the catalog must
  stay the kept definition of 1);
- rule 6: `8 0 obj << >> stream\ntrailer << /Root 1 0 R /Encrypt 9 0 R >>` with no `endstream`
  (refused as encrypted; the near miss without `/Encrypt` takes the trailer's root), and
  `8 0 obj << >> stream  trailer << … /Encrypt 9 0 R >>` (no end-of-line marker); for the
  refusal after an earlier stream with no `endstream`, a catalog 1, then
  `8 0 obj << >> stream\nx\n` with no `endstream`, then either
  `10 0 obj << >> stream\ntrailer << /Root 1 0 R /Encrypt 9 0 R >>` (refused as encrypted; a
  scan that jumps past the rest of the file after the refusal opens it as plain) or
  `10 0 obj << >> stream% 1 0 obj (x)\n` (the refusal is at the `%`, and the catalog stays the
  kept definition of 1), each with its near miss (without `/Encrypt`; without the `%`).

Task 3 opens the same inputs through `Document::open` and the CLI and asserts the whole
outcome (pages or error, `Recovery`), with the engines' readings.

Mutation: for each rule but rule 5, and for each case of rule 6, a mutant that moves its
resume point one byte later must fail at least one of these tests. Rule 5's point is the end
of the file, so a point one byte later is equivalent there (task 2's scan clamps a point to
the end of the file and never slices past it). A point one byte earlier is an equivalent
mutant: the byte before each point is white space, a token's last byte, a hex digit, `<`, `>`
or the end-of-line marker, none of which can start `obj`, `trailer` or `%`, and `floor` and
the look-back don't depend on `search`. Replacing `Resume` with the lexer's `pos()` must fail
rules 1 and 3's tests, and a 7-byte step-back must fail rule 2's R5.1 test.

**What a broken implementation still passes:**
- A `Resume` built from `Malformed`'s offset for rule 1 instead of the keyword's first byte.
  That offset is the position before the white space and comments that precede the token. The
  scan skips a comment by its own rule, so both points find the same keywords.
- A point one byte early, for any rule (the equivalent mutants above).
- A point that is wrong on a lexer error path that the scan tests don't reach but task 1's
  unit tests do, if the unit test asserts the wrong point. The unit tests and the scan tests
  are written from this ADR, not from each other.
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
| 1 | jpdf-syntax: the parser reports where a failed parse resumes (`Resume`, rules 1 to 5; every `Malformed` of the parser and lexer carries one); unit tests per rejected token kind and per lexer error path, each with its near miss. About 400 lines | #1001 |
| 2 | Repair 1/2, part 1a: the rebuild scan (`scan.rs`, the stream length check and rule 6's `Resume`, specs/core/rebuild.md) from PR #1000's head b029922, with `Cursor::failed` taking a `Resume` (R5.1, R5.2 fixed). Its tests call the scan directly (entries, root, error), as Verification lists them, and the work-bound test runs on the scan with rule 1's long keywords. About 1400 lines, most of it reviewed in PR #1000 | task 1 |
| 3 | Repair 1/2, part 1b: wire the scan into the chain read (`XrefDocument::rebuild`, the `Malformed` trigger and its `RebuildCause`) with the engine and CLI fixtures against qpdf, mutool and pdfinfo (`crates/jpdf-engine/tests/rebuild.rs`, Verification's inputs through `Document::open`, exit 3 in specs/cli/jpdf-cli.md) from PR #1000's head. About 1150 lines | task 2 |

Tasks 2 and 3 carry #577's scope and acceptance tests. The tests on PR #1000's branch that go
through `XrefDocument::parse` (`scan_tests.rs`) move to task 3 or are rewritten on the scan in
task 2. If a task still can't be tested without the other's wiring, the Worker that claims it
splits it again by ops/TICK.md §0.

## What reviewers check against
P11 (docs/PRINCIPLES.md) gains this decision and check:
- **Decided in:** ADR 0021; ADR 0040 for where the rebuild scan resumes after a failed value.
- **Reviewers check** (added): after a failed value, the scan moves its search only to the
  `Resume` the parser reports. Nothing in the scan steps back from a lexer position by a count.
  A new failure path of the parser or the scan has a rule in ADR 0040's list and a fixture
  with a near miss. No byte inside a complete string, name or number, or inside a reference's
  parts, is searched again, and no byte after the rejected token or the reference's `R`, from
  the rejected keyword's first byte, or from the byte that failed is skipped.

Paths: P11's, unchanged (`crates/jpdf-syntax/` among them).

## Requirements on future callers
- Any later scan that resynchronizes after a parse failure takes its point from `Resume`. This
  includes #578's object streams found by the scan and a future rebuild of a content stream.
- A new token kind, lexer error or grammar error gives its `Resume` under rules 1 to 5, or
  this ADR gains a rule first.
- A new stream body rule (#578's broken `/Length` in an object stream) states its own resume
  point the way rule 6 does, with a fixture whose keyword starts at that point.

## Consequences
- Easier: the scan's position rules lose their arithmetic, and the next reviewer checks one
  type instead of a count against every token shape.
- Harder: the lexer carries the failing token's start and kind, which costs a few bytes and one
  branch per failure, never per token.
- Not covered: bytes swallowed by an unterminated string stay lost, as now. A definition or
  trailer inside them is not found, and #583's `wide` run measures whether that loses files the
  engines open. Which definition wins and which trailer decides the root stay ADR 0021's.
