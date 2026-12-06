# Proposal: scope the dependency rules (CONSTITUTION 8, 9, 11) by what ships

Status: **proposed** for #944 by the owner's interactive session, 2026-12-06. Not applied. It touches
`CONSTITUTION.md`, `ops/judge/policy.py`, `supply-chain/` and `ops/protected-tests/` (all
protected, CONSTITUTION 12), and, after the apply, AUTOMATION.md §6.4, PLAN.md §3 and
specs/tooling/admit.md (not protected). Files: this text, `tooling-deps/policy.diff` (the exact
change to `ops/judge/policy.py`), `tooling-deps/policy.py` (main's file with the diff applied) and
`tooling-deps/test-tooling-deps.py` (its test).

## Problem

CONSTITUTION 8 to 11 were written for the product's backends (PLAN §3, R9). Of these, only
rule 10 separates code that ships from test and build tools. Rules 8, 9 and 11 apply to every
package in the workspace graph. As a result, `tools/`, `xtask` and test code can use no
third-party crate except the product's own `miniz_oxide` adapter: `Cargo.lock` lists only
`adler2`, `miniz_oxide` and first-party packages.

Evidence:
- PR #942 adds about 975 lines (a reader and its tests) of hand-written zip parsing for
  `tools/corpus`, which never ships. ADR 0023 cites rule 11 ("None is in PLAN §3 or admitted"),
  and `tools/corpus/Cargo.toml` cites rule 11 for using `miniz_oxide` only through the product
  adapter.
- Rule 11's mechanism, "an adapter in `jpdf-backends`", would put a product trait in the
  engine's backend crate for every tooling need, such as argument parsing, JSON or zip.
- CLAUDE.md says "`thiserror` enums per crate", but `thiserror` can't be admitted (below).
  Every crate hand-writes its error impls.

### What admission says today (`cargo xtask admit`, 2026-12-06, latest versions)

| Crate | deny (rule 10) | `unsafe` (rule 8) | vet (rule 9) | build-time |
|---|---|---|---|---|
| `anyhow@1.0.105` | ok | rejected (itself) | rejected | rejected |
| `thiserror@2.0.21` | ok | rejected (`proc-macro2`, `syn`, `unicode-ident`) | rejected | rejected |
| `serde@1.0.229` | ok | rejected (5 crates) | rejected | rejected |
| `serde_json@1.0.154` | ok | rejected (9 crates, incl. `memchr`, `itoa`) | rejected | rejected |
| `clap@4.6.10` | ok | rejected (9 crates, incl. `windows-sys`) | rejected | ok |
| `zip@9.9.0` | rejected (`libbz2-rs-sys`, `ppmd-rust`) | rejected (49+ crates) | rejected | – |
| `ureq@3.6.0` | rejected (`webpki-roots`) | rejected (31 crates, incl. `ring`, `aws-lc-sys`) | rejected | – |

Relaxing rule 8 alone would not admit any of them. Rule 9 rejects all of them as well, even
under cargo vet's `safe-to-run` criterion. The imported audits do cover these crates, but only
at older versions (for example, `anyhow` up to 1.0.103 and `serde` up to 1.0.219). Mozilla and
Bytecode Alliance cover the newer releases through *trusted-publisher* entries for their
authors (`dtolnay`, `epage`, `BurntSushi`, `kennykerr`), and `cargo vet` doesn't import trust
entries. Pinning old versions fails too: semver requirements between crates refuse the
downgrades, and some crates (`thiserror` 2.x, `clap_derive`, the `anstyle` family) have no
imported audit at any version.

Checked by hand: a probe depending on `anyhow`, `thiserror`, `serde` (derive), `serde_json` and
`clap` (derive) at their latest versions passes `cargo vet` (31 crates fully audited) once its
policy is `criteria = "safe-to-run"` and `supply-chain/audits.toml` holds 26 `[[trusted.*]]`
entries, each `criteria = "safe-to-run"`, for exactly those four publishers. All four are trusted
by both Mozilla and Bytecode Alliance (and `kennykerr` also by Zcash).

## Why the rules differ

- **Rule 8 (no `unsafe`) is about memory safety on users' machines.** The product is the code
  that runs there: the apps' engine (`crates/`, `bindings/`) and `jpdf-cli`, which will ship to
  users later. A memory bug in one of its dependencies becomes a vulnerability for users
  opening hostile PDFs. A tool that never reaches users is tooling, even when it reads
  downloaded data (`tools/corpus`, `tools/arlington`). A bug there reaches the build machine,
  not users. That risk is accepted and stated under "Not covered": the PDF parsing those tools
  trigger runs in our own engine, and rule 9 still guards the build machine against untrusted
  crates. The judge pins `jpdf-cli` by package name and directory,
  so moving or renaming it can't turn it into tooling.
- **Rule 9 (audits) is about trusting code at all, and that has nothing to do with shipping.**
  Build scripts and proc-macros run at compile time. Tooling and test binaries run on the Mac
  mini and in CI, next to the GitHub token and push rights, with no sandbox yet (AUTOMATION
  §6.6). An unguarded tooling graph would also be the easiest target for a prompt injection
  ("just add crate X to the bench tool"; CONSTITUTION 1). So rule 9 keeps covering
  everything, and only its *criterion* changes for tooling: cargo vet's own split is
  `safe-to-deploy` for what ships and `safe-to-run` for code that is only built and run
  locally (cargo vet already applies `safe-to-run` to dev-dependencies by default).
  Agents still never record audits or trust. The owner records `safe-to-run` trust, limited to
  publishers that the imported organisations already trust.
- **Rule 11 (adapters) is the product's replaceable-backend design.** It has no meaning for a
  tool.

## Options

**A (recommended): scope all three.** Rules 8 and 11 apply to the product. Rule 9 applies
everywhere, with `safe-to-run` for tooling and owner-recorded trust entries allowed at that
criterion only.

**B: scope rule 11 only.** This is a text fix that unlocks nothing, because every candidate
above still fails rules 8 and 9. Tooling stays hand-written, but agents stop citing rule 11 for
it.

**C: keep everything as it is.** Tooling keeps hand-writing what common crates provide (#942's
zip reader, error impls, argument parsing, JSON).

The rest of this proposal is option A.

## The change (option A)

"Product" means the code that runs on users' machines: the workspace members under `crates/` and
`bindings/` and the tools that will ship to users (`tools/jpdf-cli`), plus every package they
reach through normal or build edges (not dev edges), with all features enabled. Everything else in
the graph is "tooling". On today's workspace (checked with `product_reach` on `cargo metadata
--all-features`), the tooling is `tools/arlington`, `tools/bench`, `tools/corpus`,
`tools/jpdf-testgen`, `xtask` and every member's dev-dependencies; `tools/fsio` is product
because `jpdf-cli` uses it. `fuzz/` keeps its own exception (rule 8).

### 1. `CONSTITUTION.md`

```diff
-8. **No `unsafe` anywhere in the dependency tree.** Exceptions: the crates listed in
+8. **No `unsafe` in the product's dependency tree.** The product is the code that runs on
+   users' machines: the workspace members under `crates/` and `bindings/` and the tools that
+   ship to users (`SHIPPED_TOOLS` in `ops/judge/policy.py`), with everything they reach
+   through normal or build dependencies. Test and build tools and dev-dependencies may depend
+   on crates with `unsafe`; a tool that starts shipping joins `SHIPPED_TOOLS` first.
+   Exceptions to the product rule: the crates listed in
    `ops/judge/unsafe-allowlist.txt`: RustCrypto cryptographic primitives and the RustCrypto
    trait, encoding and utility crates they depend on, plus `subtle` (dalek-cryptography), each
    pinned to its repository; and the dependency tree of the cargo-fuzz project `fuzz/`, which
    is outside the root workspace, has its own lockfile and never ends up in a shipped artifact
    (ADR 0005). Its own source has no `unsafe` (rule 3).
-9. **Audits are imported only** (`cargo vet` imports from Google, Mozilla, Bytecode Alliance,
-   Zcash). Agents never record their own audits or exemptions.
+9. **Audits are imported, never our own** (`cargo vet` imports from Google, Mozilla, Bytecode
+   Alliance, Zcash). Agents never record audits, trust or exemptions. The product (rule 8)
+   needs `safe-to-deploy`; other tools need `safe-to-run`. For `safe-to-run` only, the owner
+   may record trusted-publisher entries for publishers that at least two of the imported
+   organisations trust.
 ...
-11. Third-party crates are used only through `jpdf-traits` adapters in `jpdf-backends`. If a
-    crate fails admission, write our own implementation behind the trait. Exception: `fuzz/`
-    uses `libfuzzer-sys` directly (rule 8's exception).
+11. The product (rule 8) uses third-party crates only through `jpdf-traits` adapters in
+    `jpdf-backends`. If a crate fails admission, write our own implementation behind the
+    trait. Other tools may depend directly on a crate that passes rules 9 and 10 at their
+    criterion. Exception: `fuzz/` uses `libfuzzer-sys` directly (rule 8's exception).
```

### 2. `ops/judge/policy.py` (`tooling-deps/policy.diff`)

The diff applies to main's file at the time of writing (`git apply --check`). It adds:
- `PRODUCT_DIRS`, `SHIPPED_TOOLS` and `product_reach`: the product's package ids from `cargo
  metadata --all-features` (the resolve graph, normal and build edges only). `SHIPPED_TOOLS` pins
  each tool that ships to users by package name and directory (today `jpdf-cli` at
  `tools/jpdf-cli/`). A member is a seed when it's under a product or shipped-tool directory or
  has a shipped-tool name. `product_reach` returns `None` when the graph can't be read, a node is
  missing, a member is outside the root, no member is a seed, or a `SHIPPED_TOOLS` package isn't
  a member at its directory (moved, renamed, removed, or behind a symlink, since paths are
  resolved). An unprotected PR therefore can't turn a shipped tool into tooling by moving or
  renaming it. Callers treat every package as product on `None` (fail closed).
- `check_deps`: the `unsafe` finding only for packages in product reach (all of them when
  `None`). An unscannable file is still reported for every package.
- `check_vet_policy`, run from `check_deps` on the same graph: a cargo vet `policy` entry
  replaces what reverse dependencies require (cargo-vet's resolver), so the judge refuses any
  entry, keyed `name` or `name:version`, unless its name is a tooling workspace member outside
  product reach. That refuses a product crate, a third-party crate (shared or not), and a
  `tools/` member the product reaches. An allowed entry may hold only `criteria`, `dev-criteria`
  and `notes`, and each criteria value must include `safe-to-run` or `safe-to-deploy`, so
  `criteria = []`, a custom criterion alone and `dependency-criteria` are refused. With no
  graph, every policy entry is refused.
- `check_supply_chain` parses both files with `tomllib` instead of matching lines. An unreadable
  file is reported by name. `config.toml` exemptions are refused. In `audits.toml`, `audits`,
  `wildcard-audits` and `criteria` must be empty, any other unknown key is refused, and every
  `trusted` entry must be a table with `criteria = "safe-to-run"` (or `["safe-to-run"]`).
- `check_supply_chain` no longer reads `crates/*/Cargo.toml`: the policy check moved to the
  graph. An unreadable `config.toml` is reported once, by `check_supply_chain`.

`check_vet_policy` runs only with `--deps`, as `check_deps` does. CI runs the judge's policy
step with `--deps` on every PR (`.github/workflows/ci.yml`).

### 3. `supply-chain/config.toml`

There is one `policy` entry per tooling member that takes a direct third-party dependency,
added when it first does, for example:

```toml
[policy.jpdf-bench]
criteria = "safe-to-run"
```

A third-party crate's requirement is the union of what the crates that use it require, so a
dependency shared with the product still needs `safe-to-deploy`. A `policy` entry on the
crate itself would override that union, which is why the judge refuses policy entries on
anything but tooling members.

### 4. Tests (`tooling-deps/test-tooling-deps.py`)

51 cases, run by hand with Python 3.14: every case passes against `tooling-deps/policy.py`. Against
main's `ops/judge/policy.py` the test fails at once on purpose (no `product_reach`). They cover:
- `product_reach`: a product member's normal, build and transitive deps, the shipped CLI's
  deps and a `tools/` member the product reaches are product; the corpus tool's deps, other
  tools' deps and dev-deps aren't. A member inside the shipped CLI's directory is a seed. Each
  fail-closed branch returns `None`: no `resolve`, a dep with no node, a member outside the root,
  no seed member, `dep_kinds` of the wrong type, and the shipped CLI moved, renamed, removed or
  reached through a symlink.
- `check_deps`: the keyword flagged in product deps only; every dep flagged without a graph; an
  unscannable file reported for a tooling-only dep.
- `check_vet_policy`: 16 entries accepted or refused, among them the three forms of R1.1
  (versioned key, a third-party crate in the product, a `tools/` member the product reaches),
  R1.5's weakened criteria, the shipped CLI refused and the corpus tool accepted, and a
  non-table policy or entry. Every entry is refused without a
  graph or when a package has no name; a missing `config.toml` is left to `check_supply_chain`;
  an unreadable one is reported once across both checks.
- `check_supply_chain`: 14 `audits.toml` forms (trust accepted at `safe-to-run` only; own audits,
  inline audits, wildcard audits, own criteria, unknown keys, `trusted = 1`, a non-table trust
  entry, an unreadable file refused), exemptions refused, an unreadable `config.toml` reported,
  and a malformed product manifest no longer reached.

The existing `ops/protected-tests/dep-scan-every-file/test-dep-scan.py` passes against the patched
copy (63 of 63; its fake metadata has no `resolve`, so every package counts as product). The
patched judge passes `--deps` on today's tree.

## Apply steps (owner, signed)

1. Apply rule 8, 9 and 11 text (section 1) and `tooling-deps/policy.diff`.
2. Move `tooling-deps/test-tooling-deps.py` to `ops/protected-tests/tooling-deps/` with a manifest
   entry: targets `["ops/judge/policy.py"]`, platforms `["linux", "macos"]`, tools
   `["python=python3.14|python3.13|python3.12|python3.11"]`. Delete `tooling-deps/policy.py`
   and the test from this directory (P5: an applied proposal's directory holds no test and no
   copy of a protected file).
3. Record trust when a tooling crate first needs it: `cargo vet trust --all <publisher>
   --criteria safe-to-run`, only for publishers that at least two imported organisations trust
   (the `NOTE:` lines of `cargo vet suggest` name them), plus `policy` entries per section 3.

## Follow-ups after the apply (agent PRs, not protected)

- AUTOMATION.md §6.4 and PLAN.md §3 "Admission rules" state the product and tooling split.
- `cargo xtask admit` gains `--tooling`, which skips the `unsafe` step and runs `vet` under a
  `safe-to-run` probe policy (specs/tooling/admit.md).
- CLAUDE.md's "`thiserror` enums per crate" either becomes true for tooling or is reworded for
  the product, which still can't admit `thiserror`.
- #942 stands: `tools/corpus` becomes tooling, but the zip crates still fail rule 10
  (`libbz2-rs-sys`, `ppmd-rust`) and need a large trust list, and its ranged reads fit them
  badly. A later corpus change can reconsider it.
- PLAN.md §2 lists `jpdf-cli` as "headless ... (used by tests)". It gains a note that it will
  ship to users (owner, 2026-12-06), so it's product (CONSTITUTION 8).

## Not covered

- Rule 10's wider list for tools isn't implemented: `deny.toml` applies the strict list to the
  whole graph. A tooling dependency under MPL-2.0 (say) would still fail. That gap is separate
  from this proposal. When the wider list lands, `jpdf-cli` takes the strict list, since it
  will ship; rule 10's "shipped artifact (web bundle, macOS app, crates)" then gains the CLI.
- Whether the product itself should use trusted-publisher entries at `safe-to-deploy`. The
  product's own-implementation choice (ADR 0016) is deliberate, and this proposal leaves it as
  it is.
- Tools that read downloaded data (`tools/corpus`, `tools/arlington`) are tooling and may hand
  it to an `unsafe`-using crate. A memory bug there reaches the Mac mini and CI, not users. The
  blob-id pin doesn't close this: it checks a file after decoding. For archive rows,
  `tools/corpus/src/fetch.rs` inflates the compressed member bytes the server sends
  (`download_member`, `decode_member`) and checks the blob id afterwards, so bytes the server
  sends at fetch time reach the decoder unverified. Today that decoder is the product's
  `miniz_oxide` adapter. Under this proposal the corpus tool could switch to an `unsafe`-using
  inflate or zip crate and the judge would pass it. The risk accepted: the hosts are a fixed
  HTTPS list (ADR 0023), the decoder would be an imported-audit or trusted-publisher crate
  (rule 9), and the worst case is code running on the build machine. If the owner doesn't
  accept it, the alternative is one more clause in rule 8: archive and PDF bytes from the
  network are decoded only through `jpdf-backends` adapters, which is a reviewer check (the
  judge can't see data flow).
- Code moved out of `jpdf-cli` into a tooling member (say, a decoy `jpdf-cli` left at
  `tools/jpdf-cli/` while the shipped binary is built elsewhere): the judge sees packages, not
  where code goes, so this is a reviewer check.

## Risk if not applied

Tooling keeps hand-writing what common, audited-by-trust crates provide. Each such piece is
more code to review. Agents keep citing rule 11 for tooling decisions that it wasn't written
for.
