# QUEUE: the Planner's plan for the current milestone (ops/tick/planner.md, ADR 0011 §1)

Milestone: M1
Planned: 2026-12-09 (`planner due`: work mix 13 of 20, below the 70% budget)

`cargo xtask next-session` reads only the `Milestone:` line (step 8: a milestone with no plan
makes the Planner due). The rest is for sessions and the owner. GitHub labels and `Depends on:`
lines stay the source of truth, and step 10 picks from them, not from this list.

M0 is closed and tagged `m0`. Since #1053 (the owner's option 1, PR #1054), M1 is PLAN.md
§8's "Syntax, security & first apps": lexer, objects, xref (table, stream, hybrid), object
streams, repair (common cases), Flate, the standard security handler R2 to R6, byte-range
input (ADR 0045), the document's lifetime (ADR 0046) and the first apps (#1051, journey
J-FA-01). Its gate (`ops/judge/gates.toml` `[M1]`): `smoke_open_rate >= 0.98`,
`exam_open_rate >= 0.97`, `smoke_probe_unlock >= 0.95`, and every journey with milestone M1
or lower; PLAN.md §8's exit criteria add the `wide` corpus with 0 panics or timeouts and
J-FA-01 green on web and macOS.

**This run.** Since the 2026-12-08 01:01 UTC run, ADR 0045 (byte-range input, PR #1067),
ADR 0046 (the document's lifetime, PR #1069), ADR 0047 (PR #1118) and ADR 0048 (PR #1152)
merged, and #575's follow-ups, repair 1/2 (#1030 to #1032, #999, #588), the corpus inputs
(#1070 to #1072, #1181), Arlington (#591, #592, #636), #519, #637 and #975 closed. This run:
- moved ADR 0045's 13 tasks (#1153 to #1165, filed again without a milestone when PR #1067
  merged) into M1 with `ready` and `exit-path`, and readied ADR 0046's M1 tasks (#1105 to
  #1109 with `exit-path`, #1111 without), replacing the stand-in #1066 on the `Depends on:`
  lines of #1105 (→ #1155), #1107 (→ #1160) and #1109 (→ #1164);
- readied, product: #1060, #1092, #1120, #1122, #1123, #1126, #1128, #1129, #1135, #1140,
  #1141, #1179; Ops: #1100, #1133, #1168, #1169, #1173, #1174;
- queued design #1093 (`design`, `ready`, `exit-path`: the decoder seam that #1024 and #1037
  wait on) and filed design #1192 (`design`, `ready`, `exit-path`: the 8-hour shard build of
  #1182);
- put `exit-path` on #1011 (#976 depends on it);
- ordered #976 before #1122 and #1123;
- wrote the split maps of #653 (#1181, #1182) and #999 (#999, #1141), and rewrote #739's for
  part 4, #1120;
- graded #1148 `ops-tier:3` (`cargo xtask issue-lint`).

## Design queue (step 6, before the ready list)
- #1093: decoding streams on the open path (the decoder seam, the per-document or per-job
  decode budget, which crate builds the `Inflate` backend, the jpdf-cli phase gate). #1024
  and #1037 wait on it; the comment of this run asks it to meet ADR 0045 and ADR 0046's
  #1108.
- #1192: a wide shard build that takes longer than a session (#1182's three options).
- #803 (`design`, `human`, `Ops`) waits for the owner.

## Override (rule i, ADR 0027 clause 5: before the capacity split)
None: no ready process-area issue is in M1.

## Product queue, in pick order (rule i: `exit-path` first, then lowest number; dependencies closed)
Exit path, workable now:
1. #1011 `/Root` from the newest trailer only, after ADR 0039 (`exit-path` since this run:
   #976 waits on it).
2. #1120 Repeated keys 4/4: the recovery kind for a repeated key (before #976).
3. #1141 Repair 1/2, part 3: entries counted as read; `/Prev 0` read as no `/Prev`.
4. #1153 ADR 0045 task 1: `FileBytes`, the chunked file store.
5. #1155 ADR 0045 task 3: `DocState` behind an undo log.

