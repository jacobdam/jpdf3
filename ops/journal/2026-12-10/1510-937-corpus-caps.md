## 15:10 UTC #937 jpdf-corpus: parse tests accept --jobs 1 and 32 for fetch and build
- Session: worker ready #937
- Picked: i because the capacity split chose the product queue (3 of the newest 12 work records Ops, against a share of 1 in 4), no exit-path issue was ready, and #937 was the lowest-numbered ready product issue
- Did: PR #1314: `parses_commands` in tools/corpus/src/main.rs accepts `--jobs 1` and `--jobs 32` for both `fetch smoke` and `build regress`; the mutant `2..=fetch::MAX_JOBS` fails it (run locally). The issue's other deliverable (a manifest of exactly the cap loads through `Tier::load`) was already on main as `manifest_size_cap` in tools/corpus/tests/corpus.rs (#1127), so nothing was added for it. Orientation: removed `owner-todo` from closed issues #1228, #1256, #1257 and #1259, whose proposals the owner applied today (PRs #1312, #1311, #1309, #1305). The owner comment on #1158 is routed by PR #1258 and its issue is `owner-todo` since 14:51 UTC, so the scheduler left it out. The pending lessons stay for PR #1258, which deletes them.
- Result: round 1: no Opus findings (it answered `lane: light accepted`, but tools/corpus is in the tooling area and Codex answered strict, so the PR stays strict); Codex S1.1 minor (only the range ends were accepted, so a power-of-two-only parser passed) fixed in 9c29e905 by accepting every value 1..=32; round 2 (delta) clean from both reviewers; `ai-review` success posted on this commit, auto-merge on.
- Cost: about 25% of the context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: ok (rounds 1 and 2); B/M/m/n = 0/0/1/0; unique confirmed: S1.1, fixed in 9c29e905 (the parse test now covers every --jobs value); Opus-only: none; disputed: 0
- Lesson: none
- Ignored: none
