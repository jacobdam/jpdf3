# QUEUE: the Planner's plan for the current milestone (ops/tick/planner.md, ADR 0011 §1)

Milestone: M1
Planned: 2026-12-05 (Planner run `planner due` at 02:11Z: the work mix is below 70%)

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
1. #793 Design: the judge's and guard's text scans over Rust source and lint config miss
   lexical variants (filed and readied in this run, step 2a; milestone `Ops`). The group: the
   lint-policy chain #105 → #547 → #747 with #745, the Rust-lexer scan chain #511 → #554 →
   #645, and #783's CX.11 (the one-pass Rust lexer misreads an edition-2024 raw C string;
   added by a comment on #793). Retro 0007 counted two groups as forming: the lexer chain
   (its 7-day clock ends 2026-12-06) and a wider judge-policy group (2026-12-11) that also
   lists #633, #753, #778 and #783. #793 covers the text scans of that group; #633 (security
   gate labels), #753 (probe ids), #778 (records fast path, case-alias paths, build
   directories) and #783's other items are not scans of Rust source or lint config, so they
   stay outside it.

#757 (design, PR #758) is `owner-todo` (in flight, below).

## Ready, in pick order (step 10: lowest number first, dependencies closed)
No issue has a product `area:` label yet (#308, in `Ops`), so step 10 picks lowest number
first.
1. #26 Lexer allocation and object budget (its dependency #513 is closed now).
2. #514 Memory 5/11: jpdf-cos, jpdf-engine, jpdf-cli and jpdf-traits onto jpdf-mem (#513 is
   closed now).
3. #579 Security handler 1/3: R2 to R4 (#569 and #570 are closed now).
4. #587 Repair: the recovery report (ADR 0021 task 1).
5. #591 Arlington 2/2 part 2: COS object generator.
6. #636 Arlington values: name rule and split_items depth tests.
7. #637 jpdf-mem: estimates, spec wording, wrapper tests.
8. #639 Nightly issues: crash bodies.
9. #641 xtask cleanup, audit 0007.
10. #651 Corpus tiers 2/2 part 2/5: archive-member rows.
11. #657 shipped_reads: the real dep-info read path.
12. #661 FIFO and scan-read tests.
13. #720 Security handler: the encrypted-document typestate (ADR 0022 task 1).
14. #730 arlington: the `--batch` header size check's one-past case.
15. #735 Page tree: indirect `/Kids` and `/Type` to a free entry or a generation mismatch.
16. #738 jpdf-cli: flag-name redaction leftovers.
17. #741 specs/cli/jpdf-cli.md: the #558 spec nits (#558 is closed now).
18. #765 syntax-memory spec item 5: the retry overlap sentence (readied in this run; spec text
    only).
19. #769 Arlington not-shipped check 2, part 1/2: the 12 configuration cells as a type (ADR
    0024 task 1; readied in this run).
20. #776 jpdf-backends flate memory admission tests, spec and TRACE text (audit 0008; readied
    in this run).
21. #782 m1-decrypt-probe proposal: a probe per encryption revision and a decrypted value
    (audit 0008; readied in this run; a proposal, strict lane; kept in M1 by ops/tick/record.md Discoveries
    term 1, the gate). #759, the owner's apply, waits for it (its comment asks the owner to).

#559 (tagged, `human`) is `owner-todo` and `blocked`: PR #749 waits for the owner after its
last check, and the owner's "Accept the resolution" is routed into it.

## Waiting (labeled `ready`, a dependency still open)
- Stream objects: the old issue #571 was folded on 2026-12-04 into the design issue #757 (its
  scope is ADR 0025 task 1, PR #758, filed when the design is accepted). #572, #575 and #577
  named #571 on their `Depends on:` lines, which a not-planned close satisfied; this run
  replaced it with #757 on each (with a comment). Once task 1 is filed, a Planner names it
  there instead.
- Filters and object access, in chain order: #572 (filter pipeline; #757) → #573 (LZW and
  predictors) → #574 (FlateDecode) → #575 (xref streams; also #757, #517) → #576 (object
  streams; also #517).
