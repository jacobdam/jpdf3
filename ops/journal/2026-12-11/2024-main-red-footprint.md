## 20:24 UTC main red run 48861204758: macOS limits footprint outlier, rerun green
- Session: worker main-red run 48861204758
- Picked: b because main's nightly ci run 48861204758 (e8ab20d6, journal only on 1c5437a0) failed: `project-macos` stopped in `cargo xtask ci macos` with exit 4, the limits case `many-small` `over_footprint` (footprint 449121664 against the macos-15 baseline 337531691, counted peak 301867877 equal to the passing runs'), and `judge-verdict (full)` and `judge-verdict` failed after it
- Did: read the failed log and the `e2e-macos` artifacts of main's earlier push runs on the same runner image (macos-15-arm64 20261207.0585.1): `many-small` measured 316459584 to 326011456 there with the same code and counted peak, so the failing reading was a measurement outlier, not a regression. `gh run rerun --failed 48861204758` (attempt 2): `project-macos` passed (`many-small` footprint 325290496) and the whole run concluded success. Filed #1452 (`flaky`, area:tooling, M1) with the six readings and options; it relates to #1393 (the macos-15 footprint entries are still estimates). Removed the worktrees the brief listed (t/1238-objstm-read-key, t/main-red-48844895987-r3, t/main-red-48859672618; their lock holders' processes were gone). No code change, no revert (no culprit merge), no judge alarm (the judge itself didn't fail for infra)
- Result: run 48861204758 attempt 2 success; records PR opened for this entry
- Cost: about 10% of context; review rounds n/a (records only); regraded 0, overturned 0; deferred: none
- Codex: skipped (records only)
- Lesson: none (ops/lessons/tooling.md already says hosted footprints move between runs; this run moved 38 %, which #1452 records)
- Ignored: none
