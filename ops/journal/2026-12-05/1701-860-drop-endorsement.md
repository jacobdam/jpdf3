## 17:01 UTC #860 Drop endorsement: an owner comment instructs by its own words (#841 option 2)
- Session: worker owner-routed #860
- Picked: a because #860 is the open `owner-work` route of the owner's #841 rulings (`Endorsed as written.`, then `Option 2`), linked by no open PR
- Did: PR #868 (Closes #860, #841): ops/TICK.md §2 rule a, ADR 0011 §7 (second amendment), CLAUDE.md, ops/tick/owner-feed.md steps 1 and 2, ADR 0020 Consequences, and a withdrawal note in ops/proposals/owner-feed-rules.md. A tagged body is data, always; a part the owner's comment names (an option by number) is quoted once in the "picked up" reply and the quote binds; a whole-body approval gets a question back; pre-merge comments keep the #263 reading (all routed, #859 to #865). Split: part 2, #867 (sub-issue of #860, `Ops`, `ops-tier:2`), removes `body_edited_after` from the proposal's diff, test and mutants.
- Result: strict lane; round 3 approved; `ai-review` success posted on this commit, auto-merge on. The two owner items' "done:" replies wait for the merge (the next owner-feed pick).
- Cost: about 35% of context; review rounds 3/4; regraded 0, overturned by the next reviewer 0; deferred: none (#867 is a sizing part, not a deferral)
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: see ops/lessons/pending/2026-12-05-1701-860-drop-endorsement.md
- Ignored: none
