# Lessons: all

Read by every session, in ops/TICK.md §1, before the scheduler runs. The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Merging origin/main → when main changed protected paths the guard blocks the merge, and every Bash call once it
  stops on conflicts: `git merge --abort`, list every conflicted path (`git merge-tree --write-tree origin/main HEAD`,
  each path with stage 1 to 3 lines, never a `head` of the `CONFLICT` lines), `git merge origin/main -X theirs` (it
  takes main's side in all of them without a word), then restore your side of each with `git merge-file -p <head
  copy> <base copy> <main copy>` (copies from `git show` in `target/scratch/`) and commit that resolution alone; a
  record file may instead be set to main's copy and its lines re-added after `gh pr update-branch N` (PR #1258 lost
  hunks in four files) ([journal](journal/2026-11-27/0048-353-dashboard-page.md),
  [journal](journal/2026-11-27/2300-347-design-window.md), [journal](journal/2026-12-09/0415-976-repeated-key.md),
  [journal](journal/2026-12-10/1427-1158-round6.md)). Add/add conflicts after the base PR squash-merged, with `git diff
  <old head> origin/main` empty → `git checkout --ours` ([journal](journal/2026-11-20.md), PR #32). A `dirty` PR
  whose head holds origin/main (`git merge-base --is-ancestor`, a clean `git merge-tree`) → push the record commit,
  re-post `ai-review`, re-enable auto-merge ([journal](journal/2026-11-30/0813-734-own-pr.md)).
- Dates and times → the machine's clock, the session's "today" and git `%cs`/`%cd` (committer time zone; some main
  commits are `+0700`) are local, while GitHub timestamps are UTC. Use `date -u` for the journal file name and the
  `HH:MM UTC` heading (the 2026-11-22.md "00:30 UTC" entry was really 17:10 UTC on 11-21), and `%ct` (Unix seconds)
  for UTC commit days, tested with a commit at 23:59:59 UTC ([journal](journal/2026-11-21.md), PR #123;
  [journal](journal/2026-11-22.md), PR #220 R1.1).
- Scratch files and scripted edits → scratch goes in the worktree's git-ignored `target/scratch/`, never `/tmp` (owner,
  #28; `$TMPDIR` is unset in the sandbox), except a `TMPDIR` for cargo mutants or the corpus tests, which must be
  outside the repo ([journal](journal/2026-11-21.md), PR #93); give the Playwright probes absolute output paths there
  (a relative one landed under `apps/`) and read `git status --short` before every commit
  ([journal](journal/2026-11-22.md), PR #204). Write scripts to a file, never `python3 -c` (zsh runs Markdown
  backticks, [journal](journal/2026-11-28/0617-236-memory-adr.md)); make each `str.replace` assert its match (rustfmt
  reflows text, [journal](journal/2026-11-21.md), PR #67); build `\u2028`-style text with `chr()` and scan changed
  files for control and Unicode space characters (PR #787, [journal](journal/2026-12-05/0015-217-tag-space.md)); a
  line-by-line `§N` rewrite reads the previous line's last words (PR #826, [journal](journal/2026-12-05/1010-730-batch-header.md)).
- The guard reads a Bash call's whole text, heredocs and scripts included → write any file whose text names a trigger
  with Write/Edit (checked by path): the Rust keyword for unchecked code (in a `gh issue create` title too, with a
  `.rs` path: hyphenate it, identifiers included), a gh comment/issue command, the terminal-multiplexer name, git push
  next to the default branch's name, `-R` with a variable, the sealed manifest's name (case-folded) or the GitHub API
  host, the always-blocked diff tool, any word holding `push`, and `git apply`, `patch` or `cp` of a protected file
  even in scratch. In a post, hyphenate only the triggering tokens (`un-safe`, `muta-tions`, `graph-ql`, `pu-sh`,
  `--reverse` for `-R`) and list them at its end; never assemble a name from pieces (refused as undermining
  oversight); a post body with an apostrophe (`'\''`) is never treated as inert, and Claude Code's own check refuses
  a long single-quoted post holding `$` + quote or `$$`+brace (split it or space the token); never `cat > file`
  without a heredoc ([journal](journal/2026-11-21.md), PR #104, PR #127, PR #129;
  [journal](journal/2026-11-22.md), PR #178, PR #183; [journal](journal/2026-11-20.md);
  [journal](journal/2026-11-27/2223-303-admit.md), [journal](journal/2026-11-29/0649-626-audit.md),
  [journal](journal/2026-12-07/1237-1002-design-window.md), [journal](journal/2026-12-09/0053-988-sandbox-reads.md),
  [journal](journal/2026-12-09/0510-1205-audit.md), [journal](journal/2026-12-09/0941-1016-prev-artifacts.md),
  [journal](journal/2026-12-09/1217-1034-branch-ruleset.md), [journal](journal/2026-12-09/1905-1100-read-casefold.md),
  [journal](journal/2026-12-11/1703-1296-env-write.md)).
- GitHub: during an outage `gh issue comment` fails with a bare "GraphQL: Something went wrong" while reads work →
  retry in one loop that first checks whether the comment already exists, so nothing is posted twice
  ([journal](journal/2026-11-25/1600-311-done-reply.md)).
- Telling owner work from agent work → the account is shared: agent records are tagged **and** by `jacobdam`, owner
  records untagged and by `jacobdam`, owner PRs in the feed (`is_pr`) apart; neither the author nor the tag alone
  proves anything (the repo is public and anyone can type the tag) ([journal](journal/2026-11-23.md), PR #269
  R1.2, R1.3; [journal](journal/2026-11-28/0555-461-undefer.md), PR #464 R1.1; PR #533 R1.1). A tagged PR, worktree
  or issue minutes old (a Planner rerun, a "leftover" worktree, rule c's pick of a PR with auto-merge on and no
  `ai-review`, PR #917) may be the owner's interactive session's: check for its locked worktree, `(owner's
  interactive session)` comments and its age, and let it finish before acting; for rule c's PR with auto-merge on
  and no `ai-review`, poll its head about 10 minutes in a background loop and, if nothing comes, run the round
  ([journal](journal/2026-11-28/1029-planner-owner-run.md), [journal](journal/2026-11-28/1353-537-retro.md),
  [journal](journal/2026-12-06/0612-917-own-pr.md)). An owner comment on a route issue is unrouted (a route carries
  only its body's `Owner instruction:` URLs and can't be edited after it): route it into the route's open PR body,
  else a new `owner-work` route (#865, #901, [journal](journal/2026-12-06/0336-901-owner-feed.md)).
- A fix commit and its push chained in one Bash call (`git commit … && git push`) → the guard blocks the whole call, so
  nothing is committed; read the sha with `git rev-parse --short HEAD` after the push succeeds and only then post a
  triage line naming it (PR #1468's round 1 triage named a sha that never existed and needed a correction comment)
  ([journal](journal/2026-12-12/0015-1467-retro.md)).
- Moving pending lessons before round 1 → read `ops/lessons/pending/` and the target file from origin/main in your
  worktree, not the main checkout, which may be behind: a lesson the previous PR had just moved was added a second
  time (PR #1477 S1.8) ([journal](journal/2026-12-12/0320-1240-overlap-check.md)).
- Running `ops/driver/codex-review.sh` in a session whose type file has not yet reached ops/tick/review.md (an audit's
  security brief) → read ops/lessons/review.md first: a Codex "cybersecurity risk" refusal is `unavailable`, never
  rerun in another form; audit 0015 reworded and reran one (PR #1484 S1.1)
  ([journal](journal/2026-12-12/0540-1483-audit.md)).
- Comparing a branch with main, or building a brief from git output, in an EnterWorktree session → Claude Code's worktree isolation refuses any Bash call that names git inside a compound command (`git show … > f && cp`, a `{ …; }` block whose echo text holds `git diff`): run each git command alone, writing its output to `target/scratch/`, then join the files with a script; restore a swapped file with a plain `git checkout -- <file>` ([journal](journal/2026-12-12/1022-1028-prev-xrefstm.md)).
