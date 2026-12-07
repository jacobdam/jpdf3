## 22:20 UTC run 47913552160 main red: macOS runner not acquired again, rerun
- Session: worker main-red run 47913552160
- Picked: b because the `ci` push run 47913552160 on main (c5c599a, records PR #1062) failed.
- Did: read the run: every job passed (`judge-verdict` and `judge-verdict (full)` too) except
  `project-macos`, which was cancelled at 21:00:11Z after 15 minutes with no runner assigned
  (`runner_name` empty, 0 steps, label `macos-15`), so the hosted macOS runner was never acquired:
  an infra failure, the same as run 47905113879 two hours earlier (whose rerun, attempt 2,
  succeeded). Ran `gh run rerun --failed 47913552160`; no code changed.
- Result: rerun in progress when this record was written. Second main-red session in a row, each
  on a different run and each an infra rerun; no code culprit, so rule b's revert doesn't apply.
- Cost: about 15% of context; review rounds n/a; regraded 0, overturned 0; deferred: none
- Codex: skipped (no review)
- Lesson: none
- Ignored: none
