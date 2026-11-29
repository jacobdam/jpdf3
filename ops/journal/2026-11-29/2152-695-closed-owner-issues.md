## 21:52 UTC #695 / PR #698 next-session owner feed 2/3: closed owner issues as owner-feed items
- Session: worker owner-comment https://github.com/jacobdam/jpdf3/issues/668#issuecomment-7258711706
- Picked: rule a because the owner's "Endorsed. Go ahead with the three asks above" on #668 has a "picked up" reply (session 19:34Z) and no "done:"; ask 1's next task after #694 (PR #697, merged 21:52Z) is #695, part 2 of 3 of #562 (ADR 0020 task 2). The scheduler ran from main before #697's merge reached the local checkout, so it printed the pre-#694 `worker owner-comment` pick; `cargo xtask status` on this branch now prints `owner-feed`.
- Did: removed the merged #697 worktree. Claimed #695. PR #698: `owner-closed.json` gains the required `labels` field; a closed untagged owner issue labeled `owner-work` or with a legacy picked up reply, with no done: and no open PR linking it, is an `owner-feed` item picked at once; `worker owner-done #N` gone; the feed's issue list deduplicated. Spec input 4, step 1, Tests; TICK §0, §1, §2 rule a, §11. `step1_owner_closed_issue` replaces `step1_owner_done`.
- Result: `ai-review` success posted on this commit, auto-merge on. #668's "done:" still waits for #696, #563, #564 and ask 2.
- Cost: about 45% of context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` path)
- Lesson: none
- Ignored: none
