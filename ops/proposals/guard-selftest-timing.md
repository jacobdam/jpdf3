# Proposal: the guard selftest's one-long-post timing bound fits a hosted macOS runner (#1341)

Status: **applied** by the owner for #1347, 2026-12-12, in one signed commit: `guard.diff` as is;
patched self-test 575/575. Proposed for #1341 (`flaky`), 2026-12-10. The diff
[`guard-selftest-timing/guard.diff`](guard-selftest-timing/guard.diff) is against
`.claude/hooks/guard.py` as of main 5598e4d3.

## Problem
Main's `ci` failed twice in a row in job `project-macos`, protected test `guard-reactions`:
`guard --selftest` printed `FAIL: push check 15 -> False, expected True` (574/575), on run
48665463959 (commit 60fe2745, an ADR wording change; its rerun was cancelled because no hosted
macOS runner picked it up) and on run 48673508973 (commit 5598e4d3,
#1338). No earlier main run since #1312 (which added the check, merged 2026-12-10 15:02 UTC)
failed it, so the check passes or fails with the speed of the hosted runner.

Push check 15 is the wall-clock half of the first case in the selftest's "one long gh text"
loop (added by the guard-push-delete proposal, PR #1225 R1.2 round 2): `check_bash` on
`at_raw`, a single plain tagged post of `PUSH_RAW_CAP` (100 000) characters naming a push, must
return in under 2.0 s.

Measured on an Apple M2 with `/usr/bin/python3` (3.9.6), best and worst of 3 runs:

| Check | Input | Time |
|---|---|---|
| 13 | 48 000 tagged `-b` texts, then a push | 0.43 s |
| 15 | `at_raw` (allowed) | 0.86 to 0.90 s |
| 17 | `at_raw` plus one character (blocked by the cap) | 0.03 s |
| 19 | a 1.3 MB body, then a push (blocked) | 0.34 s |
| 8 to 11 | the plain-word checks at `PUSH_CAP` | under 0.01 s |
| the 17 `codex_command` pads (bound 2.0 s, not a push check) | 300 kB adversarial inputs | at most 0.41 s |

A profile of check 15 puts 0.87 s of its 0.90 s in `shlex`'s `read_token` (two `shlex.split`
calls on the command): it grows the token one character at a time, so the time is superlinear
in the length, about n^1.7 (the same post with a 12 500, 25 000, 50 000 and 99 000 character
body: 0.025, 0.157, 0.401, 0.885 s). Only `PUSH_RAW_CAP` bounds it. That is a departure from
ADR 0041 clause 4 ("its time is linear in the command's length"), already on main and not caused
by this proposal; it is filed as #1344.

The time at the cap also depends on the interpreter and the machine's load. Check 15, three runs
each on the same M2: 0.85 to 0.87 s under Homebrew Python 3.12.15, 0.82 to 0.83 s under 3.14.7,
0.94 to 0.98 s under `/usr/bin/python3` 3.9.6; the PR #1343 reviewer measured 0.91 to 1.42 s
(3.12) and 1.23 to 1.64 s (3.14), up to 82% of the bound. `project-macos` sets up no Python and
runs the image's `python3`, whose version its log doesn't print, and the hosted runner is not
uniformly slower (the whole `guard-reactions` entry took 19.3 s and 20.4 s on it, 20.8 s on the
M2), so the failures are best read as variance of this one memory-copy-bound check, not as a
runner some fixed factor slower. The other bounded checks leave at least 4.6 times their M2
time under 3.9.

## The change
Check 15 alone (the allowed post at the cap) gets a 6.0 s bound instead of 2.0 s; the loop's
tuples gain a bound, so checks 17 and 19 (the two blocked commands, 0.03 s and 0.34 s) keep
2.0 s. A comment says why. Nothing else changes: the other timing checks keep 2.0 s, and no
blocking decision, cap or case changes.

What 6.0 s still tests, and what it doesn't: it does not test linear time, which the path
already lacks (#1344); it tests that the at-cap time stays bounded with room for the spread
above (3.7 times the slowest M2 time measured, 1.64 s). A path that turns cubic on the 100 kB
post fails it. A mutant of the patched guard whose `check_bash` sleeps 6.1 s on any command over
99 000 characters fails checks 13, 15, 17 and 19 (571/575); with a 2.5 s sleep it fails 13, 17
and 19 and passes 15 (572/575), so the blocked commands keep the 2.0 s bound.

Not proposed: lowering `PUSH_RAW_CAP` (the cap ADR 0041 task 1 set, which ops/TICK.md §0 quotes),
or replacing `shlex` for long tokens (a change to how the guard reads a command, for a cost of
under a second per call at the cap).

## Risk if it isn't applied
Main's `ci` stays red whenever the runner is slow. The judge's verdict doesn't need
`project-macos` (both failing runs had `judge-verdict` success), so merges go on, but every
session's scheduler picks `worker main-red` (ops/TICK.md §2 rule b) ahead of everything but
owner instructions, and after three such sessions rule b asks for a revert of the culprit
merge, which is #1312's owner-signed change to a protected file that no agent can revert.

## Test plan
The owner's signed commit applies `guard-selftest-timing/guard.diff` to
`.claude/hooks/guard.py`, then:
1. `python3 -I .claude/hooks/guard.py --selftest` prints `guard selftest: 575/575 passed`
   (checked on a scratch copy of the patched file at the same depth below the worktree: 575/575;
   the selftest finds the repository root from the file's path).
   `cargo xtask protected-tests --copy .claude/hooks/guard.py=<patched copy named guard.py>`
   passed every entry (18 ok, `guard-reactions` 165 passed, 0 failed); no entry fails on
   purpose.
2. Main's next `ci` run passes `project-macos` (protected test `guard-reactions`).
3. Optional: the mutants above (a 6.1 s or 2.5 s sleep at the top of `check_bash` for commands
   over 99 000 characters) fail checks 13, 15, 17 and 19, and checks 13, 17 and 19.
