## 08:22 UTC main red: `reference` job apt fetch failure (run 46241669810)
- Session: worker main-red run 46241669810
- Picked: rule b because main's `ci` push run 46241669810 (d96f6c5, ADR 0022 #585) failed
- Did: read `gh run view 46241669810 --log-failed`: the `reference` job's "Install reference tools" step failed with
  `E: Failed to fetch https://security.ubuntu.com/ubuntu/pool/universe/m/mupdf/mupdf-tools_1.23.10%2bds1-1build3_amd64.deb
  Connection failed`, exit 100; `judge-verdict` failed only because `reference` did (`untrusted` skipped after it).
  Infra, so no code change: `gh run rerun --failed 46241669810` (attempt 2 in progress at 08:25 UTC). No newer main `ci`
  run was queued. The four previous main `ci` runs were green, so no judge alarm. Removed the merged worktrees
  `t/568-crypt-design` (#585) and `t/626-audit-0007` (#627) named in the brief's notes.
- Result: rerun started (attempt 2 of run 46241669810), result not known when this record was written; records PR only
- Cost: ~10% of context; review rounds n/a; regraded 0, overturned 0; deferred: none
- Codex: skipped (no review)
- Lesson: none
- Ignored: none
