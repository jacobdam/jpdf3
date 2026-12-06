# Proposal: scope the dependency rules (CONSTITUTION 8, 9, 11) by what ships

Status: **proposed** for #944 by the owner's interactive session, 2026-12-06. Not applied. It touches
`CONSTITUTION.md`, `ops/judge/policy.py` and `supply-chain/` (all protected, CONSTITUTION 12),
and, after the apply, AUTOMATION.md §6.4, PLAN.md §3 and specs/tooling/admit.md (not protected).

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

- **Rule 8 (no `unsafe`) is about memory safety in what ships.** A memory bug in a dependency
  of `jpdf-engine` becomes a vulnerability for users opening hostile PDFs. A tool's dependency
  doesn't reach users. The one real risk is a tool that hands hostile bytes (corpus files,
  downloads) to third-party code. The new rule text forbids that outside the product adapters.
- **Rule 9 (audits) is about trusting code at all, and that has nothing to do with shipping.**
  Build scripts and proc-macros run at compile time. Tooling and test binaries run on the Mac
  mini and in CI, next to the GitHub token and push rights, with no sandbox yet (AUTOMATION
  §6.6). An unguarded tooling graph would also be the easiest target for a prompt injection
  ("just add crate X to the corpus tool"; CONSTITUTION 1). So rule 9 keeps covering
  everything, and only its *criterion* changes for tooling: cargo vet's own split is
  `safe-to-deploy` for what ships and `safe-to-run` for code that is only built and run
  locally (cargo vet already applies `safe-to-run` to dev-dependencies by default).
  Agents still never record audits or trust. The owner records `safe-to-run` trust, limited to
  publishers that the imported organisations already trust.
- **Rule 11 (adapters) is the product's replaceable-backend design.** It has no meaning for a
  tool.

## Options

**A (recommended): scope all three.** Rule 8 and rule 11 apply to product code only. Rule 9
applies everywhere, with `safe-to-run` for tooling and owner-recorded trust entries allowed at
that criterion only.

**B: scope rule 11 only.** This is a text fix that unlocks nothing, because every candidate
above still fails rules 8 and 9. Tooling stays hand-written, but agents stop citing rule 11 for
it.

**C: keep everything as it is.** Tooling keeps hand-writing what common crates provide (#942's
zip reader, error impls, argument parsing, JSON).

The rest of this proposal is option A.

## The change (option A)

"Product" means the packages that a shipped artifact can contain: the workspace members under
`crates/` and `bindings/`, plus every package they reach through normal or build edges (not
dev edges), with all features enabled. Everything else in the graph is "tooling": `tools/`,
`xtask`, and the dev-dependencies of any member. `fuzz/` keeps its own exception (rule 8).

### 1. `CONSTITUTION.md`

```diff
-8. **No `unsafe` anywhere in the dependency tree.** Exceptions: the crates listed in
+8. **No `unsafe` anywhere in the product's dependency tree**: the packages a shipped artifact
+   can contain (the workspace members under `crates/` and `bindings/` and everything they
+   reach through normal or build dependencies). Test and build tools (`tools/`, `xtask`,
+   dev-dependencies) may depend on crates with `unsafe`, but never hand them hostile input
+   (corpus files, downloaded bytes, PDF bytes): that goes through `jpdf-backends` adapters
+   only. Exceptions to the product rule: the crates listed in
    `ops/judge/unsafe-allowlist.txt`: RustCrypto cryptographic primitives and the RustCrypto
    trait, encoding and utility crates they depend on, plus `subtle` (dalek-cryptography), each
    pinned to its repository; and the dependency tree of the cargo-fuzz project `fuzz/`, which
    is outside the root workspace, has its own lockfile and never ends up in a shipped artifact
    (ADR 0005). Its own source has no `unsafe` (rule 3).
 9. **Audits are imported only** (`cargo vet` imports from Google, Mozilla, Bytecode Alliance,
    Zcash). Agents never record their own audits or exemptions.
+   The product needs `safe-to-deploy`; test and build tools need `safe-to-run`. For
+   `safe-to-run` only, the owner may record trusted-publisher entries for publishers that at
+   least two of the imported organisations trust.
 ...
-11. Third-party crates are used only through `jpdf-traits` adapters in `jpdf-backends`. If a
-    crate fails admission, write our own implementation behind the trait. Exception: `fuzz/`
-    uses `libfuzzer-sys` directly (rule 8's exception).
+11. The product (rule 8) uses third-party crates only through `jpdf-traits` adapters in
+    `jpdf-backends`. If a crate fails admission, write our own implementation behind the
+    trait. Test and build tools may depend on an admitted crate directly. Exception: `fuzz/`
+    uses `libfuzzer-sys` directly (rule 8's exception).
```

