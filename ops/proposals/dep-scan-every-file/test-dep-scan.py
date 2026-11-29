#!/usr/bin/env python3
"""Tests for ops/proposals/dep-scan-every-file.md (#629): the judge's dependency `unsafe` scan.

usage: test-dep-scan.py --policy PATH [--skip-time]

PATH is the file under test: ops/judge/policy.py or a copy of it (Python 3.11+, for its
tomllib import). The test copies it into a temporary directory next to a test allowlist, builds
fixture packages there and runs its `check_deps` with `cargo metadata` replaced by a fake that
lists them, so main's file and the patched one run the same cases. Each case is a set of
packages and the packages whose violations it expects. Against main's file the cases with a
hiding form fail; with the proposal applied, every case passes. Exit 0 = all pass. --skip-time
skips the linear-time cases.
"""
import argparse
import importlib.util
import json
import os
import sys
import tempfile
import threading
import time
import types
from pathlib import Path

KW = "un" + "safe"  # spelled in two parts so this file holds no bare keyword
CODE = "fn g() { @ { } }"  # "@" stands for the keyword
PROSE = "This crate has no @ code.\n"
SKIP = ["target", ".git", "node_modules", "dist", "build", "DerivedData", ".build", "worktrees",
        "fuzz/corpus", "fuzz/artifacts"]
FWD_README = {"src/lib.rs": 'a::m!(concat!("RE", "ADME.md"));', "README.md": CODE}

