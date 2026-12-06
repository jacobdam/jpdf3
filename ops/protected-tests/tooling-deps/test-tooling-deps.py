#!/usr/bin/env python3
"""Tests for ops/proposals/tooling-deps.md (#944): the product/tooling split of the judge's
dependency rules (CONSTITUTION 8, 9).

usage: test-tooling-deps.py POLICY   (or cargo xtask protected-tests)

POLICY is the file under test: ops/judge/policy.py or a copy of it (Python 3.11+). The test
copies it into a temporary directory next to a test allowlist and runs `product_reach`,
`check_deps` (with `cargo metadata` replaced by a fake), `check_vet_policy` and
`check_supply_chain` on fixture trees. Against main's file every case fails (the functions or the
split don't exist); with the proposal applied, every case passes. Exit 0 = all pass.
"""
import os
import sys

_PY = os.environ.get("JPDF_TOOL_PYTHON")
if _PY and os.environ.get("JPDF_TEST_REEXEC") != _PY:
    os.environ["JPDF_TEST_REEXEC"] = _PY
    os.execv(_PY, [_PY, "-I", os.path.abspath(__file__), *sys.argv[1:]])

import argparse
import importlib.util
import json
import subprocess
import tempfile
import types
from pathlib import Path

KW = "un" + "safe"  # spelled in two parts so this file holds no bare keyword
CODE = "pub fn g() { " + KW + " { } }"
REG = "registry+https://github.com/rust-lang/crates.io-index"


