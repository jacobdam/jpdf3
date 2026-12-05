## 09:50 UTC #823 ADR 0028 task 1: the instruction split
- Session: none (the owner's interactive session; ADR 0028 task 1, #823)
- Picked: the owner asked in the interactive session to proceed with the ADR 0028 tasks after #822 merged; #823 has no `ready` (the Planner gates it), so this is an owner pick.
- Did: PR #826, commits (b) to (e) of the task: CLAUDE.md read order, AUTOMATION.md §4's pointer, CONTRACT.md where it binds; the reference pass in ops/TICK.md (178 references, a subagent's classification: 95 context, 25 duty, met by F1 to F8 and the citation-duty note; rules d and i kept in the core, claim moved there); the split into the core (33,754 bytes) and nine `ops/tick/` files (1671 of 1672 lines a verified move); `cargo xtask next-session` names each pick's type file and the duty files, with a 43-row routing test; live references outside TICK rewritten. Commit (a), the baseline, is not done: this machine has no `ops/logs/`. A trial on #730 (PR #827) worked a session through the split files only and found one wrong rewrite (fixed in 87c14c7).
- Result: review rounds 1 (6 major, 4 minor, 1 nit), 2 (1 major), 3 (1 major, 2 minor), 4 (clean), all fixed; `ai-review` success posted on this record's head; the PR stays a draft until the owner rules on commit (a). Non-move added lines 1141 (owner ruling, ADR 0028 Tasks).
- Cost: about 60% of context over the session; review rounds 4/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no crates/ or tools/ path)
- Lesson: the wrapped-reference rewrite is in the #827 record's pending lesson; the round 1 R1.1 miss (routing by PR type: a Planner, audit or retro PR worked under rule c) is the existing "list every member of a set of cases before round 1" lesson
- Ignored: none
