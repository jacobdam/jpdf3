## 19:34 UTC #685 / PR #688 next-session owner routes 1/3: the routed state and owner-routed issue picks
- Session: worker owner-comment https://github.com/jacobdam/jpdf3/issues/668#issuecomment-7258711706
- Picked: rule a because the owner's "Endorsed. Go ahead with the three asks above" on #668 had no reply. Ask 1 says do ADR 0020's tasks #561–#564 first, so this session started on #561 (#562 depends on it).
- Did: posted "picked up" on #668. Moved #562 to `Ops` with a comment (ask 1; #561 was already there). #561 with every Verification fixture was over the 1500-line sizing rule, so I split it into #685, #686 and #687 (sub-issues, split map on #561) and removed `ready` from #561. Created the `owner-work` label. Claimed #685. PR #688: input 25 `owner-work.json`, `xtask/src/next_session/routes.rs`, routes first in step 1 as `worker owner-routed #N` (`design-technical`, `design` by label), routed items left out of the per-item terms, a route suspended while an unrouted item sits on it; `record_work` leaves `design owner-routed` out of the work mix; spec; fixtures; TICK §0 (route shape) and §2 rule a. Moved the 1845-680 pending lesson into ops/LESSONS.md. Filed #689 (Ops) for R1.2.
- Result: `ai-review` success posted on this commit, auto-merge on. #668's "done:" waits for all three asks: #686, #687, #562, #563, #564 and ask 2 (records only for sessions that changed something) are still open. Later rule-a sessions on the same comment take them in that order.
- Cost: about 55% of context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: #689
- Codex: skipped (no `crates/` or `tools/` path)
- Lesson: none
- Ignored: none
