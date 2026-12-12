# Lessons: judge-ci

Read by a pick whose issue's `area:` lists `judge-ci` in ops/areas.toml, and the picks of rules b and e (the brief's `Load:` list). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- main red → `judge-verdict` green with only `pages` failed is a real bug when `upload-pages-artifact` failed or was
  skipped ([journal](journal/2026-11-21.md), PR #63); a deploy-pages HTTP 500 with no newer push reran fine (run
  45649071740, [journal](journal/2026-11-25/1620-main-red-pages.md)); never `rerun --failed` while a newer main run is in
  progress (run 45249100863, [journal](journal/2026-11-23.md), PR #271); a rerun carries unrerun jobs as new check runs
  without annotations, so read the earliest attempt (`runs/{id}/attempts/{n}/jobs`, PR #1223, [journal](journal/2026-12-09/0941-1016-prev-artifacts.md));
  a selftest wall-clock bound failing on a docs commit is no flake until the next main run passes it: profile the
  timed call under each installed `python3` (`project-macos` runs the image's, version unprinted) (#1341,
  [journal](journal/2026-12-11/0047-1341-selftest-timing.md)); a hosted macOS limits timeout after an engine merge
  → run `cargo xtask limits --mib 64` on the mini at main and at `<merge>~1`'s `crates/` and compare each case's `ms`
  and `counted_peak` (run 48873028208 matched to 3 % while hosted cases ran 25 to 50 % slower, #1456,
  [journal](journal/2026-12-11/2114-main-red-re-resolve.md)), and one that keeps timing out with no regression behind it
  is profiled, not retried (`jpdf-cli info` on its file under `/usr/bin/time -l`, `sample <pid> 5`: `re-resolve`
  spent nearly all of its 12.8 s in the lexer's per-byte budget bookkeeping, PR #1458); a `passing test count dropped` from tests deleted on
  purpose → list them in a tagged comment and ask the owner for `/allow-test-drop N`, never filler tests (PR #1291, #520).
- Reading or mirroring judge and CI data → match the judge's Python regex semantics (`\s` crosses newlines and includes
  U+001C–U+001F) and Actions' case-folding `startsWith`/`contains` (PR #27, PR #296 R1.1), and read the writer for every
  value a field takes (`pass: None` without macOS, `workflow_dispatch` nightlies; PR #370) ([journal](journal/2026-11-20.md),
  [journal](journal/2026-11-24/0150-295-hold-skip.md), [journal](journal/2026-11-27/0106-306-judge-metrics.md)); an exit
  code comes from the job's check-run annotations, exact message only (PR #642, [journal](journal/2026-11-29/0748-638-sched-nightly.md));
  a YAML block ends at the next column-0 line, not a blank one (PR #1223 R3.1, [journal](journal/2026-12-09/0941-1016-prev-artifacts.md)).
- Changing CI jobs → a fast path that classifies a diff applies only to PRs into the default branch (PR #709,
  [journal](journal/2026-11-29/2330-564-records-fast-path.md)); `project-linux` has no token and a shallow checkout, so
  compute GitHub numbers in a session and commit them ([journal](journal/2026-11-25/1830-305-dashboard.md)); gate each
  by-name artifact download on its producing job's result, not the event (PR #1017,
  [journal](journal/2026-12-07/0714-252-judge-cache.md)).
- Proposing a judge, `supply-chain/` or protected-tests change → the `policy` job uses the base commit's pinned files,
  so the owner's change lands first and dependent code follows in a second PR (PR #444, [journal](journal/2026-11-28/0304-304-backend-selection.md);
  PR #553, [journal](journal/2026-11-28/2153-511-alloc-exception.md)); a new manifest entry's script is 100755 and the
  apply steps bump the count test and the spec paragraph (PR #707, [journal](journal/2026-11-29/2300-563-guard-reactions.md));
  a whole-file copy is rebased and its other proposals' tests rerun, with the base commit named
  ([journal](journal/2026-11-29/1719-632-alloc-rebase.md)); `ops/protected-tests/` is strict-lane but not protected
  (#717, [journal](journal/2026-11-30/0226-717-flaky-exit.md)); test with `cargo xtask protected-tests --copy
  <target>=<copy> --test <entry>=<script>` from `target/scratch/` (`chmod +x` first), never over tracked files
  ([journal](journal/2026-12-10/2122-754-qpdf-project.md)); copy `ops/judge/` with `ignore_patterns("corpus")` (PR
  #1054, [journal](journal/2026-12-07/1918-1054-first-apps.md)); stub `C.run_tool` so cases run without reference tools
  (PR #1254, [journal](journal/2026-12-09/2011-1133-unlock-answers.md)); a patched `selftest.py --e2e` fetches its own
  `sample.tsv` with `--work` under scratch ([journal](journal/2026-12-10/2048-753-probe-ids.md)).
- Proposing a ci.yml step that reads a new output of a judge script → on a pull_request run the workflow comes from
  the merge ref but the judge from the base, so the PR applying the proposal grades with the old script: give the step
  a fail-closed default for the old output, as the Verdict step's `[ -f judge/ops/judge/test_drop.py ]` guard does (PR
  #1491 R1.2); and run `cargo xtask protected-tests --copy …` (every entry, about 10 min) in the background into a
  log, reading each `xtask: protected-tests: <entry>:` line and its exit status, never through `| tail`, whose status
  hides the runner's ([journal](journal/2026-12-12/0645-1362-test-drop-scope.md)).
- Relaxing `forbid(unsafe_code)` anywhere → no text scan holds the rest of the crate (`#[path]`, renamed `include!`,
  pruned directories, lexer mistakes): a fixed crate root and `forbid` first in every other file (PR #553, #554,
  [journal](journal/2026-11-28/2153-511-alloc-exception.md)); scanning dependencies for the keyword → scan every file of
  every package, skip only what rustc's lexer surely rejects, and measure false positives on the registry cache (PR #647,
  [journal](journal/2026-11-29/0930-629-dep-scan.md)).
