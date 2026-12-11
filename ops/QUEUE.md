# QUEUE: the Planner's plan for the current milestone (ops/tick/planner.md, ADR 0011 §1)

Milestone: M1
Planned: 2026-12-11 (`planner due`: work mix 13 of 20, below the 70% budget)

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

**This run.** Since the 2026-12-09 01:30 UTC run, ADR 0049 (the open-path decode seam, PR
#1195) and ADR 0050 (the resumable corpus build, PR #1197) merged, and the repeated-key and
security handler chain (#1011, #1120, #976, #739, #910 to #912), the ADR 0045 tasks #1153 and
#1155 to #1159, ADR 0046's #1105 and #1108, and the filters parts #985, #986, #996, #997,
#1005 and #1006 closed. No Planner ran on 12-10, so this run gated two days of filings:
- readied the decode seam, ADR 0049's tasks #1024, #1202, #1203 and #1037 (`exit-path`,
  confirmed on #1202 and #1203 as audit 0011 AO.2 asked);
- put `exit-path` on #1237 to #1240 (the read(key) parts that #1106 names; audit 0012 AO.1,
  audit 0013 AO.2, audit 0014 AO.1) and readied #1238 to #1240; wrote #1106's split map;
- readied #1242 with `exit-path` (the rest of #1108; audit 0012) and #1260 (the rest of
  #1159; audit 0013 AO.1), writing #1108's and #1159's split maps;
- readied ADR 0050's tasks #1215 and #1216 with `exit-path`, added them to #1182's
  `Depends on:` line (its #1192 closed with the ADR) and readied #1182;
- filed design #1380 (`design`, `ready`, `exit-path`, a sub-issue of #1051; step 4a): the
  first apps split into task issues, due under the owner's option 1 on #1051 since ADR 0046
  merged; the split needs design decisions a Planner doesn't make, so it goes to the design
  queue instead of a step 2 sizing split;
- put `exit-path` on #1057 and #1058 (the J-FA-01 journey text; PR #1381 R1.3);
- readied, product: #1201, #1210, #1213, #1214, #1234, #1236, #1250, #1281, #1284, #1286,
  #1295, #1298, #1301, #1317, #1323, #1324, #1332, #1333, #1336, #1337, #1339, #1340, #1356,
  #1358, #1359, #1365, #1369, #1372, #1373, #1375;
- readied, Ops: `ops-sev:high` #1208, #1296, #1310, #1362; `ops-tier:1` #1211, #1212, #1224,
  #1276, #1277, and #1249 (regraded from `ops-tier:2` as audit 0014 AO.4 asks); `ops-tier:2`
  #1367, #1379;
- folded #1196 into #1203, #1198 into #1215 and #1207 into #1140, and ordered #1358 before
  #1359 (below).

## Design queue (step 6, before the ready list)
- #1380: the first apps slice (#1051) as task issues: the final-shape interfaces (display
  list, ColorSpace, font and function traits, the rasterizer seam, protocol v0 on ADR 0037's
  byte ABI), the incremental save, both apps, the owner's `abi.rs` steps, J-FA-01's test path.
- #803 (`design`, `human`, `Ops`) waits for the owner.

## Override (rule i, ADR 0027 clause 5: before the capacity split)
None: no ready process-area issue is in M1.

## Product queue, in pick order (rule i: `exit-path` first, then lowest number; dependencies closed)
Exit path, workable now:
1. #1024 Decode seam 1/4: the StreamDecoder seam, DecodeBudget in jpdf-syntax, filtered
   cross-reference streams through it (ADR 0049 task 1).
2. #1215 Corpus: resumable archive build, checked records and a deadline (ADR 0050 task 1;
   takes in #1198).
3. #1237 jpdf-syntax read(key) 1/4: object records and their replay, marks and take-backs,
   the job admitted set (ADR 0046 task 2).
4. #1057 J-FA-01: the large-file error branch's bound, fixture size and memory read
   (`exit-path` since this run, R1.3: J-FA-01 green is an M1 exit criterion).
5. #1058 J-FA-01: the reference render's source, strokes and one annotation appearance
   (`exit-path` since this run, as #1057).
6. #1260 jpdf-cli answers NeedData from its file by ranges (ADR 0045 task 9, part 2 of 2).

Then the other product issues, lowest number first:
7. #1027 Measure two cross-reference stream readings refused as Unsupported.
8. #1028 A `/Prev` that reaches a cross-reference stream already read as a hybrid `/XRefStm`.
9. #1038 Measure an object stream without `/Type /ObjStm`.
10. #1045 Encrypt chain probe: the width regex and the item 8 sentence.
11. #1060 ADR 0043 follow-ups: quote where ADR 0046 settles R4.4 to R4.6, then close.
12. #1092 Repeated keys: each crypt filter key's entry choice observable.
13. #1111 PLAN.md: WASM on single-threaded Worker replicas, per-job budgets (ADR 0046
    task 7).
14. #1122 jpdf-syntax: the `/Encrypt` exemption walk reads overridden entries of a repeated
    key.
15. #1123 jpdf-crypt: the 64-entry dictionary bound has no case with a repeated key.
16. #1126 jpdf-syntax: a limit-only error for the lexer's helpers.
17. #1128 cargo xtask nightly: the corpus root wiring test.
18. #1129 jpdf-fsio: a test that pins `O_PATH` on the walk's open of `/`.
19. #1135 jpdf-filters and jpdf-syntax: audit 0010's doc nits and mutation survivors.
20. #1140 Rebuild: the scan reads a newest trailer without `/Encrypt` as the chain read does
    (takes in #1207).
21. #1179 jpdf-corpus: the failed write-back arm of `Outputs::publish`.
22. #1201 repeated_keys: compare page widths, not counts, in the ADR 0039 test.
23. #1210 Tooling nits from audit 0011.
24. #1213 Rebuild scan and lexer: surviving mutants from audit 0011.
25. #1214 tools/fsio: the ENOTDIR half of `ReadErrorKind::Link`.
26. #1234 jpdf-engine: the used-entry rebuild inside `Document::open` charges one tally.
27. #1236 jpdf-syntax lexer: a regular run across a chunk boundary without a copy.
28. #1250 Audit 0012 test and text gaps.
29. #1281 jpdf-backends: the deflate compressor's heap use against `DEFLATE_HEAP_BYTES`.
30. #1284 shipped_reads hang test: the leftover group kill.
31. #1286 Arlington item 10: a shipped member outside the scanned roots.
32. #1295 Audit 0013 mem-lint gaps.
33. #1298 Audit 0013 test gaps: an open that missed nothing walks once; jpdf-cli's Windows
    name cut.
34. #1301 r56_table: compare the whole file key.
35. #1317 reader-lint `judge_entries`: a reverse suffix near miss.
36. #1323 Filters 2/2: P14 engine table for ASCII85Decode.
37. #1324 Filters 3/3: P14 engine tables for RunLengthDecode, abbreviated names and
    `/DecodeParms`.
38. #1332 Filters fuzz template: encoder variants.
39. #1333 jpdf-filters: a counting pass stops reading at its cap.
40. #1336 Filters 2/3 of #997: P14 engine table for the predictors.
41. #1339 Filters: LZWDecode data with no leading clear code, a tolerance or not.
42. #1340 Filters: LZW engine table test tidy-ups.
43. #1356 Filters 2/2 of #1006: refuse a FlateDecode stream whose Adler-32 is wrong.
44. #1358 Filters: a FlateDecode distance past the zlib header's window, a tolerance or not.
45. #1365 reader-lint: `cfg_attr(path)` mod files, wrappers, aliases and `From` impls.
46. #1369 Filters fuzz target: the raw-input oracle and a limit error before any output.
47. #1372 Xref stream `/Index` with a count-0 subsection or none.
48. #1373 Xref stream data one byte short under a gapped `/Index`.
49. #1375 Measure cross-reference stream data longer than its records under a recovered
    `/Length`.

## Ops queue, in pick order (rule i: `ops-sev:high`, then `ops-tier:1`, then `ops-tier:2`)
- `ops-sev:high` (protected fixes go through `ops/proposals/`): #1208 a Grep glob that
  selects the sealed corpus manifest, #1296 an environment assignment that makes a reader
  write (overlaps #1274's guard-write-rule proposal, commented), #1310 sandbox reads step 2
  (EnterWorktree), #1362 `/allow-test-drop` approvals of merged PRs. All four readied in this
  run; #987 (`blocked`, `owner-todo`) is in flight.
- `ops-tier:1`, workable: #906, #909, #916, #922, #926, #972, #1173, #1174, and, readied in
  this run, #1211, #1212, #1224, #1249, #1276, #1277.
- `ops-tier:2`, workable: #371, #377, #394, #427, #527, #534, #708, #733, #786, #820, #830,
  #905, #943, #1023, and, readied in this run, #1367, #1379.

## Waiting (labelled `ready`, a dependency still open)
- Decode seam (ADR 0049): #1024 → #1202 → #1203 → #1037 → #578 (repair with object and
  cross-reference streams) and #581 (decrypt per object) → #590, #948, #981; #1024 → #1242.
- Byte-range input (ADR 0045): #1260 → #1160 (resident cap) → #1161 (rebuild scan), #1162
  (page tree walk), #1163 (digests); #1161 and #1162 → #1164 (starved-source harness) →
  #1165 (its fuzz target).
- The document's lifetime (ADR 0046): #1237 → #1238 → #1239 → #1240 (closes #1106); #1106
  and #1160 → #1107; #1107 and #1164 → #1109.
- Corpus: #1215 → #1216 → #1182 (closes #653) → #583 (the `wide` run) → #798 (object
  budget).
- Filters: #1336 → #1337; #1358 → #1359.
- Ops: #483 and #484 wait for #482 (the umbrella of #1276 and #1277); ADR 0034's #923, #924
  and #925 wait for #922, and #927 for #926.

## In flight
- PR #1187 (Closes #987; draft, `blocked`, `owner-todo` on #987).
- PR #1306 (the owner's own branch for #1194's sandbox measurement).
- PR #1318 (the owner's own proposal, reference-overlap; no issue).

## Not workable now
- #1051 (M1, `exit-path`, `human`): the first apps; its task issues come from design #1380
  (above), and it closes after them.
- #1106 (`exit-path`): umbrella of #1237 to #1240; #1240's PR closes it.
- #653 (`exit-path`): parent of #1181 and #1182; #1182's PR closes it.
- #20 Arlington umbrella; #22 Corpus tiers umbrella and #64 (Corpus tiers 2/2): no remaining
  work of their own in this queue; they close after their parts.
- #1194 (`Ops`, `ops-sev:high`): the owner's part of the sandbox reads (the signed apply),
  after #1310 and #223's scoped identity, by the 2026-12-10 "done:" reply on it.
- #482 (`Ops`): umbrella of #1276 and #1277. #508 Milestone close (`human`): umbrella of
  #527. #668 (`human`): its asks are done; closing it is the owner's call.
- #700 to #703, #705, #1089 and #1190 (`stall`, `Ops`, `ops-tier:1`): retro diagnoses, no
  fix scope.
- `owner-todo`: #176, #987 (in flight), #1226, #1274, #1307, #1330, #1335, #1347 (each the
  owner's apply of an `ops/proposals/` file, or the owner's start).