Then the other product issues, lowest number first:
6. #639 Nightly issues: crash bodies.
7. #641 xtask cleanup, audit 0007.
8. #654 Corpus tiers 2/2 part 5/5: OSS-Fuzz seeds and CVE samples.
9. #657 shipped_reads: the real dep-info read path.
10. #661 FIFO and scan-read tests.
11. #735 Page tree: indirect `/Kids` and `/Type` to a free entry or a generation mismatch.
12. #738 jpdf-cli: flag-name redaction leftovers.
13. #741 specs/cli/jpdf-cli.md: the #558 spec nits.
14. #750 Test strength: PR #749's round-3 near misses.
15. #765 syntax-memory spec item 5: the retry overlap sentence.
16. #769 Arlington not-shipped check 2, part 1/2 (ADR 0024 task 1).
17. #776 jpdf-backends flate memory admission tests, spec and TRACE text.
18. #802 Memory 5/11 part 2: jpdf-cli's failure messages through jpdf-mem.
19. #871 Encrypt trailer table: unresolvable `/Root` references.
20. #881 Standard handler R2 to R4: short `/U`, crypt filter `/Length`.
21. #933 jpdf-cli spec: the recovery report's limit exception.
22. #937 tools/corpus: accepted-endpoint tests for the manifest cap and `--jobs`.
23. #941 Corpus tiers 2/2 part 3/5, 3/3: the nightly's part of regress.
24. #971 jpdf-crypt and jpdf-syntax: the 31-byte `/U` boundary and audit 0009's pins.
25. #980 Stream tolerances 2/2: recovery-report kinds for the stream readings.
26. #983 Limits harness: macOS footprint baselines keyed by macOS version.
27. #985 Filters: P14 engine tables for ASCIIHex, ASCII85 and RunLength.
28. #986 Filters 1/3 part 2/2: the filters fuzz target.
29. #995 ADR 0039: the (a) parenthetical's test for an integer trailer entry.
30. #1003 ADR 0040: rewrap one line in Verification.
31. #1008 FlateDecode stage: the miniz adapter's buffer growth past the cap (overlaps
    deferred #725).
32. #1025 Measure cross-reference stream data longer than its records.
33. #1027 Measure two cross-reference stream readings refused as Unsupported.
34. #1028 A `/Prev` that reaches a cross-reference stream already read as a hybrid
    `/XRefStm`.
35. #1038 Measure an object stream without `/Type /ObjStm`.
36. #1045 Encrypt chain probe: the width regex and the item 8 sentence.
37. #1057 J-FA-01: the large-file error branch's bound, fixture size and memory read.
38. #1058 J-FA-01: the reference render's source, strokes and one annotation appearance.
39. #1060 ADR 0043 follow-ups: quote where ADR 0046 settles R4.4 to R4.6, then close.
40. #1092 Repeated keys: each crypt filter key's entry choice observable.
41. #1111 PLAN.md: WASM on single-threaded Worker replicas, per-job budgets (ADR 0046
    task 7).
42. #1126 jpdf-syntax: a limit-only error for the lexer's helpers.
43. #1128 cargo xtask nightly: the corpus root wiring test.
44. #1129 jpdf-fsio: a test that pins `O_PATH` on the walk's open of `/`.
45. #1135 jpdf-filters and jpdf-syntax: audit 0010's doc nits and mutation survivors.
46. #1140 Rebuild: the scan reads a newest trailer without `/Encrypt` as the chain read does.
47. #1179 jpdf-corpus: the failed write-back arm of `Outputs::publish`.

