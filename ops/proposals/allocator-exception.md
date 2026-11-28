# Proposal: CONSTITUTION 3's allocator exception (`crates/jpdf-alloc/src/sys.rs`)

Status: proposed for #511 (ADR 0017 task 2), 2026-11-28. The owner applies it in #512 (ADR 0017
task 3). It touches `CONSTITUTION.md`, `ops/judge/policy.py`, `ops/judge/protected.txt` and
`.claude/hooks/guard.py`, all protected (CONSTITUTION 12), plus non-protected files that must
land in the same commit (the crate's skeleton, two doc lines). The recommendation is option A.

## Problem

ADR 0017 §1 puts the process memory cap at the global allocator: `CappedAlloc`, a
`GlobalAlloc` over `std::alloc::System` that counts `layout.size()` and returns null past the
hard cap `H`. `GlobalAlloc` is an `unsafe trait`, so no implementation can be written without
`unsafe`, and today three things refuse it:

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
it (the draft below) with the other changes in one signed commit; agents never write `unsafe`,
so CONSTITUTION 3's "never write `unsafe` for any reason" stays true for them and the guard
keeps its rule unchanged (the file is simply protected). The judge accepts `unsafe` there only
while its own `protected.txt` lists the file, and only in three textual forms (below). The rest
of `jpdf-alloc` (its `Gauge` impl, accessors, tests; task 7) is safe code under
`#![deny(unsafe_code)]`.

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

### 2. The protected list: `ops/judge/protected.txt` and the guard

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

### 3. `ops/judge/policy.py`

The whole proposed file is `allocator-exception/policy.py`; the diff against main (3fa1f9b):

```diff
@@ -35,7 +35,21 @@
 _SWIFT_BAD = re.compile(r"\b(Unsafe[A-Z]\w*|withUnsafe\w*|unsafeBitCast|unsafeDowncast|Unmanaged|assumingMemoryBound)\b")
 _TS_BAD = re.compile(r"\beval\s*\(|\bnew\s+Function\s*\(|dangerouslySetInnerHTML|\.innerHTML\s*=|\.outerHTML\s*=|document\.write\s*\(")
 
+# CONSTITUTION 3's allocator exception (ops/proposals/allocator-exception.md, ADR 0017 §1): the
+# one file of hand-written `unsafe`, accepted only while protected.txt lists it, in the forms
+# _ALLOC_OK allows, with none of _ALLOC_BAD and at most ALLOC_MAX_LINES lines of code.
+ALLOC_PKG = "crates/jpdf-alloc/Cargo.toml"
+ALLOC_LIB = "crates/jpdf-alloc/src/lib.rs"
+ALLOC_UNSAFE = "crates/jpdf-alloc/src/sys.rs"
+ALLOC_MAX_LINES = 150
+_ALLOC_BAD = re.compile(r"\bextern\b|\b(?:global_)?asm!|\bno_mangle\b|\bexport_name\b|\blink_section\b"
+                        r"|#!?\s*\[\s*link\b|\binclude(?:_str|_bytes)?!|#!?\s*\[\s*path\b|\bmacro_rules!|\bmod\b")
+# Each `unsafe` there starts one of: the impl, an `unsafe fn` named like one of its methods, or a
+# block that only passes plain variables to one of those methods of `System`.
+_ALLOC_METHOD = r"(?:alloc|alloc_zeroed|dealloc|realloc)"
+_ALLOC_OK = re.compile(rf"unsafe\s+impl\s+GlobalAlloc\s+for\s+CappedAlloc\s*\{{|unsafe\s+fn\s+{_ALLOC_METHOD}\s*\("
+                       rf"|unsafe\s*\{{\s*System\s*\.\s*{_ALLOC_METHOD}\s*\(\s*\w+(?:\s*,\s*\w+)*\s*,?\s*\)\s*\}}")
 
+
 def strip_rust(src: str) -> str:
     return _CHAR.sub("' '", _STRING.sub('""', _COMMENT.sub(" ", src)))
 
@@ -91,9 +105,21 @@
         pdir = man.parent
         in_fuzz = rel.startswith("fuzz/")
         in_bindings = rel.startswith("bindings/")
+        in_alloc = rel == ALLOC_PKG
         lints = t.get("lints")
         if in_fuzz:
             pass  # cargo-fuzz crate: not a workspace member; source scan still applies
+        elif in_alloc:
+            # CONSTITUTION 3: unsafe_code lowered to exactly "deny", so that only sys.rs can allow it.
+            want = json.loads(json.dumps(wlints))
+            got = json.loads(json.dumps(lints if isinstance(lints, dict) else {}))
+            uc = got.get("rust", {}).pop("unsafe_code", None)
+            want.get("rust", {}).pop("unsafe_code", None)
+            if uc != "deny" or got != want:
+                r.add(f"{rel}: jpdf-alloc lints must equal the workspace lints except rust.unsafe_code = \"deny\"")
+            if "build" in t["package"] or (pdir / "build.rs").exists() or "proc-macro" in t.get("lib", {}) \
+                    or "path" in t.get("lib", {}):
+                r.add(f"{rel}: jpdf-alloc has no build script, no proc-macro and no [lib] path")
         elif in_bindings and lints and lints != {"workspace": True}:
             # Binding generators emit unsafe glue; only unsafe_code may be lowered to deny/allow.
             want = json.loads(json.dumps(wlints))
@@ -108,8 +134,10 @@
             continue
         roots = [pdir / "src/lib.rs", pdir / "src/main.rs", *sorted((pdir / "src/bin").glob("*.rs"))]
         for cr in roots:
-            if cr.exists() and "#![forbid(unsafe_code)]" not in cr.read_text():
-                r.add(f"{cr.relative_to(root)}: missing #![forbid(unsafe_code)]")
+            attr = "#![deny(unsafe_code)]" if cr.relative_to(root).as_posix() == ALLOC_LIB and in_alloc \
+                else "#![forbid(unsafe_code)]"
+            if cr.exists() and attr not in cr.read_text():
+                r.add(f"{cr.relative_to(root)}: missing {attr}")
 
 
 def issue_open(n: int) -> bool | None:
@@ -130,11 +158,15 @@
         rel = f.relative_to(root).as_posix()
         src = f.read_text("utf-8", "replace")
         code = strip_rust(src)
+        alloc = rel == ALLOC_UNSAFE and is_protected(rel, protected_list())
+        if alloc:
+            check_alloc_unsafe(code, r)
         for i, line in enumerate(code.splitlines(), 1):
-            if _UNSAFE.search(line):
+            if _UNSAFE.search(line) and not alloc:
                 r.add(f"{rel}:{i}: `unsafe` is forbidden in first-party code")
             for m in _ALLOW.finditer(line):
-                bad = [n for n in re.findall(r"[a-z_]+", m.group(2)) if n in DENIED]
+                bad = [n for n in re.findall(r"[a-z_]+", m.group(2))
+                       if n in DENIED and not (alloc and n == "unsafe_code")]
                 if bad:
                     r.add(f"{rel}:{i}: relaxing denied lint(s) {bad}")
         for m in _IGNORE.finditer(src):
@@ -157,6 +189,26 @@
                 r.add(f"{f.relative_to(root)}:{i}: forbidden web API (eval/innerHTML/dangerouslySetInnerHTML)")
 
 
+def check_alloc_unsafe(code: str, r: Report) -> None:
+    """The allocator exception's file (CONSTITUTION 3) holds a `GlobalAlloc` over `System` and its
+    counters only: every `unsafe` in one of the _ALLOC_OK forms; no FFI, linker attributes, code
+    inclusion, macros or modules; at most ALLOC_MAX_LINES non-blank lines of code."""
+    lines = code.splitlines()
+    for i, line in enumerate(lines, 1):
+        for m in _ALLOC_BAD.finditer(line):
+            r.add(f"{ALLOC_UNSAFE}:{i}: `{m.group(0)}` is not allowed in the allocator exception")
+    for m in _UNSAFE.finditer(code):
+        if not _ALLOC_OK.match(code, m.start()):
+            i = code.count("\n", 0, m.start()) + 1
+            r.add(f"{ALLOC_UNSAFE}:{i}: `unsafe` here is not the GlobalAlloc impl, one of its methods, or a "
+                  f"block forwarding to System")
+    if len(re.findall(r"\bunsafe\s+impl\b", code)) > 1:
+        r.add(f"{ALLOC_UNSAFE}: more than one `unsafe impl`")
+    n = sum(1 for line in lines if line.strip())
+    if n > ALLOC_MAX_LINES:
+        r.add(f"{ALLOC_UNSAFE}: {n} lines of code, over the allocator exception's {ALLOC_MAX_LINES}")
+
+
 def check_specs(root: Path, r: Report):
     sd = root / "specs"
     if not sd.exists():
```

What it accepts and rejects:

| Where | Today | Proposed |
|---|---|---|
| `crates/jpdf-alloc/src/sys.rs`, listed in the judge's own `protected.txt` | every `unsafe` and `allow(unsafe_code)` reported | `unsafe` accepted only at the start of `unsafe impl GlobalAlloc for CappedAlloc {`, `unsafe fn alloc\|alloc_zeroed\|dealloc\|realloc(`, or a block `unsafe { System.<one of those>(<plain variables>) }`; `allow(unsafe_code)` accepted; any `extern`, `asm!`/`global_asm!`, `no_mangle`, `export_name`, `link_section`, `#[link`, `include!`/`include_str!`/`include_bytes!`, `#[path`, `macro_rules!` or `mod` reported; a second `unsafe impl` reported; more than 150 non-blank lines after comments and strings are stripped reported; other denied lints' `allow` still reported |
| the same path while `protected.txt` doesn't list it | reported | reported, as today |
| any other `.rs` file, in `jpdf-alloc` or not (a `sys.rs` in another crate, `jpdf-alloc/tests/`, its `lib.rs`) | reported | reported, as today |
| `crates/jpdf-alloc/Cargo.toml` | must be `[lints] workspace = true` | must be the workspace lints with `rust.unsafe_code` exactly `"deny"`; no `build` key, no `build.rs`, no `[lib] proc-macro` or `[lib] path` |
| `crates/jpdf-alloc/src/lib.rs` | `#![forbid(unsafe_code)]` | `#![deny(unsafe_code)]` (a crate root that forbids it can't compile a module that allows it); its `main.rs` or `src/bin/*.rs`, if any, still need `forbid` |
| workspace lints, every other crate, `bindings/`, `fuzz/`, dependencies | as today | unchanged |

The judge reads `protected.txt` from its own checkout of the base commit (AUTOMATION.md §6.3),
so a PR can't make the exemption apply by editing the list, and the protected-path check
(`check_protected_signatures`) refuses any PR that changes `sys.rs` without the owner's
signatures. The form check is a second layer: it stops an owner commit from carrying, by
mistake, more than the exception allows.

**What the check can't see.** It reads text, not types. Within the allowed forms, a block can
pass a variable holding a wrong pointer or layout to `System` (for example
`let p = null_mut(); unsafe { System.dealloc(p, layout) }`), and an `unsafe fn alloc(` outside
the impl passes the form test (its body's unsafe operations still need allowed blocks: edition
2024 warns on an unsafe operation outside an `unsafe {}` block, `unsafe_op_in_unsafe_fn`, and
`clippy -D warnings` makes that an error). Those are the owner's review of the one file,
which only the owner can change. Safe code in the file can still panic, and a global allocator
that unwinds is undefined behavior: the draft below uses only atomics and checked or wrapping
arithmetic, and the workspace lints (`arithmetic_side_effects`, `indexing_slicing`, `panic`,
`unwrap_used`, `expect_used`) apply to it as to every crate.

### 4. The crate skeleton (non-protected, same commit)

So the owner's `sys.rs` is compiled and linted by CI from the start, the commit also adds the
crate and makes it a workspace member. Task 7 then adds tests, the `Gauge` impl (with the
`jpdf-mem` dependency) and the jpdf-cli installation, all in safe code.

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

`crates/jpdf-alloc/src/lib.rs`:

<!-- BEGIN lib.rs -->
```rust
//! `jpdf-alloc`: the counting and capping global allocator (ADR 0017 §1, P8). Its
//! `GlobalAlloc` impl is in `sys.rs`, the one file where CONSTITUTION 3 allows `unsafe`; the rest
//! of the crate is safe code, which `deny(unsafe_code)` and the judge keep that way.
#![deny(unsafe_code)]

mod sys;

pub use sys::CappedAlloc;
```
<!-- END lib.rs -->

`crates/jpdf-alloc/src/sys.rs` (the owner's file; agents don't write it):

<!-- BEGIN sys.rs -->
```rust
//! The global allocator's counter and cap (ADR 0017 §1): the only hand-written `unsafe` in jpdf
//! (CONSTITUTION 3). PROTECTED: only the owner changes this file, and the judge accepts `unsafe`
//! here only in the forms ops/judge/policy.py lists. Every method passes its own arguments to the
//! same method of `std::alloc::System`. The counting around it must never panic (a global
//! allocator that unwinds is undefined behavior), so it uses only atomics and checked or
//! wrapping arithmetic.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Counts the bytes Rust's global allocator hands out (`Layout::size`, so not the C allocator's
/// own overhead) and refuses, by returning null, a request that would take the count past its
/// cap (ADR 0017 §1). Installed with `#[global_allocator]`.
#[derive(Debug)]
pub struct CappedAlloc {
    cap: usize,
    used: AtomicUsize,
    peak: AtomicUsize,
}

impl CappedAlloc {
    /// An allocator that hands out at most `cap` bytes at a time.
    pub const fn new(cap: usize) -> Self {
        Self {
            cap,
            used: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        }
    }

    /// The cap in bytes.
    pub const fn cap(&self) -> usize {
        self.cap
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
    /// the cap or overflow.
    fn charge(&self, bytes: usize) -> bool {
        let cap = self.cap;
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

### 5. Docs that would be false after the apply (non-protected, same commit)

```diff
--- AUTOMATION.md (§6.3, Checks)
-  - policy: `forbid(unsafe_code)` in every crate root; no `unsafe` token in first-party source;
+  - policy: `forbid(unsafe_code)` in every crate root (`deny` in `crates/jpdf-alloc`, CONSTITUTION 3);
+    no `unsafe` token in first-party source outside the protected `crates/jpdf-alloc/src/sys.rs`;
--- PLAN.md (§1, R1)
-| R1 | **Security first** | Core in Rust, `#![forbid(unsafe_code)]` in every first-party crate. Hard resource limits. No PDF JavaScript execution. Continuous fuzzing. |
+| R1 | **Security first** | Core in Rust, `#![forbid(unsafe_code)]` in every first-party crate except the allocator counter (CONSTITUTION 3). Hard resource limits. No PDF JavaScript execution. Continuous fuzzing. |
```

AUTOMATION.md §6.5's "Block: adding `unsafe`" stays true: the guard still blocks it, and the
one file that holds it is protected.

## Apply steps (the owner, one signed commit)

1. On a branch from main, make every change of sections 1 to 5: `CONSTITUTION.md`;
   `ops/judge/protected.txt` (or copy `ops/proposals/allocator-exception/protected.txt` over
   it); `.claude/hooks/guard.py` (the `PROTECTED` line and the self-test case);
   `ops/judge/policy.py` (or copy `ops/proposals/allocator-exception/policy.py` over it); the
   three crate files from the blocks above, the workspace member, `Cargo.lock`; the two doc
   lines.
2. Run, from the repo root:
   - `python3 .claude/hooks/guard.py --selftest` (all pass, including the new case);
   - `/opt/homebrew/bin/python3.14 -I ops/judge/selftest.py` (all pass);
   - `/opt/homebrew/bin/python3.14 -I ops/proposals/allocator-exception/test-policy.py` (all
     pass against the live `ops/judge/policy.py`, now the proposed one);
   - `/opt/homebrew/bin/python3.14 -I ops/judge/policy.py --root .` (PASS);
   - `cargo fmt --all --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`,
     `cargo nextest run --workspace --locked`.
3. Commit everything in one signed commit (so the judge, the guard and the constitution never
   disagree on main), push, open the PR, and let CI pass.
4. Afterwards (ADR 0014): `test-policy.py` tests a protected file, so it moves to
   `ops/protected-tests/` with a manifest entry once ADR 0014 task 2 (#424) has merged; until
   then it stays here and #424 moves it with the others. Its default target is already the live
   `ops/judge/policy.py`, so it needs no edit when it moves.

## Test plan

`allocator-exception/test-policy.py [--policy PATH] [--protected PATH] [--work DIR]` builds
fixture trees and runs the policy under test on each (`--policy`, default the live
`ops/judge/policy.py`; `--protected`, default the `protected.txt` next to it). It copies the
policy into a scratch judge directory beside the protected list it needs, so a case can run it
with a list that lacks `sys.rs`. The base tree is the repo's root `Cargo.toml` and
`rust-toolchain.toml`, one ordinary crate, and `crates/jpdf-alloc` with the three files above,
read from this document's `BEGIN`/`END` markers, so the files the owner commits are the files
tested. Cases, each with its near miss:

- the base tree passes; `sys.rs` with a `protected.txt` that doesn't list it fails as today;
- `sys.rs`'s text in `crates/x/src/sys.rs`, `crates/jpdf-alloc/src/other.rs` and
  `crates/jpdf-alloc/tests/t.rs` is reported; an `unsafe` block and an `allow(unsafe_code)` in
  `jpdf-alloc`'s `lib.rs` are reported; `allow(clippy::unwrap_used)` in `sys.rs` is reported;
- each `_ALLOC_BAD` token added to `sys.rs` is reported by name, and the same tokens in a
  comment or a string, or as parts of longer words (`external`, `module`), are not;
- each `unsafe` form outside `_ALLOC_OK` is reported (a block with an expression argument, a
  block with a statement, another unsafe call, an `unsafe fn` with another name, `unsafe impl
  Send`, `unsafe trait`, `unsafe extern`, an `unsafe(no_mangle)` attribute), a second `unsafe
  impl GlobalAlloc` is reported, and the allowed forms written with a trailing comma or without
  spaces pass;
- `sys.rs` padded to exactly 150 lines of code passes, also with 20 extra comment lines and
  blank lines; 151 fails;
- `jpdf-alloc`'s `Cargo.toml` with `unsafe_code` `"allow"`, `"forbid"`, `workspace = true`, no
  `[lints]`, or a clippy lint missing fails; a `build.rs`, a `build` key, `[lib] proc-macro`,
  and `[lib] path` each fail;
- `jpdf-alloc`'s `lib.rs` with `forbid` instead of `deny` fails; an ordinary crate whose root
  has `deny` fails; a `src/main.rs` in `jpdf-alloc` with only `deny` fails;
- the workspace's `unsafe_code` at `"deny"` still fails.

### Results (2026-11-28, macOS, `/opt/homebrew/bin/python3.14 -I`)

| Run | Result |
|---|---|
| `test-policy.py --policy ops/proposals/allocator-exception/policy.py` | 70/70 pass |
| `test-policy.py --policy ops/judge/policy.py --protected ops/proposals/allocator-exception/protected.txt` (today's policy) | 12/70 pass: the cases that are reported today too; the base tree and every case that needs the exception, or one of its new messages, fail on purpose |
| 35 hand mutants of the proposed `policy.py` (the protected-list condition, the form check's call, the line cap and its `>`, `deny` against `allow`/`forbid`, the lint equality, each manifest term, the `allow` exemption, the `unsafe impl` count, each part of `_ALLOC_OK`, the root attribute both ways, each `_ALLOC_BAD` alternative) | 35/35 make `test-policy.py` fail |
| `ops/judge/selftest.py`'s `policy_unit` (and the `signed_unit` it calls) from a scratch copy of `ops/judge/` holding the proposed `policy.py` and `protected.txt` | no failures (the full self-test needs `numpy`, which this machine's Pythons lack; the live self-test stops at the same `diff_fraction` import) |
| the proposed `policy.py` on this branch's tree | PASS (no file under `crates/jpdf-alloc/` exists yet) |
| `.claude/hooks/guard.py --selftest` from a scratch copy with the diff of section 2, and the proposed `protected.txt` | 215/215 pass; with today's `protected.txt` it fails `PROTECTED differs from ops/judge/protected.txt`, as it should |
| the safe half of the draft `sys.rs` (everything but the `unsafe impl` block, with `charge` and `release` public) in a scratch crate with the workspace lints, Rust 1.100.0 | `cargo clippy --all-targets -- -D warnings` clean; tests of the cap boundary (at the cap passes, one byte more is refused, a refused charge adds nothing), of `usize` overflow as a refusal, and of 8 threads charging against one cap, pass |

The `unsafe impl` block itself wasn't compiled: agents don't write `unsafe` (CONSTITUTION 3),
and the guard refuses a `.rs` file that holds it. The owner's apply step 2 builds and lints it,
and task 7's tests count it exactly.

## What changes for ADR 0017 task 7 (#516)

Task 7 no longer writes the `GlobalAlloc` impl: the owner's commit has it, with `new`, `cap`,
`used` and `peak`. Task 7 writes the `Gauge` impl in `lib.rs` (safe code: it reads `used`),
the tests ADR 0017's Verification lists (a `harness = false` integration test installs
`CappedAlloc` with `#[global_allocator]`, which needs no `unsafe`, and counts `Vec` and `Box`
allocations exactly; `try_reserve` past the cap returns an error, which is how "refusal at `H` + 1
byte while `H` passes" is reached without `unsafe`), and jpdf-cli's installation and
environment variables. A change it needs in `sys.rs` is a new proposal.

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
