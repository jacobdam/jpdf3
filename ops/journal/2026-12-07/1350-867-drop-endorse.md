## 13:50 UTC #867 Drop endorsement 2/2: remove rule 2 from the owner-feed-rules proposal
- Session: worker (owner's interactive session) #867
- Picked: the owner asked in an interactive session to work #867 as a loop session (rule i's
  Ops queue, `ops-tier:2`, `ready`)
- Did: PR #1044 removes rule 2 (endorsed bodies) from `ops/proposals/owner-feed-rules.md`: the
  diff's GraphQL step and header block, the test's fake GraphQL, `fx/gql.json`, comments 130 to
  135 and 142 and their assertions, 8 of the 15 mutants; the proposal's Rule 2 section, cases,
  self-check, Tests counts and apply steps 5 and 6. Rule 1 and items 4 and 5 are unchanged. The
  owner had not applied the proposal (`ops/driver/owner-issues.sh` on main makes no GraphQL call).
- Result: new test 120/0 on the proposed script, 113/7 on main's; main's test 98/4 on the
  proposed script; protected-tests with `--copy` and `--test` all ok; mutants 7/7 killed.
  `ai-review` success posted on this commit, auto-merge on.
- Cost: about 30% of context; review rounds 1/4; regraded 0, overturned by the next reviewer 0;
  deferred: none (R1.2 nit disputed: the issue keeps the title)
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: none
- Ignored: none
