## 08:01 UTC #1153 FileBytes, the chunked file store with NeedData and supply checks
- Session: worker ready #1153
- Picked: rule i (capacity split, ADR 0027: 3 of the newest 12 work records are Ops, against a share of 1 in 4, so the product queue: the lowest-numbered exit-path issue); rules a to h gave nothing first (no unhandled owner item, main green, own PRs #1220 green with auto-merge on and #1187 parked for the owner).
- Did: claimed #1153, PR #1221 (strict lane). ADR 0045 task 1: `FileBytes` in crates/jpdf-syntax/src/file_bytes.rs (declared length against `max_file_size`, 64 KiB chunks, `supply` checking index before any offset, exact length, then `NoProgress`, copies charged through `jpdf-mem`; `read` giving `None` outside the length, `NeedData(ChunkSet)` with the range's missing chunks only, a borrowed chunk or a charged copy), `SyntaxError::NeedData`, the engine arm mapping it to `Unsupported` until #1159. Spec specs/core/file-bytes.md, TRACE R2 row. Moved the pending lesson 0638-1141 into ops/lessons/engine.md (0601-910 left to PR #1220, which deletes it). Removed the merged #1141 worktree.
- Result: PR #1221 with `ai-review` success posted on this commit, auto-merge on.
- Cost: ~45% of context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: #1158 (R1.4, a note for the lint task)
- Codex: unavailable: usage limit (resets 2026-12-11 22:30), rounds 1 and 2; B/M/m/n = 0/0/0/0
- Lesson: none
- Ignored: none
