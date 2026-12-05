# Instruction reads and tokens per session type: the baseline before the split

ADR 0028 task 1 (a), #823. The sessions before ADR 0028's instruction split, read from the driver
machine's logs on 2026-12-05. The first retro after task 1 compares its median tokens per session
type with this table (ADR 0028, Verification, "Cost moves").

## Method

- **Window:** the last 7 full UTC days before 2026-12-05: 2026-11-28 00:00 to 2026-12-04 23:59 UTC,
  by each session's start time in `ops/logs/index.tsv`. The driver logged no session on 12-01,
  12-02 or 12-03, so the window holds 4 days of sessions: 285 sessions. Every one of them ran
  before the split (`claude -p "$(cat ops/TICK.md)"` with the single ops/TICK.md).
- **Sources:** `ops/logs/index.tsv` (start time, exit code, session id, duration),
  `ops/logs/<start>.jsonl` (one stream-json log per session), and `ops/state/picks.tsv` (one line
  per `cargo xtask next-session` run: time, exit code, pick). All three are git-ignored on the
  driver machine. No session content is used beyond the counts below.
- **Session type:** a session's picks are the `picks.tsv` lines timed inside its run, from its
  start to start plus duration, 5 s of slack each side. The type is the pick's first word
  (`worker`, `design-technical`, `planner`, `audit`, `retro`, `owner-feed`, `idle`), or `fallback`
  for a line with exit code 2 (the scheduler failed and TICK's fallback paragraph applied). No pick
  in the window starts with `design`, so `design` has no row of data. 5 sessions logged more than
  one pick of one type and are kept under it.
- **Tokens:** from the log's final `result` line, `usage.input_tokens + cache_read_input_tokens +
  cache_creation_input_tokens + output_tokens`, as that line reports it. Every session in the
  window has one.
- **API calls:** distinct `message.id` values on the log's `assistant` lines. Subagent turns are in
  the same log (102 of the 285 logs have some), so they count.
- **Reads:** a `Read` tool_use whose `file_path` is the file or ends in `/<file>` (worktree paths
  count), or a `Bash` tool_use with a command segment (split at `;`, `&&`, `||`, `|` and newlines,
  leading `VAR=value` words dropped) whose program is `cat`, `sed` or `head` and one of whose
  arguments is the file or ends in `/<file>`. One tool_use counts once per file it reads; subagent
  tool_uses count. ops/TICK.md is also the session's prompt, so its column counts reads beyond the
  prompt. `grep`, `tail` and other programs are not counted.
- **Percentiles:** median as usual; p90 by linear interpolation between the closest ranks. Token
  medians and p90s are rounded to whole tokens, half to even; other medians keep their .5.
- **Left out (86 of 285):**
  - 74 with no `picks.tsv` line in their run: 59 started before the pick log's first line
    (2026-11-28 09:57:03 UTC) and 15 later sessions logged no pick, so no type can be matched.
  - 12 whose run holds picks of two types (for example `design-technical` then `worker`, or exit 2
    then a pick), so the session can't be put under one type.

## Per session type

199 sessions. Tokens are totals per session; "read by" is the share of sessions with at least one
read of the file, and the median count is over all the type's sessions, including those with none.

| Type | Sessions | Median tokens | p90 tokens | Median API calls |
|---|---:|---:|---:|---:|
| worker | 104 | 2,610,441 | 21,159,532 | 55.5 |
| design-technical | 7 | 11,339,689 | 16,040,529 | 113 |
| design | 0 | – | – | – |
| planner | 4 | 8,666,914 | 12,127,215 | 90 |
| audit | 2 | 12,945,422 | 21,629,440 | 218.5 |
| retro | 3 | 7,532,604 | 13,618,994 | 123 |
| owner-feed | 4 | 1,484,404 | 2,282,664 | 16.5 |
| idle | 59 | 199,932 | 201,034 | 3 |
| fallback | 16 | 362,906 | 1,177,270 | 5 |

Reads, as "read by (share), median count":

| Type | ops/TICK.md | AUTOMATION.md | PLAN.md | ops/judge/CONTRACT.md | ops/LESSONS.md |
|---|---|---|---|---|---|
| worker | 27/104 (26%), 0 | 11/104 (11%), 0 | 5/104 (5%), 0 | 2/104 (2%), 0 | 85/104 (82%), 1 |
| design-technical | 3/7 (43%), 0 | 0/7 (0%), 0 | 1/7 (14%), 0 | 1/7 (14%), 0 | 7/7 (100%), 2 |
| design | – | – | – | – | – |
| planner | 3/4 (75%), 1.5 | 0/4 (0%), 0 | 0/4 (0%), 0 | 1/4 (25%), 0 | 4/4 (100%), 1 |
| audit | 2/2 (100%), 2 | 0/2 (0%), 0 | 0/2 (0%), 0 | 0/2 (0%), 0 | 2/2 (100%), 2 |
| retro | 2/3 (67%), 1 | 0/3 (0%), 0 | 0/3 (0%), 0 | 0/3 (0%), 0 | 3/3 (100%), 1 |
| owner-feed | 0/4 (0%), 0 | 0/4 (0%), 0 | 0/4 (0%), 0 | 0/4 (0%), 0 | 4/4 (100%), 1 |
| idle | 0/59 (0%), 0 | 0/59 (0%), 0 | 0/59 (0%), 0 | 0/59 (0%), 0 | 0/59 (0%), 0 |
| fallback | 0/16 (0%), 0 | 0/16 (0%), 0 | 0/16 (0%), 0 | 0/16 (0%), 0 | 12/16 (75%), 1 |

## Reading it

- The working types seldom open AUTOMATION.md, PLAN.md or CONTRACT.md: a worker reads AUTOMATION.md
  in 11% of sessions and PLAN.md in 5%, and no idle, owner-feed or fallback session reads any of
  the three.
- The cost is the prompt carried across turns: an `idle` session makes a median 3 API calls,
  reads none of the five files and still uses about 200 k tokens (retro 0003 measured 169 k on
  11-27 and 11-28).
- The small types (audit 2, retro 3, planner 4, owner-feed 4, design-technical 7) are too few for
  their medians to be more than a direction.

## After the split

The post-split sizes for ADR 0028 Enforcement 3: `cargo xtask metrics --instructions` on PR
#828's tree (task 2), in bytes (ops/TICK.md, ops/lessons/all.md, the type's file and what its
`Next:` and `Lessons:` lines reach). A retro reports a type whose bytes grow more than 25% past
its row here (ops/tick/retro.md step 5).

| Type | Bytes |
|---|---:|
| worker | 89,348 |
| design-technical | 104,297 |
| design | 92,347 |
| planner | 120,698 |
| audit | 88,951 |
| retro | 95,429 |
| owner-feed | 59,453 |
| idle | 41,414 |
| fallback | 109,668 |

Area lesson files, added by a brief for its issue's area: engine 15,559, apps 3,861, specs
3,704, judge-ci 8,252, tooling 12,068. The same command with `--since 2026-11-28 --until
2026-12-04` reproduces the per-type sessions and median tokens above.

