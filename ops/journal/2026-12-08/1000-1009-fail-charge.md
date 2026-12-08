## 10:00 UTC #1009 a failed filter stage is charged its own work to the document budget
- Session: worker crash-security #1009
- Picked: rule d because #1009 is `security` `sev:high` (graded by audit 0010's R1.1); rules a to c gave nothing (the #1048 owner comment is routed by PR #1067, main green, the open agent PRs #1067, #1118 and #1127 parked for the owner, #1136 green with auto-merge on).
- Did: PR #1137. jpdf-filters charges a failed stage's work to `DecodeBudget`: a counting pass stopped at its cap the cap, one that fails otherwise the count reached; FlateDecode cut short or with a buffer past the cap its length within the cap, `BackendError::Truncated` nothing, any other backend error `flate::failed_work` (input length × 1032, deflate's largest ratio, within the cap). Each error is chosen before the charge. specs/core/filters.md Per document lists every failure path in code order with its charge and test. Nine existing assertions that pinned "nothing charged on failure" changed (listed in the PR body); three new tests. cargo mutants on the diff: 15 of 15 viable caught. Removed the `oid-guard-test` worktree (PR #1136 merged).
- Result: rounds 1 and 2 (R1.1 major, a stale spec test sentence; R1.2 and R1.3 minors, all fixed; round 2 approve); `ai-review` success posted on this commit, auto-merge on.
- Cost: ~35% of context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: unavailable: usage limit reached (round 1; not run in round 2, the limit resets 2026-12-11); B/M/m/n = 0/0/0/0
- Lesson: none new (the reviewer's 130 049-byte threshold was off; checked by arithmetic before writing it into the spec).
- Ignored: none
