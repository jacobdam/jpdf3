## 14:47 UTC #425 ADR 0014 task 3: ci linux runs the protected-tests Linux entries
- Session: worker ready #425
- Picked: rule i because #425 became the lowest-numbered ready issue in M1 with its dependencies closed once PR #662 (#424) merged at 14:49Z; `cargo xtask status` minutes earlier had named #480. The work mix is below 70% and no ready product issue had its dependencies closed. Rules a–h didn't apply: no owner instruction after the feed's floor, main's ci run in progress on #662's merge, own open PRs #659 (design, owner-todo) and #660 (owner-todo) are skipped.
- Did: removed the merged t/424-protected-tests worktree (scheduler note). `ci linux` was already on xtask/src/steps.rs since #369 (PR #430), so the PR adds its sixth step, `protected-tests` (`protected_tests::run_for` with `Platform::Linux` whatever the host), with fake-order, exit-mapping and real-adapter tests (a host-platform hand mutant fails the adapter test on the mini), the extended last-lines assertion in xtask/tests/check_specs.rs, and specs/tooling/ci-linux.md, specs/tooling/protected-tests.md and P5 updates. Showed the step red in CI with a temporary hand-break of hold-automerge (run 46275683774: `hold-automerge: exit 1`), then reverted it; run 46275975989 on the revert shows `hold-automerge: ok` and every check green. PR #664.
- Result: `ai-review` success posted on this commit, auto-merge on.
- Cost: about 35% of context; review rounds 1/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no crates/ or tools/ path)
- Lesson: none
- Ignored: none
