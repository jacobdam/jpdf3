# Lessons: planner

Read by the Planner (the `Lessons:` line of ops/tick/planner.md). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Lifting a skip label (`deferred`, `owner-todo`, `blocked`) from an untagged owner issue → it is back in the owner feed, so rule a picks it ahead of rule d and step 6. Say so in the lift comment, and don't promise a later step's pick ([journal](journal/2026-11-28/0555-461-undefer.md), PR #464 R1.2).
- Gating, folding or sizing an issue → no `Depends on:` issue may be an umbrella that closes after it (#61 waited on
  #20 for six days), and each dependency must be in the milestone or the Ops queue step 10 picks from
  ([journal](journal/2026-11-29/0003-planner-m1.md), PR #582 R1.2); a split map that gives part 1 a shared piece (a
  feature, the spec, a fuzz target) adds part 1 to part 2's `Depends on:` line in the same run (PR #723 R1.1,
  [journal](journal/2026-11-30/0244-planner.md)); a fold copies B's scope from its body and every tagged comment that
  defers more to it (PR #1090 lost R5.1, [journal](journal/2026-12-08/0101-planner.md)); an issue that puts a decode or
  raster phase on the jpdf-cli path counts the dependency gate's lift (hostile limits cases on Linux and macOS, ADR
  0017) before it is readied (#1024 went to design, [journal](journal/2026-12-08/0215-1024-design-escalation.md)).
- Gating issues after an audit → read every `🤖 jpdf-agent Audit NNNN (…, for the Planner)` comment on the milestone's open issues, and every `🤖 jpdf-agent Audit NNNN asks the Planner to pull this into <Mn>:` comment on the open `Ops` issues (`gh search issues --repo jacobdam/jpdf3 --state open --match comments "asks the Planner"`; three runs skipped audit 0009's ask on #753, audit 0011 AO.1), before changing `exit-path` or `Depends on:` lines, and `git fetch` plus `gh pr list --state merged` again before writing QUEUE.md's In flight and Deferred lines: PR #993 took `exit-path` off #940 while audit 0009 AO.5 on #653 asked for `Depends on: #940` (R1.1), and listed PR #992 as open though it merged mid-run (R1.2) ([journal](journal/2026-12-07/0109-planner.md)).
