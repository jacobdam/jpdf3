## 07:15 UTC #807 ADR 0027 task 4: next-session's capacity split, work records, two queues and rule d's ops terms
- Session: none (the owner's interactive session; ADR 0027 task 4, #807, worked with the loop halted)
- Picked: ADR 0027's Bootstrap order; written in parallel with #806 (task 3) and merged after it.
- Did: `cargo xtask next-session`: work records (ADR 0027 clause 2: `worker`/`qc` records naming an issue or PR by `#N` or an owner-comment URL, owner sessions included, `design-window` left out; a PR counts as its first `Closes` issue; classed by the issue's `area:` kind, closed issues included); the split from the new `[capacity]` table in `ops/areas.toml` (3, 1, 12); step 10's override, product queue (`exit-path` first) and Ops queue (`ops-sev:high`, tier 1, tier 2), each falling back to the other; a `Notes:` line for ready issues in neither queue; rule d's ops terms (`ops-sev:critical`, ungraded); the work mix over the newest 20 work records; the pick log's sixth field on step 10 picks only. `all-issues.json` gains `labels`; `pr-files.json` retired. `issue_lint::parse_config` reads and checks `[capacity]`. specs/tooling/next-session.md and specs/tooling/issue-lint.md updated; the work-mix and step 10 tests rewritten for ADR 0027, with new split, queue, override and rule d tests.
- Result: strict-lane PR (the scheduler's order, rule d, `ops/areas.toml`); `cargo test -p xtask` and clippy clean locally. Rounds 1 and 2 (9 findings, 6 of them majors: test gaps shown by mutants, all fixed; then one nit, fixed); `ai-review` success on the record commit; merges after #818 (#806).
- Cost: about 18% of context; review rounds 2/4; regraded 0, overturned 0; deferred: none
- Codex: skipped (no crates/ or tools/ path)
- Lesson: none new
- Ignored: none