- Repair: #577 (#757, #587) → #578 (#576, #577, #517); #588 (ADR 0021 task 2; #577).
- Security handler: #579 (ready above) → #580 → #581 (also #576, #574, #720, #517) → #590
  (recovery.md rows for jpdf-crypt's tolerances; #581).
- Memory (ADR 0017): #515 (#514), #516 (#514), #517 (#516), #518 (#517), #519 (#516), #520
  (#515, #517). The owner's #512 is closed: PR #767 put `crates/jpdf-alloc` with `CappedAlloc`
  in the protected `sys.rs` on main, so #516's remaining scope is the `Gauge` impl, the
  jpdf-cli install, the dependency gate and the tests (a comment on #516 says so).
- Arlington: #592 (part 3; #591); #770 (ADR 0024 task 2; #769; readied in this run).
- Corpus tiers: #652 (#651, ready above) → #653 → #583 (the `wide` run); #654 (#651).
- #739 Dict::get duplicate keys: waits for #559 and #587.
- #745 Judge policy: lint-group allows (pulled from `Ops` in this run, audit 0008's ask;
  readied, and ordered after the design #793).
- #750 Test strength: PR #749's round-3 near misses (readied in this run; ordered after #559,
  whose PR adds the tests it strengthens).

## In flight
- #559 Test strength, PR #749 (draft; `blocked`, `owner-todo`).
- #757 Design: tolerance shapes, PR #758 (`owner-todo`): the owner's "Option 2" on #757 is
  routed into the PR, which applied it (b97515a); its 24-hour window started with the "ready
  for owner" comment on #757 at 2026-12-05T01:53Z and ends 2026-12-06T01:53Z, after which the
  PR merges and ADR 0025's tasks are filed (unless the owner holds it).

## Not workable now
- #20 Arlington umbrella: closes after #591 and #592.
- #22 Corpus tiers umbrella and #64 (Corpus tiers 2/2): close after #651 to #654.
- #455 Own Hasher and Cipher: umbrella of #569 and #570, both closed now, so no open part
  of it is left to pick.
- #508 Milestone close (owner-endorsed): umbrella of #527 (`Ops`); its M1 part #526 is closed.
- #759: the owner's part (`owner-todo`), waiting for #782's revision.
- #700 to #703 and #705 (`stall`): diagnoses from retro 0004 for the Planner, no fix scope;
  they stay in M1 (ops/tick/record.md Discoveries term 5).
- #146 and #725: deferred (below).

## Folds and orders (step 2c)
This run: no fold. #750 ordered after #559 (`Depends on: #559`, comments on both): it
strengthens the tests PR #749 adds, and #559 is labeled `human` with an open PR, so it can't
be folded. #745 ordered after #793 (`Depends on: #793`): the design decides how a lint-config
scan is shown complete. Stale text: #572, #575 and #577 (`Depends on: #571` → #757, above),
#516 (its crate is on main, comment), #427 (its body says M0; it is in `Ops`, comment).
Earlier runs: #739 and #741 after #558, #739 after #559 and #587; #597 folded into #637, #596
into #591; #590 after #581, #581 after #720, #26 after #513, #570 after #569.

## Pulled from Ops (step 2)
- #547 (closed), by audit 0007's ask.
- #745, by audit 0008's ask of 2026-12-04T22:16Z (a tagged `Audit 0008 asks the Planner to
  pull this into M1` comment): a lint-group allow reaches M1's merged
  `arithmetic_side_effects` deny. No owner statement on the issue is newer.

## Critical path
Opening real files (the gate's open rates and PLAN's 99.5% of qpdf) needs streams, filters,
cross-reference streams and object streams: stream objects (ADR 0025 task 1, filed when PR #758's
24-hour window ends, 2026-12-06T01:53Z) → #572 → #573 → #574 → #575 → #576, then repair #587 → #577 →
#578. #575, #576, #578 and #581 also wait for #517 (the latent #146 guard, below), so the
open-rate path runs through the memory chain: #514 → #516 → #517. PLAN.md §8's `wide`
criteria need the shards and a run: #651 → #652 → #653 → #583. Decryption: #579 → #580 →
#581 (with #720). The decrypt criterion also needs #782's revision of the m1-decrypt-probe
proposal and the owner's apply (#759): as `ops/judge/gates.toml` stands, `smoke_probe_decrypt`
scores a page-1 render, which is M2 work.

## Design ahead (ADR 0011 §6)
M1 has a plan on main, so this run files no design-ahead issue and pulls nothing from `Ops` by
overlap. Repair is covered by ADR 0021 (P11), encryption by ADR 0022 (P12), decompression by
P8 (ADR 0017) and P2, tolerances by ADR 0025 once it merges (PR #758).

## Deferred (step 1a)
- #146 (M1, `sev:high`, latent: parse heap high-water mark next to mmap-backed decode and
  raster buffers). Undefer when: #517 closed. #517 is open. Neither jpdf-cli nor jpdf-engine
  (nor jpdf-syntax or jpdf-cos) depends on jpdf-backends or jpdf-alloc, and
  crates/jpdf-filters is still a 2-line crate root, so no decode or raster buffer is on the
  jpdf-cli path: the failure path is still missing. Guard: #575, #576, #578 and #581, whose
  PRs decode streams on the jpdf-cli path, name #517 on their `Depends on:` lines. The issues
  readied in this run (#745, #750, #765, #769, #770, #776, #782) put no stream decode on the
  jpdf-cli path (#776 tests jpdf-backends' Flate adapter, which jpdf-cli doesn't depend on),
  so none gets an entry.
- #176 (no milestone, also `owner-todo`): Undefer when: the owner says to start it. No owner
  comment says so.
- #247 (`Ops`): Undefer when: a retro finds an issue group the Planner missed (ADR 0012 §3).
  Retro 0007 (weekly) counted 0 missed groups; it doesn't hold.
- #725 (M1): Undefer when: a PR or issue proposes a miniz_oxide version newer than 0.8.9.
  Cargo.lock still pins 0.8.9; it doesn't hold.

## Work mix
work mix: 11 of the last 20 sessions on milestone work (55%; budget 70%)

Step 4a: PLAN.md §8's M1 row already has an issue for each item (lexer #26, objects: ADR 0025
task 1 once filed, xref #575, object streams #576, repair #577, #578, #587 and #588, filters
#572 to #574, the security handler #579 to #581 and #720), so this run adds none from it.
Twenty-one issues are ready, three of them newly unblocked product work on the critical paths
(#26, #514, #579), so the mix is low for want of picks, not of ready product work. No process
issue left M1 for the budget: #745 was pulled by an audit (term 6 now holds it), #782 is the
gate's (term 1), and the `stall` issues stay (term 5).
