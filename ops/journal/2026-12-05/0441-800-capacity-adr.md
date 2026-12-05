## 04:41 UTC #800 ADR 0027: worker capacity split 3 product : 1 Ops, exit path first, ops security its own track
- Session: none (the owner's interactive session; Design: technical work on design issue #800, ops/TICK.md §8 output 2)
- Picked: the owner asked for #800 in the interactive session. #800 is tagged and has no untagged owner comment yet, so the loop doesn't read it as an instruction; the owner was asked to post one (ADR 0011 §7).
- Did: re-measured #800's premise from the journal records on main before designing (2026-11-29 to 12-05, 119 sessions): owner instructions 64 (32 no-change repeat picks, since fixed by #667/#668), `worker ready` 24 (7 on process issues, 9 on product follow-ups, 7 on M1's exit path, 1 on the gate's measurement), rule d 3 (all ops subjects graded `sev:high`), 29 sessions touching product paths, no sessions on 12-01 to 12-03. #800's "about half" is 7 of 24. Showed the owner the numbers; the owner chose: exit path first in the product share, owner sessions on process issues count toward the Ops share, ratio 3:1. Wrote docs/adr/0027-product-and-ops-capacity-split.md (amends ADRs 0009, 0011 §3, 0012 §2, 0018 clause 4, 0019) and P16 in docs/PRINCIPLES.md. No protected change: `ops-sev:*` labels keep ops issues out of `sev_counts.py`'s count; ops/TICK.md and the scheduler are strict lane, not `ops/proposals/`. Five tasks (#308 kept, four new), filed when the design window ends.
- Result: branch t/800-ops-capacity-adr committed locally. Not pushed, no PR, no GitHub comment: the active `gh` account in this session can't write to jacobdam/jpdf3.
- Cost: about 55% of context; review rounds 0/4 (not reviewed yet); regraded 0, overturned 0; deferred: none
- Codex: skipped (no crates/ or tools/ path)
- Lesson: none new
- Ignored: none
