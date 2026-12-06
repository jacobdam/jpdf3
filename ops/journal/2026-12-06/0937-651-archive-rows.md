## 09:37 UTC #651 Corpus tiers 2/2 part 2/5: archive-member rows and ranged member fetch (PR #936)
- Session: worker ready #651
- Picked: i because the capacity split chose the product queue (7 of the newest 12 work records were Ops) and #651 is its lowest-numbered exit-path issue
- Did: claimed #651. Implemented ADR 0023 items 1 to 4 in tools/corpus: `Entry.member` (the `#zip=<name>;data=;csize=;method=` fragment, parsed only on the archive host `digitalcorpora.s3.amazonaws.com`, split at the last `#`, with the ADR's bounds), `ARCHIVE_HOSTS`, and a ranged fetch (`--range`, `--max-filesize <csize>`, a body buffer reserved at exactly `csize + 1`, `decode_member` through `jpdf_traits::Inflate` / `jpdf_backends::MinizFlate`, every decode failure an integrity failure). `--path-as-is` on every curl request. specs/tooling/corpus.md updated as the ADR's Consequences list (items 2, 4, 6, Limits, Security, Tests). Filed #937 (S1.11, pre-existing test gaps).
- Result: PR #936 passed review in round 3 (both reviewers clean). `ai-review` success posted on this commit, auto-merge on.
- Cost: about 45% of context; review rounds 3/4; regraded 1 (S1.2, accepted by both reviewers), overturned 0; deferred: #937
- Codex: ok; B/M/m/n = 1/8/3/0 (round 1), 0/1/0/0 (round 2), 0/0/0/0 (round 3); unique confirmed: S1.3 (`--path-as-is`), S1.4 (csize > size fetch test), S1.5 (archive URL 2048/2049 boundary), S1.6 (the ADR's claim that the judge's reader would fetch the whole archive was false: it percent-encodes the fragment), S1.7 and S2.1 (curl exit 63 paths), S1.8, S1.9, S1.10; Opus-only: none (R1.1 = S1.1); disputed: 0
- Lesson: see ops/lessons/pending/2026-12-06-0937-651-archive-rows.md
- Ignored: none
