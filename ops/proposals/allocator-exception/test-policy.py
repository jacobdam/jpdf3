#!/usr/bin/env python3
"""Tests of ops/judge/policy.py's allocator exception (ops/proposals/allocator-exception.md).

usage: test-policy.py [--policy PATH] [--protected PATH] [--work DIR]

--policy is the policy under test (default: the live ops/judge/policy.py); --protected is the
protected list it reads (default: the protected.txt next to it). Each case copies the policy
into a scratch judge directory with the list it needs, builds a fixture tree and runs the
policy on it. The fixture's jpdf-alloc files come from the proposal's BEGIN/END blocks, so the
files the owner commits are the files tested. Exit 0 when every case passes.
"""
from __future__ import annotations

import argparse
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
PROPOSAL = HERE.parent / "allocator-exception.md"
SYS = "crates/jpdf-alloc/src/sys.rs"
LIB = "crates/jpdf-alloc/src/lib.rs"
SAFE = "crates/jpdf-alloc/src/safe.rs"
PKG = "crates/jpdf-alloc/Cargo.toml"
FAILS: list[str] = []
COUNT = [0]


def block(name: str) -> str:
    text = PROPOSAL.read_text()
    m = re.search(rf"<!-- BEGIN {re.escape(name)} -->\n```\w+\n(.*?)```\n<!-- END {re.escape(name)} -->", text, re.S)
    if not m:
        sys.exit(f"test-policy: no {name} block in {PROPOSAL}")
    return m.group(1)


class Tree:
    """A fixture tree: path -> text. `run` writes it and runs the policy on it."""

    def __init__(self, files: dict[str, str], links: dict[str, str] | None = None):
        self.files = dict(files)
        self.links = dict(links or {})

    def set(self, path: str, text: str) -> "Tree":
        t = Tree(self.files, self.links)
        t.files[path] = text
        return t

    def link(self, path: str, target: str) -> "Tree":
        t = Tree(self.files, self.links)
        t.links[path] = target
        return t

    def edit(self, path: str, old: str, new: str) -> "Tree":
        src = self.files[path]
        if src.count(old) != 1:
            sys.exit(f"test-policy: fixture edit of {path} does not match exactly once: {old!r}")
        return self.set(path, src.replace(old, new))

    def append(self, path: str, text: str) -> "Tree":
        return self.set(path, self.files[path] + text)

    def drop(self, path: str) -> "Tree":
        t = Tree(self.files, self.links)
        del t.files[path]
        return t


def base() -> Tree:
    return Tree({
        "rust-toolchain.toml": (REPO / "rust-toolchain.toml").read_text(),
        "Cargo.toml": (REPO / "Cargo.toml").read_text(),
        "supply-chain/config.toml": "\n",
        "crates/x/Cargo.toml": '[package]\nname = "x"\nversion = "0.0.0"\n\n[lints]\nworkspace = true\n',
        "crates/x/src/lib.rs": "#![forbid(unsafe_code)]\npub fn f() {}\n",
        PKG: block("Cargo.toml"),
        LIB: block("lib.rs"),
        SYS: block("sys.rs"),
        SAFE: block("safe.rs"),
    })


def run(args, tree: Tree, protected: str) -> tuple[int, str]:
    COUNT[0] += 1
    d = Path(tempfile.mkdtemp(prefix=f"case{COUNT[0]}-", dir=args.work))
    judge = d / "judge"
    judge.mkdir()
    shutil.copyfile(args.policy, judge / "policy.py")
    (judge / "protected.txt").write_text(protected)
    root = d / "tree"
    for rel, text in tree.files.items():
        p = root / rel
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_text(text)
    for rel, target in tree.links.items():
        (root / rel).parent.mkdir(parents=True, exist_ok=True)
        os.symlink(target, root / rel)
    p = subprocess.run([sys.executable, "-I", str(judge / "policy.py"), "--root", str(root)],
                       capture_output=True, text=True, check=False)
    shutil.rmtree(d)
    return p.returncode, p.stdout + p.stderr


