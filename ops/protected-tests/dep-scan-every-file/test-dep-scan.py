#!/usr/bin/env python3
"""Tests for ops/proposals/dep-scan-every-file.md (#629): the judge's dependency `unsafe` scan.

usage: test-dep-scan.py [--skip-time] POLICY   (or cargo xtask protected-tests)

POLICY is the file under test: ops/judge/policy.py or a copy of it (Python 3.11+, for its
tomllib import; the runner passes it as the entry's target and names the interpreter in
JPDF_TOOL_PYTHON). The test copies it into a temporary directory next to a test allowlist, builds
fixture packages there and runs its `check_deps` with `cargo metadata` replaced by a fake that
lists them, so main's file and the patched one run the same cases. Each case is a set of
packages and the packages whose violations it expects. Against main's file the cases with a
hiding form fail; with the proposal applied, every case passes. Exit 0 = all pass. --skip-time
skips the linear-time cases.
"""
import os
import sys

# The runner (`cargo xtask protected-tests`) starts this file directly, so `env python3` picks
# the interpreter, and macOS's /usr/bin/python3 is 3.9. Rerun once under the one the manifest's
# `python=` tool names (JPDF_TOOL_PYTHON); run by hand without it, the plain `python3` stays.
_PY = os.environ.get("JPDF_TOOL_PYTHON")
if _PY and os.environ.get("JPDF_TEST_REEXEC") != _PY:
    os.environ["JPDF_TEST_REEXEC"] = _PY
    os.execv(_PY, [_PY, "-I", os.path.abspath(__file__), *sys.argv[1:]])

import argparse
import importlib.util
import json
import tempfile
import threading
import time
import types
from pathlib import Path

KW = "un" + "safe"  # spelled in two parts so this file holds no bare keyword
CODE = "fn g() { @ { } }"  # "@" stands for the keyword
PROSE = "This crate has no `@` code.\n"  # a backtick: rustc can't lex it as Rust
PLAIN = "This crate has no @ code.\n"  # no backtick: it could be Rust
SKIP = ["target", ".git", "node_modules", "dist", "build", "DerivedData", ".build", "worktrees",
        "fuzz/corpus", "fuzz/artifacts"]
NOT_UTF8 = b"\xff\xfe fn g() { @ { } }"
NFD_NAME = "src/cáfé.in"  # a name in NFD form

