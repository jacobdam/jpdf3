# `cargo xtask mem-lint`: the allocation gate of ADR 0017 §3

Area: tooling
ISO 32000-2 clauses: none (project tooling)
Journeys: none
Status: implemented

## Behavior
P8's second clause (docs/PRINCIPLES.md: in the non-test code of the engine crates and of
`tools/jpdf-cli`, every allocation whose size is a runtime value goes through `jpdf-mem`) is
enforced by a lint, not by reading (ADR 0017 §3 and Enforcement 2, task 6, #515). `cargo xtask
mem-lint` runs clippy's `disallowed_methods` over that code with a list of std methods that
allocate a runtime-sized or growing buffer, and fails on any call. `cargo xtask ci linux` runs it
as its `mem-lint` step (specs/tooling/ci-linux.md), so the judge's `project-linux` job gates every
PR on it without a protected change.

1. **Packages.** `cargo metadata --format-version 1 --no-deps --locked` of the workspace at the
   repository root (canonicalized; cargo runs there), read with `jpdf_testgen::json`. Gated: every
   package whose `manifest_path` is under `<repo>/crates/` (compared by path components, so
   `crates-extra/` is not under it), except `jpdf-mem` (the charging path itself) and
   `jpdf-alloc` (the allocator), by package name; and the package whose `manifest_path` is
   exactly `<repo>/tools/jpdf-cli/Cargo.toml`, which must be there (otherwise an error). A new
   crate under `crates/` is gated without a change here. On main today that is 18 packages: the
   17 crates and `jpdf-cli`. Other tools (`tools/bench`, `xtask`, …) are not product code that
   holds the engine and are left out (ADR 0017 §3). `bindings/` is not in the workspace yet; a
   binding that holds the engine joins the gate when it is added (ADR 0017, Requirements on
   future callers).
2. **Command:** `$CARGO` (else `cargo`) run as `cargo clippy --locked --keep-going
   --message-format=json -p <package>… --lib --bins --no-deps -- -F clippy::disallowed_methods`
   (`mem_lint::clippy_args`, whose test pins the whole list), with `CLIPPY_CONF_DIR` set to the
   absolute path of `xtask/mem-lint/`, so clippy reads that directory's `clippy.toml` and not the
   workspace's protected root `clippy.toml` (which the gate doesn't touch, nor the workspace's
   own clippy run). The flags:
   - `--lib --bins`: only library and binary targets, so no `#[cfg(test)]` code, test, bench or
     example is compiled; `jpdf-cli` has no library target and `--lib` alone would skip it.
   - default features: `jpdf-traits`' `conformance` module (test support, behind
     `#[cfg(any(test, feature = "conformance"))]` since task 5) is not compiled.
   - `--no-deps`: the exempt crates are not linted through the gated crates that depend on them.
   - `-F` (forbid), not `-D`: an `#[allow(clippy::disallowed_methods)]` or `#[expect(…)]` in the
     code is a compile error (E0453), so no code can switch the gate off (CONSTITUTION 5).
   - `--keep-going`: every package whose own dependencies passed is linted in the one run. A
     package that depends on a failing one is not checked in that run (cargo can't build it);
     the gate still fails, and the next run shows what is left.
3. **The list** (`xtask/mem-lint/clippy.toml`, 73 paths, resolved by clippy, so a renamed import
   or a re-export doesn't bypass it, PR #151): the sized constructors (`with_capacity`, and
   `with_capacity_and_hasher` for the hash maps and sets), `vec![x; n]` (`std::vec::from_elem`),
   the reserve and resize methods, the growth and split methods of `Vec`, `VecDeque` and
   `String` (`push`, `push_back`, `push_front`, `push_str`, `insert`, `insert_str`,
   `extend_from_slice`, `extend_from_within`, `append`, `splice`, `replace_range`,
   `split_off`), every way to add an entry to the hash and B-tree maps and
   sets (`insert`, `replace`, `entry`, `append`), the slice and `str` copies and repeats
   (`to_vec`, `repeat`, `concat`, `join`), `Iterator::collect` (any target: the target type isn't
   part of the path), `FromIterator::from_iter`, `Iterator::unzip` and `Iterator::partition`,
   `Box::new`, `Box::pin`, `Arc::new`, `Rc::new`, the `new_uninit_slice` of `Box`, `Arc` and
   `Rc`, `format!` (`std::fmt::format`), `ToString::to_string`, and `Read::read_to_end`,
   `Read::read_to_string`, `BufRead::read_until`, `BufRead::read_line`, `fs::read` and
   `fs::read_to_string` (the #141 path). A call inside a first-party `macro_rules!` expansion
   is linted where the macro is expanded (checked by hand on 2026-12-10: a macro that calls
   `push` is rejected), as are the std macros `vec!` and `format!` (the fixture).
4. **Reading the result** (`mem_lint::parse_messages`): each stdout line is cargo JSON. A
   `compiler-message` whose code is `clippy::disallowed_methods` is a finding (its package, from
   the package id; its target kind; the denied path, from the message's first backquoted text;
   its rendered text). Any other `compiler-message` of level `error` (E0453, a compile error, a
   configuration clippy refuses) is an error, and so is a line that isn't JSON. Warnings,
   artifacts and the build summary are ignored. The command prints each finding's and error's
   rendered text to stderr, then `xtask: mem-lint: ok (<n> packages)` or the failure line.
5. **What it can't list** (ADR 0017 §3): allocating methods of traits mostly used without
   allocating. `disallowed_methods` resolves `v.clone()` to `Clone::clone`, so `Clone::clone`,
   `ToOwned::to_owned`, `From::from` and `Into::into` into a `Vec` or `String` (`Vec::from(s)`,
   `s.into()`), and `Extend::extend` stay allowed; a copy of input-sized data through them is a
   P8 reviewer check, the checkpoint in the surrounding loop bounds how far it goes past the soft
   cap, and the limits harness measures what is left (ADR 0017 §4). Also outside the list: std
   methods that allocate but aren't on it (`str::replace`, `to_lowercase`, `BinaryHeap::push`,
   `String::from_utf8_lossy` and others), checked against std's `alloc` API when the toolchain is
   updated (audit sessions), and code behind a non-default feature or a `cfg` the Linux build
   doesn't take. The fallible std methods `jpdf-mem` itself uses (`try_reserve`,
   `try_reserve_exact`) are not on it.

