## 16:26 UTC #547 Proposal: the judge requires clippy::arithmetic_side_effects
- Session: worker ready #547
- Picked: rule i because it was the lowest-numbered ready issue in M1 (no ready product issue with closed dependencies; the Planner pulled it from Ops today)
- Did: PR #746: ops/proposals/require-arithmetic-lint.md with policy.diff (the lint added to `REQUIRED_CLIPPY`, so `DENIED` covers local allows too), selftest.diff and test-arith-lint.py (16 cases; main fails the 10 "reported" ones); the same line in ops/proposals/allocator-exception/policy.py. Moved the pending lesson 2026-11-30-0904-557-stderr-escape.md into ops/LESSONS.md. Filed #745 (a lint-group allow such as `clippy::restriction` relaxes every denied restriction lint; reproduced with clippy 0.1.100) and #747 (multi-line attributes and hyphenated workspace keys, R1.1/R1.2), both in Ops.
- Result: `ai-review` success posted on this commit, auto-merge on. Once it merges, #547 closes: the owner's part (apply the diffs with a signed commit) needs `owner-todo` on a new issue or on #547 reopened, per ops/TICK.md §0.
- Cost: about 35% of the context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none (R1.2's gap filed as #747, fixed in text)
- Codex: skipped (no `crates/` or `tools/` path)
- Lesson: none (the guard blocks a heredoc that holds the Rust keyword near a `.rs` mention, and `patch` on protected files: write helper scripts with Write and test protected-file diffs on temp copies)
- Ignored: none
