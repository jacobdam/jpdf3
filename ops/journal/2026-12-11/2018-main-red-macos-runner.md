## 20:18 UTC main red run 48859672618: macOS runner not acquired, rerun
- Session: worker main-red run 48859672618
- Picked: b because main's ci run 48859672618 (e8ab20d6, #1448's journal merge) failed: `project-macos` was cancelled at 19:58 UTC with "The job was not acquired by Runner of type hosted even after multiple attempts" (plus GitHub's annotation that macOS arm64 runners face capacity constraints); every other job passed and `project-nightly` and `pages` were skipped after it
- Did: read the run's jobs and the macOS job's annotations. Infra, not our code, so `gh run rerun --failed 48859672618` (attempt 2), no code change. The earlier run 48844895987 succeeded on its attempt 3, and 48854325878 passed, so the failures are intermittent hosted-runner capacity. Each of the `worker main-red` sessions since 16:57 UTC read the same infra failure, so rule b's revert doesn't apply (no culprit merge) and the judge never failed (no judge alarm). If macOS runner acquisition keeps failing, the owner may want to look at the runner choice for `project-macos`.
- Result: rerun (attempt 2) queued at 20:18 UTC; its outcome was not known when this record was written. Records PR opened for this entry
- Cost: about 6% of context; review rounds n/a (records only); regraded 0, overturned 0; deferred: none
- Codex: skipped (records only)
- Lesson: none
- Ignored: none
