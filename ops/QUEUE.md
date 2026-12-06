# QUEUE: the Planner's plan for the current milestone (ops/tick/planner.md, ADR 0011 §1)

Milestone: M1
Planned: 2026-12-06 (`planner due`: work mix 8 of 20, below the 70% budget)

`cargo xtask next-session` reads only the `Milestone:` line (step 8: a milestone with no plan
makes the Planner due). The rest is for sessions and the owner. GitHub labels and `Depends on:`
lines stay the source of truth, and step 10 picks from them, not from this list.

M0 is closed and tagged `m0`. M1 is PLAN.md §8's "Syntax & security": lexer, objects, xref
(table, stream, hybrid), object streams, repair, all filters, the standard security handler R2
to R6. Its gate (`ops/judge/gates.toml` `[M1]`): `smoke_open_rate >= 0.98`,
`exam_open_rate >= 0.97`, `smoke_probe_decrypt >= 0.95`; PLAN.md §8's exit criteria add the
`wide` corpus with 0 panics or timeouts and opening at least 99.5% of what qpdf opens.
This plan reads "all filters" as the general stream filters (ASCIIHex, ASCII85, RunLength,
LZW, Flate, Crypt; #572 to #574, #581): the image filters (DCT, JPX, JBIG2, CCITTFax) are M2
work (#447 to #450, images), and in M1 the pipeline returns such streams still encoded.

**This run.** The 2026-12-05 09:20Z run left alone the issues an owner interactive session was
working; that session is done, so this run gated them. The main change: #796 (stream objects,
ADR 0025 task 1), the head of the filter, xref-stream and repair chains, was never readied, so
nothing on the open-rate path was workable. It is now ready and labelled `exit-path`.

## Design queue (step 6, before the ready list)
Labelled `design` and `ready` in this run, lowest number first:
1. #813 P9's pull sentence (`Ops`, `ops-tier:2`): ops/PRINCIPLES.md changes only through a
   design ADR (ADR 0029), so it is design work; its area is now `area:process`.
2. #919 Design: the judge policy issue group (step 2a, filed in this run): #252, #633, #648,
   #753, #754, #783 and #817 under ops/judge/, with no design covering them (retro 0007 saw
   the group forming; its 7 days end 2026-12-11).

#865, #901 and #857 are worked in PR #903 (ADR 0034, in its design window). #803 (`human`)
waits for the owner.

## Override (rule i, ADR 0027 clause 5: before the capacity split)
None: no ready process-area issue is in M1.

## Product queue, in pick order (rule i: `exit-path` first, then lowest number; dependencies closed)
Exit path, workable now:
1. #587 Repair: the recovery report (ADR 0021 task 1).
2. #651 Corpus tiers 2/2 part 2/5: archive-member rows.
3. #720 Security handler: the encrypted-document typestate (ADR 0022 task 1).
4. #796 Syntax: stream objects (ADR 0025 task 1), readied and labelled `exit-path` in this run.

Then the other product issues, lowest number first:
5. #518 Memory 9/11: macOS memory measurement (#517 closed).
6. #519 Memory 10/11: fuzz targets under the allocator cap (#516 closed).
7. #591 Arlington 2/2 part 2: COS object generator.
8. #636 Arlington values: name rule and split_items depth tests.
9. #637 jpdf-mem: estimates, spec wording, wrapper tests.
10. #639 Nightly issues: crash bodies.
11. #641 xtask cleanup, audit 0007.
12. #657 shipped_reads: the real dep-info read path.
13. #661 FIFO and scan-read tests.
14. #735 Page tree: indirect `/Kids` and `/Type` to a free entry or a generation mismatch.
15. #738 jpdf-cli: flag-name redaction leftovers.
16. #741 specs/cli/jpdf-cli.md: the #558 spec nits.
17. #750 Test strength: PR #749's round-3 near misses.
18. #765 syntax-memory spec item 5: the retry overlap sentence.
19. #769 Arlington not-shipped check 2, part 1/2 (ADR 0024 task 1).
20. #776 jpdf-backends flate memory admission tests, spec and TRACE text.
21. #802 Memory 5/11 part 2: jpdf-cli's failure messages through jpdf-mem (readied in this run).
22. #871 Encrypt trailer table: unresolvable `/Root` references (readied in this run).
23. #881 Standard handler R2 to R4: short `/U`, crypt filter `/Length`, and #884's `/P` tests
    (readied in this run).

