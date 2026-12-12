# Proposal: the driver waits longer after an idle pick (#539)

Status: **applied** by the owner for #1307, 2026-12-12, in one signed commit: `driver.diff` as
is, `test.sh` moved to `ops/protected-tests/driver-idle-backoff/test.sh` with its manifest entry,
the proposal's `driver.sh` copy deleted. Proposed 2026-12-10 for #539 (retro 0003, root cause 2). Touches `ops/driver/driver.sh`
(protected, CONSTITUTION 12), so the owner applies it with signed commits. Made against main at
521fba9.

Files:
- `ops/proposals/driver-idle-backoff/driver.diff`: the change.
- `ops/proposals/driver-idle-backoff/driver.sh`: the whole proposed driver (today's with the diff
  applied), for the protected-test runner's `--copy`.
- `ops/proposals/driver-idle-backoff/test.sh`: the new test (64 cases, a few seconds); the apply
  steps move it to `ops/protected-tests/`.

## Problem

After a session that exits 0 the driver sleeps `PAUSE` (120 s) and starts the next one, whatever
the session found. When the scheduler's pick is `idle` (nothing to do, ADR 0015), every session
still costs a Claude start-up and the orientation reads. On 2026-11-27 and 11-28 the driver ran
271 such sessions (60.1 M tokens, $38.3, median 123 s each; retro 0003's count from the logs'
final result lines). Retro 0003 action 1 made each idle session cheaper (ops/TICK.md §1 runs the
scheduler early); this is the other half: run fewer of them. The pick log
(`ops/state/picks.tsv`, ADR 0018) has held 63 `idle` lines since it started on 2026-11-28 (62 on
11-28, the last on 2026-11-29T00:01Z), so the case is rare while the queue is full, and comes
back whenever it empties (a milestone's end, an owner pause, every issue waiting on the owner).

## Proposed change

After `run_session`, the driver reads the session's own pick from the pick log and, when it is
`idle`, waits longer before the next session:

- `session_pick <start>`: field 3 of the newest *pick line* (field 1 a `YYYY-MM-DDTHH:MM:SSZ`
  time, field 2 `0`, `1` or `2`; outcome lines, whose field 2 is a word, are passed over) of the
  log's last 64 KiB, written **after** the second the session started (`started`, the driver's
  own `date -u` just before `run_session`). An exit 1 or 2 line gives the empty pick. A line from
  the start second itself is passed over: it may be the previous session's, and no session reaches
  its scheduler within a second of starting.
- `idle_wait` starts at `IDLE_PAUSE_MIN` (300 s), doubles after each idle wait up to
  `IDLE_PAUSE_MAX` (1800 s): 300, 600, 1200, 1800, 1800, …, and goes back to 300 after any
  session whose pick is not `idle` (no pick line, an exit 2 line and a failed session included).
- The three settings (`JPDF_IDLE_PAUSE_MIN`, `JPDF_IDLE_PAUSE_MAX`, `JPDF_IDLE_POLL`) must each be a
  whole number from 1 to 999999; anything else (0, empty, a word, negative) is its default, so a
  0 step can't make the wait spin. `IDLE_PAUSE_MIN` is expected to be at most `IDLE_PAUSE_MAX`;
  nothing compares them, so a larger MIN makes the first idle wait MIN, and the later ones MAX.
