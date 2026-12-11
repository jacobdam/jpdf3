## 16:57 UTC main red run 48825262488: macOS runner not acquired, rerun
- Session: worker main-red run 48825262488
- Picked: b because main's ci run 48825262488 (5737cb00, #1437's merge, a proposal file) failed `project-macos`
- Did: read the failed run. `project-macos` ran 15m1s and failed with the annotation "The job was not acquired by Runner of type hosted even after multiple attempts" (plus GitHub's notice of macOS arm64 capacity constraints); every other job passed, `judge-verdict (full)` included. This is hosted-runner capacity, not our code. Reran the failed jobs (`gh run rerun --failed 48825262488`). The two runs before it on main (48824874367, 48820360530) were green, so this is no judge alarm.
- Result: rerun queued at 16:57 UTC; its outcome was not known when this record was written
- Cost: about 10% of context; review rounds n/a (records only); regraded 0, overturned 0; deferred: none
- Codex: skipped (records only)
- Lesson: none
- Ignored: none
