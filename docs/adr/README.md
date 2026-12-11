# Product ADRs

The decisions about the product (ops/areas.toml, areas of `kind = "product"`): the engine, the
apps and bindings, and the tooling that builds and tests them. Process decisions (the sessions,
the scheduler, reviews, retros, capacity, the judge) are in [ops/adr/](../../ops/adr/README.md);
a decision is filed by the kind of what it mainly constrains (ADR 0029, ops/PRINCIPLES.md P18).

**One number sequence.** ADR numbers run across both folders and are never reused or
renumbered; a new ADR takes the number after the highest in either folder or in an open PR.
`ADR NNNN` in any file means the one ADR with that number, wherever it is.

| ADR | Kind | File and title |
|---|---|---|
| 0002 | product | [0002-web-e2e-ids-and-site.md](0002-web-e2e-ids-and-site.md): Web E2E test IDs, site layout and build tooling |
| 0003 | product | [0003-macos-project-and-e2e-ids.md](0003-macos-project-and-e2e-ids.md): macOS project format, signing and E2E test IDs |
| 0004 | product | [0004-limits-and-backend-errors-in-jpdf-traits.md](0004-limits-and-backend-errors-in-jpdf-traits.md): `Limits` and the backend error type live in jpdf-traits |
| 0005 | product | [0005-fuzz-project-outside-the-workspace.md](0005-fuzz-project-outside-the-workspace.md): The fuzz project lives outside the workspace; seeds are generated |
| 0006 | product | [0006-arlington-model-fetched-by-pin-not-committed.md](0006-arlington-model-fetched-by-pin-not-committed.md): The Arlington model is fetched by pinned commit and tree id, never committed |
| 0007 | product | [0007-arlington-tsvs-vendored-and-checked-against-the-pin.md](0007-arlington-tsvs-vendored-and-checked-against-the-pin.md): The Arlington TSVs are vendored and checked against the pin offline |
| 0008 | product | [0008-caller-limits-are-clamped-to-the-defaults.md](0008-caller-limits-are-clamped-to-the-defaults.md): Caller limits are clamped to the defaults at the engine facade |
| 0013 | product | [0013-multi-step-tools-report-each-step.md](0013-multi-step-tools-report-each-step.md): Multi-step xtask tools hide which step ran and which failed |
| 0016 | product | [0016-backend-selection.md](0016-backend-selection.md): Backend selection: one PLAN §3 candidate passes admission, the rest are our own |
| 0017 | product | [0017-memory-architecture.md](0017-memory-architecture.md): The memory budget is predicted by a model, so every review finds another uncounted case |
| 0021 | product | [0021-lenient-reading-and-repair.md](0021-lenient-reading-and-repair.md): Every lenient read decides on its own what to recover, so each one is a new review |
| 0022 | product | [0022-standard-security-handler-boundary.md](0022-standard-security-handler-boundary.md): The standard security handler has no decided trust boundary, so each of its five issues would improvise one |
| 0023 | product | [0023-archive-member-corpus-rows.md](0023-archive-member-corpus-rows.md): Corpus rows for PDFs inside zip archives, and the `wide` shards |
| 0024 | product | [0024-compiled-read-gate-cells-and-coverage-fixtures.md](0024-compiled-read-gate-cells-and-coverage-fixtures.md): A compiled-read gate pins each configuration cell and each coverage clause with a fixture |
| 0025 | product | [0025-tolerance-shapes-are-enumerated.md](0025-tolerance-shapes-are-enumerated.md): A tolerance accepts a closed set of shapes, measured against the engines on all its neighbors |
| 0032 | product | [0032-a-test-without-libtest-takes-a-closed-argument-set.md](0032-a-test-without-libtest-takes-a-closed-argument-set.md): A test binary without libtest takes a closed argument set, and every allocator call in a counter test is checked by the next read |
| 0033 | product | [0033-a-repeated-key-is-read-by-one-rule-and-a-tolerance-lands-with-its-table.md](0033-a-repeated-key-is-read-by-one-rule-and-a-tolerance-lands-with-its-table.md): A repeated dictionary key is read by one rule in jpdf-syntax, and a security handler tolerance lands only with its engine table |
| 0037 | product; also process: the judge, guard and protected-path checks it prescribes | [0037-bindings-cross-a-hand-written-byte-abi.md](0037-bindings-cross-a-hand-written-byte-abi.md): Bindings cross a hand-written byte ABI in one protected file each, not a generator runtime |
| 0039 | product | [0039-an-exempt-tolerance-the-engines-split-on-stays-while-it-hides-nothing.md](0039-an-exempt-tolerance-the-engines-split-on-stays-while-it-hides-nothing.md): An exempt tolerance stays while qpdf or most engines read it so and it hides no page |
| 0040 | product | [0040-the-rebuild-scan-resumes-where-the-parser-says-a-failed-value-stopped.md](0040-the-rebuild-scan-resumes-where-the-parser-says-a-failed-value-stopped.md): The rebuild scan resumes where the parser says a failed value stopped, never at a byte count |
| 0044 | product | [0044-a-tool-opens-its-repository-inputs-without-following-links.md](0044-a-tool-opens-its-repository-inputs-without-following-links.md): A tool opens its repository inputs with no link at any component, in one open; its writes are checked once |
| 0045 | product | [0045-a-reader-run-that-stops-for-missing-bytes-keeps-only-what-a-resumable-reader-committed.md](0045-a-reader-run-that-stops-for-missing-bytes-keeps-only-what-a-resumable-reader-committed.md): A reader run that stops for missing bytes keeps only what a resumable reader committed, so no read needs the whole file in memory |
| 0046 | product | [0046-a-job-checks-only-its-trace-runs-on-replicas-and-keeps-edits-in-an-overlay.md](0046-a-job-checks-only-its-trace-runs-on-replicas-and-keeps-edits-in-an-overlay.md): A job checks only its own trace, so its result doesn't depend on history; workers hold replicas; edits live in an overlay over an unchanged base |
| 0049 | product | [0049-the-open-path-decodes-stream-data-through-one-seam-and-one-budget.md](0049-the-open-path-decodes-stream-data-through-one-seam-and-one-budget.md): The open path decodes stream data through one seam that jpdf-filters implements, one decode counter in jpdf-syntax and the backends jpdf-engine builds |
| 0050 | product | [0050-a-corpus-build-longer-than-a-session-resumes-from-checked-archive-records.md](0050-a-corpus-build-longer-than-a-session-resumes-from-checked-archive-records.md): A corpus build longer than a session resumes from checked per-archive records, and keeps what it read |
| 0051 | product | [0051-the-first-apps-build-final-shape-interfaces-whose-missing-implementations-report-unsupported.md](0051-the-first-apps-build-final-shape-interfaces-whose-missing-implementations-report-unsupported.md): The first apps build final-shape interfaces whose missing implementations draw a reported placeholder, behind one versioned byte protocol |
| 0052 | product | [0052-the-resident-cap-lands-after-the-readers-that-read-past-it-resume.md](0052-the-resident-cap-lands-after-the-readers-that-read-past-it-resume.md): The resident file cap lands after the rebuild scan and the page tree walk have commit points, so it counts the segments ADR 0045 point 8 names; amends ADR 0045 task order |

