# cargo xtask check-instructions: the instruction lint

Area: tooling
ISO 32000-2 clauses: none (project tooling)
Journeys: none (development tool; ops/adr/0028-a-session-loads-only-its-own-instructions.md, Enforcement 2;
ops/adr/0029-decisions-are-filed-by-kind.md, Enforcement)
Status: implemented

## Behavior
`cargo xtask check-instructions` (module `xtask/src/instructions.rs`, ops/PRINCIPLES.md P17)
reads every tracked file (`git ls-files -z`, as issue-lint does) and reports, one line each:
1. **A TICK-prefixed run that cites a moved section**, in any live file. A *run* is a `§`
   item followed by more items joined by `,`, `and`, `or` (an item: `§`, digits, optional
   `.digits` parts and `'s`; for `§2`, an optional `rule` or `rules` and a list of letters a
   to k, each ending a word, joined by `,`, `and`, `or`). It cites a moved section when an
   item's number is 3 to 11, or it is `§2` with g, h, j or k anywhere in its list
   (`§2 rules d and g` cites g): ADR 0028's clause 2 kept rules d and i in the core (PR #826), so only those
   four letters moved. The word before the run decides its owner, read across line breaks (a
   document name that ends one line owns a run that starts the next, the misread of PR #826's
   commit 87c14c7): `TICK`, `TICK.md` or a path ending `/TICK.md`, after stripping quotes,
   backticks, brackets, parentheses, `§` and `'s`, is the core; a word that is only such
   punctuation is skipped, so a parenthesis or a doubled `§` between `TICK` and the run
   doesn't hide it. Live files are every file but the records: those
   under `ops/journal/`, `ops/lessons/pending/`, `docs/retros/`, `docs/audits/`,
   `ops/proposals/`, and the numbered ADRs `docs/adr/NNNN-*.md` and `ops/adr/NNNN-*.md`.
2. **A bare run that cites a moved section**, in an instruction file (ops/TICK.md and the files
   under `ops/tick/` and under `ops/lessons/` outside `pending/`): a run whose owner is neither
   the core nor another document (`ADR` and four digits, `PLAN`, `AUTOMATION`, `CONTRACT`,
   `CONSTITUTION`, with or without `.md`, or a word holding `/` or ending `.md`, `.rs`, `.toml`,
   `.py`, `.sh`, `.yml`, `.json`). In ops/TICK.md, the text between `<!-- former-sections -->`
   and `<!-- /former-sections -->` is skipped by both checks.
3. **A path that names no file:** a string literal in `xtask/src/next_session.rs` or under
   `xtask/src/next_session/` that starts `ops/tick/` or `ops/lessons/` (read from a `"` up to
   white space, `"` or `\`; one ending in `/` needs a tracked file under it); a `Next: ` or
   `Lessons: ` line in a file under `ops/tick/`; a `lessons` name in ops/areas.toml
   (`ops/lessons/<name>.md`; an unreadable ops/areas.toml is a problem too).
4. **A `Lessons:` line out of place:** each file of the table (ADR 0028 clause 4: review.md,
   record.md, planner.md, retro.md → their own lesson file; design-technical.md and
   design-product.md → `ops/lessons/design.md`) whose first line isn't exactly `Lessons:
   ops/lessons/<file>.md`, or that has a second line starting `Lessons:`.
5. **An orphan:** a `.md` file directly under `ops/tick/` or `ops/lessons/` that no session
   reaches. The roots are the literals of item 3, the `lessons` names and, for
   `ops/lessons/all.md`, a mention in ops/TICK.md's §1 (from its `## 1.` heading to `## 2.`);
   from them the `Next:` and `Lessons:` lines of `ops/tick/` files are followed, transitively,
   so two files that only name each other are both orphans.
6. **A decision record out of place** (module `xtask/src/decisions.rs`, ADR 0029,
   ops/PRINCIPLES.md P18). A numbered ADR is a file `NNNN-<rest>.md` (four digits, a hyphen,
   at least one more character) directly under `docs/adr/` or `ops/adr/`; a principle ID is
   the `P<n>` of a `## P<n>. ` heading in docs/PRINCIPLES.md or ops/PRINCIPLES.md. Problems:
   - an ADR number held by two files, in one folder or across both (reported on the later
     path);
   - `docs/adr/README.md` or `ops/adr/README.md` missing, or not containing the file name of
     an ADR of its own folder; `docs/adr/README.md` not containing the `ops/adr/<file>` path
     of each process ADR that ADR 0029 moved out of it (0001, 0009, 0010, 0011, 0012, 0014,
     0015, 0018, 0019, 0020, 0026, 0027, 0028), so a record's old `docs/adr/` path resolves there; a
     later process ADR need not be there;
   - docs/PRINCIPLES.md or ops/PRINCIPLES.md missing, or a principle ID defined in both (or
     twice);
   - in a live file (item 1's terms), a reference `docs/adr/<x>` or `ops/adr/<x>` (not
     preceded by a letter, digit, `_`, `-` or `.`; `<x>` is the run of letters, digits, `_`,
     `-`, `.` and `/` after it, a trailing `.` dropped) whose `<x>` starts with an ADR number,
     or is four digits, that the folder doesn't hold (the message names the folder that does,
     if any), or whose `<x>` starts with `_` or is `README.md` and names no tracked file;
   - in a live file, `docs/PRINCIPLES.md P<n>` or `ops/PRINCIPLES.md P<n>` where that file
     doesn't define `P<n>` (the message names the file that does, if any).
   Which kind a decision constrains is not checked (reviewer vigilance, P18).

