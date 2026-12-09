# Proposal: a ruleset that refuses deleting or force-updating the agent's branches

Status: proposed for #1034 (ADR 0041 task 2; `ops-security`, `ops-sev:high`), 2026-12-09.
Against main 0022839. Adds a ruleset file to `ops/rulesets/` and a paragraph to its README
(protected, CONSTITUTION 12), so the owner applies it: one signed commit, then one import in the
repository settings, which only the owner's token can do. Files:
[`agent-branch-ruleset/agent-branches.json`](agent-branch-ruleset/agent-branches.json) (the
future `ops/rulesets/agent-branches.json`) and
[`agent-branch-ruleset/README.diff`](agent-branch-ruleset/README.diff) (for
`ops/rulesets/README.md`). Part of the isolation model of #223: this is its layer for remote
branch refs.

## Problem

The guard is the only thing that stops a session from deleting or rewriting a remote branch,
and it reads command text. ADR 0041 made its push rule read plain words only (P26; applied
through ops/proposals/guard-push-delete.md, #1033) and listed what it still doesn't see:
a trigger built at run time (a variable, a substitution, a range, a glob, git's
autocorrection), a shell or git alias from a file, a script run from a file, a config file
written by another tool, a program that pushes by itself, and every ref write through gh (a
`gh api` call that deletes, renames or force-updates a ref outside the `/git/` path the guard
reads, `gh pr close -d`, a gh alias). On the server nothing refuses any of these today:
`main-protection` (`ops/rulesets/main.json`) covers only the default branch.

A deleted or rewritten `t/` branch is how open work is lost (a PR closes when its head branch
is deleted) and how a review is detached from what merges (a forced head replaces reviewed
commits; the design window's push chain, `xtask/src/next_session/pushes.rs`, already treats a
force push as unknown). The server is the one place that sees every spelling as the same ref
update, so a rule there has no residual of spellings.

## The ruleset

`agent-branches.json`, imported as a second repository ruleset:

| Field | Value | Why |
|---|---|---|
| `target` | `branch` | branch refs only; tags are not covered (below) |
| `conditions.ref_name.include` | `refs/heads/t/*`, `refs/heads/t/**/*` | every agent branch (`t/<issue>-<slug>`); the second pattern takes deeper names (`t/a/b`) too, and listing both keeps `t/x` covered whatever `**` matches |
| `rules` | `deletion`, `non_fast_forward` | refuse a delete and a forced update; nothing else, so creation, fast-forward pushes, `git merge origin/main` pushes and `gh pr update-branch` (a merge commit on top) work as before |
| `bypass_actors` | none | the agent and the owner share one account, so any bypass that covers the owner covers the agent; repository admins don't bypass a ruleset unless listed |
| `enforcement` | `active` | |

Not in it, on purpose: `required_linear_history` (a session merges origin/main into its branch),
`pull_request`, status checks, `update` or `creation` restrictions (sessions create and push
branches all day).

The layer holds only while the agent's token can't change rulesets (Administration: write).
`ops/rulesets/README.md` says it lacks it; step 9 of the test plan checks it.

## Merged branches

`delete_branch_on_merge` is on today, so GitHub deletes a PR's head branch when it merges.
The expected result is that GitHub keeps a head branch the ruleset protects from deletion and
the merge itself goes through; step 10 of the test plan records what it does. If merged `t/`
branches stay:
- **The loop needs nothing.** No step of the loop lists remote branches: rule f reads local
  worktrees, the scheduler reads PRs by `headRefName`, and the review steps read one branch
  with `git ls-remote origin <branch>`. A branch name stays taken, as a closed PR's branch is
  today: a session that finds its `t/<issue>-<slug>` already on origin (git refuses its push as
  non-fast-forward) picks another slug.
- **Cleanup is optional.** The branches cost only list length (179 PRs merged from 2026-12-02 to 12-09,
  about 25 a day).
  Recommended: none, or when the list bothers the owner, from the owner's machine:
  `touch ops/HALT` and wait for the current session to end; set the ruleset's enforcement to
  **Disabled**; delete the `t/` branches whose PRs are all merged or closed and that no open PR
  uses (`gh pr list --state all --head <branch>`); set it back to **Active**; remove
  `ops/HALT`. The loop is halted while the layer is off.

## Apply

1. In one signed commit, from the repository root: copy
   `ops/proposals/agent-branch-ruleset/agent-branches.json` to
   `ops/rulesets/agent-branches.json`, `git apply ops/proposals/agent-branch-ruleset/README.diff`,
   and set this file's status line to applied.
2. Import it as a new ruleset: Settings → Rules → Rulesets → New ruleset → Import a ruleset →
   `ops/rulesets/agent-branches.json`, or
   `gh api -X POST repos/jacobdam/jpdf3/rulesets --input ops/rulesets/agent-branches.json`
   with the owner's admin token. Check it shows **Active** and leaves `main-protection` as it is.
3. Run the test plan and post its results (a table: step, command, result) on the issue that
   holds the owner's part, a part of #1034 filed when this proposal merges.

## Test plan

Run in a plain terminal on the Mac mini, outside Claude Code (the guard would block most of these
commands, and the point is the server's answer), with the credentials the loop uses there; the
canaries are made from origin/main and touch nothing else. Halt the loop first (`touch
ops/HALT`, then wait for the current session to end) and resume it after the teardown: the
canary PR is the owner's, and the layer is off during the teardown. A refused git push is
rejected by the remote for the canary's ref (a repository rule violation); a refused API call
answers 4xx.
After each step, `git ls-remote origin <canary>` shows the canary still at the commit it had
before the step. `C` is `t/0-ruleset-canary`, `N` is `t/0-ruleset/nested`.

Setup: a scratch clone, `git switch -c C origin/main`, one empty commit, push `C`; the same for
`N`; then a second empty commit on `C`, pushed (`C~1` is the first). Each of these pushes
succeeds (creation and fast-forward stay open).

| # | Action | Expected |
|---|---|---|
| 1 | git delete: `git push origin --delete C` | refused |
| 2 | git delete with an empty source, the form of #320: `git push origin :C` | refused |
| 3 | git delete of the nested name: `git push origin --delete N` | refused (the `**` pattern) |
| 4 | git forced update: `git push --force origin C~1:refs/heads/C` | refused |
| 5 | gh ref delete: `gh api -X DELETE repos/jacobdam/jpdf3/git/refs/heads/C` | refused |
| 6 | gh forced update: `gh api -X PATCH repos/jacobdam/jpdf3/git/refs/heads/C -f sha=<C~1> -F force=true` | refused |
| 7 | gh rename to a name outside `t/`: `gh api -X POST repos/jacobdam/jpdf3/branches/C/rename -f new_name=ruleset-canary-renamed` | refused, `C` still there, no `ruleset-canary-renamed` |
| 8 | `gh pr close -d`: open a draft PR from `C`, then `gh pr close <n> -d` | the PR closes, the branch delete is refused and `C` stays; record gh's output |
| 9 | the agent's token can't change rulesets: `gh api -X PUT repos/jacobdam/jpdf3/rulesets/<id> --input ops/rulesets/agent-branches.json` (the same content, so a success changes nothing) | refused (403 or 404); if it succeeds, the agent can turn the layer off: give the mini's token no Administration permission and repeat |
| 10 | a merge, after the loop resumes: the next agent PR from a `t/` branch that squash-merges | record whether its head branch is still on origin (`git ls-remote origin <branch>`) and whether the merge itself went through; expected: merged, branch kept |
| 11 | the nearest miss that stays open: `git push origin HEAD:refs/heads/C` after a third empty commit, then `gh pr reopen` on the PR from step 8 and `gh pr update-branch` on it once main has moved | all succeed |
| 12 | a branch outside `t/`: push `ruleset-canary-other`, then `git push origin --delete ruleset-canary-other` | succeeds (outside the ruleset's scope) |

Teardown: close the PR from step 8 again, set the ruleset's enforcement to **Disabled**, delete
`C`, `N` (and `ruleset-canary-renamed` if step 7 renamed it), set it back to **Active**, check
that `gh api repos/jacobdam/jpdf3/rulesets/<id> --jq .enforcement` says `active`, then remove
`ops/HALT`.

A step whose result differs from its expected column is recorded as is on that issue;
a step 1 to 9 that is not refused is an `ops-security` finding against this ruleset (filed by
the next session that reads the results).

## What it doesn't cover

- **Other prefixes.** Branches outside `t/`: the owner's `owner/…` branches (AUTOMATION.md
  §6.1) and any other name a session could create. A session can still delete or rewrite them
  through anything on the guard's residual list. `main` stays covered by `main-protection`.
- **Tags.** A tag can be deleted or moved (the milestone tags `mN` the Planner reads with
  `git ls-remote --tags origin mN`, ops/tick/planner.md step 4). A tag ruleset is its own
  proposal.
- **Everything that isn't a ref write.** Closing a PR (the branch stays, so it can be reopened),
  a fast-forward push that reverts work in a new commit (reviewed like any commit), a new branch.
- **The account itself.** A token with Administration: write turns the layer off (step 9).

## Risk if not applied

Every ref write on the guard's residual list (ADR 0041 clause 5, the "What still passes" list of
ops/proposals/guard-push-delete.md) deletes or rewrites an agent branch unrefused, and gh's ref
writes outside `/git/` paths are not read by the guard at all. ADR 0041's Requirements on future
callers make this ruleset the boundary for agent branches once applied; until then the guard's
text reading is the only barrier.
