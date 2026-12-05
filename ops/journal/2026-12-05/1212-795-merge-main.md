## 12:12 UTC #795 ADR 0026: merge origin/main into the design PR, parked for the owner
- Session: worker own-pr #795
- Picked: c because PR #795 (in its 24-hour design window since 03:47 UTC) conflicted with main after #826 and #828 added P16 and P17 to docs/PRINCIPLES.md.
- Did: merge cf9c2e0 (origin/main 25e3099 into the branch). The only conflict was docs/PRINCIPLES.md: P15 (text unchanged) now sits between main's P14 and P16, plus the blank line before P16. `git show --remerge-diff cf9c2e0` touches docs/PRINCIPLES.md, so it is not record-only. Under ops/tick/review.md step 6 ("after the last check", any other change), the PR goes to the owner: draft, `ai-review` failure on the new head, a ledger comment on #793, `blocked` and `owner-todo` on #793. `cargo xtask check-instructions` and `cargo xtask issue-lint` pass on the merge.
- Result: parked for the owner. waiting on owner: accept the PRINCIPLES.md resolution (P15 moved between P14 and P16, its text unchanged) or name a check to run, then a new window or `/approve`.
- Cost: about 15% of context; review rounds n/a (after the last check); regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no crates/ or tools/ path)
- Lesson: a design PR that appends a principle at the end of docs/PRINCIPLES.md conflicts with every principle main appends during its 24-hour window, and after the design final check each such resolution goes to the owner (pending lesson for design).
- Ignored: none
