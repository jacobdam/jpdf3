# Branch rulesets (owner applies each once)

`main.json` protects `main`:
- no deletion and no force-push; linear history
- every change goes through a PR
- PRs touching CODEOWNERS paths need the owner's review; other PRs need no review
- required checks: `judge-verdict` (protected CI judge) and `ai-review` (independent AI reviewer)
- no bypass actors

`agent-branches.json` protects the agent's branches, `t/…` at any depth (ADR 0041 task 2,
ops/proposals/agent-branch-ruleset.md):
- no deletion and no non-fast-forward update (force-push), by any actor: no bypass actors,
  since the agent and the owner share one account
- creation and fast-forward pushes stay open, so sessions work as before
- a merged PR's head branch is expected to stay on origin; the owner removes merged `t/`
  branches when wanted by setting the ruleset's enforcement to **Disabled**, deleting them, and
  setting it back to **Active** (ops/proposals/agent-branch-ruleset.md, Merged branches)

## Import (GitHub web UI)
1. Repo → **Settings → Rules → Rulesets**.
2. **New ruleset → Import a ruleset**, then choose `ops/rulesets/main.json` (and, as a second
   ruleset, `ops/rulesets/agent-branches.json`).
3. Check that enforcement shows **Active**, then **Create**.
4. Repo → **Settings → General → Pull Requests**: enable **Allow auto-merge** and
   **Allow squash merging**. Optionally disable merge commits and rebase merging.

## Or with gh (needs a token with Administration: write; the agent's token deliberately lacks it)
```sh
gh api -X POST repos/jacobdam/jpdf3/rulesets --input ops/rulesets/main.json
gh api -X POST repos/jacobdam/jpdf3/rulesets --input ops/rulesets/agent-branches.json
gh api -X PATCH repos/jacobdam/jpdf3 -F allow_auto_merge=true -F allow_squash_merge=true
```
