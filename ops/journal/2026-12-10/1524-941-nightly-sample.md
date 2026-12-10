## 15:24 UTC #941 Corpus tiers 2/2 part 3/5, 3/3: the nightly runs a fixed part of regress
- Session: worker ready #941
- Picked: i because the capacity split chose the product queue (3 of the newest 12 work records Ops, against a share of 1 in 4), no exit-path issue was ready, and #941 was the lowest-numbered ready product issue (its `Depends on: #1072` is closed and the archive rows are on main)
- Did: PR #1315: `cargo xtask nightly` takes every git row and the archive rows whose blob id is divisible by 7 (`ARCHIVE_DIVISOR`; Horner's rule mod 7 over the 40 hex digits, checked arithmetic), `--limit` counts the selected rows, and `--all-regress` takes the whole tier for #583's weekly run. On the committed manifest that is 5337 git rows plus 2069 of 15 340 archive rows. Spec items 1, 3, Performance and Tests; specs/tooling/corpus.md and ADR 0023's note updated. Measured: a cold local run fetched 7406/7406 rows (0 failed, 0 integrity) in about 62 min at about 0.6 MB/s, and the runs took 41 s (0 crash, 0 timeout). The CI estimate is at most about 16 min more than the 2026-12-09 night's 27-minute job, so the divisor stays 7. Also closed #1230 and removed its owner-todo: PR #1304 applied the proposal and the `agent-branches` ruleset is active. Removed the merged #1313's worktree. The pending lessons on main are left to PR #1258, which deletes both.
- Result: round 1 (strict lane): 1 minor and 1 nit, both wording, fixed in 8a740a35; no round 2 (wording only); `ai-review` success posted on this commit, auto-merge on.
- Cost: about 30% of the context; review rounds 1/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: see ops/lessons/pending/2026-12-10-1524-941-nightly-sample.md
- Ignored: none
