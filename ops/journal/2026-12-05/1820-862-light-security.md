## 18:20 UTC #862 Light lane drops minor security and ops-security findings too (#843 option 2)
- Session: worker owner-routed #862
- Picked: a because #862 is the open `owner-work` route of the owner's #843 rulings (`Endorsed as written.`, then `Option 2`), linked by no open PR
- Did: PR #872 (Closes #862, #843): ops/tick/review.md step 4 (the light-lane drop covers security and ops-security minors; it replaces only a deferral, so a finding that may not be deferred is untouched), ADR 0009 (Status, Scheduling, Consequences), ADR 0010 and ADR 0012 Status notes, ADR 0012 §1's minors row, AUTOMATION.md's Lanes paragraph. ADR 0027 and ops/PRINCIPLES.md left: they grade and place ops-security issues but state no review-deferral rule. Moved the pending lesson of the #860 session into ops/lessons/tooling.md (the other two are #866's). Removed the merged #860 worktree.
- Result: strict lane; round 1 approved (1 minor deferred, 2 nits fixed); `ai-review` success posted on this commit, auto-merge on. The two #843 owner items' "done:" replies wait for the merge.
- Cost: about 30% of context; review rounds 1/4; regraded 0, overturned by the next reviewer 0; deferred: #873
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: none
- Ignored: none
