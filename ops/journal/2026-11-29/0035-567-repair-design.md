## 00:35 UTC #567 Design: lenient reading and repair in the syntax layer (ADR 0021, P11)
- Session: design-technical design-issue #567
- Picked: step 6 (Design: technical, ops/TICK.md §8) because #567 is a `ready` design issue the Planner filed at 00:14Z (design ahead for M1, and the jpdf-syntax/jpdf-cos issue group)
- Did: output 2: PR #584 with docs/adr/0021-lenient-reading-and-repair.md and docs/PRINCIPLES.md P11. Two kinds of leniency (a listed tolerance, or one rebuild scan that replaces the whole view); triggers are a `Malformed` chain read or an entry the open uses; limits and unsupported features are final; only existing limits; a `Recovery` report; requirements on M5 writers, redaction and M9 verification. Evidence: 11 generated damaged files run through qpdf 12.4.2, mutool 1.28.6 and poppler 26.11.0 as external programs. Tasks (filed when the window ends): the Recovery report with specs/core/recovery.md, and rebuild cases in `cargo xtask limits`; #577 then gets task 1 on its `Depends on:` line. Removed the merged Planner worktree `t/planner-20261129` (scheduler note).
- Result: `ai-review` success posted on this commit; PR marked ready; `owner-todo` on #567 for the 24-hour design window; no auto-merge (the `design-window` pick enables it)
- Cost: about 45% of the context; review rounds 3/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` path)
- Lesson: see ops/lessons/pending/2026-11-29-0035-567-repair-design.md
- Ignored: none