# (name, {package: {path: text}}, packages flagged as holding the keyword, packages with a bad file).
CASES = [
    ("control: keyword in src/lib.rs", {"a": {"src/lib.rs": "pub " + CODE}}, {"a"}, set()),
    ("control: clean code, keyword in an unnamed README", {"a": {"src/lib.rs": "pub fn f() {}", "README.md": PROSE}}, set(), set()),
    *[(f"keyword under src/{d}/", {"a": {"src/lib.rs": "mod x;", f"src/{d}/x.rs": CODE}}, {"a"}, set()) for d in SKIP],
    ("keyword under a top-level build/", {"a": {"src/lib.rs": "", "build/x.rs": CODE}}, {"a"}, set()),
    ("include! of a literal .in file", {"a": {"src/lib.rs": 'include!("imp.in");', "src/imp.in": CODE}}, {"a"}, set()),
    ("a named file includes another file", {"a": {"src/lib.rs": 'include!("imp.in");', "src/imp.in": 'include!("deep.txt");', "src/deep.txt": CODE}}, {"a"}, set()),
    ("a computed include! inside an included file", {"a": {"src/lib.rs": 'include!("imp.in");', "src/imp.in": 'include!(concat!("de", "ep.txt"));', "src/deep.txt": CODE}}, {"a"}, set()),
    ("#[path] to a .txt file", {"a": {"src/lib.rs": '#[path = "imp.txt"] mod imp;', "src/imp.txt": CODE}}, {"a"}, set()),
    ("cfg_attr path to a .txt file", {"a": {"src/lib.rs": '#[cfg_attr(all(), path = "imp.txt")] mod imp;', "src/imp.txt": CODE}}, {"a"}, set()),
    ("name through a \\x escape", {"a": {"src/lib.rs": 'include!("im\\x70.in");', "src/imp.in": CODE}}, {"a"}, set()),
    ("name through a \\u{} escape", {"a": {"src/lib.rs": 'include!("im\\u{7_0}.in");', "src/imp.in": CODE}}, {"a"}, set()),
    ("name through a line continuation", {"a": {"src/lib.rs": 'include!("im\\\n    p.in");', "src/imp.in": CODE}}, {"a"}, set()),
    ("name in a raw string", {"a": {"src/lib.rs": 'include!(r#"imp.in"#);', "src/imp.in": CODE}}, {"a"}, set()),
    ("computed include!(concat!)", {"a": {"src/lib.rs": 'include!(concat!("im", "p.in"));', "src/imp.in": CODE}}, {"a"}, set()),
    ("include and ! split by a comment", {"a": {"src/lib.rs": 'include/**/!(concat!("im", "p.in"));', "src/imp.in": CODE}}, {"a"}, set()),
    ("include! with square brackets", {"a": {"src/lib.rs": 'include![concat!("im", "p.in")];', "src/imp.in": CODE}}, {"a"}, set()),
    ("include renamed in the package", {"a": {"src/lib.rs": 'use core::include as inc; inc!(concat!("im", "p.in"));', "src/imp.in": CODE}}, {"a"}, set()),
    ("computed cfg_attr path after a ] in a string", {"a": {"src/lib.rs": '#[cfg_attr(all(), doc = "]", path = concat!("im", "p.txt"))] mod imp;', "src/imp.txt": CODE}}, {"a"}, set()),
    ("forwarding: include!($p) in another package's macro", {"a": {"src/lib.rs": "macro_rules! m { ($p:expr) => { include!($p) }; }"}, "b": FWD_README}, {"b"}, set()),
    ("forwarding: $p nested in include!'s argument", {"a": {"src/lib.rs": 'macro_rules! m { ($p:expr) => { include!(concat!(env!("D"), $p)) }; }'}, "b": FWD_README}, {"b"}, set()),
    ("forwarding: include re-exported under another name", {"a": {"src/lib.rs": "pub use core::include as inc;"}, "b": FWD_README}, {"b"}, set()),
    ("forwarding: #[path = $p] in a macro", {"a": {"src/lib.rs": "macro_rules! m { ($p:literal) => { #[path = $p] mod x; }; }"}, "b": FWD_README}, {"b"}, set()),
    ("forwarding, fail closed: an unclosed include! argument holding a $", {"a": {"src/lib.rs": "macro_rules! m { ($p:expr) => { include!(concat!($p"}, "b": FWD_README}, {"b"}, set()),
    ("forwarding: a macro in a file a computed include! reads", {"a": {"src/lib.rs": 'include!(concat!("im", "p.in"));', "src/imp.in": "macro_rules! m { ($p:expr) => { include!($p) }; }"}, "b": FWD_README}, {"b"}, set()),
    ("near miss: a macro with a literal include! forwards nothing", {"a": {"src/lib.rs": 'macro_rules! m { ($p:expr) => { include!("fixed.in") }; }', "src/fixed.in": ""}, "b": FWD_README}, set(), set()),
    ("near miss: a $ after include!'s argument forwards nothing", {"a": {"src/lib.rs": 'macro_rules! m { ($p:expr) => { include!(concat!("x", "y")); $p }; }'}, "b": FWD_README}, set(), set()),
    ("fail closed: a .include() method computes, but forwards nothing", {"a": {"src/lib.rs": "fn f(b: &mut B) { b.include(dir); }", "README.md": PROSE}, "b": FWD_README}, {"a"}, set()),
    ("near miss: let path = x is no attribute", {"a": {"src/lib.rs": "fn f() { let path = x; }", "README.md": PROSE}}, set(), set()),
    ("near miss: let path = x after a closed attribute", {"a": {"src/lib.rs": "#[inline] fn f() { let path = x; }", "README.md": PROSE}}, set(), set()),
    ("near miss: a literal #[path], keyword only in an unnamed README", {"a": {"src/lib.rs": '#[path = "imp.txt"] mod imp;', "src/imp.txt": "fn g() {}", "README.md": PROSE}}, set(), set()),
    ("near miss: a named file with the keyword in a comment", {"a": {"src/lib.rs": 'include!("imp.in");', "src/imp.in": "// @ here\nfn g() {}"}}, set(), set()),
    ("near miss: include_str! names the README, nothing reads it as Rust", {"a": {"src/lib.rs": '#![doc = include_str!("../README.md")]', "README.md": PROSE}}, set(), set()),
    ("near miss: a name in a file that includes nothing", {"a": {"src/lib.rs": 'mod t;', "src/t.rs": 'const F: &str = "imp.in";', "src/imp.in": CODE}}, set(), set()),
    ("a name in a file that holds a literal include!", {"a": {"src/lib.rs": 'mod t;', "src/t.rs": 'const F: &str = "imp.in"; include!("other.in");', "src/other.in": "", "src/imp.in": CODE}}, {"a"}, set()),
    ("near miss: a chain stops at a file that includes nothing", {"a": {"src/lib.rs": 'include!("imp.in");', "src/imp.in": 'const F: &str = "deep.txt";', "src/deep.txt": CODE}}, set(), set()),
    ("allowlisted RustCrypto crate", {"aes": {"src/lib.rs": CODE}}, set(), set()),
    ("allowlisted name, other repository", {"aes2": {"src/lib.rs": CODE}}, {"aes2"}, set()),
    ("first-party package is not scanned here", {"first": {"src/lib.rs": CODE}}, set(), set()),
]

REPOS = {"aes": "https://github.com/RustCrypto/block-ciphers", "aes2": "https://github.com/evil/block-ciphers"}


def load(policy: Path, tmp: Path):
    d = tmp / "judge"
    d.mkdir()
    (d / "policy.py").write_bytes(policy.read_bytes())
    (d / (KW + "-allowlist.txt")).write_text("aes\naes2 github.com/rustcrypto/\n")
    spec = importlib.util.spec_from_file_location("policy_under_test", d / "policy.py")
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def build(root: Path, pkgs: dict) -> list[dict]:
    meta = []
    for name, files in pkgs.items():
        pdir = root / name
        pdir.mkdir(parents=True)
        (pdir / "Cargo.toml").write_text(f'[package]\nname = "{name}"\nversion = "1.0.0"\n')
        for rel, text in files.items():
            p = pdir / rel
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(text.replace("@", KW))
        meta.append({"name": name, "version": "1.0.0", "manifest_path": str(pdir / "Cargo.toml"),
                     "source": None if name == "first" else "registry+https://github.com/rust-lang/crates.io-index",
                     "repository": REPOS.get(name, f"https://example.org/{name}")})
    return meta


def run(mod, root: Path, meta: list[dict], limit: float = 60.0) -> list[str] | None:
    out = json.dumps({"packages": meta})
    mod.subprocess = types.SimpleNamespace(
        run=lambda *a, **k: types.SimpleNamespace(returncode=0, stdout=out, stderr=""))
    r = mod.Report()
    t = threading.Thread(target=mod.check_deps, args=(root, r), daemon=True)
    t.start()
    t.join(limit)
    return None if t.is_alive() else r.v


