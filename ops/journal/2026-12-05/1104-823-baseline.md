## 11:04 UTC #823 ADR 0028 task 1 (a): the baseline
- Session: none (the owner's interactive session; ADR 0028 task 1 (a), #823)
- Picked: the owner asked in the interactive session to finish PR #826 with its missing commit (a), on the driver machine, where `ops/logs/` is.
- Owner ruling (restated): commit (a) is a data file with no rules in it; after round 4 it gets one final check (round 5, ops/tick/review.md step 6), not a design escalation, even though it adds a file. Round 5 reported findings; the owner then chose a second final check (round 6) on the fix commit, again without a design escalation.
- Did: d2ae319 `ops/metrics/instruction-baseline.md`: per session type, sessions, median and p90 tokens, median API calls, and the share and median count of reads of ops/TICK.md, AUTOMATION.md, PLAN.md, ops/judge/CONTRACT.md and ops/LESSONS.md, over 2026-11-28 to 12-04 UTC (285 sessions on the 4 logged days, 199 kept, 86 left out with reasons). Fix 5e0e578. It is not the PR's first commit, as the ADR planned: the machine that wrote (b) to (e) had no logs.
- Result: round 5 (final check): 1 major (R5.1, two ops/TICK.md read medians counted per command segment, not per tool_use as the method says), 1 nit (R5.2, rounding not stated), both fixed; round 6 (final check): clean. `ai-review` success on this record's head. Non-move added lines 1141 + 81 (d2ae319) + 4 (5e0e578) = 1226.
- Cost: about 20% of context; review rounds 6 (4 + two final checks by owner ruling); regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no crates/ or tools/ path)
- Lesson: none new; R5.1 is a script that counted differently from the method text it was written with, caught by an independent recount.
- Ignored: none
