## 07:23 UTC PR #1121 parked behind #1011 and #1120 (S1.1 and S2.3 need their scope)
- Session: worker own-pr #1121
- Picked: rule c because PR #1121 has `ai-review` failure on its head after round 2 (S1.1 blocker, S1.2, S1.4/S2.3, S2.4, S2.5, S2.6 open).
- Did: pushed 90c592bc with S2.5 (the repeated value-last `/XRefStm` fixture and its single-entry control open at `max_xref_sections` 2 and fail at 1) and S2.6 (the older `/Prev` stream written with exactly its given `/Type` entries; a mutated expectation fails the test). The other findings need other issues' scope: S1.1's asked fix (`/Root` from the newest trailer only) is ADR 0039 task 1, #1011 (ready, M1); S2.3's recovery kind is #1120 (about 600 lines), which with this PR's 1116 added lines is over the strict 1500 limit. So #1120 is reordered before #976 (its body's `Depends on: #976` replaced by an ordering note), #976's body gains `Depends on: #974, #975, #1011, #1120`, `in-progress` removed, and PR #1121 is closed unmerged so the scheduler picks #976 again when both are closed. Plan and the resume steps (reopen #1121, merge origin/main, S1.2 and S2.4 left, round 3) in https://github.com/jacobdam/jpdf3/pull/1121#issuecomment-7509616115.
- Result: PR #1121 closed unmerged (branch kept), #976 waiting on #1011 and #1120; no review round this session. This entry is in a records PR, not on #1121's branch, so it reaches main while #1121 stays closed.
- Cost: ~35% of context; review rounds 2/4 (none run); regraded 0, overturned 0; deferred: none
- Codex: skipped (no review round)
- Lesson: none
- Ignored: none
