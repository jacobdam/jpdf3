## 14:55 UTC #933 jpdf-cli spec: the recovery report's limit exception changes the output too
- Session: worker ready #933
- Picked: i because the capacity split chose the product queue (3 of the newest 12 work records Ops, against a share of 1 in 4), no exit-path issue was ready, and #933 was the lowest-numbered ready product issue
- Did: PR #1313: specs/cli/jpdf-cli.md, the paragraph opening the lenient reads list, now says the report changes no output and no exit code except for a file whose open the report's own resolves take over a limit: that file writes nothing to stdout and exits 2 with `limit exceeded: …` on stderr (deferred from PR #931 R4.1). Pending lessons on main left to PR #1258, which deletes both.
- Result: round 1 (strict lane) posted: 1 nit, fixed; no round 2 (wording only); `ai-review` success posted on this commit, auto-merge on.
- Cost: about 15% of the context; review rounds 1/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: skipped (no `crates/` or `tools/` change)
- Lesson: none
- Ignored: none