It prints `check-instructions: <path>[:<line>]: <problem>` per problem on stderr, then
`check-instructions: ok (<n> files)` or `check-instructions: <n> problem(s)`; item 6's
problems follow items 1 to 5's. Exit 0 clean, 1
with problems, 2 when it can't run (a failed `git ls-files`, an empty list). It is also the
`check-instructions` step of `cargo xtask ci linux` (specs/tooling/ci-linux.md), after
`check-specs`.

## Persistence
None (read-only).

## Undo
Not applicable.

## Errors
A tracked file that is missing from the working tree, a symlink, larger than 8 MiB or not
UTF-8 is listed with no text: it exists for items 3 and 5, and it can't hold a reference.

## Limits
Files over 8 MiB are not read (`MAX_FILE`; no instruction or source file comes near it;
`read_size_boundary` tests 8 MiB read and one byte more not). Items 1 to 5 scan each file
once from left to right, and each `§` is read once; item 6 adds four passes per file (one per
folder and principles file name). Each problem's line number counts the line breaks before it,
so a file with many problems costs problems × file size (items 1 and 6 alike); the files are
the repository's own, and nothing panics.

## Security
Inputs are the repository's own files; nothing runs, nothing is written. Self-check:
- Arithmetic: offsets come from the text's own lengths (`saturating_sub`, `get`); no index
  can panic on any input.
- What broken implementation still passes? Each check has a should-report case and a near
  miss in `xtask/src/instructions.rs` tests (`each_problem_alone`, each change to a clean base
  giving exactly its one problem; the base itself clean): the TICK prefix in a spec and in a
  template, a bare run in a type file, in a lesson file across a line break and in the core
  after the table; a `Next:` and a `Lessons:` target that is missing; each table row's first
  line not first (two forms), wrong or repeated (and every line missing in the `ci linux`
  fixture test, `xtask/tests/check_specs.rs`); a missing literal file and directory; a missing
  `lessons` name; an orphan type file and lesson file, and all.md mentioned only outside §1.
  Near misses: records (a numbered ADR, a journal, pending lessons, proposals, audits) and a
  bare run outside the instruction files report nothing, nor does the former-section table.
  Item 6 has its own clean base and cases in `xtask/src/decisions.rs` tests: a number in both
  folders, each index missing an entry (its own folder's and the moved one), an ID in both
  principles files and twice in one, each missing index and principles file (exact output),
  a live reference to an ADR in the other folder (by full name and by bare number), to a
  number neither holds, to a missing `_`-file and to a missing index, and to a principle in
  the other file or in neither. Near misses: a record naming an old path, a relative
  `../../ops/adr/` link, `xdocs/adr/`, a bare folder name, a placeholder such as
  `docs/adr/NNNN-title.md`, and a later process ADR listed only in its own index. The tests
  use `instructions::record` itself, with its cases (a numbered ADR in each folder; a file
  under a numbered name's folder, a `.txt`, the index and the template are live). The fixtures spell the folders and files
  through placeholders, so the module's own text names none of them.
  The owner rule has one case per document form, `TICKET` and `PLANS` beside them, and the
  punctuation-only words skipped; the item rule one per moved and kept number and rule letter
  (d and i kept, `gh` not a letter), and lists with a moved letter after a kept one. An
  orphan type file that names itself and a lesson file is still an orphan.
- Still passes broken, as ADR 0028 Verification says: a reference in words, a bare run in a
  live file outside the instruction files, a TICK section inside another document's run
  (`ADR 0011 §2 and §8` meaning TICK's), a `Load:` path assembled by `format!` (the routing
  tests see it, the literal scan doesn't), and a lesson entry filed for the wrong audience.
  A literal in a comment is read like one in code. The check that the live repository is
  clean is the `ci linux` step itself; tests run on fixtures.

## Accessibility
Not applicable (command-line tool).

## Platforms
macOS and Linux; it needs `git` on `PATH`.

## Performance
One `git ls-files` and one read per tracked file (about 1,400 files, under a second).

## Tests
`xtask/src/instructions.rs`: `who_owns_a_run`, `moved_items`,
`runs_join_items_and_take_their_owner_across_lines`, `the_base_is_clean`,
`each_problem_alone`, `read_size_boundary`; `xtask/src/decisions.rs` (item 6):
`the_base_is_clean`, `each_problem_alone`, `a_number_in_both_folders`,
`a_number_twice_in_one_folder`, `moved_is_the_adrs_adr_0029_moved_and_the_spec_lists_them`,
`a_missing_index_or_principles_file`, `a_later_process_adr_needs_only_its_own_index`,
`only_numbered_adrs_directly_in_a_folder_are_records`, `references_and_ids`;
`xtask/src/ci_linux.rs`'s order tests include the step.
