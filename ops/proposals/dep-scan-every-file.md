# Proposal: scan every file of a dependency the compiler can read (#629)

Status: proposed for #629 (sev:high, rule d; audit 0007 AC.101), 2026-11-29. It changes
`ops/judge/policy.py`, which is protected (CONSTITUTION 12), so the owner applies it with a
signed commit. The exact diff is `ops/proposals/dep-scan-every-file/policy.diff`, against
main's `policy.py` at 23225fd. The tests are in
`ops/proposals/dep-scan-every-file/test-dep-scan.py`.

## Problem

`check_deps` enforces CONSTITUTION 8 (no `unsafe` anywhere in the dependency tree). It scans
each third-party package with `walk(pdir, (".rs",))`. That walk is built for the first-party
tree. It prunes every directory named in `SKIP_DIRS` (`target`, `.git`, `node_modules`,
`dist`, `build`, `DerivedData`, `.build`, `worktrees`) at any depth, plus `fuzz/corpus` and
`fuzz/artifacts`, and it yields only files ending in `.rs`. rustc reads more than that:

- `mod build;` in `src/lib.rs` loads `src/build/mod.rs` (or `src/build.rs`). The walk prunes
  `src/build/`, and likewise `src/target/`, `src/dist/` and the rest.
- `include!("imp.in")` parses a file of any name as Rust, and `#[path = "imp.txt"] mod imp;`
  (or `#[cfg_attr(..., path = ...)]`) mounts one. The walk never opens them.

So a crates.io author can hide an `unsafe` block from `check_deps`, and from `cargo xtask
admit`'s `unsafe` step, which imports `check_deps` (`xtask/src/admit.rs`, the snippet
constant). Main's walk also opens every `.rs` path it lists: a FIFO named `x.rs` hangs the
scan, and an unreadable `.rs` file crashes it with `PermissionError`. Both happen in the tests
below.

**Evidence.** This machine's cargo registry cache holds 592 packages (many crate versions). The
measurement scripts were scratch files and are not committed: the numbers below come from
running main's `check_deps` loop and the patched `scan_package` over every package. No package
uses a pruned directory for code today, so pruning changes nothing there. Two packages hide real
`unsafe` code in non-`.rs` files that main never opens: `icu_normalizer_data` 2.0.0 and
`icu_properties_data` 2.0.1. Their `src/lib.rs` does
`include!(concat!(core::env!("ICU4X_DATA_DIR"), "/mod.rs"))` or `include!("../data/mod.rs")`.
Those files include `data/*.rs.data`, which hold `unsafe { zerovec::ZeroVec::from_bytes_unchecked(...) }`.
Main's scan passes both packages. With the proposal they are flagged, and **nothing else
changes in the cache**: the other 334 flagged packages stay flagged, no package that passed
before fails now, and no package forwards (below). None of these crates is in the workspace:
`cargo metadata` lists no registry package, so `check_deps` scans nothing on main, and
`policy.py --root . --deps` passes before and after the change. The live paths are `cargo xtask
admit` and the PR that adds the first dependency.

## The change

`check_deps` stops using `walk` and calls a new `scan_package(pdir)` per package. The
first-party scans (`check_sources`, `check_packages`) keep `walk` and `SKIP_DIRS`
unchanged.

1. **Walk everything.** `os.walk` over the package directory, with no directory pruned.
   Each entry is `lstat`ed. A symlink or anything that is neither a directory nor a regular
   file is never opened (so a FIFO can't hang the scan). The same goes for a file or directory
   that can't be read (`os.walk`'s `onerror`, an `OSError` on read). Each of these fails the
   package: `dependency <name> <version>: <path> can't be scanned (a symlink, not a regular
   file, or unreadable)`. The allowlist doesn't excuse this, since a symlink can point anywhere.
   The registry cache has none.
