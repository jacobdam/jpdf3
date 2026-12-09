## 22:51 UTC #641 xtask cleanup (audit 0007): page-limit verdict, one release build, one bounded read, one JSON escaper
- Session: worker ready #641
- Picked: i because 3 of the newest 12 work records are Ops (share 1 in 4), so the product queue; no exit-path issue was ready, so the lowest-numbered product issue
- Did: PR #1262. AC.115: `dense_kids_opens_at_the_page_limit` (1 000 000 pages at 128 000 000 bytes, about 27 s in debug). AC.117: `bench::release_build` takes the target directory from `cargo metadata`, and `bounded::read_regular` is shared by nightly, ci linux and web (R1.1 found the web copy). AC.118: `metrics::json_str` calls `jpdf_bench::json::string`, which now escapes C1 too. AC.119: closed-form `entry_bytes`/`PAIR_BYTES`. New jpdf-testgen JSON tests kill the issue comment's mutants; cargo mutants: 65 caught, 8 unviable, 1 missed (`|` → `^` in `unicode_escape`, equivalent). Moved pending lesson 2044-1168-path-aliases to ops/lessons/design.md.
- Result: `ai-review` success posted on this commit, auto-merge on. Local: fmt, clippy -D warnings, nextest workspace 1572/1572 passed before round 1; touched tests re-run after each fix.
- Cost: about 45% of context; review rounds 3/4 (R1: 1 major, 2 minor, 1 nit fixed; R2: 1 minor, narrowed; R3: 1 nit fixed); regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: unavailable: usage limit (rounds 1 and 2 ran and exited 1; round 3 not run); B/M/m/n = n/a; unique confirmed: none; Opus-only: R1.1, R1.2, R1.3, R1.4, R2.1, R3.1; disputed: 0
- Lesson: none new. R2.1 (an empty `CARGO_HOME` doesn't isolate a test from cargo config in ancestor directories) is the ancestor-config entry ops/lessons/tooling.md already has.
- Ignored: none