## Ops queue, in pick order (rule i: `ops-sev:high`, then `ops-tier:1`, then `ops-tier:2`)
- `ops-sev:high` (protected fixes go through `ops/proposals/`): #1016 judge-verdict's
  artifacts by name, #1033 the guard rule for remote ref writes (ADR 0041 task 1), #1034 a
  ruleset for the agent branches (ADR 0041 task 2), and, readied in this run, #1100 the guard's
  Read rules folded for case (on top of #1168's diff once that merges), #1133 audit 0010's
  judge reference upload (AS.2), #1168 protected-path aliases (ADR 0047 task 1), #1169 the
  guard write rules (ADR 0047 task 2, after #1168). #987 (`blocked`, `owner-todo`) is in
  flight; #988 closed with PR #1191 (merged 2026-12-09 01:39 UTC).
- `ops-tier:1`, workable: #328, #482, #539, #640, #663, #689, #753, #754, #809, #810, #816,
  #890, #906, #909, #916, #922, #972, and, readied in this run, #1173 and #1174 (ADR 0048
  tasks 1 and 2).
- `ops-tier:2`, workable: #371, #377, #394, #427, #527, #534, #708, #733, #786, #820, #830,
  #905, #943, #1023.

## Waiting (labelled `ready`, a dependency still open)
- Byte-range input (ADR 0045): #1153 → #1154 (fuzz target); #1153 and #1155 → #1156 (reader
  1/2) → #1157 (reader 2/2) → #1158 (lint) and #1159 (supply loop); #1159 → #1160 (resident
  cap) → #1161 (rebuild scan), #1162 (page tree walk), #1163 (digests); #1161 and #1162 → #1164
  (starved-source harness) → #1165 (its fuzz target).
- The document's lifetime (ADR 0046): #1155 → #1105 → #1106 and #1108; #1106 and #1160 →
  #1107; #1107, #1108 and #1164 → #1109.
- Repair: #1037 → #578 (repair with object and cross-reference streams).
- Cross-reference and object streams: #1024 (no `ready`, waits for design #1093) → #1037.
- Filters: #986 → #996 → #1005; #985 → #997 and #1006.
- Repeated keys and the security handler: #1011 and #1120 → #976, which closes the umbrella
  #739 → #910 → #911 → #912; #976 → #1122 and #1123; #910 → #581 → #590, #948 and #981.
- Memory (ADR 0017): #802 → #515 → #520.
- Arlington: #769 → #770.
- Corpus: #653 (closes with #1182, which waits for design #1192) → #583 (the `wide` run) →
  #798 (object budget).
- Ops: #483 and #484 wait for #482; ADR 0034's tasks #923 and #925 wait for #922, #924 for
  #922 and #890, #926 for #890, and #927 for #926.

## In flight
- PR #1187 (Closes #987; draft, `blocked`, `owner-todo` on #987).
- PR #959 (the owner's own branch for guard-dequote; its issue #853 closed on 2026-12-08 by
  PR #1150, which applied the proposal).

