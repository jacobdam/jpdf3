## 06:38 UTC #1141 xref entries counted as read; /Prev 0 read as no /Prev
- Session: worker ready #1141
- Picked: rule i (capacity split, ADR 0027: 3 of the newest 12 work records are Ops, against a share of 1 in 4, so the product queue: the lowest-numbered exit-path issue); rules a to h gave nothing first (owner feed handled, main green, own PRs #1187 parked and #1218 green with auto-merge on).
- Did: claimed #1141, PR #1219 (strict lane). Item 1 (ADR 0021 point 3, row 11): a table counts each entry against `max_xref_entries` once read, so a subsection count past its entries is `BadSection` damage the rebuild opens. Item 2 (point 2, row 6): `/Prev 0` where offset 0 holds no section, or whose token past the header starts a section already read, is no `/Prev`, new kind `PrevZero` (bit 16, `Tolerances` now `u32`); a section at offset 0 not read yet is followed as on main. Fixtures and near misses in crates/jpdf-engine/tests/rebuild.rs and recovery.rs with qpdf 12.4.2, mutool 1.28.6 and pdfinfo 26.11.0 readings; unit tests in xref.rs. Raised the `xref-entries` limits baselines (the case now reads 2^21 entries before refusing, about 25.2 MB more), measured on macOS and in the `rust:1.100.0` container at 64 and 500. Moved the pending lesson 0510-1205-audit into ops/lessons/review.md. Specs: rebuild.md, recovery.md, xref.md, memory-budget.md, syntax-memory.md, tooling/limits.md.
- Result: PR #1219 with `ai-review` success posted on this commit, auto-merge on.
- Cost: ~65% of context; review rounds 4/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: unavailable: usage limit (resets 2026-12-11 22:30), round 1; not rerun in rounds 2 to 4 (same limit)
- Lesson: ops/lessons/pending/2026-12-09-0638-1141-xref-count.md
- Ignored: none
