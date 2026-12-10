## 03:22 UTC #1169 Proposal guard-write-rule: the guard's Bash write rule under ADR 0047
- Session: worker ready #1169
- Picked: i because the capacity split made Ops due (2 of the newest 12 work records Ops) and #1169 is the lowest-numbered ops-sev:high issue; its Depends on (#1117, #1168) are closed.
- Did: PR #1271: ops/proposals/guard-write-rule.md, guard-write-rule/guard.diff (on protected-path-aliases/guard.diff, task 1), the gate guard-write-rule/test-writes.py (5762 checks: variants, operand positions, spellings, ancestors, closed lists, caps, 61 timing units, 14 fail-closed hook runs) and guard-write-rule/mutants.py (53 mutants, each killed). Removed the merged worktrees t/735-pagetree-free and t/741-null-spec (scheduler Notes). Pending lessons left to PR #1258, which already deletes them. Filed #1272 (R4.1, R4.2 deferral).
- Result: four review rounds; round 4 approved with two minors deferred to #1272; post-cap diff is this record commit only; `ai-review` success posted on this commit, auto-merge on. After merge the owner applies it after task 1 (#1259); a later session files the owner's apply issue (ops/TICK.md §0) since the PR closes #1169. Flagged in the proposal for the owner: `git worktree remove` of a checkout blocks once applied (a worktree root is a target).
- Cost: about 85% of the context; review rounds 4/4; regraded 0, overturned by the next reviewer 0; deferred: #1272
- Codex: skipped (no crates/ or tools/ change)
- Lesson: see ops/lessons/pending/2026-12-10-0322-1169-guard-write-rule.md
- Ignored: none
