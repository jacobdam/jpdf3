# 0037. Bindings cross a hand-written byte ABI in one protected file each, not a generator runtime

Status: accepted by the owner (ruling on #953, option 4,
https://github.com/jacobdam/jpdf3/issues/953); applied with the CONSTITUTION 3 and 12 amendment,
the judge change and the PLAN §2 edit in the owner PR for #944's follow-ups. No `bindings/`
crate exists yet; the two crates below are built when M4 needs them.

## The problem
CONSTITUTION 3 let `bindings/` crates lower `unsafe_code` because UniFFI and wasm-bindgen emit
unsafe glue. Since #946, CONSTITUTION 8 names `bindings/` as product, so those generators'
runtime crates would ship. The facts on #953:
- **UniFFI** fails rules 8, 9 and 10: its runtime crates contain `unsafe`, every `uniffi*` crate
  is MPL-2.0 (allowed only for tools that never ship), and the imported audits stop at 0.23.0.
- **wasm-bindgen** fails rules 8 and 9: about 87k unaudited lines at 0.2.100, and 0.2.130 adds a
  publisher no imported organisation trusts. Rule 9 lets the owner record trust only at
  `safe-to-run`, never for the product.
- A pure-stream design with no exports (option 2) works for macOS but not well for the web: a
  WASI command that keeps a document open needs a blocking read, which in a browser needs
  SharedArrayBuffer and COOP/COEP headers that GitHub Pages can't set.

## The decision
1. **No generator runtime crate.** PLAN §2 drops UniFFI and wasm-bindgen. Rules 8, 9 and 10 are
   unchanged.
2. **One protected ABI file per binding**, on the allocator precedent (ADR 0017,
   `crates/jpdf-alloc/src/sys.rs`): `bindings/jpdf-ffi/src/abi.rs` exports a C ABI for Swift
   (the macOS XPC helper, later iOS), and `bindings/jpdf-wasm/src/abi.rs` exports the WASM
   functions for the web Worker. Only the owner writes them (CONSTITUTION 12). Each is at most
   150 lines of code and holds only the exported functions and what they need to move bytes:
   allocate a buffer for the caller, free it, call the engine with request bytes, and hand back
   the response bytes. No other `unsafe` is written in `bindings/`.
3. **Every typed value crosses as protocol bytes.** The exports carry only lengths, opaque
   handles and byte buffers of the command/response protocol (PLAN §2.1); the engine decodes
   and validates every request as hostile input (CONSTITUTION 5, R4). The rest of each binding
   crate is safe Rust under `#![forbid(unsafe_code)]`: it turns a request buffer into a call of
   `jpdf-engine`'s protocol entry point and catches panics at the boundary.
4. **The native side is hand-written and thin:** Swift calls the C ABI through a bridging
   header; TypeScript calls the WASM exports directly. Neither holds PDF logic (CONSTITUTION 6).

## What enforces it
- CONSTITUTION 3 names the two files as its exceptions (replacing the generator exception), and
  CONSTITUTION 12, `ops/judge/protected.txt`, `.github/CODEOWNERS` and the guard list them.
- `ops/judge/policy.py`: in `jpdf-ffi` and `jpdf-wasm` only, `unsafe_code` may be lowered to
  exactly `deny` (every other `bindings/` crate takes `[lints] workspace = true` and its roots
  `#![forbid(unsafe_code)]`); the crate root `src/lib.rs` holds `#![deny(unsafe_code)]`; the
  crate has no build script, proc-macro or target `path`; `unsafe` and `allow(unsafe_code)`
  appear only in `abi.rs`, and only while it is protected; `abi.rs` has at most 150 lines of
  code and no `macro_rules!`, `include*!`, `mod`, `#[path]`, `#[link]`, `asm!` (also
  `global_asm!`, `naked_asm!`), `link_section`, `extern crate` or `extern` block (an import).
- The shape of each export (its signature, the buffer discipline) is reviewed by the owner when
  the file is written; the judge checks where the `unsafe` is, not what it does. The judge reads
  only the file's own text, and a macro defined elsewhere could change after that review
  without a signature and expand to code no scan reads (an import can even give it a std
  name), so `abi.rs` calls no macro at all. Attribute and derive macros in it are not read: the
  crate can't define one (no proc-macro target, and attribute `macro_rules!` is unstable on the
  pinned toolchain); the judge (`check_abi_reach`, with `--deps`) refuses any first-party
  proc-macro crate the binding reaches, since none passes admission or is signed; a
  third-party one passes admission; and every attribute in the file is the owner's review.

## Consequences
- PLAN §2's binding crates are `bindings/jpdf-ffi` and `bindings/jpdf-wasm`; R1's iOS and Android
  later reuse the C ABI (Kotlin over JNI or the JVM's foreign function API) instead of UniFFI.
- The protocol schema (PLAN §2.1) becomes the only typed interface, so its versioning and
  encoding are decided before M4 with the first binding (a Design: technical issue then).
- ADR 0022 point 1 named wasm-bindgen's string conversion: strings now cross as UTF-8 bytes,
  which the web side makes with `TextEncoder` (it also turns a lone surrogate into U+FFFD) and
  the engine validates. ADR 0022 carries an amendment note.
