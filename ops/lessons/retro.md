# Lessons: retro

Read by the retro (the `Lessons:` line of ops/tick/retro.md). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- A process change justified by a cost (tokens, minutes, sessions) → measure the mechanism in the logs before writing the change: retro 0003's first draft moved the scheduler ahead of LESSONS to cut idle sessions' cost, but 153 of 271 idle sessions already ran it second and still used 169 k tokens (the fixed prompt is the floor), and the move skipped §1's `owner-todo` check (PR #538 R1.1, R1.2, [journal](journal/2026-11-28/1353-537-retro.md)).
- Curating the `ops/lessons/` files in a retro PR → any PR that adds lessons and merges while yours is open conflicts with the whole rewrite (PR #768 merged mid-session and added 4 entries, putting ops/LESSONS.md, as it was then, at 64); `git fetch` and merge origin/main right before round 1, fold the new entries in, and recount ([journal](journal/2026-12-05/0041-788-retro.md)).
- A daily retro's PR is a work PR (ops/tick/record.md, Lessons) → before its round 1, move every pending lesson file not already deleted by an open agent PR into its lesson file, folding a line that says it refines an entry into that entry; retro 0009 moved 11 after round 1 and spent round 2 and a final check on them, one for two design entries the verbatim append left contradicting each other (PR #992 R2.1) ([journal](journal/2026-12-07/0045-991-retro.md)).
