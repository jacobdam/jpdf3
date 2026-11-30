## 02:44 UTC PR #723 Planner 2026-11-30: M1 queue after ADR 0022's tasks, 19 issues readied, the #146 guard
- Session: planner due
- Picked: rule j because the work mix is below 70% (1 of the last 20 sessions on milestone work, 5%)
- Did: step 1b filed ADR 0022's unfiled tasks (the owner merged PR #585 before its window): #720 (M1, ready), #721,
  #722 (M4), under #568, `tasks filed:` on #568. Step 1a first applied the latent-#146 guard: `Depends on: #517` on
  #575, #576, #578, #581 with comments. Step 2 readied #26, #446 (#565 applied on main), #552, #587, #588, #590,
  #591, #592, #636, #637, #639, #641, #651 to #654, #657, #661, #720; split maps on #455 (deliverables added to #569,
  #570) and #61. Step 2c folded #597 → #637, #596 → #591; ordered #590 after #581, #581 after #720, #26 after #513,
  #570 after #569 (R1.1). Removed `owner-todo` from closed #565 and #568. Removed the merged #717 worktree.
  ops/QUEUE.md rewritten (PR #723).
- Result: round 1 light lane, one major fixed, no round 2; `ai-review` success posted on this commit, auto-merge on.
- Cost: ~55% of context; review rounds 1/2 (light); regraded 0, overturned 0; deferred: none
- Codex: skipped (no crates/ or tools/ path)
- Lesson: a split map that puts a shared piece (a Cargo feature, a spec, a fuzz target covering both parts) in part 1
  makes part 2 depend on part 1: add it to part 2's `Depends on:` line in the same run (R1.1).
- Ignored: none
- Note: #591 and #592 sit under #20, #651 to #654 under #22 (not under their split issues #61 and #64); left there
  (§9 step 2b). The #146 guard puts M1's open-rate path behind the memory chain and the owner's #512.
