## 00:47 UTC #1341 proposal guard-selftest-timing (PR #1343), same session as 2324-1341-main-red
- Session: worker main-red run 48665463959
- Picked: b because main's ci run 48665463959 failed project-macos (guard selftest push check 15); this entry continues the session whose first entry, ops/journal/2026-12-10/2324-1341-main-red.md, merged in records PR #1342 while the rerun was queued
- Did: the rerun ended `cancelled` with no steps (no hosted macOS runner acquired), and the next main run, 48673508973 (#1338's merge), failed the same check, so it is not a one-off. Profiled it: `check_bash` on the 100 000 character plain post takes 0.8 to 1.0 s on an M2 (up to 1.64 s in the reviewer's runs), nearly all in `shlex` read_token, superlinear (about n^1.7). Wrote ops/proposals/guard-selftest-timing.md with guard-selftest-timing/guard.diff: check 15's bound goes to 6.0 s, checks 17 and 19 keep 2.0 s. Patched copy: selftest 575/575, `cargo xtask protected-tests --copy` 18 entries ok; mutants (6.1 s and 2.5 s sleeps) fail the expected checks. Filed #1344 (the superlinear time, a pre-existing departure from ADR 0041 clause 4, Ops, ops-tier:3). Added a judge-ci lesson.
- Result: PR #1343, round 4 review then `ai-review` and auto-merge; when it merges, #1341's owner part (apply the diff) gets `owner-todo`
- Cost: about 45% of context; review rounds 4/4; regraded 0, overturned 0; deferred: none (#1344 filed for R1.1's pre-existing departure)
- Codex: skipped (no crates/ or tools/ change)
- Lesson: ops/lessons/judge-ci.md (a timing bound failing on main is not a flake until the next main run passes; a cancelled macOS rerun says nothing)
- Ignored: none
