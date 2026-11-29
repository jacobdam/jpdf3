# QUEUE: the Planner's plan for the current milestone (ops/TICK.md §9, ADR 0011 §1)

Milestone: M1
Planned: 2026-11-29 (Planner run `planner due` at 00:03Z: M1 had no plan on main, and the work mix is below 70%)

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
Filed in this run (step 3, design ahead; `design` and `ready`):
1. #567 Design: lenient reading and repair in the syntax layer (also step 2a: the open
   jpdf-syntax and jpdf-cos group #26, #545, #555, #556, #558, #559). Repair 1/2 (#577) waits
   for it.
2. #568 Design: the standard security handler trust boundary. Security handler 1/3 (#579) waits
   for it.

## Ready, in pick order (step 10: lowest number first, dependencies closed)
No issue has a product `area:` label yet (#308, now in `Ops`), so step 10 picks lowest number
first.
1. #61 Arlington 2/2: valid and boundary test-object generator. Its `Depends on:` line named
   its own umbrella #20, which closes after it, so it could never be picked; changed to none in
   this run.
2. #64 Corpus tiers 2/2: regress sampling and the `wide` shards (moved from M2 in this run:
   PLAN.md §8's M1 exit criteria run on `wide`).
3. #225 Arlington not-shipped check 2: dep-info of shipped crates.
4. #229 Arlington scan and fsio tests: round-4 minors and nits of PR #227.
5. #424 ADR 0014 task 2: cargo xtask protected-tests on steps.rs (pulled from `Ops` in this
   run, step 3: #425 and #426 build on it).
6. #480 ADR 0018 task 1: the daily retro term (pulled from `Ops` in this run, step 3).
7. #526 Milestone close 2/3: next-session picks the Planner for an empty milestone (term 1,
   M1's close stage; retro 0003).
8. #531 TICK §9 step 4 wording (pulled from `Ops` in this run, step 3).
9. #543 Test strength: audit 0002 to 0004 boundary items (split from #87).
10. #545 read_state() doc wording (R5.1 of PR #542).
11. #555 Page tree: indirect /Kids, node types.
12. #556 Lexer: budget overshoot, 65-byte generation token.
13. #557 jpdf-cli: a newline in a path or flag breaks the one-line stderr rule.
14. #558 Trailer: null values not treated as absent.
15. #559 Test strength: parser and CLI behaviors no test pins.
16. #561 ADR 0020 task 1: next-session owner routes (pulled from `Ops` in this run, step 3:
    it changes next_session.rs, as #526 does).
17. #566 M1 gate: `smoke_probe_decrypt` needs a page-1 render (a proposal; strict lane).
18. #569 Own Hasher 1/2 (MD5, SHA-1, SHA-256/384/512; split from #455).
19. #570 Own Cipher 2/2 (RC4, AES-128/256 CBC; split from #455).
20. #571 Syntax: stream objects.

#555 to #559 were filed from the owner's interactive session (tagged, `human`); they are Worker
issues here, and rule a takes them only after an untagged owner comment (ADR 0011 §7).

## Waiting (labeled `ready`, a dependency still open)
- Filters and object access, in chain order: #572 (filter pipeline; #571) → #573 (LZW and
  predictors) → #574 (FlateDecode; also #446) → #575 (xref streams; also #571) → #576 (object
  streams).
- Repair: #577 (#567, #571) → #578 (#576, #577).
- Security handler: #579 (#568, #569, #570) → #580 → #581 (also #576, #574).
- Memory (ADR 0017): #512 (#511), #513 (#510), #514 (#513), #515 (#514), #516 (#512, #514),
  #517 (#516), #518 (#517), #519 (#516), #520 (#515, #517).
- #425 and #426 (ADR 0014 tasks 3 and 4, pulled from `Ops` in this run by their overlap with
  #515, #517 and #518) wait for #424 (pulled in this run too).
- #562 (ADR 0020 task 2, pulled from `Ops`) waits for #561.
- #583 (the `wide` run for M1's exit criteria, filed in this run) waits for #64.

## In flight
- #510 Memory 1/11, PR #551 (draft; `owner-todo`).
- #511 Memory 2/11, PR #553 (draft; `blocked`, `owner-todo`).

## Not workable now
- #20 Arlington umbrella: closes after #61.
- #22 Corpus tiers umbrella: closes after #64 (moved to M1 with it).
- #26 Lexer per-name allocation and object budget: two changes to the code #513 migrates onto
  jpdf-mem, and its budget half is a repair and limits question for #567. Revisit once #513
  and #567 are done.
