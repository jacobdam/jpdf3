# QUEUE: the Planner's plan for the current milestone (ops/TICK.md §9, ADR 0011 §1)

Milestone: M1
Planned: 2026-12-04 (Planner run `planner due` at 16:10Z: the work mix is below 70%)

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

## Design queue (step 6, before the ready list)
Empty. #658 (design, PR #659) is `owner-todo` (in flight, below).

## Ready, in pick order (step 10: lowest number first, dependencies closed)
No issue has a product `area:` label yet (#308, in `Ops`), so step 10 picks lowest number
first.
1. #547 Judge policy: require clippy::arithmetic_side_effects in REQUIRED_CLIPPY (pulled from
   `Ops` and readied in this run, audit 0007's ask; a proposal, strict lane).
2. #559 Test strength: parser and CLI behaviors no test pins.
3. #566 M1 gate: `smoke_probe_decrypt` needs a page-1 render (a proposal; strict lane).
4. #569 Own Hasher 1/2.
5. #571 Syntax: stream objects.
6. #587 Repair: the recovery report (ADR 0021 task 1).
7. #591 Arlington 2/2 part 2: COS object generator.
8. #636 Arlington values: name rule and split_items depth tests.
9. #637 jpdf-mem: estimates, spec wording, wrapper tests.
10. #639 Nightly issues: crash bodies.
11. #641 xtask cleanup, audit 0007.
12. #651 Corpus tiers 2/2 part 2/5: archive-member rows (its dependencies #650 and #446 are
    closed now).
13. #657 shipped_reads: the real dep-info read path.
14. #661 FIFO and scan-read tests.
15. #720 Security handler: the encrypted-document typestate (ADR 0022 task 1).
16. #730 arlington: the `--batch` header size check's one-past case (readied in this run).
17. #735 Page tree: indirect `/Kids` and `/Type` to a free entry or a generation mismatch
    (readied in this run; #555 is closed).
18. #738 jpdf-cli: flag-name redaction leftovers (readied in this run).

#558 and #559 were filed from the owner's interactive session (tagged, `human`); they are
Worker issues here, and rule a takes them only after an untagged owner comment (ADR 0011 §7).

## Waiting (labeled `ready`, a dependency still open)
- Filters and object access, in chain order: #572 (filter pipeline; #571) → #573 (LZW and
  predictors) → #574 (FlateDecode) → #575 (xref streams; also #571, #517) → #576 (object
  streams; also #517).
- Repair: #577 (#571, #587) → #578 (#576, #577, #517); #588 (ADR 0021 task 2; #577).
- Security handler: #570 (Own Cipher; #569) → #579 (#569, #570) → #580 → #581 (also #576,
  #574, #720, #517) → #590 (recovery.md rows for jpdf-crypt's tolerances; #581).
- Memory (ADR 0017): #514 (#513), #515 (#514), #516 (#512, #514), #517 (#516), #518 (#517),
  #519 (#516), #520 (#515, #517). #512 is the owner's part (`owner-todo`).
- #26 Lexer allocation and object budget: waits for #513.
- Arlington: #592 (part 3; #591).
- Corpus tiers: #652 (#651, ready above) → #653 → #583 (the `wide` run); #654 (#651).
- #739 Dict::get duplicate keys: waits for #558 (PR #740 changes `Dict::get`), #559 (item 1
  pins its first-wins answer) and #587 (ADR 0021 task 1 adds the recovery.md rows and kinds
  its rule needs). #741 the #558 spec nits: waits for #558 (PR #740 adds the lines it
  fixes). Both ordered and readied in this run.

## In flight
- #513 Memory 4/11, PR #726 (draft; `blocked`, `owner-todo`).
- #558 Trailer null values, PR #740 (draft; `owner-todo`).
- #658 Design: compiled-read gate cells, PR #659 (`owner-todo`): the owner's 2026-11-30
  answer (option 1) is applied in d564caa, and its "ready for owner" notice of 2026-12-04
  15:22Z starts the 24-hour window, after which the PR merges and its tasks are filed.

