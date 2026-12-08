## 18:28 UTC #636 Arlington values: the ASCII name rule, split_items' depth boundary and six missed mutants
- Session: worker ready #636
- Picked: i because the capacity split gave the product queue (3 of the newest 12 work records are Ops, against a share of 1 in 4), no exit-path issue was ready, and #636 was the lowest-numbered ready product-area issue
- Did: PR #1177, tests only in tools/arlington/src/values.rs plus a sentence in specs/tooling/arlington.md's Tests list. AC.1: `Café` on a name-typed key is `not name`, untyped `[Café]` and default `@Café` are `malformed`. AS.8: `split_items` takes 16 nested brackets and refuses 17 (`MAX_DEPTH` pinned), quoted brackets don't count, and through `interpret` 15 levels inside a list are read while 16 are one `malformed` item. One case per mutant the audit's run missed (function_form guard, balanced, call_quoted `||`, the untyped `true` arm, both split_and guard mutants). cargo mutants on values.rs: 193 mutants, 150 caught, 43 unviable, 0 missed; two hand mutants (non-ASCII accepted, depth `>=` -> `>`) killed. Pending lessons left to PR #1176, which already moves all of them.
- Result: round 1 approved with a minor (the PR body still WIP, so the mutant record was missing) and a nit (two equivalent mutants worth recording), both fixed in the PR description; no round 2 (no blocker or major, no code change). `ai-review` success to be posted on this record commit, PR marked ready, auto-merge on
- Cost: about 25% of the session's context; review rounds 1/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: unavailable: codex exit 1, OpenAI usage limit reached (retry offered for 2026-12-11)
- Lesson: none
- Ignored: none
