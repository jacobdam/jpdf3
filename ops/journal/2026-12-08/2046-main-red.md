## 20:46 UTC main-red run 48139116244: project-macos got no runner, rerun
- Session: worker main-red run 48139116244
- Picked: b because main's newest `ci` run (48139116244, head bda94d51) failed; the one before it (48137459084, 406c8a26) failed the same way
- Did: read the run: every job passed (judge-verdict too) except `project-macos`, cancelled after 15 min with no steps and no runner name (label `macos-15`), so the hosted runner never picked it up: infra. No newer main `ci` run was queued or in progress, so `gh run rerun --failed 48139116244`. Removed the worktree of merged PR #1177 (`t/636-arlington-tests`, scheduler note).
- Result: rerun queued, result not known at exit; records PR with `ai-review` success `records only`, auto-merge on
- Cost: ~10%; review rounds n/a; regraded 0, overturned 0; deferred: none
- Codex: skipped
- Lesson: none
- Ignored: none