- `Ops` issues step 10 never picks: `ops-tier:3` (#195, #248, #397, #648, #693, #719, #775,
  #783, #834, #938, #990, #1019, #1148, #1297, #1328, #1344, #1368), `ops-sev:medium` (#223,
  #400, #633, #634, #780, #815, #854, #858, #873, #930, #1018, #1096, #1101, #1252, #1363,
  #1364, #1366) and `ops-sev:low` (#779, #973, #1102, #1104, #1119, #1272).
- #725, #839, #176 and #247: deferred (below).

## Folds and orders (step 2c)
This run:
- #1196 folded into #1203: its ADR 0049 wording fix was "best done in the ADR 0049 task 3
  PR", which writes case (b)'s spec row.
- #1198 folded into #1215: #1215's body already took in its R4.1 and R4.2 and said its PR
  closes it.
- #1207 folded into #1140: the same fix (the rebuild scan reading a newest trailer with no
  `/Encrypt` as the chain read does); #1140 now carries #1207's reproduction, the
  `encrypt-older-trailer` case and the spec sentences.
- #1358 before #1359: #1359's item 2 scopes the window sentence that #1358 decides.
- #1296 and #1274 (`owner-todo`) change the same guard write rule: not ordered (that would
  hold an `ops-sev:high` issue on the owner), commented on #1296.
