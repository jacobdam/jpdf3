## 06:09 UTC #543 Test strength: at-limit tests for the audit 0002–0004 boundary items (PR #729)
- Session: worker ready #543
- Picked: rule i because #543 was the lowest-numbered ready issue in M1 with no open dependency (work mix below 70%, no ready product issue).
- Did: PR #729 (tests only). At-limit tests: `tools/arlington` `load_verified` (fetch.rs:300/328) and `read_pinned_blob` (:373), `xtask/src/specs.rs` `read_text` (1 MiB). Default-cap tests: `jpdf-syntax` xref retained cache at exactly 128 MiB / one over, and `jpdf-traits` `decode_limits` per-stream output cap at 128 MiB. Already covered on main, with evidence in the PR: the arlington notice-name check and fsio `OPEN_FLAGS` on Linux (its `^` mutant is equivalent). Each new test was checked against hand mutants (8 caught). Filed #730 (fetch.rs:328 has no reachable one-past case, S1.1 regraded minor).
- Result: `ai-review` success posted on this commit, auto-merge on; 917 workspace tests pass, clippy clean.
- Cost: about 45% of the context; review rounds 3/4; regraded 1 (S1.1), overturned by the next reviewer 0; deferred: #730
- Codex: ok in rounds 1–3; B/M/m/n = 0/8/1/0; unique confirmed: S1.3 (equivalent `^` mutant, description fixed), S1.4 and S1.5 (default-cap tests added), S1.2, S1.6, S2.1, S2.2 (false statements in comments and the description, fixed), S1.7 (full-content check); Opus-only: R1.2; disputed: 0
- Lesson: a test-strength PR's "already covered" and "every limit" claims drew most of the findings; see ops/lessons/pending/2026-11-30-0609-543-boundaries.md
- Ignored: none
