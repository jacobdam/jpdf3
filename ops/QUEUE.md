# QUEUE: the Planner's plan for the current milestone (ops/tick/planner.md, ADR 0011 §1)

Milestone: M1
Planned: 2026-12-07 (`planner due`: work mix 11 of 20, below the 70% budget)

`cargo xtask next-session` reads only the `Milestone:` line (step 8: a milestone with no plan
makes the Planner due). The rest is for sessions and the owner. GitHub labels and `Depends on:`
lines stay the source of truth, and step 10 picks from them, not from this list.

M0 is closed and tagged `m0`. Since #1053 (the owner's option 1, PR #1054), M1 is PLAN.md
§8's "Syntax, security & first apps": lexer, objects, xref (table, stream, hybrid), object
streams, repair (common cases), Flate, the standard security handler R2 to R6, byte-range
input (#1048), the document's lifetime (#1050) and the first apps (#1051, journey J-FA-01).
The other filters (LZW, ASCII85, ASCIIHex, RunLength and the image filters) moved to M2, and
the 99.5%-of-qpdf open rate to M4's tolerance checkpoint. Its gate (`ops/judge/gates.toml`
`[M1]`): `smoke_open_rate >= 0.98`, `exam_open_rate >= 0.97`, `smoke_probe_unlock >= 0.95`,
and every journey with milestone M1 or lower; PLAN.md §8's exit criteria add the `wide`
corpus with 0 panics or timeouts. The plan below was made before #1053, and the next Planner
run re-plans it.

**This run.** Since the 2026-12-06 06:32 UTC run, #796 (stream objects), #572 (the filter
pipeline), #587 (the recovery report), #720 (the encrypted typestate), #651 and #652 (archive
rows and the zip reader) merged, so three exit-path heads are workable: #573, #577 and #940.
This run gated the 24 issues filed since (12 product, 12 `Ops`), wrote the split maps of #572,
#652, #739 and #796, folded #968 into #987, ordered #940 before #653 (audit 0009 AO.5, so #940
is on the exit path through #653) and took `exit-path` off #941 (audit 0009 AO.4).

## Design queue (step 6, before the ready list)
Labelled `design` and `ready`:
1. #932 Tolerances that at most one engine shares (an update trailer without `/Root`; a
   missing, free or wrong root `/Count`): keep the pre-ADR 0025 readings or make them
   `Malformed` under P14. Labelled in this run: a technical choice, not a Worker's.

#803 (`design`, `human`, `Ops`) waits for the owner.

## Override (rule i, ADR 0027 clause 5: before the capacity split)
None: no ready process-area issue is in M1.

## Product queue, in pick order (rule i: `exit-path` first, then lowest number; dependencies closed)
Exit path, workable now:
1. #573 Filters 2/3: LZWDecode and the PNG and TIFF predictors (#572 closed).
2. #577 Repair 1/2: rebuild the cross-reference by scanning (#567, #796 and #587 closed).
3. #940 Corpus tiers 2/2 part 3/5, 2/3: the GovDocs1/SafeDocs regress sample (#652 closed;
   readied in this run; on the exit path through #653).

Then the other product issues, lowest number first:
4. #519 Memory 10/11: fuzz targets under the allocator cap.
5. #591 Arlington 2/2 part 2: COS object generator.
6. #636 Arlington values: name rule and split_items depth tests.
7. #637 jpdf-mem: estimates, spec wording, wrapper tests.
8. #639 Nightly issues: crash bodies.
9. #641 xtask cleanup, audit 0007.
10. #654 Corpus tiers 2/2 part 5/5: OSS-Fuzz seeds and CVE samples (#651 closed).
11. #657 shipped_reads: the real dep-info read path.
12. #661 FIFO and scan-read tests.
13. #735 Page tree: indirect `/Kids` and `/Type` to a free entry or a generation mismatch.
14. #738 jpdf-cli: flag-name redaction leftovers.
15. #741 specs/cli/jpdf-cli.md: the #558 spec nits.
16. #750 Test strength: PR #749's round-3 near misses.
17. #765 syntax-memory spec item 5: the retry overlap sentence.
18. #769 Arlington not-shipped check 2, part 1/2 (ADR 0024 task 1).
19. #776 jpdf-backends flate memory admission tests, spec and TRACE text.
20. #802 Memory 5/11 part 2: jpdf-cli's failure messages through jpdf-mem.
21. #871 Encrypt trailer table: unresolvable `/Root` references.
22. #881 Standard handler R2 to R4: short `/U`, crypt filter `/Length`, `/P` tests.
23. #933 jpdf-cli spec: the recovery report's limit exception (readied in this run).
24. #937 tools/corpus: accepted-endpoint tests for the manifest cap and `--jobs` (readied in
    this run).
