## 07:35 UTC #808 ADR 0027 task 5: issue-lint checks ADR 0027's labels and the [capacity] table
- Session: none (the owner's interactive session; ADR 0027 task 5, #808, worked with the loop halted)
- Picked: ADR 0027's Bootstrap order; built on #807's branch (it reads #807's `[capacity]` parser), then moved onto main after #814 merged.
- Did: `cargo xtask issue-lint` reads each open issue's milestone and the open milestones (a new live `gh api` call; `milestones.json` under `--from`) and reports, label names matched exactly: both `security` and `ops-security`; both `sev:*` and `ops-sev:*`; `ops-security` without exactly one `ops-sev:*`; an `ops-sev:*` without `ops-security`; an `Ops` issue without exactly one of the four `Ops` labels; `exit-path` outside the current milestone or on a process-area issue; a missing `[capacity]` table. specs/tooling/issue-lint.md and the tests updated. Run live on 2026-12-05 after #806's pass: `issue-lint: 180 open issues, no problems`; again on the rebased branch, `178 open issues, no problems`.
- Result: strict-lane PR (`ops/areas.toml`'s checks and the security labels' rules, ADR 0012 §1).
- Cost: about 9% of context; review rounds 2/4 (round 1: four test and reading gaps and a milestone page cut-off, fixed; next-session's same page gap filed as #820; round 2: clean with one doc-comment minor, fixed); regraded 0, overturned 0; deferred: none
- Codex: skipped (no crates/ or tools/ path)
- Lesson: none new
- Ignored: none
