## 13:02 UTC #1045 Encrypt chain probe reads stdout only; item 8 wording exact
- Session: worker ready #1045
- Picked: i because the capacity split gave the product queue (3 of the newest 12 work records are Ops), no exit-path issue was ready, and #1045 was the lowest-numbered ready product issue
- Did: PR #1506. `encrypt_chains.py`'s `widths` reads each engine's stdout only (S4.2 of PR #1043). Probed under a scratch dir named `MediaBox [ 0 0 42 10 ]`: main's script gave qpdf width 42 on the three refused rows, the new one reproduces `encrypt_chains.tsv` byte for byte. Item 8 of specs/core/security-handler.md and the xref.rs comment name the refused `dict` rows exactly (R4.2); the encrypt_chains.rs module doc names both error sources (R5.1). Round 1 also fixed the stale 500-of-2899 count (now 550 of 3568, older figures dated to #976) and the `/Root 0 0 R` case (a reference counts only to an object numbered above 0).
- Result: `ai-review` success posted on this commit, auto-merge on
- Cost: ~35% of context; review rounds 1/4; regraded 0, overturned by the next reviewer 0; deferred: #1507
- Codex: ok; B/M/m/n = 0/0/2/0; unique confirmed: S1.1's `0 0 R` part (fixed in 1918e465, wording); Opus-only: R1.2 (nit); disputed: 0
- Lesson: none
- Ignored: none
