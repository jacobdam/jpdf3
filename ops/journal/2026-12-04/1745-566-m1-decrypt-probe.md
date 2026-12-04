## 17:45 UTC #566 Proposal: score M1's decryption without a renderer
- Session: worker ready #566
- Picked: rule i because the work mix is below 70% and no ready product issue in M1 has its dependencies closed, so the lowest-numbered ready issue
- Did: PR #752: ops/proposals/m1-decrypt-probe.md with options A (recommended: a judge probe kind `unlock`, `jpdf-cli info --password` on multi-page smoke files qpdf encrypts R2 to R6 with `--object-streams=generate`; `smoke_probe_unlock` replaces `smoke_probe_decrypt` in `[M1]`, which moves to `[M2]`), B (move the handler to M2) and C (move the probe only); `unlock.diff` (57 added lines in six protected judge files, `git apply --check` clean on 8b91daf) and `test-unlock.py` (70/70 on patched copies, 31/45 on main's; 13 hand mutants caught). Ran the judge selftest `--e2e` on CI's 60-file sample (PASS on patched and main copies) and the test with Ubuntu 24.04's qpdf 11.9.0 in a container. Found qpdf's default encryption leaves `/Count` plaintext, hence the object-stream flag and a `/Count` guard; restricted inputs to 2+ pages (40 of 46 sample files have one page). Filed #753 (R1.8) and #754 (R1.2) in Ops.
- Result: `ai-review` success posted on this commit, auto-merge on. Once it merges, #566 closes: its owner part (apply the diff with a signed commit) needs `owner-todo` on #566 reopened or a new issue, per ops/TICK.md §0.
- Cost: about 55% of the context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: #753, #754
- Codex: skipped (no `crates/` or `tools/` path)
- Lesson: none new (the guard blocked a reviewer brief naming the sealed manifest, a trigger TICK §4 already lists; write such text with Write and refer to "the sealed corpus")
- Ignored: none
