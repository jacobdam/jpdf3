# Where a failed parse resumes (`Resume`)

Area: syntax (`crates/jpdf-syntax/src/lexer.rs`)
ISO 32000-2 clauses: §7.2 (lexical conventions), §7.3 (objects), §7.3.10 (indirect references)
Journeys: none (no UI; the reading of a damaged file, through the rebuild scan of #1031)
Status: implemented (#1030, ADR 0040 task 1)

Decided in ADR 0040 (rules 1 to 5, Enforcement level 1) and P11. The rebuild scan (#1031, task
2) is the first reader of the point; this part adds the point and changes no reading.

## Behavior
1. **The error.** The lexer's `next_token` and the parser's `parse_object` return
   `ParseError`, a crate-private type: `Malformed { what, offset, resume }` for a value that
   fails to lex or parse, `Stop(SyntaxError)` for anything else (a limit, the memory refusal).
   `what` and `offset` are what `SyntaxError::Malformed` held before, unchanged. Converting to
   `SyntaxError` (every caller but the scan, through `?` or `map_err`) drops `resume` and
   returns the same error as before this change, so no open, resolve or message changes.
2. **The point.** `Resume` is a byte offset into the parser's input with the rule that chose
   it. It is built only in `lexer.rs`, by one private constructor per rule, so a caller can't
   make one from a position it computed. Its accessors (`at`, `rule`, `ParseError::resume`) are
   compiled for tests only until #1031's scan reads them (an accessor nothing reads would be a
   dead-code warning, which the workspace denies).
3. **The rules**, one per malformed path; the path's `what` text is in brackets:

   | Rule | Path | Point |
   |---|---|---|
   | 1 | a keyword where a value belongs (`unexpected keyword`), or as a dictionary key (`dictionary key is not a name`) | the keyword's first byte, after any white space or comment |
   | 2 | `]` or `>>` where a value belongs (`unexpected container end`); a string, number, `[`, `<<`, `]` as a key (`dictionary key is not a name`); `>>` right after a key (`dictionary key without value`); a number lexed in full and out of range (`integer out of range`, `real number out of range`, `invalid real number`) | the byte after the token's last byte |
   | 3 | a `>` not followed by `>` (`unexpected '>'`) | the byte after the `>` |
   | 3 | `)`, `{` or `}` (`unexpected delimiter`) | that byte |
   | 3 | a byte in a hex string that is not a hex digit, white space or `>` (`invalid hexadecimal string`) | that byte |
   | 4 | `num gen R` whose number doesn't fit `u32` or generation `u16` (`invalid object reference`) | the byte after the `R` |
   | 5 | no token where a value starts (`unexpected end of file`), in an array or dictionary (`unterminated array`, `unterminated dictionary`), or a string the input ends in (`unterminated literal string`, `unterminated hexadecimal string`) | the input's end |

   A name is never rejected. `invalid real number` is not reachable: the numeric check before it
   admits only `[+-]? digits? . digits?` with a digit, which `f64::from_str` takes; the path
   keeps rule 2 as ADR 0040 gives it, and no test reaches it.
   `reference_tail`'s look-ahead discards a malformed generation token (the integer before it
   is answered), as before; it has no point of its own.
4. **No other change.** `parse_section` in `xref.rs` still reads bytes that don't lex at a
   section offset as "not a section": its match on `SyntaxError::Malformed` becomes one on
   `ParseError::Malformed`. The other callers in `xref.rs`, `xref_stream.rs` and `objstm.rs`
   convert through `?` or `map_err`. No `Limits` check, budget or charge moves.
5. **What the type doesn't stop.** The lexer's helpers (`check`, `name`, `escape`,
   `skip_run`, …) return `SyntaxError` and pass through `?` as a `Stop`. None returns a
   `Malformed` today; one that did would reach a scan as a stop with no point. A narrower
   limit-only error for them is #1126.

## Persistence
None: a parse result, not saved.

## Undo
None.

## Errors
Unchanged: every message and offset a user sees is the `SyntaxError` of before.

## Limits
No limit changes. A `Stop` (`LimitExceeded`, the memory refusal) carries no point, so no scan
goes on after a limit. Positions only grow by `saturating_add` within the input.

## Security
- Arithmetic: the one sum is `offset + word.len()` for rule 2 after a regular run, both at
  most the input length (`saturating_add`).
- What broken implementation still passes the tests? A point one byte early, for rules 1 to 4
  (ADR 0040, Verification: the byte before each point can't start `obj`, `trailer` or `%`, so
  #1031's scan finds the same keywords); the rows pin the exact byte, so they fail it, but no
  scan test exists yet to show it is harmless. A point that is right but whose rule is wrong
  fails the `rule` column. A point taken from the lexer's position after the failure fails
  every rule 1 row and `<trailer`; one taken from `Malformed`'s offset fails `[ trailer …`
  (offset 1, point 2) and the comment row.
- What the tests can't see: whether the scan uses the point (#1031's tests).

## Accessibility
None (no UI).

## Platforms
Same everywhere (core crate).

## Performance
One more word per token (its start, returned with it), one per byte of a hex string (the
byte's offset, a local) and one `Resume` per failure; not measured, as no loop or allocation changes.

## Tests
`crates/jpdf-syntax/src/resume_tests.rs`:
- `every_malformed_path_reports_its_resume_point`: one table row per path of item 3 and per
  token kind a rule rejects, with `what`, `offset`, the rule and the input from the point to the
  end, which pins the point to the byte; ADR 0040's Verification inputs at the parser level
  (S4.1's `trailer`, R5.1's closed string, the reference before a comment, a closed string in
  an unterminated array, an unterminated string ending in ` 1 0 obj`).
- `a_real_out_of_range_resumes_after_its_run`, with its near miss.
- `near_misses_parse`: each row's input without the rule's condition parses.
- `an_inner_failure_keeps_its_point`: a failure three containers deep keeps its point.
- `a_limit_has_no_resume_point_and_conversion_keeps_the_error`: a limit is a `Stop` with no
  point; both kinds convert to the `SyntaxError` of before.

The crate's existing tests convert the new error with `map_err(SyntaxError::from)`; no
assertion changes.
