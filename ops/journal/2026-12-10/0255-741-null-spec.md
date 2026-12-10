## 02:55 UTC #741 specs/cli/jpdf-cli.md: rewrap the null-entry lines; the all-null mutant in #558's self-check
- Session: worker ready #741
- Picked: i because the capacity split chose the product queue (3 of the newest 12 work records Ops, against a share of 1 in 4), no exit-path issue was ready, and #741 was the lowest-numbered ready product issue (its `Depends on: #558` closed).
- Did: PR #1269, spec text only. R5.1: rewrapped the over-wide lines of the **A null value is no entry** paragraph (since #740 the over-wide ones were the update-trailer sentences of #861, #869 and #976; word-for-word unchanged, the reviewer checked with `--word-diff`). R5.2: the #558 self-check lists round 3's rule (cc49b4b: `None` when every entry is null) as a mutant; a hand mutant at c48b21b5 (#740's merge, scratch worktree) failed `get_reads_a_null_value_as_no_entry` and `null_trailer_values_are_no_entry`, 2 of 129. Since #976 makes that answer the rule again, the paragraph also lists its opposite (the null answered for an all-null duplicate): a hand mutant of `Dict::lookup` failed 6 of 345 jpdf-syntax and jpdf-engine tests, each named. No pending lessons to move: open PRs #1268 and #1258 already delete all four files.
- Result: round 1 no findings (lane strict accepted); `ai-review` success posted on this commit, auto-merge on. Local: `cargo xtask check-specs` ok; no code changed, so no clippy or full nextest run.
- Cost: about 20% of context; review rounds 1/4; regraded 0, overturned 0; deferred: none.
- Codex: skipped (the diff touches only specs/, not crates/ or tools/).
- Lesson: none (the round 1 comment header named a wrong sha; a correction comment follows it on the PR).
- Ignored: none.
