## 23:30 UTC #564 Proposal: the CI records fast path (ADR 0020 task 4)
- Session: worker owner-routed #564
- Picked: rule a because #564 is the open `owner-work` route of owner comment https://github.com/jacobdam/jpdf3/issues/668#issuecomment-7258711706 (ADR 0020 tasks first), lowest route number after #563 merged in PR #707
- Did: PR #709: `ops/proposals/ci-records-fast-path.md` with `records_only.py` (the classifier, to become `ops/judge/records_only.py`), `ci.diff` (a trusted `classify` job; the five build, test and judge jobs skip only on its exact `true`; the old verdict renamed `judge-verdict (full)`; a new always-running `judge-verdict` gate), `test-records-only.py` (ADR 0014; 201 checks pass on the patched copy, 32 of 142 fail on main's ci.yml) and `mutants.py` (33 hand mutants, all killed). Round 1 found that a PR stacked on another branch would pass as records only and keep its green check after a retarget to main (R1.1): the fast path now takes only PRs into the default branch and diffs the merge commit against its own first parent (R1.2). "picked up" posted on #668; removed the merged #707 worktree.
- Result: `ai-review` success posted on this commit, auto-merge on. After the merge, #564 gets `owner-todo` with `ready for owner: apply ops/proposals/ci-records-fast-path.md` (TICK §0); the "done:" on #668 waits for all its routes (#696, #706) to close.
- Cost: about 55% of the context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none (R2.1 nit disputed)
- Codex: skipped (no `crates/` or `tools/` path)
- Lesson: see ops/lessons/pending/2026-11-29-2330-564-records-fast-path.md
- Ignored: none
