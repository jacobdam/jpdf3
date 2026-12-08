## 02:24 UTC #630 Owner commands: one reader, the first word in any case, exactly
- Session: worker ready #630
- Picked: rule i because the capacity split made Ops due (2 of the newest 12 work records are Ops, against a share of 1 in 4), and #630 is the lowest-numbered `ops-sev:high` issue in the Ops queue.
- Did: PR #1095. `owner_command` in xtask/src/next_session.rs is now the one reader of `/hold`, `/release` and `/approve` (first word, any ASCII case, exact; ends at ASCII whitespace or the end), used by the hold rule, the window restart and approvals; tests for `/Hold`, `/HOLD`, `/release-notes`, `/holdx`, `/hold,`, U+000B and NBSP, each against a held PR too; spec step 3 updated. The protected workflow half is ops/proposals/owner-command-word.md with its `.diff` and a replacement hold-automerge harness (27 cases: 0 failures on the proposed workflow on macOS bash 3.2 and Linux bash 5.2 in a debian:trixie container, 16 on main's; `cargo xtask protected-tests --copy` all ok; 5 workflow mutants and 5 Rust mutants killed). Moved the three pending lessons of 2026-12-08. Removed the merged worktrees of t/1024-design-escalation and t/975-repeated-keys-encrypt.
- Result: `ai-review` success posted on this commit, auto-merge on. After the merge, #630 closes and the owner's part (apply the proposal) needs a new `owner-todo` issue (ops/TICK.md §0; §1's check catches it).
- Cost: about 45% of context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: none new (the json_str helper note is in the PR: the test helpers' `{:?}` writes control characters in a form JSON lacks).
- Ignored: none
