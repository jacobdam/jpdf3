## 02:18 UTC #896 Scheduler: one worker design-window pick for every due design PR
- Session: worker owner-routed #896
- Picked: rule a (an owner item's route: #896, `owner-work`, carries the owner comment https://github.com/jacobdam/jpdf3/issues/894#issuecomment-7449122263, "Go ahead with 1-4", items quoted in #896's body).
- Did: PR #897 (light lane): `cargo xtask next-session` step 3 now lists every due own design PR in one `worker design-window #N` pick, lowest first, at most 25 (`WINDOW_ITEMS`); first line names the lowest, one-PR brief unchanged; several get a batch `Rule:` line, each PR and its issue in `Load:` and a `design window due` note per PR; over 25 a count note. ops/TICK.md rule c, ops/tick/design-technical.md step 5, ops/tick/record.md: handle each listed PR, leave one needing more (or held after the pick), one journal entry and one records PR. Spec specs/tooling/next-session.md and test `step3_design_window_batch`. No protected file touched (item 4).
- Result: review round 1 (2 majors, 3 minors, 2 nits: all fixed in d159678); light lane, no round 2; `ai-review` success posted on this commit, auto-merge on. "done:" on the owner comment waits for the merge.
- Cost: ~45% of context; review rounds 1/2; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: pending file (a pick changed from one PR to a list leaves other files' sentences about its `Rule:` line, and sets built from the uncapped list, behind).
- Ignored: none
