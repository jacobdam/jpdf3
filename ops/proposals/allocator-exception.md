# Proposal: CONSTITUTION 3's allocator exception (`crates/jpdf-alloc/src/sys.rs`)

Status: **applied** by the owner for #512, 2026-12-05, in two signed PRs: the rules in 1055054 (PR 1)
and the crate skeleton with the docs of section 5 in the commit that closes #512 (PR 2). Left
for an agent PR (Apply steps 3, ADR 0014): `allocator-exception/test-policy.py` moves to
`ops/protected-tests/` with a manifest entry on `ops/judge/policy.py`.
Before the apply: proposed for #511 (ADR 0017 task 2), 2026-11-28; `allocator-exception/policy.py` rebased
on main's `ops/judge/policy.py` at b04e295 (after #672 and #675) for #632, 2026-11-29; its
`REQUIRED_CLIPPY` names `arithmetic_side_effects` since #547 (`require-arithmetic-lint.md`), 2026-12-04. The owner
applies it in #512 (ADR 0017 task 3), in two signed PRs (Apply steps). It touches `CONSTITUTION.md`, `ops/judge/policy.py`,
`ops/judge/protected.txt`, `.claude/hooks/guard.py` and `.github/CODEOWNERS`, all protected
(CONSTITUTION 12), and non-protected files (the crate's skeleton, three doc passages). The
recommendation is option A.
`allocator-exception/policy.py` is the judge as of a16014c, before #946 (2026-12-06): it has no
`product_reach`, `check_vet_policy` or supply-chain config checks. `ops/judge/policy.py` is
current; never copy this one.

## Problem

ADR 0017 §1 puts the process memory cap at the global allocator: `CappedAlloc`, a
`GlobalAlloc` over `std::alloc::System` that counts `layout.size()` and returns null past the
hard cap `H`, which a front end may lower but never raise. `GlobalAlloc` is an `unsafe trait`,
so no implementation can be written without `unsafe`, and today three things refuse it:

1. **CONSTITUTION 3**: every first-party crate root has `#![forbid(unsafe_code)]`; the only
   exception is the generated glue in `bindings/`.
2. **The judge** (`ops/judge/policy.py`): `check_packages` requires `#![forbid(unsafe_code)]` in
   every crate root and `[lints] workspace = true` (the workspace forbids `unsafe_code`) outside
   `bindings/` and `fuzz/`; `check_sources` reports every `unsafe` token in every `.rs` file and
   every `allow(unsafe_code)`.
3. **The session guard** (`.claude/hooks/guard.py`, `check_rust`): a Write or Edit of any `.rs`
   file whose new text holds the `unsafe` keyword outside comments and strings is blocked, and
   so is an `allow(unsafe_code)`. ADR 0017 doesn't mention this one. Task 7 (#516) as filed
   ("`crates/jpdf-alloc`: `CappedAlloc` ...") would have an agent write the impl, which the
   guard refuses, so the exception needs a decision about the guard too.

ADR 0017 §1 bounds what the exception may hold: "at most about 150 lines, holding only the
`GlobalAlloc` impl over `System` and its counters (no FFI, no other unsafe code)". If the
owner declines, the counter can't exist and ADR 0017 is reopened through a new `design` issue
(its §1), not patched.

## Options

**A (recommended): one owner-written, protected file.** The `unsafe` code lives in exactly one
file, `crates/jpdf-alloc/src/sys.rs`, which is added to the protected paths. The owner commits
it (the draft below); agents never write `unsafe`, so CONSTITUTION 3's "never write `unsafe`
for any reason" stays true for them and the guard keeps its rule unchanged (the file is simply
protected). The judge accepts `unsafe` there only while its own `protected.txt` lists the file,
and only in three textual forms (below). The rest of `jpdf-alloc` (its `Gauge` impl, tests;
task 7) is safe code that the compiler holds to `#![forbid(unsafe_code)]`: the crate root is
fixed code that mounts `sys.rs` and a `safe.rs` module, and every other Rust file of the crate
starts with that attribute.

