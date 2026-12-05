## 03:50 UTC #26 Lexer names measured: item 1 needs no code, item 2 split to #798
- Session: worker ready #26
- Picked: rule i because #26 was the lowest-numbered ready issue in M1 with its dependency (#513) closed (no ready product issue had its dependencies closed)
- Did: re-measured item 1's premise on main 4cb9b20 (release, Apple M2): names lex at 187 MB/s (array) and 197 MB/s (dictionary), integers at 107 MB/s, against the 50 MB/s PR #24 measured. Profiled: malloc/free about 22%, the jpdf-mem meter about 22%, `next_token` 26%. A one-allocation `name()` prototype gave no gain (176 vs 187 MB/s, noise), so I wrote no code. Filed #798 (Part 2 of #26, sub-issue, M1, no `ready`, `Depends on: #583`) for item 2, the object budget: raising it is its own PR with #583's `wide` evidence (ADR 0021 Consequences, CONSTITUTION 4). Closed #26 as completed with the numbers (https://github.com/jacobdam/jpdf3/issues/26#issuecomment-7431456144).
- Result: #26 closed, #798 filed; this records PR only (no product change)
- Cost: ~25% of context; review rounds n/a; regraded 0, overturned 0; deferred: none
- Codex: skipped (no review round)
- Lesson: see ops/lessons/pending/2026-12-05-0350-26-lexer-measured.md
- Ignored: none
