## 20:04 UTC main-red run 48382373261: project-macos got no runner, rerun
- Session: worker main-red run 48382373261
- Picked: b because main's newest `ci` run (48382373261, head ecce4f38, PR #1248's merge) failed
- Did: read the run: every job passed (records-only, policy, reference, project-linux, untrusted, judge-verdict (full), judge-verdict) except `project-macos`, cancelled after 15 min (19:08 to 19:24 UTC) with no steps and no runner name, the same infra failure as runs 48355680565 and 48338874847 (journal 2026-12-09 1734-main-red.md). `gh run rerun --failed 48382373261`. No code changed for infra. Removed the worktree of t/1247-audit-0012 (PR #1248 merged), as the brief's note asked.
- Result: rerun queued, result not known at exit; records PR with `ai-review` success `records only`, auto-merge on
- Cost: ~5%; review rounds n/a; regraded 0, overturned 0; deferred: none
- Codex: skipped
- Lesson: none (the macOS hosted runner missing again is infra; the retro can count these records)
- Ignored: none
