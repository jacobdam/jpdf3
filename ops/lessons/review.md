# Lessons: review

Read by every session that reaches ops/tick/review.md (its `Lessons:` line). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Mutants → `cargo mutants -p X` runs only X's tests: add `--test-package` for the crates that exercise X, `--in-diff`,
  and a `TMPDIR` outside the repo (inside it the corpus tests refuse their cache and no mutant runs, audit 0003); for
  xtask, `--test-tool nextest` and a `-- -E` filter that reaches every mutated function
  ([journal](journal/2026-11-30/0120-711-noop-outcome.md)); loop over packages with arrays (zsh passes a string as one
  name: "No mutants to filter", [journal](journal/2026-11-29/0649-626-audit.md)). Run a hand mutant with `cargo nextest
  run -p <crate> --no-fail-fast` over every test binary before naming the tests it fails (PR #140, PR #1285 R1.1,
  [journal](journal/2026-12-10/0821-770-coverage-clauses.md)); sed only the first occurrence, commit before `git
  checkout <file>`, `touch` a file restored with `mv` (PR #131, PR #201, [journal](journal/2026-11-21.md),
  [journal](journal/2026-11-24/0150-295-hold-skip.md)); disable a reject check with a condition that never holds
  (PR #1303, [journal](journal/2026-12-10/1323-640-metrics.md)). A test-strength PR → run each named mutant's
  neighbours first (each character of a class, position in a chain, tuple component, sign and padding) and evaluate
  every mutant you call caught or equivalent (`0o4000 ^ 0o400` equals `|` on disjoint bits) (PR #749,
  [journal](journal/2026-12-04/1646-559-test-strength.md); PR #729, [journal](journal/2026-11-30/0609-543-boundaries.md));
  a method several call sites share is mutated at each site on its own (a call that keeps the effect but drops the
  side step, such as a take-back that releases nothing), each survivor a test (PR #1476 R1.1,
  [journal](journal/2026-12-12/0229-1239-value-eviction.md)).
- Writing a triage line's sha → copy it from `git rev-parse --short HEAD` after the push and check the push output
  named the old and new shas, never from memory: a `git reset --soft` squash misses edits after the last `git add`
  (run `git add -A` first and read `git status --short` after, PR #755 R3.1), and a commit chained with a script
  holding a `push` word is blocked whole, so nothing was committed (PR #1445); PR #836 named nonexistent commits twice
  ([journal](journal/2026-12-04/1820-569-hasher.md), [journal](journal/2026-12-05/1325-516-alloc.md),
  [journal](journal/2026-12-11/1746-1310-enter-worktree.md)).
- Before any `ai-review` post → read `gh pr checks` on the reviewed head: PR #551's missing specs/TRACE.md row kept CI
  red from round 4 to round 6 ([journal](journal/2026-11-29/0317-510-trace-ci.md)). A PR past its last check that goes
  red with no conflict may meet a main merge that changes what its new tests pin (CI tests the merge ref): read the
  failing test against `git log HEAD..origin/main` first; that fix goes to the owner (step 6)
  ([journal](journal/2026-12-05/0156-749-main-null-prev.md)).
- Running reviewers → give each subagent its own `CARGO_TARGET_DIR` (a scratch copy left stale binaries; `cargo clean
  -p <crate>`, [journal](journal/2026-11-24/0430-275-step6.md)); delete `target/scratch/codex-<PR>.json` before each
  Codex run and read it only after the completion notice (PR #870, [journal](journal/2026-12-06/0010-861-round6.md));
  a refused `codex-review.sh` is `unavailable: <the refusal>`, never rerun in another form (PR #998,
  [journal](journal/2026-12-07/0221-573-lzw.md)); keep a turn coming past 10 minutes with a background `sleep 420;
  echo tick` ([journal](journal/2026-12-10/1112-1292-audit.md)); start an audit's `cargo mutants -j 4` after its
  reviewers return (load 40 failed 2 s timing bounds, audit 0012 AC.101, [journal](journal/2026-12-09/1739-1247-audit.md)).
- Writing an audit → its security brief includes proposal scripts that decide what counts as an owner instruction or
  what leaves the machine (audit 0004's AC.1), and a Codex "cybersecurity risk" refusal is recorded as unavailable,
  never worked around ([journal](journal/2026-11-22.md)); the lane check lists every merged PR declaring `Lane: light`
  in any form, owner branches included (audit 0009 missed #956, PR #970 R1.1,
  [journal](journal/2026-12-06/2019-969-audit.md)); recount every figure with `gh issue list ... --limit 1000 --json
  number --jq length` (`--milestone Ops` for Ops) before round 1, never carried from a subagent or the last audit
  ([journal](journal/2026-12-11/0407-1360-audit.md)).
- Text changed in a fix → check a reviewer's suggested wording against the term it restates (PR #530 R4.1,
  [journal](journal/2026-11-28/1142-529-owner-feed-design.md)) and each added line's width (PR #533,
  [journal](journal/2026-11-28/1231-509-adr0019-text.md)); when rewriting a description or adding table rows, re-read
  every old sentence and count against the head (PR #740, [journal](journal/2026-12-04/1529-740-design-ruling.md);
  PR #1338 R3.1, [journal](journal/2026-12-10/2236-997-lzw-table.md)); answer an unproven claim (a type's "only
  constructor") by stating its limit or relying on module privacy, never by a source over-read (PR #1127,
  [journal](journal/2026-12-08/0756-1070-repo-input.md)).
- After round 4 → any final-check finding, a wrap nit included, escalates: defer round 4's minors and nits (drop them
  in the light lane) and post on an empty post-cap diff (PR #758 R5.1, [journal](journal/2026-12-04/1959-757-tolerance-design.md));
  change no line no finding names and regrade rather than "fix anyway" (PR #528, PR #551,
  [journal](journal/2026-11-28/2052-510-jpdf-mem.md); PR #732, [journal](journal/2026-11-30/0650-552-no-clone.md)); fix
  a false claim by narrowing it, not by a new rule (PR #540, [journal](journal/2026-11-28/1448-78-lenient-read.md)), by
  cutting the claim, never by a negative one ("no test does X": grep the tests for the operation and the refusal it
  names first; PR #1458 S4.1, R5.1, [journal](journal/2026-12-11/2218-1456-string-lex.md));
  rewrap and `awk 'length>100'` each touched paragraph (PR #895, [journal](journal/2026-12-06/0125-892-count-no-libtest.md));
  run one mutant per near-miss assertion of a post-cap test (PR #866, [journal](journal/2026-12-05/1922-866-ratchet.md));
  a regrade the two reviewers split on counts as rejected (PR #882, [journal](journal/2026-12-05/2007-579-std-handler.md)).
