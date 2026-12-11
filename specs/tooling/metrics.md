# cargo xtask metrics

Area: tooling
ISO 32000-2 clauses: none (project tooling)
Journeys: none (development tool; AUTOMATION §11, ops/tick/retro.md step 1)
Status: implemented

## Behavior
`cargo xtask metrics [--since YYYY-MM-DD | --weekly] [--until YYYY-MM-DD] [--out DIR] [--from DIR] [--index FILE]`
prints the retro input (AUTOMATION §11) for one period as a markdown report, so a retro takes
its numbers from a command instead of counting by hand (#91, retro 0001; the CI section and
`metrics.json` are part 2, #219).

- **Period** (ADR 0018 clause 6 and The period; #1275). `--since` and `--until` are UTC
  calendar dates, both inclusive. `--until` defaults to yesterday (UTC, from the system clock):
  every period ends yesterday. `--since` defaults to the day after the newest dated `Period:`
  end among the retro records (`docs/retros/NNNN.md`, exact four-digit name, so
  `0000-pilot.md` doesn't count): of any kind for the default daily period, of weekly records
  only with `--weekly`. A record is read from its first three lines on origin/main (input 2):
  - line 2 `Kind: daily` or `Kind: weekly` and line 3 `Period: YYYY-MM-DD..YYYY-MM-DD` (real
    dates, the first not after the last): its period ends on the second date;
  - line 2 `Kind: incident` and line 3 `Period: none`: no dated end, so both lookups skip it;
  - a line 2 that, after leading whitespace and in any case, doesn't start with `kind` (retros
    0001–0003, whose line 2 is empty): weekly, its period ending the UTC day before its commit
    (`%ct`);
  - a line 2 that does (`Kind: monthly`, `kind: daily`, ` Kind: daily`, `Kind : daily`) but
    isn't one of the three forms exactly, or a line 3 that
    doesn't fit its kind (a dated period on an incident, `none` on a daily or weekly record, a
    missing line), is an error (exit 1, naming the record and line).

  Only records the first-parent log shows added on or before the day after `--until` count:
  a run on day T has `--until` T − 1 and sees records added through T, a retro merged earlier
  that day included, so an incident retro's default period comes out empty; a record added
  later is one that run couldn't have seen (#261 R1.1 for an older period). A record created
  in the log but missing from origin/main's tree is skipped. The newest end is the largest
  date, whatever the order of the records. With no qualifying record, `--since` is `--until`
  minus 7 days; when the newest end is on or after `--until` (a retro already covers
  yesterday), the run fails with `no default period: … give --since` (exit 1). The records
  are classified only for a default period, so a malformed one never blocks an explicit
  `--since`. The report's second line says where the period came from: `given (--since)`,
  the day after a named record's end, or the 7-day fallback. `--weekly` with `--since`, and
  an explicit `--since` after `--until` (given or defaulted), are usage errors.
- **Inputs.** It runs only read commands, from the current directory (the repo root):
  1. `git log --first-parent --no-renames --format=@@%H%x09%ct%x09%s --numstat --summary origin/main`
     → `raw/git-log.txt` (it reads the local `origin/main`, so `git fetch` first). `%ct` is
     Unix seconds, so a commit's day is its UTC day; `%cs` would use the committer's own time
     zone, and some commits on main are `+0700` (PR #220 R1.1);
  2. `git grep --no-color --no-column -n -m 3 -e ^ origin/main -- docs/retros/` →
     `raw/retros.txt`: the first three lines of every file there, as
     `origin/main:<path>:<line>:<text>` (`^` matches empty lines too; `--no-column` keeps a
     `grep.column` setting from adding a field). A line without the `origin/main:` prefix is
     an error. Only lines of a record path (`docs/retros/NNNN.md`, then `:`) are split, so
     another file's name, one holding `:` included, is skipped; a record line without a
     digits-only line number and its `:` is an error, and so is a second line 2 or 3 for one
     record (a file named after a record path and `:`, such as `0004.md:2:x`, would print
     one). Only lines 2 and 3 of a record are
     read, and only as the forms under Period;
  3. the driver's session index: `--index FILE`, default `ops/logs/index.tsv`. The file is
     git-ignored and exists only in the main checkout, so a session in a worktree passes the
     main checkout's path. A missing file means no session data, and the report says so
     → `raw/index.tsv`;
  4. `gh pr list --state merged --search merged:<since>..<until> --limit 1000 --json number,title,mergedAt,body,comments`
     → `raw/prs.json` (`body` is the description, read for its `Lane:` line; a saved
     `raw/prs.json` without it reads every PR as strict);
  5. `gh issue list --state closed --search closed:<since>..<until> --limit 1000 --json number,title,closedAt,labels`
     → `raw/issues-closed.json`;
  6. `gh issue list --state open --limit 1000 --json number,title,createdAt,labels` → `raw/issues-open.json`;
  6a. `gh issue list --state all --search created:<since>..<until> --limit 1000 --json number,createdAt,labels`
     → `raw/issues-opened.json`: the issues created in the period, open or closed now (#809);
  6b. `gh issue list --state all --search "\"Follow-up of\" in:body" --limit 1000 --json number,body,labels`
     → `raw/follow-ups.json`: every issue whose body GitHub's search matches for the phrase (the
     search is one argument, so this command doesn't go through the space-split helper);
  7. `gh run list --workflow ci.yml --created <since>..<until> --limit 1000 --json databaseId,conclusion,event,headBranch,attempt,createdAt`
     → `raw/runs.json`;
  8. for each of the newest 100 failed runs (below), `gh run view <id> --json jobs`
     → `raw/jobs-<id>.json`. `<id>` is the run's `databaseId` parsed as an unsigned integer,
     so the file name is digits only. Each output is written to `raw/` and reduced to its
     failing job names before the next one is fetched, so only one is held in memory.

  Nothing is written to GitHub or git. `--from DIR` reads the same files from `DIR` instead of
  running any command (a saved `raw/` directory, or test fixtures), so a report can be rebuilt
  offline. With `--from`, the index defaults to `DIR/index.tsv` (`--index` still overrides it)
  and may be missing, and so may each `jobs-<id>.json` (that run's jobs count as unknown);
  every other file must exist, `runs.json`, `retros.txt`, `issues-opened.json` and
  `follow-ups.json` included (a `raw/` directory saved
  before #219 has no `runs.json`, one saved before #1275 no `retros.txt`, one saved before #809
  neither of the last two). A run without an index deletes any `raw/index.tsv` an earlier run left in the same
  `--out`, so `--from` on that `raw/` sees no session data instead of the old sessions
  (audit 0006 CX.11). Other files from an earlier run can stay: every required file is
  rewritten, and `jobs-<id>.json` is read only for the runs that `runs.json` selects for the
  period. With the live run's own period, a live run fetched each of them again; `--from`
  with a different period can select runs whose `jobs-<id>.json` an earlier live run into the
  same `--out` left, and those describe that run as it was then.
- **Outputs.** `DIR/raw/` (the inputs; not written with `--from`), `DIR/metrics.md` (the
  report, also printed on stdout) and `DIR/metrics.json` (the same numbers as JSON, below). `--out` defaults to `target/metrics`. Exit **0** on success,
  **1** when a command fails or an input doesn't parse, **2** on a usage error.
- **Report sections** (every count is for the period unless it says otherwise):
  1. *Throughput:* merges on main (first-parent commits whose UTC committer date is in the period;
     main merges by squash, so one commit is one PR, plus any direct owner commit); lines added
     and deleted by them, leaving out every `Cargo.lock` and `package-lock.json` and everything
     under `tools/arlington/data/` (lockfiles and generated data, TICK §0 sizing rule; binary
     files have no line counts); merged PRs and closed issues from GitHub; sessions from the
     index (rows whose start stamp `YYYYMMDDTHHMMSSZ` falls in the period): count, non-zero
     exits, total and median duration in whole minutes, and session minutes per merged PR (one
     decimal, rounded down).
  2. *Review (ADR 0010, ADR 0012):* for each merged PR with at least one review header, a row
     with its lane, rounds, whether a final check ran, whether a design final check ran,
     findings by severity for each reviewer, and regrades.
     - Lane (ADR 0012 §1, ops/tick/review.md Lanes): **light** when the description is tagged,
       its first non-blank line after the tag starts `Lane: ` and the next word (up to a space
       or `(`) is `light` (`Lane: light (ADR 0012)`), and no review comment (a `**AI review,
       round K` or `**AI review (second reviewer), round K` header; both reviewers get the
       same brief) has a line starting `lane: strict` after leading whitespace (the
       first-round reviewer's `lane: strict, because …`, which is final); **strict** otherwise:
       `Lane: strict`, no `Lane:` line, another word (`lightweight`), the line not first, an
       untagged description. The lane decides the cap: **4** rounds strict, **2** light, and the
       final check and design final check rounds below. A light PR that a light-lane round 2
       moved to strict without a reviewer's answer (ops/tick/review.md step 5) still reads as
       light unless its description was changed.
     - Only comments by the owner's account (`author.login` exactly `jacobdam`, `OWNER` in
       `xtask/src/tag.rs`) whose body starts (after leading whitespace, as the guard strips it,
       #217) with `🤖 jpdf-agent` count. The agent and the owner share that account, so the
       tag tells them apart and the author tells them from a stranger (#816, audit 0006 AS.3):
       a stranger's tagged review, triage or `lane: strict` answer counts for nothing, nor
       does a comment with no author (`null`, a deleted account).
     - Headers are read only at the start of the first line, right after the tag and any
       whitespace: a tagged reply that quotes a header later on its first line is no header
       (audit 0007 AC.113). Rounds: the highest K in a
       `**AI review, round K` header on that PR. K counts across PRs for one issue (ops/tick/review.md),
       so a replacement PR can start above 1.
     - Final check: a `**AI review, round C+1 (final check)` header, C the lane's cap: round 5
       only for a strict PR (ops/tick/review.md step 6), round 3 only for a light one (step 5).
     - Design final check: a `**AI review, round K (design final check)` header with K ≥ C+1
       (5 strict, 3 light; ops/tick/design-technical.md output 3; a design session runs only
       after the cap round, ops/tick/review.md steps 5 and 6), counted apart from the final
       check: a PR can have both (#277).
     - Findings: lines in review comments (`**AI review, round K` or
       `**AI review (second reviewer), round K` headers) that start with `R<K>.<n> [<severity>]`
       (subagent) or `S<K>.<n> [<severity>]` (second reviewer), severity one of blocker, major,
       minor, nit. Each ID counts once per PR, at its first severity.
     - Regrades: findings with a line in a triage comment (`**AI review triage, round K`) that
       starts with `<ID>: regraded`, each ID once, and only IDs a review comment reported as a
       finding (audit 0006 AC.4).
     - Summary: PRs reviewed, median rounds, the share at its own lane's cap or above (4 or
       more rounds strict, 2 or more light; before #328 this was 4 or more for every PR) and
       the share with a final check and the share with a design final check, total findings by
       severity for each reviewer, total regrades. Then a table with one row per lane (strict,
       then light): PRs, median rounds, and the three shares over that lane's PRs.
  3. *CI* (workflow `ci.yml`, runs whose `createdAt` UTC day is in the period; each
     `databaseId` counts once, at its first entry):
     - runs, and runs by `conclusion` (an empty conclusion is shown as `in progress`);
     - failed runs (conclusion `failure` only; `cancelled`, `timed_out` and
       `startup_failure` appear in the conclusion counts but not here) on main (head branch
       `main` and an event other than `pull_request`: pushes, the nightly schedule, manual
       runs) and on other branches;
     - failing jobs: for the newest 100 failed runs (by `createdAt` text, which GitHub writes in
       one fixed `YYYY-MM-DDTHH:MM:SSZ` form, ties by the larger `databaseId`), each job whose
       `conclusion` is `failure`, counted once per run, as a table sorted by count and then
       name. The report says how many runs were read, how many had no job data (`--from`
       without that `jobs-<id>.json`) and whether more than 100 failed runs were left out;
     - runs with `attempt` above 1 and how many of them ended in `success`.

     Infra and real failures are not told apart: `gh run list` shows only a run's latest
     attempt, and a failed job's name doesn't say why it failed. The report says so.
  4. *Stuck:* open issues labeled `blocked` and open issues labeled `flaky`, each with its age
     in days from `createdAt` to `--until`, never below 0 (an issue created after a past
     `--until` is 0 days old; the label's own date isn't in this data).
  5. *Audit and retro lag* (all history, not only the period): each audit record
     (`docs/audits/NNNN.md`) with the date its commit added it and the merges since the
     previous audit record; merges since the last audit record up to the tip of `origin/main`
     (TICK §1's count); each retro record dated on or before `--until` with its date and the
     days since the previous one; days from the last of them to `--until` (never negative:
     records dated after `--until` are left out, as for the default `--since`; audit 0006
     AC.3).
  6. *Areas* (ADR 0011 §4, #809; printed between *Stuck* and *Audit and retro lag*;
     `xtask/src/metrics/areas.rs`): one row per area, by name, then `(no single area)` for the
     issues without exactly one `area:X` label (none, or several; `X` not empty; the prefix is
     case-sensitive, as the labels are). An area appears when one of the four counts below
     has an issue in it; the names come from the labels, not from `ops/areas.toml`, so an
     area with no issue in any list has no row, and an empty report says `No issues.`
     - *Open:* open issues now (`issues-open.json`, not filtered by the period).
     - *Opened:* issues whose `createdAt` UTC day is in the period (`issues-opened.json`).
     - *Closed:* issues whose `closedAt` UTC day is in the period (`issues-closed.json`, the
       list Throughput counts). Each issue counts under its labels as they are now, not as
       they were when it was opened or closed.
     - *Opened per closed:* opened / closed, one decimal rounded down (`5/3` is `1.6`), `n/a`
       with none closed.
     - *Deepest chain* (all history): the number of issues on the longest `Follow-up of:` path
       ending in an issue of the area, root included, and that issue (`3 (#154)`); `-` when
       no issue of the area has a link. A link is a listed issue's first line, after leading
       whitespace, in the exact form `cargo xtask issue-lint` checks (`Follow-up of: #N`, N
       without a leading zero, trailing whitespace allowed); a line in another form, or the
       phrase mid-line, is no link. A walk follows links from the issue until an issue with
       no link (the root, which the search need not list), counting each issue once: a link
       back to an issue already on the walk (an edit made a cycle) ends it, and an issue that
       names itself is a chain of 1. Of equal chains in an area, the lowest-numbered end is
       shown. The area is the end issue's, whatever the areas of the issues before it.
- **Truncation.** A `gh` list that returns `--limit` (1000) entries may be cut off; the report
  warns for each such list (merged PRs, closed issues, open issues, opened issues, follow-up
  issues, CI runs), once each. `gh pr list`
  fetches at most 100 conversation comments per PR (`comments(first: 100)`, not paginated), so
  a merged PR in the period with exactly 100 comments may have lost review headers: the report
  lists those PRs in one warning, since their review figures may be incomplete (audit 0006
  CX.10).
- **metrics.json.** One object: `since` and `until` (`YYYY-MM-DD`), `truncated` (the list
  names), `comments_truncated` (the PR numbers above, ascending), `throughput` (`merges`, `lines_added`, `lines_deleted`, `merged_prs`,
  `closed_issues`, `sessions`: `null` without an index, else `count`, `nonzero`,
  `total_seconds`, `median_seconds`, `malformed`), `review` (`prs`, `median_rounds`, `at_cap`,
  `final_checks`, `design_final_checks`, `regrades`, `subagent` and `second` as `{blocker, major, minor, nit}`,
  `lanes`: `{strict, light}`, each `{prs, median_rounds, at_cap, final_checks,
  design_final_checks}` over that lane's PRs (`median_rounds` `null` with none),
  `per_pr`: one object per reviewed PR, with `pr`, `lane` (`"strict"` or `"light"`), `rounds`, `final_check`,
  `design_final_check`, `subagent`, `second` and `regrades`), `ci` (`runs`, `by_conclusion` as an object,
  `failed_main`, `failed_other`, `reruns`, `reruns_success`, `jobs_read`, `jobs_unknown`,
  `jobs_capped`, `failing_jobs` as an object of name to count), `stuck` (`blocked` and
  `flaky`, each a list of `{number, title, age_days}`), `areas` (a list in the report's
  order of `{area, open, opened, closed, deepest_chain, chain_end}`, the last two `null`
  without a chain) and `lag` (`audits` and `retros`, each a
  list of `{record, date, since_previous}`, plus `merges_since_audit` and `days_since_retro`).
  A missing value (no median, no previous record, no audit) is `null`. Strings are escaped by
  the escaper the tools share (`jpdf_bench::json::string`, so limits.json and the bench report
  escape alike): `"` and `\` with a backslash, LF, CR and tab as `\n`, `\r` and `\t`, every
  other control character (C0, DEL and C1) and U+2028/U+2029 as `\uXXXX`. Titles
  keep their original text (no `|` replacement).

Not covered: review findings
by category (#91 proposed a new journal field; the severities in the posted reviews replace
it); reopened issues, reverts, sessions per task vs the size estimate, judge metric trends, UX
and mutation scores, and regrades overturned by the next reviewer (the retro adds these by
hand). Medians are the upper middle value for an even count.

### Instructions per session type (ADR 0028 Enforcement 3)
`cargo xtask metrics --instructions [--checkout DIR] [--since YYYY-MM-DD] [--until
YYYY-MM-DD]` (`xtask/src/metrics/per_type.rs`) prints one markdown table, for the retro
(ops/tick/retro.md step 5); it is a report, never a gate. It runs no command and writes
nothing. `--until` defaults to today (UTC), `--since` to 6 days before it; `--checkout` (default
`.`) is the main checkout holding the git-ignored driver files.
- **Instruction bytes**, per session type, from the current directory's tree: ops/TICK.md,
  ops/lessons/all.md and the type's starting file (`worker` ops/tick/worker.md,
  `design-technical`, `design` (design-product.md), `planner`, `audit`, `retro`,
  `owner-feed`; `idle` none; `fallback` worker.md, ops/lessons/judge-ci.md and tooling.md,
  as the core's fallback paragraph says), plus every file their `Next:` and `Lessons:` lines
  reach, each once (a missing file counts 0). A brief's extra lines (`… step 5`, a PR or issue
  view, the pending lessons) and its area lesson files are not counted; the area files'
  bytes are listed after the table.
- **Median tokens**, per session type, by ops/metrics/instruction-baseline.md's method: each
  row of `DIR/ops/logs/index.tsv` (start `YYYYMMDDTHHMMSSZ`, exit code, session id, duration
  `<n>s`) whose start's UTC day is in the period; its type is the first word of each
  `DIR/ops/state/picks.tsv` line timed from its start to start plus duration, 5 s of slack each
  side, or `fallback` for a line whose exit code isn't 0; its tokens the last line of
  `DIR/ops/logs/<start>.jsonl` holding `"type":"result"`: `usage`'s `input_tokens`,
  `cache_read_input_tokens`, `cache_creation_input_tokens` and `output_tokens`, summed. A
  session with no pick, with picks of two types, or with no such line (or a field missing) is
  left out and counted. The median of an even count is the mean of the middle two, rounded
  half to even. A missing index gives the bytes and the line `No session index: no token
  numbers.`; a missing pick log leaves every session out.

Checked against the driver machine's logs on 2026-12-05: `--since 2026-11-28 --until
2026-12-04` gives the baseline file's sessions and median tokens for every type, and its 74
sessions with no pick and 12 with two types. The post-split sizes are in
ops/metrics/instruction-baseline.md, *After the split*. Tests (`per_type.rs`): the stamp forms
and an invalid hour, month and missing `Z`; the token sum with an extra field, a missing field
and no result line; medians odd, even, half to even both ways and at `u64::MAX`; a report with
two workers (one pick 5 s outside its run), an idle, a fallback with no result line, a
session with no pick, one with two types and one after the period, and with no index.

## Persistence
Writes only under `--out`; each run replaces `metrics.md`, `metrics.json` and the `raw/` files
it fetches.
Nothing else is stored.

## Undo
Not applicable (read-only report; delete `--out` to undo).

## Errors
- Usage (exit 2): an unknown flag, a flag without its value, a date not in `YYYY-MM-DD` form
  or not a real calendar date, an explicit `--since` after `--until`, `--weekly` with
  `--since`.
- Exit 1, with the failing command or file named on stderr: `git` or `gh` missing or failing,
  a tool printing more than 16 MiB or non-UTF-8 text, a missing required input file, a JSON
  document that doesn't parse or lacks a required field (`number`, `mergedAt`, `closedAt`,
  `createdAt`, each timestamp exactly `YYYY-MM-DDTHH:MM:SSZ` with a real date, a time up to
  23:59:59 and nothing after the `Z`; in `runs.json` `databaseId`, `createdAt`, `conclusion`, `event`, `headBranch`
  and `attempt`; in a `jobs-<id>.json` the `jobs` array, and `name` for a failed job; a comment
  without a string `body` is skipped), a `git log` line that doesn't
  follow the fixed format (including a commit time before 1970 or after 9999-12-31), a
  `retros.txt` line not in the `origin/main:<path>:<line>:<text>` form, a malformed `Kind:` or
  `Period:` line in a record read for a default period (Period), an empty default period
  (`no default period`), an output file that can't be written.
- Index rows that don't have exactly four tab-separated fields (a valid stamp, with a real date
  and a time up to 23:59:59, an exit code of ASCII digits only, a session id, a `<seconds>s`
  duration with digits only; a `+` or `-` sign is malformed, audit 0006 AC.8) are skipped and counted in the report
  ("malformed rows"), since the driver appends to the file and a crash can leave a partial line.

## Limits
- Each command's stdout and stderr are capped at 16 MiB (the `capture` helper shared with
  `ci macos`); past the cap the command is killed and the run fails. Boundary test
  (xtask/src/macos.rs, audit 0006 AC.2): exactly 16 MiB on stdout, and on stderr, passes;
  16 MiB + 1 on either fails with `output larger than 16777216 bytes`.
- Per-PR comments: 100 (gh's own page size); exactly 100 is flagged, 99 is not.
- JSON nesting is capped at 128 (tools/jpdf-testgen/src/json.rs, moved from xtask in #235).
- `gh` lists are capped at 1000 entries and report truncation. Boundary test, for each of the
  six lists: 999 entries aren't flagged, exactly 1000 are.
- The chain walk visits at most the follow-up list's length + 1 issues (the unlisted root)
  per listed issue, each counted once per walk, so it is quadratic in the list's length: at
  most about 1000 × 1001 steps for a list `gh` returned. A `follow-ups.json` given with
  `--from` has no entry cap beyond its parse, so a hand-built file is quadratic in its own
  length.
- Job reads are capped at 100 failed runs (at most 100 `gh run view` calls). Boundary test:
  100 failed runs are all read and not flagged; with 101 the newest 100 are read, the oldest
  is left out and the report says so. Job data is held one command at a time: its stdout and
  stderr (16 MiB each at most) and the parsed tree of its stdout, plus the failing job names
  kept so far. That is an estimate from the code, not a measured peak.
- Arithmetic: counts and line sums use `saturating_add`, durations are `u64` seconds summed
  with `saturating_add`; dates become day numbers in `i64` from years 1–9999 only. No input
  value can panic: every index is checked and every parse returns an error or skips the row.

## Security
GitHub text (PR comments, issue titles, job names, branch names, conclusions) is data written
by anyone who can comment or push a branch; this tool only counts lines in it and copies issue
titles, job names and conclusions into the markdown report, with `|` replaced and control
characters and U+2028/U+2029 turned into spaces, so a value can't break a table or list. In
`metrics.json` every string is escaped (Behavior), so a value can't end its string early.
- **What could go wrong:** a description edited to `Lane: light` would move a PR's cap to 2.
  Accepted: the report is retro input, not a gate, and only the PR's author or a maintainer
  can edit its description. A stranger's comment starting with the agent tag is not counted
  (Behavior, Review; #816): it could otherwise add rounds, findings or a strict answer.
- **Commands:** fixed argument lists, no shell (the follow-up search is a constant); the only
  interpolated values are the two validated dates and run ids parsed as `u64` (digits only, so `jobs-<id>.json` can't name
  another path).
- Self-check:
  - Arithmetic on input-derived values: line counts and durations (`saturating_add`), day
    differences (`i64` from bounded years, so no overflow), shares (`saturating_mul`,
    `checked_div`), median (index `len / 2` through `get`).
  - What broken implementation still passes? A finding matcher that also matched delta-review
    restatements (`R1.1 fixed: …`) or a triage line would double-count; the tests include
    both, and they must not add findings. A round counter that read triage headers would pass
    if the triage K were never higher, so the tests give a triage header a higher K than any
    review header. A period filter off by one day is caught by merges, PRs, sessions and closed
    issues dated on the first and last second of the period and one second outside each end
    (a commit at 23:59:59 UTC on `--until` stands for one dated the next day in UTC+7).
    A job counter that read every failed run's jobs, or the oldest 100, passes a fixture with
    fewer than 101 failed runs, so the cap test checks which run is left out. A main/other
    split on the branch alone passes unless a pull request from a branch named `main` is in
    the fixture, and one on the event alone unless a non-pull-request failure on another
    branch is; both are. A JSON writer that escaped only quotes passes printable titles, so the
    test round-trips a title with a quote, a backslash, a newline, U+0001 and U+2028 through
    xtask's JSON parser.
  - A chain walk that counted a cycle until a bound, or a tie that kept the newer end, passes
    a fixture with neither; the fixture has a two-issue cycle, a self-link and a tie. A
    period filter left off the opened or closed list passes unless a later period moves a
    row; the test computes three periods.
  - What the tests can't see: `gh`'s own pagination and search semantics (the `merged:`,
    `closed:` and `created:` ranges, and whether the body search finds every issue with the
    phrase); a live run is checked by hand before review and recorded in the PR.

## Accessibility
Plain markdown tables with header rows; no color.

## Platforms
Runs on macOS and Linux wherever `git` and an authenticated `gh` are on `PATH`. Session data
exists only on the machine running the driver.

## Performance
One `git log`, one `git grep` (three lines per retro record), six `gh` lists and one `gh run view` per failed run read (at most 100). A week
took about 20 s locally before the CI section, nearly all of it `gh pr list` fetching comments.
With it, 2026-11-21 to 2026-11-23 (82 merges, 410 CI runs, 5 failed runs read) took 37 s.

## Tests
- Unit tests in xtask/src/metrics.rs: date parsing and day arithmetic (leap years, invalid
  dates, year bounds), option parsing (including `--since` after the default `--until`), git
  log parsing (UTC days from `%ct`, time bounds, excluded paths, binary files, record additions,
  the default `--since` over two records with no `Kind:` line, including a record added two
  days after `--until` skipped and one added the day after it seen), index rows (malformed rows, impossible times included, skipped and
  counted; period edges; a signed exit code or duration), timestamps (nothing after the `Z`,
  time bounds), review parsing (tag check, author check (a stranger's tagged review, second review, triage or `lane: strict` answer, by another login, a login differing only in case, an empty, `null` or missing login, a string, `null`, empty or missing author, alone or beside the owner's review; near miss: the same comments by the owner's account), header on the first line only, round K from review headers
  only, final check in round 5 only, design final check from round 5 on and counted apart
  (near misses: round 4, other wordings, a missing space, not the first line), the lane line
  (light with the tag on its own line, bare `Lane: light`; near misses: `Lane: strict`,
  `lightweight`, lowercase `lane:`, no space, untagged, a second line, no description), the
  light lane's final check in round 3 only (near misses: rounds 2, 4, 5) and design final
  check from round 3 on (near miss: round 2), a reviewer's `lane: strict` answer making a light
  PR strict, indented or from the second reviewer (near misses: the answer in a triage or an
  untagged comment, the phrase mid-line), the summary's at-cap count per lane and the per-lane
  table and JSON, an empty lane (`n/a`, `0/0`, `null`), finding IDs counted once, restatements and audit IDs ignored, regrades,
  a regrade of an ID no review reported not counted),
  the period filter for merges, PRs, closed issues and CI runs, the CI counts (conclusions,
  main vs other branches including a pull request from a branch named `main`, re-runs,
  duplicate run ids, failing jobs once per run, missing job data), the 100-run job cap,
  stuck ages, lag counts (a retro record after `--until` left out of the list and the days),
  truncation at exactly 1000 for each list and at exactly 100 comments for a PR, removing a
  stale `raw/index.tsv`, escaping of titles, and
  `metrics.json` (it parses, its numbers match the report, and escaped strings round-trip),
  and `--weekly` (alone, and refused with `--since`), and the default `--until` (yesterday:
  `--since` today is refused, yesterday accepted), and the *Areas* section (#809): area labels
  (one, two of one name, two names, an empty name, the wrong case, a prefix inside a word,
  none), `Follow-up of:` lines (indented, trailing whitespace, the first exact line winning
  over a later one and over an earlier malformed one; near misses mid-line, lowercase, without
  `#`), the memory chain #109 → #146 → #154 as 3 with one more link in another area as 4, a
  tie kept at the lower end, a two-issue cycle and a self-link, a malformed line and a missing
  body making no link, opened and closed counted on the period's first and last second and
  not one second outside (three periods), the ratio rounded down and `n/a`, the row order,
  the JSON objects, an empty report, and a missing field or file in either new list.
- Unit tests in xtask/src/metrics/period.rs, the period rule (ADR 0018 Verification): a
  daily period after a `Period:` ending 2 days before yesterday; a weekly period of 7 days
  next to a daily one of 1 (the weekly lookup skips daily records); an incident record after
  a daily one the same day, skipped by both lookups (alone, the fallback); a record with no
  `Kind:` line (weekly, ending the day before its commit), a `- **When:**` line 2 read as no
  `Kind:` line, and near misses (a leading space, lower or upper case, a space before the
  colon, `Kinds`) refused; a record added two days after `--until` skipped and one
  added the day after it seen; a record in the log but not in the tree skipped; the report
  line of each source (given, both fallbacks, a record); `--no-column` in the grep; the UTC
  commit day at 23:59:59Z and 00:00:00Z; an empty period (the newest end equal to `--until`)
  refused and the next day accepted; the newest end chosen whatever the record order; each
  malformed form (wrong case, a trailing space, no space, an unknown kind, `none` on a daily
  record, a reversed range, a single date, an impossible date, two spaces, a dated incident,
  `None`, a missing line 3) refused with its record and line, next to its nearest misses
  (a one-day period, an exact incident line); and malformed `retros.txt` lines (no
  `origin/main:` prefix, no line number, a non-digit or empty line number, a record path with
  nothing after it), with a colon in the text kept, a second line 2 for one record refused, and the lines of README.md,
  0000-pilot.md, a name holding `:` and `0004.md.bak` skipped.
- xtask/tests/metrics.rs runs `cargo xtask metrics --from <fixture>` end to end: the report's
  numbers for xtask/tests/fixtures/metrics/ (the CI section and `metrics.json` included;
  its PRs: one without a `Lane:` line, one light with a round-3 final check, one declared
  light that its reviewer moved to strict, and one light with no review), the
  default `--since` and its report line, `--index`, no `raw/` with `--from`, the daily and
  `--weekly` periods over `Kind:` records (a daily, a weekly and a same-day incident record),
  the empty default period, a malformed record (exit 1 by default, exit 0 with `--since`),
  exit 1 (malformed and missing `prs.json`, missing `runs.json` and `retros.txt`, a malformed
  `jobs-<id>.json`) and exit 2 (an impossible date, `--since` after a given or the default
  `--until`, a flag without its value, an unknown flag, `--weekly` with `--since`).
