## 23:00 UTC #563 ADR 0020 task 3: proposal ops/proposals/guard-reactions.md
- Session: worker owner-routed #563
- Picked: rule a because #563 is an open `owner-work` route of the owner comment https://github.com/jacobdam/jpdf3/issues/668#issuecomment-7258711706 (ADR 0020 tasks first); its "done:" waits for the merge, and the item is also routed by #564, #696 and #706
- Did: PR #707: `ops/proposals/guard-reactions.md`, the exact `guard.diff` (one `fullmatch` pattern on the raw command, used only where the guard blocks issue and comment API writes, plus five self-test cases), the ADR 0014 test `test-reactions.py` (74 allow, 90 block, the self-test; mode 100755) and `mutants.py` (14 hand mutants, 13 killed, the survivor masked by the earlier repo check). Filed #708 (part 2 of #563, Ops): the owner's apply, then the TICK §0 reaction text. Removed the merged `t/699-retro` worktree (scheduler note)
- Result: `ai-review` success posted on this commit, auto-merge on. After the merge: `owner-todo` on #708 with `ready for owner: apply ops/proposals/guard-reactions.md, test plan in Apply steps` (the §1 owner-todo check of the next session, if this one has exited)
- Cost: about 45% of the context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` path)
- Lesson: protected-tests entries in apply steps need the exec bit and the manifest-count test bump (pending lesson file, PR #707 R1.1, R1.2)
- Ignored: none
