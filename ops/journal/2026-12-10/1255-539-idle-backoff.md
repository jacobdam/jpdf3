## 12:55 UTC #539 Proposal driver-idle-backoff: the driver waits longer after an idle pick
- Session: worker ready #539
- Picked: i because the capacity split made Ops due (2 of the newest 12 work records Ops, against a share of 1 in 4), no ops-sev:high issue was ready, and #539 was the lowest-numbered ops-tier:1 issue
- Did: PR #1302: ops/proposals/driver-idle-backoff.md with driver.diff, the whole proposed driver.sh and a new test.sh (64 cases). After a session whose pick-log line (written after its start second) is `idle`, the driver waits 300 s, doubling to 1800 s; any other pick resets it; the wait ends early on ops/HALT or on untagged owner text since the session started (three GitHub reads per 120 s step). Checked `owner_active` against real data (the exact second of PR #1291's `/allow-test-drop`, and each hour of 2026-12-09). Moved the pending lessons 0852-802-cli-messages (engine) and 1005-515-mem-lint (judge-ci); the other three are moved by PRs #1258 and #1300.
- Result: rounds 1 and 2 posted (round 1: 4 majors and 2 minors in the test coverage and the apply step, all fixed; round 2: all closed, one minor fixed by wording); `cargo xtask protected-tests --copy ops/driver/driver.sh=<the proposal's copy>`: every entry ok; `ai-review` success posted on this commit, auto-merge on. Once it merges, #539 needs `owner-todo` and the "ready for owner" comment (ops/TICK.md §0).
- Cost: about 45% of the context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: a driver proposal must keep the main loop's first line `backoff=300; limit_wait=1800` byte for byte, since driver-session-exit's test cuts the driver there (pending lesson file)
- Ignored: none
