## 01:35 UTC main red run 48689123912: guard selftest timing flake again (#1347), rerun
- Session: worker main-red run 48689123912
- Picked: b because main's ci run 48689123912 (5d1254bf, #1348's merge, journal only) failed project-macos; the earlier red run 48686418162 (apt 403) had turned green on its rerun
- Did: read the failed log: protected test guard-read-case, `guard --selftest` "push check 15 -> False, expected True" (574/575), the same wall-clock bound as #1341, on a records-only change, so a slow hosted runner, not a regression. Reran the failed job (`gh run rerun --failed 48689123912`). Commented on #1347 (owner-todo, the proposal's apply) that this is the third main run it failed in about two hours. Not a judge alarm (the judge itself passed), and not 3 red sessions on one failure: main went green between them.
- Result: rerun of project-macos queued at 01:35 UTC; its outcome was not known when this record was written. Main has since moved to 564fcf4a (#1331), whose own run is separate
- Cost: about 15% of context; review rounds n/a (records only); regraded 0, overturned 0; deferred: none
- Codex: skipped (records only)
- Lesson: none
- Ignored: none
