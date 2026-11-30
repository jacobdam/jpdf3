## 00:39 UTC #696 next-session owner feed 3/3: AUTOMATION.md and ADR 0011 §1's Owner feed row
- Session: worker owner-routed #696
- Picked: rule a because #696 is an open `owner-work` route of the owner comment https://github.com/jacobdam/jpdf3/issues/668#issuecomment-7258711706 (ADR 0020 tasks first), linked by no open PR; its "done:" waits for the merge, and the item is also routed by #706
- Did: PR #710 (strict lane): ADR 0011's amendment line names ADR 0020 and §1's table gains the **Owner feed** row (trigger, context, the actions of ADR 0020 invariant 2 and only those, exit artifact, bound); AUTOMATION.md §4.1 gets an ADR 0020 paragraph (handled, routed, unrouted; step 1's order; the owner-issue and owner-done picks gone) and §12's replies paragraph says where owner items go; folded the pending lesson `2026-11-29-2300-563-guard-reactions.md` into ops/LESSONS.md (Judge & CI) and deleted it. The scheduler code had already dropped the per-item picks (#697, #698), so nothing else to drop. Removed the merged `t/564-records-fast-path` worktree (scheduler note)
- Result: `ai-review` success posted on this commit, auto-merge on
- Cost: about 30% of the context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` path)
- Lesson: none
- Ignored: none
