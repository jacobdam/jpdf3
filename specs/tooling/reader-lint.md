# `cargo xtask reader-lint`: arms that catch `NeedData`, and state outside `DocState`

Area: tooling
ISO 32000-2 clauses: none (project tooling)
Journeys: none
Status: implemented

ADR 0045 Enforcement 2 (task 7, #1158); docs/PRINCIPLES.md P30. Code: `xtask/src/reader_lint.rs`
and its tokenizer `xtask/src/reader_lint/lex.rs`.

## Behavior
`cargo xtask reader-lint` (no arguments), run from the repository root, reads the non-test code
of `jpdf-syntax`, `jpdf-cos` and `jpdf-engine` and fails (exit 1) on each site below that the
allow list doesn't cover. It is also a step of `cargo xtask ci linux`
(specs/tooling/ci-linux.md item 3b). It reads syntax, not types (ADR 0045 Enforcement 2).

1. **What it reads.** For each crate of `SCOPE` (`crates/jpdf-syntax`, `crates/jpdf-cos`,
   `crates/jpdf-engine`), `src/lib.rs`, then every file a non-test `mod NAME;` of a file it read
   names: the `#[path = "…"]` before it, relative to that file's directory, else `NAME.rs` or
   `NAME/mod.rs` in its module directory (the file's directory for `lib.rs`, `main.rs` and
   `mod.rs`, else the directory named after the file). Integration tests (`tests/`) and files no
   such `mod` names are not compiled into the crate and are not read.
   **Test code is left out:** an item after the exact attribute `#[cfg(test)]` (with any
   attributes after it) up to its first `;` or `,`, the end of its first `{…}` group, or the end
   of the group it is in, whichever comes first. So a test module, a test function, a test
   `thread_local!`, a test field, a test statement and a test arm are left out. An item cut short
   by that rule (a `#[cfg(test)] const` whose value holds braces) is linted on: more, never less.
   `cfg(test)` written any other way (`cfg(all(test))`, `#![cfg(test)]`) is not test code to the
   lint.
   The tokenizer drops comments (nested block comments included) and reads string literals
   (`"…"`, `b"…"`, `c"…"`, raw `r#"…"#`, `br…`, `cr…`), character and byte literals and
   lifetimes, so text in them is never code. A raw identifier `r#X` is the name `X` (`r#Cell` is
   `Cell`, `r#Err` is `Err`), except for a keyword the lint reads (`match`, `if`, `let`, `fn`,
   `mod` and the others of `KEYWORDS` in `lex.rs`), which keeps its `r#`: `r#match` is not a
   `match` (R1.3 of PR #1258).
2. **Rule `need-data-arm`.** An arm of a `match`, or the pattern of each `let` in the condition
   of an `if` or `while` (`if let`, `else if let`, `while let`, and every `let` of a chain,
   `if x && let …` included; a match guard's `let`s are read from the arm, from its `if` to its
   `=>`, with the arm's body as theirs), that names `NeedData` (any path ending in it, `SyntaxError::NeedData`
   and `Self::NeedData` alike) and does anything but return it unchanged (item 3). ADR 0045 names
   one exception, the engine's supply loop (task 9, #1159), which is on the allow list by file
   and function (item 6).
3. **Returned unchanged.** The arm binds the whole error, as `b @ …` (the pattern is the error)
   or `Err(b @ …)` spanning the pattern, and its body, after an optional `{ … }` around it and an
   optional `return` (with its `;`), is exactly one of: `Err(b)`, `Err(b.into())`; or, for
   `b @ …` only, `b` or `b.into()`. Anything else (a body with another statement, `Err(b)?`, a
   wrapper, another name) is a site. An arm with a guard may return it unchanged, but it doesn't
   count as the earlier arm of item 4 (its guard can let `NeedData` through).
4. **Rule `catch-all`.** In a `match`, an arm before which no arm without a guard returns
   `NeedData` unchanged, whose pattern holds anywhere (in a tuple, an or-pattern, under `Some`)
   `Err(X)` with `X` one of `_`, `..`, a binding (`e`, `mut e`, `ref e`, `ref mut e`) or `e @ _`,
   or an or-pattern with one such alternative (`Err(SyntaxError::Limit(_) | _)`, parentheses
   around it included; such an arm is a site even when its body returns the binding, since the
   lint reads no binding from an or-pattern: write it as separate arms),
   unless that `Err(e)` spans the whole pattern and the body returns `e` unchanged (`Err(e)` or
   `Err(e.into())`, as item 3). A guard doesn't make an arm specific: `Err(_) if c` is a site.
   It also reads two catch-alls the ADR's examples imply:
   - in a `match` over a `Result` (an arm's pattern starts with `Ok` or `Err`), an arm whose
     pattern is `_` or a binding, unless the binding's body is `b`, `b?`, `Some(b?)` or `Ok(b?)`
     (with an optional `return` and braces): it passes the whole `Result` on;
   - in a `match` over an error (an arm's pattern starts with `SyntaxError::` or `CosError::`),
     an arm whose pattern is `_` or a binding, unless the body returns the binding unchanged as
     item 3 allows for `b @ …`.

   `Err(MEMORY)`, `Err(Kind::A)` (a constant or a path), `Err(true)` and `Err(self)` are
   specific, not catch-alls. An arm whose pattern names `NeedData` is judged by item 2 only.
5. **Rule `cell`.** In `jpdf-syntax` and `jpdf-cos` only, every `Cell` or `RefCell` identifier
   (a field's type, a type alias, a local, a path such as `std::cell::Cell::get`) outside
   `CELL_MODULES`: `crates/jpdf-syntax/src/doc_state.rs` (`DocState`),
   `crates/jpdf-syntax/src/file_bytes.rs` (`FileBytes`, whose pins and recency ADR 0045 point 8
   keeps outside the restore) and `crates/jpdf-syntax/src/value_cache.rs` (the value cache,
   whose values, records and recency ADR 0046 point 9 (c) keeps outside the restore; #1239). It
   reads every identifier, not only fields, so an alias or a wrapper can't hide one. `OnceCell`
   and other names are not read (the ADRs name these two).
6. **Allow list** (`ENTRIES`): each entry names a file, a function (the innermost `fn` whose body
   holds the site; `-` outside any), a rule, an exact count and a reason, and covers exactly that
   many sites of that rule in that function. A count that doesn't match (more sites or fewer,
   none included) is a problem, so a new site in a listed function, or an entry whose site went
   away, fails the run. No entry covers an `unreadable` site. The entries on main:
   - `xref.rs` `compressed`, `read_chain` and `parse_section`, `catch-all`: ADR 0045's three
     `try_from` sites, whose error is `TryFromIntError`, not a `SyntaxError`;
   - `lexer.rs` `reference_tail`, `catch-all`: `_` over `classify_regular`, which reads a word
     already lexed from memory and no byte of the file, so it can't return `NeedData`;
   - `xref.rs` `stopped`, `need-data-arm`: the restore of ADR 0045 point 4, which puts `DocState`
     back to the last commit point and returns `got`, the `NeedData` unchanged, after the
     `if let` (task 5 put it in `jpdf-syntax`; it is the operation boundary, like the supply
     loop);
   - `error.rs` `fmt` and `jpdf-engine` `lib.rs` `fmt`, `need-data-arm`: `Display` of
     `SyntaxError` and of `EngineError`, which write the message and handle nothing;
   - `xref.rs` `read` and `rebuilt_by_scan`, `catch-all`: `Err(e)` goes on unchanged inside a
     `ReadFailure` with the store, which the engine's supply loop takes `NeedData` out of
     (`From<ReadFailure> for Stop`). The ADR allows neither by name (their error is a
     `SyntaxError`, outside the supply loop): like `stopped`, they are allowed by analogy, as the
     supply loop's carrier. The lint can't see an edit that keeps one arm and swallows `NeedData`
     there (an entry is a count per function); the starved opens of
     crates/jpdf-engine/tests/supply.rs can;
   - `xref.rs` `rebuild` and `jpdf-engine` `lib.rs` `open_store` (one of its two),
     `catch-all`: the `Err` of a `Result<_, FileBytes>` holds the store when the scan finds no
     root, not an error;
   - the engine's supply loop (ADR 0045 point 11; task 9, #1159, PR #1261), in
     `jpdf-engine` `lib.rs`: `from`, two `need-data-arm` sites (`From<SyntaxError> for
     EngineError` and `From<ReadFailure> for Stop` carry `NeedData` on with the same chunks) and
     one `catch-all` (the second's `e =>`, after the arm that takes every `NeedData`); `walk`,
     one `need-data-arm` (the walk's `NeedData` becomes `Stop::NeedData` with the store) and
     one `catch-all` (`walk => Ok((xref, walk))`, after it); `run`, `need-data-arm`
     (`Opening::run` asks for the chunks); `run_once`, `need-data-arm` (`Step::NeedData`
     becomes `EngineError::NeedData`); and `open_store`'s other `catch-all`,
     `walk => (first, walk)`, whose `NeedData` `walk` took out;
   - the rebuild scan's batch (ADR 0045 point 8; #1161), in `scan.rs` `scan`: one
     `need-data-arm` (the `NeedData` goes on naming every chunk it named plus the chunks not
     held forward from its read, specs/core/rebuild.md item 7) and one `catch-all` (`Err(e)`,
     after that arm).
7. **No known findings.** Every entry has a reason. Before #1159 merged, this lint's draft
   held `From<SyntaxError> for EngineError`, which mapped `NeedData` to `Unsupported`, as a
   known finding naming #1159 (#1158's note from PR #1221 R1.4); PR #1261 replaced that arm with
   one that passes `NeedData` on, so the draft's known-finding kind went with it and the arm is
   an allowance of the supply loop (item 6). An entry whose count is off prints its
   reason (item 8).
8. **Output** (stderr): `reader-lint: <file>:<line>: <function>: <rule>: <what>` per site that is a problem and
   `reader-lint: entry `<file> <function> <rule>` (<reason>) expects N site(s), found M` per entry whose
   count is off, then `reader-lint: N problem(s)` (exit 1), or
   `reader-lint: ok (<files> files, <matches> matches)` (exit 0).

## Persistence
None: it reads source files and writes nothing.

## Undo
Not applicable.

## Errors
Exit 1, with one line `reader-lint: <reason>`, before any site is judged, when a crate's
`src/lib.rs` or a file a `mod` names is missing, is not a regular file, has a symlink on its path
below the repository root (a symlinked file or directory: its real path must be the path the
walk built) or is larger than 4 MiB; when a `mod` names both `NAME.rs` and `NAME/mod.rs`, or one file twice; when a
`#[path]` holds `..` or starts with `/`; when a `mod NAME;` sits inside a block (an inline
module's, whose directory the lint doesn't compute); when a crate names more than 512 files; and
when a file doesn't tokenize (an unterminated string, raw string, character literal or block
comment, or unbalanced brackets). A run that read no `match` at all fails (`no match read:
nothing was checked`).
**Unreadable sites** (rule `unreadable`, never allowed, so each fails the run): a `match` whose
scrutinee holds, outside brackets, `if`, `match`, `loop`, `while`, `for`, `async`, `const`,
`else` or a label, or is empty (`match { x } {`); a `match` with no arms block; an arm with no
`=>`, an empty pattern or no body; a block-bodied arm followed by `.` or `?`; a labeled arm body
that is not a block, `loop`, `while` or `for` (`'a: x`); an `if`-bodied arm
whose `else` is not followed by `if` or a block; an `if let` with no block or a `let` with no `=`;
and `include!`, whose file the lint doesn't read. Rewriting the code (a `let` before the
`match`) clears them.

## Limits
Files: at most 4 MiB each (the largest source on main is under 200 KiB) and 512 per crate (19
in all on main), both checked before reading; the walk visits each file once (a second visit is an
error), so it ends. Every scan moves forward over a token list built once per file, skipping
bracket groups by their precomputed closing index, so a file is linted in time linear in its
tokens times its `fn`s (for the function names) and its `match` arms. Below an `Err(…)`, the
lint reads the pattern down to level `MAX_PATTERN_DEPTH` = 8: removing a pair of parentheses,
splitting at `|` and reading past a `b @` each go one level down, so the levels read are 0 to 8
(9 levels), each at most three linear passes over its tokens (the parenthesis check, the `|`
split, then the wildcard or binding check), with bounded stack. A pattern that reaches level 9
matches anything to the lint (fail-closed): directly under `Err(…)` it is a `catch-all` site,
and after `b @` it makes `b` a binding of the whole error, so the arm is a site unless it
returns `b` unchanged (item 3). A parenthesized or-group costs two levels, so
`Err(A | (B | (C | (D | E))))` is read to its end, while
`Err(A | (B | (C | (D | (E | F)))))`, with one group more, is a site
(`deep_patterns_are_bounded`: both of these, the cap and one past it, and 20000 levels of each
form; R4.1 and R5.2 of PR #1258).

## Security
Inputs are the repository's own source files; it writes nothing and runs nothing. A file whose
real path differs from the path the walk built (a symlinked file or directory on the way) is
refused, so the walk stays in the checkout.
Self-check:
- Arithmetic: indexes only, each bounded by the token list's length (`get` where a bound isn't
  already checked).
- What broken implementation still passes? Each term has a should-reject case and a near-miss
  should-accept case in `xtask/src/reader_lint/tests.rs` (Tests). The lint itself cannot see a
  combinator that drops `NeedData` (`.ok()`, `.unwrap_or(…)`, `if let Ok(…) = … else`), a
  `matches!` predicate followed by a swallow, a write that skips the undo log, or a `Cell` under
  another name (`OnceCell`, an atomic), a catch-all outside a `match` (`if let Err(_) = r {
  return Ok(None); }`), a `let … else` with any pattern (item 2 reads `match` arms and the
  `let`s of `if` and `while` conditions only), or an arm body that starts with the keyword for
  unchecked code (the crates forbid it, CONSTITUTION 3, so the lint doesn't read it): those are P30's reviewer vigilance and the starved-source
  harness's (ADR 0045 Enforcement 3 and 4). Its `catch-all` rule over a `Result` or an error
  reads only a `match` whose arms name `Ok`, `Err`, `SyntaxError::` or `CosError::` at a
  pattern's start.
- A run where nothing was checked fails: a missing `lib.rs` is an error and a run with no
  `match` read is a problem.
- Its parser is fail-closed where it can't delimit code (Errors, Unreadable sites), and its test
  filter errs toward reading more (Behavior item 1).

## Accessibility
Not applicable (a command-line check).

## Platforms
Any host with the Rust toolchain; it is plain Rust with no external tool. `ci linux` runs it.

## Performance
About 0.1 s of CPU on the three crates (19 files, 123 `match` expressions on main, measured
on the Mac mini), after the xtask build.

## Tests
`xtask/src/reader_lint/tests.rs`:
- `lexer_skips_comments_strings_and_literals`, `lexer_errors_fail_the_file`,
  `lines_count_across_comments_and_strings`: item 1's tokenizer, with the same text as code as
  the control.
- `need_data_arms`, `need_data_in_if_let_and_while_let`: items 2 and 3, each body form accepted
  and its near misses (`e` where `Err(e)` is needed, `Err(e)?`, another statement, another
  name, no binding) rejected.
- `catch_all_err_arms`, `an_earlier_unchanged_need_data_arm_covers_later_catch_alls`,
  `catch_all_arms_over_a_result_or_an_error`: item 4, each wildcard form, nested and guarded
  ones, the earlier arm (later, guarded or changing it doesn't cover), and the near misses of each
  opener (`Some`, `Token::`, `Self::`, `Okay`).
- `arm_bodies_without_commas`, `unreadable_matches`: block-like arm bodies with no comma, and each
  unreadable site with its readable near miss.
- `test_code_is_skipped`: each kind of `#[cfg(test)]` item left out, and each other spelling
  linted.
- `sites_name_the_innermost_function`, `cell_rule`: function names (nested, closure, outside
  any `fn`, a `fn` pointer type) and item 5 in a syntax file, an engine file and each
  `CELL_MODULES` file.
- `the_module_walk_reads_non_test_modules`, `module_walk_errors`: item 1's walk (`#[path]`,
  `pub(crate) mod`, `mod.rs`, nested files, unreached test and orphan files, a `#[doc]` that is
  not a `#[path]`) and each walk error, a symlinked file and a symlinked directory included.
- `file_size_and_count_caps`: both caps at their boundary and one past it (through
  `lint_capped`, with small caps), and the committed values 4 MiB and 512.
- `judge_entries`, `unreadable_sites_are_never_allowed`: items 6 and 7.
- `the_repository_passes`: the three crates on main pass with `ENTRIES`, each entry used.

`xtask/src/ci_linux.rs`'s driver tests run the step in its place, and
`xtask/tests/check_specs.rs` sees its line in a `ci linux` run.
