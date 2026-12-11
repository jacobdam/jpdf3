# Proposal: the guard selftest's one-long-post timing bound fits a hosted macOS runner (#1341)

Status: proposed for #1341 (`flaky`), 2026-12-10. The diff
[`guard-selftest-timing/guard.diff`](guard-selftest-timing/guard.diff) is against
`.claude/hooks/guard.py` as of main 5598e4d3.

## Problem
Main's `ci` failed twice in a row in job `project-macos`, protected test `guard-reactions`:
`guard --selftest` printed `FAIL: push check 15 -> False, expected True` (574/575), on run
48665463959 (commit 60fe2745, an ADR wording change) and on run 48673508973 (commit 5598e4d3,
#1338). No earlier main run since #1312 (which added the check, merged 2026-12-10 15:02 UTC)
failed it, so the check passes or fails with the speed of the hosted runner.

Push check 15 is the wall-clock half of the first case in the selftest's "one long gh text"
loop (added by the guard-push-delete proposal, PR #1225 R1.2 round 2): `check_bash` on
`at_raw`, a single plain tagged post of `PUSH_RAW_CAP` (100 000) characters naming a push, must
return in under 2.0 s.

Measured on an Apple M2 with `/usr/bin/python3` (3.9), best and worst of 3 runs:

| Check | Input | Time |
|---|---|---|
| 13 | 48 000 tagged `-b` texts, then a push | 0.43 s |
| 15 | `at_raw` (allowed) | 0.86 to 0.90 s |
| 17 | `at_raw` plus one character (blocked by the cap) | 0.03 s |
| 19 | a 1.3 MB body, then a push (blocked) | 0.34 s |
| 8 to 11 | the plain-word checks at `PUSH_CAP` | under 0.01 s |
| the 17 `codex_command` pads (bound 2.0 s, not a push check) | 300 kB adversarial inputs | at most 0.41 s |

A profile of check 15 puts 0.87 s of its 0.90 s in `shlex`'s `read_token` (two `shlex.split`
calls on the command): it grows the token one character at a time, so the time rises faster
than the length (the same post with a 12 500, 25 000, 50 000 and 99 000 character body: 0.025,
0.157, 0.401, 0.885 s). The cap bounds it, but at the cap the check uses 45% of its bound on an
M2, so a runner about 2.3 times slower fails it. The other bounded checks leave at least 4.6
times their M2 time.

## The change
The three timing checks of the "one long gh text" loop (checks 15, 17 and 19) get a 6.0 s bound
instead of 2.0 s, with a comment saying why. Nothing else changes: the other timing checks keep
2.0 s, and no blocking decision, cap or case changes.

Why 6.0 s still tests what the loop is for (the time stays linear-ish and bounded at the cap):
it is about 7 times check 15's M2 time, so a hosted runner up to about 6 times slower than the
M2 passes, while a path that turns cubic on the 100 kB post, or quadratic on the 1.3 MB body
(13² × 0.9 s, about 150 s), fails. A mutant of the patched guard whose `check_bash` sleeps 6.1 s
on any command over 99 000 characters fails checks 13, 15, 17 and 19 (571/575).

Not proposed: lowering `PUSH_RAW_CAP` (it is ADR 0041 clause 4's number and ops/TICK.md §0's),
or replacing `shlex` for long tokens (a change to how the guard reads a command, for a cost of
under a second per call at the cap).

## Risk if it isn't applied
Main's `ci` stays red whenever the runner is slow. The judge's verdict doesn't need
`project-macos` (both failing runs had `judge-verdict` success), so merges go on, but every
session's scheduler picks `worker main-red` (ops/TICK.md §2 rule b) ahead of everything but owner instructions, and
after three such sessions rule b asks for a revert of the culprit merge, which is #1312's
owner-signed change to a protected file that no agent can revert.

## Test plan
The owner's signed commit applies `guard-selftest-timing/guard.diff` to
`.claude/hooks/guard.py`, then:
1. `python3 -I .claude/hooks/guard.py --selftest` prints `guard selftest: 575/575 passed`
   (checked on a scratch copy of the patched file: 575/575).
2. Main's next `ci` run passes `project-macos` (protected test `guard-reactions`).
3. Optional: the mutant above (a 6.1 s sleep at the top of `check_bash` for commands over
   99 000 characters) fails checks 13, 15, 17 and 19.
