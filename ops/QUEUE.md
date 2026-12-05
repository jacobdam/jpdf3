# QUEUE: the Planner's plan for the current milestone (ops/tick/planner.md, ADR 0011 §1)

Milestone: M1
Planned: 2026-12-05 (owner-requested Planner run at 09:20Z, the first after ADR 0027)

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

**Scope of this run.** The owner asked for it while an owner interactive session works the
issues filed after the 02:11Z Planner run. This run left those alone: #796, #798, #802, #803,
#809, #810, #813, #815, #816, #817, #820, #821, #823 and #824 (ADR 0028's tasks), and #778 and
#262, which #817 and #816 were split from. It did not gate, label, fold or comment on them. A later Planner gates them once
that session is done.

## Design queue (step 6, before the ready list)
1. #793 Design: the judge's and guard's text scans over Rust source and lint config (milestone
   `Ops`, `ops-tier:3`). PR #795 (ADR 0026) is open.

## Override (rule i, ADR 0027 clause 5: before the capacity split)
A ready process-area issue in the current milestone is picked before either queue:
1. #782 m1-decrypt-probe proposal revision (`area:judge`, held in M1 by term 1, the decrypt
   gate). The pick counts as Ops. #759, the owner's apply (`owner-todo`), waits for it.

## Product queue, in pick order (rule i: `exit-path` first, then lowest number; dependencies closed)
`exit-path` (ADR 0027 clause 3) was labelled for the first time in this run, on 20 M1 issues:
the general filters #572 to #574, xref streams #575, object streams #576, repair #577, #578,
#587 and #588, the security handler #579 to #581 and #720, the `wide` run #583 with its shards
#651 to #653, #739 (duplicate keys and `/Encrypt null`: files qpdf opens and jpdf refuses),
#517 (named on #575's, #576's, #578's and #581's `Depends on:` lines, the latent #146 guard)
and #516 (named on #517's). #796 (stream objects, ADR 0025 task 1) is on the exit path too but
was left unlabelled (scope, above).

Exit path, workable now:
1. #516 Memory 7/11: jpdf-alloc's `Gauge`, the jpdf-cli install and its gate (#514 closed).
2. #579 Security handler 1/3: R2 to R4.
3. #587 Repair: the recovery report (ADR 0021 task 1).
4. #651 Corpus tiers 2/2 part 2/5: archive-member rows.
5. #720 Security handler: the encrypted-document typestate (ADR 0022 task 1).

Then the other product issues, lowest number first:
6. #515 Memory 6/11: `cargo xtask mem-lint` (#514 closed).
7. #591 Arlington 2/2 part 2: COS object generator.
8. #636 Arlington values: name rule and split_items depth tests.
9. #637 jpdf-mem: estimates, spec wording, wrapper tests.
10. #639 Nightly issues: crash bodies.
11. #641 xtask cleanup, audit 0007.
12. #657 shipped_reads: the real dep-info read path.
13. #661 FIFO and scan-read tests.
14. #730 arlington: the `--batch` header size check's one-past case.
15. #735 Page tree: indirect `/Kids` and `/Type` to a free entry or a generation mismatch.
16. #738 jpdf-cli: flag-name redaction leftovers.
17. #741 specs/cli/jpdf-cli.md: the #558 spec nits.
18. #750 Test strength: PR #749's round-3 near misses (#559 closed).
19. #765 syntax-memory spec item 5: the retry overlap sentence.
20. #769 Arlington not-shipped check 2, part 1/2 (ADR 0024 task 1).
21. #776 jpdf-backends flate memory admission tests, spec and TRACE text.

## Ops queue, in pick order (rule i: `ops-sev:high`, then `ops-tier:1`, then `ops-tier:2`)
None of these had `ready` after ADR 0027 task 3 tiered them; this run readied the 24 workable
ones filed before 02:11Z. #427 (`ops-tier:2`) was already ready.
- `ops-sev:high` (the ops-security track; protected fixes go through `ops/proposals/`): #182
  guard rules on raw text, #193 driver and launcher hardening 4, #252 judge-verdict cache
  scope, #320 colon-refspec push, #630 `/Hold` read as `/release`, #631 design-window
  `/approve` binding.
- `ops-tier:1`: #328 metrics light-lane PRs, #482 metrics R13 part 1, #539 driver idle
  back-off (proposal), #640 metrics and dashboard fixes, #663 ADR task sizing, #689 repeat-pick
  alarm for owner-routed picks, #753 probe ids stable across corpus changes (proposal), #754
  m1-decrypt-probe reference cases without qpdf.
- `ops-tier:2`: #371 dashboard cleanup test, #377 `/approve` reply wording, #394 status fixture
  comment, #427 proposal life cycle text, #527 m0 pre-close checklist record, #534 TICK
  rewrap, #708 TICK §0 reaction text (the owner applied guard-reactions in PR #762), #733
  LESSONS.md wording, #786 the close bullet's rule-a path.

## Waiting (labeled `ready`, a dependency still open)
- Filters and object access, in chain order: #572 (filter pipeline; #796) → #573 (LZW and
  predictors) → #574 (FlateDecode) → #575 (xref streams; also #796, #517) → #576 (object
  streams; also #517).
