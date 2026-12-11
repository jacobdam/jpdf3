## 02:45 UTC main red run 48699336173: guard selftest timing flake again (#1347), rerun
- Session: worker main-red run 48699336173
- Picked: b because main's ci run 48699336173 (693bb58c, #1352's merge) failed project-macos; the earlier red run 48689123912 had been rerun by the 01:35 UTC session
- Did: read the failed log: protected test guard-reactions, `guard --selftest` "push check 15 -> False, expected True" (574/575), the same wall-clock bound as #1341, with no change to the guard, so a slow hosted runner, not a regression (the `JUDGE-INFRA-FAILURE` lines in the log are the unlock probe test's own expected cases, and that test passed). Reran the failed job (`gh run rerun --failed 48699336173`). Commented on #1347 (owner-todo, the proposal's apply) that this is the fourth main run it failed. Not a judge alarm (the judge itself passed), and not 3 red sessions on one failure: main went green between them. Removed the worktree and branch of t/1003-adr-rewrap (PR #1353 merged), as the brief's Notes asked.
- Result: rerun of project-macos queued at 02:45 UTC; its outcome was not known when this record was written
- Cost: about 15% of context; review rounds n/a (records only); regraded 0, overturned 0; deferred: none
- Codex: skipped (records only)
- Lesson: none
- Ignored: none
