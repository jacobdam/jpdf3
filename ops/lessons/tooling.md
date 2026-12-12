# Lessons: tooling

Read by a pick whose issue's `area:` lists `tooling` in ops/areas.toml, and the picks of rules b, e and f (the brief's `Load:` list). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- The Mac mini's shell and host → no `timeout` binary; system `python3` lacks `tomllib` (use
  `/opt/homebrew/bin/python3.14 -I`); colima mounts only `$HOME`; `cargo` may be off PATH ([journal](journal/2026-11-20.md),
  [journal](journal/2026-11-25/1750-301-nightly-bench.md)); BSD grep exits 2 on `(a|)$` (accept only the exact success
  code) and BSD awk rejects a newline in `-v` (use `ENVIRON`) ([journal](journal/2026-11-22.md), PR #171); `touch -d`
  forms are GNU-only: use `TZ=UTC0 touch -t` and read each mtime back ([journal](journal/2026-11-25/1636-342-keep-open-worktrees.md),
  #366, [journal](journal/2026-11-28/0041-366-touch-portable.md)); read a signal status from a program, not zsh's `$?`
  (PR #982, [journal](journal/2026-12-06/2240-518-macos-memory.md)); resolve an engine with `shutil.which` before
  changing `cwd` (PR #870 S6.1, [journal](journal/2026-12-06/0010-861-round6.md)); APFS is case-insensitive, so add
  case-only paths with `git update-index --cacheinfo` ([journal](journal/2026-11-29/2330-564-records-fast-path.md)); a
  nested `claude -p` with a scratch `HOME` needs only `login.keychain-db` linked, and `security create-keychain` an
  absolute path ([journal](journal/2026-12-09/0053-988-sandbox-reads.md)).
- Tests that run on time or in parallel → a freshly written script's first exec on macOS can take ~2 s: warm up, use
  generous bounds and a signalled point (#75, PR #103); measure below a second, since mtimes have 1 s resolution (PR
  #127); test process-group kills only from Rust, never with a value that could become `kill -- -1`, and prove
  orderings with an event recorder (PR #133, [journal](journal/2026-11-21.md), PR #59); nextest's 300 s limit kills
  only the test's group, so also kill the child and find leftovers by pgid (PR #1283, [journal](journal/2026-12-10/0744-657-shipped-reads.md));
  a shared scratch directory races under the parallel runner: one per caller, and run the file three times
  ([journal](journal/2026-12-08/2130-592-arlington-pdf.md)).
- A guard rule proposal (recurring; guard rules are strict-lane) → shlex is not the shell: design fail-closed, allowlist
  the remainder word by word, fuzz with real bash and zsh (PR #129, [journal](journal/2026-11-21.md); PR #183,
  [journal](journal/2026-11-22.md)); list every zsh word-building step that can produce the blocked word (PR #1020,
  [journal](journal/2026-12-07/0832-320-own-pr.md)), every spelling macOS serves for a path (PR #852,
  [journal](journal/2026-12-05/1505-182-guard-dequote.md)), and each first-word reading as residual; keep a gap the
  issue doesn't name out of the PR (PR #1099, [journal](journal/2026-12-08/0330-817-case-alias.md)); a newly read event
  field set to a number or a list crashes the hook open (PR #1251, [journal](journal/2026-12-09/1905-1100-read-casefold.md)).
- The guard's timing and harness → the hook fails open on a timeout: one-pass tokenizers (PR #119), a 100 kB timing
  case per new pass (PR #965, [journal](journal/2026-12-06/1846-965-round4.md)), a length bound before the quadratic
  `check_gh_posts` (PR #1225, [journal](journal/2026-12-09/1028-1033-push-rule.md)), one `.*` per run of glob stars
  (PR #1437, [journal](journal/2026-12-11/1511-1208-grep-glob-root.md)); run harness mutants four at once with timing
  units skipped, wait on a marker, never `until ! pgrep -f` (PR #1271, [journal](journal/2026-12-10/0322-1169-guard-write-rule.md)),
  and new mutants by name (#1296, [journal](journal/2026-12-11/1703-1296-env-write.md)); driver.sh's
  `backoff=300; limit_wait=1800` line is a test cut point, and a loop test unsets every `JPDF_*` (PR #1302,
  [journal](journal/2026-12-10/1255-539-idle-backoff.md)).
- Trusting the repo, a cache or git → a tool built in a worktree sits inside the main checkout: refuse any path with an
  enclosing `.git` (PR #65), walk cargo's and rustup's config ancestors and pin env overrides (PR #171,
  [journal](journal/2026-11-22.md)), and test anything that writes under the main checkout in a fresh `git init` with
  `GIT_CEILING_DIRECTORIES` ([journal](journal/2026-11-28/0945-481-pick-log.md)); a planted git cache needs plain files
  only, allow-listed config and `-c` settings, `--git-dir`, `--no-replace-objects`, a scrubbed `GIT_*` env and `fsck`
  (PR #131, PR #62, [journal](journal/2026-11-21.md)); a record-only check requires each merge's second parent on
  origin/main (PR #1097, [journal](journal/2026-12-08/0255-631-approve-bind.md)).
- A test that passes for the wrong reason (beyond the template) → run every step inside a per-case loop (PR #506 R1.1);
  replace the exact JSON field, not a broad string (#373); pick a blocking state that fails only the step under test
  (PR #351); compute flag independence by script (PR #393); assert a counter for "didn't happen" (PR #542)
  ([journal](journal/2026-11-28/0959-500-unknown-schema.md), [journal](journal/2026-11-27/0901-373-design-window.md),
  [journal](journal/2026-11-25/1750-301-nightly-bench.md), [journal](journal/2026-11-27/1501-390-status.md),
  [journal](journal/2026-11-28/1549-87-mutants.md)); fakes run the real `--json`/`--jq`, assert exact output sets, and
  order fixtures so time, id and list order differ (audit 0005, PR #264, PR #265, PR #267, [journal](journal/2026-11-23.md));
  a cross-night filer needs an over-the-cap two-night test (PR #384, [journal](journal/2026-11-27/1405-302-nightly-issues.md));
  pin argument lists with one `assert_eq!` (PR #1278, [journal](journal/2026-12-10/0607-1275-retro-period.md)); put a
  parse-error case where only the new code reads (PR #1374, [journal](journal/2026-12-11/0610-809-area-metrics.md)).
- Changing the scheduler or a tool over GitHub state → filter live command output in a pure function and decide per
  failure skip, exit 1 or exit 2 (PR #285, [journal](journal/2026-11-23/2225-243-step11.md)); a re-added label writes no
  `labeled` event (PR #681, [journal](journal/2026-11-29/1803-667-parked-item.md)); an alarm fires once per item and
  state and doesn't count its own pick (PR #682, [journal](journal/2026-11-29/1845-680-repeat-pick.md)); grep fixtures
  for text a change gives a new meaning (PR #691, [journal](journal/2026-11-29/2008-686-routed-prs.md)), and the open
  route bodies for an owner-text transition (PR #868, [journal](journal/2026-12-05/1701-860-drop-endorsement.md)); an
  `idle` fixture needs a Planner record dated today (PR #866, [journal](journal/2026-12-05/2359-866-round6.md)); a pick
  made a list: grep every rule sentence about its lines and test the item past the cap (PR #897,
  [journal](journal/2026-12-06/0218-896-window-batch.md)).
- Corpus, nightly and fuzz tools → `io::copy` into a `Vec` doubles capacity: `try_reserve_exact(cap)` first (PR #936,
  [journal](journal/2026-12-06/0937-651-archive-rows.md)); a fix that widens a pin regenerates the committed file in the
  same commit (PR #1046, [journal](journal/2026-12-07/2042-1046-own-pr.md)); a regress rebuild (~85 min) starts in the
  background at once, its diff predicted by script ([journal](journal/2026-12-09/2316-654-fuzz-cve.md)); a cold local
  nightly regress run takes about an hour at 0.6 MB/s: use a fresh `--cache` outside git and size CI from its step
  times ([journal](journal/2026-12-10/1524-941-nightly-sample.md)); a fuzz target gets a structure template (no seeds
  run in the nightly, PR #58, [journal](journal/2026-11-21.md)) and seeds of at most 4096 bytes (PR #1352,
  [journal](journal/2026-12-11/0201-996-lzw-fuzz.md)).
- Running Linux checks from the Mac mini → `colima start`, then `docker run --rm --user 1000:1000 -v "$PWD":/src:ro -v
  $HOME/.cargo/registry:/usr/local/cargo/registry:ro -e RUSTUP_TOOLCHAIN=1.100.0 -e CARGO_TARGET_DIR=/tmp/t -e HOME=/tmp
  -w /src rust:1.100.0 cargo test --offline -p <crate>` (the local image is aarch64; uid 1000 for permission cases; no `ulimit -v` around the build)
  ([journal](journal/2026-12-08/0756-1070-repo-input.md), [journal](journal/2026-12-11/1230-1388-limits-baselines.md));
  cargo-fuzz there runs as root with the image's CARGO_HOME (about 10 min, [journal](journal/2026-12-08/1715-519-fuzz-cap.md));
  memory checks under `ulimit -v 2097152`, reference tools with timeouts, and Playwright on Linux with fetched Node and
  `dpkg-deb -x` libraries and fonts ([journal](journal/2026-11-20.md), [journal](journal/2026-11-25/1830-305-dashboard.md));
  hosted `macos-15` limits come from `gh run download <id> -n e2e-macos` of several main runs (PR #1321,
  [journal](journal/2026-12-10/1838-983-macos-baseline.md)).
- Writing tool code → a builder that drops a failing optional part also swallows a cap raised inside it: check the
  cap once after the build (PR #1176, [journal](journal/2026-12-08/1755-591-arlington-samples.md)); an xtask lint over
  Rust source starts from a bounds-checked token accessor and lists every syntax form where it reads (PR #1258,
  [journal](journal/2026-12-09/2122-1158-reader-lint.md)); a cargo fixture workspace needs `[lints] workspace = true`
  and `forbid` everywhere for the judge's policy job (PR #1290, [journal](journal/2026-12-10/1005-515-mem-lint.md)); a
  limits case sized by pages reads every object limit first (PR #847, [journal](journal/2026-12-05/1420-517-limits-peaks.md)).
