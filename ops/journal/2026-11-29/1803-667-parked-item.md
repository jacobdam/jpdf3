## 18:03 UTC #667 / #679 / PR #681 Scheduler: leave a parked owner item out of rule a
- Session: worker owner-comment https://github.com/jacobdam/jpdf3/issues/667#issuecomment-7258711340
- Picked: rule a because the owner endorsed #667's three asks ("Go ahead with the three asks above") and the comment had no reply
- Did: posted "picked up" on #667. Ask 3: moved #561 from M1 to `Ops` with a comment (its only dependency, #529, is closed; nothing it fixes blocks it). Split asks 1 and 2 into #679 and #680 (sub-issues of #667, `Ops`). PR #681 (closes #679): `cargo xtask next-session` step 1 leaves out an owner comment that has a "picked up" reply once the issue or PR it is on (or the issue that PR closes) carries `owner-todo` or `blocked` from a `labeled` event later than that reply, until new owner text on that subject; new input 23 `parked.json` (paginated timelines of the candidates only), xtask/src/next_session/parked.rs, a `--from` fixture of the #510 sequence with near misses, spec and TICK §2 rule a (re-add a carried label, since GitHub records no event for a second add). Against 2026-11-29: #510's item is parked 03:22:58–04:21:58 and 04:31:00–06:20:46; #229, #658 and #512 are not.
- Result: `ai-review` success posted on this commit, auto-merge on. "done:" on #667 waits for #680 (ask 2) as well as this merge.
- Cost: about 55% of context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` path)
- Lesson: a rule keyed to a label's `labeled` event misses a label that was already on, since GitHub writes no event when a carried label is added again (R1.1), and needs the event compared to the pick-up time, not just to the item (R1.2).
- Ignored: none
