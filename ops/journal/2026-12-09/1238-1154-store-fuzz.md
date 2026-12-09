## 12:38 UTC #1154 Fuzz target on the FileBytes store alone (ADR 0045 task 2)
- Session: worker ready #1154
- Picked: rule i (capacity split, ADR 0027: 3 of the newest 12 work records are Ops, so the product queue: the lowest-numbered exit-path issue)
- Did: PR #1229. A sixth fuzz target, `syntax_file_bytes`, checks every `FileBytes` answer against a model of the store; the `store_from_fuzz_bytes` template, `store_byte` and eight seeds in `tools/jpdf-testgen/src/store.rs` with their tests; the xtask seed list; the nightly default fuzz time 720 to 600 s (six targets would push the budget test to 213 > 210 min); specs/tooling/fuzz.md, nightly.md and core/file-bytes.md; fuzz/README.md's rule now names the targets that assert. Moved the pending lesson 2026-12-09-1028-1033-push-rule.md into ops/lessons/tooling.md (2026-12-09-0941-1016 is left to PR #1227, which deletes it). Orientation: PR #1225 merged with `Closes #1033`, so filed #1228 (part 2 of #1033, `owner-todo`, `ready for owner: apply ops/proposals/guard-push-delete.md`). Removed the merged worktree of #1033.
- Result: five hand mutants of the store each made the target panic on the seeds alone; 60 s local run, 76 441 inputs, no crash. Round 1 approved with one minor and four nits, all fixed as wording (R1.1 stated as the target's limits in specs/core/file-bytes.md). `ai-review` success posted on this commit, auto-merge on. 732 added lines, records included.
- Cost: ~35% of context; review rounds 1/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: unavailable: codex exit 1, the Codex account hit its usage limit (until 2026-12-11)
- Lesson: none
- Ignored: none