- Repair: #577 (#796, #587) → #578 (#576, #577, #517); #588 (#577).
- Security handler: #579 (ready above) → #580 → #581 (also #576, #574, #720, #517) → #590
  (#581).
- Memory (ADR 0017): #517 (#516), #518 (#517), #519 (#516), #520 (#515, #517).
- Arlington: #592 (#591); #770 (#769).
- Corpus tiers: #652 (#651) → #653 → #583 (the `wide` run); #654 (#651).
- #739 Dict::get duplicate keys (`exit-path`): waits for #587.
- Ops: #483 and #484 (metrics R13 parts 2 and 3) wait for #482.

## In flight
- #793 Design: Rust-source text scans, PR #795.

## Not workable now
- #20 Arlington umbrella: closes after #591 and #592.
- #22 Corpus tiers umbrella and #64 (Corpus tiers 2/2): close after #651 to #654.
- #455 Own Hasher and Cipher: umbrella of #569 and #570, both closed; nothing left to pick.
- #508 Milestone close (owner-endorsed, `Ops`): umbrella of #527; #525 and #526 are closed.
- #748 (`Ops`, `ops-tier:2`): CLAUDE.md's `thiserror` convention against the hand-written
  error enums. CLAUDE.md is the owner's to change: this run added `owner-todo` with the
  question (reword the convention, or adopt `thiserror` after its admission).
- #700 to #703 and #705 (`stall`, `Ops`, `ops-tier:1`): retro 0004's diagnoses, no fix scope
  (ops/tick/retro.md step 2). Each needs a fix decided before it can be worked. ops/tick/retro.md step 2 files
  them without `ready` and with no skip label, so ADR 0027's success check 2 (an unready
  tiered issue with its dependencies closed) counts each one; that clash predates this run.
- `owner-todo` in `Ops`, the owner's turn: #263 (`ops-sev:high`, edited review bodies in the
  owner feed) and #668 (`human`, the owner feed: finish ADR 0020 first).
- #759: the owner's apply (`owner-todo`), waiting for #782.
- #146, #725, #176 and #247: deferred (below).

## Folds and orders (step 2c)
This run: no fold or order. Among the issues filed before 02:11Z, nothing changed that the
02:11Z run had not compared; the newer issues were left out (scope, above).
Earlier runs: #750 after #559; #745 after #793; #572, #575 and #577 re-pointed from #571 to
the stream-objects task (#796 since ADR 0025 merged); #739 and #741 after #558, #739 after
#559 and #587; #597 folded into #637, #596 into #591; #590 after #581, #581 after #720, #570
after #569.

## Pulled from Ops (step 2)
- #547 (closed), by audit 0007's ask.
- #745 was pulled by audit 0008's ask at 02:11Z. ADR 0027 task 3 (#806) then graded it product
  `security`, `sev:medium`, and moved it to M10 (its comment of 07:23Z).

## Critical path
Opening real files (the gate's open rates and PLAN's 99.5% of qpdf) needs streams, filters,
cross-reference streams and object streams: stream objects #796 → #572 → #573 → #574 → #575 →
#576, then repair #587 → #577 → #578. #575, #576, #578 and #581 also wait for #517 (the latent
#146 guard), so the open-rate path runs through the memory chain #516 → #517. PLAN.md §8's
`wide` criteria need the shards and a run: #651 → #652 → #653 → #583. Decryption: #579 → #580
→ #581 (with #720). The decrypt criterion also needs #782's revision of the m1-decrypt-probe
proposal and the owner's apply (#759): as `ops/judge/gates.toml` stands,
`smoke_probe_decrypt` scores a page-1 render, which is M2 work.

## Design ahead (ADR 0011 §6)
M1 has a plan on main, so this run files no design-ahead issue. Repair is covered by ADR 0021
(P11), encryption by ADR 0022 (P12), decompression by P8 (ADR 0017) and P2, tolerances by ADR
0025 (P14).

## Deferred (step 1a)
- #146 (M1, `sev:high`, latent: parse heap high-water mark next to mmap-backed decode and
  raster buffers). Undefer when: #517 closed. #517 is open, and no decode or raster buffer is on
  the jpdf-cli path yet (the 02:11Z run's check; nothing merged since puts one there). Guard:
  #575, #576, #578 and #581 name #517 on their `Depends on:` lines. The 24 Ops issues readied
  in this run put no stream decode on the jpdf-cli path, so none gets an entry.
- #176 (no milestone, also `owner-todo`): Undefer when: the owner says to start it. No owner
  comment says so.
- #247 (`Ops`, `ops-tier:1`): Undefer when: a retro finds an issue group the Planner missed
  (ADR 0012 §3). Retro 0007 counted 0 missed groups; it doesn't hold. It also carries `ready`
  from before its deferral; the scheduler skips `deferred` issues, so the label is inert.
- #725 (M1): Undefer when: a PR or issue proposes a miniz_oxide version newer than 0.8.9. No
  open PR or issue does.

## Work mix
work mix: 14 of the last 20 work records on milestone work (70%; budget 70%)

At the budget, so step 4a adds nothing. ADR 0027's split reads n=12, o=4: Ops is not due.