2. **Every `.rs` file** is scanned as before: `strip_rust`, then `\bunsafe\b`.
3. **Files read as Rust.** A file can make rustc read a non-`.rs` file in only two ways: an
   `include!` or a path attribute in its own code (`mod x;` reads only `x.rs` or `x/mod.rs`,
   which step 2 covers). `file_reads(code)` makes one linear pass over a file's code view
   (comments and literals blanked by `strip_rust`), tracking brackets and attributes. It
   returns three facts:
   - **reads:** the code holds the word `include` or a `path =` inside an attribute.
   - **computed:** some `include` isn't `include!("…")` with one literal (any bracket kind), or
     some attribute `path =` isn't followed by one literal. Examples are `concat!`, a macro
     call, a `$` metavariable, a rename such as `use core::include as inc`, or a method such as
     `.include(dir)`. Then the target can't be named from the text.
   - **forwards:** a computed `include!` argument holds a `$`, an attribute `path =` is followed
     by `$`, or `include` is renamed (`include as` / `as include`). Then another package's code
     can read its own files through this package's macro, and that package's text needn't
     contain `include` at all.

   A non-`.rs` file is read as Rust when its **file name** occurs in the raw text, or the
   escape-decoded raw text, of a file read as Rust whose `reads` holds. Decoding handles
   `\x`, `\u{…}`, the one-letter escapes and line continuations, so
   `include!("im\x70.in")` still names `imp.in`. This repeats until no new file is named,
   because an included file can include another. If any file read as Rust is computed, every
   file of the package is read as Rust.
4. **Forwarding is graph-wide.** If any package in the graph forwards, every other
   package's remaining files that hold the keyword count too, and the message names the
   forwarders: `(<n> files; macros of <names> can read any of its files)`. In the cache, no
   package forwards.
5. The allowlist check and the message format are otherwise unchanged:
   `dependency <name> <version> contains \`unsafe\` (<n> files) and is not allowlisted`. Admit
   prints violations as detail lines, so it needs no change.

Cost: the cache scan takes 14.7 s (main: 4.4 s), since every file is now read once. The token
pass has no backtracking pattern. Hostile shapes (200,000 open attributes, 100,000 nested
`include!(`, 300,000 nested brackets, half a million `$`) take under 0.2 s each.

## Test plan

1. `python3.14 -I ops/proposals/dep-scan-every-file/test-dep-scan.py --policy ops/judge/policy.py --skip-time`
   before applying. It prints `37 failed`: every hiding form fails, the FIFO case hangs until
   its 20 s limit, and the unreadable-file case crashes main with a `PermissionError` traceback.
   The test copies the file under test into a temporary directory next to a test allowlist,
   and replaces `cargo metadata` with a fake that lists the fixture packages. No network,
   no cargo.
