#!/usr/bin/env python3
"""Tests for ops/proposals/rust-lexer-strip.md (#554): the one-pass Rust lexer of the `unsafe` scans.

usage: test-strip.py [--skip-time] PATH...   (or cargo xtask protected-tests)

Each PATH is a file under test: ops/judge/policy.py (Python 3.11+, for its tomllib import) or
.claude/hooks/guard.py (Python 3.9, the macOS system python), or a copy of either, told apart by
its file name (`policy.py` or `guard.py`; any other name is a usage error). The runner passes
the entry's target and names the interpreter in JPDF_TOOL_PYTHON. Each case
is Rust text and whether the keyword must survive the strip (visible) or not (hidden: it is
inside a comment or a literal). Run against main's files, the "visible" cases with a hiding
form fail; with the proposal applied, every case passes. Exit 0 = all pass. --skip-time skips
the linear-time check, for main's files: their regexes take minutes on those shapes.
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
import re
import tempfile
import time
from pathlib import Path

KW = "un" + "safe"  # spelled in two parts so this file holds no bare keyword
U = re.compile(r"\b%s\b" % KW)

# (name, Rust text, visible). "@" stands for the keyword. "control" marks a case that main's
# regex strip already gets right; a fix must keep it.
CASES = [
    ("url string, then code", 'let u = "https://x"; @ { } let v = "";', True),
    ("crate doc attribute holding a URL", '#![doc(html_root_url = "https://docs.rs/x/1")]\nfn f() { @ { } }\nconst S: &str = "";', True),
    ("string holding //, in a macro_rules body", 'macro_rules! m { () => { let _u = "//"; @ { } let _v = ""; } }', True),
    ("escaped quote, then //", 'let s = "\\"//"; @ { } let t = "";', True),
    ("string continued over a line break, then //", 'let s = "a\\\n//"; @ { } let t = "";', True),
    ("byte string holding //", 'let s = b"//"; @ { } let t = b"";', True),
    ("raw string holding //", 'let s = r"//"; @ { } let t = "";', True),
    ("raw string with hashes holding a quote and //", 'let s = r##"a"#b//"##; @ { } let t = "";', True),
    ("char literal holding a quote", "let q = '\"'; @ { } let s = \"\";", True),
    ("byte char holding a quote", "let q = b'\"'; @ { } let s = \"\";", True),
    ("escaped char, then a string", "let a = '\\''; let b = \"x\"; @ { }", True),
    ("escaped quote char", "let q = '\\\"'; @ { } let s = \"\";", True),
    ("unicode-escape char holding a quote after it", "let a = '\\u{22}'; let q = '\"'; @ { } let s = \"\";", True),
    ("nested block comment closed once, then a quote", '/* /* */ " */ @ { } let s = "";', True),
    ("lifetimes, then strings (control)", "fn f<'a>(x: &'a str) -> &'a str { \"x\" } @ { }", True),
    ("label, then a char (control)", "'outer: loop { let c = 'x'; break 'outer; } @ { }", True),
    ("raw identifier r#r, then an escaped string", 'm!(r#r"\\" "; @ { } ; "");', True),
    ("string suffix r, then an escaped string", 'm!("x"r"\\" "; @ { } ; "");', True),
    ("char suffix b, then an escaped string", "m!('x'b\"\\\" \"; @ { } ; \"\");", True),
    ("lifetime 'r, then # and a string", "m!('r#\" x\" @ { } \"#\");", True),
    ("C string with an escaped quote", 'm!(c"\\" "; @ { } ; "");', True),
    ("raw C string under edition 2018 (identifier cr, then a string)", 'm!(cr"\\" "; @ { } ; "");', True),
    ("identifier ending in r with a combining mark", 'm!(x\u0301r"\\" "; @ { } ; "");', True),
    ("non-ASCII whitespace, then a raw string", 'let s =\u2028r"\\"; @ { } let t = "";', True),
    ("comment holding a quote (control)", '// don\'t "\n@ { }\nlet s = "x";', True),
    ("block comment holding a quote (control)", '/* " */ @ { } /* " */', True),
    ("unterminated string: the rest is code", 'let s = "abc @ { }', True),
    ("unterminated raw string: the rest is code", 'let s = r#" @ { }', True),
    ("unterminated block comment: the rest is code", "/* /* */ @ { }", True),
    ("over-long \\u escape (rustc rejects it), then code", "let c = '\\u{2200000000}'; @ { }", True),
    ("\\u escape with underscores, then a quote char", "let _a = ['\\u{4_______1}','\"']; @ { } let _s = \"\";", True),
    ("six-digit \\u escape, then a quote char", "let _a = ['\\u{10FFFF}','\"']; @ { } let _s = \"\";", True),
    ("\\x escape, then a quote char", "let _a = ['\\x22','\"']; @ { } let _s = \"\";", True),
    ("byte \\x escape, then a quote char", "let _a = [b'\\x22',b'\"']; @ { } let _s = \"\";", True),
    ("shebang line holding a quote", '#!/usr/bin/env x "\nfn f() { @ { } }\nconst S: &str = "x";', True),
    ("shebang line opening a block comment", '#!/x /*\nfn f() { @ { } }\nconst S: &str = "*/";', True),
    ("shebang line, a doc comment, then [ and a quote", '#! /** d */ [ "\nfn f() { @ { } }\nconst S: &str = "";', True),
    ("shebang line, a /*! doc comment, then [ and a quote", '#! /*! x */ [ "\nfn f() { @ { } }\nconst S: &str = "x";', True),
    ("inner attribute after an empty /**/ comment on line 1", '#! /**/ [doc = "x"] fn f() { @ { } }', True),
    ("a thousand byte order marks (rustc rejects all but one), then code", "\ufeff" * 1000 + "fn f() { @ { } }", True),
    ("inner attribute on line 1 (control)", '#![doc = "x"] fn f() { @ { } }', True),
    ("inner attribute after a comment on line 1", '#! /* c */ [doc = "x"] fn f() { @ { } }', True),
    ("byte order mark, then a raw string", '\ufeffr"\\".len() + @ { f() } //"', True),
    ("lone CR inside a line comment, then a quote", '// note\r"\nfn f() { @ { } }\nconst S: &str = "x";', True),
    ("shebang line holding the keyword", "#!/usr/bin/env @\nfn f() {}", False),
    ("line comment", "// @ is banned\nfn f() {}", False),
    ("doc comment", "/// @\n//! @\nfn f() {}", False),
    ("block comment", "/* @ */ fn f() {}", False),
    ("nested block comment", "/* a /* @ */ @ */ fn f() {}", False),
    ("string", 'let s = "@";', False),
    ("string with an escaped quote", 'let s = "\\" @ \\"";', False),
    ("byte string", 'let s = b"@";', False),
    ("raw string", 'let s = r#"a " @ "#;', False),
    ("raw byte string", 'let s = br##"a "# @ "##;', False),
    ("C string", 'let s = c"@";', False),
    ("multi-line string", 'let s = "a\n@\nb";', False),
]


def load(path, name):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def visible(views):
    return any(U.search(v) for v in views)


def run_table(label, views_of, fails):
    for name, text, want in CASES:
        src = text.replace("@", KW)
        got = visible(views_of(src))
        if got != want:
            fails.append("%s: %s: keyword %s, expected %s" % (label, name, "visible" if got else "hidden",
                                                             "visible" if want else "hidden"))


def run_lines(label, strip, fails):
    """Each blanked comment or literal keeps its line breaks."""
    src = 'fn a() {}\n/* one\ntwo */\nlet s = "x\ny";\nlet r = r#"\n"#;\n@ { }\n'.replace("@", KW)
    for code in strip(src):
        lines = [i for i, line in enumerate(code.split("\n"), 1) if U.search(line)]
        if lines != [8] or code.count("\n") != src.count("\n"):
            fails.append("%s: line numbers: keyword on lines %s, expected [8]" % (label, lines))


def run_time(label, strip, fails):
    """Hostile shapes stay linear: 1 MB of each in well under a second on a laptop."""
    shapes = ["/*" * 500000, "'" * 1000000, "r" + "#" * 1000000, "r#" * 500000, "'a" * 500000,
              'r#"' * 330000, '"' + "a\\" * 500000, "x" * 1000000, "b'" * 500000, '"x"r' * 250000,
              "'\\u{_" * 200000, "#!" + " /**/" * 200000, "\ufeff#!" + " " * 1000000, "\ufeff" * 1000000]
    t = time.time()
    for s in shapes:
        strip(s)
    if time.time() - t > 10:
        fails.append("%s: hostile shapes took %.1f s (expected linear time)" % (label, time.time() - t))


def test_policy(path, fails, timed):
    P = load(path, "policy_under_test")
    views = getattr(P, "rust_views", None) or (lambda s: [P.strip_rust(s)])  # main has no rust_views
    run_table("policy", views, fails)
    run_lines("policy", views, fails)
    if timed:
        run_time("policy", views, fails)
    with tempfile.TemporaryDirectory() as d:
        root = Path(d)
        (root / "a.rs").write_text('#![doc(html_root_url = "https://docs.rs/x/1")]\n/*\n*/\nfn f() { @ { } }\n'
                                   .replace("@", KW))
        # Bytes, so no newline translation: a lone CR in a // comment (rustc ends it at LF only),
        # and form feed, vertical tab and U+2028 inside a comment (no line break for rustc).
        (root / "b.rs").write_bytes('// note\r"\nfn f() { @ { } }\nconst S: &str = "x";\n'.replace("@", KW).encode())
        (root / "c.rs").write_bytes('\x0c\x0b// a\u2028b\nfn f() { @ { } }\n'.replace("@", KW).encode())
        r = P.Report()
        P.check_sources(root, r)
        want = ["%s:2: `%s` is forbidden in first-party code" % (n, KW) for n in ("b.rs", "c.rs")]
        want.insert(0, "a.rs:4: `%s` is forbidden in first-party code" % KW)
        r.v.sort()
        if r.v != want:
            fails.append("policy: check_sources reported %r, expected %r" % (r.v, want))


def test_guard(path, fails, timed):
    G = load(path, "guard_under_test")
    run_table("guard", lambda s: [G.strip_code(s)], fails)
    if timed:
        run_time("guard", G.strip_code, fails)
    for name, text, want in CASES:
        try:
            G.check_rust(text.replace("@", KW))
            blocked = False
        except G.Block:
            blocked = True
        if blocked != want:
            fails.append("guard: check_rust: %s: blocked=%s, expected %s" % (name, blocked, want))


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("paths", nargs="+", metavar="PATH")
    ap.add_argument("--skip-time", action="store_true")
    a = ap.parse_args()
    tests = {"policy.py": (test_policy, 1), "guard.py": (test_guard, 2)}
    for p in a.paths:
        if Path(p).name not in tests:
            ap.error("%s: the file name must be policy.py or guard.py" % p)
    fails = []
    n = 0
    for p in a.paths:
        test, checks = tests[Path(p).name]
        test(p, fails, not a.skip_time)
        n += len(CASES) * checks
    for f in fails:
        print("FAIL " + f)
    print("rust-lexer-strip: %d failure(s), %d table checks" % (len(fails), n))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
