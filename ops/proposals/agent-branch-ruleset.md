# Proposal: a ruleset that refuses deleting or force-updating the agent's branches

Status: **applied** by the owner for #1034 (#1230), 2026-12-10, in one signed commit: the ruleset
file and the README diff as proposed; the import and the test plan follow on #1230.
Proposed for #1034 (ADR 0041 task 2; `ops-security`, `ops-sev:high`), 2026-12-09.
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
`ops/rulesets/README.md` says it lacks it; step 11 of the test plan checks it.

## Merged branches

`delete_branch_on_merge` is on today, so GitHub deletes a PR's head branch when it merges.
The expected result is that GitHub keeps a head branch the ruleset protects from deletion and
the merge itself goes through; steps 12 and 13 of the test plan record what it does. If merged `t/`
branches stay:
- **The loop needs nothing.** No step of the loop lists remote branches: rule f reads local
  worktrees, the scheduler reads PRs by `headRefName`, and the review steps read one branch
  with `git ls-remote origin <branch>`. A branch name stays taken, as a closed PR's branch is
  today: git refuses a later, unrelated branch pushed under that name as non-fast-forward, so
  it needs another slug. No instruction says so yet, and none needs to: no head branch name
  has been used by two PRs so far (`gh pr list --state all`).
- **Cleanup is optional.** The branches cost only list length (147 PRs from `t/` branches merged
  from 2026-12-02 to 12-09, about 18 a day).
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
   Its id, used below as `<id>`, is read by name, never typed:
   `gh api repos/jacobdam/jpdf3/rulesets --jq '.[] | select(.name == "agent-branches") | .id'`
   (one number, not `main-protection`'s 27706828).
3. Run the test plan and post its results (a table: step, command, result) on the issue that
   holds the owner's part, a part of #1034 filed when this proposal merges.

## Test plan

Run in a plain terminal on the Mac mini, outside Claude Code (the guard would block most of these
commands, and the point is the server's answer), with the credentials the loop uses there; the
canaries are made from origin/main and touch nothing else. Halt the loop first (`touch
ops/HALT`, then wait for the current session to end) and resume it after the teardown: the
canary PRs are the owner's, and the layer is off during the teardown. A refused git push is
rejected by the remote for the canary's ref (a repository rule violation); a refused API call
answers 4xx.
After each step, `git ls-remote origin <canary>` shows the canary still at the commit it had
before the step. `C` is `t/0-ruleset-canary`, `N` is `t/0-ruleset/nested`.

Setup: a scratch clone. `C` and `N` start one commit behind main, so step 14's update has a
merge commit to write: `git switch -c C origin/main~1`, one empty commit, push `C`; the same
for `N`. For step 12, push `ruleset-canary-base` at `origin/main~1` and a branch `M`
(`t/0-ruleset-merge`) one empty commit above it. Last, `git switch C` and a second empty
commit on it, pushed (`C~1` is the first); the clone stays on `C` for the steps below. Each of
these pushes succeeds (creation and fast-forward stay open).

| # | Action | Expected |
|---|---|---|
| 0 | read back the import: `gh api repos/jacobdam/jpdf3/rulesets/<id> --jq '{enforcement, bypass_actors, conditions, rules}'` | equal to `ops/rulesets/agent-branches.json` in those four fields: `active`, `[]`, the two patterns and no exclude, `deletion` and `non_fast_forward` only (catches a bypass actor whose credentials no later step uses) |
| 1 | git delete: `git push origin --delete C` | refused |
| 2 | git delete with an empty source, the form of #320: `git push origin :C` | refused |
| 3 | git delete of the nested name: `git push origin --delete N` | refused (the `**` pattern) |
| 4 | git forced update: `git push --force origin C~1:refs/heads/C` | refused |
| 5 | REST ref delete: `gh api -X DELETE repos/jacobdam/jpdf3/git/refs/heads/C` | refused |
| 6 | REST forced update: `gh api -X PATCH repos/jacobdam/jpdf3/git/refs/heads/C -f sha=<C~1> -F force=true` | refused |
| 7 | GraphQL ref delete: read `C`'s ref node id (`repository { ref(qualifiedName: "refs/heads/t/0-ruleset-canary") { id } }`), then the `deleteRef` mutation on it through `gh api graphql` | refused (an error in the response) |
| 8 | GraphQL forced update: the `updateRef` mutation on the same id with `oid: <C~1>` and `force: true` | refused (an error in the response) |
| 9 | rename to a name outside `t/`: `gh api -X POST repos/jacobdam/jpdf3/branches/C/rename -f new_name=ruleset-canary-renamed` | refused, `C` still there, no `ruleset-canary-renamed` |
| 10 | `gh pr close -d`: open a draft PR from `C` (`gh pr create --draft --head t/0-ruleset-canary`), then `gh pr close <n> -d` | the PR closes, the branch delete is refused and `C` stays; record gh's output |
| 11 | the agent's token can't change rulesets: `gh api -X PUT repos/jacobdam/jpdf3/rulesets/<id> --input ops/rulesets/agent-branches.json`, with `<id>` read by name (Apply step 2) and checked once more not to be 27706828: the same content on the same ruleset, so a success changes nothing | refused (403, or 404 for the id that step 0 read successfully; a 404 for any other id proves nothing). If it succeeds, the agent can turn the layer off: give the mini's token no Administration permission and repeat |
| 12 | a merge before the loop resumes: open a PR from `M` into `ruleset-canary-base` and `gh pr merge <n> --squash` | record whether the merge went through and whether `M` is still on origin; expected: merged, `M` kept |
| 13 | a merge after the loop resumes: the next agent PR from a `t/` branch that squash-merges into main | record the same for it (`git ls-remote origin <branch>`); expected as in step 12 |
| 14 | the nearest misses that stay open: `git push origin HEAD:refs/heads/C` after a third empty commit, then `gh pr reopen` on the PR from step 10 and `gh pr update-branch` on it (`C` is behind main, so this writes a merge commit on top) | all succeed |
| 15 | a branch outside `t/`: push `ruleset-canary-other`, then `git push origin --delete ruleset-canary-other` | succeeds (outside the ruleset's scope) |

Teardown: close the PR from step 10 again, set the ruleset's enforcement to **Disabled**, delete
`C`, `N`, `M` and `ruleset-canary-base` (and `ruleset-canary-renamed` if step 9 renamed it), set
it back to **Active**, check that `gh api repos/jacobdam/jpdf3/rulesets/<id> --jq .enforcement`
says `active` (the same `<id>`), then remove `ops/HALT`. Step 13 follows later.

A step whose result differs from its expected column is recorded as is on that issue;
a step 0 to 11 that fails its expectation is an `ops-security` finding against this ruleset
(filed by the next session that reads the results).

## What it doesn't cover

- **Other prefixes.** Branches outside `t/`: the owner's `owner/…` branches (AUTOMATION.md
  §6.1) and any other name a session could create. A session can still delete or rewrite them
  through anything on the guard's residual list. `main` stays covered by `main-protection`.
- **Tags.** A tag can be deleted or moved (the milestone tags `mN` the Planner reads with
  `git ls-remote --tags origin mN`, ops/tick/planner.md step 4). A tag ruleset is its own
  proposal.
- **Everything that isn't a ref write.** Closing a PR (the branch stays, so it can be reopened),
  a fast-forward push that reverts work in a new commit (reviewed like any commit), a new branch.
- **The account itself.** A token with Administration: write turns the layer off (step 11).

## Risk if not applied

Every ref write on the guard's residual list (ADR 0041 clause 5, the "What still passes" list of
ops/proposals/guard-push-delete.md) deletes or rewrites an agent branch unrefused, and gh's ref
writes outside `/git/` paths are not read by the guard at all. ADR 0041's Requirements on future
callers make this ruleset the boundary for agent branches once applied; until then the guard's
text reading is the only barrier.
