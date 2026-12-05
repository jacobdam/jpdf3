## 06:40 UTC #805 ADR 0027 task 2: TICK and AUTOMATION text for the capacity split, the queues and the ops-security track
- Session: none (the owner's interactive session; ADR 0027 task 2, #805, worked with the loop halted)
- Picked: ADR 0027's Bootstrap order (#308, then #805), in the owner's interactive session of 2026-12-05.
- Did: ops/TICK.md: rule d's ops terms and its track test (ADR 0027 clause 7); rule i rewritten to the override, the split from `[capacity]`, the product queue (`exit-path` first) and the Ops queue (`ops-sev:high`, tier 1, tier 2), marked as taking effect with #807; §4 step 4's deferral of an ops security finding; §5 Discoveries (terms 2 and 5 gone, term 6 only an audit's or a retro's ask, the four `Ops` labels and their definitions), the `work mix ≥ 70%` deferral form retired; §6 the audit reads ADR 0027's labels; §7 stall issues in `Ops` with `ops-tier:1`, the open `ops-sev:high` ages, ADR 0027's success check in the weekly part; §9 step 2 (the Planner gates the Ops queue, sets `exit-path`, tiers `Ops` issues; pulls narrowed), step 3 (the overlap pull removed), step 4a (no process deferral for the budget). AUTOMATION.md §4 and §7. Status notes on ADRs 0009, 0011, 0012, 0018 and 0019. Created the labels `ops-tier:1`, `ops-tier:2`, `ops-tier:3`, `ops-security`, `ops-sev:critical`, `ops-sev:high`, `ops-sev:medium`, `ops-sev:low` and `exit-path`.
- Result: strict-lane PR (security severity and rule d's order, ADR 0012 §1).
- Cost: about 6% of context; review rounds see the PR; regraded 0, overturned 0; deferred: none
- Codex: skipped (no crates/ or tools/ path)
- Lesson: none new
- Ignored: none
