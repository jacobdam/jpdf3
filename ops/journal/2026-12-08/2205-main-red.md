## 22:05 UTC main-red run 48167376581: project-macos got no runner again, rerun
- Session: worker main-red run 48167376581
- Picked: b because main's newest `ci` run (48167376581, head 2480f03e, PR #1183's merge) failed
- Did: read the run: every job passed (judge-verdict and judge-verdict (full) too) except `project-macos`, cancelled after 15 min with no steps and no runner name, the same infra failure as runs 48137459084 and 48139116244 (journal 2046-main-red.md). No newer main `ci` run was queued or in progress, so `gh run rerun --failed 48167376581`. No code changed for infra. Removed the worktree and branch of merged PR #1183 (`t/1181-wide-shards`, scheduler note).
- Result: rerun queued, result not known at exit; records PR with `ai-review` success `records only`, auto-merge on
- Cost: ~8%; review rounds n/a; regraded 0, overturned 0; deferred: none
- Codex: skipped
- Lesson: none (the macOS hosted runner missing three times on 2026-12-08 is infra; the retro can count these records)
- Ignored: none
