# Lessons: retro

Read by the retro (the `Lessons:` line of ops/tick/retro.md). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- A process change justified by a cost (tokens, minutes, sessions) → measure the mechanism in the logs before writing the change: retro 0003's first draft moved the scheduler ahead of LESSONS to cut idle sessions' cost, but 153 of 271 idle sessions already ran it second and still used 169 k tokens (the fixed prompt is the floor), and the move skipped §1's `owner-todo` check (PR #538 R1.1, R1.2, [journal](journal/2026-11-28/1353-537-retro.md)).
- Curating the `ops/lessons/` files in a retro PR → any PR that adds lessons and merges while yours is open conflicts with the whole rewrite (PR #768 merged mid-session and added 4 entries, putting ops/LESSONS.md, as it was then, at 64); `git fetch` and merge origin/main right before round 1, fold the new entries in, and recount ([journal](journal/2026-12-05/0041-788-retro.md)). The same holds for a daily retro's pending-lesson check run at the start of the session: a work PR that merges during the hour of counting can add a pending file (PR #1263 added one at 01:15 on 12-10, after the session's 01:09 fetch, and R1.1 caught it), so list `ops/lessons/pending/` again after that merge and move what the open PRs don't delete ([journal](journal/2026-12-10/0109-1264-retro.md)).
- Counting a period's sessions and events → class a session by its journal or log, not its pick line (the 15:15:56
  session of 2026-12-07 picked `worker ready #578` and worked #940), and check a task's state before writing that it
  waits to be filed (PR #1088 R1.2, [journal](journal/2026-12-08/0038-1087-retro.md)); page `gh api
  repos/jacobdam/jpdf3/issues/events?per_page=100&page=N` from page 1 until a page ends before the period, never
  `--paginate` (120 pages passed the 2-minute timeout), and scan session transcripts with a Python script (the shell's
  `grep` is ugrep, which rejects a long `\{0,N\}` regex) ([journal](journal/2026-12-09/0027-1188-retro.md)).
