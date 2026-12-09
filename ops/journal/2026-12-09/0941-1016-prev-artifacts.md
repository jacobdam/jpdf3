## 09:41 UTC #1016 Proposal judge-prev-artifacts: earlier-run baseline and gates report only by recorded id
- Session: worker ready #1016
- Picked: i because the capacity split made Ops due (2 of the newest 12 work records Ops, against a share of 1 in 4) and #1016 was the lowest-numbered ready `ops-sev:high` issue
- Did: PR #1223: ops/proposals/judge-prev-artifacts.md with `ci.diff` (a `judge-artifacts` job with no token records the verdict's upload ids as one notice on its own check run; the verdict reads it with the new `prev_artifacts.py`, checks each id against the artifacts API and downloads by id; a `legacy` by-name step only while the newest successful run predates the apply), `prev_artifacts.py` and `test-prev-artifacts.py` (221 cases, 23 hand mutants killed). Moved the pending lesson 0833-912-r56-tolerances into ops/lessons/engine.md. Filed #1224 (the gates counter never exceeds 1; ops-tier:1, Ops). Removed the leftover worktree of t/1153-file-bytes (PR #1221 merged).
- Result: rounds 1 to 4 run; round 4 clean. `ai-review` success posted on this commit, auto-merge on. Once it merges, the owner's part (apply the proposal) needs an issue with `owner-todo` (TICK §0; #1016 closes with the PR).
- Cost: about 55% of the context; review rounds 4/4; regraded 0, overturned by the next reviewer 0 (R2.1's fix was found not closed in round 3, R3.1, redesigned); deferred: none (minors R1.3, R1.4, R2.1, R2.2 fixed)
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: in ops/lessons/pending/2026-12-09-0941-1016-prev-artifacts.md
- Ignored: none