- Stale `Depends on:` line fixed: #1182 (#1192 closed with ADR 0050 → its tasks #1215 and
  #1216 added), with a comment.

Earlier runs: #976 before #1122 and #1123; #1029 into #1024, #1040 into #1037, #985 before
#997, #968 into #987, #884 into #881, #876 into #909, #940 before #653 (now #1072), #581
before #981, #802 before #515, #865 before #905, #750 after #559; #745 after #793; #597
folded into #637, #596 into #591; #590 after #581, #581 after #720, #570 after #569.

## Pulled from Ops (step 2)
- #547 (closed), by audit 0007's ask.
- #745 (pulled by audit 0008's ask, then graded product `sev:medium` and moved to M10).

No open `Ops` issue carries an audit's `asks the Planner to pull this into M1` comment.

## Critical path
Opening real files (the gate's open rates) needs filtered cross-reference and object streams:
#1024 → #1202 → #1203 → #1037 → #578, and #581 for encrypted object streams. Byte-range
input and the document's lifetime, which the first apps sit on: #1260 → #1160 → #1161 and
#1162 → #1164 → #1109, and #1237 → #1238 → #1239 → #1240 → #1107 → #1109. PLAN.md §8's
`wide` criterion: #1215 → #1216 → #1182 (closes #653) → #583. J-FA-01 needs the first apps:
design #1380 → its task issues under #1051.

## Issue groups (step 2a)
None new. The jpdf-filters follow-ups (#1323, #1324, #1332, #1333, #1336, #1337, #1339,
#1340, #1356, #1358, #1359, #1369) are engine-table measurements and test gaps under ADR
0025 (P14) and the filters split maps of #985, #997 and #1006; the cross-reference stream
issues (#1027, #1028, #1372, #1373, #1375) are P14 measurements under ADR 0025 and ADR 0021;
the open-path decode is ADR 0049; the corpus build is ADR 0050.

## Design ahead (ADR 0011 §6)
M1 has a plan on main, so this run files no design-ahead issue for a new cross-cutting
concern. The first apps' cross-cutting concerns are designed (ADR 0037, ADR 0045, ADR 0046,
ADR 0049); their split into tasks is design #1380.

## Deferred (step 1a)
- #725 (M1): Undefer when: a PR or issue proposes a miniz_oxide version newer than 0.8.9. No
  open PR or issue does (Cargo.lock pins 0.8.9).
- #839 (M2, follow-up of #517): Undefer when: the PR that adds the first decode or raster phase
  on the jpdf-cli path. None has merged: jpdf-cli and jpdf-engine reach no jpdf-filters. ADR
  0049 task 3 (#1203) is that PR.
- #176 (no milestone, also `owner-todo`): Undefer when: the owner says to start it. No owner
  comment says so.
- #247 (`Ops`, `ops-tier:1`): Undefer when: a retro finds an issue group the Planner missed
  (ADR 0012 §3). Retro 0013 (daily) counts no groups; it doesn't hold. Its `ready` is inert
  while deferred.

No latent `sev:critical` or `sev:high` issue is deferred.

## Work mix
work mix: 13 of the last 20 work records on milestone work (65%; budget 70%)

Step 4a: the M1 deliverable with no task issues was the first apps (#1051), whose split was
due since ADR 0046 merged and which no session would have picked; design #1380 files those
tasks. Every other deliverable of M1's row has issues in the queue above. What put the mix
below budget is not a short product queue (this run leaves 49 workable product issues, 6 on
the exit path, up from 47 and 5): the newest work records outside the milestone are the Ops
queue's picks under the capacity split (#809, #810, #816 and #890 among the newest eight),
which ADR 0027 clause 8 leaves as they are.
