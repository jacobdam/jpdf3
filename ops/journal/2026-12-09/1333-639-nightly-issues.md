## 13:33 UTC #639 Nightly issues: reproducible fuzz-crash lines, the CI input note, unstarted runs not filed
- Session: worker ready #639
- Picked: rule i (capacity split, ADR 0027: 3 of the newest 12 work records are Ops, against a share of 1 in 4, so the product queue: no exit-path issue is ready, so the lowest-numbered product issue)
- Did: PR #1232 (audit 0007 AC.104, AC.105, AC.109, AC.110, AC.116). `fuzz::fuzz_repro_args` shares `run_args` with `fuzz_run_args`, and the named-artifact Reproduce line is now the pass's command on the one input (pinned nightly, `--debug-assertions`, both per-input limits) with a caveat for replay-only inputs; both fuzz details say a CI run keeps no input (the issue's second option, no protected change); `never_started` is the one predicate behind `unstarted` and the `regress:` filter, so a run that never started is no longer filed; the regression test gains `ok` to `not_run`; the bench line names `cargo xtask nightly --fuzz-seconds 0` with its cost and the wrapper on Linux only. specs/tooling/nightly.md item 16 and Tests, specs/tooling/fuzz.md Tests. Removed the merged worktree of #1154.
- Result: the audit's AC.110 mutant and four hand mutants of the new filter each fail one named test; workspace nextest 1518/1518 locally. Round 1: four findings (2 minor, 2 nit), all fixed as wording; round 2 (delta, run although round 1 changed wording only): two (1 minor, 1 nit), fixed as wording, no round 3. `ai-review` success posted on this commit, auto-merge on.
- Cost: ~30% of context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (the PR touches neither `crates/` nor `tools/`)
- Lesson: none
- Ignored: none