def expect(name: str, ok: bool, out: str) -> None:
    if not ok:
        FAILS.append(name)
        print(f"FAIL: {name}\n{out}")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--policy", type=Path, default=REPO / "ops/judge/policy.py")
    ap.add_argument("--protected", type=Path)
    ap.add_argument("--work", type=Path)
    args = ap.parse_args()
    args.protected = args.protected or args.policy.parent / "protected.txt"
    prot = args.protected.read_text()
    if not re.search(rf"^{re.escape(SYS)}$", prot, re.M):
        sys.exit(f"test-policy: {args.protected} doesn't list {SYS}")
    unlisted = re.sub(rf"^{re.escape(SYS)}\n", "", prot, flags=re.M)
    if args.work:
        args.work.mkdir(parents=True, exist_ok=True)

    def passes(name: str, tree: Tree, protected: str = prot) -> None:
        rc, out = run(args, tree, protected)
        expect(name, rc == 0 and "## Policy: PASS" in out, out)

    def fails(name: str, tree: Tree, needle: str, protected: str = prot) -> None:
        rc, out = run(args, tree, protected)
        expect(name, rc == 1 and needle in out, out)

    b = base()
    sys_src = b.files[SYS]

    # The exception, and its protected-list condition.
    passes("base tree", b)
    fails("sys.rs not in protected.txt", b, f"{SYS}:", unlisted)
    fails("sys.rs not in protected.txt: reported as plain unsafe", b, "`unsafe` is forbidden", unlisted)

    # The same text anywhere else.
    for where in ("crates/x/src/sys.rs", "crates/jpdf-alloc/src/other.rs", "crates/jpdf-alloc/tests/t.rs"):
        fails(f"sys.rs text in {where}", b.set(where, sys_src), f"{where}:")
    nl = len(b.files[LIB].splitlines()) + 1  # the line an appended line of lib.rs lands on
    fails("unsafe block in jpdf-alloc lib.rs", b.append(LIB, "pub fn g() { unsafe {} }\n"),
          f"{LIB}:{nl}: `unsafe` is forbidden")
    fails("allow(unsafe_code) in jpdf-alloc lib.rs", b.append(LIB, "#[allow(unsafe_code)]\nfn g() {}\n"),
          f"{LIB}:{nl}: relaxing denied lint(s) ['unsafe_code']")
    fails("allow(unwrap_used) in sys.rs", b.append(SYS, "#[allow(clippy::unwrap_used)]\nfn g() {}\n"),
          "relaxing denied lint(s) ['unwrap_used']")
    passes("allow(unsafe_code) in sys.rs (near miss)", b.append(SYS, "#[allow(unsafe_code)]\nfn g() {}\n"))

    # The crate's structure: lib.rs is fixed code, every other .rs file starts with forbid
    # (PR #553 R1.1, R1.2, R2.1 to R2.3).
    fixed = "its code must be exactly"
    evil = "#![allow(unsafe_code)]\npub fn g(p: *const u8) -> u8 {\n    unsafe { *p }\n}\n"
    with_evil = b.set("crates/jpdf-alloc/src/evil.txt", evil).set("docs/e.txt", evil)
    trick = ('#[allow(unsafe_code, reason = "//")]\npub fn g(p: *const u8) -> u8 {\n    unsafe { *p }\n}\n'
             'const _: &str = "";\n')
    for what, line in (
        ("#[path] module", '#[path = "evil.txt"]\nmod evil;\n'),
        ("cfg_attr path module", '#[cfg_attr(all(), path = "../../../docs/e.txt")]\nmod e;\n'),
        ("include!", 'include!("evil.txt");\n'),
        ("include with a space", 'include !("../../../docs/e.txt");\n'),
        ("renamed include", 'use core::include as inc;\ninc!("../../../docs/e.txt");\n'),
        ("mod build", "mod build;\n"),
        ("a macro from another crate", "x::m!(g);\n"),
        ("the string-hidden fragment", trick),
        ("a pub use of another module", "pub use sys::*;\n"),
        ("a plain item", "pub const N: usize = 1;\n"),
    ):
        fails(f"lib.rs with {what}", with_evil.append(LIB, line), f"{LIB}: {fixed}")
    passes("lib.rs with pub use safe::* (near miss)", b.append(LIB, "pub use safe::*;\n"))
    passes("lib.rs with pub use safe::{A, B} (near miss)", b.append(LIB, "pub use safe::{A, B};\n"))
    fails("lib.rs with an item after a re-export on its line",
          with_evil.append(LIB, '#[path = "evil.txt"] mod evil; pub use safe::A;\n'), f"{LIB}: {fixed}")
    passes("lib.rs with more // comment lines (near miss)", b.append(LIB, "// note\n\n/// doc\n"))
    fails("lib.rs with a block comment", b.append(LIB, "/* note */\n"), f"{LIB}: {fixed}")
    fails("lib.rs with mod sys before mod safe", b.edit(LIB, "mod safe;\nmod sys;", "mod sys;\nmod safe;"),
          f"{LIB}: {fixed}")
    fails("lib.rs without mod safe", b.edit(LIB, "mod safe;\n", ""), f"{LIB}: {fixed}")
    fails("lib.rs without the re-export", b.edit(LIB, "pub use sys::CappedAlloc;\n", ""), f"{LIB}: {fixed}")
    fails("lib.rs missing", b.drop(LIB), f"{LIB}: {fixed}")
    fails("safe.rs missing", b.drop(SAFE), f"{SAFE}: must exist")
    fails("safe/mod.rs instead", b.drop(SAFE).set("crates/jpdf-alloc/src/safe/mod.rs", b.files[SAFE]),
          f"{SAFE}: must exist")
    fails("safe/mod.rs beside safe.rs", b.set("crates/jpdf-alloc/src/safe/mod.rs", b.files[SAFE]),
          "src/safe/mod.rs must not")
    fails("safe.rs without forbid", b.set(SAFE, "//! doc\npub fn f() {}\n"), f"{SAFE}: must start with")
    first = "must start with #![forbid(unsafe_code)]"
    for where in ("src/safe/x.rs", "tests/t.rs", "tests/t/main.rs", "examples/e.rs", "benches/b.rs",
                  "src/bin/b.rs", "src/build/mod.rs", "src/target/x.rs", "src/dist/x.rs", "src/sys/mod.rs",
                  "dist/x.rs", "build/x.rs"):
        rel = f"crates/jpdf-alloc/{where}"
        fails(f"{where} without forbid first", b.set(rel, evil), f"{rel}: {first}")
        passes(f"{where} with forbid first (near miss)", b.set(rel, "#![forbid(unsafe_code)]\npub fn f() {}\n"))
    t = "crates/jpdf-alloc/tests/t.rs"
    fails("forbid after a use", b.set(t, "use std::mem;\n#![forbid(unsafe_code)]\n"), f"{t}: {first}")
    fails("forbid after a block comment", b.set(t, "/* x */\n#![forbid(unsafe_code)]\n"), f"{t}: {first}")
    fails("deny instead of forbid", b.set(t, "#![deny(unsafe_code)]\n"), f"{t}: {first}")
    fails("an empty .rs file", b.set(t, ""), f"{t}: {first}")
    # A Rust `//` comment ends only at "\n": a forbid after another line separator is part of the comment
    # (PR #553 R3.1).
    for sep in "\r \x0b \x0c \x1c \x1d \x1e \x85 \u2028 \u2029".split(" "):
        hidden = f"//{sep}#![forbid(unsafe_code)]\n{trick}"
        for rel in (t, SAFE, "crates/jpdf-alloc/src/main.rs"):
            fails(f"forbid hidden in a comment by U+{ord(sep):04X} in {rel}", b.set(rel, hidden), f"{rel}: {first}")
        fails(f"forbid hidden in a //! comment by U+{ord(sep):04X}", b.set(t, f"//! doc{sep}#![forbid(unsafe_code)]\n"),
              f"{t}: {first}")
    passes("CRLF line ends (near miss)", b.set(t, "//! doc\r\n#![forbid(unsafe_code)]\r\npub fn f() {}\r\n"))
    passes("forbid after //! lines (near miss)", b.set(t, "//! doc\n\n// note\n#![forbid(unsafe_code)]\n"))
    passes("the crate's own target/ is not checked (near miss)", b.set("crates/jpdf-alloc/target/x.rs", "fn f() {}\n"))
    passes("a .txt file (near miss: only forbid scopes can mount it)", b.set("crates/jpdf-alloc/src/e.txt", evil))
    fails("a file symlink", b.link("crates/jpdf-alloc/src/l.rs", "../../x/src/lib.rs"),
          "crates/jpdf-alloc/src/l.rs: symlinks are not allowed")
    fails("a directory symlink", b.link("crates/jpdf-alloc/tests", "../x/src"),
          "crates/jpdf-alloc/tests: symlinks are not allowed")
    passes("a symlink outside the crate (near miss)", b.link("crates/x/src/l.rs", "lib.rs"))

    # Banned tokens in sys.rs, each named; the same in comments, strings and longer words pass.
    bad = [
        ('extern "C" fn e() {}\n', "extern"),
        ('core::arch::global_asm!("");\n', "global_asm!"),
        ('fn a() { core::arch::asm!(""); }\n', "asm!"),
        ("#[no_mangle]\nfn n() {}\n", "no_mangle"),
        ('#[export_name = "e"]\nfn n() {}\n', "export_name"),
        ('#[link_section = ".x"]\nstatic S: u8 = 0;\n', "link_section"),
        ('#[link(name = "m")]\nfn l() {}\n', "#[link"),
        ('include!("x.txt");\n', "include!"),
        ('const T: &str = include_str!("x.txt");\n', "include_str!"),
        ('const B: &[u8] = include_bytes!("x.txt");\n', "include_bytes!"),
        ('#[path = "x.txt"]\nstruct P;\n', "#[path"),
        ("macro_rules! m { () => {}; }\n", "macro_rules!"),
        ("mod m {}\n", "mod"),
    ]
    for text, token in bad:
        fails(f"banned in sys.rs: {token}", b.append(SYS, text), f"`{token}` is not allowed in the allocator exception")
        commented = "".join(f"// {line}\n" for line in text.splitlines())
        passes(f"banned token in a comment (near miss): {token}", b.append(SYS, commented))
    passes("banned tokens in a string (near miss)",
           b.append(SYS, 'const S: &str = "extern mod include! macro_rules! #[path asm! no_mangle";\n'))
    passes("banned tokens inside longer words (near miss)",
           b.append(SYS, "fn external_module_paths() { let linked = 0; let _ = linked; }\n"))
    # #632 CX.8: whitespace or a comment before a macro's bang still names the macro.
    spaced = [
        ('core::arch::global_asm !("");\n', "global_asm !"),
        ('fn a() { core::arch::asm /* c */ !(""); }\n', "asm !"),
        ('include\n!("x.txt");\n', "include !"),
        ('const T: &str = include_str ! ("x.txt");\n', "include_str !"),
        ("macro_rules !m { () => {}; }\n", "macro_rules !"),
        # Rust's whitespace also holds U+200E and U+200F, which Python's \s doesn't (R1.1).
        ('include\u200e!("x.txt");\n', "include\u200e!"),
        ('core::arch::global_asm\u200f!("");\n', "global_asm\u200f!"),
        ('#\u200e[link(name = "m")]\nfn l() {}\n', "#\u200e[link"),
        ('#[\u200fpath = "x.txt"]\nstruct P;\n', "#[\u200fpath"),
        # `#` and `!` are separate tokens to rustc (R2.1).
        ('# ! [path = "x.txt"]\n', "# ! [path"),
        ('# ! [link(name = "m")]\n', "# ! [link"),
        # A renamed macro is invoked by another name; its `use` still names it (R1.2).
        ('use std::include as inc;\nfn i() { inc!("x.txt"); }\n', "include"),
        ("use core::arch::global_asm as g;\n", "global_asm"),
        ("use core::arch::asm as a;\n", "asm"),
    ]
    for text, token in spaced:
        fails(f"banned in sys.rs, spaced bang: {token!r}", b.append(SYS, text),
              f"`{token}` is not allowed in the allocator exception")
    passes("a macro's name inside longer words (near miss)",
           b.append(SYS, "fn c(asm_n: u8, included: u8) -> bool { asm_n != 0 && included != 0 }\n"))
    # #632 AS.2: a string literal holding `//` or `/*` hides no code from the form check.
    fails("unsafe after a \"//\" string", b.append(SYS, 'fn h(p: *mut u8) { let _s = "//"; unsafe { p.write(0) } }\n'),
          "`unsafe` here is not the GlobalAlloc impl")
    fails("extern between \"/*\" and \"*/\" strings",
          b.append(SYS, 'fn d() { let _a = "/*"; }\nextern "C" {}\nfn e() { let _b = "*/"; }\n'),
          "`extern` is not allowed in the allocator exception")
    # Edition 2021 reads one raw C string; editions 2015 and 2018 read cr#, the string "a", then code.
    fails("extern that only the 2015/2018 view sees as code",
          b.append(SYS, 'const C: &core::ffi::CStr = cr#"a" extern "#;\n'),
          "`extern` is not allowed in the allocator exception")
    fails("unsafe after a raw string holding a quote",
          b.append(SYS, 'fn h(p: *mut u8) { let _s = r#"a"//"#; unsafe { p.write(0) } }\n'),
          "`unsafe` here is not the GlobalAlloc impl")

    # unsafe forms outside the allowed three.
    forms = [
        "fn a(l: Layout) -> *mut u8 { unsafe { System.alloc(Layout::new::<u8>()) } }\n",
        "fn a(l: Layout) -> *mut u8 { unsafe { let p = System.alloc(l); p } }\n",
        "fn a(p: *mut u8) { unsafe { p.write(0) } }\n",
        "fn a(l: Layout) -> *mut u8 { unsafe { std::alloc::alloc(l) } }\n",
        "fn a(p: *mut u8) { unsafe { System.grow(p) } }\n",
        "unsafe fn other() {}\n",
        "unsafe impl Send for CappedAlloc {}\n",
        "unsafe trait T {}\n",
        "#[unsafe(export_name = \"e\")]\nfn n() {}\n",
    ]
    for i, text in enumerate(forms, 1):
        fails(f"unsafe form {i} outside the allowed ones", b.append(SYS, text),
              "`unsafe` here is not the GlobalAlloc impl")
    fails("unsafe extern block", b.append(SYS, 'unsafe extern "C" {}\n'), "`unsafe` here is not the GlobalAlloc impl")
    fails("second unsafe impl GlobalAlloc", b.append(SYS, "unsafe impl GlobalAlloc for CappedAlloc {}\n"),
          "more than one `unsafe impl`")
    passes("allowed forms with a trailing comma and no spaces (near miss)",
           b.edit(SYS, "unsafe { System.realloc(ptr, layout, new_size) }", "unsafe{System.realloc(ptr,layout,new_size,)}"))

    # The 150-line cap: non-blank lines of code, comments and blank lines not counted.
    code_lines = sum(1 for line in sys_src.splitlines() if line.strip() and not line.strip().startswith("//"))
    if code_lines >= 150:
        sys.exit(f"test-policy: the draft sys.rs has {code_lines} lines of code already")
    pad = "const _: () = ();\n" * (150 - code_lines)
    passes("sys.rs at exactly 150 lines of code", b.append(SYS, pad))
    passes("150 lines of code plus comments and blank lines", b.append(SYS, pad + "// note\n\n" * 20 + "/* a\nb */\n"))
    fails("sys.rs at 151 lines of code", b.append(SYS, pad + "const _: () = ();\n"), "151 lines of code, over")
    # The string's first and last lines are code (`const M: &str = ""` and `;`), its middle line isn't.
    multi = pad[2 * len("const _: () = ();\n"):] + "/* a\nb\nc */\nconst M: &str = \"x\ny\nz\";\n"
    passes("150 lines of code with a multi-line comment and string", b.append(SYS, multi))
    fails("151 with a multi-line comment and string", b.append(SYS, multi + "const _: () = ();\n"),
          "151 lines of code, over")
    # Edition 2021 reads cr"\" as a raw C string, so the block's three lines are code (151 lines;
    # its unterminated last string stays code); editions 2015 and 2018 read cr and then a string
    # that ends on the last line, leaving two (150). The larger count decides.
    views = pad[2 * len("const _: () = ();\n"):] + 'const C: &core::ffi::CStr = cr"\\";\nconst _: () = ();\n";\n'
    fails("151 lines of code in one of the two editions' views", b.append(SYS, views), "151 lines of code, over")
    n = len(sys_src.splitlines())
    fails("a bad token after a multi-line comment is reported at its line",
          b.append(SYS, "/* a\nb\nc */\nmod m {}\n"), f"{SYS}:{n + 4}: `mod` is not allowed")

    # jpdf-alloc's manifest.
    cargo = b.files[PKG]
    for old, new, what in (
        ('unsafe_code = "deny"', 'unsafe_code = "allow"', "unsafe_code allow"),
        ('unsafe_code = "deny"', 'unsafe_code = "forbid"', "unsafe_code forbid"),
        ('arithmetic_side_effects = "deny"\n', "", "a clippy lint missing"),
        ('missing_debug_implementations = "warn"\n', "", "a rust lint missing"),
    ):
        fails(f"jpdf-alloc Cargo.toml: {what}", b.edit(PKG, old, new), "jpdf-alloc lints must equal")
    head = cargo.split("[lints.rust]")[0]
    fails("jpdf-alloc Cargo.toml: workspace = true", b.set(PKG, head + "[lints]\nworkspace = true\n"),
          "jpdf-alloc lints must equal")
    fails("jpdf-alloc Cargo.toml: no [lints]", b.set(PKG, head), "jpdf-alloc lints must equal")
    no_build = "jpdf-alloc has no build script"
    fails("jpdf-alloc build.rs", b.set("crates/jpdf-alloc/build.rs", "fn main() {}\n"), no_build)
    fails("jpdf-alloc build key", b.edit(PKG, "publish.workspace = true\n", 'publish.workspace = true\nbuild = "b.rs"\n'),
          no_build)
    fails("jpdf-alloc proc-macro", b.append(PKG, "\n[lib]\nproc-macro = true\n"), no_build)
    fails("jpdf-alloc [lib] path", b.append(PKG, '\n[lib]\npath = "src/other.rs"\n'), no_build)
    passes("jpdf-alloc [lib] name only (near miss)", b.append(PKG, '\n[lib]\nname = "jpdf_alloc"\n'))
    for kind in ("bin", "test", "example", "bench"):
        fails(f"jpdf-alloc [[{kind}]] path", b.append(PKG, f'\n[[{kind}]]\nname = "t"\npath = "../../docs/t.txt"\n'),
              no_build)
    passes("jpdf-alloc [[bin]] with only a name (near miss)", b.append(PKG, '\n[[bin]]\nname = "t"\n'))
    fails("ordinary crate with jpdf-alloc's lints", b.set("crates/x/Cargo.toml", cargo.replace("jpdf-alloc", "x")),
          "crates/x/Cargo.toml: must contain exactly `[lints] workspace = true`")

    # Crate roots.
    fails("jpdf-alloc lib.rs with forbid", b.edit(LIB, "#![deny(unsafe_code)]", "#![forbid(unsafe_code)]"),
          f"{LIB}: missing #![deny(unsafe_code)]")
    fails("ordinary crate root with deny", b.edit("crates/x/src/lib.rs", "forbid", "deny"),
          "crates/x/src/lib.rs: missing #![forbid(unsafe_code)]")
    fails("jpdf-alloc main.rs with deny", b.set("crates/jpdf-alloc/src/main.rs", "#![deny(unsafe_code)]\nfn main() {}\n"),
          "crates/jpdf-alloc/src/main.rs: missing #![forbid(unsafe_code)]")
    passes("jpdf-alloc main.rs with forbid (near miss)",
           b.set("crates/jpdf-alloc/src/main.rs", "#![forbid(unsafe_code)]\nfn main() {}\n"))

    # Unchanged rules.
    fails("workspace unsafe_code deny", b.edit("Cargo.toml", 'unsafe_code = "forbid"', 'unsafe_code = "deny"'),
          'workspace.lints.rust.unsafe_code must be "forbid"')

    print(f"test-policy: {COUNT[0] - len(FAILS)}/{COUNT[0]} passed")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
