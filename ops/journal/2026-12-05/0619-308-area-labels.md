## 06:19 UTC #308 area: and origin: labels on every open issue, and the filing rule
- Session: none (the owner's interactive session; ADR 0027 task 1, #308, worked with the loop halted)
- Picked: ADR 0027's Bootstrap: #308 first, in the owner's interactive session of 2026-12-05, before tasks #805 to #808.
- Did: split #308 by the sizing rule: the per-area metrics went to #809 (part 2, `Ops`). Created the 16 `area:` labels (one per `ops/areas.toml` area) and the 6 `origin:` labels. Labelled all 177 open issues, one `area:` and one `origin:` each (a read-only classifier proposed them from each issue's text and the files its fix would change; 26 low-confidence calls checked by hand). `cargo xtask issue-lint` on the live repo: `177 open issues, no problems`. Added the filing rule to ops/TICK.md §0, replaced three "until #308" phrases (§5, §9 steps 3 and 4a), and brought specs/tooling/issue-lint.md, specs/tooling/next-session.md and AUTOMATION.md up to date. Judgement calls, written into the §0 rule: an `ops/proposals/` issue takes the protected file's area (judge or process); a split part or design task takes its root's origin; no existing body was edited, so only #394 (whose body has `Follow-up of: #390`) is `origin:follow-up`. Found: `crates/jpdf-alloc/` is listed in no `ops/areas.toml` area (#516 and #777 were given `engine`, next to jpdf-mem); #447 to #457 carry `Follow-up of #304 (…)` on their tag line, which issue-lint doesn't read (it reads only a line that starts with `follow-up of:`).
- Result: light-lane PR (every file is in the process or records area; nothing on the strict list).
- Cost: about 5% of context; review rounds see the PR; regraded 0, overturned 0; deferred: none
- Codex: skipped (no crates/ or tools/ path)
- Lesson: none new
- Ignored: none
