# Proposal: the judge requires `clippy::arithmetic_side_effects` (#547)

Status: proposed for #547, 2026-12-04. It changes `ops/judge/policy.py` and
`ops/judge/selftest.py`, which are protected (CONSTITUTION 12), so the owner applies it with a
signed commit. The exact diffs are `ops/proposals/require-arithmetic-lint/policy.diff` and
`selftest.diff`, against main's files at 6c0cb7c (main e23b56c). The test is
`ops/proposals/require-arithmetic-lint/test-arith-lint.py`. The same one-line change is
already made in this PR to the allocator proposal's copy,
`ops/proposals/allocator-exception/policy.py` (not protected).

## Problem

PR #546 (#105) denies `clippy::arithmetic_side_effects` in the root `Cargo.toml`
(`[workspace.lints.clippy]`, line 60), and jpdf-syntax, jpdf-cos, jpdf-engine and jpdf-cli
repeat it as a crate-root `#![deny(...)]`. The judge doesn't know the lint:

- `check_workspace` requires deny or forbid only for the lints in `REQUIRED_CLIPPY`, which
  doesn't name it. A PR can set it to `"allow"` or `"warn"`, or delete the line, and the policy
  still passes.
- `check_sources` reports `allow(`, `expect(` and `warn(` attributes only for the lints in
  `DENIED` (`unsafe_code` plus `REQUIRED_CLIPPY`). A PR can write
  `#[allow(clippy::arithmetic_side_effects)]` on any function, or `#![allow(...)]` at the top
  of a module, and the policy still passes. Inside an allowed scope, unchecked `+`, `-`, `*`
  and `/` on input-derived values compile without a lint; `overflow-checks = true` turns an
  overflow into a panic, which CONSTITUTION 5 forbids on hostile input.

**Evidence.** Audit 0007's Codex review (PR #627, CX.6) changed the workspace line to `allow`,
and separately added a local allow attribute, on scratch copies: `policy.py` reported nothing
for either. `test-arith-lint.py` below reproduces both on main: its ten "reported" cases fail.

## The change

`policy.diff` adds `"arithmetic_side_effects"` to `REQUIRED_CLIPPY`. `DENIED` is built from it,
so the one line covers both checks:

1. `check_workspace`: `workspace.lints.clippy.arithmetic_side_effects must be deny/forbid, got
   <level>` when the line is missing (`None`), `"allow"`, `"warn"`, or a table whose `level`
   is one of those. `"forbid"` and a table at deny (`{ level = "deny", priority = 1 }`) pass.
2. `check_sources`: `<file>:<line>: relaxing denied lint(s) ['arithmetic_side_effects']` for
   an `allow(`, `expect(` or `warn(` naming it whose parentheses open and close on one line
   (`#[...]`, `#![...]`, inside `cfg_attr(...)`, next to other lints). An attribute whose list
   spans lines is not reported (below). `deny` and `forbid` attributes pass, and so
   does a longer name that contains it (`arithmetic_side_effects_x`): the check compares whole
   lowercase words.

`check_packages` needs no change: a member crate must say exactly `[lints] workspace = true`,
and a `bindings/` crate's lints must equal the workspace's except `unsafe_code`, so neither can
lower the lint on its own.

`selftest.diff` extends `policy_unit`'s bad tree with a `cfg_attr(test, allow(...))` line for
the lint and two needles: the workspace finding (the fixture has no clippy table, so `got
None`) and the local one at `lib.rs:9`.

**Main's tree passes.** The lint is denied at the workspace level, and no `.rs` file on main
allows, expects or warns it (`git grep arithmetic_side_effects -- '*.rs' '*.toml'` finds
only the root `Cargo.toml` and the four crate-root `#![deny]` lines). With
the diff, `policy.py --root .` prints the same report as main's (`## Policy: PASS`), checked in
this PR's session.