### 2. `ops/judge/policy.py`

Rule 8: `check_deps` skips the `unsafe` finding for packages that the product doesn't reach.
Where the graph can't be read, it fails closed and treats every package as product.

```diff
+PRODUCT_DIRS = ("crates/", "bindings/")
+
+
+def product_reach(root: Path, meta: dict) -> set[str] | None:
+    """Package ids a shipped artifact can contain (CONSTITUTION 8): the members under
+    PRODUCT_DIRS and all they reach through normal or build edges, never dev edges. None when
+    the graph can't be read, and the caller then treats every package as product."""
+    try:
+        rootr = root.resolve()
+        by_id = {p["id"]: p for p in meta["packages"]}
+        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
+        seeds = [pid for pid in meta["workspace_members"]
+                 if Path(by_id[pid]["manifest_path"]).resolve().relative_to(rootr)
+                 .as_posix().startswith(PRODUCT_DIRS)]
+        seen, stack = set(seeds), list(seeds)
+        while stack:
+            for d in nodes[stack.pop()]["deps"]:
+                kinds = [k.get("kind") for k in d["dep_kinds"]]
+                if any(k != "dev" for k in kinds) and d["pkg"] not in seen:
+                    seen.add(d["pkg"])
+                    stack.append(d["pkg"])
+        return seen if seeds else None
+    except (KeyError, TypeError, ValueError):
+        return None
+
+
 def check_deps(root: Path, r: Report):
 ...
-    p = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=root,
+    p = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--all-features"], cwd=root,
                        capture_output=True, text=True, check=False)
     if p.returncode != 0:
         return r.add(f"cargo metadata failed: {p.stderr[-500:]}")
     meta = json.loads(p.stdout)
+    product = product_reach(root, meta)
     for pkg in meta["packages"]:
         if pkg.get("source") is None:
             continue  # first-party, scanned above
         hits, bad = scan_dep(Path(pkg["manifest_path"]).parent)
         for b in bad:
             r.add(...)
-        if hits:
+        if hits and (product is None or pkg["id"] in product):
             repo = (pkg.get("repository") or "").lower()
```

