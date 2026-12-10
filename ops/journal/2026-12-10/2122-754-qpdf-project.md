## 21:22 UTC #754 Proposal: CI's project jobs install qpdf for the m1-decrypt-probe test
- Session: worker ready #754
- Picked: i because Ops was due by the capacity split (2 of the newest 12 work records Ops), no ops-sev:high issue was ready, and #754 was the lowest-numbered ready ops-tier:1 issue
- Did: PR #1329, ops/proposals/qpdf-project-jobs.md with qpdf-project-jobs/qpdf.diff: project-linux installs qpdf (apt), project-macos (brew), the m1-decrypt-probe manifest entry lists qpdf as a tool, and test-unlock.py's two SKIP comments say hand runs only. Evidence: main run 48645410881 printed `SKIP reference cases` and `test-unlock: 47/47 passed` in both project jobs; with qpdf the script runs 235 cases, and a reference.py copy without `--object-streams=generate` passes without qpdf and fails with it. `cargo xtask protected-tests --copy` (patched ci.yml) `--test` (patched script) exited 0, every entry ok. Removed the stale worktree of t/689-routed-repeat (PR #1326 merged).
- Result: `ai-review` success posted on this commit, auto-merge on; once merged, #754 gets `owner-todo` with "ready for owner: apply ops/proposals/qpdf-project-jobs.md, test plan in Test plan" (ops/TICK.md §0)
- Cost: ~35% of context; review rounds 1/4; regraded 0, overturned by the next reviewer 0; deferred: none (R1.1 minor and R1.2 nit fixed: qpdf 11.9.0 on Ubuntu is unchecked for the 188 cases, now stated)
- Codex: skipped (no crates/ or tools/ change)
- Lesson: testing the unprotected half of a proposal by writing the patched manifest over the tracked one was refused by the session's permission classifier; the runner's `--copy`/`--test` covered all but the manifest line (pending lesson file)
- Ignored: none