**The allocator proposal** (`ops/proposals/allocator-exception.md`, #512, not applied) carries
its own copy of `policy.py`, which replaces the live one when applied. This PR adds the lint to
that copy's `REQUIRED_CLIPPY` too, so applying the two proposals in either order keeps it.
Its jpdf-alloc manifest already denies the lint (its test's "a clippy lint missing" case),
and its own suite still passes (`test-policy: 192/192 passed`).

## Test plan

From the repo root of a checkout with the diffs applied (Python 3.11+ for `tomllib`):

```sh
python3.12 ops/proposals/require-arithmetic-lint/test-arith-lint.py ops/judge/policy.py
python3.12 ops/proposals/require-arithmetic-lint/test-arith-lint.py ops/proposals/allocator-exception/policy.py
python3.12 ops/judge/selftest.py                    # its policy unit, in CI's judge
python3.12 ops/judge/policy.py --root .             # PASS, as before
```

`test-arith-lint.py` has 16 cases. Workspace level: deny passes (control); forbid and a table
at deny pass (near misses); allow, warn, a table at allow and a missing line are reported.
Local level: `#[allow]`, `#![allow]`, `#[expect]`, `#[warn]`, `#[cfg_attr(test, allow(...))]`
and an allow listing it after `clippy::unwrap_used` are reported, each at `lib.rs:2` with its
exact message; `#![deny]`, `#[forbid]` and `allow(clippy::arithmetic_side_effects_x)` pass. A
case counts only when the policy exits 0 on a clean tree or 1 with the expected message, so an
interpreter without `tomllib` or a crash fails every case rather than passing the controls.

Checked in this PR's session (macOS, Python 3.12): on main's `policy.py` the 10 "reported"
cases fail and the 6 others pass; with the diff, and on the allocator copy, all 16 pass.
`policy_unit` with `selftest.diff` passes against the patched policy and fails its two new
needles against main's. The full `selftest.py` needs Pillow, which this machine's Python
lacks, so it was run as `policy_unit` alone; CI's judge job runs all of it.

## What it doesn't cover

- **A lint group.** `#[allow(clippy::restriction)]` allows every restriction lint, this one and
  `unwrap_used`, `expect_used`, `panic`, `indexing_slicing` and the others in `REQUIRED_CLIPPY`
  (checked with clippy 0.1.100: both errors of `a + b.unwrap()` disappear). `check_sources`
  compares the names in the attribute with `DENIED` and doesn't know groups, so this gap
  predates the proposal and is wider than it. It is filed as #745; this
  proposal doesn't change it.
- **A multi-line attribute.** `check_sources` matches one line at a time, so
  `#[allow(\n    clippy::arithmetic_side_effects\n)]`, the shape rustfmt gives a long lint
  list, is not reported, for this lint or any other in `DENIED` (PR #746 R1.1). Filed as #747.
- **A hyphenated workspace key.** `check_workspace` reads only the underscore key, so
  `arithmetic-side-effects = { level = "allow", priority = 1 }` next to the deny line passes,
  and rustc applies the allow (PR #746 R1.2). It affects every `REQUIRED_CLIPPY` lint. Also #747.
- **Text the scan doesn't read**: an attribute produced by a macro or build script, or code in
  a file `walk` skips. Review sees it; the policy can't.
- **Crate-root denies.** The four `#![deny(clippy::arithmetic_side_effects)]` lines are not
  required: the workspace level covers every member crate, and a local allow is what lowers it.

## Apply

1. In one signed commit: `git apply ops/proposals/require-arithmetic-lint/policy.diff
   ops/proposals/require-arithmetic-lint/selftest.diff`, then run the test plan.
2. In the same commit (P5): move `test-arith-lint.py` to
   `ops/protected-tests/require-arithmetic-lint/test-arith-lint.py` and add to
   `ops/protected-tests/manifest.toml`:

   ```toml
   [[entry]]
   name = "require-arithmetic-lint"
   script = "require-arithmetic-lint/test-arith-lint.py"
   targets = ["ops/judge/policy.py"]
   platforms = ["linux", "macos"]
   tools = ["python=python3.14|python3.13|python3.12|python3.11"]
   ```

   The script finds the repo from its own path (`parents[2]`), which is the same from either
   directory. The proposal's directory then keeps the `.md` and `.diff` records only.
3. Close #547 with the commit. If the allocator proposal (#512) is applied first, its copy
   already holds the line, so skip `policy.diff` (it no longer applies) and apply only
   `selftest.diff` and step 2.

## Risk if not applied

Any later M1 PR can lower `arithmetic_side_effects`, for the workspace or one function, in the
plainest form (`"allow"` in `Cargo.toml`, a one-line `#[allow(...)]`), and no gate notices; only a reviewer reading the diff would. The lint is what keeps unchecked
arithmetic on input-derived values (lengths, offsets, counts from PDF bytes) out of the
parser, where an overflow is a panic on hostile input.
