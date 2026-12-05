# Pending lessons (ops/tick/record.md, Lessons; ADR 0011 §3, ADR 0028 clause 4; #386, #391)

A lesson a session finds after its work PR's last review round can't go into a lesson file
(`ops/lessons/<file>.md`) any more: a lesson file change is reviewed, and a record commit is
not. It goes here instead, in one file per session, so two open PRs never touch the same file
(like the journal, retro 0002).

- **Name:** `YYYY-MM-DD-HHMM-<slug>.md`, the session's journal entry
  `ops/journal/YYYY-MM-DD/HHMM-<slug>.md` with its date folded into the name.
- **Content:** one line per lesson: the target file's name (`all`, `review`, `record`,
  `planner`, `design`, `retro`, `engine`, `apps`, `specs`, `judge-ci` or `tooling`, the files
  ops/LESSONS.md lists), a colon and a space, then the entry's text exactly as it will read in
  that file after its `- ` (*situation → what to do* plus the journal link, relative to `ops/`),
  so it moves verbatim: `engine: A test that … → … ([journal](journal/<day>/<file>.md)).`
  Nothing else: no heading, no other text.
- **Written** by that session only, in its record commit, which may only add it (or edit it
  before it reaches main): changing or deleting a file on main is not a record change, so it
  is reviewed (ops/tick/review.md step 6). No other session edits it.
- **Moved** by the next session that opens a work PR: before that PR's round 1 it adds each line
  to the file it names as an entry, `- ` in place of its name and colon (refining an existing entry instead of
  duplicating it; a line written before ADR 0028, with no name, goes to the file
  ops/tick/record.md's Lessons rule picks) and deletes the file, in the same commit. A file that
  an open agent PR already deletes is left to that PR. The retro that curates the lesson files
  (ops/tick/retro.md step 5) folds and deletes any left, skipping a file an open agent PR
  already deletes.

This README is not a pending lesson: it stays, so the directory always exists, and it belongs
to the process area (`ops/areas.toml`), so a change to it is reviewed.
