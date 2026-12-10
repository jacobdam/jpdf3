## 20:28 UTC #689 the repeat-pick alarm sees owner-routed picks
- Session: worker ready #689
- Picked: i because the capacity split made Ops due (2 of the newest 12 work records are Ops), no ops-sev:high issue was ready, and #689 is the lowest-numbered ops-tier:1 issue
- Did: PR #1326: `repeat::item` accepts `worker|design-technical|design owner-routed #N`, and a `#N` item's subjects now include the issue an agent PR numbered N closes (a PR route's issue), so a route that repeats with nothing changed turns into `worker owner-repeat #N` and its `owner-todo` parks it; spec, ops/TICK.md rule a (§2 opening and the owner-repeat bullet), two integration tests and unit cases; three hand mutants caught. Moved pending lesson 2026-12-10-1916-985-hex-eod into the tolerance entry of ops/lessons/engine.md. Removed the merged worktrees t/985-filter-tolerances and t/main-red-48626029427.
- Result: round 1 fixed one major (the Output table row) and two small findings, dropped one nit (light lane); `ai-review` success posted on this commit, auto-merge on
- Cost: ~45% of context; review rounds 1/2; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no crates/ or tools/ change)
- Lesson: none
- Ignored: none