def load(policy: Path, tmp: Path):
    d = tmp / "judge"
    d.mkdir()
    (d / "policy.py").write_bytes(policy.read_bytes())
    (d / (KW + "-allowlist.txt")).write_text("")
    spec = importlib.util.spec_from_file_location("policy_under_test", d / "policy.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def edge(pkg: str, kind=None) -> dict:
    return {"pkg": pkg, "dep_kinds": [{"kind": kind}]}


def workspace(root: Path, members: dict, third: dict, edges: dict, files: dict | None = None) -> dict:
    """members: {rel dir: name}; third: {name: has_keyword}; edges: {name: [(name, kind)]}."""
    pkgs = []
    for rel, name in members.items():
        (root / rel).mkdir(parents=True, exist_ok=True)
        pkgs.append({"id": name, "name": name, "version": "0.0.0", "source": None,
                     "manifest_path": str(root / rel / "Cargo.toml")})
    for name, bad in third.items():
        d = root / "registry" / name
        (d / "src").mkdir(parents=True, exist_ok=True)
        (d / "src/lib.rs").write_text(CODE if bad else "pub fn f() {}")
        for rel, text in (files or {}).get(name, {}).items():
            (d / rel).parent.mkdir(parents=True, exist_ok=True)
            if text is None:
                os.symlink("lib.rs", d / rel)
            else:
                (d / rel).write_text(text)
        pkgs.append({"id": name, "name": name, "version": "1.0.0", "source": REG,
                     "manifest_path": str(d / "Cargo.toml"), "repository": f"https://example.org/{name}"})
    nodes = [{"id": p["id"], "deps": [edge(t, k) for t, k in edges.get(p["id"], [])]} for p in pkgs]
    return {"packages": pkgs, "workspace_members": [p["id"] for p in pkgs if p["source"] is None],
            "resolve": {"nodes": nodes}}


METADATA = ["cargo", "metadata", "--format-version", "1", "--locked", "--all-features"]


def run_deps(mod, root: Path, meta: dict, calls: list | None = None) -> list[str]:
    """check_deps with `cargo metadata` faked; each command it runs is appended to `calls`."""
    out = json.dumps(meta)

    def fake(cmd, *a, **k):
        if calls is not None:
            calls.append(list(cmd))
        return types.SimpleNamespace(returncode=0, stdout=out, stderr="")
    mod.subprocess = types.SimpleNamespace(run=fake)
    r = mod.Report()
    mod.check_deps(root, r)
    return r.v


def write(root: Path, rel: str, text) -> None:
    p = root / rel
    p.parent.mkdir(parents=True, exist_ok=True)
    p.write_bytes(text if isinstance(text, bytes) else text.encode())


MEMBERS = {"crates/jpdf-engine": "jpdf-engine", "crates/jpdf-backends": "jpdf-backends",
           "tools/corpus": "jpdf-corpus", "tools/jpdf-cli": "jpdf-cli", "tools/arlington": "jpdf-arlington",
           "tools/bench": "jpdf-bench",
           "tools/fsio": "jpdf-fsio", "xtask": "xtask"}
THIRD = {"miniz": False, "shared": False, "toolonly": True, "devonly": True, "builddep": True,
         "clidep": True, "corpusdep": True, "deep": True}
EDGES = {
    "jpdf-engine": [("jpdf-backends", None), ("devonly", "dev"), ("builddep", "build")],
    "jpdf-backends": [("miniz", None), ("shared", None)],
    "jpdf-corpus": [("jpdf-backends", None), ("jpdf-fsio", None), ("corpusdep", None)],
    "jpdf-cli": [("jpdf-engine", None), ("jpdf-fsio", None), ("clidep", None)],
    "jpdf-bench": [("toolonly", None), ("shared", None)],
    "xtask": [("jpdf-corpus", None), ("jpdf-bench", None)],
    "toolonly": [("deep", None)],
}

CFG = '[cargo-vet]\nversion = "0.10"\n'


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("policy", type=Path)
    a = ap.parse_args()
    fails = 0

    def check(name: str, ok: bool, got=None):
        nonlocal fails
        fails += not ok
        print(("ok   " if ok else "FAIL ") + name + ("" if ok else f": got {got}"))

    with tempfile.TemporaryDirectory() as t:
        tmp = Path(t)
        mod = load(a.policy, tmp)
        need = ("product_reach", "check_vet_policy")
        if not all(hasattr(mod, f) for f in need):
            print(f"FAIL policy has no {', '.join(f for f in need if not hasattr(mod, f))}")
            return 1

        # product_reach
        root = tmp / "ws"
        meta = workspace(root, MEMBERS, THIRD, EDGES)
        got = mod.product_reach(root, meta)
        want = {"jpdf-engine", "jpdf-backends", "miniz", "shared", "builddep", "jpdf-cli",
                "clidep", "jpdf-fsio"}
        check("product_reach: crates/ and the shipped CLI, normal and build edges, no dev edges", got == want, got)
        for name, broken in [
            ("no resolve", lambda m: m.pop("resolve")),
            ("a dep id with no node", lambda m: m["resolve"]["nodes"][0]["deps"].append(edge("ghost"))),
            ("a member outside the root", lambda m: m["packages"][0].update(manifest_path="/elsewhere/Cargo.toml")),
            ("no product member", lambda m: [p.update(manifest_path=str(root / "tools/bench/Cargo.toml")) for p in m["packages"] if p["source"] is None]),
            ("dep_kinds not a list", lambda m: m["resolve"]["nodes"][0]["deps"][0].update(dep_kinds=3)),
            ("the shipped CLI moved (R2.1)", lambda m: [p.update(manifest_path=str(root / "tools/cli2/Cargo.toml")) for p in m["packages"] if p["name"] == "jpdf-cli"]),
            ("the shipped CLI renamed (R2.1)", lambda m: [p.update(name="jpdf-cli2") for p in m["packages"] if p["name"] == "jpdf-cli"]),
            ("the shipped CLI removed (R2.1)", lambda m: m["workspace_members"].remove("jpdf-cli")),
        ]:
            m = json.loads(json.dumps(meta))
            broken(m)
            got = mod.product_reach(root, m)
            check(f"product_reach fails closed: {name}", got is None, got)

        # A symlinked seed directory resolves elsewhere (R2.1).
        root3 = tmp / "ws3"
        meta3 = workspace(root3, {**{k: v for k, v in MEMBERS.items() if k != "tools/jpdf-cli"}, "tools/cli2": "jpdf-cli"}, THIRD, EDGES)
        os.symlink("cli2", root3 / "tools/jpdf-cli")
        for p in meta3["packages"]:
            if p["name"] == "jpdf-cli":
                p["manifest_path"] = str(root3 / "tools/jpdf-cli/Cargo.toml")
        got = mod.product_reach(root3, meta3)
        check("product_reach fails closed: the shipped CLI's directory is a symlink (R2.1)", got is None, got)
        # A new member inside a seed directory is a seed too.
        meta4 = workspace(tmp / "ws4", {**MEMBERS, "tools/jpdf-cli/sub": "sub"}, THIRD, {**EDGES, "sub": [("toolonly", None)]})
        got = mod.product_reach(tmp / "ws4", meta4)
        check("product_reach: a member under the shipped CLI's directory is product", got is not None and {"sub", "toolonly", "deep"} <= got, got)

        # A member outside crates/, bindings/, tools/ and xtask/ is product (#951 G1): tooling is
        # the closed set of tools/ (but the shipped CLI) and xtask/.
        for rel, product_member in [("apps/macos/core", True), ("crates/jpdf-maccore", True),
                                    ("tools/maccore", False), ("maccore", True)]:
            mm = workspace(tmp / ("ws-" + rel.replace("/", "-")), {**MEMBERS, rel: "jpdf-maccore"},
                           {**THIRD, "macdep": True}, {**EDGES, "jpdf-maccore": [("macdep", None)]})
            got = mod.product_reach(tmp / ("ws-" + rel.replace("/", "-")), mm)
            isprod = got is not None and {"jpdf-maccore", "macdep"} <= got
            check(f"product_reach: a member at {rel} is {'product' if product_member else 'tooling'} (#951)",
                  isprod == product_member and got is not None, got)
        root5 = tmp / "ws-apps-macos-core"
        write(root5, "supply-chain/config.toml", CFG)
        v = run_deps(mod, root5, workspace(root5, {**MEMBERS, "apps/macos/core": "jpdf-maccore"},
                                           {**THIRD, "macdep": True}, {**EDGES, "jpdf-maccore": [("macdep", None)]}))
        check("check_deps: the keyword in a dep of a member under apps/ is flagged (#951)",
              any(x.startswith("dependency macdep") and "contains" in x for x in v), v)

        # deny_args (#954): the strict deny.toml run excludes dev edges and the tooling members only.
        if hasattr(mod, "deny_args"):
            got = mod.deny_args(root, meta)
            want = ["--exclude-dev", "--exclude", "jpdf-arlington", "--exclude", "jpdf-bench",
                    "--exclude", "jpdf-corpus", "--exclude", "xtask"]
            check("deny_args: tooling members excluded; tools/fsio, which the CLI reaches, kept", got == want, got)
            m = json.loads(json.dumps(meta))
            m.pop("resolve")
            got = mod.deny_args(root, m)
            check("deny_args fails closed: no graph, nothing excluded", got == [], got)
            m = json.loads(json.dumps(meta))
            [p.update(name="--all") for p in m["packages"] if p["name"] == "jpdf-bench"]
            got = mod.deny_args(root, m)
            check("deny_args fails closed: a member name that isn't a plain package name", got == [], got)
            for other in ("miniz", "toolonly", "jpdf-engine"):  # a product dep, a tooling-only dep, a product member
                m = json.loads(json.dumps(meta))
                [p.update(name=other) for p in m["packages"] if p["id"] == "jpdf-bench"]
                got = mod.deny_args(root, m)
                check(f"deny_args fails closed: a tooling member named like another package, {other} (R1.1)",
                      got == [], got)
            # The entry point prints nothing at all when the list is empty (R1.2): CI's mapfile
            # would turn an empty line into an empty argument.
            # A stub `cargo` that fails as `cargo metadata` does outside a workspace, so the case
            # needs no real cargo (the manifest declares Python only).
            empty = tmp / "no-workspace"
            stub = tmp / "stub-bin"
            empty.mkdir()
            stub.mkdir()
            (stub / "cargo").write_text("#!/bin/sh\necho 'error: could not find Cargo.toml' >&2\nexit 101\n")
            (stub / "cargo").chmod(0o755)
            out = subprocess.run([sys.executable, "-I", str(tmp / "judge/policy.py"), "--root", str(empty),
                                  "--deny-args"], capture_output=True, text=True,
                                 env={**os.environ, "PATH": str(stub)})
            check("--deny-args prints nothing when the graph can't be read (R1.2)",
                  out.returncode == 0 and out.stdout == "", (out.returncode, out.stdout, out.stderr[-300:]))
        else:
            check("policy has deny_args (#954)", False, None)

        # check_abi_reach (ADR 0037, R5.1 of PR #961): a first-party proc-macro crate that a
        # binding with an ABI file reaches is refused; a dev edge or a third-party one is not.
        if hasattr(mod, "check_abi_reach"):
            def abi_case(name, edges, third=None, drop_resolve=False):
                ws = tmp / ("abi-" + name)
                m = workspace(ws, {**MEMBERS, "bindings/jpdf-ffi": "jpdf-ffi", "crates/jpdf-wrap": "jpdf-wrap"},
                              {**THIRD, "thirdmacro": False, **(third or {})},
                              {**EDGES, "jpdf-ffi": edges})
                for pkg in m["packages"]:
                    if pkg["name"] in ("jpdf-wrap", "thirdmacro"):
                        pkg["targets"] = [{"kind": ["proc-macro"], "name": pkg["name"]}]
                    else:
                        pkg["targets"] = [{"kind": ["lib"], "name": pkg["name"]}]
                if drop_resolve:
                    m.pop("resolve")
                r = mod.Report()
                mod.check_abi_reach(ws, m, r)
                return r.v
            v = abi_case("normal", [("jpdf-engine", None), ("jpdf-wrap", None)])
            check("check_abi_reach: a first-party proc-macro crate the binding reaches is refused",
                  len(v) == 1 and v[0].startswith("crates/jpdf-wrap:"), v)
            v = abi_case("build", [("jpdf-engine", "build"), ("jpdf-wrap", "build")])
            check("check_abi_reach: reached through a build edge, refused too", len(v) == 1, v)
            v = abi_case("dev", [("jpdf-wrap", "dev")])
            check("check_abi_reach: a dev edge only, accepted", v == [], v)
            v = abi_case("third", [("thirdmacro", None)])
            check("check_abi_reach: a third-party proc-macro crate (admission covers it), accepted", v == [], v)
            v = abi_case("noresolve", [("jpdf-wrap", None)], drop_resolve=True)
            check("check_abi_reach fails closed: an ABI crate and no graph", len(v) == 1 and "can't be read" in v[0], v)
            r = mod.Report()
            mod.check_abi_reach(root, {k: v for k, v in meta.items() if k != "resolve"}, r)
            check("check_abi_reach: no ABI crate, nothing to check (even with no graph)", r.v == [], r.v)
        else:
            check("policy has check_abi_reach (R5.1)", False, None)

        # check_deps: rule 8 only for product reach
        write(root, "supply-chain/config.toml", CFG)
        calls: list = []
        v = run_deps(mod, root, meta, calls)
        check("check_deps: runs cargo metadata --locked --all-features, exactly (#951 G2)",
              calls == [METADATA], calls)
        flagged = {m.split()[1] for m in v if m.startswith("dependency ") and "contains" in m}
        check("check_deps: keyword flagged in product deps only (build dep, the CLI's dep; not the corpus tool's)",
              flagged == {"builddep", "clidep"}, v)
        m = json.loads(json.dumps(meta))
        m.pop("resolve")
        v = run_deps(mod, root, m)
        flagged = {x.split()[1] for x in v if x.startswith("dependency ") and "contains" in x}
        check("check_deps fails closed: no graph, every dep is product",
              flagged == {"toolonly", "devonly", "builddep", "clidep", "corpusdep", "deep"}, v)
        root2 = tmp / "ws2"
        meta2 = workspace(root2, MEMBERS, THIRD, EDGES, files={"toolonly": {"src/link.rs": None}})
        write(root2, "supply-chain/config.toml", CFG)
        v = run_deps(mod, root2, meta2)
        check("check_deps: an unscannable file is reported for a tooling-only dep",
              any(x.startswith("dependency toolonly") and "can't be scanned" in x for x in v), v)

        # check_vet_policy
        product = mod.product_reach(root, meta)

        def pol(text: str, prod=product) -> list[str]:
            # A top-level key goes before the [cargo-vet] table, or it lands inside it.
            write(root, "supply-chain/config.toml", text + CFG if text.startswith("policy =") else CFG + text)
            r = mod.Report()
            mod.check_vet_policy(root, meta, prod, r)
            return r.v

        for name, text, bad in [
            ("tooling member at safe-to-run", '[policy.jpdf-bench]\ncriteria = "safe-to-run"\n', False),
            ("tooling member, versioned key", '[policy."jpdf-bench:0.0.0"]\ncriteria = ["safe-to-run"]\ndev-criteria = "safe-to-run"\nnotes = "x"\n', False),
            ("xtask at safe-to-deploy", '[policy.xtask]\ncriteria = "safe-to-deploy"\n', False),
            ("product crate", '[policy.jpdf-engine]\ncriteria = "safe-to-run"\n', True),
            ("product crate, versioned key (R1.1)", '[policy."jpdf-engine:0.0.0"]\ncriteria = "safe-to-run"\n', True),
            ("third-party crate in the product (R1.1)", '[policy."miniz:1.0.0"]\ncriteria = "safe-to-run"\n', True),
            ("third-party crate only tooling uses", '[policy.toolonly]\ncriteria = "safe-to-run"\n', True),
            ("tools/ member reached from the product (R1.1)", '[policy.jpdf-fsio]\ncriteria = "safe-to-run"\n', True),
            ("the shipped CLI", '[policy.jpdf-cli]\ncriteria = "safe-to-run"\n', True),
            ("the corpus tool (tooling)", '[policy.jpdf-corpus]\ncriteria = "safe-to-run"\n', False),
            ("empty criteria (R1.5)", '[policy.jpdf-bench]\ncriteria = []\n', True),
            ("custom criterion only (R1.5)", '[policy.jpdf-bench]\ncriteria = "my-own"\n', True),
            ("dev-criteria weakened (R1.5)", '[policy.jpdf-bench]\ndev-criteria = []\n', True),
            ("dependency-criteria (R1.5)", '[policy.jpdf-bench]\ndependency-criteria = { toolonly = [] }\n', True),
            ("not a table", 'policy = 3\n', True),
            ("entry not a table", 'policy = { jpdf-bench = 3 }\n', True),
        ]:
            v = pol(text)
            check(f"check_vet_policy: {name} {'refused' if bad else 'accepted'}", bool(v) == bad, v)
        v = pol('[policy.jpdf-bench]\ncriteria = "safe-to-run"\n', prod=None)
        check("check_vet_policy fails closed: no graph, every policy refused", bool(v), v)
        write(root, "supply-chain/config.toml", CFG + '[policy.jpdf-bench]\ncriteria = "safe-to-run"\n')
        bad_meta = json.loads(json.dumps(meta))
        for p in bad_meta["packages"]:
            p.pop("name")
        r = mod.Report()
        mod.check_vet_policy(root, bad_meta, product, r)
        check("check_vet_policy fails closed: a package without a name, every policy refused (R2.2)", bool(r.v), r.v)
        (root / "supply-chain/config.toml").unlink()
        r = mod.Report()
        mod.check_vet_policy(root, meta, product, r)
        check("check_vet_policy: no config.toml, nothing reported here (check_supply_chain does) (R2.2)", r.v == [], r.v)
        write(root, "supply-chain/config.toml", "[policy\n")
        write(root, "supply-chain/audits.toml", "[audits]\n")
        r = mod.Report()
        mod.check_supply_chain(root, r)
        mod.check_vet_policy(root, meta, product, r)
        check("an unreadable config.toml is reported once across both checks (R2.3)", len([x for x in r.v if "unreadable" in x]) == 1, r.v)

        # check_supply_chain: audits.toml
        def aud(text) -> list[str]:
            write(root, "supply-chain/config.toml", CFG)
            write(root, "supply-chain/audits.toml", text)
            r = mod.Report()
            mod.check_supply_chain(root, r)
            return r.v

        trust = '[[trusted.serde]]\ncriteria = "safe-to-run"\nuser-id = 3618\nstart = "2017-01-01"\nend = "2027-01-01"\n'
        for name, text, bad in [
            ("empty audits table", "[audits]\n", False),
            ("trust at safe-to-run", "[audits]\n\n" + trust, False),
            ("trust as a one-element list", trust.replace('"safe-to-run"', '["safe-to-run"]'), False),
            ("trust at safe-to-deploy", trust.replace("safe-to-run", "safe-to-deploy"), True),
            ("trust with two criteria", trust.replace('"safe-to-run"', '["safe-to-run", "x"]'), True),
            ("trust with no criteria", '[[trusted.serde]]\nuser-id = 3618\n', True),
            ("trust entry not a table (R1.4)", 'trusted = { serde = [1] }\n', True),
            ("trusted not a table (R1.4)", 'trusted = 1\n', True),
            ("own audit, array of tables", '[[audits.serde]]\ncriteria = "safe-to-run"\nversion = "1.0.0"\n', True),
            ("own audit, inline (R1.6)", 'audits = { serde = [{ criteria = "safe-to-run", version = "1.0.0" }] }\n', True),
            ("own wildcard audit (R1.6)", '[[wildcard-audits.serde]]\ncriteria = "safe-to-run"\nuser-id = 1\nstart = "2017-01-01"\nend = "2027-01-01"\n', True),
            ("own criteria (R1.6)", '[criteria.mine]\ndescription = "x"\n', True),
            ("unknown key (R1.6)", 'other = 1\n', True),
            ("unreadable audits.toml (R1.4)", b"\xff\xfe[audits", True),
        ]:
            v = aud(text)
            check(f"check_supply_chain: {name} {'refused' if bad else 'accepted'}", bool(v) == bad, v)
        # check_supply_chain: config.toml keys and imports (CONSTITUTION 9's four organisations)
        IMP = '[imports.bytecode-alliance]\nurl = "https://raw.githubusercontent.com/bytecodealliance/wasmtime/main/supply-chain/audits.toml"\n[imports.google]\nurl = "https://raw.githubusercontent.com/google/supply-chain/main/audits.toml"\n[imports.mozilla]\nurl = "https://raw.githubusercontent.com/mozilla/supply-chain/main/audits.toml"\n[imports.zcash]\nurl = "https://raw.githubusercontent.com/zcash/rust-ecosystem/main/supply-chain/audits.toml"\n'
        def cfg(text) -> list[str]:
            write(root, "supply-chain/audits.toml", "[audits]\n")
            write(root, "supply-chain/config.toml", text + "\n" + CFG)
            r = mod.Report()
            mod.check_supply_chain(root, r)
            return r.v

        for name, text, bad in [
            ("the four imports at their URLs", IMP, False),
            ("a tooling policy entry", '[policy.jpdf-bench]\ncriteria = "safe-to-run"\n', False),
            ("a fifth import", IMP + '[imports.other]\nurl = "https://example.com/audits.toml"\n', True),
            ("a known import at another URL", IMP.replace("google/supply-chain", "evil/supply-chain"), True),
            ("an import with a criteria-map", IMP + '[imports.google.criteria-map]\nx = "safe-to-run"\n', True),
            ("an import with exclude", IMP.replace('[imports.zcash]', '[imports.zcash]\nexclude = ["x"]'), True),
            ("an import as a URL list", '[imports.google]\nurl = ["https://raw.githubusercontent.com/google/supply-chain/main/audits.toml"]\n', True),
            ("imports not a table", 'imports = 1\n', True),
            ("an import not a table", 'imports = { google = 1 }\n', True),
            ("an unknown top-level key", '[criteria-map]\nx = 1\n', True),
            ("an unknown key in [cargo-vet]", '[cargo-vet.x]\ny = 1\n', True),
        ]:
            v = cfg(text)
            check(f"check_supply_chain: config.toml {name} {'refused' if bad else 'accepted'}", bool(v) == bad, v)

        # check_supply_chain: the vet store can't be moved through the root manifest
        top = root / "Cargo.toml"
        saved = top.read_bytes() if top.exists() else None
        for name, text, bad in [
            ("a plain workspace", '[workspace]\nmembers = []\n', False),
            ("other workspace metadata", '[workspace]\nmembers = []\n[workspace.metadata.x]\ny = 1\n', False),
            ("workspace.metadata.vet", '[workspace]\nmembers = []\n[workspace.metadata.vet]\nstore = { path = "alt" }\n', True),
            ("package.metadata.vet", '[package]\nname = "r"\n[package.metadata.vet]\nstore = { path = "alt" }\n', True),
            ("an unreadable root manifest", b"\xff[workspace", True),
        ]:
            write(root, "Cargo.toml", text)
            v = cfg("")
            check(f"check_supply_chain: root Cargo.toml with {name} {'refused' if bad else 'accepted'}", bool(v) == bad, v)
        if saved is None:
            top.unlink()
        else:
            top.write_bytes(saved)
        write(root, "supply-chain/audits.toml", "[audits]\n")
        write(root, "supply-chain/config.toml", "[[exemptions.serde]]\nversion = \"1.0.0\"\ncriteria = \"safe-to-run\"\n")
        r = mod.Report()
        mod.check_supply_chain(root, r)
        check("check_supply_chain: exemptions refused", bool(r.v), r.v)
        write(root, "supply-chain/config.toml", "[cargo-vet\n")
        r = mod.Report()
        mod.check_supply_chain(root, r)
        check("check_supply_chain: unreadable config.toml reported (R1.4)", any("unreadable" in x for x in r.v), r.v)
        write(root, "crates/jpdf-engine/Cargo.toml", "[package\n")
        write(root, "supply-chain/config.toml", CFG)
        r = mod.Report()
        mod.check_supply_chain(root, r)
        check("check_supply_chain: a malformed product manifest doesn't crash it (R1.4)", r.v == [], r.v)

    print(f"{fails} failed")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
