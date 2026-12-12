# Lessons: record

Read by every session that reaches ops/tick/record.md (its `Lessons:` line). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Writing a record (retro, audit, journal) that claims GitHub side effects (labels, new issues)
  → do them before the review, or the record is false when it merges ([journal](journal/2026-11-21.md), PR #90).
  Claiming a workflow or rule fired (drills) → cite the run log or the resulting state (timeline event, draft flag),
  never the bot's "applied" message: a `|| true` hid a permission error ([journal](journal/2026-11-22.md), PR #209 R1.1).
  Filing numbered issues that reference each other: create dependencies first, then check numbers before writing
  "Depends on: #N" ([journal](journal/2026-11-20.md)). A retro naming the day's failed main run → take it from the runs
  API (`conclusion=="failure"`, latest attempt), not from a main-red journal ([journal](journal/2026-11-30/0148-715-retro.md)).
  Auto-merge on a `CLEAN` PR failing with "Pull request is in clean status" → check `mergeStateStatus` is still
  `CLEAN` and run `gh pr merge N --squash` (PR #899, [journal](journal/2026-12-06/0512-875-design-window.md)).
- Moving pending lessons before round 1 → list `ops/lessons/pending/` from origin/main after `git fetch`, not from the
  main checkout, and read each target file there too (two files merged mid-session in PR #726,
  [journal](journal/2026-11-30/0409-513-syntax-mem.md); a lesson just moved was added twice, PR #1477 S1.8,
  [journal](journal/2026-12-12/0320-1240-overlap-check.md)); the
  moved lines are reviewed like new text, so check each factual claim and narrow what a command can't show (PR #732
  S1.2 to S4.1, [journal](journal/2026-11-30/0650-552-no-clone.md)); for a line stating a rule its readers don't load,
  file an Ops issue and name it in the PR description instead of changing a rule in a product PR (PR #942 S1.14 to
  S5.3, [journal](journal/2026-12-06/1017-652-zip-reader.md)).
