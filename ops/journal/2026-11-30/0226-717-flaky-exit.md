## 02:26 UTC #717 driver-session-exit: retry a scenario once when it failed only by running late
- Session: worker flaky #717
- Picked: rule e because #717 is an open `flaky` issue (main run 46283726030, project-macos: `multi_result` took 4.2 s against a 3.0-4.0 s window)
- Did: PR #718: ops/protected-tests/driver-session-exit/test.sh retries a scenario once when its only failure is running at most a second late (`max < t <= max + 10`), prints both times and counts retries in the summary; windows, rc, pattern and child checks unchanged (the weakening explained in the PR, CONSTITUTION 14). Corrected #717's claim that ops/protected-tests/ is protected (it is strict-lane only, not in ops/judge/protected.txt), so no proposal. Moved the two pending lesson files of 2026-11-30 into ops/LESSONS.md and added one. Filed #719 (R1.2, a committed self-test of the retry). Removed the merged worktree of #716.
- Result: `ai-review` success posted on this commit, auto-merge on. Local: full suite `failures: 0 retried: 0`; `cargo xtask protected-tests` every entry ok.
- Cost: about 35% of context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: #719
- Codex: skipped (no crates/ or tools/ path)
- Lesson: an issue that calls a path protected → check ops/judge/protected.txt first (added to ops/LESSONS.md)
- Ignored: none
