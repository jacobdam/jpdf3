## 20:36 UTC run 47905113879 main red: macOS runner not acquired, rerun
- Session: worker main-red run 47905113879
- Picked: b because the `ci` push run 47905113879 on main (fcaa34f, PR #1054) failed.
- Did: read the run: every job passed (`judge-verdict` and `judge-verdict (full)` too) except
  `project-macos`, which was cancelled at 20:09:57Z after 15 minutes with no runner assigned
  (`runner_name` empty, 0 steps, label `macos-15`), so the hosted macOS runner was never acquired:
  an infra failure. Ran `gh run rerun --failed 47905113879`; no code changed.
- Result: rerun in progress when this record was written. The previous three push runs on main
  (04577e8, 5ca330d, 16b2f47) were green, so this is the first main-red session on this run.
- Cost: about 15% of context; review rounds n/a; regraded 0, overturned 0; deferred: none
- Codex: skipped (no review)
- Lesson: none
- Ignored: none
