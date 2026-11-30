## 05:19 UTC #526 next-session: step 8's close term (PR #727)
- Session: worker ready #526
- Picked: rule i because #526 was the lowest-numbered ready issue in M1 with its dependency (#525) closed (work mix below 70%, no ready product issue).
- Did: `xtask/src/next_session/close.rs`: when the current milestone has no open issue, step 8 makes the Planner due (also past the 3-a-day cap) for each close event (an issue of it closed, a nightly finished, `docs/milestones/<m>.md` changed on main; with a tagged notice, its 24-hour window ended or a counting owner `/approve`, M4 only on `/approve`) that no Planner record's minute start follows. Inputs 7 and 19 gain `updatedAt` and `closedAt`. Spec, TICK §2 rule j and §9 step 4, P6 and ADR 0015 (Amended by line) updated. Folded the two pending lesson files of 2026-11-30 into ops/LESSONS.md.
- Result: PR #727, `ai-review` success posted on this commit, auto-merge on; 422 xtask tests pass, clippy clean; cargo mutants on close.rs: 72 mutants, the 4 first-run misses and 2 review-found ones killed by added tests.
- Cost: about 45% of the context; review rounds 2/4; regraded 0, overturned 0; deferred: none.
- Codex: skipped (no `crates/` or `tools/` path).
- Lesson: none new beyond the existing "walk a rule over GitHub state through every case" rule; the case table found the same-minute gap (a record's minute end would have covered an event the Planner started before) before round 1.
- Ignored: none.