The one call on main the gate rejected when it landed was `slice::to_vec` in
`crates/jpdf-backends/src/crypto.rs`'s digest; the digest buffer is now charged through
`jpdf_mem::try_filled` when the hash state is made (specs/core/backend-crypto.md, Limits).

## Persistence
None: the gate writes only clippy's build output under the target directory.

## Undo
Not applicable.

## Errors
Exit 0 only when cargo succeeded with no finding and no error. Exit 1 (`Failed`) otherwise:
- `mem-lint: <n> disallowed call(s); allocate through jpdf-mem (ADR 0017 §2)` for any finding;
- `mem-lint: cargo clippy failed (<n> error(s))` for errors with no finding, or a failed run with
  neither;
- `mem-lint: xtask/mem-lint: <os error>`, `mem-lint: xtask/mem-lint/clippy.toml: missing`, `…: not
  a regular file`, `…: not UTF-8` or `…: no disallowed-methods entry`, checked before cargo runs:
  with no configuration clippy would deny nothing and pass;
- `mem-lint: no package at tools/jpdf-cli/Cargo.toml`, `mem-lint: cargo metadata failed (…)` or a
  metadata parse error.
No case is an infrastructure failure (75). `cargo xtask mem-lint` with an extra argument is a
usage error (exit 2).

## Limits
No new limit. The configuration is read through `bounded::read_regular` (1 MiB, a regular file);
cargo's stdout is held in memory (the repository's own build output, a few hundred lines). No
loop but over those lines and the metadata's packages.

