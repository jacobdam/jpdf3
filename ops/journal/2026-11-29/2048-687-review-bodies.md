## 20:48 UTC #687 / PR #692 next-session owner routes 3/3: review bodies first in step 1
- Session: worker owner-comment https://github.com/jacobdam/jpdf3/issues/668#issuecomment-7258711706
- Picked: rule a because the owner's "Endorsed. Go ahead with the three asks above" on #668 has a "picked up" reply (session 19:34Z) and no "done:"; ask 1's next task after #686 (merged in PR #691) is #687, part 3 of 3 of #561 (ADR 0020 task 1).
- Did: claimed #687. PR #692: step 1's first term is now the pending owner review bodies (oldest first, today's owner-comment filter), picked as `worker owner-comment <url>` ahead of routes, owner issues and older comments elsewhere, unless an older pending owner comment sits on the same PR (`/pull/<n>`, or the issue agent PR `<n>` links): then that comment is picked, with a `Notes:` line naming the waiting review (ADR 0020 invariant 5). Spec step 1, Limits, Security, Tests; new test `step1_review_bodies_first`, no existing assertion changed. Moved the pending lesson of 2026-11-29-2008 into ops/LESSONS.md and dropped a duplicated LESSONS line. Filed #693 (Ops, R1.2 deferral).
- Result: `ai-review` success posted on this commit, auto-merge on. #561's three parts are then all merged; #668's "done:" still waits for #562, #563, #564 and ask 2.
- Cost: about 35% of context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: #693
- Codex: skipped (no `crates/` or `tools/` path)
- Lesson: none
- Ignored: none
