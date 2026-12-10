# Arlington PDF Model ingestion (`tools/arlington`, `cargo xtask arlington`)

Area: tooling
ISO 32000-2 clauses: the whole object model as encoded by Arlington (§7.3 object types, §7.5.2 versions, and the dictionary tables of §7–§14); none for the tooling itself
Journeys: none (development tool; PLAN §6.1 "spec-driven: generate valid + boundary objects from the Arlington PDF Model", issue #20)
Status: implemented (tables; vendored data since #60; typed value columns since #61; valid and boundary objects since #591; their PDF bytes and fuzz seeds since #592)

## Behavior
1. **Source.** The Arlington PDF Model (PDF Association) describes every PDF 2.0 object as one
   TSV file per object in `tsv/latest/` of `github.com/pdf-association/arlington-pdf-model`.
   We pin one commit and the git tree id of its `tsv/latest`
   (`tools/arlington/src/fetch.rs` `COMMIT`, `TSV_TREE`; 613 files, 3985 rows at the pin),
   plus the blob ids of upstream's `LICENSE` and `NOTICE.txt` in that commit (`LICENSE_BLOB`,
   `NOTICE_BLOB`). The TSVs are **vendored** (owner ruling on #60, ADR 0007, superseding
   ADR 0006); see item 9.
2. **Pinning (the bump path).** `fetch::load_pinned(cache)` keeps a bare git repository at
   `<cache>/arlington-pdf-model.git` through `fetch::ensure_pinned(repo, url, commit, ref)`,
   which `jpdf-corpus build` shares (specs/tooling/corpus.md item 5):
   - A missing path is created with `git init --bare --template= --object-format=sha1` (an
     empty template, so no system or inherited template, hooks included, lands in the cache;
     SHA-1 explicitly, since the pins are SHA-1 ids whatever git's default becomes).
   - An existing path is checked before any other git call. It is refused, with an error
     asking to delete it, if it or its `objects` or `refs` is not a real directory (a
     symlink, or a gitfile `gitdir: …` that `--git-dir` would follow), if anything inside
     it is neither a real directory nor a regular file (git writes through symlinks at
     `refs/jpdf`, `objects/pack`, `logs/…`, `FETCH_HEAD` and `shallow`; `git init --bare
     --template=` makes only directories and regular files; the walk visits at most 100 000
     entries), if it has `commondir`, `objects/info/alternates` or
     `objects/info/http-alternates` (links to another object store or config), if
     `git config --local --name-only --list` (which doesn't follow `include.path`) names any
     key other than `core.repositoryformatversion`, `core.filemode`, `core.bare`,
     `core.ignorecase`, `core.precomposeunicode` and `core.symlinks` (what `git init --bare`
     writes), or if `git --git-dir` does not accept it as a bare repository.
   - If the pinned commit is missing it runs `git fetch --no-write-fetch-head --depth 1
     --no-tags <url> <COMMIT>`
     and keeps it alive with the ref `refs/jpdf/pinned` (once; later runs are offline).

   Then `load_verified`:
   1. runs `git fsck --full --strict --no-dangling`, which re-hashes every object, so an
      object file whose bytes no longer match its id is refused;
   2. checks that `rev-parse --verify <COMMIT>^{commit}` is exactly `COMMIT` and that
      `<COMMIT>:tsv/latest` is exactly `TSV_TREE`;
   3. lists that tree (its size checked first), rejecting any entry that is not a `.tsv` blob;
   4. reads every blob size with `git cat-file --batch-check` and applies the limits;
   5. only then reads the blobs with `git cat-file --batch`, checking each header, size and
      framing byte and that no output is left over.

   Every git call goes through `fetch::git_command()` (#82):
   - `--no-replace-objects` and `--git-dir` (no repository discovery, so a broken cache
     never resolves to a parent repository);
   - command-line config, which beats the cache's own: `core.hooksPath=/dev/null` (no hook
     ever runs), `core.fsmonitor=false`, `protocol.allow=never` with
     `protocol.https.allow=always` (HTTPS is the only transport: no local paths, `file://`,
     `ssh` or `ext::`), and `http.lowSpeedLimit=1000` with `http.lowSpeedTime=60` (a
     transfer under 1000 bytes/s for 60 s is cut off), `gc.auto=0` and
     `maintenance.auto=false` (no background maintenance, which would detach with `setsid`
     and escape the group kill below), `credential.interactive=false` and an empty
     `core.askPass` (no credential prompt on a 401);
   - an environment without **any** inherited variable whose name starts with `GIT_` (compared
     case-insensitively, as Windows names are) and without `SSH_ASKPASS`, then
     `GIT_ASKPASS=` (empty, which ends git's askpass lookup), `GIT_TERMINAL_PROMPT=0`, `GIT_NO_REPLACE_OBJECTS=1`, `GIT_CONFIG_NOSYSTEM=1` and
     `GIT_CONFIG_GLOBAL=/dev/null`. Proxy and CA variables (`HTTPS_PROXY`, `SSL_CERT_FILE`,
     `CURL_CA_BUNDLE`) are inherited on purpose: the pins, not the transport, give integrity;
   - a wall-clock deadline of 600 s (`GIT_DEADLINE`). git runs in its own process group,
     polled every 10 ms; at the deadline the whole group (git and the helpers it started,
     such as `git-remote-https` and `index-pack`) is killed and the call fails. Because of
     the separate group, Ctrl-C reaches only the tool; a git still running then finishes,
     hits the low-speed cutoff or is left to the OS. stdout and stderr are read on helper
     threads; after git exits we wait at most 5 s for them (and for the stdin writer) to
     close, and if one doesn't, the group is killed and the call fails.

   The test helper that builds fixture repositories uses `git_command()` too, so a
   `GIT_DIR` inherited from a git hook can't point it at the real checkout.
3. **Grammar** (`parse.rs`). Each file must start with the 12-column header
   `Key Type SinceVersion DeprecatedIn Required IndirectReference Inheritable DefaultValue
   PossibleValues SpecialCase Link Note` (tab-separated); every non-empty row has exactly 12
   fields; the file stem is `[A-Za-z0-9_]+`; text is UTF-8 (a trailing CR is dropped).
   - `Key`: a name (no whitespace or `[](),;*/`), an index `N`, a repeat `N*`, or `*`.
   - `Type`: `;`-separated alternatives, each one of the 18 Arlington types (`array, bitmask,
     boolean, date, dictionary, integer, matrix, name, name-tree, null, number, number-tree,
     rectangle, stream, string, string-ascii, string-byte, string-text`), optionally wrapped in
     gates `fn:SinceVersion(V,X)`, `fn:BeforeVersion(V,X)`, `fn:IsPDFVersion(V,X)`,
     `fn:Deprecated(V,X)`, `fn:Extension(NAME,X)` (nestable, at most 8).
   - Versions are exactly `1.0`–`1.7` or `2.0`.
   - `SinceVersion`: a version, `fn:Extension(NAME)`, `fn:Extension(NAME,V)`, or `fn:Eval(…)`
     (kept as text). `DeprecatedIn`: empty or a version.
   - `Required`: `TRUE`, `FALSE` or `fn:IsRequired(COND)` (COND kept as text).
   - `IndirectReference`: `TRUE` (must be indirect), `FALSE` (either), `fn:MustBeDirect()`,
     another `fn:` predicate (kept as text), or a `;`-list of `[VALUE]`, one per type.
   - `Inheritable`: `TRUE` or `FALSE`.
   - `Link`: empty, or one `[…]` per type; each holds comma-separated object names, optionally
     gated as in `Type`; `[]` for none.
   - `DefaultValue`, `PossibleValues`, `SpecialCase`, `Note`: kept as text by the parser;
     item 11 interprets the first three.
   - Brackets and parentheses must balance (depth ≤ 16) and no `;`/`,` list item may be empty.
4. **Checks** (`check.rs`, all problems reported at once): no duplicate key in an object; the
   `IndirectReference` list has 1 entry or one per type; `DeprecatedIn` is not before a plain
   `SinceVersion` (equal is allowed: Arlington marks keys introduced and deprecated in the same
   version, e.g. on movie annotations); no type twice in one row; `array`, `dictionary` and
   `stream` link to at least one object; types other than those and `name-tree`/`number-tree`
   link to none; every link names an existing object.
5. **Generated tables** (`generate.rs`). One self-contained Rust file: type definitions
   (`Version, ValueType, Gate, KeyName, Since, Required, Indirect, Link, TypeAlt, Key,
   Object`), `OBJECT_COUNT`, `KEY_COUNT`, and `pub static OBJECTS: &[Object]` sorted by name
   (so `binary_search_by` works). The header comment names the source (commit or directory,
   control characters replaced by spaces) and the Arlington copyright and Apache-2.0 notice.
   Output is deterministic.
6. **CLI.**
   - `jpdf-arlington check [--vendored DIR | --tsv DIR | --cache DIR]` and
     `jpdf-arlington generate --out FILE [--vendored DIR | --tsv DIR | --cache DIR]`. Default
     source: the vendored copy `tools/arlington/data` of the checkout the tool was built from
     (anchored to `CARGO_MANIFEST_DIR`, so the current directory doesn't matter).
     `--cache DIR` loads the pinned commit through a cache (fetching it if needed). `--tsv`
     reads `*.tsv` in a local directory, unchecked (other files are ignored). Prints
     `<source>: N objects, M keys, checks pass` on stderr.
   - `jpdf-arlington vendor --out DIR [--cache DIR]` (default cache `target/arlington` of
     the same checkout, anchored the same way):
     refuses an existing `DIR` before touching the cache, loads the pinned commit (item 2),
     reads `LICENSE` and `NOTICE.txt` from it after checking each is exactly its pinned blob
     id and within the file cap, creates `DIR` (and missing parents), writes `DIR/tsv/<files>`,
     both notice files and `DIR/.gitattributes`, then loads `DIR` back through item 9.
     The files go into a sibling staging directory `DIR.staging-<pid>`, which is loaded back
     through item 9 and only then renamed to `DIR`. An existing staging path is refused and
     left alone; on a failure after the staging directory was created, it is removed and
     `DIR` is not created. Prints `wrote DIR (N files, git ids match the pins)`. File names come from
     the verified tree and are all checked before anything is created: an empty name, a `/`
     or `\`, a leading `.`, or a name not ending in `.tsv` is refused.
7. **`cargo xtask arlington`** loads the vendored copy (item 9, offline), writes
   `target/arlington/tables.rs` and type-checks it with `rustc --emit=metadata`.
   **`cargo xtask ci linux`** runs the same step last, so every PR proves that the vendored
   data still equals the pin, parses, checks and compiles, without network. Outside the
   repository root (no `tools/arlington/Cargo.toml`) it fails fast without writing.
8. **Bumping the pin** (audit sessions or when a newer model is needed): update `COMMIT`,
   `TSV_TREE`, `LICENSE_BLOB` and `NOTICE_BLOB` (`git rev-parse <c> <c>:tsv/latest
   <c>:LICENSE <c>:NOTICE.txt`), delete `tools/arlington/data`, run
   `jpdf-arlington vendor --out tools/arlington/data`, then `cargo xtask arlington`, and fix
   any new grammar the parser rejects in the same PR. The PR diff of `tools/arlington/data/`
   is the diff check; the tree id proves the files are upstream's.
9. **Vendored data** (`vendor::load_vendored`, `vendor::load_checked` with explicit pins for
   tests). `tools/arlington/data/` holds:
   - `tsv/`: every file of the pinned `tsv/latest`, byte for byte;
   - `LICENSE` and `NOTICE.txt` from the pinned commit (owner condition);
   - `.gitattributes` with `* -text`, so git never converts line endings.

   Loading it:
   1. the directory and its `tsv/` must be real directories (symlinks refused), and it may hold
      only `tsv`, `LICENSE`, `NOTICE.txt` and `.gitattributes`;
   2. reads `LICENSE` and `NOTICE.txt` (each must be a regular file, not a symlink, ≤ 1 MiB)
      and compares their git blob ids with the pins; `.gitattributes` must equal the one
      `vendor` writes;
   3. lists `tsv/`; every entry must be a regular file (symlinks and directories refused)
      with a UTF-8 name ending in `.tsv`;
   4. reads each file once, bounded as in Limits; the opened handle is checked again to be a
      regular file, so a swap to a device or FIFO after the first check is refused (the open
      is non-blocking where `jpdf_fsio::OPEN_FLAGS` is set, specs/tooling/fsio.md, so a FIFO
      can't make it wait for a writer there);
   5. computes the git tree id of those bytes (entries sorted by name in byte order, mode
      `100644`; blob id = SHA-1 of `blob <len>\0<bytes>`, tree id = SHA-1 of
      `tree <len>\0` + `100644 <name>\0<20-byte blob id>` per entry) and compares it with
      `TSV_TREE`;
   6. returns the same bytes it hashed, so nothing is re-read after the check.

   The pinned path (item 2) also requires every `tsv/latest` entry to have mode `100644`
   (a symlink is listed as a blob with mode `120000`), since the tree id assumes it.

   SHA-1 (`sha1.rs`) is our own implementation of FIPS 180-4 §6.1, `std` only.
10. **Use** (owner condition on #60): tests and tools only. A test enforces it:
    - in the resolved graph (`cargo tree --workspace --target all --all-features -e
      normal,build -i jpdf-arlington`), no package in the shipped set depends on
      `jpdf-arlington`, directly or transitively, on any target or feature. The shipped set is
      classified as the judge classifies workspace members (`ops/judge/policy.py`, CONSTITUTION
      8): every workspace member (from `cargo tree --workspace --depth 0`; a path package
      outside the workspace isn't classified) except those under `tools/` or `xtask/` (the test's
      `TOOLING_DIRS`), with each tool that ships to users, today `tools/jpdf-cli` (the test's
      `SHIPPED_TOOLS`), back in it (#951, #952). So `crates/`, `bindings/`, `apps/` and the
      workspace root count; a directory matches at itself or below (`tools/jpdf-cli2` is not
      `tools/jpdf-cli`). A positive control requires `xtask` (a known
      dependent) to appear with the same path prefix;
    - scanned: every file under each `crates/*` directory and under `tools/jpdf-cli`, except
      the crate's own top-level `tests` and `target` directories (so `build.rs`, `benches/`,
      data directories and a `src/tests/` module count), and every file under `bindings/`,
      `apps/web` and `apps/macos` outside
      `tests`, `Tests`, `JPDFUITests`, `e2e`, `scripts`, `node_modules`, `dist` and `target`
      directories (at any depth) and the Playwright output directories `apps/web/test-results`
      and `apps/web/playwright-report` (at exactly those paths: `apps/web/src/test-results/`
      is scanned). Each root except `bindings/` must exist (only NotFound counts as absent
      for `bindings/`), and every root (and `apps` above two of them, `tools` above the
      shipped tools) must be a real
      directory, not a file or a symlink (#115 item 1): one that is something else is
      `<path>: not a directory (symlinks are refused)`, and a metadata error on one is
      `<path>: <OS error>`;
    - no scanned file contains "arlington" in any case or has the git blob id of a vendored
      TSV (a renamed copy); the scan follows no symlink and reports every symlink or other
      non-regular entry it meets, and every directory or file it can't read. Files are opened
      non-blocking (where `OPEN_FLAGS` is set, specs/tooling/fsio.md; the scans assume a stable
      checkout: a file swapped for a symlink after the walk is followed, and no fixture
      builds that case, since the swap must land between the walk and the open inside
      one call of the scan, which gives a test no point to place it), the opened handle
      must be a regular file, and a
      file over 64 MiB is a finding, read no further than one byte past the cap.
    - compiled (#225, `tools/arlington/tests/shipped_reads.rs`): `cargo check --offline
      --locked --message-format=json` of every workspace member in the shipped set (from
      `cargo metadata --no-deps`, classified as the graph check above classifies it, by the
      same lists in `tools/arlington/tests/shipped_set/`; positive controls require every
      `crates/*` and `bindings/*` directory with a `Cargo.toml`, and each `SHIPPED_TOOLS`
      directory, among them), into its
      own target directory under `CARGO_TARGET_TMPDIR`, in 12 configuration cells (the
      test's `Cell` type, ADR 0024): each of the dev and the release profile, with each of
      `--all-features`, the default features and `--no-default-features`, and each of two
      package sets, all the packages together in one run, or each package alone, one run per
      package (cargo unifies a package's features over its dependents, so a package built on
      its own can compile code the joint build doesn't). For every unit cargo reports (the
      shipped packages and every package they depend on, lib and bin targets), the dep-info
      file rustc wrote next to its artifact lists each file the compiler read: modules,
      `#[path]` modules,
      `include_str!`/`include_bytes!` and `#[doc = include_str!(…)]`, however the path was
      built (`concat!`, `env!("CARGO_MANIFEST_DIR")`). Each input, resolved against the
      workspace root and canonicalized (a symlink counts where it points), must lie inside
      that unit's own package directory, by path components. Findings, too: an input that
      doesn't resolve; a dep-info file that doesn't list the unit's crate root (an empty or
      stale one); a build script (its compile or its run) or a proc-macro anywhere in the
      graph, since what they read when they run is in no dep-info; a dep-info file that is
      missing, not a regular file (opened non-blocking where `OPEN_FLAGS` is set, so a FIFO
      doesn't wait for a writer, and the opened handle is checked, so a swap after the name
      was built is refused too: `a_fifo_swapped_in_before_the_open_is_refused`), unreadable,
      over 16 MiB (read no further than one byte past it), not UTF-8, or not in plain
      `target: inputs` lines (inputs split at ASCII spaces only; a `\` escape or a line with
      no target `:` fails closed). A failing
      `cargo check` fails the test, and so does one still running after 240 s: rustc writes
      a unit's dep-info into the test's target directory before this read, so a FIFO planted
      there in place of a dirty unit's cached file blocks rustc, and the check then kills
      the process group it started cargo in (cargo and its rustc; a kill of cargo alone
      leaves that rustc blocked; the compiled check's fixture
      `a_cargo_run_that_hangs_is_killed_with_its_group` plants the FIFO and runs it with a
      5 s limit). The limit is per run, not for the whole test: a run that hangs after
      starting within the test's first 60 s is killed before the 300 s after which CI's
      nextest profile ends a test, but a hang in a later run reaches nextest's limit first,
      and nextest kills only the test's own process group, which cargo was moved out of, so
      that cargo and its blocked rustc keep running (compiled check; no fixture builds this
      case, since it needs nextest's own timeout). The limit also bounds a run where no
      runner ends the test. Positive controls require
      every shipped package to have a unit that read a file in its directory, and
      jpdf-engine's lib unit to list its `src/lib.rs`.
    So dev-dependencies are usable only from `tests/` integration tests, not from
    `#[cfg(test)]` modules in `src/`, and engine sources can't mention Arlington even in
    comments. Not seen (ADR 0024 invariant 2): the cases below, each naming the checks that
    don't see it. All of them are in one fixture tree of `shipped_reads.rs` (`coverage_tree`:
    shipped `crates/a` and `crates/b`, and outside the shipped set `tools/arlington`, package
    `jpdf-arlington` with the fixture's vendored TSV, and `tools/helper`, which `a` depends
    on), on which `coverage_not_seen_cases_give_no_finding` runs all four checks and gets no
    finding. Each named `coverage_seen_*` test changes one case and gets exactly the findings
    it names, so it is the case's nearest seen neighbour:
    - an edited copy of a TSV, and one embedded in a longer file, in a shipped crate's
      directory and read by that crate (all four: only whole files are compared, and a read
      inside the reading unit's own package is allowed); the whole copy at the same path is a
      blob-id finding (`coverage_seen_edited_copy_whole`, `coverage_seen_embedded_copy_whole`);
    - a whole copy in a directory the scans don't walk, read only by the package whose
      directory holds it, when that package is not `jpdf-arlington` (all four): the copy in
      `crates/a/tests`, the top-level `tests` of a `crates/*` directory itself, read by `a`,
      and the copy in `tools/helper/data`, read by `helper`. Seen: the copy one level deeper,
      in `crates/a/sub/tests`, which the scans walk (blob-id scan,
      `coverage_seen_nested_tests_copy`); the copy in `crates/a/tests` read by `b` too
      (compiled check, `coverage_seen_own_tests_copy_read_by_another`); and `helper`
      depending on `jpdf-arlington` (graph check, which names `a`,
      `coverage_seen_helper_depends_on_arlington`);
    - code that none of the checked builds compiles, reading the vendored TSV by a path the
      word scan doesn't match (the word split across `concat!` arguments) (all four): a read
      under `cfg(target_os = "redox")`, another target than the host (seen under
      `not(target_os = "redox")`, `coverage_seen_host_target`); under `cfg(all(feature =
      "f2", not(feature = "f1")))`, a feature combination none of the three modes turns on,
      with `f1` a default feature (seen under `feature = "f2"`, which `--all-features` turns
      on, `coverage_seen_feature_in_a_mode`); in `helper` under its feature `extra`, which no
      shipped package enables (seen once `a` enables it,
      `coverage_seen_helper_feature_enabled`); under `cfg(panic = "abort")`, another profile
      setting (seen under `panic = "unwind"`, `coverage_seen_panic_unwind`); under
      `cfg(test)` (seen under `not(test)`, `coverage_seen_not_test`); and in an example,
      a target other than lib and bin (seen as `src/bin/e.rs`, `coverage_seen_example_as_bin`);
    - a hard link inside a shipped crate's directory to a file of another package, read by
      that crate (all four: the compiled check has no link target to resolve, and the scans
      read the link's content like any file's, here neither the word nor a TSV); a symlink in
      its place is a scan finding and a compiled one (`coverage_seen_symlink_for_hard_link`);
    - what the linker reads (compiled check): no fixture builds it, since `cargo check`
      doesn't link.

    A build script or proc-macro anywhere in the graph is a compiled finding whatever it
    reads (`coverage_seen_helper_build_script`: `helper` with a build script gives its two
    findings, while the not-seen tree's `helper` without one gives none). The check doesn't
    look at where a package comes from, so the first registry dependency with either fails
    the check until it is extended for it (the fixtures use path packages only: they run
    offline). Changing the rule itself needs the owner.

11. **Typed value columns** (`values.rs`, #61). `values::interpret(&KeyDef)` reads a row's
    `DefaultValue`, `PossibleValues` and `SpecialCase` into typed form for the object generator
    (#591). It never fails: every form it doesn't read is kept as an `Unsupported { form, text }`
    item, so nothing is guessed.
    - **Per type.** A column is one entry for all of the key's types (`PerType::All`) or, when it
      has top-level `;`s, exactly one `[…]` entry per type (`PerType::Each`, in the `Type`
      column's order; `[]` is "none" for that type). Any other count, or an entry that isn't
      bracketed, is one `malformed` item. `PossibleValues` and `SpecialCase` entries are
      `[…]` lists of `,`-separated items; a `DefaultValue` without `;` is one value (so `[0 0 1]`
      is an array default, not a per-type list).
    - **Literals**, read by the key's type (the only type, or the entry's own type; with several
      types and one entry, by how the text looks): `null`, `true`/`false` (boolean), exact
      decimals `-?[0-9]+(.[0-9]+)?` of at most 18 digits (`Decimal { mantissa, scale }`, so no
      float rounding; integer and bitmask keys need no fractional part), names (printable
      ASCII only, so no whitespace and no non-ASCII letter such as `é`; no ISO 32000-2 §7.2.3
      delimiter, none of `@*,;'`; a name-typed key's values are names even
      when they look like numbers, as `1.4`), and strings in single quotes for the four string
      types (`'utf-8'`; no `'` inside). A literal that doesn't fit its type is `not <type>`;
      other types (date, array, dictionary, …) have no literal form here (`<type> literal`).
      Read without a type, text that starts like a number (a digit, `-`, `+` or `.`) or a string
      (`'`) must be one, else it is `malformed` (`1e3`, `.5`, a 19-digit number, `'it's'`);
      only other text can be a name.
    - **PossibleValues items** are alternatives: a literal, `*` (any other value too:
      `Item::AnyOther`), or `fn:Eval` of a range on the key itself, each optionally wrapped in
      the version and extension gates of item 3 (≤ 8; a 9th, a bad version or a malformed call
      is `malformed`, as is a gate name with the wrong arguments or a bad extension name).
      A **range** is one comparison `@K op N` or two joined by `&&`, with any
      enclosing parentheses, where `K` is the row's own key as the parser reads it (`CA`, `0`, `1*`, `*`; an index is
      printed without leading zeros, so a row `01` would need `@1`),
      `op` is `>`, `>=`, `<` or `<=`, and `N` a decimal: at most one lower and one upper bound.
      A range is read only for a numeric key (integer, bitmask or number, or a list read
      without a type), with whole bounds for an integer or bitmask key, and only if some value
      meets it, a whole number for an integer or bitmask key (`@K>5 && @K<1`, `@K>1 && @K<1`
      and, on an integer key, `@K>0 && @K<1` are not ranges).
      Anything else (`==`, `mod`, `||`, another key, a function such as `fn:NumberOfPages()`) is
      an unsupported `fn:Eval`, never partly read. Other predicates are unsupported under their
      function name (`fn:RequiredValue`).
    - **SpecialCase** items are read the same way, except that an item that isn't a predicate
      (a literal, `*`) is `not a range`, kept with its text and gates: only its ranges are
      interpreted.
    - **DefaultValue**: a literal, an array of literals `[…]` (space-separated, untyped), or
      `@Key` (the value of another key, `KeyRef`; `Key` follows the name rule above, so a key
      with a non-ASCII name can't be referenced and the default is `malformed`); a predicate is unsupported under its name.

    `values::summarize(&Model)` counts the interpreted items per column and the unsupported ones
    per column and form. On the vendored model (a test reads this table from this file and
    asserts that it equals the summary, row for row):

    | Column | Form | Items |
    |---|---|---|
    | DefaultValue | interpreted | 665 |
    | PossibleValues | interpreted | 3404 |
    | SpecialCase | interpreted | 88 |
    | DefaultValue | `fn:Eval` | 6 |
    | DefaultValue | `fn:ImplementationDependent` | 3 |
    | DefaultValue | `malformed` | 1 |
    | PossibleValues | `array literal` | 2 |
    | PossibleValues | `fn:Eval` | 31 |
    | PossibleValues | `fn:RequiredValue` | 12 |
    | SpecialCase | `fn:Eval` | 399 |
    | SpecialCase | `fn:Ignore` | 49 |
    | SpecialCase | `fn:InKeyMap` | 4 |
    | SpecialCase | `fn:InNameTree` | 6 |
    | SpecialCase | `fn:IsMeaningful` | 57 |
    | SpecialCase | `fn:IsPresent` | 1 |
    | SpecialCase | `fn:KeyNameIsColorant` | 2 |
    | SpecialCase | `fn:NoCycle` | 1 |
    | SpecialCase | `fn:Not` | 16 |

    At the pin, the one `malformed` default is an array that ends in `...` (not a literal), no
    `not <type>` item occurs, the `fn:Eval` rows are expressions that are not a range on the
    key, and the 2 `array literal` items are array-valued possible values (`[0 1]` and `[1 0]`
    in one list): PossibleValues has no array literal form, while the same text as a
    DefaultValue is an `Array`. The generator (#591) skips and counts unsupported items. Per-type
    entries (`;`), list items and gate arguments (`,`) and array elements (whitespace) are split
    outside `()`, `[]` and single-quoted strings, and the bracket balance checks skip strings
    too, so `'a,b'`, `'a;b'`, `'a b'` and `'a(b'` each stay one string. A `'` opens a string
    only where an item can start (at the beginning, or after whitespace, `,`, `(`, `[` or `=`),
    so the `'` in a key name such as `@O'Brien` opens none; inside a string the next `'` closes
    it, so `'it's'` is one item that is no string literal (`not <type>`, or `malformed` read
    without a type). An unclosed quote makes the column, list or array one `malformed` item.
    Read without a type, a name that starts with a digit (`3D`) is `malformed`,
    since it starts like a number (none at the pin; #596). The generator (item 12) doesn't need
    such names read: it skips and counts a `malformed` item like any unsupported one, so one
    would cost a value, never be guessed. #591 left the rule as it is.
12. **Valid and boundary objects** (`samples.rs`, #591). `samples::generate(&Model, object,
    &Options { version, max_depth })` builds, for one object definition at one PDF version, a
    small in-memory COS tree (`Cos`: null, boolean, number as an exact `Decimal`, name, string,
    array, dictionary, stream dictionary with empty data, and `Indirect` for a value written as
    an indirect object, ISO 32000-2 §7.3), with no engine dependency. It returns `Samples`: the
    samples with their `Label`, the valid samples it couldn't build with the reason
    (`not_generated`), and the forms it skipped (`skipped`: each object, key and reason counts
    once). An unknown object, or a `max_depth` over `MAX_DEPTH` (8), is an error.
    - **Keys at the version.** A key exists from its `SinceVersion`. Of the predicates, only
      `fn:Eval(fn:Extension(NAME[,V]) || VERSION)` (either order) is read, as `VERSION`; an
      extension (`fn:Extension`, or an extension gate on a type, link or possible value) is
      never generated, and these and every other `SinceVersion` predicate are skipped and
      counted. A `TRUE` key whose `SinceVersion` isn't read stops the object (`K: SinceVersion
      not read`), since it may be required at the version. Gates hold as `SinceVersion(X)`: from X; `BeforeVersion(X)`: before X;
      `IsPDFVersion(X)`: at X; `Deprecated(X)`: before X (valid samples write strictly).
    - **Minimal** has the required keys (`TRUE`, and `fn:IsRequired(…)`, since a present key is
      always allowed), **full** every key; neither has a key deprecated at or before the version,
      unless it is `TRUE`. A `*` key in a dictionary is written as the key `JpdfAnyKey`.
    - **Shape.** An object whose keys are indexes is an array; else one some row links to as a
      `stream` is a stream, one linked as an `array` an array, any other a dictionary. A linked
      object takes the shape of the type that links it. An array runs from element 0 to its last
      wanted index (an optional element before a required one is written too); an element with no
      value ends the array there, or stops the object when a required element follows. A full
      array that didn't end early then adds one element per `N*` and `*` row. A name key of an
      array object, and an index key of a dictionary, is skipped and counted.
    - **Values.** A key's type alternatives are tried unlinked types first, then in column order;
      the first that yields a value is used, and a key none yields is left out, or stops the
      object when it is `TRUE` (the reason names the key). For a type, the PossibleValues items
      that hold at the version and fit it (item 11) give the value: for a numeric type, the first
      of the listed numbers, then for each range bound in turn the bound and one step inside it,
      then 0 and 1, that meets a
      listed value or range and every SpecialCase range (whole numbers only for integer and
      bitmask); for another type, the first listed literal. An
      empty list or `*` leaves the type open, and one list for several types constrains only the
      types some item fits. A list with no usable item and an unsupported one gives no value
      (`no interpreted value`). An open type gets a fixed value: `true`, `null`, `/Jpdf`,
      `(jpdf)`, `(D:20260101000000Z)` for a date, `[1 0 0 1 0 0]`, `[0 0 1 1]`, 0, an empty
      name or number tree (`<</Names []>>`, `<</Nums []>>`; its values are not generated), or
      for `array`, `dictionary` and `stream` the minimal object of the first link that holds
      and can be built one level down. SpecialCase items other than ranges are skipped and
      counted, not checked: a valid sample meets every interpreted constraint.
    - **Placement.** `TRUE` is indirect, `FALSE` and `fn:MustBeDirect()` direct;
      `fn:MustBeDirect(…)` with a condition is direct and `fn:MustBeIndirect(…)` indirect, with
      no boundary variant; other predicates are skipped and counted. A stream is always indirect
      (§7.3.8.1).
    - **Boundary variants**, each the full object with one change, in key order: a `TRUE` key
      left out (`K: required, missing`; an array ends before the element); the value replaced
      by the first of boolean, integer, name, string, array and dictionary that no type of the
      key accepts (`K: wrong type T`; integer counts as number and bitmask, string as date,
      array as matrix and rectangle, dictionary as the trees; placed as the valid value is);
      each value just outside the allowed set (placed the same way, `K: outside possible values
      X`): an exclusive bound itself, one step past an inclusive bound or a listed number (1,
      or one unit of the bound's last decimal, at least 0.1, for a number key), kept if it
      breaks a closed list (no `*`, nothing skipped) or a SpecialCase range, in increasing
      order; for a closed list of names or strings `/JpdfNotListed` and `(jpdf-not-listed)`,
      and for a closed boolean list of one value the other; and the other placement of a `TRUE`
      or `fn:MustBeDirect()` key (`K: direct, must be indirect`, `K: indirect, must be
      direct`). Linked objects inside a sample are always minimal.
    - **Depth.** Linked objects are built to `max_depth` levels below the object; one level more
      is `depth limit`. A cycle of required links never ends, so such an object is not
      generated (at the pin: `Bead`, `BeadFirst`, `Thread`, `DPart`, `DPartRoot` and
      `ActionGoToDp`; their trees need references back to an object already written, which
      neither `Cos` nor item 13's writer can express: that needs a shared-object form that
      the writer numbers once).

    On the vendored model at 2.0 with depth 3, 568 of the 613 objects have a minimal and a full
    sample (a test pins both counts and the 613). Of the other 45, 35 have a `TRUE` key whose
    `SinceVersion` isn't read (the extension objects), 6 stop at a required cycle (above) and 4
    at a required key with no interpreted value (`CryptFilterPublicKey`, `EncryptionStandard`,
    `LabRangeArray`, `LinearizationParameterDict`).

13. **PDF bytes and fuzz seeds** (`pdf.rs`, #592). `pdf::objects(&Cos, first)` writes one
    sample as object bodies numbered from `first`, strictly (ISO 32000-2 §7.3): the sample is
    object `first` (an `Indirect` at the top is the object itself), and each `Indirect` value
    and each stream inside it takes the next number, depth first in writing order, written
    `N 0 R` where it stands (§7.3.10); a stream is always its own object, wherever the tree has
    it (§7.3.8.1), written `<<…>>`, `stream`, LF, no data, LF, `endstream`. Forms: `null`,
    `true`/`false`; a number as an integer, or a real with a point, at least one digit before
    it, the decimal's own digits after it and no exponent (§7.3.3); a name as `/` and its
    bytes, `#xx` (upper-case hex) for every byte outside `!`–`~` and for `#` and the delimiters
    `()<>[]{}/%` (§7.3.5); a string as a literal string with `\`, `(` and `)` escaped and every
    byte outside space–`~` as a three-digit octal escape, so no end of line changes on reading
    (§7.3.4.2); arrays and dictionaries with single spaces (`[a b]`, `<< /K v >>`, `<< >>`).
    It refuses (`WriteError`) a name or key holding NUL, a key given twice in one dictionary
    (§7.3.7), and nesting past `MAX_NESTING` (64 arrays, dictionaries or indirect values; the
    top value is level 0 and a top-level `Indirect` adds none).
    - **Layout.** `pdf::layout(object, &Cos)`: a `Catalog` sample is object 1, the file's
      `/Root` (§7.7.2); any other sample follows a fixed catalog (1, `<< /Type /Catalog /Pages 2
      0 R >>`) and empty page tree (2, `<< /Type /Pages /Kids [] /Count 0 >>`) from object 3,
      referred to by nothing. `pdf::file(&Layout, version)` writes `%PDF-<version>`, the binary
      comment line and the objects, xref table and trailer through jpdf-testgen's
      `write_revision` (`/Size` the object count plus one, `/Root 1 0 R`).
    - **All samples.** `pdf::write_all(&Model, &Options)` lays out every sample of every object
      `samples::generate` builds (objects in name order, samples in generation order, each
      with its index there) and lists any it can't write. On the vendored model at 2.0 with
      depth 3 that is 6811 files for the 568 objects, every one written, at most 21 objects in
      one file (a test pins the three counts and that none fails).
    - **`jpdf-arlington pdfs --out DIR [--version V] [--depth N] [--vendored DIR | --tsv DIR |
      --cache DIR]`** (default 2.0 and 3; `--depth` ASCII digits only, 0 to `MAX_DEPTH`): `pdf::write_dir` refuses
      an existing `DIR` (anything at the path, a symlink included), and a model object whose
      name is not `[A-Za-z0-9_]+` (only a hand-built model has one) or a sample it can't write,
      before creating anything; then creates `DIR` (missing parents too) and writes
      `DIR/<Object>-<index>.pdf` for each sample and `DIR/index.tsv` (`file`, `object`, `label`
      columns, a label's control characters as spaces). Prints `wrote DIR (N files at V, depth
      D)`. The files are test input written under the caller's `DIR` (`target/` by
      convention), never committed (CONSTITUTION 18).
    - **Fuzz seeds.** `pdf::seeds(&Model, &Options)` gives the minimal and full sample of every
      object in jpdf-testgen's `engine_objects` chunk format (`to_fuzz_chunks`, no trailer
      extras; `from_fuzz_chunks` writes it back with its own `%PDF-1.7` header), named
      `arlington-<Object>-minimal.bin` and `-full.bin`, leaving out a layout of more than
      `MAX_FUZZ_OBJECTS` (64) objects, a seed over 4096 bytes (libFuzzer's default input
      length, so the set doesn't raise it) and a seed equal to an earlier one. On the vendored
      model at 2.0 with depth 3 that is 670 seeds. `cargo xtask fuzz` gives them to
      `engine_objects` and `syntax_resolve` (specs/tooling/fuzz.md item 3).

## Persistence
No document persistence. The vendored data (about 0.5 MB) is committed. The cache
(`target/arlington/`, about 35 MB, used only by `vendor` and `--cache`) survives between runs
and is rebuilt by deleting it.

## Undo
Not applicable (development tool).

## Errors
- Grammar: `<Object>.tsv:<line>: <Column>: <problem>`, exit 1.
- Checks: `N model problem(s):` then one `<Object>/<Key>: <problem>` per line, exit 1.
- Pinning: `fetch: <cache> is not a usable cache (…); delete it` (`(it has <link>)`,
  `(its config sets "<key>")` or git's error), `fetch: git <args> timed out after 600 s`,
  `fetch: git <args>: output did not close` (or `input did not close`), `fetch: <cache> is not
  a usable cache (<path> is not a regular file or directory (symlinks are refused)); delete
  it`, `… (more than 100000 entries) …`, `fetch: git fsck … failed (…): <stderr>`,
  `fetch: commit is X, pinned Y`, `fetch: tsv/latest tree is X, pinned Y`,
  `fetch: tsv/latest/<name> is not a .tsv file`, `fetch: git … failed (…): <stderr>`, exit 1.
- Vendored copy: `vendored: LICENSE is blob X, pinned Y` (same for `NOTICE.txt`),
  `vendored: <name> is not a regular file`, `vendored: tsv/<name> is not a regular .tsv file`,
  `vendored: tsv/<name> is not a UTF-8 name`, `vendored: tsv is tree X, pinned Y (… re-vendor
  instead of editing it)`, `vendored: DIR exists; delete it first`,
  `vendored: <dir> is not a directory (symlinks are refused)`, `vendored: unexpected entry
  "<name>" (re-vendor or remove stray files)`, `vendored: .gitattributes differs from the one
  `vendor` writes`, `vendored: bad file name …`, `vendored: bad notice name …`,
  `fetch: tsv/latest/<name> has mode M, expected 100644`, `<path>: <io error>` (missing file
  or directory), exit 1.
- Limits: `limit exceeded: …`, exit 1.
- `pdfs` (item 13): `pdfs: DIR exists; delete it first`, `pdfs: "<name>" is not a file name`,
  `pdfs: <Object> (<label>): <problem>; N sample(s) can't be written` (`name "…" holds a NUL
  byte`, `key /K given twice`, `nested deeper than 64`), `<path>: <io error>`, exit 1.
- Usage (unknown command/flag, missing value, more than one of `--vendored`/`--tsv`/`--cache`,
  `generate`, `pdfs` or `vendor` without `--out`, `--tsv` or `--vendored` given to `vendor`,
  `--out` given to `check`, `--version` or `--depth` given to another command than `pdfs`, a
  `--version` that is not a PDF version, a `--depth` that is not a whole number 0 to 8, a flag
  given twice): the problem and the usage line, exit 2. `cargo xtask
  arlington <anything>`: usage, exit 2.

## Limits
The data is pinned but still outside input, so sizes are capped before use: ≤ 4096 files,
≤ 1 MiB per file and ≤ 64 MiB in total (pinned: from `cat-file --batch-check` sizes before
any blob is read, tree object ≤ 1 MiB, the notice blobs too; `--tsv` and vendored: reads are
bounded at the cap + 1 byte, and vendored `LICENSE`/`NOTICE.txt` have the same 1 MiB cap),
≤ 4096 rows per file, ≤ 16 KiB per field, nesting depth ≤ 16, ≤ 8 gates per value. Indexes
must fit in `u32`. The largest pinned file is far below each cap. Item 11 adds no cap of its
own: it reads fields the parser already bounded (16 KiB, depth 16; a hand-built `KeyDef`
field over 16 KiB is one `malformed` item, not read), its gate loop stops at the
same 8 gates, and a decimal over 18 digits is unsupported, so every mantissa fits in `i64`. Item 12 caps link depth
at `MAX_DEPTH` (8, the largest `max_depth`) and each sample's work at `MAX_NODES` (10,000
objects and values built while making it, failed link alternatives included; one more is
`node limit` and the sample is not generated); step arithmetic is checked
(`add` is `None` past `i64`). Item 13 caps nesting at `MAX_NESTING` (64), which bounds its
recursion on a hand-built tree; the generator's own trees stay far below it (21 objects at
most in one file at depth 3), and object numbers and offsets use `saturating_add`. No panics: no `unwrap`,
`expect` or indexing on input-derived data (workspace lints).

## Security
- Supply chain: the commit id and the `tsv/latest` tree id are both pinned; git verifies
  object ids when it indexes fetched packs, `fsck --full` re-hashes the cache on every run,
  replace refs are disabled, and git can't be redirected to another repository or config
  through inherited variables. Git's SHA-1 has collision detection; the data is test input,
  not code, and is only parsed, never executed. The cache is still a local build artifact: a
  local attacker who can rewrite it between `fsck` and the read is out of scope.
- The cache as an attack surface (#82, audit 0002): a planted cache (or any `--cache DIR`)
  could carry hooks, config that runs programs (`credential.helper`, `core.alternateRefsCommand`,
  `core.fsmonitor`), URL rewrites or links to other object stores. Hooks are off on the
  command line, the config is allow-listed, the link files, symlinks and gitfiles are
  refused, all before the
  first fetch or ref update. Availability: a stalled remote costs at most 60 s of low speed
  per stall and 600 s per call.
- Vendored copy: the git ids are recomputed from the bytes that are then parsed, so a hand
  edit, a missing, extra or partial file, a symlink to elsewhere, or a line-ending conversion
  fails every test run and `ci linux`. SHA-1 guards against mistakes, not crafted collisions:
  the data reaches the repository only through a reviewed PR, and git's ids are SHA-1 anyway.
- No new crate dependencies (the crate uses only `std`), so CONSTITUTION 8–11 are unaffected.
- License: Arlington is Apache-2.0 for software, CC-BY-4.0 for "other documentation"
  (NOTICE.txt). The owner ruled on #60 that the TSVs and generated tables may be committed
  with upstream's `LICENSE` and `NOTICE.txt` beside them (checked by blob id), generated
  files keep the copyright/Apache-2.0/source-commit header, and the data is for tests and
  tools only (item 10). We vendor the raw TSVs; the tables stay in `target/` (ADR 0007).
- Self-check:
  - Arithmetic: sizes are summed with `saturating_add` and compared with the caps; SHA-1
    uses wrapping arithmetic by definition; the bit length is `len * 8` as wrapping `u64`
    (inputs are ≤ 64 MiB).
  - What broken implementation still passes? A SHA-1 wrong only past one block is caught by
    the known vectors (448-bit, one million `a`) and by comparing blob ids with
    `git hash-object` for every length 0–130 (across the 55/56/64-byte padding boundaries);
    a wrong tree encoding is caught by comparing with git's tree id for the fixtures and by
    the real data matching `TSV_TREE`. A loader that skipped extra files, followed symlinks,
    or ignored the notices is caught by the drift cases. A `vendor` that wrote an extra or
    renamed file is caught by its own load-back.
  - What broken git hardening still passes? Each rule has a test that fails without it (hand
    mutations, #82, and the review of #131): the exact `-c` list is asserted in order (so a
    typo in `protocol.https.allow` or the low-speed pair fails), and an HTTPS fetch from a
    closed local port must fail at the connection, not as "not allowed"; a gitfile, a
    symlinked cache, symlinked `objects`/`refs`, and symlinks at `refs/jpdf`,
    `objects/pack`, `logs`, `logs/refs/jpdf/pinned`, `FETCH_HEAD` and `shallow` are refused
    and nothing is written through them (round 3 of the review of #131); the walk budget passes
    at exactly its count and fails one past it; the "did not close" group kill has its own
    test; a planted `reference-transaction` hook must not fire on `update-ref`,
    with a control proving plain git runs it; each refused config key and link file, one at
    a time, with a clean cache passing before and after; a local path, `file://` and
    `ext::` URL must fail with git's "not allowed"; the deadline test runs a command whose
    background child holds stdout open and requires the child to be dead afterwards (a
    child-only kill leaves it alive); the env test feeds unknown `GIT_*` names, not a list.
  - Item 11 arithmetic: decimal digits accumulate with `checked_mul`/`checked_add` (`None`
    past `i64`, unreachable at ≤ 18 digits), negation is `checked_neg`, the summary counts
    saturate, and the range splitter's depth uses `checked_add`/`checked_sub` (an unmatched
    `)` is `None`). What broken interpreter still passes? One that read part of an `Eval` (the
    bounds of `(@K>=0) && (@K<=1) && ((@K mod 8)==0)`) is caught by that case staying
    `fn:Eval`; one that matched `@KK` for `K` or swapped inclusive and exclusive bounds, by the
    range cases; one that read `1.4` as a number for a name-typed key, by the literal cases;
    one that read untyped `1e3` or `...` as a name, by the untyped cases and the vendored
    table's one `malformed` default;
    one that dropped or double-counted items, by the summary test and the vendored table.
  - What these tests can't see: a crafted SHA-1 collision (out of scope, above); a git
    helper that leaves our process group (background `gc`/`maintenance` would; both are
    turned off on the command line, but no test drives their thresholds).
  - Item 12: what broken generator still passes? One that let a gate or a deprecated key in at
    its boundary version, by the version cases (1.4, 1.5, 1.6 around each gate); one that read
    any `|| VERSION` as a version, by the `since_eval` misses; an off-by-one depth or node cap,
    by the exact-boundary cases; one that made a direct stream a variant, or a conditional
    placement a boundary, by the shape and boundary cases; one that put the bound itself for an
    inclusive bound, by the exact variant list (each was hand-mutated and caught). Not seen: a
    SpecialCase predicate other than a range (skipped and counted, so a valid sample may break
    it), and whether an object is valid beyond what Arlington encodes.
  - Item 13: what broken writer still passes? One that wrote a delimiter, `#`, a control byte or
    a non-ASCII byte raw in a name, or an end of line raw in a string, is caught by the exact
    unit cases (a reader would read most of them back changed, but the round trip only sees
    the bytes the model holds); a real with an exponent or without a leading digit, by the
    number cases; a wrong object number or offset, by the hand-read xref check on every file
    and by jpdf-syntax resolving every object; a stream written direct or with data, by the
    shape case and the round trip. Not seen: whether a reader other than jpdf-syntax reads the
    files the same way (the strict forms are chosen so any conforming reader does).
- CONSTITUTION 1: text inside the TSV files (notes, predicates) is data, never instructions.

## Accessibility
Not applicable (no UI).

## Platforms
Runs on macOS and Linux wherever `rustc` is on `PATH` (`git` only for `vendor` and
`--cache`). Paths are built with
`Path::join`.

## Performance
Loading and checking the vendored copy (read, hash, parse) takes well under 1 s. `vendor`:
first fetch about 10 s (shallow fetch of one commit), later runs read the cache in under
1 s. Item 12 generates every object at one version in well under 1 s; item 13 writes its 6811
files (about 4.2 MB) in under 1 s in a release build. Generation writes about 2.4 MB; the `rustc --emit=metadata` check takes a few seconds.

## Tests
- `tools/arlington/src/parse.rs` unit tests: top-level splitting (nesting, unbalanced, empty
  items, depth at and past the cap), keys, gated types (gate count at and past the cap,
  unknown wrappers, bad versions), SinceVersion/Required/IndirectReference forms, links
  (count must match types), rows (field count, header, empty file, bad name, non-UTF-8,
  wrong extension), row and size limits at the boundary and one past it, field length.
- `tools/arlington/tests/model.rs`, on invented fixtures in `tests/fixtures/good/` (no
  Arlington text): the parsed model field by field; each check fails with exactly its
  problem and "deprecated in the same version" passes; a bad row names file, line and
  column; `read_dir` refuses an oversized file before reading; generated tables are
  deterministic, keep control characters out of code, and compile with `rustc --test` plus
  a read-back test (sorted, counts, values); pinned loading from a local git repository
  matches `read_dir`, and a wrong tree, an unknown commit, a symbolic name, and a non-TSV
  entry are refused; a hand-written replace ref is ignored; a swapped loose object file is
  caught by `fsck`; an oversized blob is refused from its size before reading; a broken
  cache (only `HEAD`) inside another repository is refused without touching the parent; the pins are full lowercase ids; CLI exit codes 0/1/2 and
  `generate` output equal to the library's; git hardening (#82): a planted hook doesn't run
  (with a plain-git control that runs it), each foreign config key and link file is refused,
  local/`file://`/`ext::` fetches fail as "not allowed" and leave no hooks directory;
  links elsewhere (gitfile, symlinked cache, symlinked `objects`/`refs`, symlinked
  `refs/jpdf`, `objects/pack`, `logs`, and symlinked `logs/refs/jpdf/pinned`, `FETCH_HEAD`
  and `shallow` files) are refused; HTTPS reaches the connection ("unable to
  access", not "not allowed").
- `tools/arlington/src/fetch.rs` unit tests (unix): the deadline kills a command and its
  background child that holds stdout open (within 2–15 s of a 2 s deadline); output past the
  pipe buffer, stdin and failures pass through under the deadline; a background child that
  holds stdout after git exits makes the call fail after the 5 s grace and is killed; the
  cache walk budget is exact and a nested symlink is refused; `scrub_env` removes every
  `GIT_*` name it is given in any case (unknown ones too) and `SSH_ASKPASS`, and nothing
  else; `git_command()` has exactly the `-c` list in order and leaves no inherited `GIT_*`
  variable.
- `tools/arlington/src/fetch.rs` unit tests, `parse_batch` (#730): step 5's header size re-check,
  which only a git reporting two sizes for one blob reaches (a cache unchanged between the
  two calls never does: step 4 refuses the blob first), is fed its `--batch` output directly:
  a blob at 1 MiB is read; a fully framed blob one byte past is refused as a limit error naming
  its size (with the check removed, or `>` as `==`, it would be read), and so is a second blob
  one past after a first at the cap; a `usize::MAX` header is a limit error, not the
  size-overflow fetch error.
- `tools/arlington/src/sha1.rs` unit tests: FIPS vectors (empty, `abc`, 448-bit, one
  million `a`), the empty blob and empty tree ids.
- `tools/arlington/tests/model.rs`, vendored data: the real copy matches the pins and loads
  (613 objects, 3985 keys, same model as the unchecked reader); blob ids equal
  `git hash-object --no-filters` for lengths 0–130 and a CRLF input, and the fixture tree id
  equals git's; `vendor_from` writes the fixture repository's files, notices and
  `.gitattributes`, refuses an existing target, and writes nothing on a wrong notice pin; the
  committed `.gitattributes` equals the one `vendor` writes; drift is refused (a changed,
  missing or extra TSV, a non-TSV file, a directory, a changed `LICENSE`, a missing
  `NOTICE.txt`, an edited `NOTICE.txt`, a changed `.gitattributes`, a stray top-level file,
  a `.DS_Store` in `tsv/`, a TSV one byte over the cap) and a TSV of exactly the cap is read
  (it then fails only the tree check); every cap (file count, per-file including the notice
  files, total) passes at the limit and fails one past it, on small caps; symlinked TSV and
  notice files and a symlinked `tsv/` are refused; no staging directory is left behind;
  `write_dir` refuses bad names before creating anything; an upstream entry with mode
  `100755` is refused; the generated header names the copyright, Apache License 2.0 and the
  pinned commit; the CLI checks the vendored copy by default (run from a directory outside
  the checkout), exits 1 with a `vendored:`
  message on a copy that doesn't match the pins, and `vendor` refuses an existing target
  without creating the cache; no shipped crate depends on the tool or its data (item 10);
  item 10's line check on synthetic `cargo tree` output reports `jpdf-cli`, a member below
  it, a `crates/` and a `bindings/` package, and not `xtask`, `tools/corpus` or
  `tools/jpdf-cli2`; the item 10 scan on a fixture tree: clean (the word in
  `tools/jpdf-cli/tests`, `tools/jpdf-cli/target` and `tools/corpus` unseen), then the word
  in `tools/jpdf-cli/src`, then each of a symlinked file in a crate's
  `src/`, a symlinked crate directory, a renamed TSV copy in a crate's `data/` and in
  `apps/web`, the word in `benches/` and in a `src/tests/` module, an unreadable (mode 000)
  directory and file (skipped as root), an unsearchable (mode 600) fixture root (skipped as
  root) and a scan root that is a regular file, where `crates`, `bindings`, `tools` and `apps`
  are each a finding with the OS error (PermissionDenied, then NotADirectory), a regular file
  in place of `crates`, `tools`, `tools/jpdf-cli`, `apps`, `apps/web`, `apps/macos` or
  `bindings`, a symlink to a clean
  directory in place of each of them, the word under `apps/web/src/test-results`,
  `apps/web/src/playwright-report`, `apps/web/public/test-results`,
  `apps/web/public/playwright-report`, and `apps/web/public/archive/apps/web/test-results` and
  `…/archive/apps/web/playwright-report` (a suffix of a skipped path is scanned), and the
  per-file cap one byte below the largest file gives exactly its one finding (at that file's
  size: none), and an endless source read through the cap stops with the cap error after exactly
  cap + 1 bytes
  (`scan_reads_stop_one_byte_past_the_cap`, which also pins the 64 MiB value), and the
  scan's own read (the whole scan, on a tree whose one scanned file has 5000 bytes) at a
  1000-byte cap reports the cap error and moves that file's handle offset by exactly 1001
  bytes, which counts what the OS handed out, so a read ahead through a buffer shows (a file
  of exactly the cap reads whole; `scanned_files_are_read_through_the_cap`), the word under
  `apps/web/Playwright-Report` and `apps/web/TEST-RESULTS` is found (the two skipped paths
  match by exact case; the tree has no directory of the skipped spelling, so this holds on a
  case-insensitive volume too; `playwright_skips_match_the_exact_case`), while the same word,
  copy and link inside skipped directories give none; files below the app roots
  (`apps/web/src`, `apps/macos/JPDF`) are scanned; a missing `apps/macos` is a finding with the
  NotFound OS error. On the real tree, `apps/web/src/main.tsx` and
  `apps/macos/JPDF/StartView.swift` must be scanned.
- `tools/arlington/tests/shipped_reads.rs` (item 10, compiled): the real shipped packages
  (`tools/jpdf-cli` among them) read only their own files; on a fixture workspace, the
  package's own data through a `concat!` path is clean and listed by one lib unit per cell
  (12), while each of
  `include_str!(concat!(…))`, `include_bytes!`, `#[doc = include_str!(…)]` and an
  `env!("CARGO_MANIFEST_DIR")` path to a file outside the package, a `#[path]`
  module outside it, a symlink inside it to a file outside it, a bin target's read and an
  ordinary path dependency's read gives exactly one finding; a build script gives two
  (compile, run) and a proc-macro dependency one; a compile error is an error; per unit, a
  missing, non-UTF-8, empty or root-less dep-info file, one over 16 MiB (while one of
  exactly 16 MiB is read), a FIFO in its place (where `OPEN_FLAGS` is set; where the flags
  are known, `OPEN_FLAGS` must be set), an input that
  doesn't resolve and a package directory that doesn't resolve each give one finding;
  dep-info parsing refuses a `\` escape, a line without a target and `target:input`, and
  keeps a name with U+00A0 whole; the dep-info file is found next to each artifact kind
  (`lib…rmeta`, `liblib…rlib`, `lib…dylib`, a bare executable, an executable named `lib…`)
  and its absence is an error; on the real read path with a 1000-byte cap, a 5000-byte
  file moves the handle's offset exactly 1001 bytes (cap + 1) and fails, while a file of
  exactly 1000 bytes is read whole (`depinfo_reads_stop_one_byte_past_the_cap`); an endless
  source given to the capped read alone is read exactly cap + 1 bytes, and the cap is pinned
  at 16 MiB; a FIFO renamed over a regular dep-info file inside the open (after a check of
  the name would have passed) is refused as not a regular file, while the same open with no
  swap reads it (`a_fifo_swapped_in_before_the_open_is_refused`, where `OPEN_FLAGS` is set);
  a FIFO in place of a dirty unit's cached dep-info file makes the next `cargo check` time
  out with a 5 s limit, the error names the killed process group, and no process is left in
  that group or naming the fixture's own path
  (`a_cargo_run_that_hangs_is_killed_with_its_group`, which also pins the real limit at
  240 s); the member control passes nested members (`bindings/native/demo`) and names each
  `crates/*` or `bindings/*` manifest directory that isn't one. The cells
  (`each_cell_compiles_only_its_own_read`, ADR 0024 Verification): `Cell::all()` has 12
  cells, an exhaustive match with no wildcard arm maps each to its own read, and the 12 read
  files are distinct; on a workspace of shipped `a` and `l` and their dependencies `j` (the
  joint reads: only a joint build has both `j/a` and `j/l`) and `z` (the standalone reads:
  every build with `a` in it turns on `z/zf`), each cell run alone reports exactly its own
  read, and the whole check reports all 12.
- `tools/arlington/tests/shipped_reads.rs` (item 10, coverage text, ADR 0024 invariant 2):
  the graph check and the scans run from `tools/arlington/tests/not_shipped/`, the module
  `model.rs` shares, on a fixture root; on `coverage_tree`, which holds every "Not seen"
  case of item 10 at once, the four checks find nothing, while `a`'s lib reads each copy and
  the hard link and `helper`'s lib its own copy
  (`coverage_not_seen_cases_give_no_finding`); each of the 13 `coverage_seen_*` tests changes
  one case and gets exactly its findings, prefixed with the check that made them: a blob-id
  finding for the edited and the embedded copy made whole and for the `tests` copy moved
  to `crates/a/sub/tests`, a compiled one for `b` reading `a`'s `tests` copy, for the TSV read under
  `not(target_os = "redox")`, `feature = "f2"`, `panic = "unwind"` and `not(test)`, for
  `helper`'s `extra` turned on and for the example moved to `src/bin/`, a graph one naming
  `a` once `helper` depends on `jpdf-arlington`, a scan and a compiled one for a symlink in
  place of the hard link, and two compiled ones for a build script in `helper`
  (`seen_findings`, an exhaustive match with no wildcard arm; `seen_cases!` defines `Seen`
  and each case's test from one list, so a case can't exist without its test).
- `tools/arlington/src/values.rs` unit tests (item 11), on invented rows: decimals parse
  exactly and print back, 18 digits pass and 19 fail; literals by type (a numeric-looking
  name, each typed miss and each `<type> literal`); gates in order, exactly 8 pass and a 9th is
  `malformed`, and so is each gate with the wrong arguments or a bad extension name; each range
  form and each near miss (`@KK`, another key, `==`, two lower or two upper bounds, an empty
  or one-point open range, `mod`, `||`, a function) stays `fn:Eval`; ranges only on numeric
  keys, whole bounds on integer and bitmask keys; an index (`@0`), repeat (`@2*`) and wildcard
  (`@*`) key's own name, and their near misses; untyped text that starts like a number or a
  string and isn't one (`1e3`, `.5`, 19 digits, `+1`, `-x`, `'it's'`, the halves of `'a,b'`)
  is `malformed`; quoted strings keep `,`, `;`, spaces and brackets (also inside a gate's
  argument), a `'` inside a key name (`@O'Brien`) opens no string, and an unclosed quote or an
  empty item is malformed (the splitter is also tested directly, tabs included); per-type lists, one list for several types, and wrong counts; defaults
  (literal, array, `KeyRef`, string, per type, `[[]]`, predicates, malformed, `...`);
  `summarize` counts each item once; `MAX_GATES` is pinned as the literal 8, with whole items
  at 8 gates and 9; unsupported items keep their exact text and gates; SpecialCase literals
  and `*` are `not a range` while the same items in PossibleValues are values; a hand-built
  field at 16 KiB is read and one byte past it is one `malformed` item in each column; a
  non-ASCII letter (`é`) makes a name-typed item `not name`, an untyped item and a `@Key`
  default `malformed`; `true` and `false` read without a type are booleans; a single `&`
  joins no range; a predicate default whose function name is no identifier (`fn:a-b(1)`,
  `fn:(1)`), a gated call with such a name (the whole item, gates dropped) and a per-type
  default entry whose brackets don't enclose it all are `malformed`; the splitter takes 16
  nested brackets (`(` and `[` mixed) and refuses 17, `MAX_DEPTH` is pinned as the literal 16,
  brackets inside a string don't count, and through `interpret` a list's own `[` is one level
  (15 inside are read, 16 are one `malformed` item) (#636).
- `tools/arlington/src/samples.rs` unit tests (item 12), on invented objects: minimal and full
  at 1.3–1.6 (a key from 1.5, a key deprecated in 1.4, a `TRUE` key deprecated in 1.6, a
  conditionally required key); extension and `fn:Eval` forms skipped and counted, a `TRUE`
  extension key stopping the object, and `since_eval`'s misses; values from a name list, an
  exclusive integer range, an exclusive number range (0.1), a SpecialCase range, a shared list,
  a version-gated type and a quoted string; a key with no interpreted value left out, or
  stopping the object when `TRUE`; every boundary variant of one object, in order, and six of
  them value for value (a wrong type keeps the key's placement); array, stream, linked-array
  and name-tree shapes, an optional repeat with no value left out, an optional element with no
  value ending the full array, a required repeat after it stopping the object, a name key in an
  array counted, a direct stream under `fn:MustBeDirect()` not offered; depth at 2 and 1, a
  required cycle, the depth cap at 8 and 9, an unknown object; the node cap at exactly 3 and at
  2, and an optional value over it stopping the sample in a dictionary and an array; each gate
  at its boundary versions; `add` and `meets`.
- `tools/arlington/tests/model.rs`: `generate` succeeds for every one of the 613 vendored objects
  at 1.0, 1.4 and 2.0 at depth 0, 3 and 8, and the 2.0 depth-3 counts equal item 12's.
- `tools/arlington/tests/model.rs`: `summarize` on the vendored model equals item 11's table,
  read from this file between item 11's start and the next section, row for row in order,
  under the table's header.
- `src/main.rs` unit test: argument parsing into the typed command (`check`, `generate`,
  `pdfs` and `vendor` each carry only their own fields; including `--vendored`, `vendor
  --cache`, `pdfs`'s defaults, `--depth` 0 and 8, and refused combinations: `--depth` 9, -1,
  `+3`, empty or not a number, `--version 2.1`, either given twice or to another command).
- `tools/arlington/src/pdf.rs` unit tests (item 13): numbers (integers, reals, negative
  reals below 1, trailing zeros, a scale of 25 and `i64::MIN`); names (each delimiter, `#`,
  space, tab, DEL, UTF-8 bytes, the empty name) and NUL refused in a name and in a key;
  strings (each escaped byte, CR, LF, tab, NUL, DEL, 0xFF); a dictionary with an array, a
  nested indirect value, a stream inside it, an empty dictionary and array, numbered depth
  first; a top-level indirect stream; a duplicate key at the top and nested refused, the same
  key in two dictionaries written; nesting at exactly 64 and refused at 65 for arrays,
  dictionaries and indirect values (one more for a top-level indirect); both layouts and the
  `%PDF-2.0` header; the seed caps on hand-built layouts (64 objects kept, 65 left out; a
  4096-byte seed kept, 4097 left out), variants left out and an equal seed kept once; an
  index label's tab, LF and DEL written as spaces.
- `tools/arlington/tests/pdf.rs` (item 13): every sample of the vendored model at 2.0 with
  depth 3 (6811 files, 568 objects with a minimal and a full sample, at most 21 objects in a
  file, none failing) is written as a file whose xref table, read by hand, has the free head
  and one entry per object pointing at its `N 0 obj` before the table, with `startxref`,
  `/Size` and `/Root` right; jpdf-syntax (a dev-dependency) parses each file, resolves every
  object, and reads the sample back as the same tree (references followed, reals within
  1e-9, an empty stream with `/Length 0`); the catalog sample is object 1. The 670 seeds are
  distinct, named for their object and label, at most 4096 bytes, deterministic, and each
  wrapped by `from_fuzz_chunks` is byte for byte its sample's layout written by
  `classic_pdf` with no trailer extras, and parses with a `/Root` that resolves. On an invented model
  written by the test, `write_dir` writes each file as `pdf::file` does and the index row for
  row, and refuses an existing directory without touching it, a sample with a NUL key and an
  object name `../Doc` without creating anything; the CLI writes `--version 1.7 --depth 1`,
  exits 1 on an existing directory and 2 on a missing `--out` or `--depth 9`.
- `xtask/src/fuzz.rs` unit tests: the template targets get the Arlington set after their own
  seeds and no other target does; `arlington_seeds` equals `pdf::seeds` of the vendored model
  at 2.0, depth 3, and fails with `arlington seeds: …` outside a checkout.
- `xtask/tests/check_specs.rs`: `arlington <extra>` exits 2; `ci linux` outside the repo
  fails fast on the missing `tools/arlington/Cargo.toml`.
- `cargo xtask ci linux` runs `cargo xtask arlington` on the real vendored model on every PR,
  offline.