25. #971 jpdf-crypt and jpdf-syntax: the 31-byte `/U` boundary and audit 0009's test pins
    (readied in this run).
26. #980 Stream tolerances 2/2: recovery-report kinds for the stream readings (readied in this
    run).
27. #983 Limits harness: macOS footprint baselines keyed by macOS version (readied in this
    run).
28. #985 Filters: P14 engine tables for the lenient filter readings (readied in this run).
29. #986 Filters 1/3 part 2/2: the filters fuzz target (readied in this run).

## Ops queue, in pick order (rule i: `ops-sev:high`, then `ops-tier:1`, then `ops-tier:2`)
- `ops-sev:high` (protected fixes go through `ops/proposals/`): #193 driver and launcher
  hardening 4, #252 judge-verdict cache scope, #320 colon-refspec push, #630 `/Hold` read as
  `/release`, #631 design-window `/approve` binding, #817 judge and guard hardening, ops part,
  and, readied in this run, #963 case-insensitive protected paths (overlaps #817, comments on
  both), #987 the guard Bash read proposal (ADR 0038 task 1, with #968 folded in), #988 read
  isolation measured (ADR 0038 task 2).
- `ops-tier:1`, workable: #328 metrics light-lane PRs, #482 metrics R13 part 1, #539 driver
  idle back-off (proposal), #640 metrics and dashboard fixes, #663 ADR task sizing, #689
  repeat-pick alarm for owner-routed picks, #753 probe ids stable across corpus changes
  (proposal), #754 m1-decrypt-probe reference cases without qpdf, #809 per-area metrics, #810
  `crates/jpdf-alloc/` in the `engine` area, #816 metrics: strangers' tagged review comments,
  #890 audit filing text (ADR 0030 task 1), #906 a route closed by a later `Closes` line, #909
  Prune instruction text (ADR 0031 task 1), #916 the failed 12-05 nightly, and, readied in this
  run, #922 check-instructions paths check (ADR 0034 task 1), #972 next-session and issue-lint
  fixes (audit 0009).
- `ops-tier:2`, workable: #371 dashboard cleanup test, #377 `/approve` reply wording, #394
  status fixture comment, #427 proposal life cycle text, #527 m0 pre-close checklist record,
  #534 TICK rewrap, #708 TICK §0 reaction text, #733 LESSONS.md wording, #786 the close
  bullet's rule-a path, #820 next-session's 100-milestone page, #830 lesson-file journal links,
  #867 drop endorsement 2/2, #905 ADR 0034 replay hash (#865 closed), and, readied in this run,
  #943 the design-window lesson's home.

## Waiting (labelled `ready`, a dependency still open)
- Filters and object access, in chain order: #574 (FlateDecode; #573) → #575 (xref streams;
  #574) → #576 (object streams; #575).
- Repair: #578 (#576, #577); #588 (#577).
- Repeated keys and the security handler: #974 (`owner-todo`, the design question on PR #977)
  → #975 → #976, which closes the umbrella #739 → #910 → #911 → #912; #581 (#910, #576,
  #574) → #590, #948 and #981 (each on #581; #981's line added in this run).
