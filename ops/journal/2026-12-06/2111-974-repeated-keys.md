## 21:11 UTC #974 Repeated keys 1/3: the engine table for a repeated dictionary key
- Session: worker ready #739
- Picked: i because the capacity split chose the product queue (6 of the newest 12 work records Ops) and #739 was
  its lowest-numbered exit-path issue; rules a to h gave nothing (owner items routed or waiting, main green, PR #942
  on the owner's /hold)
- Did: sized #739 (table for every dictionary, encryption rows, the rule: over 1500 lines) and split it into #974
  (1/3), #975 (2/3) and #976 (3/3), sub-issues of #739, which lost `ready`; claimed #974. PR #977: the probe script
  crates/jpdf-cos/tests/engines/repeated_keys.py and its table (16 keys x 12 repeat shapes, qpdf 12.4.2, mutool
  1.28.6, pdfinfo 26.11.0), crates/jpdf-cos/tests/repeated_keys.rs (8 tests: each engine reads every repeat as its
  last entry alone, null included; 31 split rows pinned, each splitting as its last entry does; 91 of 128 repeat
  rows jpdf reads otherwise today, pinned for #976), specs/core/repeated-keys.md, traced in specs/TRACE.md. Moved
  ops/lessons/pending/2026-12-06-2019-969-audit.md into ops/lessons/review.md. Commented the cross-reference
  stream `/Type` rows (S1.3) onto #976.
- Result: escalated to design: the final check's second reviewer reported S5.1 (major: a clause on fill_from
  reads as if a `/Root` with no usable entry reported `SizeMissing`); PR #977 drafted, `ai-review` failure on
  this commit, `needs-design`, ledger on #974. The subagent's final check was clean; every other finding is fixed
- Cost: about 55% of context; review rounds 4/4; regraded 0, overturned by the next reviewer 0; deferred: none
  (S1.3 assigned to #976 as its finding allowed)
- Codex: ok in all 5 rounds; B/M/m/n = 0/19/2/1; unique confirmed: S1.1 (spec untraced, check-specs red),
  S1.2 (false "never split", now `SPLIT`), S1.4, S1.5, S1.6, S2.1, S2.2 (fixture and pin gaps, new rows and
  `JPDF_EXACT`), S1.8 (`identical_files_read_alike`), S2.5, S3.x, S4.x, S5.1 (spec wording); Opus-only: R1.1 to
  R1.5, R2.1, R2.2, R3.1; disputed: 0
- Lesson: Codex found fixture blind spots the Opus reviewer passed in rounds 1 to 3 (an update whose base trailer
  names the same `/Root`, `/Size` repeats with one integer value, an equivalence pin that accepts any reading no
  one-entry row gives); pending lesson file
- Ignored: none
