## 09:43 UTC #1134 the pushes test pins the object-id guard with refs naming a record-only range
- Session: worker scheduler-bug #1134
- Picked: rule c (the scheduler's own bug issue, ADR 0011 §2 Failure): #1134 is an open `bug` titled `next-session: …`, filed by audit 0010 (AC.101) as a test gap, not a scheduler failure.
- Did: PR #1136. In `push_records_only_in_a_repository` (xtask/src/next_session/pushes.rs) the "not object ids" assertions now run right after the record commit, where `HEAD~1..HEAD` names the record-only range `head..rec` (checked with `rev-parse`), in three forms (both refs, only `after`, only `before`); the old assertion after the resolved conflicted merge is moved. Hand mutants of the guard (`false`, `!oid(after)` only, `!oid(before)` only) each fail the test now; on main the `false` mutant passed.
- Result: round 1 found nothing (light lane accepted); `ai-review` success posted on this commit, auto-merge on.
- Cost: ~25% of context; review rounds 1/2; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (the diff touches neither `crates/` nor `tools/`)
- Lesson: none
- Ignored: none
- Notes: the brief named the worktree on t/1130-audit-0010 (PR #1131 merged); removed.
