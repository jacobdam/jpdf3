# Arlington PDF Model ingestion (`tools/arlington`, `cargo xtask arlington`)

Area: tooling
ISO 32000-2 clauses: the whole object model as encoded by Arlington (§7.3 object types, §7.5.2 versions, and the dictionary tables of §7–§14); none for the tooling itself
Journeys: none (development tool; PLAN §6.1 "spec-driven: generate valid + boundary objects from the Arlington PDF Model", issue #20)
Status: implemented (tables; vendored data since #60; typed value columns since #61); the valid/boundary object generator is #591, its PDF bytes and fuzz seeds #592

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
      normal,build -i jpdf-arlington`), no package under `crates/` or `bindings/` depends on
      `jpdf-arlington`, directly or transitively, on any target or feature; a positive control
      requires `xtask` (a known dependent) to appear with the same path prefix;
    - scanned: every file under each `crates/*` directory except its own top-level `tests`
      and `target` directories (so `build.rs`, `benches/`, data directories and a `src/tests/`
      module count), and every file under `bindings/`, `apps/web` and `apps/macos` outside
      `tests`, `Tests`, `JPDFUITests`, `e2e`, `scripts`, `node_modules`, `dist` and `target`
      directories (at any depth) and the Playwright output directories `apps/web/test-results`
      and `apps/web/playwright-report` (at exactly those paths: `apps/web/src/test-results/`
      is scanned). Each root except `bindings/` must exist (only NotFound counts as absent
      for `bindings/`; any other metadata error is a finding), and every root (and `apps` above two of them) must be a real directory, not a
      file or a symlink (#115 item 1);
    - no scanned file contains "arlington" in any case or has the git blob id of a vendored
      TSV (a renamed copy); the scan follows no symlink and reports every symlink or other
      non-regular entry it meets, and every directory or file it can't read. Files are opened
      non-blocking (where `OPEN_FLAGS` is set, specs/tooling/fsio.md; the scan assumes a stable
      checkout: a file swapped for a symlink after the walk is followed), the opened handle
      must be a regular file, and a
      file over 64 MiB is a finding, read no further than one byte past the cap.
    - compiled (#225, `tools/arlington/tests/shipped_reads.rs`): `cargo check --offline
      --locked --message-format=json` of every workspace package under `crates/` or
      `bindings/` at any depth (from `cargo metadata --no-deps`; a positive control requires
      every `crates/*` and `bindings/*` directory with a `Cargo.toml` among them), into its
      own target directory under `CARGO_TARGET_TMPDIR`, in six configurations: the dev and
      the release profile, each with `--all-features`, the default features and
      `--no-default-features`; each configuration runs once for all the packages together
      and once for each package alone (cargo unifies a package's features over its
      dependents, so a package built on its own can compile code the joint build doesn't). For every unit cargo reports (the shipped packages and every
      package they depend on, lib and bin targets), the dep-info file rustc wrote next to its
      artifact lists each file the compiler read: modules, `#[path]` modules,
      `include_str!`/`include_bytes!` and `#[doc = include_str!(…)]`, however the path was
      built (`concat!`, `env!("CARGO_MANIFEST_DIR")`). Each input, resolved against the
      workspace root and canonicalized (a symlink counts where it points), must lie inside
      that unit's own package directory, by path components. Findings, too: an input that
      doesn't resolve; a dep-info file that doesn't list the unit's crate root (an empty or
      stale one); a build script (its compile or its run) or a proc-macro anywhere in the
      graph, since what they read when they run is in no dep-info; a dep-info file that is
      missing, not a regular file (opened non-blocking where `OPEN_FLAGS` is set, so a FIFO
      doesn't wait for a writer; cargo itself still reads its cached dep-info files, so a FIFO
      planted in the test's target directory can hang `cargo check` before this read; that
      directory belongs to cargo, and such a FIFO in any cargo target directory hangs any
      cargo build),
      unreadable, over 16 MiB (read no further than one byte past it), not UTF-8, or not in plain `target: inputs` lines (inputs split at ASCII spaces
      only; a `\` escape or a line with no target `:` fails closed). A failing `cargo check`
      fails the test. Positive controls require every shipped package to have a unit that
      read a file in its directory, and jpdf-engine's lib unit to list its `src/lib.rs`.
    So dev-dependencies are usable only from `tests/` integration tests, not from
    `#[cfg(test)]` modules in `src/`, and engine sources can't mention Arlington even in
    comments. Not seen: an edited or embedded copy of a TSV in any unit's package directory
    (only whole files are compared, and a copy in a unit's own directory is an allowed
    input), and a whole copy in the directory of a dependency outside the scanned trees,
    such as a `tools/` crate (the word and blob scan doesn't walk `tools/`; a whole copy
    under `crates/` is flagged by its blob id); code that none of the checked builds compiles (another target
    than the host, another feature combination such as one a package's dependents outside
    the shipped set would enable, another profile setting, `cfg(test)`;
    `cargo check` compiles the lib and bin targets for the host); a hard link (it has no
    target to resolve); and what the linker reads (`check` doesn't link). The first
    registry dependency with a build script or proc-macro fails the check until it is
    extended for it. Changing the rule itself needs the owner.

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
    since it starts like a number (none at the pin; #596).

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
- Usage (unknown command/flag, missing value, more than one of `--vendored`/`--tsv`/`--cache`,
  `generate` or `vendor` without `--out`, `--tsv` or `--vendored` given to `vendor`, `--out`
  given to `check`, a flag given twice): the problem and the usage line, exit 2. `cargo xtask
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
same 8 gates, and a decimal over 18 digits is unsupported, so every mantissa fits in `i64`. No panics: no `unwrap`,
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
1 s. Generation writes about 2.4 MB; the `rustc --emit=metadata` check takes a few seconds.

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
  the item 10 scan on a fixture tree: clean, then each of a symlinked file in a crate's
  `src/`, a symlinked crate directory, a renamed TSV copy in a crate's `data/` and in
  `apps/web`, the word in `benches/` and in a `src/tests/` module, an unreadable (mode 000)
  directory and file (skipped as root), a regular file in place of `crates`, `apps`, `apps/web`, `apps/macos` or `bindings`, a symlink
  to a clean directory in place of each of them, the word under
  `apps/web/src/test-results` and `apps/web/src/playwright-report`, and the per-file cap one byte below the largest file gives exactly its one finding
  (at that file's size: none), and an endless source read through the cap stops with the cap
  error after exactly cap + 1 bytes (`scan_reads_stop_one_byte_past_the_cap`, which also pins the 64 MiB value), while the same word,
  copy and link inside skipped directories give none; files below the app roots
  (`apps/web/src`, `apps/macos/JPDF`) are scanned; a missing `apps/macos` is a finding. On the
  real tree, `apps/web/src/main.tsx` and `apps/macos/JPDF/StartView.swift` must be scanned.
- `tools/arlington/tests/shipped_reads.rs` (item 10, compiled): the real shipped packages
  read only their own files; on a fixture workspace, the package's own data through a
  `concat!` path is clean and listed by one lib unit per configuration, while each of
  `include_str!(concat!(…))`, `include_bytes!`, `#[doc = include_str!(…)]` and an
  `env!("CARGO_MANIFEST_DIR")` path to a file outside the package, a read under a `cfg` that
  exactly one of the six configurations compiles (one case per configuration), a dependency's
  read that only its own default build compiles (a default feature on, and a feature its
  dependent always enables off), a `#[path]`
  module outside it, a symlink inside it to a file outside it, a bin target's read and an
  ordinary path dependency's read gives exactly one finding; a build script gives two
  (compile, run) and a proc-macro dependency one; a compile error is an error; per unit, a
  missing, non-UTF-8, empty or root-less dep-info file, a FIFO in its place (where
  `OPEN_FLAGS` is set), an input that
  doesn't resolve and a package directory that doesn't resolve each give one finding;
  dep-info parsing refuses a `\` escape, a line without a target and `target:input`, and
  keeps a name with U+00A0 whole; the dep-info file is found next to each artifact kind
  (`lib…rmeta`, `liblib…rlib`, `lib…dylib`, a bare executable, an executable named `lib…`)
  and its absence is an error; a dep-info file of exactly 16 MiB is read while one byte more
  is refused, an endless source is read exactly cap + 1 bytes, and the cap is pinned at
  16 MiB; the member control passes nested members (`bindings/native/demo`) and names each
  `crates/*` or `bindings/*` manifest directory that isn't one.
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
  field at 16 KiB is read and one byte past it is one `malformed` item in each column.
- `tools/arlington/tests/model.rs`: `summarize` on the vendored model equals item 11's table,
  read from this file between item 11's start and the next section, row for row in order,
  under the table's header.
- `src/main.rs` unit test: argument parsing into the typed command (`check`, `generate`
  and `vendor` each carry only their own fields; including `--vendored`, `vendor --cache`,
  and refused combinations).
- `xtask/tests/check_specs.rs`: `arlington <extra>` exits 2; `ci linux` outside the repo
  fails fast on the missing `tools/arlington/Cargo.toml`.
- `cargo xtask ci linux` runs `cargo xtask arlington` on the real vendored model on every PR,
  offline.