- #446 miniz_oxide adapter: its `Depends on:` issue #445 is closed, but the imported audits are
  not in `supply-chain/imports.lock` on main. The owner part is #565 (filed in this run,
  `owner-todo`).
- #455 Own Hasher and Cipher: split in this run into #569 and #570; it is their umbrella.
- #508 Milestone close (owner-endorsed): umbrella of #526 (M1) and #527 (`Ops`).
- #549 and #565: the owner's parts (`owner-todo`). #549 (drop the `isrg` import) stays in M1
  under retro 0003's term 1 reading for #442: the two `supply-chain/imports.lock` proposals
  change the same file, and their order decides the lock that #446 needs.
- #552 jpdf-mem regression test: jpdf-mem is not on main until PR #551 (#510) merges.
- #146: deferred (below).

## Moves in this run
- #57 (JPEG 2000 bit depths) → M2: images are M2 work (#448).
- #64 and its umbrella #22 → M1 from M2 (the `wide` shards; PLAN.md §8's M1 exit criteria).
- #527, #308, #248 → `Ops` (process; no term holds now that M1 is current; retro 0003 left
  them to the Planner). #248 lost `ready`.
- #424, #425, #426, #480, #531, #561, #562 → M1 from `Ops` (overlap pull, step 3), each with
  a `Pulled from Ops:` comment.
- #550 closed (as not planned; its comment says it duplicates #549).

## Filed in this run
- Step 1b: ADR 0020's tasks #561, #562, #563, #564 (`Ops`, sub-issues of #529; the owner
  merged PR #530 before its window ended, so no design-window session filed them).
- Step 3: #567, #568 (design). Step 4a (product, PLAN.md §8's M1 row): #571 to #581, and
  #569, #570 as #455's parts.
- #565 (owner: apply ops/proposals/vet-imports-miniz-oxide.md), #566 (the M1 gate's decrypt
  probe), #583 (the `wide` run for PLAN.md §8's M1 exit criteria).

## Sub-issues (step 2b)
#61 is now linked under #20, and #569, #570 under #455, #561 to #564 under #529. Already
linked: #510 to #520 under #236, #526 and #527 under #508, #543 under #87, #480 under #463,
#425 and #426 under #420.

## Critical path
Opening real files (the gate's open rates and PLAN's 99.5% of qpdf) needs streams, filters,
cross-reference streams and object streams: #571 → #572 → #573 → #574 → #575 → #576, then
repair #577 → #578. PLAN.md §8's `wide` criteria (0 panics or timeouts, 99.5% of what qpdf
opens) need the shards and a run that measures them: #64 → #583. #574 waits for #446, which waits for the owner's #565. Decryption needs
#569 and #570 → #579 → #580 → #581. The decrypt criterion also needs #566's proposal and the
owner's change to `ops/judge/gates.toml`: as it stands, `smoke_probe_decrypt` scores a page-1
render, which is M2 work. The memory chain (#510 to #520) runs next to it; #146 closes with
#517.

## Design ahead (ADR 0011 §6)
M1's cross-cutting concerns:
- Repair and lenient reading: no principle → #567.
- Encryption (passwords, key material, what is decrypted, weak ciphers on read): no principle →
  #568.
- Decompression (memory and work of filter chains): covered by P8 (ADR 0017) and P2 with
  specs/core/decode-work-limits.md; no design issue.

## Deferred (step 1a)
- #146 (M1, `sev:high`, latent: parse heap high-water mark next to mmap-backed buffers).
  Undefer when: #517 closed. #517 is open; no decode or raster buffer exists on main
  (crates/jpdf-filters is an empty crate root), so the failure path is still missing.
- #176 (no milestone, also `owner-todo`): Undefer when: the owner says to start it. No owner
  comment says so.
- #247 (`Ops`): Undefer when: a retro finds an issue group the Planner missed (ADR 0012 §3).
  Retro 0003 (docs/retros/0003.md, 2026-11-28) found none past its 7 days.

## Work mix
work mix: 4 of the last 20 sessions on milestone work (20%; budget 70%)

Step 4a added 11 product issues from PLAN.md §8's M1 row (#571 to #581), 1 of them workable
now (#571); the other 10 wait in the chains above. Step 2 split #455 into #569 and #570 (both
workable) and moved #64 in from M2. No process issue was moved out of M1 for the budget
besides the step 2 moves above.
