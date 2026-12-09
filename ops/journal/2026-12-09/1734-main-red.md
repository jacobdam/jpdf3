## 17:34 UTC main-red run 48355680565: project-macos got no runner, rerun
- Session: worker main-red run 48355680565
- Picked: b because main's newest `ci` run (48355680565, head 297d7e8c, PR #1243's merge) failed
- Did: read the run: every job passed (project-linux, policy, untrusted, reference, judge-verdict and judge-verdict (full)) except `project-macos`, cancelled after 15 min (16:58 to 17:13 UTC) with no steps and no runner name, the same infra failure as run 48338874847 (journal 2026-12-09 1619-main-red.md). `gh run rerun --failed 48355680565`. No code changed for infra.
- Result: rerun queued, result not known at exit; records PR with `ai-review` success `records only`, auto-merge on
- Cost: ~5%; review rounds n/a; regraded 0, overturned 0; deferred: none
- Codex: skipped
- Lesson: none (the macOS hosted runner missing again, five times since 2026-12-08, is infra; the retro can count these records)
- Ignored: none
