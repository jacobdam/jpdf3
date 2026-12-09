## 12:17 UTC #1034 Proposal agent-branch-ruleset: refuse deleting or force-updating the agent's t/ branches
- Session: worker ready #1034
- Picked: i because the capacity split made Ops due (2 of the newest 12 work records Ops, against a share of 1 in 4) and #1034 was the lowest-numbered ready `ops-sev:high` issue
- Did: PR #1227: ops/proposals/agent-branch-ruleset.md with `agent-branches.json` (the future `ops/rulesets/agent-branches.json`: `deletion` and `non_fast_forward` on `refs/heads/t/*` and `refs/heads/t/**/*`, no bypass actor) and `README.diff` for ops/rulesets/README.md; the owner's test plan, steps 0 to 15 (read-back, git, REST and GraphQL deletes and forced updates, rename, `gh pr close -d`, the token's lack of Administration: write, merge-time branch deletion on a scratch base and live, nearest misses); merged branches need nothing from the loop. Moved the pending lesson 0941-1016-prev-artifacts into ops/lessons/judge-ci.md and all.md. Owner-todo check: PR #1223 (judge-prev-artifacts) merged with `Closes #1016`, so filed #1226 (part of #1016, `owner-todo`, ready for owner: apply it).
- Result: `ai-review` success posted on this commit, auto-merge on. Once it merges, the owner's part (apply and run the test plan) needs an issue with `owner-todo` (TICK §0; #1034 closes with the PR).
- Cost: about 40% of the context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none (R1.1 to R1.7 and R2.1 fixed)
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: in ops/lessons/pending/2026-12-09-1217-1034-branch-ruleset.md
- Ignored: none