# (name, {package: {path: text or bytes}}, packages flagged as holding the keyword, packages
# with a bad file). Each hiding form puts the keyword in a file main's scan never reads.
CASES = [
    ("control: keyword in src/lib.rs", {"a": {"src/lib.rs": "pub " + CODE}}, {"a"}, set()),
    ("control: clean code, keyword in a README with backticks", {"a": {"src/lib.rs": "pub fn f() {}", "README.md": PROSE}}, set(), set()),
    *[(f"keyword under src/{d}/", {"a": {"src/lib.rs": "mod x;", f"src/{d}/x.rs": CODE}}, {"a"}, set()) for d in SKIP],
    ("keyword under a top-level build/", {"a": {"src/lib.rs": "", "build/x.rs": CODE}}, {"a"}, set()),
    ("include! of a literal .in file", {"a": {"src/lib.rs": 'include!("imp.in");', "src/imp.in": CODE}}, {"a"}, set()),
    ("#[path] to a .txt file", {"a": {"src/lib.rs": '#[path = "imp.txt"] mod imp;', "src/imp.txt": CODE}}, {"a"}, set()),
    ("computed include!(concat!)", {"a": {"src/lib.rs": 'include!(concat!("im", "p.in"));', "src/imp.in": CODE}}, {"a"}, set()),
    ("macro-assembled path attribute (R1.4)", {"a": {"src/lib.rs": 'macro_rules! m { ($k:ident, $v:literal) => { #[$k = $v] mod imp; } } m!(path, "imp.txt");', "src/imp.txt": CODE}}, {"a"}, set()),
    ("README read through another package's macro (R1.4)", {"a": {"src/lib.rs": "macro_rules! m { ($($t:tt)*) => { #[$($t)*] mod x; } }"}, "b": {"src/lib.rs": 'a::m!(path = "../README.md");', "README.md": CODE}}, {"b"}, set()),
    ("module file in another case, IMP.RS (R1.3)", {"a": {"src/lib.rs": "mod imp;", "src/IMP.RS": CODE}}, {"a"}, set()),
    ("module file in another case holding a backtick (R1.3)", {"a": {"src/lib.rs": "mod imp;", "src/Imp.Rs": "// `x`\n" + CODE + " const S: &str = \"`\";"}}, {"a"}, set()),
    ("a file with an NFD name (R1.3)", {"a": {"src/lib.rs": 'include!("caf\\u{e9}.in");', NFD_NAME: CODE}}, {"a"}, set()),
    ("CRLF file read through a line continuation (R1.5)", {"a": {"src/lib.rs": b'include!("im\\\r\n    p.in");\r\n', "src/imp.in": CODE.encode().replace(b" { }", b" {\r\n}")}}, {"a"}, set()),
    ("a file another package includes from outside it (R1.6)", {"a": {"src/lib.rs": 'include!("../../b/x.txt");'}, "b": {"src/lib.rs": "", "x.txt": CODE}}, {"b"}, set()),
    ("fail closed: prose without a backtick could be Rust", {"a": {"src/lib.rs": "", "README.md": PLAIN}}, {"a"}, set()),
    ("fail closed: a backtick, but the file holds /* (strip_rust misreads nested comments)", {"a": {"src/lib.rs": "", "x.txt": "/* /* */ `x` */ " + CODE}}, {"a"}, set()),
    ("fail closed: a backtick main's strip_rust exposes after a // string", {"a": {"src/lib.rs": "", "x.in": 'const A: &str = "//";\nconst B: &str = "`"; ' + CODE}}, {"a"}, set()),
    ("near miss: a backtick after an apostrophe (a lifetime, not a literal)", {"a": {"src/lib.rs": "", "README.md": "It's `@` free.\n"}}, set(), set()),
    ("fail closed: a backtick after a possible char literal 'x'", {"a": {"src/lib.rs": "", "README.md": "Use 'x' for `@` here.\n"}}, {"a"}, set()),
    ("fail closed: a backtick after a possible escape char literal", {"a": {"src/lib.rs": "", "README.md": "A '\\n is `@` here.\n"}}, {"a"}, set()),
    ("fail closed: a backtick inside a char literal", {"a": {"src/lib.rs": "", "x.in": "const C: char = '`'; " + CODE}}, {"a"}, set()),
    ("fail closed: a backtick after a quote", {"a": {"src/lib.rs": "", "README.md": "See \"x\" and `@`.\n"}}, {"a"}, set()),
    ("fail closed: a backtick on a // line", {"a": {"src/lib.rs": "", "x.in": "// `\n" + CODE}}, {"a"}, set()),
    ("near miss: a later backtick on a line without //", {"a": {"src/lib.rs": "", "README.md": "See https://x.org/ for `y`.\nNo `@` here.\n"}}, set(), set()),
    ("fail closed: every backtick before the first quote is after a //", {"a": {"src/lib.rs": "", "README.md": "See https://x.org/ `y`.\nA \"q\" then `@`.\n"}}, {"a"}, set()),
    ("near miss: a single / opens no comment", {"a": {"src/lib.rs": "", "x.in": "// a\n/`\n" + CODE}}, set(), set()),
    ("near miss: a backtick on the line after a // line", {"a": {"src/lib.rs": "", "x.md": "// x\n`y` @\n"}}, set(), set()),
    ("module file in another case after a // string (R1.3)", {"a": {"src/lib.rs": "mod imp;", "src/IMP.RS": 'const A: &str = "//";\nconst B: &str = "`"; ' + CODE}}, {"a"}, set()),
    ("near miss: the keyword only in a comment of a .txt file", {"a": {"src/lib.rs": "", "x.txt": "// @ here\nfn g() {}"}}, set(), set()),
    ("near miss: the keyword only in a string of a .txt file", {"a": {"src/lib.rs": "", "x.txt": 'const S: &str = "@";'}}, set(), set()),
    ("fail closed: a backtick only inside a string, code holds the keyword", {"a": {"src/lib.rs": "", "x.txt": 'const S: &str = "`"; ' + CODE}}, {"a"}, set()),
    ("near miss: a file that isn't UTF-8 can't be Rust source", {"a": {"src/lib.rs": "", "x.bin": NOT_UTF8}}, set(), set()),
    (".rs files are scanned as main scans them: not UTF-8", {"a": {"src/lib.rs": NOT_UTF8}}, {"a"}, set()),
    (".rs files are scanned as main scans them: a backtick in code", {"a": {"src/lib.rs": "` " + CODE}}, {"a"}, set()),
    (".RS files too, in any case", {"a": {"src/lib.rs": "mod imp;", "src/IMP.RS": "` " + CODE}}, {"a"}, set()),
    ("a shebang line holding a backtick, .rs (R2.1)", {"a": {"src/lib.rs": "#!`x`\npub " + CODE}}, {"a"}, set()),
    ("a shebang line holding a backtick, included file (R2.1)", {"a": {"src/lib.rs": 'include!("imp.in");', "src/imp.in": "#!`x`\n" + CODE}}, {"a"}, set()),
    ("a shebang line after a byte order mark (R2.1)", {"a": {"src/lib.rs": "", "imp.in": "\ufeff#!`x`\n" + CODE}}, {"a"}, set()),
    # With rust-lexer-strip (#646) applied, strip_rust drops a shebang line as rustc does, so the
    # keyword on it is not code.
    ("near miss: a shebang line alone, no line break, holds the keyword (R2.1, #646)", {"a": {"src/lib.rs": "", "imp.in": "#!`x` " + CODE}}, set(), set()),
    ("near miss: a backtick in code on the line after a shebang", {"a": {"src/lib.rs": "", "x.in": "#!x\n`y` " + CODE}}, set(), set()),
    ("near miss: #! not at the start is no shebang", {"a": {"src/lib.rs": "", "x.in": " #!`y` " + CODE}}, set(), set()),
    ("fail closed: a possible frontmatter block (R2.2)", {"a": {"src/lib.rs": "", "x.in": "\n---\n`x`\n---\n" + CODE}}, {"a"}, set()),
    ("fail closed: frontmatter after a byte order mark (R3.3)", {"a": {"src/lib.rs": "", "x.in": "\ufeff\n---\n`x`\n---\n" + CODE}}, {"a"}, set()),
    ("fail closed: frontmatter after a shebang line (R3.2)", {"a": {"src/lib.rs": "", "x.in": "#!/usr/bin/env cargo\n---\n`x`\n---\n" + CODE}}, {"a"}, set()),
    ("fail closed: frontmatter after U+200E, rustc whitespace (R3.2)", {"a": {"src/lib.rs": "", "x.in": "\u200e---\n`x`\n---\n" + CODE}}, {"a"}, set()),
    # With #646, .rs files are read as read_rust reads them (no newline translation): rustc ends
    # a // comment only at LF, so the keyword after a lone CR is still in the comment.
    ("near miss: .rs file, a lone CR does not end a // comment (R3.1, #646)", {"a": {"src/lib.rs": b"// x\r@ fn h() {}\n"}}, set(), set()),
    ("near miss: a dash later in the file is no frontmatter", {"a": {"src/lib.rs": "", "x.in": "`x` - " + CODE}}, set(), set()),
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
            data = text if isinstance(text, bytes) else text.encode()
            p.write_bytes(data.replace(b"@", KW.encode()))
        meta.append({"name": name, "version": "1.0.0", "manifest_path": str(pdir / "Cargo.toml"),
                     "source": None if name == "first" else "registry+https://github.com/rust-lang/crates.io-index",
                     "repository": REPOS.get(name, f"https://example.org/{name}")})
    return meta


METADATA = ["cargo", "metadata", "--format-version", "1", "--locked", "--all-features"]


def run(mod, root: Path, meta: list[dict], limit: float = 60.0) -> list[str] | None:
    """check_deps with `cargo metadata` faked. A command other than METADATA (with
    --all-features, so optional-feature dependencies stay in the scan, #951 G2) fails the run."""
    out = json.dumps({"packages": meta})

    def fake(cmd, *a, **k):
        if list(cmd) != METADATA:
            return types.SimpleNamespace(returncode=1, stdout="", stderr=f"unexpected command {cmd!r}")
        return types.SimpleNamespace(returncode=0, stdout=out, stderr="")
    mod.subprocess = types.SimpleNamespace(run=fake)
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
    ap.add_argument("policy", type=Path)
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
        meta = build(root, {"a": {"src/lib.rs": CODE, "src/build/x.rs": CODE, "README.md": PROSE, "x.txt": PLAIN}})
        v = run(mod, root, meta)
        want = [f"dependency a 1.0.0 contains `{KW}` (3 files) and is not allowlisted"]
        ok = v == want
        fails += not ok
        print(("ok   " if ok else "FAIL ") + f"message and count: {v}")

        # A path with a control character is printed escaped (R1.7).
        root = tmp / "ctl"
        meta = build(root, {"a": {"src/lib.rs": "pub fn f() {}"}})
        os.symlink("lib.rs", root / "a" / "src" / "x\n::stop-commands::y")
        v = run(mod, root, meta)
        want = ["dependency a 1.0.0: src/x\\x0a::stop-commands::y can't be scanned (a symlink, not a regular file, or unreadable)"]
        ok = v == want
        fails += not ok
        print(("ok   " if ok else "FAIL ") + f"control character escaped: {v}")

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
            shapes = {"# then 1 MB of spaces": {"x.in": "#" + " " * 1000000 + "x"},
                      "include! then 1 MB of spaces": {"x.in": 'include!(""' + " " * 1000000},
                      "20,000 small files": {f"d/f{i}.dat": CODE for i in range(20000)},
                      "a 14 MB text file": {"x.in": 'include!("");\n' * 1000000},
                      "5 MB of backticks after // on one line": {"x.in": "//" + "`" * 5000000 + "\n" + CODE},
                      "2 million // lines with a backtick": {"x.in": "// `\n" * 2000000 + CODE}}
            for label, files in shapes.items():
                root = tmp / ("t-" + label.replace(" ", "-").replace(",", ""))
                meta = build(root, {"a": {"src/lib.rs": "", **files}})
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
