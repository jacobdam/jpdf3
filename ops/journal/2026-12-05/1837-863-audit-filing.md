## 18:37 UTC #863 Design: audit findings filed by the change that fixes them (ADR 0030, #848 option 2)
- Session: design-technical owner-routed #863
- Picked: a because #863 is the open `owner-work` route of the owner's endorsement of #848 (https://github.com/jacobdam/jpdf3/issues/848#issuecomment-7440131043, made before PR #868, so it endorses #848's body as written: two options, none chosen; #863 gives the choice to a Design: technical session)
- Did: PR #874 (label `design`, Closes #863 and #848): ops/adr/0030-audit-findings-are-filed-by-the-change-that-fixes-them.md takes #848's option 2 as audits 0005 to 0008 practise it (findings go where the change that fixes them is, one issue per change or the audit PR; the record maps each finding ID; Main findings names root-cause groups by their issues; a security finding fixed in a non-security issue keeps its own `security` issue and ADR 0009 milestone; a group goes to design only by ops/tick/planner.md step 2a's test, which the audit may apply), amending ADR 0011 §1's Audit row; ops/PRINCIPLES.md P19; ops/adr/README.md row. One task (audit.md, AUTOMATION.md §10, ADR 0011 header; strict lane), filed when the window ends. Removed the worktree and branch of merged PR #872 (`t/862-light-security`).
- Result: three review rounds (strict lane, the round 1 reviewer's lane answer); round 3 approved, its two nits fixed; `ai-review` success posted on this commit, PR marked ready, `owner-todo` on #863 with the 24-hour window comment; no auto-merge (ops/tick/design-technical.md step 5).
- Cost: about 45% of context; review rounds 3/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: see ops/lessons/pending/2026-12-05-1837-863-audit-filing.md
- Ignored: none
