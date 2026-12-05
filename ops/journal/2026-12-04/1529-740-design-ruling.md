## 15:29 UTC #740 Design: technical on PR #740 (#558): ruling, final check found a description major, owner question
- Session: design-technical needs-design #740
- Picked: step 6 (Design: technical, §8) because PR #740 was escalated after its round-5 final check reported two spec nits (R5.1, R5.2)
- Did: merged origin/main into the PR (430df13; ops/LESSONS.md conflict resolved to main's copy, since #736 had already moved the same pending lesson); output 3: Design ruling deferring R5.1 and R5.2 to #741 under ADR 0010 point 7; design final check (round 6): both reviewers accepted both rulings, the subagent found R6.1 [major], a false line in the PR description (the round-3 "every entry is null" rule, which I carried over when rewriting the description); fixed the description, then output 4: Design question on #558 (options: merge as is, one more check, close), `owner-todo` on #558, `needs-design` removed from the PR
- Result: PR #740 parked for the owner, draft, `ai-review` failure on the head
- Cost: ~35% of context; review rounds 6 (design final check; cap was 4 + final); regraded 0, overturned 0; deferred: #741
- Codex: ok; B/M/m/n = 0/0/0/0; unique confirmed: none; Opus-only: R6.1; disputed: 0
- Lesson: see ops/lessons/pending/2026-12-04-1529-740-design-ruling.md
- Ignored: none
