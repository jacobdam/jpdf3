## 06:42 UTC #765 syntax-memory spec item 5: a retry can overlap a span recorded before its refused attempt
- Session: worker ready #765
- Picked: i because the capacity split put the product queue first (3 of the newest 12 work records Ops, against a share of 1 in 4), no exit-path issue was ready, and #765 was the lowest-numbered ready product issue.
- Did: removed the merged t/328-lane-metrics worktree (brief Notes). PR #1279: specs/core/syntax-memory.md item 5's post-parse overlap clause now says "a later span recorded by then (since the refused attempt, or before it when that attempt was refused before its own post-parse overlap check)"; the pre-parse sentence keeps "since" (the refused attempt passed that check). New test `mem_tests::a_retry_overlaps_a_span_recorded_before_its_refused_attempt` (the issue's example), listed in the spec's Tests. Pending lesson files left alone: open PRs #1258, #1278 and #1187 already move them.
- Result: round 1 approved with R1.1 (minor, test missing from the spec's Tests list) and R1.2 (nit, pin the read count), both fixed in 456f86c7; round 2 (delta, the fix added a test assertion) clean. `ai-review` success posted on this commit, auto-merge on. Local: clippy workspace clean, workspace nextest 1588/1588 at cb565e35, jpdf-syntax 264/264 and check-specs ok at 456f86c7; hand mutant (post-parse `check_no_overlap` in `parse_at` removed) fails the new test.
- Cost: about 25% of context; review rounds 2/4; regraded 0, overturned 0; deferred: none.
- Codex: unavailable: usage limit until 2026-12-11.
- Lesson: none.
- Ignored: none.