2. `git apply ops/proposals/dep-scan-every-file/policy.diff`, then the same command without
   `--skip-time`. It prints `0 failed` (57 checks):
   - **Controls (pass on main too):** a keyword in `src/lib.rs`; clean code with keyword
     prose in an unnamed README; the RustCrypto allowlist; a first-party package.
   - **Hiding forms:** each `SKIP_DIRS` name and the two fuzz paths under `src/`, and a
     top-level `build/`. Then `include!` of a literal `.in` file, `#[path]` and `cfg_attr`
     paths, a name through `\x`, `\u{}` and a line continuation, and a raw-string name. Then
     a computed `include!(concat!)`, with `include` and `!` split by a comment, square
     brackets, a rename in the package, and a computed `cfg_attr` path after a `]` in a
     string. Then a chain (an included file includes another) and a computed include inside an
     included file.
   - **Forwarding:** `include!($p)`, a `$p` nested in `include!(concat!(env!(..), $p))`, a
     renamed re-export, `#[path = $p]`, an unclosed argument holding `$`, and a forwarding
     macro inside a file a computed include reads. Each makes package b's README (named
     only through `concat!`) count, with the exact forwarding message.
   - **Near misses:**
     - a macro with a literal `include!`, or a `$` after the argument, forwards nothing;
     - `.include(dir)` computes (its package's README counts) but doesn't forward;
     - `let path = x`, also after a closed attribute, is no attribute;
     - a literal `#[path]` with an unnamed README;
     - a named file with the keyword only in a comment;
     - `include_str!` naming the README, which reads nothing;
     - a name in a file that includes nothing, and a chain that stops at such a file.
   - **Bad files:** a symlinked file, a symlinked directory, a FIFO, an unreadable directory
     and an unreadable file. The unreadable cases are skipped as root. Each one gives the
     exact message with the path inside the package.
   - **Exact message and count:** two hits, one of them under `src/build/`, give `(2 files)`.
   - **Time:** six hostile shapes, each under 10 s.

   Each rule was checked by a hand mutant (29 of them: drop the directory entries, accept
   symlinks, skip the chain, skip the escape decoding, ignore `computed`, `reads` or
   `forwards`, never leave an attribute, never mark the argument bracket, and so on). The
   tests kill every one.
3. `python3 ops/judge/policy.py --root . --deps` on main passes before and after (no registry
   package). Run `ops/judge/selftest.py` as usual. It doesn't call `check_deps`, and the diff
   changes no other function.

## What it can't see

- **Tokens built at compile time.** A build script can write code into `OUT_DIR`, which an
  `include!(concat!(env!("OUT_DIR"), …))` reads. That `include!` is computed, so every file in
  the package is scanned, but the generated file isn't in the package. A proc-macro can emit
  the keyword from pieces, or emit an `include!` with a literal it built. Neither is text in
  any file. AUTOMATION.md §6.4 requires an imported audit for every build script and
  proc-macro (`cargo xtask admit`'s `build-time` step checks it), and that audit is the gate
  here, not the scan.
- **`strip_rust`'s own misreads (#554).** A string holding `//` blanks the rest of its line, so an
  `include!` after it on the same line is never seen. Then its target isn't named, and the
  package isn't computed. The one-pass lexer in `ops/proposals/rust-lexer-strip.md` (#646)
  closes this. Until it is applied, that hiding form passes this proposal too.
- **Names matched anywhere.** A file name is matched as a substring anywhere in a file that
  reads, comments and strings included. That over-approximates (more files scanned, which
  fails closed). A very short name (`a`) matches almost every such file.
- **First-party code keeps `SKIP_DIRS`.** A first-party `src/build/mod.rs` isn't scanned by
  `check_sources`. There, `#![forbid(unsafe_code)]` at every crate root (`check_packages`)
  makes rustc reject the keyword, and the guard checks every write. The remaining gap is
  rustc's external-macro lint gap, which #554's proposal describes.

## Interactions

- **`ops/proposals/rust-lexer-strip.md` (#646, not applied):** both diffs change
  `check_deps`. If the lexer goes first, re-cut this diff on top of it: `scan_package`'s two
  `strip_rust(text)` calls become `rust_views(text)`. A file counts as holding `unsafe`, and
  `file_reads` runs, on each view (any view that reads, computes or forwards counts). Files
  are then read with `newline=""`, as `read_rust` does. If this proposal goes first, the
  lexer's `check_deps` hunk no longer applies: its `walk(pdir, (".rs",))` loop is gone, and
  `rust_views` replaces `strip_rust` in `scan_package` instead.
- **`ops/proposals/allocator-exception.md` (#512, not applied):** its copy of `policy.py`
  doesn't change `check_deps` or `walk`. A later re-cut of either diff keeps the other's
  hunks.
- **`specs/tooling/admit.md`:** this PR's change to the spec describes main's scan, and names
  this proposal as the fix. When the owner applies it, the session that sees the merge updates
  the `unsafe` step's text to the new walk in a normal PR.

## Apply

1. In one signed commit, `git apply ops/proposals/dep-scan-every-file/policy.diff`, then run
   the test plan.
2. Close #629 with the commit. The proposal's directory keeps the `.md`, the `.diff` and the
   test. Once ADR 0014's protected-test runner exists, `test-dep-scan.py` moves into
   `ops/protected-tests/` (P5).

## Risk if not applied

The first third-party crate admitted (M2's image decoders, say) is scanned by a walk that
skips its `build/` and `target/` directories and every file it `include!`s. The two icu data
crates in the cache show that real crates put `unsafe` code in included non-`.rs` files. A
hostile or careless crate passes CONSTITUTION 8's only automatic check, and `cargo xtask
admit` reports `ok` for it.