## Not workable now
- #20 Arlington umbrella: closes after #591 and #592.
- #22 Corpus tiers umbrella and #64 (Corpus tiers 2/2): close after #651 to #654.
- #455 Own Hasher and Cipher: umbrella of #569 and #570.
- #508 Milestone close (owner-endorsed): umbrella of #527 (`Ops`); its M1 part #526 is closed.
- #512: the owner's part (`owner-todo`).
- #700 to #703 and #705 (`stall`): diagnoses from retro 0004 for the Planner, no fix scope;
  they stay in M1 (§5 Discoveries term 5). Retro 0006 saw no new case.
- #146: deferred (below).

## Folds and orders (step 2c)
This run: no fold. #739 and #741 ordered after #558 (`Depends on: #558`, each with a comment):
#558 has an open PR, so neither can be folded into it. #739 also ordered after #559 (its
item 1 pins `Dict::get`'s first-wins answer; #559 is labeled `human`, so not folded, and
both got a comment) and after #587 (the recovery.md rows its rule needs). Earlier runs: #597 folded into #637,
#596 into #591; #590 after #581, #581 after #720, #26 after #513, #570 after #569.

## Pulled from Ops (step 2)
- #547, by audit 0007's ask of 2026-11-29 (a tagged `Audit 0007 asks the Planner to pull this
  into M1` comment): it guards M1's merged workspace deny of `clippy::arithmetic_side_effects`
  at the judge. No owner statement on the issue is newer.

## Critical path
Opening real files (the gate's open rates and PLAN's 99.5% of qpdf) needs streams, filters,
cross-reference streams and object streams: #571 → #572 → #573 → #574 → #575 → #576, then
repair #587 → #577 → #578. #575, #576, #578 and #581 also wait for #517 (the latent #146
guard, below), so the open-rate path runs through the memory chain: #513 (blocked: PR #726
escalated to the owner) → #514 → #516 (with the owner's #512) → #517. PLAN.md §8's `wide` criteria need the shards and a
run: #651 → #652 → #653 → #583. Decryption: #569 → #570 → #579 → #580 → #581 (with #720). The
decrypt criterion also needs #566's proposal and the owner's change to `ops/judge/gates.toml`:
as it stands, `smoke_probe_decrypt` scores a page-1 render, which is M2 work.

## Design ahead (ADR 0011 §6)
M1 has a plan on main, so this run files no design-ahead issue and pulls nothing from `Ops` by
overlap. Repair is covered by ADR 0021 (P11), encryption by ADR 0022 (P12), decompression by
P8 (ADR 0017) and P2.

## Deferred (step 1a)
- #146 (M1, `sev:high`, latent: parse heap high-water mark next to mmap-backed decode and
  raster buffers). Undefer when: #517 closed. #517 is open. #446 put a Flate decoder on main
  (crates/jpdf-backends/src/flate.rs), but neither jpdf-cli nor jpdf-engine (nor jpdf-syntax
  or jpdf-cos) depends on jpdf-backends, and crates/jpdf-filters is still a 2-line crate root,
  so no decode or raster buffer is on the jpdf-cli path: the failure path is still missing. Guard: #575, #576, #578 and #581, whose PRs decode streams on the jpdf-cli path,
  name #517 on their `Depends on:` lines. The issues readied in this run (#547, #730, #735,
  #738, #739, #741) decode no stream, so none gets an entry.
- #176 (no milestone, also `owner-todo`): Undefer when: the owner says to start it. No owner
  comment says so.
- #247 (`Ops`): Undefer when: a retro finds an issue group the Planner missed (ADR 0012 §3).
  Retro 0006 is daily and counts no groups; it doesn't hold.
- #725 (M1, deferred in this run): Undefer when: a PR or issue proposes a miniz_oxide version
  newer than 0.8.9. Its body says to revisit it at the next bump (admission rule 5), and no
  failure is known.

## Work mix
work mix: 10 of the last 20 sessions on milestone work (50%; budget 70%)

Step 4a: PLAN.md §8's M1 row already has an issue for each item (lexer #26, objects #571, xref
#575, object streams #576, repair #577, #578, #587 and #588, filters #572 to #574, the
security handler #579 to #581 and #720), so this run adds none from it. Eighteen issues are
ready, #571, #569, #587 and #720 on the open-rate and decryption paths among them; retro 0006
counts 9 of the period's 23 sessions as process work (and 9 as product), so the mix is low for want of
picks, not of ready product work.
No process issue left M1 for the budget: #547 was pulled by an audit (term 6 now holds it),
#566 is the gate's (term 1), and the `stall` issues stay (term 5).