def verdict(v: list[str]) -> tuple[set, set]:
    flagged = {m.split()[1] for m in v if m.startswith("dependency ") and "contains `" + KW + "`" in m}
    bad = {m.split()[1] for m in v if "can't be scanned (a symlink, not a regular file, or unreadable)" in m}
    return flagged, bad


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--policy", type=Path, required=True)
    ap.add_argument("--skip-time", action="store_true")
    a = ap.parse_args()
    fails = 0
    with tempfile.TemporaryDirectory() as t:
        tmp = Path(t)
        mod = load(a.policy, tmp)

        def check(name, root, meta, want_flag, want_bad, limit=60.0):
            nonlocal fails
            v = run(mod, root, meta, limit)
            if v is None:
                fails += 1
                print(f"FAIL {name}: still running after {limit:.0f} s")
                return
            got = verdict(v)
            ok = got == (want_flag, want_bad)
            fails += not ok
            print(("ok   " if ok else "FAIL ") + name + ("" if ok else f": got {got}, want {(want_flag, want_bad)}; {v}"))

        for i, (name, pkgs, want_flag, want_bad) in enumerate(CASES):
            root = tmp / f"c{i}"
            check(name, root, build(root, pkgs), want_flag, want_bad)

        # The exact message and file count (admit prints it as a detail line).
        root = tmp / "msg"
        meta = build(root, {"a": {"src/lib.rs": CODE, "src/build/x.rs": CODE, "README.md": PROSE}})
        v = run(mod, root, meta)
        want = [f"dependency a 1.0.0 contains `{KW}` (2 files) and is not allowlisted"]
        ok = v == want
        fails += not ok
        print(("ok   " if ok else "FAIL ") + f"message and count: {v}")

        # A forwarded file's message names the forwarding package.
        root = tmp / "fwd-msg"
        meta = build(root, {"a": {"src/lib.rs": "macro_rules! m { ($p:expr) => { include!($p) }; }"}, "b": FWD_README})
        v = run(mod, root, meta)
        want = [f"dependency b 1.0.0 contains `{KW}` (1 files; macros of a can read any of its files) and is not allowlisted"]
        ok = v == want
        fails += not ok
        print(("ok   " if ok else "FAIL ") + f"forwarding message: {v}")

        # An unreadable directory or file fails the package, named by its path in the package
        # (as root everything is readable: skip).
        if os.geteuid() != 0:
            root = tmp / "unreadable"
            meta = build(root, {"a": {"src/lib.rs": "pub fn f() {}", "src/hidden/x.rs": CODE},
                                "b": {"src/lib.rs": "pub fn f() {}", "src/x.rs": CODE}})
            os.chmod(root / "a" / "src" / "hidden", 0)
            os.chmod(root / "b" / "src" / "x.rs", 0)
            v = run(mod, root, meta)
            want = [f"dependency {p} 1.0.0: src/{x} can't be scanned (a symlink, not a regular file, or unreadable)"
                    for p, x in (("a", "hidden"), ("b", "x.rs"))]
            ok = v == want
            fails += not ok
            print(("ok   " if ok else "FAIL ") + f"unreadable directory and file: {v}")
            os.chmod(root / "a" / "src" / "hidden", 0o700)

        # Symlinks and special files fail the package and are never opened.
        root = tmp / "links"
        meta = build(root, {"a": {"src/lib.rs": "pub fn f() {}"}, "b": {"src/lib.rs": "pub fn f() {}"},
                            "c": {"src/lib.rs": "pub fn f() {}"}})
        outside = tmp / "outside"
        outside.mkdir()
        (outside / "x.rs").write_text(CODE.replace("@", KW))
        os.symlink(outside / "x.rs", root / "a" / "src" / "x.rs")
        os.symlink(outside, root / "b" / "src" / "linked")
        os.mkfifo(root / "c" / "src" / "pipe.rs")
        check("symlinked file, symlinked directory, FIFO", root, meta, set(), {"a", "b", "c"}, limit=20.0)

        if not a.skip_time:
            # Hostile shapes for the token pass (comment and string shapes are #554's).
            shapes = {"open attributes": "#[" * 200000, "include! calls": "include!(" * 100000,
                      "nested brackets": "(" * 300000 + ")" * 300000, "path keys": "#[a(" + "path = x, " * 100000,
                      "dollars": "include!(" + "$" * 500000, "escapes": '"' + "\\x41" * 200000 + '"'}
            for label, text in shapes.items():
                root = tmp / ("t-" + label.replace(" ", "-"))
                meta = build(root, {"a": {"src/lib.rs": text}})
                t0 = time.time()
                v = run(mod, root, meta, limit=30.0)
                dt = time.time() - t0
                ok = v is not None and dt < 10.0
                fails += not ok
                print(("ok   " if ok else "FAIL ") + f"time, {label}: {dt:.2f} s")
    print(f"{fails} failed")
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
