# Proposal: scan every file of a dependency the compiler can read (#629)

Status: **applied**. The diff (`ops/proposals/dep-scan-every-file/policy.diff`, against main's
`policy.py` at 23225fd) went in with 8930a7f (PR #672, #649); its test moved to
`ops/protected-tests/dep-scan-every-file/test-dep-scan.py` as the manifest entry
`dep-scan-every-file` in the owner's signed commit for #677, 2026-12-05 (ADR 0014). Proposed for
#629 (sev:high, rule d; audit 0007 AC.101), 2026-11-29.

## Problem

`check_deps` enforces CONSTITUTION 8 (no `unsafe` anywhere in the dependency tree). It scans
each third-party package with `walk(pdir, (".rs",))`. That walk is built for the first-party
tree. It prunes every directory named in `SKIP_DIRS` (`target`, `.git`, `node_modules`,
`dist`, `build`, `DerivedData`, `.build`, `worktrees`) at any depth, plus `fuzz/corpus` and
`fuzz/artifacts`, and it yields only files whose name ends in `.rs`. rustc reads more than that:

- `mod build;` in `src/lib.rs` loads `src/build/mod.rs`. The walk prunes `src/build/`, and
  likewise `src/target/`, `src/dist/` and the rest.
- `include!("imp.in")` parses a file of any name as Rust, and `#[path = "imp.txt"] mod imp;`
  mounts one. The name can be built by a macro (`include!(concat!(..))`, or an attribute a
  macro assembles from its input, even another crate's macro), and the path can leave the
  package (`include!("../../other-1.0.0/x.txt")`, another package of the graph).
- On a case-insensitive file system (macOS, where `cargo xtask admit` and the macOS build
  run), `mod imp;` finds `src/IMP.RS`, whose name doesn't end in `.rs`.

So a crates.io author can hide an `unsafe` block from `check_deps`, and from `cargo xtask
admit`'s `unsafe` step, which imports `check_deps` (`xtask/src/admit.rs`, the snippet
constant). Main's walk also opens every `.rs` path it lists: a FIFO named `x.rs` hangs the
scan, and an unreadable `.rs` file crashes it with `PermissionError`. Both happen in the tests
below.

**Evidence.** This machine's cargo registry cache holds 592 packages (many crate versions). The
measurement scripts were scratch files and are not committed: the numbers below come from
running main's `check_deps` loop and the patched `scan_dep` over every package. Two packages
hide real `unsafe` code in non-`.rs` files that main never opens: `icu_normalizer_data` 2.0.0
and `icu_properties_data` 2.0.1. Their `src/lib.rs` does
`include!(concat!(core::env!("ICU4X_DATA_DIR"), "/mod.rs"))` or `include!("../data/mod.rs")`,
and those files include `data/*.rs.data`, which hold
`unsafe { zerovec::ZeroVec::from_bytes_unchecked(...) }`. Main passes both packages. With the
proposal, 339 packages are flagged instead of main's 334: those two, plus three false
positives (below). No package main flags passes. In 21 flagged packages the file count grows.
None of these crates is in the workspace: `cargo metadata` lists no registry package, so
`check_deps` scans nothing on main, and `policy.py --root . --deps` passes before and after
the change. The live paths are `cargo xtask admit` and the PR that adds the first dependency.

## The change

`check_deps` stops using `walk` and calls a new `scan_dep(pdir)` per package. The first-party
scans (`check_sources`, `check_packages`) keep `walk` and `SKIP_DIRS` unchanged.

1. **Walk everything.** `os.walk` over the package directory, with no directory pruned.
   Each entry is `lstat`ed. A symlink, or anything that is neither a directory nor a regular
   file, is never opened (so a FIFO can't hang the scan). The same goes for a file or
   directory that can't be read (`os.walk`'s `onerror`, an `OSError`). Each of these fails the
   package: `dependency <name> <version>: <path> can't be scanned (a symlink, not a regular
   file, or unreadable)`. The path's control characters are printed escaped (`\x0a`), since
   the message reaches the Actions log and the summary. The allowlist doesn't excuse this,
   since a symlink can point anywhere. The registry cache has no such entry.
2. **Every file is a candidate, whatever its name.** Files are read one at a time
   (`dep_file_hit`). A file counts when `strip_rust`'s code view holds `\bunsafe\b`, as for
   `.rs` files on main. There is no name rule, so `include!` targets, `#[path]` targets,
   macro-built names, files that another package's literal names from outside it, and
   `IMP.RS` are all covered, because every file of every package in the graph is scanned.
   A file whose name ends in `.rs` in any case is scanned exactly as main scans `.rs` files:
   decoded with replacement characters and universal newlines, as `read_text` decodes, and
   never skipped. So no `.rs` file main flags passes.
3. **Skipped: other files rustc surely can't read as Rust source.** Without this, any README
   that mentions the keyword in prose would fail its crate. A file not named `.rs` is skipped
   only when:
   - it isn't valid UTF-8 (rustc reads only UTF-8 source); or
   - `lexes_as_rust` finds a backtick with no comment or literal open at it, which rustc's
     lexer rejects. rustc lexes a backtick only inside comments and literals, and it never
     lexes a first line that starts with `#!` (after a byte order mark): it drops that line
     as a shebang. The test reads the raw text, not `strip_rust`'s view, which can misread
     (#554), and it fails closed. It ignores the backticks of a `#!` first line. It looks only
     at backticks before the first point where a literal or block comment could open: a `"`,
     a `/*`, or a `'` that can start a char literal. That is a `'` followed by a backslash or,
     one character later, by another `'`; any other `'` starts a lifetime or is an error, so
     "it's" opens nothing. Such a backtick counts only with no `//` before it on its line. A
     text that starts with `-` after rustc's whitespace (Pattern_White_Space), at its start
     (after a byte order mark) or after a `#!` first line, could open a frontmatter block
     (`---`, feature-gated today, E0658), so it is never skipped. The pass is linear: one regex search
     with no repetition, then `str.find` from backtick to backtick, reading each line's prefix
     once.
4. The allowlist check and the message are otherwise unchanged:
   `dependency <name> <version> contains \`unsafe\` (<n> files) and is not allowlisted`. Admit
   prints violations as detail lines, so it needs no change.

Cost: the cache scan takes 6.0 s (main: 4.4 s). Hostile shapes take under 0.6 s each: `#` and
1 MB of spaces, `include!(""` and 1 MB of spaces, 20,000 small files, a 14 MB text file, 5 MB
of backticks after `//` on one line, and 2 million `//` lines with a backtick. `strip_rust`'s
own slowness on hostile comment and string shapes is #554's, as on main.

**False positives (fail closed).** Three cached READMEs mention the keyword outside
backticks and have a `"` (HTML attributes, or a quoted word) before every backtick that could
count: `harfrust` 0.16.2, `rustls` 0.23.46 and `untrusted` 0.9.0. A crate that needs to pass
goes through `ops/judge/unsafe-allowlist.txt` (owner) or a later change to the test. No
miniz_oxide version is flagged (#565 plans that crate).

## Test plan

1. `python3.14 -I ops/proposals/dep-scan-every-file/test-dep-scan.py --policy ops/judge/policy.py --skip-time`
   before applying. It prints `44 failed`: every hiding form fails, the FIFO case hangs until
   its 20 s limit, and the unreadable-file case crashes main with a `PermissionError` traceback.
   The test copies the file under test into a temporary directory next to a test allowlist,
   and replaces `cargo metadata` with a fake that lists the fixture packages. No network,
   no cargo.
2. `git apply ops/proposals/dep-scan-every-file/policy.diff`, then the same command without
   `--skip-time`. It prints `0 failed` (69 checks):
   - **Controls (pass on main too):** a keyword in `src/lib.rs`; a README holding the keyword
     in backticks; the RustCrypto allowlist; a first-party package.
   - **Hiding forms:**
     - each `SKIP_DIRS` name and the two fuzz paths under `src/`, and a top-level `build/`;
     - `include!` of a literal `.in` file, a `#[path]` `.txt` file and a computed
       `include!(concat!)`;
     - a macro-assembled `#[$k = $v]`, and a README that another package's
       `#[$($t)*]` macro mounts;
     - `src/IMP.RS` (also after a `"//"` string that misleads `strip_rust`) and an NFD-named
       file;
     - a CRLF file reached through a line continuation;
     - a file in package b that package a includes from outside a;
     - a first line `#!` holding a backtick, in a `.rs` file, in an included file, after a
       byte order mark, and with no line break.
   - **Fail closed:**
     - prose without a backtick;
     - a backtick after a `"`, after a possible char literal (`'x'` and `'\n`), or inside one;
     - a backtick on a `//` line;
     - a backtick that main's `strip_rust` exposes after a `"//"` string;
     - backticks that come only after the first quote, or only after a `//` on their line;
     - a text that opens with `---` (a possible frontmatter block) after a blank line, after
       a byte order mark, after a `#!` line, and after U+200E;
     - `.rs` files, scanned as on main: one that isn't UTF-8, one whose backtick is code,
       `IMP.RS`, and one where a lone CR ends a `//` comment, as `read_text` reads it.
   - **Near misses (not flagged):**
     - the keyword only in a comment or a string of a `.txt` file;
     - a backtick after an apostrophe (`It's`);
     - a single `/`;
     - a later backtick on a line without `//`, or on the line after a `//` line;
     - a file not named `.rs` that isn't UTF-8;
     - a backtick in code on the line after a `#!` line, a `#!` that isn't at the start,
       and a `-` later in the file.
   - **Bad entries:** a symlinked file, a symlinked directory, a FIFO, an unreadable directory
     and an unreadable file. The unreadable cases are skipped as root. They give the exact
     messages, with the path inside the package, and a symlink whose name holds a newline is
     printed with `\x0a`.
   - **Exact message and count:** hits in `src/lib.rs`, `src/build/x.rs` and a plain-prose
     `x.txt`, but not in a backticked README, give `(3 files)`.
   - **Time:** the six hostile shapes above, each under 10 s.

   Each rule was checked by a hand mutant (32 of them). 29 fail the cases. One fails only
   the time cases: it never updates the previous backtick, so a long line is re-read for
   every backtick. Two are equivalent: one re-checks a line already known to hold `//`, and
   one starts the search after a shebang at its line break instead of past it.
3. `python3 ops/judge/policy.py --root . --deps` on main passes before and after (no registry
   package). Run `ops/judge/selftest.py` as usual. It doesn't call `check_deps`, and the diff
   changes no other function.

## What it can't see

- **Tokens built at compile time.** A build script can write code into `OUT_DIR` for an
  `include!` to read, and a proc-macro can emit the keyword from pieces. Neither is text in
  any package file. AUTOMATION.md §6.4 requires an imported audit for every build script and
  proc-macro (`cargo xtask admit`'s `build-time` step checks it), and that audit is the gate
  here, not the scan.
- **Lexer changes.** The skip rule depends on what rustc's lexer accepts today. If a
  toolchain update stabilizes frontmatter or adds another token that can hold a backtick,
  the rule must change with it. No check enforces this: the session that updates
  `rust-toolchain.toml` should re-read the Rust Reference's Tokens chapter against
  `lexes_as_rust`.
- **Files outside every package of the graph.** `include!("/abs/path")`, or a relative path
  into a directory that isn't one of the graph's packages, such as another crate unpacked in
  the same registry cache from an older lockfile. A fresh judge runner unpacks only the
  graph's packages.
- **`strip_rust`'s own misreads (#554).** Whether a file holds the keyword is still decided
  on `strip_rust`'s view, so the hiding forms of #554 (a string holding `//` blanks the code
  after it) pass this proposal too, until the one-pass lexer in
  `ops/proposals/rust-lexer-strip.md` (#646) is applied. The skip rule of step 3 doesn't use
  that view.
- **First-party code keeps `SKIP_DIRS`.** A first-party `src/build/mod.rs` isn't scanned by
  `check_sources`. There, `#![forbid(unsafe_code)]` at every crate root (`check_packages`)
  makes rustc reject the keyword, and the guard checks every write. The remaining gap is
  rustc's external-macro lint gap, which #554's proposal describes.

## Interactions

- **`ops/proposals/rust-lexer-strip.md` (#646, not applied):** both diffs change
  `check_deps`. If the lexer goes first, re-cut this diff on top of it. `dep_file_hit` then
  tests `any(_UNSAFE.search(v) for v in rust_views(text))` instead of `strip_rust`, on text
  decoded the way `read_rust` reads it (`newline=""`). If this proposal goes first, the lexer's
  `check_deps` hunk no longer applies: its `walk(pdir, (".rs",))` loop is gone, and
  `rust_views` replaces `strip_rust` in `dep_file_hit` instead.
- **`ops/proposals/allocator-exception.md` (#512, not applied):** its copy of `policy.py`
  doesn't change `check_deps` or `walk`. A later re-cut of either diff keeps the other's
  hunks.
- **`specs/tooling/admit.md`:** this PR's change to the spec describes main's scan, and names
  this proposal as the fix. When the owner applies it, the session that sees the merge updates
  the `unsafe` step's text to the new walk in a normal PR.

## Apply

1. In one signed commit, `git apply ops/proposals/dep-scan-every-file/policy.diff`, then run
   the test plan.
2. Close the owner's issue for this proposal with the commit. The proposal's directory keeps
   the `.md`, the `.diff` and the test. Once ADR 0014's protected-test runner exists,
   `test-dep-scan.py` moves into `ops/protected-tests/` (P5).

## Risk if not applied

The first third-party crate admitted (M2's image decoders, say) is scanned by a walk that
skips its `build/` and `target/` directories and every file it `include!`s. The two icu data
crates in the cache show that real crates put `unsafe` code in included non-`.rs` files. A
hostile or careless crate passes CONSTITUTION 8's only automatic check, and `cargo xtask
admit` reports `ok` for it.
