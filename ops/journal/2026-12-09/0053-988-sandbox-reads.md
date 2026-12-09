## 00:53 UTC #988 Proposal sandbox-reads: measured read isolation for driver sessions
- Session: worker ready #988
- Picked: i because the capacity split made Ops due (2 of the newest 12 work records are Ops) and #988 is the lowest-numbered `ops-sev:high` ready issue
- Did: PR #1191: `ops/proposals/sandbox-reads.md` plus the harness and every run's output in `ops/proposals/sandbox-reads/`. Ten nested `claude -p` runs (A–J) with a scratch HOME and a scratch repository holding canaries. Verdict: the sandbox can't be on yet. It denies every file-system read ADR 0038 clause 4 leaves to isolation, and with `~/Library/Keychains` denied it also stops keychain reads. It breaks `git worktree add` (EnterWorktree works), gh run by another program or in a pipe (so the scheduler fails), Swift/Xcode builds and, inferred, git over SSH. It can't close the git object store while the manifest is tracked. §6 lists the owner's decisions (gh option a/b/c, the manifest out of the clone) and the agent steps that follow them.
- Result: 3 review rounds, every finding fixed; `ai-review` success posted on this commit, auto-merge on. Once it merges, #988 gets `owner-todo` (TICK §0: a proposal file for the owner).
- Cost: about 75% of the context; review rounds 3/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: see `ops/lessons/pending/2026-12-09-0053-988-sandbox-reads.md`. Also, the nested session warned that the operator's Claude sign-in ends between 2026-12-12 and 2026-12-15 (`claude auth login` or `claude setup-token` before then), which the driver depends on.
- Ignored: none
