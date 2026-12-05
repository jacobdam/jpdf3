## 10:10 UTC #730 arlington: the --batch header size re-check tested at its boundary
- Session: none (the owner's interactive session, a trial of the ADR 0028 split instructions from PR #826)
- Picked: the owner asked for a small issue to try the split on; #730 (M1, `ready`, `area:tooling`), one boundary test. `cargo xtask status` on PR #826's branch picked `worker own-pr #826` itself (a draft without `ai-review`), so this pick is by hand.
- Did: moved `load_verified`'s `--batch` loop unchanged into `parse_batch` (tools/arlington/src/fetch.rs) and tested its size re-check directly: a blob at the cap is read, one framed byte past is refused as a limit naming its size, a second blob one past after a first at the cap too (R1.1), `usize::MAX` is a limit not an overflow; spec test list and wording (R1.2), specs/tooling/arlington.md. Hand mutants: check removed fails 2, `==` 3, `>=` 1, first-object-only 1. Moved the 0404 pending lesson (#514) into ops/LESSONS.md. Read the work through the split files only: ops/TICK.md (the core), ops/tick/worker.md, review.md, record.md.
- Result: PR #827, review rounds 1 (1 minor, 1 nit, both fixed in 62cfbf0) and 2 (clean); `ai-review` success posted on this record's head, auto-merge on. The trial found one wrong rewrite in PR #826: review.md's `Order (ADR 0011` / `§3)` across a line break had become `ops/tick/worker.md`; fixed there (87c14c7).
- Cost: about 15% of context for this issue; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: unavailable: codex not installed (both rounds)
- Lesson: one, in ops/lessons/pending/2026-12-05-1010-730-batch-header.md
- Ignored: none
