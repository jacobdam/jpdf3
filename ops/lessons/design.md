# Lessons: design

Read by Design: technical and Design: product sessions (the `Lessons:` line of both design files). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- A design or ADR that states facts about tools, targets or behavior → check each against the real thing before
  round 1. Recording a batch of tool runs in an ADR (admission, benchmarks): name the exact version and flags of each
  run and why it was chosen; a one-phrase rule ("the newest audited version", "the newest of the previous line") was
  false for some items and drew a major in rounds 1 and 2 of PR #444. Check each named version against the registry's
  version list ([journal](journal/2026-11-28/0304-304-backend-selection.md)). A lint or gate scope ("the library code
  of every crate"): check it against the real cargo targets and features: `--lib` skips a bin-only crate,
  `--no-deps` is needed to exclude a path dependency, and a `cfg(feature)` gate on a module drops that crate's own
  tests unless it is `cfg(any(test, feature))` (PR #465 R1.2, R1.8, R2.1;
  [journal](journal/2026-11-28/0617-236-memory-adr.md)). A behavior change stated as "only for case X" that comes
  from removing a fold: check every input that reached the old printing or exit path, not only the one the ADR names
  ([journal](journal/2026-11-27/1338-360-steps.md), PR #382 R1.1).
- A design ADR whose task needs a corrected spec sentence → don't quote the new wording in the ADR; name the finding and the invariant the task's text must meet, and leave the sentence (and its fixture) to the task: PR #659's quoted "Not seen" clause drew a major in rounds 2 to 5, each fix restating another check's condition, and the final check sent the ADR to the owner ([journal](journal/2026-11-29/1206-656-design.md)). Writing a design final check's brief (ops/tick/design-technical.md output 3) when the diff since the last reviewed commit, without record commits, is empty → say so and don't ask the reviewer to read a journal commit: PR #660's check read one, found two false lines in the earlier session's journal, and since any final-check finding goes to the owner, one nit's ruling became an owner question ([journal](journal/2026-11-29/1355-660-design.md)).
- An ADR task estimate that counts a new xtask check or report by its prose (ADR 0028 task 2: 1,100 to 1,300 non-move lines) → count each Rust module as code × 2 plus its spec section, as ops/TICK.md §0 sizes a tool, before writing the Tasks table: task 2 reached 1,470 lines before its last part and 2,069 in all, and needed an owner ruling mid-PR (PR #828, [journal](journal/2026-12-05/1123-824-lessons.md)).
- Designing a gate that "lets the compiler decide" (a flag or variable on the judged clippy/rustc run) → before round 1, list every channel that reaches the compiler process and check each against the claim: command-line flags and `CLIPPY_ARGS`, env vars a first-party build script can set (`cargo::rustc-env`), clippy configuration files found by walking up from each crate (`.clippy.toml` before `clippy.toml`), `cfg(clippy)`, code that runs inside the build (build scripts, proc macros), and every spelling of a target as `cargo metadata` resolves it (kind versus `crate_types`). PR #795 found one channel per round (R1.1, R2.1, R2.2, R3.1, R4.1, R5.1) and the final check escalated it ([journal](journal/2026-12-05/0233-793-rust-scan-design.md)).
- A design PR that adds a principle at the end of docs/PRINCIPLES.md → main's next appended principle conflicts it, and a resolution after the design final check is not record-only, so ops/tick/review.md step 6 parks it for the owner; PR #795 conflicted twice on its P15, once before its final check and once inside its 24-hour window. Before the final check, merge origin/main once more and number the principle after main's newest ([journal](journal/2026-12-05/1212-795-merge-main.md)).