## Ops queue, in pick order (rule i: `ops-sev:high`, then `ops-tier:1`, then `ops-tier:2`)
- `ops-sev:high` (protected fixes go through `ops/proposals/`): #193 driver and launcher
  hardening 4, #252 judge-verdict cache scope, #320 colon-refspec push, #630 `/Hold` read as
  `/release`, #631 design-window `/approve` binding, #817 judge and guard hardening, ops part
  (readied in this run).
- `ops-tier:1`: #328 metrics light-lane PRs, #482 metrics R13 part 1, #539 driver idle
  back-off (proposal), #640 metrics and dashboard fixes, #663 ADR task sizing, #689 repeat-pick
  alarm for owner-routed picks, #753 probe ids stable across corpus changes (proposal), #754
  m1-decrypt-probe reference cases without qpdf, and, readied in this run, #809 per-area
  metrics, #810 `crates/jpdf-alloc/` in the `engine` area, #816 metrics: strangers' tagged
  review comments, #890 audit filing text (ADR 0030 task 1), #906 a route closed by a later
  `Closes` line, #909 Prune instruction text (ADR 0031 task 1, with #876 folded in), #916 the
  failed 12-05 nightly no session saw (scope in this run's comment on it).
- `ops-tier:2`: #371 dashboard cleanup test, #377 `/approve` reply wording, #394 status fixture
  comment, #427 proposal life cycle text, #527 m0 pre-close checklist record, #534 TICK
  rewrap, #708 TICK §0 reaction text, #733 LESSONS.md wording, #786 the close bullet's rule-a
  path, and, readied in this run, #820 next-session's 100-milestone page, #830 lesson-file
  journal links, #867 drop endorsement 2/2.

## Waiting (labelled `ready`, a dependency still open)
- Filters and object access, in chain order: #572 (filter pipeline; #796) → #573 (LZW and
  predictors) → #574 (FlateDecode) → #575 (xref streams; also #796) → #576 (object streams).
- Repair: #577 (#796, #587) → #578 (#576, #577); #588 (#577).
- Security handler: #739 (#587) → #910 (ADR 0033 task 1) → #911 (task 2) → #912 (task 3);
  #581 (#910, #576, #574, #720) → #590 (#581).
- Memory (ADR 0017): #515 (#802, ordered in this run) → #520 (#515).
- Arlington: #592 (#591); #770 (#769).
- Corpus tiers: #652 (#651) → #653 → #583 (the `wide` run) → #798 (object budget, needs the
  wide run's numbers); #654 (#651).
- Ops: #483 and #484 (metrics R13 parts 2 and 3) wait for #482; #905 (ADR 0034 one-line fix)
  waits for #865, whose PR #903 adds the file it edits.

## In flight
- PR #903 (ADR 0034, Closes #865, #857 and #901; `design`, in its window).

## Not workable now
- #869 (M1): an update trailer without `/Encrypt` over an older one; a scope question for the
  owner (follow the engines, or a named ADR 0025 exception). This run added `owner-todo` with
  the question.
- #20 Arlington umbrella: closes after #591 and #592.
- #22 Corpus tiers umbrella and #64 (Corpus tiers 2/2): close after #651 to #654.
- #455 Own Hasher and Cipher: umbrella of #569 and #570, both closed; nothing left to pick.
- #508 Milestone close (owner-endorsed, `Ops`): umbrella of #527.
- #748 (`Ops`): CLAUDE.md's `thiserror` convention, `owner-todo` (the owner's question).
- #700 to #703 and #705 (`stall`, `Ops`, `ops-tier:1`): retro 0004's diagnoses, no fix scope.
- `owner-todo` in `Ops`, the owner's turn: #263, #668, #853.
- #759 (M1): the owner's apply of ops/proposals/m1-decrypt-probe.md (`owner-todo`); #782, its
  revision, closed on 2026-12-05.
