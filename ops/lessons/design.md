# Lessons: design

Read by Design: technical and Design: product sessions (the `Lessons:` line of both design files). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- What an ADR's text claims → don't quote a task's future spec wording: name the finding and the invariant the task's
  text must meet (PR #659's quoted clause drew a major in rounds 2 to 5, [journal](journal/2026-11-29/1206-656-design.md));
  before round 1, run the measurement its Verification names and state the expected count (other tests of the crate
  caught PR #887's "missed" mutants, [journal](journal/2026-12-05/2207-886-harness-args.md)), and open each historical
  instance it cites in the tree before its fix (`git show <parent>:<file>`; PR #903 rounds 2 to 4,
  [journal](journal/2026-12-06/0351-865-consistency.md)); name a future task's effect without a closing keyword (PR
  #1118 closed #963; reopen such an issue, [journal](journal/2026-12-09/2044-1168-path-aliases.md)); a design final
  check over an empty diff says so rather than read a journal commit (PR #660, [journal](journal/2026-11-29/1355-660-design.md)).
- A design PR that appends to ops/PRINCIPLES.md, docs/PRINCIPLES.md or an ADR index → main's next append conflicts
  it, and a resolution after the last check is not record-only: merge origin/main and renumber (P18) right before
  the final check (PR #795, [journal](journal/2026-12-05/1212-795-merge-main.md)); a resolution before the last check
  restarts the 24-hour window and voids an earlier `/approve`, so say so in a second design PR's description
  ([journal](journal/2026-12-06/0050-875-merge-main.md)); after the last check no round runs: push, draft, `ai-review`
  failure, ledger comment, `blocked` and `owner-todo` (ops/tick/review.md step 6, [journal](journal/2026-12-06/0526-903-merge-main.md)).
- A design that replaces or closes another design PR → read the ADR it builds on and say which amends the other on
  each decision (PR #1067 called #1059 a text conflict, R1.7; count an undo log's bound in distinct keys, R1.4, R2.1,
  [journal](journal/2026-12-07/2257-1066-range-reads-design.md)); closing an escalated PR unmerged (output 2) strands
  its record commits: copy its journal and pending files verbatim into the design PR's record commit and move its
  orphaned pending file before round 1 (PR #965 into PR #967, [journal](journal/2026-12-06/1940-966-guard-reads-design.md)).
- A design that changes where findings are filed or which ones a rule exempts → keep ADR 0009's security filing (the
  `sev:*` issue and M10 placement) as an explicit exception and run the PR strict, and read a claimed successor's body
  (PR #874 R1.1, R1.2, R1.4, [journal](journal/2026-12-05/1837-863-audit-filing.md)); give an exemption's test as text
  the author can't write or edit (the reviewer's lines, a clause on main before the issue's first PR) and replay it
  (PR #1152 R1.1, R1.7, [journal](journal/2026-12-08/1500-1149-scope-question-design.md)).
- A guard rule design (recurring; guard rules are strict-lane) → "C with any text around it blocks" must allow after C
  only a separator plus text or option words, checked against the ADR's own workarounds (PR #967 R2.1, R3.1,
  [journal](journal/2026-12-06/1940-966-guard-reads-design.md)); list each tool's own plain-word routes (null and
  special values, aliases, other endpoints), scope the rule to one tool and name the rest residual (PR #1022,
  [journal](journal/2026-12-07/1048-1021-push-design.md)); tabulate every way an operand's text reaches a target and
  re-check each example sentence against it (PR #1118, [journal](journal/2026-12-08/0546-1117-write-rule-design.md)).
- Platform facts a design rests on → check the per-target APIs before ruling a race out: `OpenOptionsExt::custom_flags`
  (macOS `O_NOFOLLOW_ANY`, Linux `/proc/self/fd/<fd>/<name>` with `O_NOFOLLOW`) and `nlink` for hard links (PR #1065,
  [journal](journal/2026-12-07/2230-1064-repo-paths-design.md)); for a Web Worker or WASM, read apps/web/csp.ts whole: a
  Worker from its own URL takes no `<meta>` policy (start it from `blob:`), its URL is a Trusted Types sink, and
  `wasm32-unknown-unknown` aborts on panic (PR #1382, [journal](journal/2026-12-11/0825-1380-first-apps.md)).
- An ADR's tasks → a task that has a session wait on a background run is bounded by ops/driver/driver.sh's
  `BG_QUIET_MAX` (5 400 s), not only `SESSION_MAX` (PR #1197 R1.2, [journal](journal/2026-12-09/0221-1192-wide-resume.md));
  an invariant that hands a step to another session type ("filed without `ready`, the Planner gates it") lists that
  session's instruction file in the task table too, with the step that finds the item and the test it applies (ADR
  0030's task 1 named only ops/tick/audit.md, and PR #1378 spent three rounds adding ops/tick/planner.md step 2a's
  side, [journal](journal/2026-12-11/0722-890-audit-filing.md)).
- An ADR clause that has a retro (or any session that never adds `ready`, ADR 0018 clause 3) file a `design` issue →
  name who readies it and when (the scheduler picks a design issue only with `ready`), and never let that step close
  it: an exception label is "asked, never closed" (PR #1496 R1.1, R3.1)
  ([journal](journal/2026-12-12/0755-909-prune-text.md)).
- Filing an ADR's tasks for a design issue that other issues name on `Depends on:` lines (an issue escalated to
  design, like #1160) → add the task that holds what each waits for to every open dependent's line (`gh issue list
  --state open --search '"#N" in:body'`), since the merge closes the design issue and makes those lines read as met:
  ADR 0052 moved #1163 and #1164 only, so #1107 was picked before the resident cap existed and #1413, #1427 and #1428
  named only the closed #1160 ([journal](journal/2026-12-12/0828-1107-waits.md)).
