## 19:23 UTC main red run 48844895987: macOS runner not acquired on the rerun too, rerun again
- Session: worker main-red run 48844895987
- Picked: b because main's ci run 48844895987 (94c9bdd2, #1445's merge) is still failed: its attempt 2, queued by the 19:01 UTC session, cancelled `project-macos` again at 19:19 UTC with "The job was not acquired by Runner of type hosted even after multiple attempts"
- Did: read attempt 2 of the run. Only `project-macos` failed, by the same hosted-runner capacity annotation; every other job passed. Infra, not our code, so `gh run rerun --failed 48844895987` again (attempt 3), no code change. The newer main run 48854325878 (#1447's journal merge) did acquire a macOS runner (its `project-macos` was in progress, every other job green), so capacity is intermittent. This is the third `worker main-red` session in a row (16:57, 19:01, 19:23 UTC), but each read an infra failure, so rule b's revert doesn't apply (no culprit merge), and the judge itself never failed, so no judge alarm. If macOS runner acquisition keeps failing, the owner may want to look at the runner choice for `project-macos`.
- Result: rerun (attempt 3) queued at 19:23 UTC; its outcome, and 48854325878's, were not known when this record was written. Records PR #1448 opened with auto-merge on, but posting its `ai-review` `records only` status was refused by the session's permission check, so it waits for a rule c session to post it (#902)
- Cost: about 8% of context; review rounds n/a (records only); regraded 0, overturned 0; deferred: none
- Codex: skipped (records only)
- Lesson: none
- Ignored: none
