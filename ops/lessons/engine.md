# Lessons: engine

Read by a pick whose issue's `area:` lists `engine` in ops/areas.toml (the brief's `Load:` list). The index, format and cap are in ops/LESSONS.md;
journal links are relative to `ops/`, as they were there.

- Tool facts for engine work → `cargo vet --locked` reads the pruned `imports.lock`, so for a crate the repo doesn't
  use yet copy the store into a scratch probe and run vet without `--locked` ([journal](journal/2026-11-27/2223-303-admit.md));
  cargo mutants replaces an operator's text, so its mutant reparses by Rust's precedence (Maj's first `^` to `|` is
  `x | (y ^ z)`): check an equivalence claim over every bit combination (#776, [journal](journal/2026-12-10/0721-776-flate-tests.md));
  miniz_oxide 0.8.9 reports a cut stream as `HasMoreOutput` on a full buffer and its stored-block state checks room
  before input: sweep every cut of a compressible and an incompressible stream (PR #724 R1.1, R2.1,
  [journal](journal/2026-11-30/0312-446-miniz-flate.md)); ISO 32000-2 text the repo lacks → the Arlington TSV's `Note`
  column links the errata issue (fetch it with the web-fetch agent); quote edition and errata apart (PR #1218,
  [journal](journal/2026-12-09/0601-910-r6-file-key.md)).
- Lints the engine denies → clippy's test allowances cover `#[test]` functions only, not an integration test file's
  helpers: return `io::Result` with `?`, named variables and `saturating_add` ([journal](journal/2026-11-24/0309-246-issue-lint.md),
  [journal](journal/2026-12-09/0316-1120-repeat-kind.md)); `as` casts are denied in tests too ([journal](journal/2026-11-21.md),
  PR #71); a fixture a lint rejects is never `allow`ed: widen its bounds (`impl<T: Copy> Clone for P<T>`)
  ([journal](journal/2026-11-30/0650-552-no-clone.md)); code only a later task reads is gated `#[cfg(test)]` with a
  comment naming the issue that removes the gate (PR #1138, [journal](journal/2026-12-08/0734-1030-resume.md),
  [journal](journal/2026-12-08/1029-1031-rebuild-scan.md)); a re-export in crates/jpdf-alloc/src/lib.rs needs a comment
  line before `pub use sys::CappedAlloc;` or rustfmt breaks policy.py's fixed lines ([journal](journal/2026-12-05/1325-516-alloc.md)).
- A memory claim or budget in a spec → state the allocation (reserve once), the failed-reservation path and the cancel
  path (PR #362, [journal](journal/2026-11-26/2333-322-stderr-tail.md)); a budget needs an itemized reserve and a walk
  of every allocation on the path, each capped, charged by capacity or an uncharged estimate (PR #108, PR #142, PR #186,
  PR #232, [journal](journal/2026-11-21.md), [journal](journal/2026-11-22.md)); derive a growth bound from the helper's
  exact rule (`try_reserve`: the largest of the length needed, twice the old capacity and 8) at a tiny and the default
  limit (PR #801, [journal](journal/2026-12-05/0404-514-mem-migrate.md)) and from the backend's own rule (PR #1007,
  #1008, [journal](journal/2026-12-07/0606-574-flate.md)); hand the file's buffer over whole (`FileBytes::from_vec`),
  never copy it at open ([journal](journal/2026-12-09/1432-1156-reader-input.md)).
- Testing charges and refusals → refuse one gauge read alone, not every read from k on, and pin the charging calls per
  operation (PR #726, [journal](journal/2026-11-30/0409-513-syntax-mem.md)); pin a charge against an independent
  measure, never a value read back from the code, and hand-run "charge nothing", "a constant", "a fresh budget" (PR
  #947, [journal](journal/2026-12-06/1122-720-encrypted-typestate.md)); test each stage's limit at a later stage and
  "refused before allocation" by zero gauge reads (PR #984, [journal](journal/2026-12-06/2313-572-filters.md)); a gauge
  counts reads, not live bytes: bound the heap with `jpdf_alloc::CappedAlloc` as the test's allocator (PR #1370,
  [journal](journal/2026-12-11/0445-1008-flate-chunks.md)); a two-pass message runs each `Display` twice (PR #1287,
  [journal](journal/2026-12-10/0852-802-cli-messages.md)); refuse a small input that claims `isize::MAX`, use a
  mode-0200 file for "rejected before reading", a hang timeout for FIFOs, and a schedule paused in a callback for
  atomicity (PR #104, [journal](journal/2026-11-21.md); PR #551, [journal](journal/2026-11-28/2052-510-jpdf-mem.md)).
- Scanning or lexing hostile input → test the early stop of an over-long token (PR #140,
  [journal](journal/2026-11-21.md)), check the lexing budget before every answer on all exit paths (PR #540,
  [journal](journal/2026-11-28/1448-78-lenient-read.md)), reject overlapping objects by byte span (PR #24,
  [journal](journal/2026-11-20.md)); a byte scanner charges each look-back, resumes past the parser's look-aheads,
  reads keywords in context and never probes a later value per object (PR #1000,
  [journal](journal/2026-12-07/0255-577-repair-scan.md)); a fix that trusts less adds a should-reject fixture for what
  the dropped check hid ([journal](journal/2026-12-07/0331-577-own-pr.md)); a resync steps back over the failing token
  from its start, never a fixed width ([journal](journal/2026-12-07/0356-577-own-pr.md)); compare sections by token
  start, not by the offset that reached them (PR #1219, [journal](journal/2026-12-09/0638-1141-xref-count.md)); a slow
  per-byte loop copies plain runs as spans bounded by the buffer's spare capacity, and the byte that finds it full
  takes the charge-then-push path (a span that grew the buffer put capacities off the doubling sequence, so 4 limits
  cases went `over_baseline` by 20 to 33 MiB, and left a refused growth uncharged, PR #1458 S1.1,
  [journal](journal/2026-12-11/2218-1456-string-lex.md)); a check moved from a parse to after it keeps an early check
  where both answer alike, for every location kind (an in-use offset, a compressed object's stream), since the early
  refusal was also the re-parse bound; pin it with "lexes nothing" on each repeated read (PR #1477 R1.1, S1.1,
  [journal](journal/2026-12-12/0320-1240-overlap-check.md)).
- State a failed, refused or cached read leaves → run every rejection path twice: the second call fails the same way
  and caches nothing (PR #139, [journal](journal/2026-11-21.md)); write a retry as "a new call on the same path" with
  its checks in code order (PR #726, [journal](journal/2026-11-30/0409-513-syntax-mem.md)); a best-effort read keeps a
  failed attempt's charge, charges only verified data, tries each offset once (PR #1026, [journal](journal/2026-12-07/1132-575-xref-stream.md));
  a nested read caches nothing and records its span only when the outer resolve succeeds (PR #1036,
  [journal](journal/2026-12-07/1302-576-objstm.md)); a take-back of kinds takes back admissions too, and the old inline
  checks run on the cached path (PR #1450, [journal](journal/2026-12-11/1941-1238-objstm-tables.md)); `end()` a warm-up
  job before the next `begin`, or its restore empties the cache (PR #1388, [journal](journal/2026-12-11/1116-1237-read-key.md)).
- A read or error path added to an open → a read that only feeds a report reads `Malformed` as "not the value" and
  propagates every `LimitExceeded` (PR #931, [journal](journal/2026-12-06/0831-587-recovery.md)); an error every reader
  passes on (`Cancelled`) needs a grep of every `Err(_)` catch-all, a fake set at its k-th check only, and per-phase
  assertions (PR #1243, [journal](journal/2026-12-09/1540-1108-cancel.md)); a starved-chunk fixture stays out of the
  last 64 KiB (`STARTXREF_WINDOW`) (PR #1245, [journal](journal/2026-12-09/1642-1157-reader-needdata.md)); a view
  replaced after an `Ok` read gets a fixture and a mutant per outcome (PR #1142, [journal](journal/2026-12-08/1150-999-used-entry.md)).
- Changing a shared lookup or noting a kind at many read sites → tabulate every caller against every key shape
  (absent, lone null, null then value, value then null, all-null duplicates, two values) before and after (PR #740,
  [journal](journal/2026-11-30/0942-558-null-trailer.md)); read keys through `Dict::get` with null as no entry (PR
  #984); land a repeat row's recovery kind in the same PR (PR #1121, [journal](journal/2026-12-08/0629-976-repeated-key-rule.md));
  revert each site by hand once (PR #1200, [journal](journal/2026-12-09/0316-1120-repeat-kind.md)).
- A conformance suite or generated fixtures (beyond the template's self-check) → compare whole results; relative or
  capped tolerances; coverage from what the backend loaded, never labels or its verdict; promised empty answers
  checked; linear toys; decode options overridden in every direction (PR #56, PR #67, PR #93, PR #123, audit 0001,
  [journal](journal/2026-11-21.md)); a backend-chosen count measured as a difference of two inputs (PR #135); generated
  vectors checked once by an independent implementation and pinned by size + checksum (PR #110); generated PDFs
  edited as `Vec<u8>` ([journal](journal/2026-11-20.md)).
- Reference-engine facts (the table method is ops/tick/worker.md step 2) → qpdf, mutool and pdfinfo print the root's
  `/Count` (PR #734, [journal](journal/2026-11-30/0741-555-page-tree.md)); run them on a rule's exceptions (`/Prev 0`,
  PR #584, [journal](journal/2026-11-29/0035-567-repair-design.md)); qpdf skips VT after `stream` (PR #756, PR #758,
  [journal](journal/2026-12-04/1959-757-tolerance-design.md), [journal](journal/2026-12-04/1910-571-streams.md)); mutool
  rounds reals its own way (PR #1222, [journal](journal/2026-12-09/0833-912-r56-tolerances.md)); qpdf decodes no
  ASCIIHexDecode chain with a dictionary, mutool returns bytes in 256-byte steps and a warning voids a reading: one
  filter per PR (PR #1322, [journal](journal/2026-12-10/1916-985-hex-eod.md)); read warned rows by hand (PR #1338,
  [journal](journal/2026-12-10/2236-997-lzw-table.md)); zlib ignores CINFO (PR #1357, [journal](journal/2026-12-11/0318-1006-flate-table.md));
  gate a tolerance on its table's input shape (PR #1371, [journal](journal/2026-12-11/0635-1025-smoke-regress.md)).
- Encryption work → probe qpdf's encoding of a password character after a non-ASCII one (all-ASCII passes as bytes);
  read a step ISO and the engines disagree on (Algorithm 3 step c, short keys) as the engines agree (P14), with
  independent short-key vectors (PR #882, [journal](journal/2026-12-05/2007-579-std-handler.md)); give each revision
  its own fixture (revision 2 compares all 32 bytes of `/U`) and each crypt filter key data that depends on it (PR
  #1091, [journal](journal/2026-12-08/0130-975-repeated-keys-encrypt.md)); assert a wrong password only where both
  engines open the file with another, and compare the whole key (PR #1300, [journal](journal/2026-12-10/1216-881-short-u.md));
  refuse a kind with no engine table as `Unsupported` (PR #947, [journal](journal/2026-12-06/1122-720-encrypted-typestate.md));
  RC4 at other key lengths → Ruby's `OpenSSL::Cipher` (`openssl enc -rc4` zero-pads keys) ([journal](journal/2026-12-04/2038-570-cipher.md)).
- Testing that a resumable reader's rerun goes on from its last commit point (ADR 0045 point 7) → equal final results,
  charges and monotone positions don't show it (a rerun that starts over and catches up passes them, PR #1471 R2.1);
  at each restore rebuild the store without the chunks wholly before the byte ahead of the continuation's floor and
  assert no later ask names one, and run the "starts over on every call" mutant
  ([journal](journal/2026-12-12/0050-1161-scan-resume.md)).
- A claim that a read happens once, or happens again (a section, a dictionary, a stream) → before round 1, give every fixture the claim covers its absolute minima of the lexing budget (`lex_budget_factor: 0`) and `max_objects_per_job`, each at `n` and `n − 1` with the limit's error, besides the record and section counts and any twin deltas: a delta between twins lets a reread common to both pass, and the second reviewer found one such mutant per round from round 2 to the final check, which escalated the PR (PR #1503 S2.2, S3.1, S4.2, S4.3, S5.1) ([journal](journal/2026-12-12/1022-1028-prev-xrefstm.md)).
- An engine table whose reading includes "shows the page" → record the page objects qpdf lists (`--show-pages`) and the media boxes mutool (`pages`) and pdfinfo (`-box -f 1 -l N`) print, with a box no default gives, never a page count (`--show-npages` and pdfinfo's `Pages:` read `/Count`), derive jpdf's expected reading from each row's cells and take jpdf's pages from its own page tree, not from the object the table names; assert the raw kind set as well as its iteration (PR #1505 S1.2, S1.3, S2.1, S2.2) ([journal](journal/2026-12-12/1123-1038-objstm-type.md)).
