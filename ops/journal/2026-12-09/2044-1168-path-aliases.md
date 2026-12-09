## 20:44 UTC #1168 Proposal: records fast path reads the PR diff; the guard folds protected paths' case (ADR 0047 task 1)
- Session: worker ready #1168
- Picked: i because Ops was due by the capacity split (2 of the newest 12 work records Ops) and #1168 was the lowest-numbered ready `ops-sev:high` issue.
- Did: PR #1255. Re-proposed PR #1099's reviewed head 8c033344 under ADR 0047: ci.diff and the test harness unchanged (their hunks still match main); guard.diff regenerated against main 824bf6e7 (guard-dequote applied since), less the link-copy `cp` test; `is_home_claude` resolves the realpath only for the write tools' one path (`resolve=True`), never per Bash operand; the memory exception kept at main's exact spelling (R1.1); main's `FIRMLINK` reused. ops/tick/review.md step 4 gains clause 6's exception, ending when task 2 (#1169) is applied. Reopened #963 (PR #1118's merge had closed it through its body's "(closes #963)") and removed its `design-pending`. Removed the leftover worktree t/1100-read-casefold (PR #1251 merged).
- Result: `ai-review` success posted on this commit, auto-merge on. Patched guard self-test 358/358 (main 312/312); new harness 212/212 (7 fail on main's workflow); `cargo xtask protected-tests` with both patched files: every entry ok (macOS); a differential run of `is_home_claude` over 4224 spellings finds nothing main blocks that passes. Owner applies the proposal after merge (owner-todo on #1168 then).
- Cost: about 45% of context; review rounds 3/4; regraded 0, overturned 0 (R2.1 narrowed, accepted); deferred: none.
- Codex: skipped (no `crates/` or `tools/` change).
- Lesson: a design PR body's "(closes #N)" for a future task closes #N on the design's merge (pending lesson, design).
- Ignored: none.
