# Proposal: the tolerance checkpoint moves from M1's PLAN text to the M4 gate (#1053)

Status: proposed 2026-12-07 in the owner interactive session, for #1053 (option 1). It changes
`ops/judge/gates.toml`, which is protected (CONSTITUTION 12), so the owner applies it with a
signed commit.

## Problem
PLAN.md §8 used to give M1 the exit "opens ≥ 99.5% of what qpdf opens", while the M1 gate in
`ops/judge/gates.toml` asks for `smoke_open_rate = 0.98` and `exam_open_rate = 0.97`
(`open_rate` in `ops/judge/verdict.py`: the files we open among those qpdf opens). The 99.5%
level was in no gate. #1053 makes tolerance a ratchet worked on alongside every milestone and
checks the 99.5% level at M4, the owner preview, so the long tail of broken files never holds
back rendering. Without a gate line, no gate checks an open rate above M1's 0.98 and 0.97, at
M4 or later.

PLAN.md §8 states the checkpoint on the `wide` corpus, which no judge metric reads yet (its
shards are planned: specs/tooling/corpus.md, #653). This line checks it where the judge
measures open rates today: the smoke corpus at 99.5% and the exam corpus at 99%.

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
`gate_unit` in `ops/judge/selftest.py` has only `max` cases (the `open_sev_*` lines); its fake
report sets every `min` metric to at least 1.0. The signed commit adds these cases to
`gate_unit`, right before its `want = [f"{k} = None > 0" ...` line: each new line at its limit
passes M4 (`gate.py` fails a `min` only on `got < v`), and one step below it fails exactly M4
while M1 to M3 pass.

```python
    # The M4 tolerance checkpoint (PLAN.md §8, #1053): each open-rate line passes M4 at its limit
    # and fails exactly M4 one step below it, where M1 to M3 still pass.
    for pre, lim, below in (("smoke", 0.995, 0.994), ("exam", 0.99, 0.989)):
        for got, failing in ((lim, []), (below, [f"{pre}_open_rate = {below} < {lim}"])):
            C.dump(d / "smoke.json", {"metrics": {**smoke, **({"open_rate": got} if pre == "smoke" else {})}, "journeys": {}})
            C.dump(d / "exam.json", {"metrics": {**exam, **({"open_rate": got} if pre == "exam" else {})}})
            _, f = run(zero)
            expect(f is not None and f["M3"] == [] and f["M4"] == failing,
                   f"gate: {pre}_open_rate = {got} {'fails' if failing else 'passes'} M4 exactly")
    C.dump(d / "smoke.json", {"metrics": smoke, "journeys": {}})
    C.dump(d / "exam.json", {"metrics": exam})
```

Run on a scratch copy of `ops/judge/` (session of 2026-12-07, Python 3.12, `gate_unit` alone):
without the gates line, the two below-limit cases fail; with it, all four pass and the
existing cases are unchanged; with `exam_open_rate = 0.9` or `0.989`, or
`smoke_open_rate = 0.99`, in place of the proposed values, a below-limit case fails.
