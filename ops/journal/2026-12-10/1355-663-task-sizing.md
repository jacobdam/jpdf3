## 13:55 UTC #663 Sizing: estimates add the spec and fixtures; split up front above 1100 lines
- Session: worker ready #663
- Picked: i because the capacity split made Ops due (2 of the newest 12 work records Ops, against a share of 1 in 4), no ops-sev:high issue was ready, and #663 was the lowest-numbered ops-tier:1 issue
- Did: PR #1308: ops/TICK.md §0 now says 1500/3000 bound a PR's actual diff and 1100/2200 bound the estimate given to every issue and design ADR task (code × 2, spec and docs about 30 lines for a fuzz target and 90 to 270 for a crate or tool, hand-written fixtures, a fuzz target as its own tool), split up front above it; ops/adr/_TEMPLATE-design.md's task table gets a Size column. Data: 9 estimated ADR task PRs (ADRs 0040, 0044, 0045) came out 1.15 to 2.44 times their estimate, median 1.3. Moved the pending lesson 1323-640-metrics into review.md (the other two are moved by PR #1258). Orientation: PR #1302 had merged after the last journal, closing #539, so filed #1307 (owner-todo, sub-issue of #539) for the owner's part of ops/proposals/driver-idle-backoff.md and commented on #539; removed the merged t/539-idle-backoff worktree.
- Result: round 1 posted (1 major, a false description claim, and 6 minors, all fixed; light lane, so no round 2); `cargo xtask check-instructions` ok; `ai-review` success posted on this commit, auto-merge on.
- Cost: about 35% of the context; review rounds 1/2; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: none
- Ignored: none
