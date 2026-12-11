# Fuzz infrastructure (`fuzz/`, `cargo xtask fuzz`, jpdf-testgen)

Area: tooling
ISO 32000-2 clauses: §7.5.2 (header), §7.5.4–§7.5.6 (xref, trailer, incremental updates) for the generated seeds; none for the tooling itself
Journeys: none (development tool; PLAN §6.3, R1; ops/judge/CONTRACT.md §3)
Status: implemented

## Behavior
1. **`fuzz/`** is a cargo-fuzz project (issue #17). It is excluded from the root workspace
   (`exclude = ["fuzz"]`), has its own `[workspace]` and its own `fuzz/Cargo.lock`, and builds
   only on nightly. The judge runs every target from
   `cargo fuzz list` nightly for up to 5 minutes each with `-rss_limit_mb=2048` (CONTRACT §3).
2. **Targets** (each `#![forbid(unsafe_code)]`; the judge scans their text for `unsafe`):
   | target | input | reaches |
   |---|---|---|
   | `engine_open` | raw bytes into `Document::open_vec(data.to_vec(), &Limits::default())`, the engine's full-store path (a `FileBytes::from_vec` store, every chunk held: `jpdf-cli info` used it until #1260, and its supply loop is tested in tools/jpdf-cli/src/supply_tests.rs) | header/`startxref` search, xref, trailer, page tree |
   | `engine_objects` | bytes split by 0xFF (`FF 00` = a literal 0xFF byte, so bodies can hold any byte): chunk 0 = extra trailer entries, chunks 1… = object bodies numbered from 1 (max 64; later chunks ignored), wrapped by `jpdf_testgen::from_fuzz_chunks` into a file whose xref table is always correct | object parser, dictionaries, `/Prev` and trailer handling, page tree, from an empty corpus |
   | `syntax_resolve` | the same input both raw and through the template; `XrefDocument::parse`, then `resolve` on `/Root` and on object numbers 0–255 twice, and `stream_data` on each stream that resolves | `resolve` on in-use, free, missing and re-read objects and overlap checks (template half); stream bodies and `/Length` recovery wherever a mutated input holds `stream` (specs/core/streams.md); mismatched headers and generations only through the raw half, which mutates the `engine_open` seeds |
   | `syntax_file_bytes` | the `jpdf_testgen::store_from_fuzz_bytes` template, given `CHUNK` and `max_file_size`: a 9-byte header (byte 0 picks how bytes 1 to 8 give the declared length: a few chunks plus a remainder, the limit −2 to +2, a chunk boundary −128 to +127, or a raw `u64`), then up to 32 five-byte operations, each a supply (its index from a small value, the chunk count −128 to +127, the top of `usize`, or a power of two; its length the chunk's own, ± up to 256, or a raw byte; its bytes `jpdf_testgen::store_byte` of each offset, optionally XORed with 0xFF) or a read (each end a chunk boundary, the length minus whole chunks, a small value or the top of `usize`, then −32 to +31); each answer checked against a model of the store (held chunks and their bytes) | `jpdf_syntax::FileBytes` alone (ADR 0045 task 2, specs/core/file-bytes.md): `new`'s length limit, `supply`'s refusals and their order (index, length, held) with a refused supply changing nothing, `read`'s out-of-range `None`, the empty borrow, `NeedData` naming exactly the missing chunks of the range in order, borrowed versus copied bytes, and the bytes themselves, up to reads over the 8,192 chunks of a file at `max_file_size` |
   | `backend_flate` | the bytes inflated raw and as zlib, and the `jpdf_testgen::deflate_from_fuzz_ops` template (opcode bytes for literals, copies, block changes and stored blocks, written as fixed-Huffman and stored blocks) inflated raw, each under a 1 MiB cap; then the bytes deflated (format and level from the first byte) and inflated back | `jpdf_backends::MinizFlate` (specs/core/backend-flate.md): Huffman decoding, back-references, truncation, the output cap and its buffer capacity, the round trip |
   | `backend_crypto` | the `jpdf_testgen::crypto_from_fuzz_bytes` template: byte 0 the flags (bit 0: AES-256), byte 1 the RC4 key length minus 1, byte 2 the split point (byte 2 modulo the payload length plus 1, so offsets 0 to 255), 16 IV bytes, 32 bytes of key material, then the payload (a short input reads as zero-padded), so every input is a valid call; the payload hashed with every algorithm in one update and in two, RC4'd and back, AES-CBC encrypted with PKCS #7 and decrypted back, each at its exact output cap and one below, then decrypted as hostile ciphertext with and without padding | `jpdf_backends::OwnCrypto` (specs/core/backend-crypto.md): the hashes' framing split at offsets 0 to 255 of the payload, RC4 with 1- to 256-byte keys, AES-128/256-CBC, the padding check (the unpadded decryption's plaintext without its valid PKCS #7 padding, or `Malformed` when that padding is invalid, never another result), the output cap and its buffer capacity |
   | `filters` | the bytes after the first three decoded by ASCIIHexDecode, ASCII85Decode, RunLengthDecode, LZWDecode and FlateDecode (`jpdf_backends::MinizFlate`), LZWDecode also (`/EarlyChange` 1, 0, and 1 with the predictor bytes 0 to 3 pick, `jpdf_testgen::PredictorCase::from_fuzz_bytes`: `/Predictor` 2 or 10 to 15, `/Colors` 1 to 4, `/BitsPerComponent` 1, 2, 4, 8 or 16, `/Columns` 1 to 64), and FlateDecode also with that predictor, and read as `jpdf_testgen::deflate_from_fuzz_ops` operations in a zlib wrapper (Adler-32 0, which the adapter ignores) decoded by FlateDecode alone and with that predictor, each twice, under a 1 MiB per-stream cap and under a cap of 0 to 65,535 bytes from bytes 1 and 2 (`Limits::default()` otherwise), the two results checked against each other (the same bytes when the output fits the small cap, else the per-stream limit, which with a predictor the decoder's larger output before it can also hit; for a refused stream the same error, or the limit when the cap comes first), and the operations' stream a third time under the 1 MiB cap and a document budget of the small cap (the same bytes, charged their length, or the document limit with the budget spent); then the template, over the first 64 KiB of the bytes (so no intermediate nears the default per-stream limit): the bytes encoded with each filter (`jpdf_testgen::ascii_hex_encode`, `ascii85_encode`, `run_length_encode`, `lzw_encode` with both `/EarlyChange` values, a clear code whenever the table is full, and `MinizFlate`'s zlib deflate), with two filters chained (the first byte picks the pair, LZWDecode with its defaults), and cut to whole rows, encoded by the picked predictor (`PredictorCase::encode`: PNG rows take the five algorithms in turn; TIFF padding bits cleared, as the decoder writes them) then by LZW (byte 4 picks `/EarlyChange`) or deflate, decoded at their exact output cap (the largest stage's output) and one below, the deflate encoding also at a document budget of exactly its output and one below (the document limit), and each one-filter encoding with its end marker replaced by something refused after all the data is out (a non-hex `G`; a `v` for whole ASCII85 groups only; a literal run cut short; LZW with no 257, `jpdf_testgen::lzw_encode_unended`; zlib with no Adler-32) refused at that cap and stopped by the limit one below | `jpdf_filters` (specs/core/filters.md): the chain, each decoder's branches (groups, `z`, partial groups, runs, end markers, LZW's code widths, clears and next-free codes, each PNG row algorithm and TIFF sample width), FlateDecode's stage over the adapter (its cap, its errors, and the document budget's charge on a success and at the document limit; a failed stage's charge is the unit tests'), the per-stream cap at any output byte (RunLength and `z` bombs of a 4 KiB input reach up to 256 KiB; an LZW bomb of a 4 KiB input reaches the 1 MiB cap of the "uncapped" run, where only the limit is compared), the returned buffer's exact capacity when a stage of `jpdf_filters` allocated it (FlateDecode's own buffer is the adapter's, only checked within the cap; an intermediate stage's buffer is not observed), the stage order |
   **Memory cap** (ADR 0017 §1, P8; #519): every target installs
   `jpdf_alloc::CappedAlloc::new(jpdf_alloc::FUZZ_CAP)` as its `#[global_allocator]`, the
   hard cap at 1024 MiB, and installs it as `jpdf-mem`'s gauge in its one `fuzz_target!`'s
   `init` (`jpdf_mem::install(&ALLOC)`), as jpdf-cli does, so the engine's own charges refuse
   at the soft cap `S` = 896 MiB with a typed error and any allocation past 1024 MiB is refused
   by the allocator: Rust aborts, and libFuzzer saves the input as a crash. The cap is below
   `HARD_CAP` (1536 MiB) because AddressSanitizer's shadow memory, redzones and quarantine come
   on top of the counted bytes under `-rss_limit_mb=2048`. `cargo xtask nightly` also replays
   each corpus without a sanitizer under `ulimit -v 2097152` (specs/tooling/nightly.md item 13).
   A `cli_args` target is not added: argument parsing lives in the `jpdf-cli` binary and is
   covered by `tools/jpdf-cli/tests/cli.rs`; a target needs a library entry point (later, if
   the parser grows).
3. **Seeds.** `tools/jpdf-testgen` (workspace crate, no dependencies) writes small PDFs whose
   xref offsets are correct by construction: 0/1/3-page files, a 2-update incremental file, a
   nested page tree, and a truncated file (`engine_open`); three chunk-format inputs
   (`engine_objects`), plus the Arlington set (specs/tooling/arlington.md item 13: the minimal
   and full sample of every Arlington object at PDF 2.0, links 3 levels deep, in the chunk
   format, at most 4096 bytes each; 670 from the vendored model, built offline by
   `xtask::fuzz::arlington_seeds`, written like the others under the git-ignored
   `fuzz/corpus/`); `syntax_resolve` gets all three sets; `backend_flate` gets four template
   inputs (literals, copies, a stored block, a copy too far back), whose streams CPython's `zlib`
   read once as their tests say; `backend_crypto` gets four (AES-128 with a partial last block,
   AES-256 with whole blocks, a 256-byte RC4 key, a header with no payload); `syntax_file_bytes`
   gets eight (three chunks and a remainder supplied whole and read across a boundary and
   whole; a missing middle filled with flipped bytes and supplied again; each supply refusal
   and their order; the length one past the limit; the limit itself, read whole while empty;
   the largest `u64`; an empty file; a length one short of two chunks), whose decoded cases
   `tools/jpdf-testgen/src/store_tests.rs` checks; `filters` gets ten of at most 4096 bytes each (text, a zero group,
   long runs, a byte ramp; three whose raw part is an LZWDecode stream: ISO 32000-2's
   example, the encoding of 6000 bytes whose codes take every width, and PNG rows the header
   picks (the template's LZW encoder clears its table mid-stream from 4096 varied bytes); and
   three whose raw part is a zlib stream, `jpdf_testgen::zlib_stored` or `zlib_wrap`: text in
   a stored block, 259 bytes from a literal and a fixed-Huffman copy, and the same PNG rows;
   each seed is read raw and through the template), whose ASCII85 encoder is checked against CPython's
   `base64.a85encode` in its tests, whose LZW and predictor encoders against qpdf 12.4.2 by
   pinned fingerprints, and whose zlib wrapping against CPython's `zlib`. The same generator writes the test files
   of `crates/jpdf-engine/tests/open.rs` and `tools/jpdf-cli/tests/cli.rs` (a dev-dependency of
   jpdf-engine and jpdf-cli, #86) and the bench files (a normal dependency of the bench, xtask
   and the fuzz targets, none of them shipped), so those test files no longer carry their own copy of it. Other
   writers remain: engine tests that need hand-placed or broken sections (incremental updates,
   `/Prev` chains, overlapping objects or sections) write those files or sections inline, and
   the unit tests in `crates/jpdf-syntax/src/xref.rs` keep a private writer (`file`,
   `with_xref`) and write some hand-placed or broken sections inline. Seeds are generated, never committed: CONSTITUTION 18
   keeps PDFs out of the repo except minimized repros in `tests/regress/`. `fuzz/corpus/` and
   `fuzz/artifacts/` are git-ignored. The crate also holds `jpdf_testgen::json`, the strict JSON
   reader that xtask and the jpdf-cli dependency gate read tool output with (moved from xtask in
   #235; specs/tooling/cli-dependency-gate.md).
4. **`cargo xtask fuzz [--short] [--seconds N] [--target NAME]`** writes the seeds into
   `fuzz/corpus/<target>/seed-<name>` (overwriting old seed files, keeping what the fuzzer
   found), builds all targets (`cargo fuzz build --debug-assertions`; a build failure is
   reported as such, not as a crash), then runs each listed target with
   `--debug-assertions -- -max_total_time=N -rss_limit_mb=2048 -timeout=10`. The targets run
   in parallel (#240), in batches of `min(cores, targets)` (at least 1; cores from
   `std::thread::available_parallelism`, 1 if unknown), in `cargo fuzz list` order; each
   libFuzzer process uses one core. Each run's stdout and stderr go to
   `target/fuzz-logs/<target>.log`, which is copied to stderr under a
   `xtask: fuzz: ---- <target> (ok|FAILED) ----` header once that run ends, so the output of
   parallel runs never interleaves; a log that cannot be read is reported as
   `xtask: fuzz: cannot read <log>: …` in its place. A run's output therefore appears only
   when it ends: if CI kills the job mid-batch, the partial output is only in
   `target/fuzz-logs/`. Every started run is waited for before the command returns, also
   when a later run cannot start (then exit 1 with `cannot run <target>: …`, followed by the
   crash message for any target that already failed, and no later batch starts).
   Default N = 300
   (as the judge), `--short` = 30, `--seconds` takes 1–3600. Exit 0 when no target fails,
   1 when the build fails or any target crashes, hangs or runs out of memory (the message
   names the targets and how to minimize), 2 with the usage line on a usage error.
   All runs use the dated toolchain `nightly-2026-11-20` (`xtask/src/fuzz.rs` `NIGHTLY`,
   bumped in audits like `rust-toolchain.toml`), so a broken nightly release cannot turn PRs
   red; the judge's own nightly step uses plain `nightly`.
5. **`cargo xtask ci linux`** runs the `--short` run for every target after the web build and
   check-specs (PLAN §6.3: "run on every PR (short)"). It first fails fast, installing
   nothing, if `fuzz/Cargo.toml` is missing. With `CI` set it installs each tool that is
   missing, on its own (#240), so a tool CI already provides is not built again: the pinned
   nightly (`rustup toolchain install nightly-2026-11-20 --profile minimal`) unless
   `rustup toolchain list` names it (looked up, not run, so rustup cannot install it with
   another profile), then cargo-fuzz 0.13.2 (`cargo install --force --locked --version`;
   `--force` because a binary restored from the CI cache is not in cargo's install records)
   unless `cargo +nightly-2026-11-20 fuzz --version` prints exactly `cargo-fuzz 0.13.2`
   (leading and trailing whitespace aside). Locally a missing tool fails with the install
   hint. It also runs `cargo fmt --manifest-path fuzz/Cargo.toml --check`,
   because `cargo fmt --all` does not see the excluded project.
6. **Rule for new code** (`fuzz/README.md`): every new parser, filter, backend adapter and
   engine command handler adds a target and its seeds (`xtask/src/fuzz.rs` `seeds_for`); a
   unit test fails if a target in `fuzz/Cargo.toml` has no seeds.
7. **Crashes.** A crash artifact is minimized (`cargo +nightly fuzz tmin`) and committed as a
   repro under `tests/regress/` by the PR that fixes it, with a test that opens it.

## Persistence
Nothing persists in the repo. The local corpus in `fuzz/corpus/` grows across runs; CI starts
from the generated seeds each time.

## Undo
Not applicable (tooling).

## Errors
- No `fuzz/Cargo.toml`: `xtask: fuzz: ./fuzz/Cargo.toml not found (run from the repository root)`, exit 1.
- Missing nightly or cargo-fuzz: `xtask: fuzz: `cargo +nightly-2026-11-20 fuzz list` failed (install: …)`, exit 1.
- Targets do not compile: `fuzz targets do not build with nightly-2026-11-20 (a build failure, not a crash)`, exit 1.
- `fuzz/` not formatted (`ci linux` only): exit 1.
- Unknown `--target`: lists the known targets, exit 1.
- The vendored Arlington model doesn't load: `xtask: fuzz: arlington seeds: <problem>`, exit 1,
  before any target runs.
- Bad arguments: the problem and the usage line, exit 2 (`--seconds` outside 1–3600, unknown flag, missing value).
- Crash/hang/OOM: `crash, hang or out-of-memory in [targets]; artifacts are in fuzz/artifacts/ …`, exit 1.

## Limits
Targets use `Limits::default()`, the same as `jpdf-cli`, so a finding is a real-world bug.
Their heap is capped at 1024 MiB by `CappedAlloc` (item 2): an allocation that would take the
counted bytes past it is refused and aborts.
The run limits mirror the judge: 2048 MB RSS per target process (parallel runs can use up to
`jobs` × 2048 MB together: 8 GB for a batch of 4 of the 7 targets on the 4-core, 16 GB `ubuntu-24.04` runner, the
same per-process limit as the judge's one-at-a-time runs; only that runner is sized for it:
`jobs` caps by cores, not memory, so on a machine with less than `jobs` × 2 GB free the
kernel can kill a run, which is then reported as a crash in that target; use `--target` there);
10 s per input (the judge uses libFuzzer's
default 1200 s, so our gate is stricter); inputs up to libFuzzer's default 4096 bytes.
`from_fuzz_chunks` writes at most 64 objects; its output is linear in the input size.
Overflow checks (`[profile.release]` in `fuzz/Cargo.toml`) and debug assertions are on.

## Security
- No `unsafe` in our fuzz sources (CONSTITUTION 3; `forbid(unsafe_code)` compiles with
  `fuzz_target!`). `libfuzzer-sys` (needed by every cargo-fuzz target) contains `unsafe` and
  bundles LLVM libFuzzer under NCSA, which CONSTITUTION 10 allows only for test and build
  tools (amended for #50); it is only in `fuzz/Cargo.lock`, never in the root lockfile or
  any shipped artifact. ADR 0005 item 2 records the decision.
- Seeds are our own generated bytes, never corpus files (CONSTITUTION 13, 18).

## Accessibility
Not applicable (tooling).

## Platforms
macOS (arm64) and Linux (x86_64) with a nightly toolchain. The engine code fuzzed is the same
on every platform.

## Performance
`--short` adds about 60 s of fuzzing (7 targets in two batches, 4 then 3, on the 4-core CI
runner; with 4 targets it was one batch, about 30 s, and 93 s one after another before #240;
#570's fifth target, `backend_crypto`, added the second batch, about 30 s on every `ci linux`
run, and #1154's sixth, `syntax_file_bytes`, and #986's seventh, `filters`, run in that batch) plus the one-off nightly build (about 34 s) to `ci linux`; on CI
the nightly install, plus a cargo-fuzz build from source when its cache misses, takes about
25 s more. The caches (`ops/proposals/ci-fuzz-tools-cache.md`,
applied in #254) restore the cargo-fuzz binary, the fuzz build output and the Playwright
browser, so on a hit the cargo-fuzz build is gone and only the workspace crates rebuild. On a
2-core machine the short run takes four batches, about 120 s. The judge's own nightly pass
(CONTRACT §3) runs the targets one after another for 300 s each, 35 min for seven, in its
`untrusted` job (120 min timeout; the 2026-12-08 nightly's job took 29 min in all with five). Locally, a 20 s run reaches ≈ 900
coverage edges on the template targets from an empty corpus versus 33 for `engine_open`
without seeds (≈ 1150 with seeds).

## Tests
- `tools/jpdf-testgen/tests/seeds.rs`: every xref entry points at its object; minimal files
  open with their page counts; each `engine_open` seed opens with its expected result
  (truncated → `Malformed`, nested tree → `Unsupported` until nested trees land); template
  seeds open; chunk encoding round-trips, including escaped 0xFF; the template caps objects;
  2000 deterministic pseudo-random inputs (up to 4 KiB, dense in 0xFF and PDF tokens) give
  correct offsets and open without panicking, raw and through the template.
- `xtask/src/fuzz.rs` unit tests: argument parsing (bounds, unknown flags), every target in
  `fuzz/Cargo.toml` has seeds, each target gets its own set and only `engine_objects` and
  `syntax_resolve` the Arlington set, `arlington_seeds` equals the library's set and fails
  outside a checkout, seed writing keeps fuzzer-found files; `jobs` (cores capped by
  targets, at least 1); `fuzz_run_args` (the exact `cargo fuzz run` arguments with the judge's
  limits); `fuzz_repro_args` (the same flags and per-input limits on one saved input, no
  time budget: the nightly's Reproduce line, specs/tooling/nightly.md item 16); `run_all`
  with `sh` commands: a batch of 2 runs at the same time (each waits for the other's marker
  file), with 1 job they run one at a time in order, every failure is
  reported (exit code and signal), each log holds that command's stdout and stderr and is
  copied after its `---- <name> (ok|FAILED) ----` header in order, a log the command deleted
  is reported as `cannot read <log>: …` after its header, and a command that cannot
  start is an error returned only after the started ones ended, keeping the failures found
  before it, with no later command started; `run_result` (how `run` maps `run_all`'s outcome:
  no failure is success, failed targets give the crash message naming each of them, a start
  error alone is that error, a start error with failures is both, audit 0006 AC.7) and
  `ci_result` (how `ci linux` combines the fuzz pass and the `fuzz/` format check: all four
  cases); the tool checks (`nightly_listed` matches the
  pinned date only as a whole toolchain name, `cargo_fuzz_pinned` only the exact
  `cargo-fuzz <version>` line, `needs_nightly`/`needs_cargo_fuzz` and the two install
  commands). Running the install commands happens only on CI and has no unit test.
- `xtask/src/fuzz.rs` `every_target_installs_the_capped_allocator`: each of the seven target
  files named in `fuzz/Cargo.toml` has exactly one `#[global_allocator]`, directly above
  `static ALLOC: jpdf_alloc::CappedAlloc = jpdf_alloc::CappedAlloc::new(jpdf_alloc::FUZZ_CAP);`,
  and exactly one line that starts with `fuzz_target!(` (unindented), whose `init` installs the
  gauge (a text check: the targets build only on nightly). `crates/jpdf-alloc` `the_fuzz_cap_is_1024_mib` pins the value.
  #519's PR records a hand probe: `engine_open` built without a sanitizer with an extra
  allocation of 8 × the first byte MiB passes at 800 MiB and, at 1120 MiB, aborts with
  `memory allocation of 1174405120 bytes failed` and a saved `crash-…` artifact.
- `xtask/tests/check_specs.rs`: `fuzz` usage errors exit 2; `ci linux` in a tree without
  `fuzz/` ends with the fuzz error line and exits 1.
- `cargo fuzz list` (as the judge runs it) lists the seven targets; `cargo xtask fuzz --short` runs them.
