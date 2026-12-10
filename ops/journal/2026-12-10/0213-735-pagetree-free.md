## 02:13 UTC #735 Page tree: test indirect references to a free entry and another generation
- Session: worker ready #735
- Picked: i because the capacity split chose the product queue (3 of the newest 12 work records are Ops), no exit-path issue is ready, and #735 is the lowest-numbered ready product issue
- Did: claimed #735, opened PR #1267: `indirect_page_tree_references_to_free_or_other_generation_are_null` in crates/jpdf-engine/tests/open.rs covers the root's indirect `/Kids`, a kid's indirect `/Type` (with and without `/Kids`) and an untyped kid's indirect `/Kids`. Each row runs an in-use `4 0 R` near miss, `4 1 R` against generation 0, and a free entry (generation 1) with both references. Each row expects no rebuild and checks that every entry point agrees. specs/cli/jpdf-cli.md now names the generation mismatch. A hand mutant that leaves the entry in use fails the free rows. Removed the merged worktree of t/1264-retro (the brief's note).
- Result: `ai-review` success posted on this commit, auto-merge on. Local: clippy clean, `cargo nextest run --workspace` 1583/1583 passed.
- Cost: about 30% of context; review rounds 2/4 (R1: 1 minor, 2 nits, all fixed; R2 clean); regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: unavailable: Codex usage limit (until 2026-12-11) in round 1, not rerun in round 2; B/M/m/n = 0/0/0/0
- Lesson: none
- Ignored: none
