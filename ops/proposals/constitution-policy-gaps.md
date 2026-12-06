# Proposal: protected files looser than the CONSTITUTION (#844)

Status: **applied** (1B, 2A, 3B, 4B) in 7dcb6c7 (PR #855, 2026-12-05).
Proposed for #844 (the 2026-12-05 contradiction sweep; `security`, `sev:low`),
2026-12-05, checked against main at 6b37830. Every change below touches a protected path
(CONSTITUTION 12), so the owner applies the chosen options with signed commits. Each item has two
ways out: (A) narrow the protected file to the rule as written, or (B) amend the rule with an
explicit exception. Which one, per item, is the owner's choice; this file only recommends.
Since #946 (2026-12-06, #944), rules 8, 9 and 11 bind the product only: the rule 8 and 11 text
quoted below is history, and item 3's case against a tools carve-out was overruled by the owner
there. The "Out of scope" note on `bindings/` is #953.

Nothing found here reaches a shipped artifact today: the root `Cargo.lock` holds two
third-party packages (adler2 2.0.1, miniz_oxide 0.8.9), both free of `unsafe` by the judge's
own scan and licensed `0BSD OR MIT OR Apache-2.0` and `MIT OR Zlib OR Apache-2.0`. The gaps
are policy that would let a future change through without the owner seeing the rule bend.

## Item 1. CONSTITUTION 8 vs `ops/judge/unsafe-allowlist.txt`

**Problem.** Rule 8 allows `unsafe` in the dependency tree only for "RustCrypto cryptographic
primitives listed in `ops/judge/unsafe-allowlist.txt`". The list (owner's bootstrap, e702000)
also has `subtle github.com/dalek-cryptography/` (crates.io gives its repository as
`https://github.com/dalek-cryptography/subtle`, not RustCrypto), and `zeroize` and
`cpufeatures` (RustCrypto/utils: memory wiping and CPU feature detection, not primitives).
`check_deps` in `ops/judge/policy.py` accepts a listed name whose crates.io `repository`
contains the given prefix (default `github.com/rustcrypto/`).

The issue's three names undercount: read strictly, "primitives" also excludes the trait crates
(`cipher`, `crypto-common`, `digest`, `signature`, `elliptic-curve`), the buffer helpers
(`block-buffer`, `block-padding`, `inout`) and the encodings (`der`, `spki`, `pkcs8`,
`const-oid`, `x509-cert`, `cms`). The list is "RustCrypto crates a crypto adapter needs, plus
`subtle`", which is broader than the rule's text.

**Reach.** None. `cargo tree -i <name> -e normal --workspace --offline`, for each of the
three, finds no such package, and no name on the allowlist appears in `Cargo.lock` or
`fuzz/Cargo.lock`. ADR 0016 rejected every RustCrypto candidate (unsafe in generic-array,
hybrid-array, libc; missing imported audits) and chose our own crypto (#455, #456), so the
allowlist is dormant. The three names would arrive with any RustCrypto adapter (crates.io
manifests): `subtle` through `digest`'s `mac` feature (so `hmac`), `rsa`, `crypto-bigint` and
`elliptic-curve`; `zeroize` through `rsa` and `elliptic-curve` (optional in `aes`, `cipher`,
`der`, `crypto-bigint`); `cpufeatures` through `sha1`, `sha2` and `aes`.

**(A) Narrow the allowlist.** Remove the three lines:
```
-cpufeatures
-subtle github.com/dalek-cryptography/
-zeroize
```
Breaks nothing today. It does close the RustCrypto route ADR 0016 keeps open ("if imported
audits for a RustCrypto graph appear, an adapter can replace our code"): `hmac`, `sha1`,
`sha2`, `aes`, `rsa` and the curves could not be admitted without the owner re-adding them. A
strict reading would also drop the trait and encoding crates above; this option leaves them,
since without them no RustCrypto crate passes at all and the list would have no purpose.

**(B) Amend rule 8** to say what the list is:
```
-8. **No `unsafe` anywhere in the dependency tree.** Sole exception: RustCrypto cryptographic
-   primitives listed in `ops/judge/unsafe-allowlist.txt`.
+8. **No `unsafe` anywhere in the dependency tree.** Sole exception: the crates listed in
+   `ops/judge/unsafe-allowlist.txt`: RustCrypto cryptographic primitives and the RustCrypto
+   trait, encoding and utility crates they depend on, plus `subtle` (dalek-cryptography), each
+   pinned to its repository.
```
and the allowlist's header comment to match (`# Only RustCrypto cryptographic primitives`
becomes `# RustCrypto crates and subtle (CONSTITUTION 8)`). No other file changes.

**Recommendation: B.** The list is the owner's own and coherent; the rule's wording is what
lags. A is safe today only because the list is unused, and it would break the one purpose the
list has. Every entry still needs an imported audit (rule 9) and the repository prefix.

## Item 2. CONSTITUTION 10 vs `deny.toml` `[licenses] allow`

**Problem.** `deny.toml` (owner's bootstrap, e702000, unchanged since) allows
`Apache-2.0 WITH LLVM-exception`, which is in neither of rule 10's lists, and `OFL-1.1` for
every crate, where rule 10 allows it "for fonts only". The judge runs `cargo deny check` with
it on every PR (`.github/workflows/ci.yml`, job `policy`), and `cargo xtask admit` uses it, so
a crate under either license passes admission's license step. `apps/web` is already stricter:
`apps/web/scripts/licenses-lib.mjs` has neither in `STRICT` and rejects any `WITH`
expression (its test lists `Apache-2.0 WITH LLVM-exception` as failing).

**Reach.** None. By `cargo metadata --locked` the root graph's only licenses are the two
expressions above; no package uses either entry. (cargo-deny isn't installed on the machine
this was written on, so `cargo deny list` wasn't run; the metadata is what it reads.) The fuzz
project isn't checked by `deny.toml` at all (item 3).

**(A) Narrow `deny.toml`:**
```
-allow = ["MIT", "Apache-2.0", "Apache-2.0 WITH LLVM-exception", "BSD-2-Clause", "BSD-3-Clause",
-         "Zlib", "ISC", "Unicode-3.0", "OFL-1.1"]
+allow = ["MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "Zlib", "ISC", "Unicode-3.0"]
 confidence-threshold = 0.9
+
+# OFL-1.1 is for fonts only (CONSTITUTION 10): one entry per font crate the owner admits, e.g.
+# [[licenses.exceptions]]
+# crate = "<font crate>"
+# allow = ["OFL-1.1"]
```
Breaks nothing today. A future crate licensed only under one of the two fails `cargo deny`
(as rule 10 says it should); one with an `OR MIT` alternative still passes. Font crates then
need a named exception, which is the owner's per-crate call that rule 10 implies. Follow-up
for an agent PR (not protected): `specs/tooling/admit.md` line 146 says `deny.toml` allows
OFL-1.1 for every crate since it can't tell a font from code, and the doc comment on
`deny_result` in `xtask/src/admit.rs` says OFL-1.1 is "allowed for fonts only, which
`deny.toml` can't tell"; both go stale under A. The by-hand note stays useful for candidates.

**(B) Amend rule 10:**
```
-10. **Licenses:** MIT, Apache-2.0, BSD-2/3-Clause, Zlib, ISC, Unicode-3.0; OFL-1.1 for fonts only.
+10. **Licenses:** MIT, Apache-2.0 (also `WITH LLVM-exception`), BSD-2/3-Clause, Zlib, ISC,
+    Unicode-3.0; OFL-1.1 for fonts only, which `deny.toml` can't tell from code, so it is
+    checked by hand when a crate is admitted.
```
If the web tree is to match, `apps/web/scripts/licenses-lib.mjs` needs more than a new
`STRICT` entry: `licenseOk` (line 64) rejects any expression containing `WITH` before it looks
in `STRICT`, so its parser has to accept that one `WITH` form too.

**Recommendation: A.** Nothing uses either entry, and the web check already follows the strict
reading. Both options keep a by-hand step per font crate; A moves it from a note at admission
into a named `deny.toml` exception, which the owner writes with signed commits and the judge
then enforces, where under B any crate's OFL-1.1 passes `cargo deny` and only a reader of the
note stops it. If the owner wants LLVM-exception for a known future crate, take A for OFL-1.1
and B's first line only.

## Item 3. CONSTITUTION 8 and 11 vs the fuzz project

**Problem.** `fuzz/` uses `libfuzzer-sys` directly (`fuzz_target!`), not through a
`jpdf-traits` adapter (rule 11), and its graph has `unsafe` (rule 8). ADR 0005 and P3 justify
it as "outside the root workspace with its own lockfile". Rule 10 has a tool-only exception
(NCSA is in it for exactly this crate, PR #95); rules 8 and 11 have none.

Correction to the issue: ADR 0005 and `docs/PRINCIPLES.md` are not protected. The protected
files that require or allow the fuzz project are `ops/judge/CONTRACT.md` §3 ("`fuzz/` is a
cargo-fuzz project"; there is no cargo-fuzz target without `libfuzzer-sys`), the nightly
"Fuzz" step in `.github/workflows/ci.yml`, and `ops/judge/policy.py`, whose `check_deps` reads
only the root `cargo metadata` and whose `check_packages` skips `fuzz/` (`in_fuzz`). The gap
is also wider than one crate: the judge's own `scan_dep`, run over `fuzz/Cargo.lock`'s 12
third-party packages, finds `unsafe` in 9 (arbitrary, cc, find-msvc-tools, getrandom,
jobserver, libc, libfuzzer-sys, r-efi, shlex).

**Reach.** None shipped: no root workspace member depends on `fuzz/`, and the 9 packages
with `unsafe` (and cfg-if) are not in `Cargo.lock`; the two lockfiles share only adler2 2.0.1,
miniz_oxide 0.8.9 and our own path crates. The fuzz binaries run on the judge and on agent
machines with hostile inputs, so the graph is in the trusted tool chain, as `cargo` is.

**(A) Narrow to the rules.** Drop cargo-fuzz: delete CONTRACT §3 and the nightly "Fuzz" step,
and delete `fuzz/` (agent PR). Breaks the nightly fuzz gate and the per-PR fuzz run
(`cargo xtask ci linux`, PLAN §6.3), the main check that hostile input never panics or hangs
(rule 5). A coverage-guided replacement without `libfuzzer-sys` means writing our own
instrumentation runtime, which needs `unsafe` itself. Not a realistic option.

**(B) Amend rules 8 and 11** with a tool exception scoped to the one project:
```
-8. **No `unsafe` anywhere in the dependency tree.** Sole exception: RustCrypto cryptographic
-   primitives listed in `ops/judge/unsafe-allowlist.txt`.
+8. **No `unsafe` anywhere in the dependency tree.** Exceptions: RustCrypto cryptographic
+   primitives listed in `ops/judge/unsafe-allowlist.txt`; and the dependency tree of the
+   cargo-fuzz project `fuzz/`, which is outside the root workspace, has its own lockfile and
+   never ends up in a shipped artifact (ADR 0005). Its own source has no `unsafe` (rule 3).
 ...
 11. Third-party crates are used only through `jpdf-traits` adapters in `jpdf-backends`. If a
-    crate fails admission, write our own implementation behind the trait.
+    crate fails admission, write our own implementation behind the trait. Exception: `fuzz/`
+    uses `libfuzzer-sys` directly (rule 8's exception).
```
(If item 1 takes B too, the two rule 8 diffs merge: the first exception reads as item 1's.)
No other file changes; the judge already behaves this way.

**Recommendation: B.** The owner's CONTRACT requires cargo-fuzz, so the exception exists in
fact; B writes it down with its bounds (named project, own lockfile, nothing shipped) instead
of a general "tools" carve-out that `tools/*` or `xtask`, which are root members, could later
claim.

## Item 4. CONSTITUTION 5 vs CONSTITUTION 3 and `crates/jpdf-alloc/src/sys.rs`

**Problem.** Rule 5: "Never `allow(...)` a denied lint." Rule 3 lowers `unsafe_code` to `deny`
in `crates/jpdf-alloc` "so that its file `src/sys.rs` can hold" the allocator's `unsafe`.
`sys.rs` line 7 is `#![allow(unsafe_code)]` under `lib.rs`'s `#![deny(unsafe_code)]` and the
crate's `[lints.rust] unsafe_code = "deny"`. `ops/judge/policy.py` `check_sources` accepts it:
line 365, `if n in DENIED and not (alloc and n == "unsafe_code")`, where `alloc` (line 354)
holds only for `crates/jpdf-alloc/src/sys.rs` while `protected.txt` lists it. The
allocator-exception test (`ops/proposals/allocator-exception/test-policy.py`, "allow(unsafe_code)
in sys.rs (near miss)") asserts the pass.

Correction to the issue's framing: the conflict is inside the CONSTITUTION, between two rules,
not between a protected file and a rule. No change to protected files alone satisfies both:
removing the attribute from `sys.rs` makes the crate fail to compile (each `unsafe` is a
`deny(unsafe_code)` error) and takes `jpdf-cli`'s `CappedAlloc` (#516) with it.

**(A) Move the lift out of source** into the crate's `Cargo.toml`; every file but `lib.rs` and
`sys.rs` keeps `#![forbid(unsafe_code)]`. PR 1, signed (rule 3 and the judge):
```
 CONSTITUTION.md, rule 3
-   lowers it to `deny` so that its file `src/sys.rs` can hold the global allocator's counter
+   sets it to `allow` in its `Cargo.toml`, with no `unsafe_code` attribute in `src/lib.rs`
+   and `#![forbid(unsafe_code)]` in every other file but `src/sys.rs`, so that `src/sys.rs`
+   can hold the global allocator's counter
 ops/judge/policy.py
-ALLOC_DENY = "#![deny(unsafe_code)]"
-ALLOC_LIB_CODE = [ALLOC_DENY, "mod safe;", "mod sys;", "pub use sys::CappedAlloc;"]
+ALLOC_LIB_CODE = ["mod safe;", "mod sys;", "pub use sys::CappedAlloc;"]
 ...
-            if uc != "deny" or got != want:
+            if uc != "allow" or got != want:
 ...
         for cr in roots:
-            attr = ALLOC_DENY if cr.relative_to(root).as_posix() == ALLOC_LIB and in_alloc \
-                else "#![forbid(unsafe_code)]"
+            if in_alloc and cr.relative_to(root).as_posix() == ALLOC_LIB:
+                continue  # no unsafe_code attribute (CONSTITUTION 3); check_alloc_crate pins it
+            attr = "#![forbid(unsafe_code)]"
 ...
-                           if n in DENIED and not (alloc and n == "unsafe_code")]
+                           if n in DENIED]
```
plus wording only in the same file: the message after `uc != "allow"` says `"allow"`, and the
comments that say the crate "only denies" or lowers `unsafe_code` to `"deny"` (lines 59, 306
and 428) say it allows it. lib.rs must skip the root-attribute check, not take `forbid`:
a crate-root `forbid` can't be lifted by the Cargo `allow` or by `sys.rs`, so every `unsafe`
there would be a hard error. Not protected, in the same PR: the `Cargo.toml`, `lib.rs` and
`sys.rs` blocks of `ops/proposals/allocator-exception.md` (the fixtures `test-policy.py`
builds) take PR 2's forms (the `sys.rs` block loses its `#![allow(unsafe_code)]`), and its
cases that assume `deny` flip (for example "allow(unsafe_code) in sys.rs (near miss)" now
fails). PR 2, signed (`sys.rs` is protected), after PR 1 merges:
```
 crates/jpdf-alloc/Cargo.toml
-unsafe_code = "deny"
+unsafe_code = "allow"
 crates/jpdf-alloc/src/lib.rs
-#![deny(unsafe_code)]
 crates/jpdf-alloc/src/sys.rs
-#![allow(unsafe_code)]
```
with the comments above `unsafe_code` in `Cargo.toml` and at the top of `lib.rs` reworded to
match. Two PRs because the judge grades a PR with the base commit's `policy.py` (Test plan):
one PR would be red, since main's `policy.py` rejects `unsafe_code = "allow"` (line 311),
wants `#![deny(unsafe_code)]` in `lib.rs` (line 331) and wants `lib.rs`'s code to start with
`ALLOC_LIB_CODE` (line 439). Between the merges, main's own crate fails main's new
`policy.py`, so every other PR's judge is red until PR 2 lands; PR 2 goes next.

A meets rule 5's letter only (a Cargo `allow` is still an allow), and it is weaker: `lib.rs`
would be guarded against `unsafe` by the judge's text check alone instead of by the compiler.
Not recommended. (`#[expect(unsafe_code)]` instead of `allow` would game the wording; rejected.)

**(B) Amend rule 5:**
```
-   input-derived data. Never `allow(...)` a denied lint.
+   input-derived data. Never `allow(...)` a denied lint, except as rule 3 allows.
```
No other file changes. "As rule 3 allows" covers both of its exceptions: `sys.rs`'s
`#![allow(unsafe_code)]`, and the `bindings/` crates, whose `Cargo.toml` may set
`unsafe_code = "allow"` (`policy.py` lines 317-324 accept it).

**Recommendation: B.** It records what rule 3 already decided, and the judge already enforces
exactly that scope.

## Out of scope, noted
Rule 3 lets `bindings/` crates emit UniFFI/wasm-bindgen glue, but those generators' runtime
crates contain `unsafe` and would ship, which rule 8 forbids. No `bindings/` directory exists
yet; the owner may want rule 8's exception to name them when it does.

## Test plan
The judge on the owner's PR does not test the applied protected files: it checks out the PR's
base commit (`JUDGE_REF`, `.github/workflows/ci.yml` line 22), runs that copy's `policy.py`,
which reads the allowlist next to itself, and copies `deny.toml` from it over the PR's
("Pin protected config from the judge copy", lines 168-173). So a green judge on items 1 A and
2 A proves nothing, and a change takes effect for the PRs after it merges. The steps below run
locally on a checkout of the applied tree (item 4 A: step 4 after PR 1, the rest after PR 2,
since step 1 fails between them); each passes on main today (2026-12-05).
1. `python3 -I ops/judge/policy.py --root . --deps` prints `## Policy: PASS` (items 1, 4; with
   item 4 A it also proves the moved lift is accepted). Its `--deps` step is the judge's
   `unsafe` scan of the root graph against the allowlist.
2. `python3 -I ops/judge/selftest.py` ends `judge selftest: PASS (0 failures)`.
3. `cargo xtask protected-tests` passes (`dep-scan-every-file` uses its own test allowlist, so
   item 1 A doesn't affect it).
4. `python3 -I ops/proposals/allocator-exception/test-policy.py --policy ops/judge/policy.py`
   prints `test-policy: 192/192 passed` today; `cargo xtask protected-tests` doesn't run it
   (no entry in `ops/protected-tests/manifest.toml`). Item 4 A: it must pass after its fixture
   source (the `allocator-exception.md` blocks) and cases are updated in PR 1; the count may
   change.
5. Item 2 A: `cargo install cargo-deny --locked` if missing, then `cargo deny check` passes
   with `licenses ok`. Two negative checks, each `cargo xtask admit <crate>@<version> --work
   <scratch>` (it uses the working tree's `deny.toml`): a candidate licensed only
   `Apache-2.0 WITH LLVM-exception`, and a non-font crate licensed only `OFL-1.1`; each now
   reports a `deny` rejection naming `licenses`.
6. Item 4 A only, after PR 2: `cargo build -p jpdf-alloc -p jpdf-cli` and
   `cargo xtask ci linux` pass.

## Risk if not applied
Low, as graded. Items 1 and 2: an admission could pass on an allowlisted `subtle` or an
LLVM-exception or non-font OFL crate while the rule says no, and an agent reading only the
rule couldn't tell whether that's allowed. Items 3 and 4: agents keep working under exceptions
the CONSTITUTION doesn't state, so a sweep or audit re-files the same contradiction, and a
rule read literally (rule 5 by a reviewer, rule 8 by an audit) flags code the owner approved.

## Undo
Every item is independent and touches only the files named in it. Items 1 to 3, and 4 B:
revert the owner's commit. Item 4 A: revert PR 1 first, then PR 2, for the same reason it lands
in two (the judge grades each revert with the base's `policy.py`): reverting PR 2 first would
be graded by PR 1's `policy.py`, which rejects the `deny` form it restores. Between the two
reverts other PRs' judge is red again, so the second goes next.
