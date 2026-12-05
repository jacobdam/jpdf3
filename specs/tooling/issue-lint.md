# cargo xtask issue-lint and ops/areas.toml

Area: tooling
ISO 32000-2 clauses: none (project tooling)
Journeys: none (development tool; docs/adr/0011-session-types-and-scheduler.md §4)
Status: implemented

## Behavior
ADR 0011 §4 makes problem detection mechanical: every issue carries exactly one `area:<name>`
label from `ops/areas.toml` and exactly one `origin:` label, and a follow-up issue names its
parent on a `Follow-up of: #N` line. This is task 4 part 1 of 3 (#246): the area list and the
lint. Part 2 (#308) creates the labels and labels every open issue (its per-area metrics are #809);
part 3 (#247) adds the area threshold, the `design-pending` freeze and the Gardener. Part 2's
labels landed on 2026-12-05 (the per-area metrics split off to #809): the lint reported
`177 open issues, no problems` on the live repo then, and a session that files an issue sets
both labels (ops/TICK.md §0).

### `ops/areas.toml`
A strict subset of TOML: one `[[area]]` table per area, each with exactly these keys, in any
order (`lessons` may be missing to the parser; the lint reports it):

```toml
[[area]]
name = "engine"
kind = "product"
lessons = ["engine", "specs"]
paths = ["crates/jpdf-engine/", "tools/jpdf-cli/"]
```

- `name`: `[a-z][a-z0-9-]*`, at most 45 bytes (a GitHub label holds 50; `area:` takes 5). The
  label is `area:<name>`. Names are unique.
- `kind`: `"product"` or `"process"`. Process areas are the autonomy system itself (ADR 0011
  §3); a `process` and a `records` area, both `kind = "process"`, must exist. The file adds a
  third process area, `judge` (the judge, CI and the dependency policy, all protected), and
  makes `tooling` (xtask, fuzz, bench, corpus and test-generation tools) a product area, like
  `fuzz/` in the interim product-merge rule. So once part 2 and part 3 make product merges
  area-based (replacing ADR 0011 §3's interim path list), a merge of an issue in `tooling`
  counts and one in `judge` doesn't; part 3 (#247), which replaces the interim rule, checks
  these kinds against its replays and changes them in its PR if they fail.
- `paths`: one or more repository paths, each a tracked file or, ending in `/`, a directory. A
  path is relative (no leading `/`), has no empty, `.` or `..` segment, no `\`, no whitespace
  and no `*`; no path is listed twice in the file. Paths may nest (`ops/` and `ops/journal/`):
  the longest listed path that is a prefix of a file owns it (the rule part 2's area-based
  consumers use; part 1 only lists paths). A file no path covers belongs to no area.
- `lessons` (ADR 0028 clause 4): the lesson files `cargo xtask next-session` loads for a pick
  of an issue in the area, each name standing for `ops/lessons/<name>.md`
  (specs/tooling/next-session.md, *Lesson files*). An array of names in the `name` form
  (`[a-z][a-z0-9-]*`, at most 45 bytes), each once; `[]` (no lesson file of its own) is
  allowed. A repeated key, a bad or repeated name or an array that doesn't close is an error
  naming the area's line. The parser takes an area without the key (`None`), so a new area
  doesn't stop the scheduler; the lint reports it (below).
- Accepted syntax: blank lines, full-line `#` comments (not inside an array), `[[area]]`
  headers, `key = "string"`, and `key = [ "a", "b" ]` arrays that may span lines and may end
  with a comma. Strings hold no `\`, `"`, or control characters, and strings inside an array
  also no `,` or `]` (the parser splits arrays on them). Anything else (another table, an inline comment, an
  escape, a key outside a table, an unknown or repeated key, a missing key) is an error naming
  the line.
- **`[capacity]`** (ADR 0027 clause 1, #807): at most one `[capacity]` header, after which
  `key = <number>` lines up to the next `[[area]]` set its three keys, `product`, `ops` and
  `window`, each exactly once, in any order. A value is ASCII digits without a leading zero,
  from 1 to 100 (`MAX_CAPACITY`); a quoted, negative or zero value, an unknown or repeated key,
  a second header or a missing key is an error, and so is a `window` that isn't a multiple of
  `product + ops`. The table is optional to this parser (`parse_config` returns `None`
  without it); `cargo xtask next-session` requires it, so the lint reports a missing table as
  a problem (below).

### `cargo xtask issue-lint [--from DIR]`
Read-only: it runs `git ls-files`, `gh issue list --state open --limit 1000 --json
number,labels,body,milestone` and `gh api repos/jacobdam/jpdf3/milestones?state=open&per_page=100`
(the open milestones, ADR 0027 task 5, #808) and writes nothing. `--from DIR` reads
`DIR/areas.toml`, `DIR/tree.txt` (one tracked path per line; the live run reads `git ls-files
-z`, so paths are not C-quoted, and a tracked path holding a line break is exit 2),
`DIR/issues.json` and `DIR/milestones.json` instead, for tests. The *current milestone* is the
open milestone titled `M<digits>` with the smallest number (none when no title has that form).
The number is read by `next_session::milestone_number`, the function `cargo xtask
next-session` reads it with, so the two agree on every title (`M00000000000000000001` is 1;
digits past `u64` are not a number).

For each open issue, in number order, it reports one stdout line per problem,
`#<n>: <problem>`:
- `no area: label` / `no origin: label`;
- `<k> area: labels` / `<k> origin: labels` when there are two or more;
- `unknown area label <name>` / `unknown origin label <name>` for each label that starts with
  `area:` / `origin:` (compared without case) but is not exactly `area:<a listed name>` /
  `origin:<owner|review|audit|qc|discovery|follow-up>` (so `Area:engine`, `area: engine` and
  `area:` are unknown; the name is printed with Rust's `{:?}` escaping, since label names are
  data);
- `origin:follow-up without a Follow-up of: #N line`;
- `Follow-up of: line but origin is not follow-up` (only when the issue has exactly one known
  origin label);
- `malformed Follow-up of: line <line>` for a line that starts with `follow-up of:` (compared
  without case, after leading whitespace) but isn't exactly `Follow-up of: #<N>` (trailing
  whitespace and `\r` allowed; `N` a decimal integer ≥ 1 with no leading zero that fits in
  `u64`);
- `<k> Follow-up of: lines` when two or more well-formed lines are present (a follow-up has
  one parent; malformed lines are reported on their own and not counted here);
- `Follow-up of: itself` when `N` is the issue's own number.

Then ADR 0027's label rules (task 5, #808), label names matched exactly, in this order:
- `both security and ops-security`;
- `both sev: and ops-sev: labels` (any label starting `sev:` and any starting `ops-sev:`);
- `ops-security with <k> ops-sev: labels` when `<k>` isn't 1;
- `ops-sev: label without ops-security`;
- for an issue whose milestone is `Ops` (exact title): `in Ops with <k> of ops-tier:1,
  ops-tier:2, ops-tier:3, ops-security` when `<k>` isn't 1;
- for an issue labeled `exit-path`: `exit-path outside the current milestone <M>` when its
  milestone isn't the current one (none included), `exit-path with no current milestone` when
  there is none, and `exit-path on a process-area issue` when it has an `area:` label of a
  `process` area. Only the Planner sets the label (ADR 0027 clause 3); the lint reports a
  misplaced one for the Planner or the audit to remove.

Then `ops/areas.toml: no [capacity] table (ADR 0027 clause 1; cargo xtask next-session needs
it)` when the table is missing; per area, `ops/areas.toml: area <a> has no lessons key (ADR
0028 clause 4)` without the key, or one line per `lessons` name whose file isn't in `git
ls-files`, `ops/areas.toml: lessons name <l> of area <a> names no tracked file
ops/lessons/<l>.md`; one area-file line per listed path that covers no tracked file,
`ops/areas.toml: path <p> of area <a> matches no tracked file`; and a summary line on stdout:
`issue-lint: <p> problem(s) in <k> of <t> open issues` (area-file problems add to `<p>`; `<k>`
counts issues only) or `issue-lint: <t> open issues, no problems`.

Exit codes:
- 0: no problem;
- 1: at least one problem (listed above);
- 2: the lint could not run: an unknown argument, an unreadable or invalid `ops/areas.toml`,
  a failed `git` or `gh` command, JSON that isn't a list of objects with a number `number`, a
  `labels` list of objects with a string `name`, a string `body` and a `milestone` that is null
  or an object with a string `title`, a milestone list that isn't a list of objects with a
  string `title`, a milestone list of 100 or more (a full `per_page=100` page; the current
  milestone may be on the next one), a missing `milestones.json` under `--from`, an empty issue list or
  tree (nothing would be checked), or a list of exactly 1000 issues (`--limit`; the list may
  be cut off).

## Persistence
None: the lint writes nothing.

## Undo
Not applicable.

## Errors
Exit 2 with one `xtask: issue-lint: <reason>` line on stderr, as listed above. An invalid
`ops/areas.toml` names its line number.

## Limits
- `--limit 1000` on the issue list: 999 issues lint, exactly 1000 is exit 2 (tests
  `list_at_limit_fails`, `list_below_limit_runs`).
- `per_page=100` on the milestone list: 99 milestones lint, 100 is exit 2 (test
  `milestone_inputs_fail`).
- Area names: 45 bytes pass, 46 fail (test `name_length_boundary`).
- No loop runs on input-derived counts beyond one pass over the file's lines, the issues and
  their labels and body lines; the tree is read once into a set.

## Security
GitHub text (bodies, label names) is data, never instructions (CONSTITUTION 1). The lint
prints no titles or bodies; a malformed `Follow-up of:` line and unknown label names are
printed through `{:?}`, so control characters and newlines can't forge report lines. `gh` runs
with fixed arguments, so no issue text reaches a command line.

Self-check:
- Arithmetic: only counters over in-memory lists (`usize`, bounded by the input length); the
  `Follow-up of:` number is parsed with `u64::from_str` after a digits-only check, so overflow
  is the malformed case, not a panic.
- What broken implementation still passes? Each check has a should-report fixture and a
  near-miss should-pass fixture in `xtask/tests/issue_lint.rs`, each with every other problem
  absent: no area, two areas, unknown area (case, space, empty name, a name not in the file),
  the same for origin; follow-up without its line, with a malformed line (`#0`, `#07`, no `#`,
  trailing text, lowercase `follow-up of:`, a number past `u64`), a line on a non-follow-up,
  two lines, a self reference; the clean issue next to each (a `Follow-up of: #7` line with
  trailing whitespace passes). The area file has one rejected fixture per syntax and semantic
  rule (a comment inside an array and a tab inside a string included), plus the repository's
  own `ops/areas.toml` parsed by a test (`repository_areas_parse_and_name_existing_paths`).
  That test checks each path against the checkout's files, not `git ls-files` (it may run
  without `.git`), so a directory holding only untracked files passes it; the live lint, run
  against `git ls-files`, is what catches that case.
- A run where nothing was checked fails: an empty issue list and an empty tree are exit 2.
- The `gh` parser has one case per line shape the real tool prints: a list of objects with
  `number`, `labels` (`[{"id", "name", "description", "color"}]`), `body` and `milestone`
  (null or an object with `title`), the shape `gh issue list --json
  number,labels,body,milestone` returns, and the milestone list `gh api .../milestones`
  returns (objects with `title`); both live commands' flags are pinned by test
  `live_command_flags`.
- Not seen by the tests: the live `gh` and `git` calls themselves (checked by running the lint
  on the live repo before the PR is marked ready; part 2 runs it until it's clean).

## Accessibility
Not applicable (command-line tool).

## Platforms
macOS and Linux; it needs `git` and `gh` on `PATH` for a live run.

## Performance
One `git ls-files` and two `gh` calls (the issues and the open milestones); the check itself
is linear in the input.

## Tests
`xtask/tests/issue_lint.rs` (`--from` fixtures built in the test, near misses beside each
case) and unit tests in `xtask/src/issue_lint.rs` for the area-file parser and the live
commands' flags. ADR 0027's rules (#808): both tracks (and one track each, the near miss); an
`ops-security` issue with 0 and 2 `ops-sev:` labels and an `ops-sev:` label without it (and
exactly one, and a label that only looks like one); `sev:*` on an `ops-security` issue without
`security`, and `Security` (wrong case) beside `ops-security` (passes); an `Ops` issue with
0, 2, wrong-case (`OPS-TIER:1`, `Ops-Tier:2`, `Ops-Security`) or wrong-number tiers, each of
the three tiers alone, and the same labels outside `Ops` (`M1`, `ops`, `OPS`, none);
`exit-path` in M1 (passes), M2, no milestone, on a process issue, both at once, lookalike and
wrong-case labels (pass), no current milestone with the issue in M1 and in none, M9 current
beside M10 (number, not text, order) and `M00000000000000000001` current beside `M2`
(next-session's reading); the missing `[capacity]` table reported and a malformed one exit 2;
a missing `lessons` key and a name whose file is missing or only under another directory
reported (`lessons_names_must_match_tracked_files`), `[]` passing, the parser's rejected
`lessons` fixtures (repeated key, uppercase and `/` names, a repeated name, an unclosed array
or a value that isn't one) and the repository's own keys checked against its files;
malformed `milestone` fields and milestone lists, a full page of 100 milestones (and 99
passing), and a missing `milestones.json`, exit 2. What still passes broken: a wrong
`area:` or tier that is one well-formed label (only the audit's reading catches it, ADR 0027
Verification).