## Not workable now
- #1051 (M1, `exit-path`, `human`): the first apps. By the owner's option 1 (its comment of
  2026-12-07 17:10 UTC) it is split into task issues once the #1050 design is accepted. ADR
  0046 merged (PR #1069, closing #1050), so the split is due: a session working #1051 (rule a
  or the owner's pick) files the tasks, each naming ADR 0045's and ADR 0046's tasks on its
  `Depends on:` line. About 15 to 25 tasks.
- #1024 (`exit-path`): waits for design #1093 (on its `Depends on:` line since this run),
  which turns it into tasks.
- #1182 (`exit-path`): waits for design #1192 (on its `Depends on:` line since this run).
- #739 (M1): umbrella of #974 to #976 and #1120; #976's PR closes it.
- #653 (`exit-path`): parent of #1181 and #1182; #1182's PR closes it.
- #20 Arlington umbrella: closes after #769 and #770 (#591 and #592 closed).
- #22 Corpus tiers umbrella and #64 (Corpus tiers 2/2): close after #653, #654 and #941.
- #668 (`Ops`, `ops-tier:1`, `human`): its asks are done; closing it is the owner's call, so
  it gets no `ready`.
- #508 Milestone close (owner-endorsed, `Ops`): umbrella of #527.
- #700 to #703, #705, #1089 and #1190 (`stall`, `Ops`, `ops-tier:1`): retro diagnoses, no
  fix scope.
- `owner-todo`: #987 (in flight).
- `Ops` issues step 10 never picks: `ops-tier:3` (#195, #248, #397, #648, #693, #719, #775,
  #783, #834, #938, #990, #1019, and #1148 since this run), `ops-sev:medium` (#223, #400,
  #633, #634, #780, #815, #854, #858, #873, #930, #1018, #1096, #1101) and `ops-sev:low`
  (#779, #973, #1102, #1104, #1119).
- #725, #839, #176 and #247: deferred (below).

## Folds and orders (step 2c)
This run:
- #976 before #1122 and #1123: both assume the last entry of a repeated key, the reading #976
  makes `Dict::get` give.
- #1100 and #1168 overlap in `.claude/hooks/guard.py` (case folding, Read and write rules);
  not ordered, comment on #1100.
- Stale `Depends on:` lines fixed: #1105, #1107 and #1109 (#1066, closed, → the ADR 0045 tasks
  it stood in for), each with a comment.
- No fold: the new issues change files no other open issue changes in the same way.

Earlier runs: #1029 into #1024, #1040 into #1037, #985 before #997, #968 into #987, #884 into
#881, #876 into #909, #940 before #653 (now #1072), #581 before #981, #802 before #515, #865
before #905, #750 after #559; #745 after #793; #597 folded into #637, #596 into #591; #590
after #581, #581 after #720, #570 after #569.

## Pulled from Ops (step 2)
- #547 (closed), by audit 0007's ask.
- #745 (pulled by audit 0008's ask, then graded product `sev:medium` and moved to M10).

## Critical path
Opening real files (the gate's open rates) needs filtered cross-reference and object streams:
design #1093 → #1024 → #1037 → #578. Byte-range input and the document's lifetime, which the
first apps sit on: #1153 and #1155 → #1156 → #1157 → #1159 → #1160 → #1161 and #1162 → #1164,
with ADR 0046's #1105 to #1109 alongside. PLAN.md §8's `wide` criterion: design #1192 → #1182
(closes #653) → #583. Decryption R5 and R6: #1011 and #1120 → #976 (closes #739) → #910 →
#911 → #912, then #581. J-FA-01 needs the first apps (#1051), whose split into tasks is due
now that ADR 0046 is accepted.

## Issue groups (step 2a)
None new. The repeated-key follow-ups (#1092, #1120, #1122, #1123) are covered by ADR 0033
and #739's split map; the filters issues by ADR 0025 (P14), P8 and the filters split maps; the
repair issues by ADR 0021 and ADR 0040; the open-path decode by design #1093.

## Design ahead (ADR 0011 §6)
M1 has a plan on main, so this run files no design-ahead issue. The first apps'
cross-cutting concerns are designed: byte-range input (ADR 0045), the document's lifetime and
web threading (ADR 0046), the bindings' byte ABI (ADR 0037); the open-path decode is design
#1093.

## Deferred (step 1a)
- #725 (M1): Undefer when: a PR or issue proposes a miniz_oxide version newer than 0.8.9. No
  open PR or issue does (Cargo.lock pins 0.8.9).
- #839 (M2, follow-up of #517): Undefer when: the PR that adds the first decode or raster phase
  on the jpdf-cli path. None has merged: jpdf-cli and jpdf-engine reach no jpdf-filters. The
  task that design #1093 gives #1024's decode is likely that PR.
- #176 (no milestone, also `owner-todo`): Undefer when: the owner says to start it. No owner
  comment says so.
- #247 (`Ops`, `ops-tier:1`): Undefer when: a retro finds an issue group the Planner missed
  (ADR 0012 §3). Retro 0011 (daily) counts no groups; it doesn't hold. Its `ready` is inert
  while deferred.

No latent `sev:critical` or `sev:high` issue is deferred.

## Work mix
work mix: 13 of the last 20 work records on milestone work (65%; budget 70%)

Step 4a adds no new issue: it moved ADR 0045's 13 byte-range tasks into M1 (PLAN.md §8's
byte-range input), which were outside every milestone. Every deliverable of M1's row now has
an issue or a design: the syntax deliverables are in the product queue above, byte-range input
and the document's lifetime are ADR 0045's and ADR 0046's tasks, the open-path decode is design
#1093, the `wide` run waits on design #1192, and the first apps (#1051) split now that ADR 0046
is accepted. What put the mix below budget: 5 of the newest 20 work records that this run
identified are outside the milestone: owner-routed design and process work (#1067 for #1066,
no milestone; #1118 and #1152, process) and process `Ops` issues (#963, #988). The scheduler
counts 7; this run did not identify the other 2. Not a short product queue: this run leaves 47
workable product issues, 5 on the exit path.
