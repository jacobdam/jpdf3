# QUEUE: the Planner's plan for the current milestone (ops/TICK.md §9, ADR 0011 §1)

Milestone: M1
Planned: 2026-11-30 (Planner run `planner due` at 02:44Z: the work mix is below 70%)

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
Empty. #567 (ADR 0021, PR #584) and #568 (ADR 0022, PR #585) merged on 2026-11-29. #658
(design, PR #659) is `blocked` and `owner-todo`.

## Ready, in pick order (step 10: lowest number first, dependencies closed)
No issue has a product `area:` label yet (#308, in `Ops`), so step 10 picks lowest number
first.
1. #446 miniz_oxide adapter (readied in this run: #565 is closed and the miniz_oxide 0.8.9
   audits are in `supply-chain/imports.lock` on main).
2. #513 Memory 4/11: jpdf-syntax onto jpdf-mem.
3. #526 Milestone close 2/3: next-session picks the Planner for an empty milestone.
4. #531 TICK §9 step 4 wording.
5. #543 Test strength: audit 0002 to 0004 boundary items.
6. #545 read_state() doc wording.
7. #552 jpdf-mem: try_filled and try_extend_from_slice never call Clone (readied in this
   run: jpdf-mem is on main since PR #551).
8. #555 Page tree: indirect /Kids, node types.
9. #556 Lexer: budget overshoot, 65-byte generation token.
10. #557 jpdf-cli: a newline in a path or flag.
11. #558 Trailer: null values not treated as absent.
12. #559 Test strength: parser and CLI behaviors no test pins.
13. #566 M1 gate: `smoke_probe_decrypt` needs a page-1 render (a proposal; strict lane).
14. #569 Own Hasher 1/2.
15. #571 Syntax: stream objects.
16. #587 Repair: the recovery report (ADR 0021 task 1; readied in this run).
17. #591 Arlington 2/2 part 2: COS object generator (readied in this run; #596 folded in).
18. #636 Arlington values: name rule and split_items depth tests (readied in this run).
19. #637 jpdf-mem: estimates, spec wording, wrapper tests (readied in this run; #597 folded
    in).
20. #639 Nightly issues: crash bodies (readied in this run).
21. #641 xtask cleanup, audit 0007 (readied in this run).
22. #657 shipped_reads: the real dep-info read path (readied in this run).
23. #661 FIFO and scan-read tests (readied in this run).
24. #720 Security handler: the encrypted-document typestate (ADR 0022 task 1, filed and
    readied in this run).

#555 to #559 were filed from the owner's interactive session (tagged, `human`); they are Worker
issues here, and rule a takes them only after an untagged owner comment (ADR 0011 §7).

## Waiting (labeled `ready`, a dependency still open)
- Filters and object access, in chain order: #572 (filter pipeline; #571) → #573 (LZW and
  predictors) → #574 (FlateDecode; also #446) → #575 (xref streams; also #571, #517) → #576
  (object streams; also #517).
- Repair: #577 (#571, #587) → #578 (#576, #577, #517); #588 (ADR 0021 task 2; #577).
- Security handler: #570 (Own Cipher; #569: the feature, spec and `Hasher` part 1 adds,
  ordered in this run) → #579 (#569, #570) → #580 → #581 (also #576, #574, #720, #517) → #590
  (recovery.md rows for jpdf-crypt's tolerances; ordered after #581 in this run).
- Memory (ADR 0017): #514 (#513), #515 (#514), #516 (#512, #514), #517 (#516), #518 (#517),
  #519 (#516), #520 (#515, #517). #512 is the owner's part (`owner-todo`).
- #26 Lexer allocation and object budget: waits for #513 (the code it changes; `Depends on:`
  added and readied in this run).
- Arlington: #592 (part 3; #591).
- Corpus tiers: #651 (#446) → #652 → #653 → #583 (the `wide` run); #654 (#651). #651 to #654
  readied in this run.

## In flight
- #658 Design: compiled-read gate cells, PR #659 (draft; `blocked`, `owner-todo`).

## Not workable now
- #20 Arlington umbrella: closes after #591 and #592.
- #22 Corpus tiers umbrella and #64 (Corpus tiers 2/2): close after #651 to #654.
- #455 Own Hasher and Cipher: umbrella of #569 and #570.
- #508 Milestone close (owner-endorsed): umbrella of #526 (M1) and #527 (`Ops`).
- #512: the owner's part (`owner-todo`).
- #700 to #703 and #705 (`stall`): diagnoses from retro 0004 for the Planner, no fix scope;
  they stay in M1 (§5 Discoveries term 5).
