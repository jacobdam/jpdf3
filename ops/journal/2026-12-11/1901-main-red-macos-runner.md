## 19:01 UTC main red run 48844895987: macOS runner not acquired again, rerun
- Session: worker main-red run 48844895987
- Picked: b because main's ci run 48844895987 (94c9bdd2, #1445's merge) failed `project-macos`
- Did: read the failed run. `project-macos` was cancelled with the annotation "The job was not acquired by Runner of type hosted even after multiple attempts" (and GitHub's notice of macOS arm64 capacity constraints); every other job passed, `judge-verdict (full)` included. Hosted-runner capacity, not our code, so the failed jobs were rerun (`gh run rerun --failed 48844895987`) with no code change. The 16:57 UTC session's rerun of 48825262488 (attempt 2) failed the same way, but the two main runs after it (48831022189, 48840469557) were green and the judge never failed, so this is no judge alarm. If the macOS runner keeps failing to be acquired, the owner may want to look at the runner choice.
- Result: rerun queued at 19:02 UTC; its outcome was not known when this record was written
- Cost: about 10% of context; review rounds n/a (records only); regraded 0, overturned 0; deferred: none
- Codex: skipped (records only)
- Lesson: none
- Ignored: none
