# Lessons: all

Read by every session, in ops/TICK.md §1, before the scheduler runs. The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Merging origin/main → a protected-path change from main makes the guard block the merge, and once it stops on
  conflicts every Bash call (even `git add`/`git commit`); `git merge --abort`, then either
  `git merge origin/main -X theirs` and re-apply your side in a new commit, or set the conflicting record file to
  main's copy exactly (appended lines next to main's edits still conflict), push, `gh pr update-branch N`, and re-add
  your record lines after it ([journal](journal/2026-11-27/0048-353-dashboard-page.md),
  [journal](journal/2026-11-27/2300-347-design-window.md)). A branch cut from an unmerged PR branch gets add/add
  conflicts on the shared files after that PR squash-merges; if main's tree equals the old PR head (`git diff <head>
  origin/main` empty), resolve with `git checkout --ours` ([journal](journal/2026-11-20.md), PR #32). A PR GitHub
  reports as `dirty` (conflicting) with its auto-merge dropped, whose head already contains origin/main → check
  `git merge-base --is-ancestor origin/main HEAD` and `git merge-tree` before resolving anything; if both are clean,
  push the session's record commit (GitHub recomputes mergeability), re-post `ai-review` and re-enable auto-merge
  ([journal](journal/2026-11-30/0813-734-own-pr.md)).
- Dates and times → the machine's clock, the session's "today" and git `%cs`/`%cd` (committer time zone; some main
  commits are `+0700`) are local, while GitHub timestamps are UTC. Use `date -u` for the journal file name and the
  `HH:MM UTC` heading (the 2026-11-22.md "00:30 UTC" entry was really 17:10 UTC on 11-21), and `%ct` (Unix seconds)
  for UTC commit days, tested with a commit at 23:59:59 UTC ([journal](journal/2026-11-21.md), PR #123;
  [journal](journal/2026-11-22.md), PR #220 R1.1).
- Scratch files (probe trees, throwaway scripts, downloads) → put them in the session scratchpad
  directory, never `/tmp` (owner instruction, #28). `$TMPDIR` is unset in the sandbox (so
  `$TMPDIR/x` is `/x`, read-only): use the git-ignored `target/scratch/` of your worktree
  ([journal](journal/2026-11-21.md), PR #93), except for `TMPDIR` under cargo mutants or the corpus tests, which must be
  outside the repo (ops/lessons/review.md). Running the Playwright probes by hand (or letting a reviewer run them)
  → a relative `JPDF_PROBE_OUT`/`--output` resolves from the config's directory, so output lands under it or its
  parents (`apps/web/target/`, `apps/target/` in PR #204 R3.1), which the root-only `/target` ignore misses; biome
  fails only on paths under apps/web, and `git add -A` commits the rest. Pass absolute paths under the worktree's
  `target/scratch/`, and read `git status --short` before every commit ([journal](journal/2026-11-22.md), PR #204).
- Scripted edits → after `cargo fmt`, multi-line `str.replace` scripts fail because rustfmt reflowed the text: re-read
  the formatted lines and make the script assert every match before writing ([journal](journal/2026-11-21.md),
  PR #67). An inline `python3 -c "..."` whose strings hold Markdown backticks → zsh runs them as command
  substitutions (an empty match still "succeeded" once and duplicated a line): write the script to a file with a
  quoted heredoc and run that ([journal](journal/2026-11-28/0617-236-memory-adr.md)). Writing an escape such as
  `\u200b` or `\u2028` into a file through a tool (Edit, Write, a heredoc, a Python script) → it can land as the
  invisible character itself (PR #787's guard.diff got a literal U+2028, R1.5, and its test got three literal U+200B):
  build such text from `chr()` or `\\u` in a script, and before round 1 scan every changed file for control and
  Unicode space characters ([journal](journal/2026-12-05/0015-217-tag-space.md)).
- The guard blocks a Bash call whose text contains the word u‑n‑s‑a‑f‑e, or names a gh comment/issue command
  (it tries to parse it as a CLI write), even in a heredoc or python script writing markdown →
  write such files with Write/Edit ([journal](journal/2026-11-22.md), PR #178). The post triggers are listed in
  ops/tick/review.md's mechanics; the terminal-multiplexer name also blocks in a commit message or a python one-liner; a body with an apostrophe (`'\''`) is never treated as inert, and Claude Code's own check refuses a
  long post whose single-quoted body holds `$` + quote or `$$`+brace: split it or space the token and disclose it
  ([journal](journal/2026-11-21.md), PR #129; [journal](journal/2026-11-22.md), PR #183).
  Never `cat > file` without a heredoc (it waits on stdin until the 2 min timeout) ([journal](journal/2026-11-21.md), PR #104).
  Filing an issue with a quoted `--title` whose text names the Rust keyword for unchecked code (even inside an
  identifier such as a constant or function name) next to a `.rs` path → the guard blocks the whole
  `gh issue create`; hyphenate every occurrence, identifiers included, and say so in the body
  ([journal](journal/2026-11-29/0649-626-audit.md)). Protected files outside the protected paths → the guard blocks
  `git apply`/`patch` of a protected file's diff even in scratch directories (generate the diff from a scratch copy
  and test that copy, with a harness that refuses to run if the stubbing failed, PR #127), and `cp` with a protected
  path as the source (write copies with Write or from the tool itself) ([journal](journal/2026-11-21.md),
  [journal](journal/2026-11-27/2223-303-admit.md)). Never write a tool that reads the sealed exam manifest to
  "exclude" files (it would break CONSTITUTION 13) → refer to "the sealed corpus" only; overlap with it is the
  judge's concern ([journal](journal/2026-11-20.md)).
- GitHub: during an outage `gh issue comment` fails with a bare "GraphQL: Something went wrong" while reads work →
  retry in one loop that first checks whether the comment already exists, so nothing is posted twice
  ([journal](journal/2026-11-25/1600-311-done-reply.md)).
- Deciding who wrote a GitHub record (`--author @me`, comment authors, a decision read from "a tagged comment") → the
  account is shared with the owner, so the author alone proves nothing and the tag alone proves nothing either (the
  repo is public and anyone can type it): agent records are tagged **and** by `jacobdam`, owner records untagged and
  by `jacobdam`; treat owner PRs in the owner feed (`is_pr`) separately ([journal](journal/2026-11-23.md), PR #269
  R1.2, R1.3; [journal](journal/2026-11-28/0555-461-undefer.md), PR #464 R1.1; PR #533 R1.1). A session that finds a
  tagged PR, worktree or issue minutes old (a Planner rerun, a "leftover" worktree, rule c's pick of a just-opened PR)
  → the owner's interactive session may still be working it: check for its locked
  worktree, `(owner's interactive session)` comments and the PR's age, and let it finish before acting; PR #521's
  Planner rerun started for an issue that run had just filed, and this retro's session first got rule f's
  `t/508-m0-close` and then rule c's PR #536, both of which the interactive session finished within 7 minutes
  ([journal](journal/2026-11-28/1029-planner-owner-run.md), [journal](journal/2026-11-28/1353-537-retro.md)).
- An owner comment on a route issue (an answer to a design question there, say) → that issue routes only the URLs on its body's `Owner instruction:` lines, and its tagged body can't be edited after the owner's comment, so saying "this issue carries the work" leaves the comment unrouted and it suspends the route's own pick: route it into the route's open PR body if there is one, else file a new `owner-work` route with the quote whose work is done with the first route's (the 03:12 UTC session's #865 reply did this wrong; #901 fixed it) ([journal](journal/2026-12-06/0336-901-owner-feed.md)).
- Rule c picks a PR the owner's interactive session opened minutes earlier with auto-merge on but no `ai-review` (PR #917, branch not `t/`, body naming a claude.ai session) → poll its head for `ai-review` and new commits for about 10 minutes (a background loop, no sleep in the foreground); if nothing comes, the interactive session left the review to rule c, so run the round on its head; PR #917's description held a wrong count the round caught (R1.1) ([journal](journal/2026-12-06/0612-917-own-pr.md)).
- Sizing a new crate issue that also asks for a fuzz target → count the fuzz target as its own tool (target, jpdf-testgen template and seeds, the xtask seed list, and the nightly time budget test that each new target trips) and split it into a part before writing it: PR #984 reached about 1700 added lines and split the working target into #986 after the fact ([journal](journal/2026-12-06/2313-572-filters.md)).
- Filing an issue whose body describes a guard rule (an ADR 0041 task) → the guard parses the body as a command and blocks the whole `gh issue create` with "pushing to main is not allowed" when it names the git push subcommand and the default branch by name; name the branch in words ("the default branch") and point to the ADR table for the command names, and say so in the body ([journal](journal/2026-12-07/1237-1002-design-window.md)).
- A pick whose condition a merge removes seconds later (`retro due` while the retro's own PR was auto-merging) → before any work, check that the pick still holds (`git fetch`, `cargo xtask status`); if not, re-run `cargo xtask next-session` once and say both picks in the journal's `Picked:` line ([journal](journal/2026-12-08/0101-planner.md)).
- Resuming a parked branch whose merge of origin/main conflicts in many code files while main also changed protected paths → `-X theirs` alone loses your side of every conflicting hunk: `git merge --abort`, `git merge origin/main -X theirs` (it completes, so the worktree is clean of protected changes), then for each conflicted file write `git merge-file -p <branch head copy> <merge base copy> <origin/main copy>` (copies from `git show` into `target/scratch/`) over the file to get the real conflict markers back, resolve, and commit that as its own resolution commit for the reviewer ([journal](journal/2026-12-09/0415-976-repeated-key.md)).
- Merging origin/main with `-X theirs` (main changed protected paths) → it resolves every conflicted file to main's side without a word, not only the one you saw: list them all first from `git merge-tree --write-tree origin/main HEAD` (every path with stage 1 to 3 lines, not only the `CONFLICT` lines a `head` shows) and restore your side of each with `git merge-file`; PR #1258's merge showed one conflict under `head -20` and dropped hunks in four more files ([journal](journal/2026-12-10/1427-1158-round6.md)).
- Writing a scratch script whose text holds a `gh run download ... -R "$GITHUB_REPOSITORY"` line (a patch of ci.yml, say) → the guard reads `-R` with a variable as another repository and blocks the whole Bash call, heredoc included: write such files with Write, then run them ([journal](journal/2026-12-09/0941-1016-prev-artifacts.md)).
- A picked issue whose files are not on main (a review deferral from a PR that closed unmerged, which an ADR's issue table orders after one of its tasks) → before claiming, `git log origin/main -- <file>` for the files its body names; if they are missing, add `Depends on: #<task>` on its own line to the body (tagged, no owner comment on it), unclaim it with a comment, and re-run `cargo xtask next-session` once (#657 waited on #769 with no such line) ([journal](journal/2026-12-10/0140-661-fifo-tests.md)).
- A picked deferral whose body waits for "ADR X merges" where X was replaced (#1057, #1058 waited on ADR 0042, replaced by ADR 0045) → before claiming, grep the open `design` PRs' diffs for the issue's journey or file (`gh pr diff <n> | grep <id>`); when an open design ADR decides the change, add `Depends on: <its design issue>` on its own line, comment why, and re-run `cargo xtask next-session` ([journal](journal/2026-12-11/1012-1384-corpus-resume.md)).
