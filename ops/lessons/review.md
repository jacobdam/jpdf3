# Lessons: review

Read by every session that reaches ops/tick/review.md (its `Lessons:` line). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Mutation testing → `cargo mutants -p X` runs only X's own tests, so cross-crate coverage looks missing; add
  `--test-package` for the crates that exercise X (the whole workspace is too slow because of the bench tests).
  Use `--in-diff <range diff>`, set `TMPDIR` (it is unset) to the session scratchpad **outside the repo**: under
  `target/scratch/` the jpdf-corpus tests refuse a cache inside the git tree and the baseline fails, so no mutant runs
  (audit 0003). For jpdf-traits (about 26 s per mutant) narrow it with `-f` to the non-suite files. Checking by hand
  that a test kills a mutant → `cargo nextest run --no-fail-fast` (fail-fast may never run the targeted test, PR #140).
  Hand mutants with sed: if the mutated literal also appears in the expected value, sed rewrites both, so replace only
  the first occurrence and check which line changed (PR #131); undoing with `git checkout <file>` drops your
  uncommitted edits (commit first, PR #201); a file restored with `mv` keeps its old mtime, so `touch` it before any
  live run ([journal](journal/2026-11-21.md), audits 0001–0003, [journal](journal/2026-11-24/0150-295-hold-skip.md)).
  Looping `cargo mutants -p $set` over strings like `"jpdf-syntax --test-package jpdf-engine"` → zsh passes the
  string as one package name and the run reports "No mutants to filter" with exit 0; use arrays or separate commands
  and check that each package printed "mutants tested" ([journal](journal/2026-11-29/0649-626-audit.md)).
  `cargo mutants -p xtask` → its baseline fails in the copied tree (`admit::tests::has_git_sees_dirs_and_worktree_files`
  expects no git there), so no mutant runs; pass `--test-tool nextest` and a filter after `--`
  (`-- -E 'test(outcome) | test(repeat)'`) so only the tests of the changed code run, and check the filter reaches
  every mutated function (a narrow one reports its mutants missed) ([journal](journal/2026-11-30/0120-711-noop-outcome.md)).
- Squashing unpushed fix commits with `git reset --soft <sha>` → edits made after the last `git add` stay unstaged and miss the new commit, so a triage line that says "spec updated" is false at the pushed sha (PR #755 R3.1): run `git add -A` right before the reset and read `git status --short` after the commit; it must print nothing ([journal](journal/2026-12-04/1820-569-hasher.md)).
- A PR past its last check goes red with no conflict when a main merge changes a behavior its new tests pin (CI tests the merge ref) → read the failing test against `git log HEAD..origin/main` before suspecting the PR; the fix is a CI fix, so it goes to the owner (ops/tick/review.md step 6) ([journal](journal/2026-12-05/0156-749-main-null-prev.md))
- A reviewer subagent that builds a scratch copy of the repo can leave stale binaries in the worktree's `target/`
  (`cannot run xtask`, fixture paths under the copy) → `cargo clean -p <crate>`, and tell reviewers to use their own
  `CARGO_TARGET_DIR` ([journal](journal/2026-11-24/0430-275-step6.md)).
- Scoping an audit's security brief → include proposal scripts that decide what counts as an owner instruction or
  what leaves the machine, even though they aren't live code (audit 0004's AC.1 was found only by the code reviewer).
  If Codex returns "flagged for possible cybersecurity risk", record it as unavailable; don't reword the brief to get
  past the filter ([journal](journal/2026-11-22.md), audit 0004).
- A reviewer's suggested wording for a nit or minor that lists cases ("a parked route issue, or …") → check it against the term it restates before applying it, or write the rule as the test itself ("a route step 1.2 wouldn't pick even without it"); PR #530's R3.2 wording drew the R4.1 major ([journal](journal/2026-11-28/1142-529-owner-feed-design.md)). Rewrapping by hand in a fix drew nits in rounds 2 to 4 of PR #533: check every added line's width after each fix ([journal](journal/2026-11-28/1231-509-adr0019-text.md)).
- After review round 4 (the post-cap diff) → any final-check finding, even a nit, escalates the PR to design, so fix
  wording before the final check runs (PR #528 R5.1) and change no line that no finding names. A round-4 finding you
  regrade (a test that could hang on a refused spawn, a doc that could be tighter): regrade it and change nothing for
  it, since every post-cap line goes to the final check; PR #551's "fix anyway" of S4.2 and its new `Gauge` doc line
  drew S5.1 and S5.2 ([journal](journal/2026-11-28/2052-510-jpdf-mem.md)). Fixing a false-statement finding after
  round 4: remove or narrow the claim; a new sentence that adds a rule (S4.3's limit-precedence wording in PR #540)
  is a new untested claim, and drew S5.1 ([journal](journal/2026-11-28/1448-78-lenient-read.md)). In PR #732 an extra
  accuracy fix in the post-cap diff drew the final check's only finding (R5.1, a nit), and that escalated the PR
  ([journal](journal/2026-11-30/0650-552-no-clone.md)).
- Posting `ai-review` (any round, the final check included) → first read `gh pr checks` on the reviewed head and run `cargo xtask check-specs` locally: PR #551's new spec was missing from `specs/TRACE.md`, CI was red from round 4 through the owner-directed round 6, and the one-line fix after the last check sent the PR back to the owner ([journal](journal/2026-11-29/0317-510-trace-ci.md)).
- Rewriting a PR description in a design session (or after any review fix) → re-read every sentence of the old description against the code at the head before posting, not only the lines you meant to change: PR #740's design final check failed on a pre-round-4 rule sentence carried over unchanged, which sent a two-nit escalation to the owner ([journal](journal/2026-12-04/1529-740-design-ruling.md)).
- A test-strength PR (tests that kill named mutants) → the second reviewer finds another nearby mutant of the same behavior in every round (PR #749: 9, 10 and 9 minors in rounds 1 to 3), so before round 1 run each named mutant's neighbours yourself (every character of a class, every position in a chain, each component of a tuple, both signs and padding of an edge value), and defer round 3's near-miss minors to one issue rather than fixing them into round 4. Every sentence you add to answer a finding (an error-precedence rule, a fixture description) is a new claim to test before the next round: S2.2's overlap-before-`/Encrypt` sentence drew S3.1 ([journal](journal/2026-12-04/1646-559-test-strength.md)).
- Round 4 (the cap) returns only minors and nits → defer them to an issue (or drop them in the light lane) and post `ai-review` on an empty post-cap diff; fixing them starts a final check, and a final check that reports anything, even a line-wrap nit, escalates, which goes straight to the owner when the issue has `Designed in:` ([journal](journal/2026-12-04/1959-757-tolerance-design.md), PR #758 R5.1).
- Writing a triage comment right after pushing a fix → copy the sha from the push step's `git rev-parse --short HEAD` output, never type it: PR #836's round 2 and round 4 triage named commits that don't exist and needed corrected triage comments, the second time after the same mistake had already been corrected once ([journal](journal/2026-12-05/1325-516-alloc.md)).
- The two reviewers rule differently on one regrade or dispute (one accepts, the other rejects) → treat it as rejected and fix the finding in the next round; PR #882's S1.2 and S1.5 came back as blocker and major in round 2 after the first reviewer had accepted them ([journal](journal/2026-12-05/2007-579-std-handler.md)).
- Adding tests after round 4 (a judge ratchet fix, any post-cap test) → before the final check, run one mutant per near-miss assertion, not per test, and check each case's input against what the fixture helper fixes (a notice time, a record): PR #866's undated-record case closed an issue before the notice its helper created, so it passed whatever the record said, and the final check's R5.1 sent the PR to design ([journal](journal/2026-12-05/1922-866-ratchet.md)).
- Reading the Codex result of a later round in a worktree an earlier round used → `target/scratch/codex-<PR>.json` from the earlier run is still there and Codex overwrites it only when it finishes, so delete it before starting the run and read it only after the background task's completion notice: PR #870's session posted round 1's S1.1 to S1.4 as round 6's report and had to correct it ([journal](journal/2026-12-06/0010-861-round6.md)).
- Fixing round 4's findings (the fixes the final check reviews) → any finding of the final check, a line-wrap nit included, escalates the PR (ops/tick/review.md step 6), so before pushing them rewrap every paragraph each fix touches and run `awk 'length>100'` on every changed Markdown and doc-comment file; PR #895 reached the owner on two wrap nits (R4.1 not closed, R5.1) with every behavior finding closed ([journal](journal/2026-12-06/0125-892-count-no-libtest.md)).
- A product or tooling PR that moves pending lessons is reviewed on the moved lessons too, and a lesson that states a process rule its readers don't load drew a finding (PR #942 S1.14) whose fix, a new ops/TICK.md rule, drew new rule findings every round up to the final check, which escalated the PR while its code had none (S3.1, S4.1, S5.1 to S5.3) → before round 1, read each moved lesson against the rule files it restates; for one that states a rule its readers don't load, file an Ops issue and name it in the PR description, so the finding is already-filed work rather than a rule change in a product PR ([journal](journal/2026-12-06/1017-652-zip-reader.md)).
- Starting the Codex second reviewer (`ops/driver/codex-review.sh`) in a session whose permission check refuses the command → record `unavailable: <the refusal>` in the second-reviewer comment of each round and the journal's `Codex:` line, and carry on with the subagent alone; never rerun it under another form to get past the refusal (PR #998 rounds 1 and 2) ([journal](journal/2026-12-07/0221-573-lzw.md)).
