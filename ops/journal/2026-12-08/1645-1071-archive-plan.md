## 16:45 UTC #1071 Regress sample 1/2: the archive sample's plan and pins on RepoInput
- Session: worker ready #1071
- Picked: i because the capacity split put the product queue first (4 of the newest 12 work records are Ops), and #1071 is its lowest-numbered exit-path issue; its dependencies #1064 and #1070 are closed
- Did: PR #1171 carries PR #1046's archive planner (`plan_sample`, `source_counts`, `par_map`, the member cap charged while planning), `sources.rs`'s archive sets and the committed pins file onto task 1's `RepoInput`: `archive::load_pins(root)` reads the pins with `jpdf_fsio::read_repo_input`, `pins_from(&RepoInput)` parses them (the text parser is crate-private), and pin errors name the pins file's line instead of the pinned URL, length or blob id (ADR 0044 clause 4). specs/tooling/corpus.md item 10. The count reached 1 598 added lines with the member reads and the curl reads, so both moved to #1072, as #1071's body allows for the member reads (comment on #1072 lists what moved); the PR adds 1 377 + 111 lines in round 1's fixes (the 204-line pins file is generated data)
- Result: round 2 clean; `ai-review` success posted on this commit, auto-merge on
- Cost: about 45% of the context; review rounds 2/4; regraded 0, overturned by the next reviewer 0; deferred: none
- Codex: unavailable: usage limit until 2026-12-11; B/M/m/n = 0/0/0/0; unique confirmed: none; Opus-only: R1.1 to R1.4 (two sets planned together, directory read length, the 32-worker cap, the committed pins read twice); disputed: 0
- Lesson: none
- Ignored: none
