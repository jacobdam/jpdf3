## 22:22 UTC #995 ADR 0039: the (a) parenthetical names a trailer's /Root
- Session: worker ready #995
- Picked: i because the capacity split chose the product queue (3 of the newest 12 work records Ops, against a share of 1 in 4), no exit-path issue was ready, and #995 was the lowest-numbered ready product issue
- Did: PR #1334: docs/adr/0039-an-exempt-tolerance-the-engines-split-on-stays-while-it-hides-nothing.md Decision point 1 (a) now reads "for a trailer's `/Root`, the same catalog object" (was "for a trailer entry, the same object"), plus an `Amended 2026-12-10 (#995, wording only)` header line; no decision changes. Moved the pending lesson 2026-12-10-2122-754-qpdf-project into ops/lessons/judge-ci.md (2048-753 left to PR #1331, which deletes it). Owner-todo check: PR #1329 (ops/proposals/qpdf-project-jobs.md) merged after the last journal entry and closed #754, so filed #1335 (sub-issue of #754, `owner-todo`) for the owner's part. Removed the stale worktree and branch of t/754-qpdf-project-jobs (PR #1329 merged).
- Result: `ai-review` success posted on this commit, auto-merge on
- Cost: ~20% of context; review rounds 1/4; regraded 0, overturned by the next reviewer 0; deferred: none (R1.1 and R1.2, both nits, fixed in 0ab42d3d: the first round's "trailer reference" wording left out the direct-dictionary `/Root` point 3 judges by the same test)
- Codex: skipped (no crates/ or tools/ change)
- Lesson: none
- Ignored: none
