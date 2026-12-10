# Traceability: requirement → journeys → specs → tests

Checked by `cargo xtask check-specs` (spec: [specs/tooling/check-specs.md](tooling/check-specs.md)):
every journey ID and every feature spec must appear here; every journey ID and `specs/` path
mentioned here must exist.

How to read it:
- **Requirement:** a PLAN §1 requirement (R1–R13) or a PLAN §4 feature group (F-…).
- **Journeys:** IDs from `specs/journeys/*.md`. A journey's E2E test IDs are on its own
  `- test:` line (CONTRACT §4), so they are not repeated here.
- **Specs:** feature specs that implement the requirement.
- **Other tests:** checks that are not journey E2E tests (judge probes, unit, fuzz, policy).

Empty cells are open work: the journeys are written by #6–#9 and #42 (all written now), and the specs by the milestone
that builds each feature (PLAN §8).

## PLAN §1 requirements

| Req | Requirement | Journeys | Specs | Other tests |
|---|---|---|---|---|
| R1 | Security first: forbid unsafe, limits, no JS, fuzzing | J-RD-04, J-RD-05, J-RD-13, J-RD-18, J-RD-27, J-RD-28, J-RD-29, J-ANN-09, J-ANN-11, J-ANN-14, J-ANN-18, J-ANN-22, J-ANN-23, J-ANN-24, J-PG-02, J-PG-11, J-PG-15, J-ED-04, J-ED-05, J-OS-01, J-OS-06, J-FM-05, J-FM-06, J-FM-07, J-FM-12, J-SC-01, J-SC-05, J-SC-07, J-SC-08, J-SC-09, J-SG-02, J-SG-05, J-SG-10, J-PC-03 | [specs/cli/jpdf-cli.md](cli/jpdf-cli.md), [specs/core/backend-traits.md](core/backend-traits.md), [specs/core/limits-ceiling.md](core/limits-ceiling.md), [specs/core/decode-work-limits.md](core/decode-work-limits.md), [specs/core/resolve-cache.md](core/resolve-cache.md), [specs/core/memory-budget.md](core/memory-budget.md), [specs/core/memory-charging.md](core/memory-charging.md), [specs/core/syntax-memory.md](core/syntax-memory.md), [specs/core/runtime-memory.md](core/runtime-memory.md), [specs/core/allocator.md](core/allocator.md), [specs/tooling/fuzz.md](tooling/fuzz.md), [specs/tooling/fsio.md](tooling/fsio.md), [specs/tooling/cli-dependency-gate.md](tooling/cli-dependency-gate.md), [specs/tooling/limits.md](tooling/limits.md), [specs/tooling/mem-lint.md](tooling/mem-lint.md) | judge policy; judge crash grading; `jpdf-cli` limit tests; `jpdf-cli` dependency gate (#146 phase gate); `jpdf-alloc` count and cap tests and `jpdf-cli` memory tests (`JPDF_MEM_CAP_MIB`, `JPDF_MEM_REPORT`); `jpdf-fsio` FIFO-open test; judge nightly fuzz + `cargo xtask fuzz --short` in `ci linux`; `cargo xtask limits` (seven 500 MiB hostile files under the 2 GiB limit, in `cargo xtask nightly`; xtask/src/limits/tests.rs); `cargo xtask mem-lint` in `ci linux` (xtask/src/mem_lint/tests.rs, fixture xtask/tests/fixtures/mem-lint) |
| R2 | Performance (never at the cost of R1) | J-RD-01, J-RD-26 | [specs/tooling/bench.md](tooling/bench.md), [specs/core/file-bytes.md](core/file-bytes.md), [specs/core/doc-state.md](core/doc-state.md), [specs/core/reader-input.md](core/reader-input.md), [specs/core/job-tally.md](core/job-tally.md), [specs/core/cancel.md](core/cancel.md), [specs/core/supply-loop.md](core/supply-loop.md), [specs/tooling/reader-lint.md](tooling/reader-lint.md) | judge `smoke_bench_ratio`; `cargo xtask bench` (nightly via #19); the chunked file store's supply checks and reads (crates/jpdf-syntax/src/file_bytes_tests.rs); the document state's restore after each kind of write (crates/jpdf-syntax/src/doc_state_tests.rs); the reader on the store, every token across a chunk boundary (crates/jpdf-syntax/src/input_tests.rs); `NeedData` through the reader with the restore and the rerun (crates/jpdf-syntax/src/need_data_tests.rs); per-job budgets and `open` as one job (crates/jpdf-syntax/src/job_tally_tests.rs, crates/jpdf-engine/tests/job.rs); the cancel signal at every budget checkpoint, the open stopped at each one (crates/jpdf-syntax/src/cancel_tests.rs, crates/jpdf-engine/tests/cancel.rs); the engine's supply loop, a starved open answering as the whole one, and its read log (crates/jpdf-engine/tests/supply.rs); `cargo xtask reader-lint` in `ci linux` (arms that catch `NeedData`, catch-all error arms, `Cell`s outside `DocState`, ADR 0045 Enforcement 2; xtask/src/reader_lint/tests.rs) |
| R3 | Platforms: macOS and web first | J-FA-01 | [specs/ui-web/app-skeleton.md](ui-web/app-skeleton.md), [specs/ui-macos/app-skeleton.md](ui-macos/app-skeleton.md) | `cargo xtask ci linux` (`e2e.web.app_start_empty`), `cargo xtask ci macos` (`e2e.macos.app_start_empty`, sandbox + hardened runtime check) |
| R4 | Untrusted native layer | J-RD-05, J-RD-23, J-ANN-16, J-ANN-23, J-ANN-24, J-PG-03, J-ED-03, J-ED-04, J-FM-01, J-FM-08, J-FM-11, J-SC-07, J-SG-04, J-SG-05, J-SG-06, J-PC-02 | [specs/core/limits-ceiling.md](core/limits-ceiling.md) | `jpdf-engine` tests: caller `Limits` clamped to the defaults |
| R5 | Spec coverage: ISO 32000-2 + real-world 1.x + repair | | [specs/cli/jpdf-cli.md](cli/jpdf-cli.md), [specs/core/recovery.md](core/recovery.md), [specs/core/rebuild.md](core/rebuild.md), [specs/core/streams.md](core/streams.md), [specs/core/xref.md](core/xref.md), [specs/core/filters.md](core/filters.md), [specs/core/repeated-keys.md](core/repeated-keys.md), [specs/core/resume.md](core/resume.md), [specs/tooling/arlington.md](tooling/arlington.md) | judge open rate; the stream data start against its engine table (crates/jpdf-syntax/tests/stream_start.rs); cross-reference streams and hybrid files (each `/W`, `/Index`, entry type, data length and `/XRefStm` case, crates/jpdf-syntax/src/xref_stream_tests.rs); the repeated-key engine table (crates/jpdf-cos/tests/repeated_keys.rs; the encryption dictionary's, crates/jpdf-crypt/tests/repeated_keys.rs); where a failed parse resumes (each malformed path's `Resume` and its near miss, crates/jpdf-syntax/src/resume_tests.rs); `jpdf-filters` unit tests (the chain, each decoder, the decoded-size limits, crates/jpdf-filters/src/tests.rs) and the `filters` fuzz target; `jpdf-engine` recovery tests (each tolerance's fixture and near miss, crates/jpdf-engine/tests/recovery.rs); the rebuild scan's resume rules and bounds (crates/jpdf-syntax/src/scan_tests.rs); the rebuild through the engine and the CLI against qpdf, mutool and pdfinfo (crates/jpdf-engine/tests/rebuild.rs, tools/jpdf-cli/tests/cli.rs); `cargo xtask arlington` (vendored Arlington model matches the pin, parses, checks, compiles; offline) in `ci linux` |
| R6 | Test corpus with rendering compared to other engines | J-ANN-01, J-ANN-07, J-ANN-21, J-ANN-26, J-PG-03, J-OS-02, J-OS-03, J-OS-04, J-OS-05 | [specs/tooling/corpus.md](tooling/corpus.md), [specs/tooling/nightly.md](tooling/nightly.md) | judge render ratchet; `jpdf-corpus` tests (manifest rules, verified fetch, committed regress manifest: URLs from pinned sources, per-source counts); `cargo xtask nightly` regress run under the judge limits with a diff against the previous night (xtask/src/nightly/tests.rs) |
| R7 | Feature parity with PDFgear | (see F-rows below) | | |
| R8 | UI: PDFgear ideas, native look | (every journey; mapping in the UI spec), J-PC-06, J-PC-09, J-PC-10 | [specs/ui/information-architecture.md](ui/information-architecture.md), [specs/ui/shortcuts.md](ui/shortcuts.md), [specs/ui/accessibility.md](ui/accessibility.md) | judge `ui_spec_present`; axe-core and XCUITest accessibility audits (#12, #13) |
| R9 | Dependencies behind our own traits | | [specs/core/backend-traits.md](core/backend-traits.md), [specs/core/backend-flate.md](core/backend-flate.md), [specs/core/backend-crypto.md](core/backend-crypto.md), [specs/core/decode-work-limits.md](core/decode-work-limits.md), [specs/tooling/admit.md](tooling/admit.md) | judge dependency policy; `jpdf_traits::conformance` suites (each adapter must pass its trait's suite; `MinizFlate` passes the flate suite, crates/jpdf-backends/src/flate/tests.rs; `OwnCrypto` passes the hasher suite, crates/jpdf-backends/src/crypto/tests.rs, and the cipher suite, crates/jpdf-backends/src/crypto/cipher_tests.rs); the adapters' `jpdf-mem` charges (crates/jpdf-backends/tests/flate_memory.rs, crypto_memory.rs, cipher_memory.rs); fuzz targets `backend_flate` and `backend_crypto`; `cargo xtask admit` (a candidate crate against the license and `unsafe` admission rules, `cargo vet` and the build-time rule before it is added; xtask/src/admit/tests.rs) |
| R10 | Licensing: MIT, permissive deps, no committed corpora | | [specs/tooling/licenses.md](tooling/licenses.md) | judge license policy; `npm run licenses` in `ci linux` (production tree strict, test/build tools per CONSTITUTION 10; `scripts/licenses.test.mjs`) |
| R11 | Web: static only, files never leave the device | J-RD-01, J-RD-03, J-RD-24, J-ANN-14, J-ANN-15, J-ANN-22, J-PG-13, J-OS-05, J-FM-07, J-SG-09, J-SG-10, J-PC-08 | | |
| R12 | Digital signatures: verify, PAdES, timestamps, LTV | J-SG-01, J-SG-02, J-SG-03, J-SG-06, J-SG-09 | | |
| R13 | No human in the loop: specs, tests, ratchets decide | | [specs/tooling/check-specs.md](tooling/check-specs.md), [specs/tooling/metrics.md](tooling/metrics.md), [specs/tooling/next-session.md](tooling/next-session.md), [specs/tooling/status.md](tooling/status.md), [specs/tooling/design-technical.md](tooling/design-technical.md), [specs/tooling/issue-lint.md](tooling/issue-lint.md), [specs/tooling/check-instructions.md](tooling/check-instructions.md), [specs/tooling/dashboard.md](tooling/dashboard.md), [specs/tooling/ci-linux.md](tooling/ci-linux.md), [specs/tooling/ci-macos.md](tooling/ci-macos.md), [specs/tooling/protected-tests.md](tooling/protected-tests.md) | `cargo xtask check-specs`; `cargo xtask metrics` (retro input, AUTOMATION §11; xtask/tests/metrics.rs); `cargo xtask next-session` (the scheduler, ADR 0011 §2; xtask/tests/next_session.rs); `cargo xtask status` (the generated status, #386; xtask/tests/next_session.rs `status_*`); the design session is process text (ops/tick/review.md step 6, ops/tick/design-technical.md); its pick is next-session step 6 (xtask/tests/next_session.rs `step6_*`); `cargo xtask issue-lint` (area:/origin: labels, ADR 0011 §4; xtask/tests/issue_lint.rs); `cargo xtask check-instructions` (the instruction lint, ADR 0028; xtask/src/instructions.rs tests); `cargo xtask dashboard` (the Pages metrics dashboard's snapshot; xtask/src/dashboard.rs tests); the dashboard page (apps/web/e2e/dashboard.spec.ts); `cargo xtask ci linux`'s check order (xtask/src/ci_linux.rs tests); `cargo xtask ci macos`'s step order (xtask/src/ci_macos/tests.rs); `cargo xtask protected-tests` (the tests of protected files from one manifest, ADR 0014; xtask/src/protected_tests/tests.rs) |

## PLAN §4 features (Phase 1)

| Req | Feature group | Journeys | Specs | Other tests |
|---|---|---|---|---|
| F-RD-1 | Reader: open (incl. password), fast first page, progressive loading | J-RD-01, J-RD-02, J-RD-03, J-RD-04, J-RD-05, J-RD-23, J-RD-24, J-RD-26, J-RD-27, J-RD-29, J-RD-30, J-PC-02, J-PC-05 | [specs/cli/jpdf-cli.md](cli/jpdf-cli.md), [specs/core/security-handler.md](core/security-handler.md) | judge `info`; `jpdf-crypt` unit tests (qpdf-made vectors for revisions 2 to 4, crates/jpdf-crypt/src/tests.rs) |
| F-RD-2 | Reader: views (single, continuous, two-page, cover), fit, zoom, rotate view | J-RD-06, J-RD-07, J-RD-08, J-RD-09, J-RD-25 | | |
| F-RD-3 | Reader: sidebar (thumbnails, outline, annotations, attachments, layers) | J-RD-10, J-RD-11, J-RD-12, J-RD-13, J-RD-14 | | |
| F-RD-4 | Reader: search, text select + copy, links | J-RD-15, J-RD-16, J-RD-17, J-RD-18, J-RD-28, J-RD-31 | | judge `text` |
| F-RD-5 | Reader: read/presentation mode, page tint, print, properties | J-RD-19, J-RD-20, J-RD-21, J-RD-22, J-PC-04 | | |
| F-AN-1 | Annotate: text markup (highlight, underline, strikeout, squiggly) | J-ANN-01, J-ANN-02, J-ANN-03 | | judge `annotate` |
| F-AN-2 | Annotate: sticky note, text box, callout | J-ANN-04, J-ANN-05, J-ANN-06 | | |
| F-AN-3 | Annotate: shapes, ink, eraser | J-ANN-07, J-ANN-08, J-ANN-09, J-ANN-10, J-ANN-11, J-ANN-12 | | |
| F-AN-4 | Annotate: stamps, visual signatures | J-ANN-13, J-ANN-14, J-ANN-15 | | |
| F-AN-5 | Annotate: properties, replies/status, flatten, XFDF/FDF | J-ANN-16, J-ANN-17, J-ANN-18, J-ANN-19, J-ANN-20, J-ANN-21, J-ANN-22, J-ANN-23, J-ANN-24, J-ANN-25, J-ANN-26 | | |
| F-ED-1 | Edit: existing text (font substitution warning) | J-ED-01 | | |
| F-ED-2 | Edit: add text, images, links; move/resize/delete images | J-ED-02, J-ED-03, J-ED-04, J-ED-05 | | |
| F-ED-3 | Edit: watermark, header/footer, Bates, background | J-ED-06, J-ED-07, J-ED-08, J-ED-09 | | |
| F-ED-4 | Edit: crop; true redaction + metadata scrub | J-ED-10, J-SC-06, J-SC-07, J-SC-08, J-SC-09, J-SC-10 | | judge `redact` |
| F-PG-1 | Pages: insert, delete, extract, reorder, rotate, duplicate | J-PG-01, J-PG-02, J-PG-03, J-PG-04, J-PG-05, J-PG-06, J-PG-07, J-PG-08, J-PG-13, J-PG-15, J-PG-16 | | |
| F-PG-2 | Pages: merge, split, page labels, bookmark editing | J-PG-09, J-PG-10, J-PG-11, J-PG-12, J-PG-14 | | |
| F-FM-1 | Forms: fill, safe calculations, create/edit fields, flatten | J-FM-01, J-FM-02, J-FM-03, J-FM-04, J-FM-05, J-FM-06, J-FM-07, J-FM-08, J-FM-09, J-FM-10, J-FM-11, J-FM-12 | | judge `fill` |
| F-SC-1 | Security: encrypt AES-256 R6, decrypt, permissions/passwords | J-SC-01, J-SC-02, J-SC-03, J-SC-04, J-SC-05 | [specs/core/security-handler.md](core/security-handler.md) | judge `encrypt` |
| F-SC-2 | Signatures: verify (integrity, chain, trust, timestamp, MDP, changes) | J-SG-01, J-SG-02, J-SG-03, J-SG-04, J-SG-09, J-SG-11 | | judge `verify-signatures` |
| F-SC-3 | Signatures: sign PAdES B-B…B-LTA, certification, visible appearance | J-SG-05, J-SG-06, J-SG-07, J-SG-08, J-SG-09, J-SG-11 | | judge `sign` |
| F-SC-4 | Timestamps and OCSP/CRL (opt-in, parsed as untrusted) | J-SG-09, J-SG-10 | | |
| F-OS-1 | Save: incremental, full rewrite, compress | J-OS-01, J-OS-02, J-OS-03, J-OS-06, J-PC-01, J-PC-03, J-PC-07 | | judge `rewrite` |
| F-OS-2 | Convert: image → PDF, PDF → images | J-OS-04, J-OS-05 | | judge `render` |

## PLAN §4 features (Phase 2)

| Req | Feature group | Journeys | Specs | Other tests |
|---|---|---|---|---|
| F-P2-1 | OCR | | | |
| F-P2-2 | PDF → Office, then Office → PDF | | | |
| F-P2-3 | AI chat/summarize (no backend) | | | |
| F-P2-4 | Batch, compare, PDF/A | | | |
| F-P2-5 | iOS, then Android | | | |
| F-P2-6 | Read aloud (text to speech) | | | |