## Process ADRs moved to ops/adr/ by ADR 0029

A record written before ADR 0029 (a journal, a retro, an audit, an older ADR) may name one of
these as `docs/adr/<file>`: the file is now at the path below, under the same name. Later
process ADRs are listed in [ops/adr/README.md](../../ops/adr/README.md), and here too (below)
only when they also constrain the product.

| ADR | Kind | Path |
|---|---|---|
| 0001 | process; also product: the order in which spec ambiguities are decided | [ops/adr/0001-record-architecture-decisions.md](../../ops/adr/0001-record-architecture-decisions.md) |
| 0009 | process; also product: its table grades threats to what ships | [ops/adr/0009-security-severity-and-release-gates.md](../../ops/adr/0009-security-severity-and-release-gates.md) |
| 0010 | process | [ops/adr/0010-review-rounds-converge.md](../../ops/adr/0010-review-rounds-converge.md) |
| 0011 | process | [ops/adr/0011-session-types-and-scheduler.md](../../ops/adr/0011-session-types-and-scheduler.md) |
| 0012 | process | [ops/adr/0012-light-lane-for-process-prs.md](../../ops/adr/0012-light-lane-for-process-prs.md) |
| 0014 | process; also product: the `xtask protected-tests` runner | [ops/adr/0014-tests-of-protected-files.md](../../ops/adr/0014-tests-of-protected-files.md) |
| 0015 | process | [ops/adr/0015-planner-reruns-for-new-issues.md](../../ops/adr/0015-planner-reruns-for-new-issues.md) |
| 0018 | process | [ops/adr/0018-daily-retro-for-r13.md](../../ops/adr/0018-daily-retro-for-r13.md) |
| 0019 | process | [ops/adr/0019-a-milestone-holds-its-exit-path.md](../../ops/adr/0019-a-milestone-holds-its-exit-path.md) |
| 0020 | process | [ops/adr/0020-owner-feed-session.md](../../ops/adr/0020-owner-feed-session.md) |
| 0026 | process; also product: the workspace lint configuration and build scripts it governs (`Cargo.toml`, `build.rs`) | [ops/adr/0026-rust-source-rules-are-decided-by-the-compiler.md](../../ops/adr/0026-rust-source-rules-are-decided-by-the-compiler.md) |
| 0027 | process | [ops/adr/0027-product-and-ops-capacity-split.md](../../ops/adr/0027-product-and-ops-capacity-split.md) |
| 0028 | process | [ops/adr/0028-a-session-loads-only-its-own-instructions.md](../../ops/adr/0028-a-session-loads-only-its-own-instructions.md) |

## Other process ADRs that also constrain the product

A process ADR not moved by ADR 0029 that also constrains the product gets a row here, so both
sides see it (ADR 0029 clause 1); one that constrains only the process is listed only in
ops/adr/README.md.

| ADR | Kind | Path |
|---|---|---|
| 0029 | process; also product: its lint `xtask/src/decisions.rs` is `tooling` code, and it sets what `docs/adr/` holds | [ops/adr/0029-decisions-are-filed-by-kind.md](../../ops/adr/0029-decisions-are-filed-by-kind.md) |
| 0034 | process; also product: its lints and sweep read and fix the product's descriptive docs (PLAN.md, `specs/`) | [ops/adr/0034-one-home-per-rule-and-a-bounded-consistency-sweep.md](../../ops/adr/0034-one-home-per-rule-and-a-bounded-consistency-sweep.md) |
