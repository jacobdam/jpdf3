# Proposal: the tolerance checkpoint moves from M1's PLAN text to the M4 gate (#1053)

Status: proposed 2026-12-08 in the owner interactive session, for #1053 (option 1). It changes
`ops/judge/gates.toml`, which is protected (CONSTITUTION 12), so the owner applies it with a
signed commit.

## Problem
PLAN.md §8 used to give M1 the exit "opens ≥ 99.5% of what qpdf opens", while the M1 gate in
`ops/judge/gates.toml` asks for `smoke_open_rate = 0.98` and `exam_open_rate = 0.97`
(`open_rate` in `ops/judge/verdict.py`: the files we open among those qpdf opens). The 99.5%
level was in no gate. #1053 makes tolerance a ratchet worked on alongside every milestone and
checks its 1.0 level at M4, the owner preview, so the long tail of broken files never holds
back rendering. Without a gate line, nothing checks that level before M10.

## Change
One hunk, against `ops/judge/gates.toml` on main at 04577e8:

```diff
 [M4]   # engine API + reader apps; owner preview: no open sev:critical/high (ADR 0009)
+# + the tolerance checkpoint (PLAN.md §8, #1053): open rates among the files qpdf opens
+min = { smoke_open_rate = 0.995, exam_open_rate = 0.99 }
 max = { open_sev_critical = 0, open_sev_high = 0, open_sev_unlabeled = 0 }
```

M1's line is unchanged. Gates are cumulative, so M1 to M3 keep requiring 0.98 and 0.97, and
the ratchet (no drop from the previous night) applies throughout as it does today.

`exam_open_rate = 0.99` is lower than the smoke level because the exam corpus is held out and
its files are not tuned against (CONSTITUTION 13); the owner may pick other values.

## Test
`ops/judge/selftest.py` already checks that a gate's `min` fails exactly the milestone that
names it (the `open_sev_*` cases at lines 150 to 165 do this for `max`). A case for the new
line: a fake with `smoke_open_rate = 0.99` passes M3 and fails M4 with exactly
`smoke_open_rate = 0.99 < 0.995`. It is added in the same signed commit.
