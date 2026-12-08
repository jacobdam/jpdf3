# Process ADRs

The decisions about the process that builds jpdf (ops/areas.toml, areas of `kind = "process"`):
the sessions and their instructions, the scheduler, reviews, retros, capacity, the judge and the
records. Product decisions are in [docs/adr/](../../docs/adr/README.md); a decision is filed by
the kind of what it mainly constrains (ADR 0029, ops/PRINCIPLES.md P18). The design template,
[_TEMPLATE-design.md](_TEMPLATE-design.md), is here: it is the form of a Design: technical
session's output, whichever kind the ADR decides.

**One number sequence** across both folders: a new ADR takes the number after the highest in
either folder or in an open PR. The ADRs below up to 0028 were in `docs/adr/` until ADR 0029
moved them; records keep that path, and docs/adr/README.md maps it here. A new process ADR
gets its row here, and one in docs/adr/README.md too only when it also constrains the product.

| ADR | Kind | File and title |
|---|---|---|
| 0001 | process; also product: the order in which spec ambiguities are decided | [0001-record-architecture-decisions.md](0001-record-architecture-decisions.md): Record architecture decisions |
| 0009 | process; also product: its table grades threats to what ships | [0009-security-severity-and-release-gates.md](0009-security-severity-and-release-gates.md): Security issues carry a severity; only high+ block the owner preview |
| 0010 | process | [0010-review-rounds-converge.md](0010-review-rounds-converge.md): PR reviews converge: a severity rubric, delta re-reviews and a 4-round cap |
| 0011 | process | [0011-session-types-and-scheduler.md](0011-session-types-and-scheduler.md): Session types, a scheduler, and bounded escalation to design |
| 0012 | process | [0012-light-lane-for-process-prs.md](0012-light-lane-for-process-prs.md): A light lane for process PRs, and ADR 0011's not-yet-firing tasks moved out of M0 |
| 0014 | process; also product: the `xtask protected-tests` runner | [0014-tests-of-protected-files.md](0014-tests-of-protected-files.md): Tests of protected files stop running once their proposal is applied |
| 0015 | process | [0015-planner-reruns-for-new-issues.md](0015-planner-reruns-for-new-issues.md): Issues filed after the day's Planner run wait for the next UTC day while the loop idles |
| 0018 | process | [0018-daily-retro-for-r13.md](0018-daily-retro-for-r13.md): The retro measures activity, not whether the loop finishes milestones without the owner |
| 0019 | process | [0019-a-milestone-holds-its-exit-path.md](0019-a-milestone-holds-its-exit-path.md): A milestone holds its exit path; strict-list process issues go to `Ops` and keep their lane |
| 0020 | process | [0020-owner-feed-session.md](0020-owner-feed-session.md): One session routes every pending owner item; handled and routed stay text |
| 0026 | process; also product: the workspace lint configuration and build scripts it governs (`Cargo.toml`, `build.rs`) | [0026-rust-source-rules-are-decided-by-the-compiler.md](0026-rust-source-rules-are-decided-by-the-compiler.md): Rust-source rules are decided by the compiler where it can decide them; a text scan of Rust only over-reads |
| 0027 | process | [0027-product-and-ops-capacity-split.md](0027-product-and-ops-capacity-split.md): Step 10 splits worker capacity 3 product : 1 Ops, takes the exit path first, and ops security has its own track |
| 0028 | process | [0028-a-session-loads-only-its-own-instructions.md](0028-a-session-loads-only-its-own-instructions.md): A session loads the instructions for its own session type, not every session's |
| 0029 | process; also product: its lint `xtask/src/decisions.rs` is `tooling` code, and it sets what `docs/adr/` holds | [0029-decisions-are-filed-by-kind.md](0029-decisions-are-filed-by-kind.md): Decisions are filed by the kind of what they constrain: product or process |
| 0030 | process | [0030-audit-findings-are-filed-by-the-change-that-fixes-them.md](0030-audit-findings-are-filed-by-the-change-that-fixes-them.md): Audit findings are filed by the change that fixes them; a root-cause group goes to design by the Planner's group test |
| 0031 | process | [0031-an-issue-no-longer-wanted-is-pruned-by-a-named-authority.md](0031-an-issue-no-longer-wanted-is-pruned-by-a-named-authority.md): An issue that is no longer wanted is pruned, and only by an authority the close names |
| 0034 | process; also product: its lints and sweep read and fix the product's descriptive docs (PLAN.md, `specs/`) | [0034-one-home-per-rule-and-a-bounded-consistency-sweep.md](0034-one-home-per-rule-and-a-bounded-consistency-sweep.md): Each rule has one normative home; drift is caught by lints, a write-time line and a bounded sweep, and only mechanical cases are fixed without the owner |
| 0035 | process | [0035-a-pull-from-ops-is-held-by-its-term.md](0035-a-pull-from-ops-is-held-by-its-term.md): A pull from `Ops` is held by its own term; only an audit's or a retro's ask gets a `Pulled from Ops:` marker |
| 0036 | process | [0036-a-judge-check-trusts-only-unwritable-state-fails-closed-and-tests-each-failing-branch.md](0036-a-judge-check-trusts-only-unwritable-state-fails-closed-and-tests-each-failing-branch.md): A judge check trusts only state the PR can't write, fails closed on what it can't classify, and has a CI-run test that reaches each failing branch |
| 0038 | process | [0038-a-guard-bash-rule-only-over-reads-and-isolation-closes-reads.md](0038-a-guard-bash-rule-only-over-reads-and-isolation-closes-reads.md): A guard Bash rule only over-reads, stays bounded and fails closed; isolation, not the guard, closes reads |
| 0041 | process | [0041-a-guard-rule-against-a-remote-ref-write-reads-only-plain-words.md](0041-a-guard-rule-against-a-remote-ref-write-reads-only-plain-words.md): A guard rule against a remote ref write reads only plain words; any shell construct in a command that names a push blocks it |
| 0047 | process | [0047-a-guard-write-rule-finds-its-writer-in-any-position-and-reads-every-later-word.md](0047-a-guard-write-rule-finds-its-writer-in-any-position-and-reads-every-later-word.md): A guard write rule finds its writer in any position and reads every later word as an operand; a proposal that only changes how paths are compared adds no tool reading |
| 0048 | process | [0048-a-rejected-scope-regrade-is-a-quick-owner-question.md](0048-a-rejected-scope-regrade-is-a-quick-owner-question.md): A rejected scope regrade or dispute is a quick owner question, asked before the finding is built |

## Product ADRs that also constrain the process

A product ADR (in docs/adr/) that also constrains the process gets a row here, so both sides
see it (ADR 0029 clause 1).

| ADR | Kind | Path |
|---|---|---|
| 0037 | product; also process: the judge, guard and protected-path checks it prescribes | [docs/adr/0037-bindings-cross-a-hand-written-byte-abi.md](../../docs/adr/0037-bindings-cross-a-hand-written-byte-abi.md) |
