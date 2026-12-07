# Lessons: engine

Read by a pick whose issue's `area:` lists `engine` in ops/areas.toml (the brief's `Load:` list). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Running `cargo vet` on a crate the repo doesn't use yet (admission pre-checks) → `--locked` reads the repo's
  `imports.lock`, which vet prunes to the audits the current graph needs, so it reports every new crate unaudited; copy
  the store into a scratch probe and run vet without `--locked` there ([journal](journal/2026-11-27/2223-303-admit.md)).
- A test asserts a std collection's capacity or layout (`HashMap` minimum capacity is 3 on aarch64, 7 on x86_64 for 2-byte entries) → read it from the value instead of hard-coding it, and run the crate once with `cargo nextest run -p <crate> --target x86_64-apple-darwin` before review: the mini is aarch64, the judge's runner x86_64 ([journal](journal/2026-11-29/0425-510-x86-hash-test.md)).
- A memory claim (a bounded-buffer "at most cap + one chunk", a "defaults fit" check, a rule for a caller that
  doesn't exist yet) → before round 1, state the allocation (reserve once, so capacity can't outgrow length), the
  failed-reservation path (no further heap allocation) and the cancel path; Codex found one of each in rounds 2–4 of
  PR #362 ([journal](journal/2026-11-26/2333-322-stderr-tail.md)). For a memory budget, summing the
  charged limits proves nothing: require an itemized reserve (or say plainly there is none), and before round 1 walk
  every allocation on the path (`Vec::new`/`collect`/`with_capacity`, decryption, each filter stage, the shrink copy,
  the final contiguous slice), saying for each whether it is capped, charged by capacity, or an uncharged estimate,
  and pin each per-item constant against a parsed worst-case shape. PR #142 rounds 1 to 3 and PR #186 rounds 1 to 4
  each found a missed term. Keep a rule for a future caller abstract ("only a size the engine computed and checked"):
  filter-specific examples (predictor rows, join buffers) belong in the caller's PR, where PR #232's drew S2.1 to
  S5.1 ([journal](journal/2026-11-21.md), PR #108; [journal](journal/2026-11-22.md), PR #142, PR #186, PR #232).
- Parsing hostile input: per-object caps don't bound a document (overlapping objects/xref
  sections re-parse the same bytes quadratically; several capped objects alive at once exceed
  2 GiB) → design it in from the start: charge a per-document lexing budget per byte, keep a per-document object budget, reject overlapping
  objects by byte span, keep one parsed object alive at a time, and store xref entries
  compactly ([journal](journal/2026-11-20.md), PR #24). Making a limit exact with a final whole-token check → the
  in-loop checks that stop a hostile token early (the memory bound) now look redundant and no result-based test
  notices their removal. Test the early stop: an over-long token with no terminator must fail with the limit error
  after a few lexed bytes ([journal](journal/2026-11-21.md), PR #140). The lexing budget is checked only before each
  token, so a parse that answers from its last token (a look-ahead that classifies bytes, an early `Unsupported` or
  `Malformed`) leaves those bytes unchecked: check the budget once before every answer, on all exit paths at once,
  with an exact-boundary test per path (PR #540 patched one path per round: S2.1, then S3.1,
  [journal](journal/2026-11-28/1448-78-lenient-read.md)).
- Examples of ops/tick/worker.md step 2's set-of-cases rule (promoted by retro 0007), kept for their specific facts: a
  spec or comment that claims a limit is "exact for every X" (every token kind, every error path, every resolve exit) → list the members
  of X (each `match` arm, each malformed return, each early return) and write one boundary row per member; PR #736
  reached the cap on test rows alone ([journal](journal/2026-11-30/0820-556-lexer-budget.md)). Interpreting a small
  text language (Arlington's value columns, any quoted list syntax) → write the tokenizer's rules for every level at
  once (per-type `;`, list `,`, function arguments, array whitespace, bracket balance) with quotes handled the same
  way at each, and test each rule's start and stop positions by mutation; PR #593 patched one level per round (S2.3
  lists, S3.2 gate arguments, S3.3 balance, S4.3 the `;` split, R4.1 quote starts)
  ([journal](journal/2026-11-29/0203-61-arlington-values.md)). Wrapping a streaming decoder's status codes
  (miniz_oxide `HasMoreOutput`, `NeedsMoreInput`) to decide "over the cap" versus "truncated" → probe every block
  type at the exact cap: miniz_oxide 0.8.9 rewrites a cut stream as `HasMoreOutput` on a full buffer with
  `HAS_MORE_INPUT`, and its stored-block state checks for room before input even without it; PR #724 fixed the
  Huffman case in round 1 and the stored case only in round 2 (R1.1, R2.1). Sweep every cut of a compressible and an
  incompressible stream at its own output length ([journal](journal/2026-11-30/0312-446-miniz-flate.md)). A CLI
  message change that echoes argument text (escaping, quoting, a new error) → list every message that prints an
  argument and run each with a `--password=<marker with =>` argument after the command, before it and with a
  non-UTF-8 byte on either side of the `=`, asserting the whole stderr line: PR #737's issue named only line breaks,
  and the reviewers found gaps across rounds 1 to 4: the value leak after the command (R1.1), the leak before it (R2.1), a lost escape in a cut flag name (S2.1), and untested command positions (S3.1, S4.1)
  ([journal](journal/2026-11-30/0904-557-stderr-escape.md)). Testing that every allocation site propagates a refused charge (a fake gauge, ADR 0017) → refuse one gauge read alone, not every read from k on, and assert the run ends at that read; put each push path at the push that grows its buffer (a push into spare capacity reads no gauge); count reads per loop for every loop that checkpoints, the look-ahead and trailer loops included; and pin the number of charging calls per operation so a site moved off the path fails. PR #726 found one more unreached path per round (R1.1, R2.1, R2.2, S3.3, S3.4, S4.3) ([journal](journal/2026-11-30/0409-513-syntax-mem.md)). Writing what a retry after a refused operation does (the state a failure leaves) → write it as "a new call on the same path" and list, in code order, each check it meets (an early overlap check, the re-parse, the per-document budgets, the cache), with a test per check, before round 1; PR #726 narrowed item 5 in rounds 1, 3 and 4 and the final check still found an early exit (S1.1, S3.1, S4.1, S5.1), which sent the PR to the owner ([journal](journal/2026-11-30/0409-513-syntax-mem.md)). A counter or framing test that seeds internal state (a
  byte count, a buffer position) → seed it the way a real stream reaches it (the buffer holding `count mod B` bytes,
  then updates that complete a block at the boundary, one byte at a time and as whole blocks from an empty buffer, in
  each encoding) and assert the raw counter too; Codex found one such unreachable or missing state per round in
  PR #755 (S1.2, S2.1, S2.2, S3.2, S4.1) ([journal](journal/2026-12-04/1820-569-hasher.md)). A shared-state primitive
  with a second reviewer (counters, reservations, locks) → write down which steps are atomic together and test each
  claimed atomicity with a schedule that pauses one thread inside a callback (a gauge read, an `Ord`); PR #551's
  admit race took rounds 2 to 4 (S2.1, S3.1, S3.3) to settle ([journal](journal/2026-11-28/2052-510-jpdf-mem.md)).
- Writing a conformance suite (details beyond the template's self-check) → lenient-read rules
  need a positive salvage check; every limit needs a per-axis/per-path boundary; compare whole
  results, not summaries (full outline segments, not count + bounding box); make tolerances
  relative or capped (an absolute 0.01 accepted any font matrix); count coverage from what
  the backend actually loaded (format, a reachable control path), never from fixture labels
  and never from the backend's pass/fail verdict (a failing backend would also fail
  coverage); check promised empty answers (`None`, empty lists) too; and keep toy
  implementations linear (an O(n) count inside a growth loop turned one test into 91 s).
  Decode options: a "flip the option, the result must differ" check proves only *different*
  (an error or a blank image differs too), so require fixtures where the explicit value overrides the
  implied one in every direction, and cap tolerances independently of the sample depth
  ([journal](journal/2026-11-21.md), PR #56, PR #67, PR #93, PR #123, audit 0001). Checking a backend-reported count
  whose unit the backend chooses (operations, work) → an absolute lower bound is covered by any flat rate (per
  sample, per input byte). Measure a difference between two inputs with the same output and at least the same length
  ([journal](journal/2026-11-21.md), PR #135).
- Generating test vectors or fixtures in code (bit writers, keystreams, edited PDFs) → the toy that "checks" them often
  shares the same tables, so a typo passes both: verify once with an independent implementation (CPython zlib,
  LibreSSL) and pin a size + checksum fingerprint so any generator change gets re-verified (PR #110). Edit generated
  PDFs as `Vec<u8>`: `String::from_utf8_lossy` changes byte lengths (binary header comment) and silently shifts
  offsets ([journal](journal/2026-11-21.md), [journal](journal/2026-11-20.md)).
- Proving a refusal without measuring memory → for "rejected before reading" (size, type), make the test file mode
  0200: an implementation that opens first fails with EACCES instead of the limit error. Skip only that half as root.
  FIFO/device inputs need a hang timeout in the test, not a plain `output()` ([journal](journal/2026-11-21.md), PR #104).
  For a fallible allocation that refuses a huge request (`isize::MAX` items), feed it input that is small but claims
  to be huge (an iterator whose `size_hint` says `isize::MAX` and that yields 3 items), so a mutant that skips the
  refusal returns quickly and fails instead of allocating without bound; never hand-mutate a test whose input really
  is huge ([journal](journal/2026-11-28/2052-510-jpdf-mem.md), PR #551).
- Caching results of hostile input (resolve cache, decoded streams) → test every rejection path twice (a second
  resolve after each kind of failure must fail the same way and cache nothing), pin cost formulas with literals and
  spare-capacity buffers (an expected value built from the constant under test pins nothing), and let the control
  case assert where the uncached path first fails ([journal](journal/2026-11-21.md), PR #139).
- Designing a lenient-read, repair or page-tree rule from reference-engine behavior → run every engine on the near
  misses too (an unused bad entry, a hidden later definition, the rule's own exception such as `/Prev 0` with a
  section at offset 0) before round 1: PR #584's eager open-time check followed mutool against qpdf and poppler
  (R1.1), and the fix's `/Prev 0` exception dropped a real section at offset 0 (R2.1)
  ([journal](journal/2026-11-29/0035-567-repair-design.md)). `qpdf --show-npages`, `mutool info` and pdfinfo print
  the root's `/Count`, not the kids they walk, so give every fixture a correct `/Count` (or the probe measures
  `/Count`), and probe every near miss you plan to reject before writing the rule: PR #734 rejected a root typed
  `/Page` that all three open (R1.1), and two fixtures without `/Count` made its engine claim false (S3.1)
  ([journal](journal/2026-11-30/0741-555-page-tree.md)).
- Workspace lints in tests → clippy's `allow-expect-in-tests` covers `#[test]` functions only, not helpers of an
  integration test file, so write those helpers to return `io::Result` and use `?`
  ([journal](journal/2026-11-24/0309-246-issue-lint.md)); `as` casts are denied in tests too, so convert floats with a
  bit-setting helper instead of adding an `allow` ([journal](journal/2026-11-21.md), PR #71). A test fixture that a
  lint rejects (a hand-written `Clone` on a `Copy` type, `non_canonical_clone_impl`) → never `allow` it
  (CONSTITUTION 5): make the impl generic with wider bounds than the `Copy` impl (`impl<T: Copy> Clone for P<T>`,
  `impl<T: Copy + Marker> Copy for P<T>`), so the lint, which reads the impl under its own bounds, doesn't apply;
  build expected values with an array repeat, since `vec![x; n]` clones too
  ([journal](journal/2026-11-30/0650-552-no-clone.md)).
- Deciding which input bytes a lenient read accepts (a tolerance) → don't take the byte classes from ISO 32000-2's tables: sweep all 256 byte values at each position through qpdf and mutool and group them by the engines' readings (VT, 0x0B, isn't Table 1 white space but qpdf skips it after `stream`), then enumerate every sequence up to the rule's look-ahead plus one, with a committed script and a test that reads its table (ADR 0025): PR #756 reached the cap testing one neighbor per round (R1.3, S4.1, R5.1). In a spec table of engine readings, record each engine's whole output (`| wc -c`, `od -c` on the whole stream, never `od | head`) and the exact fixture bytes, and state the reading rule once and check every row against it before round 1: a truncated view made two false cells (PR #756 rounds 1 and 3) and row-by-row fixes made rows contradict each other (R2.2, R3.1) ([journal](journal/2026-12-04/1959-757-tolerance-design.md), PR #758 R1.1, R2.2; [journal](journal/2026-12-04/1910-571-streams.md)).
- A perf issue filed with throughput numbers from an older PR → re-measure on main with a throwaway release-build example (and a `sample` profile) before designing the change: #26's 50 MB/s "mostly per-name allocation" was 187 MB/s after the jpdf-mem migration, names were faster than integers, and a one-allocation prototype gained nothing, so the issue closed by measurement ([journal](journal/2026-12-05/0350-26-lexer-measured.md)).
- A spec sentence that bounds a buffer's growth or lists a crate's allocation sites → before round 1, derive the bound from the helper's exact rule (`jpdf-mem`'s `try_reserve`: the largest of the length needed, twice the old capacity and 8) at a tiny limit and at the default, and scope an inventory to the code's own call sites, naming derived `Clone` copies separately; on PR #801 the second reviewer found one counterexample per round in such text (S1.5, S1.7, S2.2, S2.3, S3.2, S3.3) ([journal](journal/2026-12-05/0404-514-mem-migrate.md)).
- A test-strength PR that says which mutants are "already caught" or that "every limit" has a pair → before round 1, evaluate each named mutant (`0o4000 ^ 0o400` equals `|` for disjoint bits, so it is equivalent), name the test helper's real scratch location and lifecycle (print `env!("CARGO_TARGET_TMPDIR")` from an integration test run with the same cargo settings and `-- --nocapture`, instead of assuming `target/tmp/`: cargo's settings move it, and unit tests don't get the variable; `scratch()` in tools/arlington/tests/model.rs, which PR #729's tests use, clears its fixture subdirectory before use and leaves it after), say whether a test checks a cap's derivation or its enforcement, and test a default limit at the default itself (seed the counter) rather than citing a custom-cap test plus a literal pin; Codex found 6 such majors across 2 rounds of PR #729 ([journal](journal/2026-11-30/0609-543-boundaries.md)).
- Changing what a shared lookup returns (null read as no entry in `Dict::get`) → before round 1, tabulate every caller against every key shape (absent, a lone null, null then value, value then null, all-null duplicates, two distinct values) with its answer before and after, and choose "no newly accepted malformed input" (or a P11 tolerance row) up front: PR #740's rule changed in rounds 1, 3 and 4 as each reviewer found the next shape (S1.1, S3.1, R4.1), and the post-cap nits escalated it ([journal](journal/2026-11-30/0942-558-null-trailer.md)).
- Adding a re-export to crates/jpdf-alloc/src/lib.rs → `cargo fmt` sorts `pub use safe::…;` above `pub use sys::CappedAlloc;`, and ops/judge/policy.py requires the fixed first lines in their order: put a comment line between the two (rustfmt sorts only within a group) and run `/opt/homebrew/bin/python3 -I ops/judge/policy.py --root .` (the system python3 lacks tomllib) ([journal](journal/2026-12-05/1325-516-alloc.md)).
- Probing how qpdf encodes a password character (PDFDocEncoding) → put the character after a non-ASCII one (`é`): qpdf passes an all-ASCII password through as bytes, so `a` followed by U+0018 to U+001F or U+007F looked encodable when qpdf gives them no code (PR #882 R1.2) ([journal](journal/2026-12-05/2007-579-std-handler.md)).
- Implementing a security handler step whose readings agree only for 16-byte keys (ISO 32000-2 Algorithm 3 step c: ISO hashes the whole digest, qpdf and mutool the first n bytes) → before round 1, build short-key vectors with an independent implementation (qpdf writes 40-bit keys with revision 2 only), probe both engines with the user and the owner password, and read the step as the engines agree (P14); trying both readings doubles the derivations ADR 0022 point 11 bounds (PR #882 R1.1, S1.3, S2.4) ([journal](journal/2026-12-05/2007-579-std-handler.md)).
- Following the engines for one trailer entry (a lone `/Encrypt null` read as unencrypted) → before round 1, build the ADR 0025 engine table over every entry the engines consult with it, not only the entry itself: the update's `/Root` (absent, null, each object type, a direct dictionary, both duplicate orders, a reference that resolves elsewhere), three-revision chains, and duplicate keys, with classifier controls (an empty-password AES-256 file, a scratch path named after the diagnostic lines); PR #870 drew one new dimension per round (S1.1 `/Root` absent, R2.1 a duplicate `/Root`, S2.2 three revisions, S3.2 `/Root` types, S4.1 a classifier fooled by the path) and escalated on two final-check nits ([journal](journal/2026-12-05/1718-861-encrypt-null.md)).
- An ADR task that names a new tolerance kind with no P14 engine table yet (ADR 0022 point 5's older-trailer `/Encrypt` and missing `/ID`) → refuse the case with `Unsupported` and file the measurement, instead of adding the kind: PR #947 shipped both kinds in round 1 and drew R1.1, S1.3, S1.4, S1.6, S1.8 and S1.14, all closed at once by the refusal ([journal](journal/2026-12-06/1122-720-encrypted-typestate.md)).
- A new charge or budget use with a boundary test whose expected value the test reads back from the code under test (`retained_bytes()`, the least slack that opens) → before round 1, pin each term against an independent measure (a same-length twin file read without the new step, the parsed `Arc`'s cost: `Arc::unwrap_or_clone` clones and shrinks capacities) and cover every branch of the step (an uncached object at one byte below its cost, a token that is not the one looked for), then run by hand the mutants "charge nothing", "charge a constant", "use a fresh budget" and "charge only on a match": PR #947 drew one more such gap in each of rounds 2 to 4 (R2.1, R2.2, R3.1, S3.2, S3.3, S4.1, S4.2) ([journal](journal/2026-12-06/1122-720-encrypted-typestate.md)).
- Re-landing a closed PR's branch after main moved (a new charging path, a decryptor seam, recovery notes) → after resolving the conflicts, list every path in the old branch that parses or caches an object (the main resolve and each helper, such as a stream's indirect-length read) and check each against each seam main added: PR #979's merge fixed the main path, and round 1 found the helper caching an object outside the failed resolve's rollback (R1.1) and skipping the handler (R1.2) ([journal](journal/2026-12-06/2206-796-streams.md)).
- Adding a read that only feeds a report (a recovery kind, a statistic) to an open path → it must neither fail the open on malformed input nor swallow a limit: read a `Malformed` resolve as "not the expected value" and propagate every `LimitExceeded` (the memory refusal included, ADR 0017), and say in the spec that a limit it meets is the one way it changes an open's result; PR #931 took rounds 1 to 3 to settle this (R1.1 fail-closed, R2.1 swallowed the memory limit, R3.1 a leftover "no exit code changes") ([journal](journal/2026-12-06/0831-587-recovery.md)).
- A multi-stage pipeline with per-stage limits (a filter chain, decryption then decode) → before round 1, test each limit at a later stage too (stage 1 small, stage 2 at n and n − 1, whole output compared), prove "refused before allocation" with a gauge that counts its reads (zero after the over-cap call), read every dictionary key through `Dict::get` with a null answer as no entry (P22's rebuilt-dictionary rule fails on `/F null /F /x` otherwise), and check order rules as each element is read so a later element's error can't hide them: PR #984 drew these in rounds 1 and 2 (R1.1, S1.3, S1.6, S2.2, S2.3) ([journal](journal/2026-12-06/2313-572-filters.md)).
- An engine table that tells which entry or value a reader took (a repeated key, a fallback) → before round 1, give every candidate source a distinct observable reading (the base trailer of an update names another `/Root` than the update; two integer `/Size` values on either side of the highest object number; each type the reader's filter skips), and pin the whole reading of any row a relative check ("reads as one of the one-entry rows", `*`) leaves open; PR #977's second reviewer found one more such blind spot in each of rounds 1 to 3 (S1.4, S1.5, S1.6, S2.1, S2.2) ([journal](journal/2026-12-06/2111-974-repeated-keys.md)).
- A pipeline stage whose output buffer a backend allocates (FlateDecode through `Inflate`, later image decoders) → before writing its Memory text, read specs/core/memory-budget.md's Requirements on future code for the crate and the backend spec's growth rule: the miniz adapter doubles its buffer up to the cap, which breaks jpdf-filters' 1.5 × cap requirement, and PR #1007's round 1 caught the spec claiming the counted stages' "never grows" for it (R1.2, #1008) ([journal](journal/2026-12-07/0606-574-flate.md)).
- Writing a byte-level scanner over hostile input (the rebuild scan) → before round 1, list every byte it reads outside the lexer (look-backs, predecessor checks) and charge each; resume each search past what the parser's look-aheads reached (a comment after a value made it quadratic), not the parser's position; read keywords in their lexical context (comments, names); never probe a value that points later in the file once per object (a direct `/Length`); and give competing definitions different observable results, so an engine's reading of a fixture proves which one it took. PR #1000 round 1 drew 2 blockers and 11 majors on these points (R1.2, S1.1, S1.3, S1.4, S1.9) ([journal](journal/2026-12-07/0255-577-repair-scan.md)).
- A fix that makes a scanner trust less of the file to keep its work linear (the rebuild scan dropped direct `/Length` and ran stream data to the first `endstream`, S1.3) → before pushing it, list what the dropped check used to hide, and add a should-reject fixture for each item: here, stream data holding `endstream` and then a forged trailer, which changed the encryption decision (PR #1000 S2.1) ([journal](journal/2026-12-07/0331-577-own-pr.md)).
- Making a resync after a failed parse re-read more bytes so a longer failing keyword is found (the rebuild scan stepped back 7 bytes for `trailer` instead of 3 for `obj`, S4.1) → step back over the failing token itself, from its start, never a fixed width: the wider window also reached a closed string in the failed value, whose `obj` became a header that replaced a good definition (PR #1000 R5.1, the final check, which escalated the PR) ([journal](journal/2026-12-07/0356-577-own-pr.md)).
- A best-effort read that is ignored on failure but charges a document-wide limit on the way (a hybrid file's `/XRefStm`, a fallback section) → before round 1, decide and test all three at once: whether a failed attempt's charge stays (it must, or repeats of the attempt are unbounded), that the charge is taken only once the data it stands for is verified present (a declared count is not a record), and that each offset is tried once; PR #1026 fixed one per round (R1.1 a section counted before the read, R2.1 a rolled-back count that let 1024 tables re-read one failing stream, R3.1 a declared `/Index` count charged before the length check) ([journal](journal/2026-12-07/1132-575-xref-stream.md)).
- A resolve that must read another object to answer (a compressed object's object stream, a compressed `/Length`) → before round 1, read that object on a path of its own that caches nothing and records its span only once the outer resolve succeeds (taken back with it on a refusal), so no answer depends on resolve order and a failed resolve leaves no span, cache entry or noted tolerance; run every rule before any cache lookup; make a slot hold exactly one value; and pin each take-back with a test that fails without it. PR #1036 drew majors in rounds 1 to 3 on these points (R1.1 order, R1.2 tolerances kept by a nested cached resolve, R1.3 trailing tokens, R2.1 the unrecorded span, R2.2 and R3.1 untested take-backs) ([journal](journal/2026-12-07/1302-576-objstm.md)).
