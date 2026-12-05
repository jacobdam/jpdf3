## 01:56 UTC PR #749 judge red after #558 landed: /Prev null is no entry now
- Session: worker owner-routed #749
- Picked: rule a because PR #749 routes the owner's "Accept the resolution" comment on #559 and rule c's test picked it (judge-verdict failed on the head aebfdc5)
- Did: read run 47463311698: the PR's merge ref with main failed `xref::tests::prev_that_is_not_an_offset_is_malformed` on `null`, since main's #558 (c48b21b, merged after the branch's last merge) makes `/Prev null` no entry. Merged origin/main (f3f7439, clean), dropped `null` from the malformed cases and fixed the spec line and two comments that named #558 as future (53d2d9e). Local fmt, clippy and 1002/1002 tests pass.
- Result: after the last check, a CI fix goes to the owner (TICK §4 step 6): PR turned back into a draft, auto-merge off, `ai-review` failure on this head, ledger and commits commented on #559, `blocked` and `owner-todo` on #559 (parked for the owner)
- Cost: ~25% of context; review rounds 5/4 (after the last check, none run); regraded 0, overturned 0; deferred: none
- Codex: skipped (no review round)
- Lesson: an open PR after its last check goes red when a main merge changes behavior its new tests pin, without any conflict: CI tests the merge ref, so read the failing test against `git log HEAD..origin/main` first.
- Ignored: none
