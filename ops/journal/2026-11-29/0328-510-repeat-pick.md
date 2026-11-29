## 03:28 UTC #510 repeat pick of a parked owner item: nothing to do
- Session: worker owner-comment https://github.com/jacobdam/jpdf3/issues/510#issuecomment-7249177002
- Picked: rule a because the owner's "Option 1" on #510 has a "picked up" reply and no "done:" reply. The first `cargo xtask next-session` run exited 2 (GitHub GraphQL 504); a rerun a minute later printed this pick.
- Did: nothing on PR #551. Session 0317 already parked it for the owner: draft, `ai-review` failure on 4daf7e0, #510 `blocked` and `owner-todo`, and the comment https://github.com/jacobdam/jpdf3/issues/510#issuecomment-7250012875 asks which review c8e9b8d gets. No owner comment came after it, on #510 or on PR #551. The "done:" replies wait for the merge (ops/TICK.md §0), so none was posted. `project-linux` is green on 4daf7e0. This is the third pick of this item in 25 minutes (ops/state/picks.tsv: 03:07, 03:20, 03:28). The routed state of ADR 0020 task 1 (#561, M1, `ready`) is the change that stops it, but rule a outranks rule i, so #561 can't be picked while the item is pending. Commented the evidence on #561.
- Result: no change; records PR only. Waiting on owner: the review for c8e9b8d.
- Cost: about 10% of the context; review rounds n/a; regraded 0, overturned 0; deferred: none
- Codex: skipped (no review)
- Lesson: none new (the repeat pick is ADR 0020's problem, #561)
- Ignored: none
