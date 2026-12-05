# Lessons: planner

Read by the Planner (the `Lessons:` line of ops/tick/planner.md). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Lifting a skip label (`deferred`, `owner-todo`, `blocked`) from an untagged owner issue → it is back in the owner feed, so rule a picks it ahead of rule d and step 6. Say so in the lift comment, and don't promise a later step's pick ([journal](journal/2026-11-28/0555-461-undefer.md), PR #464 R1.2).
- Gating an issue as the Planner → check that no `Depends on:` issue is an umbrella that closes after it (#61 waited on its umbrella #20 from 2026-11-23 to 2026-11-29), and check that a ready issue's own dependencies are in the milestone or in the Ops queue, or it waits on an issue step 10 never picks (an `Ops` issue with `ops-tier:3`, `ops-sev:medium` or `ops-sev:low`) ([journal](journal/2026-11-29/0003-planner-m1.md), PR #582 R1.2). A split map that gives part 1 a shared piece (a Cargo feature, the spec, a fuzz target covering both parts) → part 2 now depends on part 1: add part 1 to part 2's `Depends on:` line with a tagged comment in the same run, or the scheduler hands part 2 out first (PR #723 R1.1, [journal](journal/2026-11-30/0244-planner.md)).
