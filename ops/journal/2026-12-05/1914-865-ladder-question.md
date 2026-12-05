## 19:14 UTC #865 Design question: the precedence ladder for instruction consistency (#857)
- Session: design-technical owner-routed #865
- Picked: a because #865 is the open `owner-work` route of the owner's "Ok" on #857 (created before PR #868, so it endorses #857's body as it stood then), linked by no open PR
- Did: claimed #865 (resume checks: no Design question, no `Designed in: #865` issue, no PR). Took output 4 (ops/tick/design-technical.md step 3): #857's body says its precedence ladder needs an owner ruling, and the ADR for the other layers (lints, `Other homes:`, the bounded sweep, the measure) depends on what a session may fix by itself. Posted the Design question on #865 (https://github.com/jacobdam/jpdf3/issues/865#issuecomment-7443854531): 1 the ladder as written, 2 provenance then recency, 3 mechanical cases only (recommended: what the 2026-12-05 hand sweep did, cannot revert an owner ruling), 4 report only. Added `owner-todo` to #865. No ADR PR yet.
- Result: waiting on owner: the ruling in a comment on #865; the next session on the route writes the ADR from it. The "done:" reply for the #857 comment waits for that ADR to merge. Records PR #877: auto-merge on; posting its `ai-review` status was refused by the session's permission check (not retried), so it merges once a later session or the owner posts it.
- Cost: about 15% of context; review rounds n/a; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: none
- Ignored: none