- #195 (`Ops`, `ops-tier:3`): its stale `ready` was removed in this run (step 10 never picks
  tier 3).
- #725, #839, #176 and #247: deferred (below).

## Folds and orders (step 2c)
This run:
- #884 folded into #881: both change jpdf-crypt's `/P` tests, and #881's committed `/P` probe
  is where #884's `i64` extremes get measured.
- #876 folded into #909: the fix is in ADR 0031 task 1's planner.md step 2 text, which #909
  changes (its body already asked for it).
- #802 before #515: mem-lint's `--bins` run fails on jpdf-cli until #802 lands (PR #801's body).
- #865 before #905: the ADR file #905 edits is in PR #903.
- Split maps posted on #514 (#801, #802), #308 (#811, #809) and #860 (#868, #867) before
  readying their second parts.

Earlier runs: #750 after #559; #745 after #793; #572, #575 and #577 re-pointed from #571 to
#796; #739 and #741 after #558, #739 after #559 and #587; #597 folded into #637, #596 into
#591; #590 after #581, #581 after #720, #570 after #569.

## Pulled from Ops (step 2)
- #547 (closed), by audit 0007's ask.
- #745 (pulled by audit 0008's ask, then graded product `sev:medium` and moved to M10).

## Critical path
Opening real files (the gate's open rates and PLAN's 99.5% of qpdf) needs streams, filters,
cross-reference streams and object streams: stream objects #796 → #572 → #573 → #574 → #575 →
#576, then repair #587 → #577 → #578. #146 and #517 closed on 2026-12-05, so the memory chain
no longer gates this path. PLAN.md §8's `wide` criteria need the shards and a run: #651 → #652
→ #653 → #583. Decryption: #720, and #587 → #739 → #910 → #911 → #912 for revisions 5 and 6,
then #581 (also after #574 and #576). The decrypt gate also needs the owner's apply of the
m1-decrypt-probe proposal (#759).

## Issue groups (step 2a)
- #919 filed for the judge policy group (above).

## Design ahead (ADR 0011 §6)
M1 has a plan on main, so this run files no design-ahead issue. Repair is covered by ADR 0021
(P11), encryption by ADR 0022 and ADR 0033 (P12), decompression by P8 (ADR 0017) and P2,
tolerances by ADR 0025 (P14).

## Deferred (step 1a)
- #725 (M1): Undefer when: a PR or issue proposes a miniz_oxide version newer than 0.8.9. No
  open PR or issue does.
- #839 (M2, follow-up of #517): Undefer when: the PR that adds the first decode or raster phase
  on the jpdf-cli path. No such PR has merged (#572, the filter pipeline, is still waiting on
  #796).
- #176 (no milestone, also `owner-todo`): Undefer when: the owner says to start it. No owner
  comment says so.
- #247 (`Ops`, `ops-tier:1`): Undefer when: a retro finds an issue group the Planner missed
  (ADR 0012 §3). Retro 0008 found none; it doesn't hold. Its `ready` is inert while deferred.

No latent `sev:critical` or `sev:high` issue is deferred: #146 closed with #517.

## Work mix
work mix: 8 of the last 20 work records on milestone work (40%; budget 70%)

Step 4a adds no issue: every deliverable of M1's PLAN.md §8 row already has one (lexer and xref
table done; streams #796; xref and hybrid streams #575; object streams #576; repair #587, #577,
#578; filters #572 to #574 and #581; security handler R2 to R4 done in #579, R5 and R6 #910 to
#912; the `wide` run #583). What put the mix below budget: 12 of the last 20 work records were
not milestone work, mostly owner-routed and own-PR Worker sessions on process and design PRs
(#866 three times, #875, #896, #860, #859, #862, #902, #917, and #182), while the product
queue's exit-path head #796 was never readied. This run readied #796 and seven more product issues (#798, #802, #871, #881,
#910, #911, #912).
