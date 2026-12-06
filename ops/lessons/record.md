# Lessons: record

Read by every session that reaches ops/tick/record.md (its `Lessons:` line). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Writing a record (retro, audit, journal) that claims GitHub side effects (labels, new issues)
  → do them before the review, or the record is false when it merges ([journal](journal/2026-11-21.md), PR #90).
  Claiming a workflow or rule fired (drills) → cite the run log or the resulting state (timeline event, draft flag),
  never the bot's "applied" message: a `|| true` hid a permission error ([journal](journal/2026-11-22.md), PR #209 R1.1).
  Filing numbered issues that reference each other: re-creating a blocked issue after later ones gives it a later
  number, so create dependencies first, then check numbers before writing "Depends on: #N" ([journal](journal/2026-11-20.md)).
  A retro naming the day's failed main run → take it from the runs API (`conclusion=="failure"`, latest attempt), not
  from a main-red journal: a run that failed and passed on rerun counts as success, and a failure no session picked
  has no journal ([journal](journal/2026-11-30/0148-715-retro.md)).
- Moving a pending lesson into the `ops/lessons/` file it names before round 1 → the moved line is reviewed like new text, so check each factual claim in it (paths, tool behavior) the way you would your own before round 1, and narrow any claim you can't back to what a command shows: in PR #732 Codex found a new false case of one `CARGO_TARGET_TMPDIR` parenthetical in each of rounds 1 to 4 (S1.2, S2.1, S3.1, S4.1), while the code had settled in round 1 ([journal](journal/2026-11-30/0650-552-no-clone.md)).
- Enabling auto-merge on a PR GitHub reports `CLEAN` (a design-window PR with every check green) → `gh pr merge N --auto --squash` may merge it at once or fail with "Pull request is in clean status"; on that error, check `mergeStateStatus` is still `CLEAN` and run `gh pr merge N --squash`, which is what auto-merge would do (PR #899) ([journal](journal/2026-12-06/0512-875-design-window.md)).
