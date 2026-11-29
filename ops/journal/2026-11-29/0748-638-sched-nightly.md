## 07:48 UTC #638 next-session: Design: product out of the work mix, step 5 nightly findings, nightly-only failures not main red
- Session: worker scheduler-bug #638
- Picked: rule c (the scheduler's own bug issue, ADR 0011 §2 Failure) because `cargo xtask next-session` printed it; audit due was noted but PR #627 holds it
- Did: PR #642. AC.102: `design product …` records left out of the work mix. AC.103: step 5 nightly term (`bug`/`perf`, not `security`, tagged body with a `nightly-signature: ` line) → `worker nightly #N`. AC.108: a nightly that failed only in `project-nightly` with exit 4 (read from the job's check-run annotation, new input 22) is not main red, with a brief note; exit 1/75 stay red. AC.112: ADR 0015 rationale corrected. Moved 5 pending lesson files into ops/LESSONS.md (left 2026-11-29-0003-planner-m1.md to PR #585).
- Result: `ai-review` success posted on this commit, auto-merge on; workspace 813/813 tests pass locally
- Cost: about 45% of context; review rounds 3/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` path)
- Lesson: round 1 caught that "only the nightly job failed" can't tell findings (exit 4) from a tool failure (exit 1); the job's check-run annotations (`gh api …/check-runs/<job>/annotations`) carry `Process completed with exit code N.` in a few hundred bytes, where the job log would be megabytes
- Ignored: none