- `idle_sleep <wait> <started>` sleeps in steps of `IDLE_POLL` (120 s). After each step it
  returns early when `ops/HALT` exists (the loop's halt check then exits) or when
  `owner_active <started>` finds owner text since the session started.
- `owner_active <since>`: three GitHub reads, one page each, newest first: conversation comments
  (`issues/comments?since=…&sort=updated&direction=desc`) and inline review comments
  (`pulls/comments?…`, the same) by the owner with `updated_at` at or after `since`, and issues or PRs the owner opened (`issues?creator=`)
  with `created_at` at or after it; a body that starts with the tag (after whitespace) doesn't
  count. A `gh` or `jq` error, or a non-string time, counts as none: the wait is capped anyway.
- `backoff=300; limit_wait=1800` stays the loop's first line, as `driver-session-exit`'s test cuts
  the driver there; `idle_wait` gets its own line after it.
- Unchanged: the failure back-off (rc ≠ 0, which also leaves `idle_wait` as it is when the pick
  was idle), the usage-limit wait, slow mode (it comes first), `--pilot`/`--once` (exits before).

Each case and what follows:

| Session | Pick log after its start | Next wait | `idle_wait` after |
|---|---|---|---|
| rc 0 | `idle` line | `idle_sleep idle_wait` (300 the first time) | doubled, ≤ 1800 |
| rc 0 | any other exit-0 pick | `PAUSE` | reset to 300 |
| rc 0 | exit 1 or 2 line, or no line (died before the scheduler) | `PAUSE` | reset |
| rc 0 | only an `idle` line from its start second or earlier | `PAUSE` | reset |
| rc 0 | `idle`, then the owner comments during the wait | wait ends at the next 120 s step | doubled |
| rc 0 | `idle`, then `touch ops/HALT` | wait ends at the next step; the loop exits | n/a, exits |
| rc ≠ 0 or 42 | `idle` line | failure back-off / usage-limit wait | unchanged |
| rc ≠ 0 | another pick | failure back-off | reset |
| judge alarm > 7 days | any | slow mode, 24 h | as the pick says |

Owner text, by kind, during an idle wait (the session started at `since`):

| Owner action | Seen by `owner_active` | Next step |
|---|---|---|
| a conversation comment on an issue or PR, open or closed (a `/hold`, `/release`, `/approve` or `/allow-test-drop` command included) | yes, `updated_at` | the wait ends at the next 120 s step; the next session's scheduler picks it |
| such a comment edited | yes, `updated_at` moves | as above (an edited comment is pending again, ops/TICK.md §0) |
| an inline review comment, or one edited | yes, `pulls/comments` | as above |
| a review body | no (no repo-wide list; `owner-issues.sh` reads it per open PR) | picked after the wait, ≤ 30 min |
| an issue or PR opened by the owner (an `owner/` branch PR) | yes, `created_at` | the wait ends at the next step |
| a label, a close, a reopen, a merge by the owner | no | picked after the wait, ≤ 30 min |
| a comment deleted | no | nothing to pick |
| text by the account that starts with the tag (an owner interactive session's issue) | no: tagged text is data | picked after the wait if it makes work |
| owner text between the session's start and its pick | yes | the wait ends at its first step; the scheduler already saw it, so the next session is likely idle again, with the doubled wait and a later `since` |
| owner text at `since` exactly | yes (GitHub's `since` includes the second; the filter is `>=`) | the wait ends at its first step |
| over 100 comments updated in the window, the owner's not among the newest 100 | no | the cap |

Checked against GitHub on 2026-12-10 (the real data's newest owner comment, PR #1291's
`/allow-test-drop` at 11:53:50Z): `owner_active` answered yes for `since` = 11:45:00Z, 11:53:39Z,
11:53:40Z and 11:53:50Z, and no for 11:53:51Z and 12:00:00Z; for each hour of 2026-12-09 it
matched an independent full listing (paginated, all three kinds) of the owner's untagged text.
The tag filter (`^\s*` then the tag, in jq) is `owner-issues.sh`'s `untagged` rule, so the two
agree on which text is the owner's.

**Security** (the pick log is unprotected, specs/tooling/next-session.md, Security): a session can
write any line, so the driver compares field 3 with the literal `idle` and uses nothing else from
the file; no field reaches a command. A forged `idle` line makes the driver wait at most
the larger of the two settings (`IDLE_PAUSE_MAX`, 30 min, by default) per session, never stops the loop: the next session runs after it and
its real pick resets the wait. The owner-text check reads only from GitHub, through the owner's
login and the tag rule `owner-issues.sh` uses; a stranger's comment or a tagged one never ends a
wait (and ending a wait early is harmless: the next session's pick decides).

**Costs and limits.** While it waits the driver makes 3 GitHub API reads per 120 s (90 an hour,
of the 5000 allowed). A review body by the owner (no repo-wide list) and every non-owner event (a
red main, a merge) wait for the cap; the cap is 30 min so that every hour still has at least one
pick line, which retros reading the log for idle hours rely on. Owner text written between the
session's start and its pick, which the scheduler already saw, ends one wait early at most.

## Tests

`bash ops/proposals/driver-idle-backoff/test.sh <driver.sh>` from the repo root (bash and jq;
run on macOS only so far, like the other driver entries). It loads the driver's functions the
way `driver-portable-df` does, with every `JPDF_*` setting unset, and runs, with nothing
sleeping and nothing reaching GitHub:

0. The settings in 5 cases: the defaults (120, 300, 1800, 120), overrides, and 0, empty, a word,
   negative, 7 digits and an arithmetic expression, each falling back to the default.
1. `session_pick` on 20 pick logs: idle one second after the start (idle), in the start second and
   one second before (none), a later pick, an earlier idle, a `noop` outcome line, newer exit 1
   and exit 2 lines, an exit 2 line saying `idle`, no log, an empty log, a cut last line, `idle `
   with a space, three malformed lines, a 2 KiB pick line, a pick line starting exactly 65 536 bytes from the
   end (read) and one byte further (not read), and a pick after more than 64 KiB.
2. `owner_active` against a fake `gh` (with the real jq) in 21 cases: at `since` and one second
   before, tagged (also after whitespace), the tag later in the body (counts), another user,
   inline review comments, issues opened at `since` or before (updated after), a null body, failing
   calls, an error object, non-JSON, non-object elements, a number and a list for the time, and
   the three API paths it calls.
3. `idle_sleep` in 6 cases: the 120 s steps, owner text at the second check, `ops/HALT`, a step
   longer than the wait, zero.
4. The main loop in 12 scenarios with `run_session`, `sleep`, `idle_sleep`, `date` and the checks
   stubbed (a scripted clock; every `idle_sleep` call must get the session's `started` as its
   second argument, else the scenario fails): doubling to the driver's own cap, other settings
   (60 doubling to 200, and back to 60), reset by a work pick, a failed idle session
   (back-off, wait unchanged), a failed work session (reset), no pick line, an exit 2 pick, an old
   idle line, an idle line from the start second, a pick that only starts with `idle`, slow mode
   before an idle pick (24 h), a usage limit.

Results on this PR's head (macOS 26):

| Run | Result |
|---|---|
| `test.sh ops/proposals/driver-idle-backoff/driver.sh` | 64 ok, 0 failed |
| `test.sh ops/driver/driver.sh` (today's driver) | `FAIL: not found … session_pick()`, exit 1 |
| 27 hand mutants of the proposed driver: `>` to `>=`; no reset; no cap; no doubling; no tag test; no login test; no HALT check; field 3 of exit 1 and 2 lines; no line-kind test; no type test; no step clamp; `created_at` to `updated_at`; no time-format test; `idle*` in the loop; a 600-byte tail; the wait checking from now, not the start; the loop passing an empty `since`, or the time now; a 7200 s default cap; `idle_wait=300` at the start or on reset; no slow-mode precedence; no tail, `tail -c 3000`, `tail -c 65537`; no step check; a step check accepting 0 | each fails at least one case |
| `cargo xtask protected-tests --copy ops/driver/driver.sh=ops/proposals/driver-idle-backoff/driver.sh` | see the PR description |

## Apply

In one signed commit:
1. `git apply ops/proposals/driver-idle-backoff/driver.diff` (or copy `driver.sh` over
   `ops/driver/driver.sh`).
2. Move `ops/proposals/driver-idle-backoff/test.sh` to
   `ops/protected-tests/driver-idle-backoff/test.sh` and add to `ops/protected-tests/manifest.toml`:
   ```toml
   [[entry]]
   name = "driver-idle-backoff"
   script = "driver-idle-backoff/test.sh"
   targets = ["ops/driver/driver.sh"]
   platforms = ["macos"]
   tools = ["bash", "jq"]
   ```
3. Delete `ops/proposals/driver-idle-backoff/driver.sh` (keep `driver.diff` as the record, P5),
   and set this file's Status line to applied.
4. Run `cargo xtask protected-tests` (every `driver.sh` entry passes), restart the driver, and
   check `ops/logs/driver.log` for `idle pick: waiting up to 300s` after the next idle session.

`JPDF_IDLE_PAUSE_MIN`, `JPDF_IDLE_PAUSE_MAX` and `JPDF_IDLE_POLL` override the three settings;
`JPDF_IDLE_PAUSE_MAX=120 JPDF_IDLE_PAUSE_MIN=120` gives today's pace back.

## Risk if not applied

Each time the queue empties, the driver keeps starting a session every ~2 minutes that finds
nothing to do: about 30 an hour, $0.14 each at retro 0003's prices, until work appears.
