## 09:53 UTC run 48515633237 main red: project-macos never got a runner
- Session: worker main-red run 48515633237
- Picked: b because main's `ci` run 48515633237 (the #1287 merge, 3ce8dcf4) concluded `failure`
- Did: read the run: every job passed except `project-macos`, `cancelled` after 15 min with no steps; its check-run annotations say "The job was not acquired by Runner of type hosted even after multiple attempts" and "Due to capacity constraints, jobs targeting macOS arm64 runners may experience longer queue times". Infra, and no newer main `ci` run was in progress, so `gh run rerun --failed 48515633237` (attempt 2 queued). Removed the worktree and branch `t/802-cli-messages` (PR #1287 merged; brief Notes).
- Result: rerun queued at 09:58 UTC, result unknown when this entry was written; no code changed
- Cost: ~10% of context; review rounds n/a; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped
- Lesson: none
- Ignored: none