`bad` (a file that can't be scanned) is still reported for every package: a tooling
dependency the scan can't read is suspicious in its own right.

Rule 9: `check_supply_chain` allows the owner's trust entries at `safe-to-run` only, still
refuses own audits, and refuses any `policy` entry that changes a product crate's criteria.

```diff
 def check_supply_chain(root: Path, r: Report):
     cfg = root / "supply-chain/config.toml"
     aud = root / "supply-chain/audits.toml"
     if not cfg.exists():
         return r.add("supply-chain/config.toml missing (cargo vet)")
-    if "[[exemptions." in cfg.read_text():
+    cfg_text = cfg.read_text()
+    if "[[exemptions." in cfg_text:
         r.add("supply-chain/config.toml: exemptions are not allowed (imported audits only)")
-    if aud.exists() and re.search(r"^\[\[(audits|trusted)\.", aud.read_text(), re.M):
-        r.add("supply-chain/audits.toml: own audits/trust entries are not allowed")
+    product_names = {tomllib.loads(m.read_text()).get("package", {}).get("name")
+                     for d in PRODUCT_DIRS for m in (root / d).glob("*/Cargo.toml")}
+    try:
+        pol = tomllib.loads(cfg_text).get("policy", {})
+    except tomllib.TOMLDecodeError as e:
+        return r.add(f"supply-chain/config.toml: unreadable ({e})")
+    for name in sorted(set(pol) & product_names):
+        r.add(f"supply-chain/config.toml: policy for product crate {name} is not allowed (safe-to-deploy, CONSTITUTION 9)")
+    if not aud.exists():
+        return
+    if re.search(r"^\[\[audits\.", aud.read_text(), re.M):
+        r.add("supply-chain/audits.toml: own audits are not allowed")
+    try:
+        trusted = tomllib.loads(aud.read_text()).get("trusted", {})
+    except tomllib.TOMLDecodeError as e:
+        return r.add(f"supply-chain/audits.toml: unreadable ({e})")
+    for crate, entries in trusted.items():
+        for e in entries if isinstance(entries, list) else [entries]:
+            c = e.get("criteria") if isinstance(e, dict) else None
+            if c not in ("safe-to-run", ["safe-to-run"]):
+                r.add(f"supply-chain/audits.toml: trust for {crate} must be criteria = \"safe-to-run\" only (CONSTITUTION 9)")
```

The judge doesn't check the "at least two imported organisations" condition: `supply-chain/`
is protected, so only owner-signed commits add trust, and the owner checks the condition (the
`NOTE:` lines of `cargo vet suggest` name the organisations).

### 3. `supply-chain/config.toml`

There is one `policy` entry per tooling member that takes a direct third-party dependency,
added when it first does, for example:

```toml
[policy.jpdf-corpus]
criteria = "safe-to-run"
```

A dependency shared with the product still needs `safe-to-deploy`, because cargo vet applies
the strictest criterion of every crate that uses it.

### 4. Tests (`ops/protected-tests/tooling-deps/`, written in the apply PR)

- `product_reach`: a product member's normal, build and transitive deps are product; a tool's
  deps and a product member's dev-deps aren't; a dep reached from both is product; a missing
  `resolve`, an unknown id or a member outside the root returns `None`.
- `check_deps`: `unsafe` in a tooling-only dep passes; in a product dep, or in any dep with
  `product is None`, it's a violation; an unscannable file is reported for both.
- `check_supply_chain`: `[[audits.x]]` refused; `[[trusted.x]]` with `safe-to-run` (string or
  one-element list) accepted, with `safe-to-deploy`, a list of two or no criteria refused;
  `[policy.jpdf-engine]` refused, `[policy.jpdf-corpus]` accepted.
- The existing `dep-scan-every-file` cases still pass (their fake metadata has no `resolve`, so
  every package counts as product).

## Follow-ups after the apply (agent PRs, not protected)

- AUTOMATION.md §6.4 and PLAN.md §3 "Admission rules" state the product and tooling split.
- `cargo xtask admit` gains `--tooling`, which skips the `unsafe` step and runs `vet` under a
  `safe-to-run` probe policy (specs/tooling/admit.md).
- CLAUDE.md's "`thiserror` enums per crate" either becomes true for tooling or is reworded for
  the product, which still can't admit `thiserror`.
- #942 stands: the zip crates fail rule 10 (`libbz2-rs-sys`, `ppmd-rust`) and need a large
  trust list. Its ranged-read design also fits them badly. A later tool can reconsider it.

## Not covered

- Rule 10's wider list for tools isn't implemented: `deny.toml` applies the strict list to the
  whole graph. A tooling dependency under MPL-2.0 (say) would still fail. That gap is separate
  from this proposal.
- Whether the product itself should use trusted-publisher entries at `safe-to-deploy`. The
  product's own-implementation choice (ADR 0016) is deliberate, and this proposal leaves it as
  it is.

## Risk if not applied

Tooling keeps hand-writing what common, audited-by-trust crates provide. Each such piece is
more code to review, and more hostile-input code written from scratch in tools that read
internet data. Agents keep citing rule 11 for tooling decisions that it wasn't written for.