## Security
Inputs are the repository's own sources and the cargo and clippy output; nothing comes from the
network beyond the locked dependencies cargo already fetched. The gate writes no file of its own
and touches no protected path (CONSTITUTION 12). Self-check:
- Arithmetic: none.
- What broken implementation still passes?
  - A gate that drops `--bins` fails the fixture test (no `bin` findings); one that drops `--lib`
    or a package fails it too (the lib key missing). One that drops `-F` or uses `-D` fails
    `an_allow_fails_and_clean_code_passes` (the `allow` and `expect` cases would pass). One that
    drops `CLIPPY_CONF_DIR` finds nothing in the fixture. One that maps a finding or an error to
    `Ok` fails `outcomes`; one that skips the configuration check fails
    `the_configuration_must_be_there_and_list_something`.
  - A configuration entry clippy can't resolve (a typo, a path a toolchain update moved) is not
    reported by clippy: the fixture test fails, since each listed path must be rejected exactly
    once in each target. A fixture call that names a path with no entry is a finding the test
    doesn't expect, and fails it too.
  - Still passing: the trait methods and unlisted std methods of Behavior 5; a gated crate
    whose code a `cfg` hides from the default Linux build; and `jpdf-cli`'s or the engine's
    allocations that std makes inside an allowed call. Those are P8's reviewer check and the
    limits harness's measurement.
- Filters, gates, parsers, rules:
  - Package filter: should-reject and near-miss cases in
    `gated_takes_crates_and_the_cli_and_leaves_the_rest` (a crate under `crates/`, a name next
    to an exempt one `jpdf-mem-extra`, `crates-extra/`, a manifest under `tools/jpdf-cli/sub/`,
    `tools/bench`, `xtask`); a missing CLI, the CLI under another root, malformed metadata and a
    package without a name each fail (`gated_needs_the_cli_and_well_formed_metadata`);
    `gated_on_this_workspace` compares the real workspace's set with the directories under
    `crates/`.
  - Message parser: one case per line shape cargo prints (a finding, an E0453 error, a warning,
    an error with no rendered text, an artifact, the build summary, a blank line and a non-JSON
    line); the package id's three forms.
  - A run where nothing was checked: a missing or empty configuration fails before cargo; a run
    with no gated package can't happen (the CLI is required). The fixture test is the real
    command on real clippy output, so it pins the flags actually run.
- ADR 0026 task 1 (#833, not applied) makes `ops/judge/policy.py` report, as an early message,
  a clippy configuration file other than the root `clippy.toml`; `xtask/mem-lint/clippy.toml`
  is one. It lowers no denied lint (it only adds `disallowed-methods`, read only through this
  gate's `CLIPPY_CONF_DIR`), and #833's proposal has to leave it out of that report or name it.
- What the tests can't see: that `ci linux` calls the real adapter (reviewer, P4; the
  integration test `ci_linux_runs_the_check_after_writing_e2e` pins its line), and that the CI
  image has clippy (rust-toolchain.toml lists the component; the PR's `project-linux` log shows
  the step).

## Accessibility
Not applicable (a command-line tool).

## Platforms
The same on Linux and macOS; CI runs it on Linux through `ci linux`. The gate lints the host's
`cfg`, so Linux-only or macOS-only code is linted where it compiles.

## Performance
A clippy check build of the gated packages (they have almost no third-party dependencies):
about 0.7 s of cargo on a warm target directory, and about 6 s for the whole `cargo xtask
mem-lint` from an empty one, xtask's own build included (Mac mini, 2026-12-10).

## Tests
`xtask/src/mem_lint/tests.rs`: `clippy_args_are_the_whole_command`;
`gated_takes_crates_and_the_cli_and_leaves_the_rest`;
`gated_needs_the_cli_and_well_formed_metadata`; `gated_on_this_workspace`;
`listed_reads_the_array_only`; `the_configuration_lists_each_path_once`;
`parse_messages_sorts_findings_errors_and_the_rest`; `package_names_from_each_id_form`;
`outcomes`; `the_configuration_must_be_there_and_list_something`;
`the_fixture_rejects_every_listed_method_in_lib_and_bin` (the fixture workspace
`xtask/tests/fixtures/mem-lint/`: one call per listed path in `calls.rs`, compiled into a library
package and a separate binary package, so each target is checked even when the other fails, plus
the allowed calls of Behavior 5); `an_allow_fails_and_clean_code_passes` (scratch packages under
`target/mem-lint-tests/`). `xtask/src/ci_linux.rs` and `xtask/tests/check_specs.rs` cover the
step's place in `ci linux`.