- Memory (ADR 0017): #515 (#802) → #520 (#515).
- Arlington: #592 (#591); #770 (#769).
- Corpus tiers: #653 (wide shards; #940, added in this run) → #583 (the `wide` run) → #798
  (object budget, needs the wide run's numbers); #941 (nightly regress selection; #940).
- Ops: #483 and #484 (metrics R13 parts 2 and 3) wait for #482; ADR 0034's tasks #923 and
  #925 wait for #922, #924 for #922 and #890, #926 for #890, and #927 for #926.

## In flight
- PR #977 (Closes #974; draft, the design question on #974 waits for the owner).
- PR #959 (the owner's apply of guard-dequote, Closes #853).

## Not workable now
- #869 (M1, `owner-todo`): an update trailer without `/Encrypt` over an older one; the owner's
  scope question (follow the engines, or a named ADR 0025 exception).
- #974 (M1, `owner-todo`): the design question of PR #977 (ops/tick/design-technical.md output
  4). The revision 5 and 6 chain (#975, #976, #910 to #912, #581) waits on it.
- #739 (M1): umbrella of #974 to #976 (split map posted in this run); #976's PR closes it.
- #20 Arlington umbrella: closes after #591 and #592.
- #22 Corpus tiers umbrella and #64 (Corpus tiers 2/2): close after #940, #941, #653 and #654
  (#940 and #941 are sub-issues of #22).
- #668 (`Ops`, `ops-tier:1`, `human`): its asks are done (audit 0009 AO.7 removed its
  `owner-todo`); closing it is the owner's call, so it gets no `ready`.
- #759 (M1): the owner's apply of ops/proposals/m1-decrypt-probe.md (`owner-todo`).
- #508 Milestone close (owner-endorsed, `Ops`): umbrella of #527.
- #700 to #703 and #705 (`stall`, `Ops`, `ops-tier:1`): retro 0004's diagnoses, no fix scope.
- `owner-todo` in `Ops`, the owner's turn: #263, #853.
- `Ops` issues step 10 never picks: `ops-tier:3` (#195, #248, #397, #648, #693, #719, #775,
  #783, #834, #938, #990), `ops-sev:medium` (#223, #400, #633, #634, #780, #815, #854, #858,
  #873, #930) and `ops-sev:low` (#779, #973).
- #725, #839, #176 and #247: deferred (below).

## Folds and orders (step 2c)
This run:
- #968 folded into #987: #987 (ADR 0038 task 1) already lists #968's pattern-word false
  positives in its proposal; #968's scope is under `Folded in: #968` in #987.
- #940 before #653 (audit 0009 AO.5): the wide shards are built disjoint from regress by blob
  id (ADR 0023 item 7), so they wait for the regress sample; `exit-path` back on #940.
- #581 before #981: R2.1 decides with the real handler whether a handler `Malformed` fails the
  stream (`Depends on: #581` added).
- #817 and #963 overlap (the guard's case-sensitive protected-path match): neither can be
  folded (#963 carries `human`); comments on both ask #817's proposal to cover every entry and
  close #963.
- Split maps posted on #572 (#986, and #985 for the lenient `<~`), #652 (#940, #941), #739
  (#974 to #976) and #796 (#980) before readying their parts.
- Issue bodies of #839 and #985: their `Follow-up of:` line moved off the tag line, so
  `cargo xtask issue-lint` reads it.

Earlier runs: #884 into #881, #876 into #909, #802 before #515, #865 before #905, #750 after
#559; #745 after #793; #572, #575 and #577 re-pointed from #571 to #796; #739 and #741 after
#558, #739 after #559 and #587; #597 folded into #637, #596 into #591; #590 after #581, #581
after #720, #570 after #569.

## Pulled from Ops (step 2)
- #547 (closed), by audit 0007's ask.
- #745 (pulled by audit 0008's ask, then graded product `sev:medium` and moved to M10).

## Critical path
Opening real files (the gate's open rates; PLAN's 99.5% of qpdf is M4's checkpoint since
#1053) needs filters, cross-reference streams and object streams: #573 → #574 → #575 → #576,
then repair #577 → #578. PLAN.md §8's `wide` criteria need the regress sample, the shards and
a run: #940 → #653 → #583. Decryption
R5 and R6 waits on the owner's answer on #974, then #975 → #976 → #910 → #911 → #912, then
#581 (also after #574 and #576).
The decrypt gate also needs the owner's apply of the m1-decrypt-probe proposal (#759).

## Issue groups (step 2a)
None new. #919 (the judge policy group) closed with ADR 0036 (PR #929).

## Design ahead (ADR 0011 §6)
M1 has a plan on main, so this run files no design-ahead issue. Repair is covered by ADR 0021
(P11), encryption by ADR 0022 and ADR 0033 (P12), decompression by P8 (ADR 0017) and P2,
tolerances by ADR 0025 (P14).

## Deferred (step 1a)
- #725 (M1): Undefer when: a PR or issue proposes a miniz_oxide version newer than 0.8.9. No
  open PR or issue does.
- #839 (M2, follow-up of #517): Undefer when: the PR that adds the first decode or raster phase
  on the jpdf-cli path. None has merged: #572's pipeline is in jpdf-filters, which jpdf-cli
  does not depend on yet.
- #176 (no milestone, also `owner-todo`): Undefer when: the owner says to start it. No owner
  comment says so.
- #247 (`Ops`, `ops-tier:1`): Undefer when: a retro finds an issue group the Planner missed
  (ADR 0012 §3). Retro 0009 (PR #992, merged) found none; it doesn't hold. Its `ready` is inert
  while deferred.

No latent `sev:critical` or `sev:high` issue is deferred.

## Work mix
work mix: 11 of the last 20 work records on milestone work (55%; budget 70%)

Step 4a adds no issue: every deliverable of M1's PLAN.md §8 row already has one (lexer, xref
table, streams and the filter pipeline done; LZW and predictors #573, Flate #574; xref and
hybrid streams #575; object streams #576; repair #577, #578; security handler R2 to R4 done,
R5 and R6 #910 to #912, per-object decryption #581; the `wide` run #940, #653, #583). What put the
mix below budget: the 9 records that are not milestone work are mostly owner-routed and own-PR
Worker sessions on process and design PRs (#903, #917, #921, #929, #960, #965, among them) and a
flaky fix (#892), not a short product queue: this run leaves 29 workable product issues, 3 on
the exit path.