**B: an agent-written file with a guard exemption.** The guard skips `check_rust`'s `unsafe`
rule for `crates/jpdf-alloc/src/sys.rs`, and task 7 writes it. Every later agent edit of that
file can then add `unsafe`, held back only by the judge's form check and review. Not
recommended: the form check is a tripwire over text, not a proof (see "What the check can't
see"), and with A the owner's signature covers every `unsafe` line.

**C: decline.** No counter; ADR 0017 is reopened (its §1).

The rest of this proposal is option A.

## The change (option A)

### 1. `CONSTITUTION.md`

```diff
-3. **No `unsafe`.** Every first-party crate root has `#![forbid(unsafe_code)]`. Never remove it;
-   never write `unsafe` for any reason. Sole exception: crates under `bindings/` may lower
-   `unsafe_code` to `deny`/`allow` because UniFFI/wasm-bindgen emit unsafe glue; hand-written
-   `unsafe` is still banned there (the judge scans every `.rs` file).
+3. **No `unsafe`.** Every first-party crate root has `#![forbid(unsafe_code)]`. Never remove it;
+   never write `unsafe` for any reason. Two sole exceptions: crates under `bindings/` may lower
+   `unsafe_code` to `deny`/`allow` because UniFFI/wasm-bindgen emit unsafe glue; hand-written
+   `unsafe` is still banned there (the judge scans every `.rs` file). And `crates/jpdf-alloc`
+   lowers it to `deny` so that its file `src/sys.rs` can hold the global allocator's counter
+   (ADR 0017): a `GlobalAlloc` that forwards to `std::alloc::System`, at most 150 lines of code,
+   no FFI and no other unsafe code. That file is protected and only the owner writes it; rule 8
+   is about third-party crates and doesn't count it.
```

and in rule 12's list:

```diff
     /.cargo/**         /.config/nextest.toml   /ops/rulesets/**
     /.claude/settings.json                 /.claude/hooks/**
+    /crates/jpdf-alloc/src/sys.rs
     ```
```

### 2. The protected list and its mirrors

`ops/judge/protected.txt` gains one line at its end (copy:
`allocator-exception/protected.txt`):

```diff
 .claude/hooks/
+crates/jpdf-alloc/src/sys.rs
```

`.claude/hooks/guard.py` mirrors that list, and its self-test fails when the two differ
(`PROTECTED differs from ops/judge/protected.txt`), so both change in the same commit:

```diff
 PROTECTED = (
     "CONSTITUTION.md", "LICENSE", ".github/", "ops/judge/", "ops/driver/", "ops/rulesets/",
     "deny.toml", "supply-chain/", "clippy.toml", ".cargo/", ".config/nextest.toml",
     ".claude/settings.json", ".claude/settings.local.json", ".claude/hooks/",
+    "crates/jpdf-alloc/src/sys.rs",
 )
```

and one self-test case beside the existing `ops/judge/verdict.py` one:

```diff
         ("Write", {"file_path": R("ops/judge/verdict.py"), "content": "x"}, True),
+        ("Write", {"file_path": R("crates/jpdf-alloc/src/sys.rs"), "content": "// x"}, True),
```

Two informational mirrors gain the path too: `.github/CODEOWNERS` ("mirrored from
ops/judge/protected.txt"; protected, under `.github/`) and AUTOMATION.md §6.1's path block:

```diff
--- .github/CODEOWNERS
 /.claude/hooks/         @jacobdam
+/crates/jpdf-alloc/src/sys.rs  @jacobdam
--- AUTOMATION.md (§6.1)
 /.claude/hooks/**
+/crates/jpdf-alloc/src/sys.rs
```

### 3. `ops/judge/policy.py`

The whole proposed file is `allocator-exception/policy.py`;
`diff -u ops/judge/policy.py ops/proposals/allocator-exception/policy.py` shows the change
against main (b04e295, which has #672's dependency scan and #675's one-pass lexer). It adds:

- **`check_packages`**, for `crates/jpdf-alloc/Cargo.toml`: its `[lints]` must equal the
  workspace lints except `rust.unsafe_code`, which must be exactly `"deny"`; no `build` key, no
  `build.rs`, no `[lib] proc-macro`, and no `path` in any target table (`[lib]`, `[[bin]]`,
  `[[test]]`, `[[example]]`, `[[bench]]`), so every target is a file the crate's own scan sees.
  Its `src/lib.rs` root needs `#![deny(unsafe_code)]` instead of `forbid` (a crate root that
  forbids it can't compile a module that allows it); its `main.rs` or `src/bin/*.rs`, if any,
  still need `forbid`.
- **`check_sources`**, for `crates/jpdf-alloc/src/sys.rs` while the judge's own
  `protected.txt` lists it: `unsafe` and `allow(unsafe_code)` are not reported; instead
  `check_alloc_unsafe` checks the file (other denied lints' `allow` are still reported).
- **`check_alloc_unsafe`**, on each view `rust_views` gives of the file (main's one-pass
  `strip_rust`, which blanks comments and literals and keeps their line breaks, for edition 2021
  and later and, where that differs, for 2015 and 2018; lines end at LF only, as rustc counts
  them, so line numbers and the cap count real lines), each finding reported once: every `unsafe` must
  start `unsafe impl GlobalAlloc for CappedAlloc {`, `unsafe fn alloc|alloc_zeroed|dealloc|realloc(`
  or a block `unsafe { System.<one of those>(<plain variables>) }`; at most one `unsafe impl`;
  none of `extern`, `asm!`/`global_asm!`, `no_mangle`, `export_name`, `link_section`, `#[link`,
  `include!`/`include_str!`/`include_bytes!`, `#[path`, `macro_rules!` or `mod`, matched over the
  whole text, so Rust's whitespace (U+200E and U+200F included, which Python's `\s` lacks), line
  breaks or a comment may stand between a macro's name and its `!`, or between the tokens of
  `#[link`, `#![link`, `#[path` and `#![path` (#632 CX.8); and none of the bare words `asm`, `global_asm`, `include`,
  `include_str`, `include_bytes`, so a `use std::include as inc;` that renames one is reported
  too; at most 150 non-blank lines of code, in the view with the most.
- **`check_alloc_crate`**, the structure that keeps the rest of the crate safe now that the
  crate only denies `unsafe_code`. `src/lib.rs` is the one scope at `deny`, so its code (all
  but blank lines and `//` comment lines) must be exactly `#![deny(unsafe_code)]`, `mod safe;`,
  `mod sys;`, `pub use sys::CappedAlloc;`, then only `pub use safe::...;` re-exports; `src/safe.rs`
  must exist (and `src/safe/mod.rs` must not); every other `.rs` file in the crate, in any
  directory but the crate's own top-level `target/`, must start with `#![forbid(unsafe_code)]`
  (after `//` comment lines, which end at `\n` only, as in Rust: a `\r`, form feed or U+2028
  doesn't end one, PR #553 R3.1); and no symlinks. Everything but `sys.rs` then compiles under
  `forbid`, which no `allow` inside it can lift (E0453): not one in a file mounted with
  `#[path]` or `#[cfg_attr(..., path = ...)]` from anywhere, nor in text pulled in by `include!`
  under any name or spelling, nor in a macro from another crate whose body carries its own
  `allow`. A text scan can't see those: PR #553's rounds 1 and 2 found `#[path = "x.txt"]`,
  `include!`, a `"//"` in a string hiding the rest of its line from `strip_rust`, `cfg_attr`
  paths, a renamed `include`, directories the walk prunes (`build/`, `dist/`) and
  `#[macro_export]` macros (R1.1, R1.2, R2.1 to R2.3). Every target root of the crate is one of those `.rs` files, since the manifest
  allows no target `path`.

What it accepts and rejects:

| Where | Today | Proposed |
|---|---|---|
| `crates/jpdf-alloc/src/sys.rs`, listed in the judge's own `protected.txt` | every `unsafe` and `allow(unsafe_code)` reported | accepted in the three forms above; everything else of `check_alloc_unsafe` reported |
| the same path while `protected.txt` doesn't list it | reported | reported, as today |
| `crates/jpdf-alloc/src/lib.rs` | `.rs` scan | also: code other than the fixed lines and `pub use safe::...;` reported |
| every other `.rs` file in `crates/jpdf-alloc/` (`safe.rs` and its modules, `tests/`, `src/build/`) | `.rs` scan (`build/`, `target/`, `dist/` and the other `SKIP_DIRS` pruned) | also: a first code line other than `#![forbid(unsafe_code)]` reported, in every directory but the crate's own `target/`; a missing `safe.rs`, a `safe/mod.rs`, a symlink reported |
| any `.rs` file elsewhere (a `sys.rs` in another crate) | reported | reported, as today |
| `crates/jpdf-alloc/Cargo.toml` | must be `[lints] workspace = true` | the workspace lints with `unsafe_code = "deny"`; no build script, proc-macro or target `path` |
| `crates/jpdf-alloc/src/lib.rs` root | `#![forbid(unsafe_code)]` | `#![deny(unsafe_code)]` |
| workspace lints, every other crate, `bindings/`, `fuzz/`, dependencies | as today | unchanged |

The judge reads `protected.txt` from its own checkout of the base commit (AUTOMATION.md §6.2,
Isolation), so a PR can't make the exemption apply by editing the list, and the protected-path
check (`check_protected_signatures`) refuses any PR that changes `sys.rs` without the owner's
signatures. The form check is a second layer: it stops an owner commit from carrying, by
mistake, more than the exception allows.

**What the check can't see.** It reads text, not types. Within the allowed forms, a block can
pass a variable holding a wrong pointer or layout to `System` (for example
`let p = null_mut(); unsafe { System.dealloc(p, layout) }`), and an `unsafe fn alloc(` outside
the impl passes the form test (its body's unsafe operations still need allowed blocks: edition
2024 warns on an unsafe operation outside an `unsafe {}` block, `unsafe_op_in_unsafe_fn`, and
`clippy -D warnings` makes that an error). A macro that expands to `include!` or `asm!` and is
defined elsewhere (a dependency's macro, invoked by its own name) is not named in the file. Those
are the owner's review of the one file, which only the owner can change. Safe code
in the file can still panic, and a global allocator that unwinds is undefined behavior: the
draft below uses only atomics and checked, saturating or wrapping arithmetic, and the workspace
lints (`arithmetic_side_effects`, `indexing_slicing`, `panic`, `unwrap_used`, `expect_used`)
apply to it as to every crate.

When this proposal was written, the judge's `.rs` scan and the guard's `strip_code` removed
comments before strings, so `unsafe` could hide behind a `"//"` in a string (PR #553 R1.2, #554),
also inside `sys.rs` (#632 AS.2). Main's one-pass lexer (#675) closed that order flaw in both,
and `check_alloc_unsafe` uses it. Either way every Rust file outside `sys.rs` compiles under
`forbid` (every other crate, and every file of `jpdf-alloc` but `lib.rs`, whose code is fixed).
One limit stays, in every crate as today: rustc doesn't report `unsafe_code` inside another
crate's macro expansion, so a `macro_rules!` body that the text scan misreads could carry plain
`unsafe` that compiles where it is expanded, even under `forbid` (PR #553 round 4). The guard is
a first layer (AUTOMATION.md §6.5); this proposal doesn't change its tokenizer or the scan's.

### 4. The crate skeleton (non-protected; the second apply PR)

So the owner's `sys.rs` is compiled and linted by CI from the start, the second apply PR also
adds the crate (four files) and makes it a workspace member. Task 7 then adds the `Gauge` impl (with the
`jpdf-mem` dependency), the tests and jpdf-cli's installation, all in safe code.

`crates/jpdf-alloc/Cargo.toml`:

<!-- BEGIN Cargo.toml -->
```toml
[package]
name = "jpdf-alloc"
version.workspace = true
edition.workspace = true
license.workspace = true
repository.workspace = true
rust-version.workspace = true
publish.workspace = true

# CONSTITUTION 3: the workspace lints with unsafe_code lowered from "forbid" to "deny", so that
# src/sys.rs, and only it (ops/judge/policy.py), can allow it. The judge compares the rest with
# [workspace.lints]: a PR that changes those changes this table the same way.
[lints.rust]
unsafe_code = "deny"
missing_debug_implementations = "warn"

[lints.clippy]
unwrap_used = "deny"
expect_used = "deny"
panic = "deny"
indexing_slicing = "deny"
unimplemented = "deny"
todo = "deny"
unreachable = "deny"
dbg_macro = "deny"
exit = "deny"
mem_forget = "deny"
cast_possible_truncation = "deny"
cast_sign_loss = "deny"
cast_possible_wrap = "deny"
arithmetic_side_effects = "deny"
```
<!-- END Cargo.toml -->

`crates/jpdf-alloc/src/lib.rs` (the judge holds its code to these lines, plus any
`pub use safe::...;` re-exports):

<!-- BEGIN lib.rs -->
```rust
//! `jpdf-alloc`: the counting and capping global allocator (ADR 0017 §1, P8). Its
//! `GlobalAlloc` impl is in `sys.rs`, CONSTITUTION 3's allocator exception and a protected file.
//! Everything else is in `safe.rs` and its modules, which forbid `unsafe_code`, as every other
//! Rust file of the crate does (ops/judge/policy.py).
#![deny(unsafe_code)]

mod safe;
mod sys;

pub use sys::CappedAlloc;
```
<!-- END lib.rs -->

`crates/jpdf-alloc/src/safe.rs` (task 7 adds the `Gauge` impl here):

<!-- BEGIN safe.rs -->
```rust
//! The safe part of `jpdf-alloc`. Every Rust file of the crate but `lib.rs` and `sys.rs` starts
//! with the attribute below (ops/judge/policy.py).
#![forbid(unsafe_code)]
```
<!-- END safe.rs -->

`crates/jpdf-alloc/src/sys.rs` (the owner's file; agents don't write it):

<!-- BEGIN sys.rs -->
```rust
//! The global allocator's counter and cap (ADR 0017 §1): the only hand-written `unsafe` in jpdf
//! (CONSTITUTION 3). PROTECTED: only the owner changes this file, and the judge accepts `unsafe`
//! here only in the forms ops/judge/policy.py lists. Every method passes its own arguments to the
//! same method of `std::alloc::System`. The counting around it must never panic (a global
//! allocator that unwinds is undefined behavior), so it uses only atomics and checked,
//! saturating or wrapping arithmetic.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Counts the bytes Rust's global allocator hands out (`Layout::size`, so not the C allocator's
/// own overhead) and refuses, by returning null, a request that would take the count past its
/// cap (ADR 0017 §1). Installed with `#[global_allocator]`.
#[derive(Debug)]
pub struct CappedAlloc {
    cap: AtomicUsize,
    used: AtomicUsize,
    peak: AtomicUsize,
}

impl CappedAlloc {
    /// An allocator that hands out at most `cap` bytes at a time: the hard cap `H`.
    pub const fn new(cap: usize) -> Self {
        Self {
            cap: AtomicUsize::new(cap),
            used: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        }
    }

    /// Lowers the cap to `bytes` if that is lower; a higher value leaves it as it is, so the cap
    /// never goes up (ADR 0017 §1: a front end may lower it, never raise it).
    pub fn lower_cap(&self, bytes: usize) {
        self.cap.fetch_min(bytes, Relaxed);
    }

    /// The cap in bytes.
    pub fn cap(&self) -> usize {
        self.cap.load(Relaxed)
    }

    /// The bytes handed out and not freed yet.
    pub fn used(&self) -> usize {
        self.used.load(Relaxed)
    }

    /// The highest value `used` has had.
    pub fn peak(&self) -> usize {
        self.peak.load(Relaxed)
    }

    /// Adds `bytes` to the count, or returns false (and adds nothing) when the sum would pass
    /// the cap or overflow. Zero bytes always pass: a shrinking `realloc` charges nothing, even
    /// when a lowered cap is below the count.
    fn charge(&self, bytes: usize) -> bool {
        if bytes == 0 {
            return true;
        }
        let cap = self.cap.load(Relaxed);
        let fits = |used: usize| used.checked_add(bytes).filter(|&sum| sum <= cap);
        match self.used.try_update(Relaxed, Relaxed, fits) {
            Ok(before) => {
                // `fits` accepted `before + bytes`, so it can't wrap.
                self.peak.fetch_max(before.wrapping_add(bytes), Relaxed);
                true
            }
            Err(_) => false,
        }
    }

    /// Subtracts `bytes` that an earlier `charge` added.
    fn release(&self, bytes: usize) {
        self.used.fetch_sub(bytes, Relaxed);
    }
}

// SAFETY: every method passes its caller's arguments unchanged to the same method of `System`,
// so it meets `GlobalAlloc`'s contract whenever its caller meets it. A refusal returns null
// without calling `System`, which the contract allows for any request (for `realloc`, the old
// block stays valid and owned by the caller).
unsafe impl GlobalAlloc for CappedAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !self.charge(layout.size()) {
            return null_mut();
        }
        // SAFETY: the caller's `alloc` contract (a non-zero size) is passed on unchanged.
        let ptr = unsafe { System.alloc(layout) };
        if ptr.is_null() {
            self.release(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !self.charge(layout.size()) {
            return null_mut();
        }
        // SAFETY: as in `alloc`.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if ptr.is_null() {
            self.release(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller passes a block this allocator handed out (so `System` did), with the
        // layout it was allocated with.
        unsafe { System.dealloc(ptr, layout) };
        self.release(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let old_size = layout.size();
        let grow = new_size.saturating_sub(old_size);
        if !self.charge(grow) {
            return null_mut();
        }
        // SAFETY: the caller's `realloc` contract is passed on unchanged.
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if new_ptr.is_null() {
            self.release(grow);
        } else {
            self.release(old_size.saturating_sub(new_size));
        }
        new_ptr
    }
}
```
<!-- END sys.rs -->

The root `Cargo.toml` gains `"crates/jpdf-alloc",` in `[workspace] members` (after
`"crates/jpdf-backends",`), and `Cargo.lock` the `jpdf-alloc` package entry (`cargo metadata`
writes it; the judge runs `--locked`).

### 5. Docs that would be false after the apply (non-protected; the second apply PR)

```diff
--- AUTOMATION.md (§6.2, Checks)
-  - policy: `forbid(unsafe_code)` in every crate root; no `unsafe` token in first-party source;
+  - policy: `forbid(unsafe_code)` in every crate root (`deny` in `crates/jpdf-alloc`, CONSTITUTION 3);
+    no `unsafe` token in first-party source outside the protected `crates/jpdf-alloc/src/sys.rs`;
--- PLAN.md (§1, R1)
-| R1 | **Security first** | Core in Rust, `#![forbid(unsafe_code)]` in every first-party crate. Hard resource limits. No PDF JavaScript execution. Continuous fuzzing. |
+| R1 | **Security first** | Core in Rust, `#![forbid(unsafe_code)]` in every first-party crate except the allocator counter (CONSTITUTION 3). Hard resource limits. No PDF JavaScript execution. Continuous fuzzing. |
```

AUTOMATION.md §6.5's "Block: adding `unsafe`" stays true: the guard still blocks it, and the
one file that holds it is protected.

## Apply steps (the owner, two signed PRs)

The judge's `policy` job runs the policy and protected list of the PR's **base** commit
(`.github/workflows/ci.yml`, `JUDGE_REF`), so a PR that adds the crate is judged by the policy
on main. One PR with everything would be judged by today's policy and fail (the base tree of
`test-policy.py` passes only 12 of its cases there, Results below). So:

1. **PR 1, the rules.** Signed commits with: `CONSTITUTION.md` (section 1);
   `ops/judge/protected.txt` (or copy `ops/proposals/allocator-exception/protected.txt` over
   it); `.claude/hooks/guard.py` (the `PROTECTED` line and the self-test case);
   `.github/CODEOWNERS`; `ops/judge/policy.py` (or copy
   `ops/proposals/allocator-exception/policy.py` over it); AUTOMATION.md §6.1's path block.
   The copy is main's `policy.py` at b04e295 plus this change: copy it only while
   `git log --oneline b04e295..origin/main -- ops/judge/policy.py` prints nothing, since a copy
   over a later change would revert it (as copying the first version over #672 and #675 would
   have, #632). Otherwise apply `diff -u` of section 3, run against b04e295's file, by hand.
   Before pushing, from the repo root:
   - `python3 -I .claude/hooks/guard.py --selftest` (all pass, including the new case);
   - `/opt/homebrew/bin/python3.14 -I ops/judge/selftest.py` (all pass);
   - `/opt/homebrew/bin/python3.14 -I ops/proposals/allocator-exception/test-policy.py` (all
     pass against the live `ops/judge/policy.py`, now the proposed one);
   - `/opt/homebrew/bin/python3.14 -I ops/judge/policy.py --root .` (PASS: no
     `crates/jpdf-alloc/` exists yet, and today's policy passes this PR's tree too).

   Merge it once CI passes.
2. **PR 2, the crate**, from main after PR 1: signed commits (`sys.rs` is protected now) with
   the four files of section 4, the workspace member, `Cargo.lock` and the doc lines of
   section 5. Before pushing: `/opt/homebrew/bin/python3.14 -I ops/judge/policy.py --root .`
   (PASS), `cargo fmt --all --check`,
   `cargo clippy --workspace --all-targets --locked -- -D warnings`,
   `cargo nextest run --workspace --locked`. CI's `policy` job now runs PR 1's policy.
3. **Afterwards** (ADR 0014): `test-policy.py` tests a protected file, so it moves to
   `ops/protected-tests/` with a manifest entry targeting `ops/judge/policy.py`. #424 has merged
   and the manifest exists, but the entry can't be added before PR 1 (today's policy fails the
   suite on purpose), so it is the first agent PR after PR 1 merges: it moves the script, takes
   its target as the runner passes it (specs/tooling/protected-tests.md), and adds the entry. It reads the crate's files from
   this document's blocks, so this `.md` stays with it.

Between the two PRs, an agent PR could create `crates/jpdf-alloc` without `sys.rs` (it can't
add `sys.rs`, which is protected from PR 1 on). It gets nothing from the exception: its `lib.rs`
can only mount `safe.rs` and `sys.rs`, and every other Rust file it adds, `src/sys/mod.rs`
included, must forbid `unsafe_code`, so no hand-written `unsafe` compiles in it beyond the
macro-expansion limit every crate has (section 3).

## Test plan

`allocator-exception/test-policy.py [--policy PATH] [--protected PATH] [--work DIR]` builds
fixture trees and runs the policy under test on each (`--policy`, default the live
`ops/judge/policy.py`; `--protected`, default the `protected.txt` next to it). It copies the
policy into a scratch judge directory beside the protected list it needs, so a case can run it
with a list that lacks `sys.rs`. The base tree is the repo's root `Cargo.toml` and
`rust-toolchain.toml`, one ordinary crate, and `crates/jpdf-alloc` with the four files above,
read from this document's `BEGIN`/`END` markers, so the files the owner commits are the files
tested. Cases, each with its near miss:

- the base tree passes; `sys.rs` with a `protected.txt` that doesn't list it fails as today;
- `sys.rs`'s text in `crates/x/src/sys.rs`, `crates/jpdf-alloc/src/other.rs` and
  `crates/jpdf-alloc/tests/t.rs` is reported; an `unsafe` block and an `allow(unsafe_code)` in
  `jpdf-alloc`'s `lib.rs` are reported; `allow(clippy::unwrap_used)` in `sys.rs` is reported;
- the crate's structure (R1.1, R1.2, R2.1 to R2.3): each line the reviews used, added to
  `lib.rs`, is reported (`#[path = "evil.txt"] mod evil;`, `#[cfg_attr(all(), path = ...)]`,
  `include!`, `include !`, a renamed `include`, `mod build;`, a macro from another crate, the
  `"//"`-in-a-string fragment), and so are a reordered, missing or extra fixed line and a
  `pub use` of another module; `pub use safe::*;` and `pub use safe::{A, B};` pass. A `.rs` file
  without `#![forbid(unsafe_code)]` first is reported in `src/safe/`, `tests/`, `tests/t/`,
  `examples/`, `benches/`, `src/bin/`, `src/build/`, `src/target/` and `src/dist/`, and so is
  one with the attribute after a `use`, after a block comment, or as `deny`, and one whose
  attribute follows `//` or `//!` on the same line after any of `\r`, `\x0b`, `\x0c`, `\x1c` to
  `\x1e`, `\x85`, U+2028 or U+2029 (after `//` in `tests/t.rs`, `safe.rs` and `src/main.rs`,
  after `//!` in `tests/t.rs`; R3.1); one with `//!` lines before it, or with CRLF line ends,
  passes, and a file in the crate's own top-level `target/` is not checked. A missing
  `safe.rs`, a `src/safe/mod.rs`, a file symlink and a directory symlink are reported;
- each `_ALLOC_BAD` token added to `sys.rs` is reported by name, and the same tokens in a
  comment or a string, or as parts of longer words (`external`, `module`, `asm_n`, `included`),
  are not; a macro name with a space, a comment, a line break, a space on both sides, U+200E or
  U+200F before its bang (`global_asm !`, `asm /* c */ !`, `include` then `!` on the next line,
  `include_str ! (`, `macro_rules !m`, `include` U+200E `!`, `global_asm` U+200F `!`), and
  `#` U+200E `[link`, `#[` U+200F `path`, `# ! [path` and `# ! [link` are reported (#632 CX.8, PR #678 R1.1), and so are
  `use` lines renaming `include`, `global_asm` and `asm` (R1.2);
- a string holding `//` before an `unsafe` block, an `extern` block between strings holding
  `/*` and `*/`, and a raw string holding `"//` before an `unsafe` block are reported (#632
  AS.2), and so is an `extern` that only the edition 2015/2018 view sees as code
  (`cr#"a" extern "#`, one raw C string from edition 2021 on);
- each `unsafe` form outside `_ALLOC_OK` is reported (a block with an expression argument, a
  block with a statement, another unsafe call, another `System` method, an `unsafe fn` with
  another name, `unsafe impl Send`, `unsafe trait`, `unsafe extern`, an `unsafe(export_name)`
  attribute), a second `unsafe impl GlobalAlloc` is reported, and the allowed forms written
  with a trailing comma or without spaces pass;
- `sys.rs` padded to exactly 150 lines of code passes, also with 20 extra comment lines, blank
  lines, a multi-line block comment and a multi-line string; 151 fails, also when only the
  edition 2021 view has 151 (a `cr"\"` string the older view reads as running two lines
  further); a bad token after a
  multi-line block comment is reported at its real line;
- `jpdf-alloc`'s `Cargo.toml` with `unsafe_code` `"allow"`, `"forbid"`, `workspace = true`, no
  `[lints]`, or a clippy or rust lint missing fails; a `build.rs`, a `build` key,
  `[lib] proc-macro`, and a `path` in `[lib]`, `[[bin]]`, `[[test]]`, `[[example]]` or
  `[[bench]]` each fail; `[lib] name` and a `[[bin]]` with only a `name` pass;
- `jpdf-alloc`'s `lib.rs` with `forbid` instead of `deny` fails; an ordinary crate whose root
  has `deny` fails; a `src/main.rs` in `jpdf-alloc` with only `deny` fails;
- the workspace's `unsafe_code` at `"deny"` still fails.

### Results after the rebase (2026-11-29, macOS, `/opt/homebrew/bin/python3.14 -I`; #632)

| Run | Result |
|---|---|
| `test-policy.py --policy ops/proposals/allocator-exception/policy.py` | 192/192 pass |
| the same against the first version of the copy (as merged in PR #553) | 174/192 pass: the 18 new string, bang and rename cases fail (5 spaced bangs, 4 U+200E/U+200F cases, 2 spaced `# !` attributes, 3 renames, the `"//"` string, the `"/*"` pair, the raw string, the 2015/2018-only `extern`), as they should; the new near miss and the one-view cap case pass there |
| `test-policy.py --policy ops/judge/policy.py --protected ops/proposals/allocator-exception/protected.txt` (today's policy) | 12/192 pass, the same 12 as before |
| 13 hand mutants of the changed code: Rust's whitespace dropped before the bang of `asm`, of `include` and of `macro_rules`, and inside `#[link` and `#[path`; U+200E and U+200F dropped from `_ALLOC_WS`; the bare `asm` words dropped; the bare `include` words dropped; the form check not called; only the first or only the last view read; the line cap taken from the view with the fewest lines; only the first message reported | each makes `test-policy.py` fail (the first two only by the reported token's text: the bare-word ban still rejects those inputs, PR #678 R2.2). The rest of the change is the first version's code, line for line (`diff` of the two `diff -u` outputs against their bases), so the first version's mutants of those parts (below) still apply; its line-keeping strip mutant is gone with `strip_rust_lines` |
| `ops/proposals/rust-lexer-strip/test-strip.py` and `ops/proposals/dep-scan-every-file/test-dep-scan.py` on the proposed `policy.py` | 0 failures (56 table checks), 0 failed: #675's lexer and #672's dependency scan are kept |
| `ops/judge/selftest.py`'s `policy_unit` from a scratch copy of `ops/judge/` holding the proposed `policy.py` and `protected.txt` | 15 ok, no failures |
| the proposed and today's `policy.py` on this branch's tree | PASS, both |
| `.claude/hooks/guard.py --selftest` with section 2 applied | not re-run: section 2 is unchanged, and the guard refuses a scratch `.claude/hooks/` copy; its diff's context lines (`PROTECTED`, the `verdict.py` self-test case, CODEOWNERS, AUTOMATION.md §6.1) still match main at b04e295 |

### Results of the first version (2026-11-28, macOS, `/opt/homebrew/bin/python3.14 -I`)

| Run | Result |
|---|---|
| `test-policy.py --policy ops/proposals/allocator-exception/policy.py` | 172/172 pass |
| `test-policy.py --policy ops/judge/policy.py --protected ops/proposals/allocator-exception/protected.txt` (today's policy) | 12/172 pass: the cases that are reported today too; the base tree and every case that needs the exception, or one of its new messages, fail on purpose |
| 58 hand mutants of the proposed `policy.py` (the protected-list condition, the form check's call, the line cap and its `>`, the line-keeping strip, `deny` against `allow`/`forbid`, the lint equality, each manifest term and each target kind, the `allow` exemption, the `unsafe impl` count, each part of `_ALLOC_OK`, the root attribute both ways, each `_ALLOC_BAD` alternative, the structure check's call, each fixed `lib.rs` line, their order, the re-export pattern and its full match, both `safe.rs` terms, the `target/` pruning, the symlink check, the forbid-first test, the comment-line rule and its `\n`-only split) | 58/58 make `test-policy.py` fail |
| `ops/judge/selftest.py`'s `policy_unit` (and the `signed_unit` it calls) from a scratch copy of `ops/judge/` holding the proposed `policy.py` and `protected.txt` | no failures (the full self-test needs `numpy`, which this machine's Pythons lack; the live self-test stops at the same `diff_fraction` import) |
| the proposed and today's `policy.py` on this branch's tree (PR 1's tree is this one plus the judge files) | PASS, both |
| `.claude/hooks/guard.py --selftest` from a scratch copy with the diff of section 2, and the proposed `protected.txt` | 215/215 pass; with today's `protected.txt` it fails `PROTECTED differs from ops/judge/protected.txt`, as it should |
| the safe half of the draft `sys.rs` (everything but the `unsafe impl` block, with `charge` and `release` public) in a scratch crate with the workspace lints, Rust 1.100.0 | `cargo clippy --all-targets -- -D warnings` clean; tests pass for: the cap boundary (at the cap passes, one byte more is refused, a refused charge adds nothing), `usize` overflow as a refusal, `lower_cap` (a higher value leaves the cap, the lowered cap passes exactly and refuses one byte more, it can't be raised back, a zero charge passes below the count), and 8 threads charging against one cap |
| the skeleton's `Cargo.toml`, `lib.rs` and `safe.rs` (from the blocks above) with a stand-in `sys.rs` holding only `#[derive(Debug)] pub struct CappedAlloc;`, in a scratch crate, Rust 1.100.0 | `cargo clippy --all-targets -- -D warnings` clean; `rustfmt --check` clean on `lib.rs` and `safe.rs` |

The `unsafe impl` block itself wasn't compiled: agents don't write `unsafe` (CONSTITUTION 3),
and the guard refuses a `.rs` file that holds it. The owner's apply step 2 builds and lints it,
and task 7's tests count it exactly.

## What changes for ADR 0017 task 7 (#516)

Task 7 no longer writes the `GlobalAlloc` impl: the owner's PR 2 has it, with `new`,
`lower_cap`, `cap`, `used` and `peak`. Task 7 writes, in safe code: the `Gauge` impl in
`safe.rs` (it reads `used`); jpdf-cli's `#[global_allocator] static` at `H`, with
`JPDF_MEM_CAP_MIB` parsed and passed to `lower_cap` (a value above `H` is clamped by
`lower_cap` itself, which never raises the cap) and `JPDF_MEM_REPORT` reading `peak`; and the
tests ADR 0017's Verification lists: a `harness = false` integration test installs
`CappedAlloc` with `#[global_allocator]`, which needs no `unsafe`, and counts `Vec` and `Box`
allocations exactly; `try_reserve` past the cap returns an error, which is how "refusal at
`H` + 1 byte while `H` passes" is reached without `unsafe`. Every new Rust file of it starts
with `#![forbid(unsafe_code)]` (section 3). A change it needs in
`sys.rs` or in `lib.rs`'s fixed lines is a new proposal.

## Risk if not applied

ADR 0017's counter can't exist, so tasks 7 to 11 wait, the memory model (`MemoryBudget`) stays,
and the reopened ADR needs another way to bound memory (§5 of ADR 0017 lists the alternatives
it rejected).

## Risk of applying

- The first hand-written `unsafe` in the project. Its whole surface is four forwarding calls
  to `System`; a mistake in the counting (a missed `release`) can't cause undefined behavior,
  only a wrong count, which task 7's exact counting tests and task 8's measurement catch.
- A panic in the counting would be undefined behavior; the draft has no operation that panics
  (see "What the check can't see").
- `jpdf-alloc`'s `[lints]` table duplicates the workspace's: a PR that adds a workspace lint
  fails policy until it adds the lint here too, which is the intended coupling.
