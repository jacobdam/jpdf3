# QUEUE: the Planner's plan for the current milestone (ops/tick/planner.md, ADR 0011 §1)

Milestone: M1
Planned: 2026-12-08 (`planner due`: work mix 12 of 20, below the 70% budget)

`cargo xtask next-session` reads only the `Milestone:` line (step 8: a milestone with no plan
makes the Planner due). The rest is for sessions and the owner. GitHub labels and `Depends on:`
lines stay the source of truth, and step 10 picks from them, not from this list.

M0 is closed and tagged `m0`. Since #1053 (the owner's option 1, PR #1054), M1 is PLAN.md
§8's "Syntax, security & first apps": lexer, objects, xref (table, stream, hybrid), object
streams, repair (common cases), Flate, the standard security handler R2 to R6, byte-range
input (#1048, now design #1066), the document's lifetime (#1050, now design #1068) and the
first apps (#1051, journey J-FA-01). Its gate (`ops/judge/gates.toml` `[M1]`):
`smoke_open_rate >= 0.98`, `exam_open_rate >= 0.97`, `smoke_probe_unlock >= 0.95`, and every
journey with milestone M1 or lower; PLAN.md §8's exit criteria add the `wide` corpus with 0
panics or timeouts and J-FA-01 green on web and macOS.

**This run** re-plans M1 after #1053. Since the 2026-12-07 01:09 UTC run, #573 (LZW and
predictors), #574 (FlateDecode), #575 (cross-reference streams, unfiltered), #576 (object
streams, unfiltered) and #974 (repeated keys 1/3) merged; #577 was folded into design #1001
(ADR 0040, tasks #1030 to #1032) and #940 into design #1064 (ADR 0044, tasks #1070 to #1072).
This run readied 25 product issues (#995 to #1011 and #1024 to #1072 of the lists below,
except #1029, #1040 and #1060) and 4 `Ops` issues, put `exit-path` on #999, #1051 and
#1070, folded #1029 into #1024 and #1040 into #1037, ordered #985 before #997, and fixed the
stale `Depends on:` lines of #999 (#1001 → #1032), #941 (#940 → #1072) and #1057 (#1048 →
#1066).

## Design queue (step 6, before the ready list)
No issue is labelled `design` and `ready`. Open designs, each the owner's turn:
- #1066 (byte-range input, ADR 0045 in draft PR #1067, `blocked`, `owner-todo`): PR #1067
  merged origin/main after ADR 0044 (11a88ce), is past the review cap with its design step
  spent, and waits for the owner's choice on #1066 (fix R5.1 and recheck, or accept as is); its
  13 tasks (#1073 to #1085) were closed by the push rule and are filed again when the design is
  accepted.
- #1068 (job traces, ADR 0046 in PR #1069, in its owner window, `owner-todo`): it closes #1050
  (the document's lifetime) and #1052, and settles #1060's three findings.
- #803 (`design`, `human`, `Ops`) waits for the owner.

## Override (rule i, ADR 0027 clause 5: before the capacity split)
None: no ready process-area issue is in M1.

## Product queue, in pick order (rule i: `exit-path` first, then lowest number; dependencies closed)
Exit path, workable now:
1. #975 Repeated keys 2/3: the engine table rows for a key repeated in the encryption
   dictionary (#974 closed).
2. #1024 Xref streams 2/2: decode filtered cross-reference streams (with #1029 folded in).
3. #1030 jpdf-syntax: the parser reports where a failed parse resumes (ADR 0040 task 1).
4. #1070 Repository inputs under P29: RepoInput in tools/fsio (ADR 0044 task 1; on the exit
   path through #1071, #1072 and #653).

Then the other product issues, lowest number first:
5. #519 Memory 10/11: fuzz targets under the allocator cap.
6. #591 Arlington 2/2 part 2: COS object generator.
7. #636 Arlington values: name rule and split_items depth tests.
8. #637 jpdf-mem: estimates, spec wording, wrapper tests.
9. #639 Nightly issues: crash bodies.
10. #641 xtask cleanup, audit 0007.
11. #654 Corpus tiers 2/2 part 5/5: OSS-Fuzz seeds and CVE samples.
12. #657 shipped_reads: the real dep-info read path.
13. #661 FIFO and scan-read tests.
14. #735 Page tree: indirect `/Kids` and `/Type` to a free entry or a generation mismatch.
15. #738 jpdf-cli: flag-name redaction leftovers.
16. #741 specs/cli/jpdf-cli.md: the #558 spec nits.
17. #750 Test strength: PR #749's round-3 near misses.
18. #765 syntax-memory spec item 5: the retry overlap sentence.
19. #769 Arlington not-shipped check 2, part 1/2 (ADR 0024 task 1).
20. #776 jpdf-backends flate memory admission tests, spec and TRACE text.
21. #802 Memory 5/11 part 2: jpdf-cli's failure messages through jpdf-mem.
22. #871 Encrypt trailer table: unresolvable `/Root` references.
23. #881 Standard handler R2 to R4: short `/U`, crypt filter `/Length`, `/P` tests.
24. #933 jpdf-cli spec: the recovery report's limit exception.
25. #937 tools/corpus: accepted-endpoint tests for the manifest cap and `--jobs`.
26. #971 jpdf-crypt and jpdf-syntax: the 31-byte `/U` boundary and audit 0009's test pins.
27. #980 Stream tolerances 2/2: recovery-report kinds for the stream readings.
28. #983 Limits harness: macOS footprint baselines keyed by macOS version.
29. #985 Filters: P14 engine tables for the lenient ASCIIHex, ASCII85 and RunLength readings.
30. #986 Filters 1/3 part 2/2: the filters fuzz target.
31. #995 ADR 0039: the (a) parenthetical's test for an integer trailer entry.
32. #1003 ADR 0040: rewrap one line in Verification.
33. #1008 FlateDecode stage: the miniz adapter's buffer growth past the cap (overlaps
    deferred #725, comments on both).
34. #1009 Filters: a failing stage charges no decode work.
35. #1011 `/Root` from the newest trailer only, after ADR 0039 (#932 closed).
36. #1025 Measure cross-reference stream data longer than its records.
37. #1027 Measure two cross-reference stream readings refused as Unsupported.
38. #1028 A `/Prev` that reaches a cross-reference stream already read as a hybrid
    `/XRefStm`.
39. #1038 Measure an object stream without `/Type /ObjStm`.
40. #1045 Encrypt chain probe: the width regex and the item 8 sentence.
41. #1058 J-FA-01: the reference render's source, strokes and one annotation appearance.
    Neither it nor #1057 (waiting, below) carries `exit-path`: they correct the journey's text,
    and J-FA-01 goes green through the first apps (#1051), which carries it.
   .

## Ops queue, in pick order (rule i: `ops-sev:high`, then `ops-tier:1`, then `ops-tier:2`)
- `ops-sev:high` (protected fixes go through `ops/proposals/`): #630 `/Hold` read as
  `/release`, #631 design-window `/approve` binding, #817 judge and guard hardening, ops part,
  #963 case-insensitive protected paths (overlaps #817), #987 the guard Bash read proposal
  (ADR 0038 task 1), #988 read isolation measured (ADR 0038 task 2), and, readied in this run,
  #1016 judge-verdict's artifacts read by name from an earlier main run, #1033 the guard rule
  for remote ref writes (ADR 0041 task 1), #1034 a ruleset for the agent branches (ADR 0041
  task 2).
- `ops-tier:1`, workable: #328 metrics light-lane PRs, #482 metrics R13 part 1, #539 driver
  idle back-off (proposal), #640 metrics and dashboard fixes, #663 ADR task sizing, #689
  repeat-pick alarm for owner-routed picks, #753 probe ids stable across corpus changes
  (proposal), #754 m1-decrypt-probe reference cases without qpdf, #809 per-area metrics, #810
  `crates/jpdf-alloc/` in the `engine` area, #816 metrics: strangers' tagged review comments,
  #890 audit filing text (ADR 0030 task 1), #906 a route closed by a later `Closes` line, #909
  prune instruction text (ADR 0031 task 1), #916 the failed 12-05 nightly, #922
  check-instructions paths check (ADR 0034 task 1), #972 next-session and issue-lint fixes
  (audit 0009).
- `ops-tier:2`, workable: #371 dashboard cleanup test, #377 `/approve` reply wording, #394
  status fixture comment, #427 proposal life cycle text, #527 m0 pre-close checklist record,
  #534 TICK rewrap, #708 TICK §0 reaction text, #733 LESSONS.md wording, #786 the close
  bullet's rule-a path, #820 next-session's 100-milestone page, #830 lesson-file journal links,
  #905 ADR 0034 replay hash, #943 the design-window lesson's home, and, readied in this run,
  #1023 ADR 0041 wording.

## Waiting (labelled `ready`, a dependency still open)
- Repair (ADR 0040): #1030 → #1031 (rebuild scan) → #1032 (wired into the chain read) → #999
  (the used-entry trigger, `/Prev 0`) → #588 (limits rebuild cases); #578 (repair with object
  and cross-reference streams) waits for #1032 and #1037.
- Cross-reference and object streams: #1024 → #1037 (filtered and encrypted object streams,
  with #1040 folded in).
- Filters: #986 → #996 (LZW and predictors in the fuzz target) → #1005 (FlateDecode in it);
  #985 → #997 (LZW and predictor tables, ordered in this run) and #1006 (FlateDecode tables).
- Repeated keys and the security handler: #975 → #976, which closes the umbrella #739 → #910
  → #911 → #912; #581 (#910) → #590, #948 and #981 (each on #581).
- Memory (ADR 0017): #515 (#802) → #520 (#515).
- Arlington: #592 (#591); #770 (#769).
- Corpus tiers (ADR 0044): #1070 → #1071 → #1072 → #653 (wide shards) → #583 (the `wide`
  run) → #798 (object budget, needs the wide run's numbers); #941 (nightly regress selection;
  #1072).
- J-FA-01: #1057 (the large-file error branch) waits for design #1066.
- Ops: #483 and #484 (metrics R13 parts 2 and 3) wait for #482; ADR 0034's tasks #923 and
  #925 wait for #922, #924 for #922 and #890, #926 for #890, and #927 for #926.

## In flight
- PR #1067 (Closes #1066; draft, waits for the owner's choice on #1066).
- PR #1069 (Closes #1068, #1050 and #1052; in its owner window).
- PR #959 (the owner's apply of guard-dequote, Closes #853).

## Not workable now
- #1051 (M1, `exit-path`, `human`): the first apps. By the owner's option 1 (its comment of
  2026-12-07 17:10 UTC) it is split into task issues only after the #1050 design is accepted,
  now ADR 0046 in PR #1069; each task then names that design's tasks on its `Depends on:`
  line. About 15 to 25 tasks.
- #1060 (M1): ADR 0043's review findings; ADR 0046 (PR #1069) settles all three, so nothing
  is left for a Worker once it merges (comment in this run).
- #739 (M1): umbrella of #974 to #976; #976's PR closes it.
- #20 Arlington umbrella: closes after #591 and #592.
- #22 Corpus tiers umbrella and #64 (Corpus tiers 2/2): close after #1070 to #1072, #941,
  #653 and #654.
- #668 (`Ops`, `ops-tier:1`, `human`): its asks are done; closing it is the owner's call, so
  it gets no `ready`.
- #508 Milestone close (owner-endorsed, `Ops`): umbrella of #527.
- #700 to #703, #705 and #1089 (`stall`, `Ops`, `ops-tier:1`): retro diagnoses, no fix scope.
- `owner-todo`: #853 (`Ops`), #1061 (M4), #1066 and #1068 (designs, above).
- `Ops` issues step 10 never picks: `ops-tier:3` (#195, #248, #397, #648, #693, #719, #775,
  #783, #834, #938, #990, #1019), `ops-sev:medium` (#223, #400, #633, #634, #780, #815, #854,
  #858, #873, #930, #1018) and `ops-sev:low` (#779, #973).
- #725, #839, #176 and #247: deferred (below).

## Folds and orders (step 2c)
This run:
- #1029 folded into #1024: its four nits (R4.1 to R4.3, and R5.1 from a comment) are in
  crates/jpdf-syntax/src/xref_stream.rs, its tests and specs/core/xref.md, which #1024 changes.
- #1040 folded into #1037: its two reflows are in crates/jpdf-syntax/src/xref.rs and
  specs/core/xref.md's Object streams item 1, which #1037 changes.
- #985 before #997: #997 uses #985's answer on where a filter tolerance is reported, and both
  add a measurement script and filters.md and recovery.md rows (#1006 already waits on #985).
- #1008 and deferred #725 overlap in crates/jpdf-backends/src/flate.rs: comments on both.
- Stale `Depends on:` lines fixed: #999 (#1001 → #1032, as its body asks), #941 (#940 →
  #1072) and #1057 (#1048 → #1066), each with a comment; #1060 commented (ADR 0043 closed,
  ADR 0046 settles it).

Earlier runs: #968 into #987, #884 into #881, #876 into #909, #940 before #653 (now #1072),
#581 before #981, #802 before #515, #865 before #905, #750 after #559; #745 after #793; #597
folded into #637, #596 into #591; #590 after #581, #581 after #720, #570 after #569.

## Pulled from Ops (step 2)
- #547 (closed), by audit 0007's ask.
- #745 (pulled by audit 0008's ask, then graded product `sev:medium` and moved to M10).

## Critical path
Opening real files (the gate's open rates) needs filtered cross-reference and object streams
and repair: #1024 → #1037, and #1030 → #1031 → #1032 → #999, then #578 (after #1032 and
#1037). PLAN.md §8's `wide` criterion needs the regress sample, the shards and a run: #1070 →
#1071 → #1072 → #653 → #583. Decryption R5 and R6: #975 → #976 (closes #739) → #910 → #911 →
#912, then #581. J-FA-01 needs the first apps (#1051), split once the lifetime design (PR
#1069) is accepted, and the byte-range design (#1066, PR #1067).

## Issue groups (step 2a)
None new. The filters issues (#985, #986, #996, #997, #1005, #1006, #1008, #1009) are covered
by ADR 0025 (P14, tolerances), P8 (decode budget) and the filters split maps; the repair issues
by ADR 0021 and ADR 0040.

## Design ahead (ADR 0011 §6)
M1 has a plan on main, so this run files no design-ahead issue. The first apps' cross-cutting
concerns are under design: the document's lifetime (#1050, #1068), byte-range input (#1066),
web threading (#1052, which PR #1069 closes); the bindings' byte ABI is ADR 0037.

## Deferred (step 1a)
- #725 (M1): Undefer when: a PR or issue proposes a miniz_oxide version newer than 0.8.9. No
  open PR or issue does (Cargo.lock pins 0.8.9).
- #839 (M2, follow-up of #517): Undefer when: the PR that adds the first decode or raster phase
  on the jpdf-cli path. None has merged: jpdf-cli reaches jpdf-engine, jpdf-syntax and
  jpdf-cos, not jpdf-filters. #1024 (filtered cross-reference streams on the open path) is
  likely that PR.
- #176 (no milestone, also `owner-todo`): Undefer when: the owner says to start it. No owner
  comment says so.
- #247 (`Ops`, `ops-tier:1`): Undefer when: a retro finds an issue group the Planner missed
  (ADR 0012 §3). Retro 0010 (daily) counts no groups; it doesn't hold. Its `ready` is inert
  while deferred.

No latent `sev:critical` or `sev:high` issue is deferred.

## Work mix
work mix: 12 of the last 20 work records on milestone work (60%; budget 70%)

Step 4a adds no issue. Every deliverable of M1's PLAN.md §8 row has an issue or waits on a
design the owner is reviewing: the syntax deliverables are in the product queue above; byte-range
input is design #1066 (its tasks are filed again when PR #1067 is accepted); the document's
lifetime is design #1068 (PR #1069); the first apps (#1051) split after that design. What put
the mix below budget: the newest work records include process `Ops` issues (#193, #252, #320
and its PR #1020, #867), owner-routed work outside the milestone (#1054, the PLAN.md change
for #1053) and main-red reruns, not a short product queue: this run leaves 41 workable product
issues, 4 on the exit path.
