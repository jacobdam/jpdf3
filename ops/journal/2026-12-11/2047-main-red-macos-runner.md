## 20:47 UTC main red run 48867391161: macOS runner not acquired, rerun
- Session: worker main-red run 48867391161
- Picked: b because main's ci run 48867391161 (ae55d8b2, #1450's merge) failed: `project-macos` was cancelled at 20:33 UTC with "The job was not acquired by Runner of type hosted even after multiple attempts" (plus GitHub's annotation that macOS arm64 runners face capacity constraints); it was the run's only non-passing, non-skipped job
- Did: read the run's jobs and the macOS job's annotations. Infra, not our code, so `gh run rerun --failed 48867391161` (attempt 2), no code change. Same hosted-runner capacity failure as the 20:18 UTC session's run 48859672618, so no culprit merge to revert and no judge alarm (the judge never failed for infra). Removed the worktree the brief listed (t/main-red-48861204758; its lock holder's process was gone)
- Result: rerun (attempt 2) queued at 20:49 UTC; its outcome was not known when this record was written. Records PR opened for this entry
- Cost: about 6% of context; review rounds n/a (records only); regraded 0, overturned 0; deferred: none
- Codex: skipped (records only)
- Lesson: none
- Ignored: none