- #146: deferred (below).

## Folds and orders (step 2c)
- #597 folded into #637 (crates/jpdf-mem/src/lib.rs and specs/core/memory-charging.md).
- #596 folded into #591 (the generator decides the digit-led name rule in
  tools/arlington/src/values.rs and specs/tooling/arlington.md item 11).
- #590 ordered after #581 (`Depends on: #581`): it checks the recovery.md rows of the
  tolerances #720, #579, #580 and #581 add.
- #581 ordered after #720 (ADR 0022: #581 attaches its handler to task 1's typestate).
- #26 ordered after #513 (the lexer and object code #513 moves onto jpdf-mem).
- #570 ordered after #569 (its cipher goes behind #569's Cargo feature, extends #569's spec,
  and its fuzz target covers #569's `Hasher`).

## Filed in this run
- Step 1b: ADR 0022's tasks (the owner merged PR #585 before its window ended): #720 (task 1,
  M1, readied), #721 (task 2, M4), #722 (task 3, M4), sub-issues of #568.

## Sub-issues (step 2b)
#720 to #722 linked under #568. #591 and #592 sit under #20 and #651 to #654 under #22 (each
an umbrella of its part's issue); they stay there. #587 and #588 are under #567, #569 and
#570 under #455.

## Split maps (step 2)
Written in this run on #455 (for #569 and #570; the Cargo feature, the independent vector
check, the fuzz target and the side-channel statement were added to their bodies) and on #61
(for #591 and #592). #64's map was already there.

## Critical path
Opening real files (the gate's open rates and PLAN's 99.5% of qpdf) needs streams, filters,
cross-reference streams and object streams: #571 → #572 → #573 → #574 (with #446) → #575 →
#576, then repair #587 → #577 → #578. Since this run #575, #576, #578 and #581 also wait for
#517 (the latent #146 guard, below), so the open-rate path runs through the memory chain:
#513 → #514 → #516 (with the owner's #512) → #517. PLAN.md §8's `wide` criteria need the
shards and a run: #446 → #651 → #652 → #653 → #583. Decryption: #569 → #570 → #579 → #580 →
#581 (with #720). The decrypt criterion also needs #566's proposal and the owner's change to
`ops/judge/gates.toml`: as it stands, `smoke_probe_decrypt` scores a page-1 render, which is
M2 work.

## Design ahead (ADR 0011 §6)
M1 has a plan on main (2026-11-29), so this run files no design-ahead issue and pulls nothing
from `Ops` by overlap. Repair is covered by ADR 0021 (P11), encryption by ADR 0022 (P12),
decompression by P8 (ADR 0017) and P2.

## Deferred (step 1a)
- #146 (M1, `sev:high`, latent: parse heap high-water mark next to mmap-backed decode and
  raster buffers). Undefer when: #517 closed. #517 is open; no decode or raster buffer exists
  on main (crates/jpdf-filters is a 2-line crate root), so the failure path is still missing.
  Guard (step 1a, first applied in this run): #575, #576, #578 and #581, whose PRs decode
  streams on the jpdf-cli path, now name #517 on their `Depends on:` lines, each with a
  comment. #572 to #574 add decoders in jpdf-filters with no jpdf-cli caller, so they get no
  entry.
- #176 (no milestone, also `owner-todo`): Undefer when: the owner says to start it. No owner
  comment says so.
- #247 (`Ops`): Undefer when: a retro finds an issue group the Planner missed (ADR 0012 §3).
  Retros 0004 and 0005 are daily and count no groups; it doesn't hold.

## Work mix
work mix: 1 of the last 20 sessions on milestone work (5%; budget 70%)

Step 4a: PLAN.md §8's M1 row already has an issue for each item (lexer #556 and #26, objects
#571, xref #575, object streams #576, repair #577, #578, #587 and #588, filters #572 to #574,
the security handler #579 to #581 and #720), so this run adds none from it; it readied 19
issues, all in `ops/areas.toml`'s product areas (`tooling` included), #641 also touching one
process path (xtask/src/metrics.rs), and filed ADR
0022's tasks. No process issue left M1 for the budget: #526 holds M1's last step (term 1),
#531 has a `Pulled from Ops:` comment (term 6), #566 is the gate's (term 1), and the `stall`
issues stay (term 5).
