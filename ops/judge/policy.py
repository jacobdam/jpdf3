#!/usr/bin/env python3
"""Static policy checks on a source tree. PROTECTED.

usage: policy.py --root TREE [--deps] [--summary FILE] [--signed-range BASE HEAD]
Exit 0 = pass, 1 = violations (listed on stdout and in the summary file).
"""
from __future__ import annotations

import argparse
import json
import os
import re
import stat
import subprocess
import sys
import tomllib
import urllib.request
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "lib"))

SKIP_DIRS = {"target", ".git", "node_modules", "dist", "build", "DerivedData", ".build", "worktrees"}
REQUIRED_CLIPPY = ["unwrap_used", "expect_used", "panic", "indexing_slicing", "unimplemented", "todo",
                   "unreachable", "dbg_macro", "exit", "mem_forget", "cast_possible_truncation",
                   "cast_sign_loss", "cast_possible_wrap", "arithmetic_side_effects"]
DENIED = ["unsafe_code", *REQUIRED_CLIPPY]
SPEC_SECTIONS = ["Persistence", "Undo", "Errors", "Limits", "Security", "Accessibility", "Platforms", "Performance"]
REPO = "jacobdam/jpdf3"

_UNSAFE = re.compile(r"\bunsafe\b")
_ALLOW = re.compile(r"\b(allow|expect|warn)\s*\(([^)]*)\)")
_IGNORE = re.compile(r"#\[ignore\b(?:\s*=\s*\"([^\"]*)\")?")
_SWIFT_BAD = re.compile(r"\b(Unsafe[A-Z]\w*|withUnsafe\w*|unsafeBitCast|unsafeDowncast|Unmanaged|assumingMemoryBound)\b")
_TS_BAD = re.compile(r"\beval\s*\(|\bnew\s+Function\s*\(|dangerouslySetInnerHTML|\.innerHTML\s*=|\.outerHTML\s*=|document\.write\s*\(")

# CONSTITUTION 3's allocator exception (ops/proposals/allocator-exception.md, ADR 0017 §1): the
# one file of hand-written `unsafe`, accepted only while protected.txt lists it, in the forms
# _ALLOC_OK allows, with none of _ALLOC_BAD and at most ALLOC_MAX_LINES lines of code.
ALLOC_PKG = "crates/jpdf-alloc/Cargo.toml"
ALLOC_LIB = "crates/jpdf-alloc/src/lib.rs"
ALLOC_UNSAFE = "crates/jpdf-alloc/src/sys.rs"
ALLOC_MAX_LINES = 150
# Rust's whitespace (Pattern_White_Space; Python's \s lacks its U+200E and U+200F), and a comment,
# which strip_rust blanks, may stand before a macro's bang (#632 CX.8). A macro renamed with
# `use ... as` is invoked by another name, but the `use` names it, so the bare words of `asm`,
# `global_asm` and the `include` macros are banned too (`macro_rules` can't be renamed); a false
# positive costs little in the one file this checks.
_ALLOC_WS = "[\t\n\x0b\x0c\r \x85\u200e\u200f\u2028\u2029]*"
_ALLOC_BAD = re.compile(rf"\bextern\b|\b(?:global_|naked_)?asm{_ALLOC_WS}!|\bno_mangle\b|\bexport_name\b|\blink_section\b"
                        rf"|#{_ALLOC_WS}!?{_ALLOC_WS}\[{_ALLOC_WS}link\b|\binclude(?:_str|_bytes)?{_ALLOC_WS}!"
                        rf"|#{_ALLOC_WS}!?{_ALLOC_WS}\[{_ALLOC_WS}path\b|\bmacro_rules{_ALLOC_WS}!|\bmod\b"
                        r"|\b(?:global_|naked_)?asm\b|\binclude(?:_str|_bytes)?\b")
# Each `unsafe` there starts one of: the impl, an `unsafe fn` named like one of its methods, or a
# block that only passes plain variables to one of those methods of `System`.
_ALLOC_METHOD = r"(?:alloc|alloc_zeroed|dealloc|realloc)"
_ALLOC_OK = re.compile(rf"unsafe\s+impl\s+GlobalAlloc\s+for\s+CappedAlloc\s*\{{|unsafe\s+fn\s+{_ALLOC_METHOD}\s*\("
                       rf"|unsafe\s*\{{\s*System\s*\.\s*{_ALLOC_METHOD}\s*\(\s*\w+(?:\s*,\s*\w+)*\s*,?\s*\)\s*\}}")
# The rest of the crate is kept safe by the compiler, not by a text scan: lib.rs (the one scope
# that only denies unsafe_code) is fixed code that mounts sys.rs and safe.rs, and every other .rs
# file in the crate starts with #![forbid(unsafe_code)], which no allow inside it can lift.
ALLOC_DIR = "crates/jpdf-alloc"
ALLOC_DENY = "#![deny(unsafe_code)]"
ALLOC_FORBID = "#![forbid(unsafe_code)]"
ALLOC_SAFE = "crates/jpdf-alloc/src/safe.rs"
ALLOC_LIB_CODE = [ALLOC_DENY, "mod safe;", "mod sys;", "pub use sys::CappedAlloc;"]
_ALLOC_REEXPORT = re.compile(r"pub use safe::[\w:{}, *]+;")
# CONSTITUTION 3's bindings exception (ADR 0037): each binding crate's protected src/abi.rs holds
# the byte ABI the native side calls, at most ABI_MAX_LINES lines of code, accepted only while
# protected.txt lists it. Its exports need `extern "C" fn`, `no_mangle` and `export_name`, so of
# _ALLOC_BAD only the code-loading, macro and assembly forms are banned there, plus an `extern`
# block (an import, not an export) and `extern crate`. The rest of the crate is kept
# safe as jpdf-alloc's is: lib.rs is fixed code mounting abi.rs and safe.rs, and every other .rs
# file starts with #![forbid(unsafe_code)]. Every other bindings/ crate is an ordinary crate.
BINDING_ABI = {"bindings/jpdf-ffi": "bindings/jpdf-ffi/src/abi.rs",
               "bindings/jpdf-wasm": "bindings/jpdf-wasm/src/abi.rs"}
ABI_MAX_LINES = 150
ABI_LIB_CODE = [ALLOC_DENY, "mod abi;", "mod safe;"]
# A macro abi.rs calls could be defined in a file the owner doesn't sign (safe.rs) and expand
# to code no scan reads, and an import can give a crate macro a std name (R2.2, R3.1, R3.2 of
# PR #961), so abi.rs calls no macro at all. Identifiers may be non-ASCII (R4.1), so a call is
# told by what stands before a `!` that a bracket follows, not by an identifier pattern: it is a
# call unless that is nothing, punctuation that can precede a negation (`}` after a block, `#`
# for `#![`), or a
# plain ASCII keyword that itself follows whitespace or such punctuation (`return !(x)`), or
# an ASCII loop label (`break 'a !(x)`).
_ABI_BANG = re.compile(rf"!{_ALLOC_WS}[(\[{{]")
_ABI_WS = set("\t\n\x0b\x0c\r \x85\u200e\u200f\u2028\u2029")
_ABI_NOT_CALL = set("([{},;=&|!<>+-*/%^?:#")
_RUST_KEYWORDS = {"return", "if", "while", "match", "in", "else", "let", "break", "yield", "move", "mut"}
_ABI_BAD = re.compile(rf"\b(?:global_|naked_)?asm\b|\blink_section\b|#{_ALLOC_WS}!?{_ALLOC_WS}\[{_ALLOC_WS}link\b"
                      rf"|\binclude(?:_str|_bytes)?\b|#{_ALLOC_WS}!?{_ALLOC_WS}\[{_ALLOC_WS}path\b"
                      rf"|\bmacro_rules\b|\bmod\b|\bextern{_ALLOC_WS}crate\b"
                      rf'|\bextern{_ALLOC_WS}(?:"[^"]*"{_ALLOC_WS})?\{{')


# One-pass Rust lexer for the `unsafe` scans (Rust Reference, Tokens; #554). Comments and
# literals must be found in one left-to-right pass: removing comments first lets a string that
# holds `//` hide the rest of its line, and removing strings first lets a comment that holds `"`
# hide code. Shared word for word by ops/judge/policy.py and .claude/hooks/guard.py.
# Identifier characters: ASCII letters, digits and `_`, and every non-ASCII character except
# Rust's non-ASCII whitespace (U+0085, U+200E, U+200F, U+2028, U+2029). That is a superset of
# XID_Continue in any Unicode version, so an r or b inside an identifier is never read as a
# literal prefix; rustc rejects the other characters outside literals and comments.
_RS_WORD = "0-9A-Za-z_\x80-\x84\x86-\u200d\u2010-\u2027\u202a-\U0010ffff"
_RS_NEXT = re.compile("//|/\\*|[\"']|(?<![" + _RS_WORD + "])(?:br|cr|[rbc])(?=[#\"'])")
_RS_WORD_END = re.compile("[" + _RS_WORD + "]*")
_RS_STR_STOP = re.compile('["\\\\]')
_RS_BLOCK_STOP = re.compile("/\\*|\\*/")
# Every escape a char or byte literal may hold, then its closing quote. \u{...} takes any number
# of `_` after its first digit (Rust Reference, Tokens: UNICODE_ESCAPE), so it has no length
# bound; this pattern accepts a superset of the digits.
_RS_CHAR_ESCAPE = re.compile("\\\\(?:u\\{[0-9A-Fa-f_]*\\}|x[0-9A-Fa-f]{2}|[nrt\\\\0'\"])'")
_RS_SPACE = "\t\n\x0b\x0c\r \x85\u200e\u200f\u2028\u2029"  # Rust's Pattern_White_Space


def _word_end(src, j):
    return _RS_WORD_END.match(src, j).end()


def _string_end(src, i):
    """End of the string whose opening quote is src[i], or -1 if it is unterminated."""
    j = i + 1
    while True:
        m = _RS_STR_STOP.search(src, j)
        if not m:
            return -1
        if m.group() == '"':
            return m.end()
        j = m.end() + 1  # a backslash escapes the next character


def _char_end(src, i):
    """End of the char literal at src[i] == "'", or None (a lifetime or a label)."""
    n = len(src)
    if i + 1 < n and src[i + 1] == "\\":
        m = _RS_CHAR_ESCAPE.match(src, i + 1)
        return m.end() if m else None
    if i + 2 < n and src[i + 2] == "'" and src[i + 1] not in "\n'":
        return i + 3
    return None


def _block_end(src, i):
    """End of the block comment that opens at src[i]; block comments nest. -1 if unterminated."""
    depth, j = 1, i + 2
    while depth:
        m = _RS_BLOCK_STOP.search(src, j)
        if not m:
            return -1
        depth += 1 if m.group() == "/*" else -1
        j = m.end()
    return j


def _inner_attribute(src, j):
    """Whether the `#!` that ends at j starts an inner attribute, not a shebang line.

    rustc's rule: it does when the next token past whitespace and non-doc comments is `[`. A doc
    comment (`///` but not `////`, `//!`, `/**` but not `/***` or `/**/`, `/*!`) stops the search.
    """
    n = len(src)
    while j < n:
        if src[j] in _RS_SPACE:
            j += 1
        elif src.startswith("//", j) and not src.startswith("//!", j) and (
                not src.startswith("///", j) or src.startswith("////", j)):
            k = src.find("\n", j)
            j = n if k < 0 else k
        elif src.startswith("/*", j) and not src.startswith("/*!", j) and (
                not src.startswith("/**", j) or src.startswith("/***", j) or src.startswith("/**/", j)):
            j = _block_end(src, j)
            if j < 0:
                return False
        else:
            return src[j] == "["
    return False


def _prefixed_end(src, j, word, modern):
    """End of the literal that the prefix `word` (ending at j) starts, None if none, -1 if open.

    r"", r#""#, br"" and, from edition 2021, cr"" are raw: no escapes, closed by `"` and as many
    `#` as opened them. b"" and, from edition 2021, c"" take escapes. b'' is a byte char.
    """
    n = len(src)
    if word in ("r", "br") or (modern and word == "cr"):
        k = j
        while k < n and src[k] == "#":
            k += 1
        if k < n and src[k] == '"':
            close = src.find('"' + "#" * (k - j), k + 1)
            return -1 if close < 0 else close + 1 + (k - j)
        return None
    if (word == "b" or (modern and word == "c")) and src.startswith('"', j):
        return _string_end(src, j)
    if word == "b" and src.startswith("'", j):
        return _char_end(src, j)
    return None


def strip_rust(src, modern=True):
    """Blank Rust comments and literals in one left-to-right pass.

    Each comment becomes " ", each string literal '""' and each char literal "' '", followed by
    the newlines it held, so line numbers stay right. Raw identifiers (r#name), lifetimes
    ('name, and from edition 2021 'r#name) and literal suffixes ("x"name) are code, so their
    names never start a literal. An unterminated comment or literal leaves the rest of the text
    as code (fail closed). modern=False lexes as editions 2015 and 2018 do, where c"x" is the
    identifier c and then a string; a caller that can't tell the edition scans both ways.
    """
    out = []
    if src.startswith("\ufeff"):  # rustc drops one leading byte order mark
        out.append(" ")
        src = src[1:]
    i = start = 0
    if src.startswith("#!", i) and not _inner_attribute(src, i + 2):
        k = src.find("\n", i)  # rustc drops a shebang line, unless `#!` starts an inner attribute
        k = len(src) if k < 0 else k
        out.append(" ")
        i = start = k
    while True:
        m = _RS_NEXT.search(src, i)
        if not m:
            break
        i, tok = m.start(), m.group()
        blank = '""'
        if tok == "//":
            k = src.find("\n", i)
            end, blank = (len(src) if k < 0 else k), " "
        elif tok == "/*":
            end, blank = _block_end(src, i), " "
        elif tok == '"':
            end = _string_end(src, i)
        elif tok == "'":
            end, blank = _char_end(src, i), "' '"
            if end is None:  # a lifetime or label: its name is code, never a literal prefix
                j = _word_end(src, i + 1)
                if modern and src[i + 1:j] == "r" and src.startswith("#", j) and _word_end(src, j + 1) > j + 1:
                    j = _word_end(src, j + 1)
                i = max(j, i + 1)
                continue
        else:
            j = m.end()
            if tok == "r" and src.startswith("#", j) and _word_end(src, j + 1) > j + 1:
                i = _word_end(src, j + 1)  # a raw identifier, r#name
                continue
            end = _prefixed_end(src, j, tok, modern)
            if end is None:
                i = j
                continue
            if src.startswith("'", j):
                blank = "' '"
        if end < 0:
            break
        out.append(src[start:i])
        out.append(blank + "\n" * src.count("\n", i, end))
        i = start = end
        if blank != " ":  # a literal's suffix ("x"r, 'a'b) is code, never a literal prefix
            i = _word_end(src, i)
    out.append(src[start:])
    return "".join(out)


def rust_views(src: str) -> list[str]:
    """The text as code, lexed as edition 2021 and later and, where that differs, as 2015/2018."""
    views = [strip_rust(src)]
    old = strip_rust(src, modern=False)
    return views if old == views[0] else [*views, old]


def read_rust(f: Path) -> str:
    """A Rust file's text as rustc reads it: no newline translation, so a lone CR stays a CR."""
    with open(f, encoding="utf-8", errors="replace", newline="") as fh:
        return fh.read()


def walk(root: Path, suffixes: tuple[str, ...]):
    for dp, dns, fns in os.walk(root):
        dns[:] = [d for d in dns if d not in SKIP_DIRS and not (Path(dp) / d).match("fuzz/corpus")
                  and not (Path(dp) / d).match("fuzz/artifacts")]
        for f in fns:
            if f.endswith(suffixes):
                yield Path(dp) / f


class Report:
    def __init__(self):
        self.v: list[str] = []

    def add(self, msg: str):
        self.v.append(msg)


def check_toolchain(root: Path, r: Report):
    p = root / "rust-toolchain.toml"
    if not p.exists():
        return r.add("rust-toolchain.toml missing")
    ch = tomllib.loads(p.read_text()).get("toolchain", {}).get("channel", "")
    if not re.fullmatch(r"\d+\.\d+\.\d+", ch):
        r.add(f"rust-toolchain.toml channel must be an exact stable version, got {ch!r}")


def check_workspace(root: Path, r: Report):
    t = tomllib.loads((root / "Cargo.toml").read_text())
    lints = t.get("workspace", {}).get("lints", {})
    if lints.get("rust", {}).get("unsafe_code") != "forbid":
        r.add("workspace.lints.rust.unsafe_code must be \"forbid\"")
    for l in REQUIRED_CLIPPY:
        v = lints.get("clippy", {}).get(l)
        lvl = v.get("level") if isinstance(v, dict) else v
        if lvl not in ("deny", "forbid"):
            r.add(f"workspace.lints.clippy.{l} must be deny/forbid, got {lvl!r}")
    for prof in ("release", "dev"):
        if t.get("profile", {}).get(prof, {}).get("overflow-checks") is not True:
            r.add(f"profile.{prof}.overflow-checks must be true")
    return lints


def check_packages(root: Path, wlints: dict, r: Report):
    for man in walk(root, ("Cargo.toml",)):
        rel = man.relative_to(root).as_posix()
        t = tomllib.loads(man.read_text())
        if "package" not in t:
            continue
        pdir = man.parent
        in_fuzz = rel.startswith("fuzz/")
        in_abi = pdir.relative_to(root).as_posix() in BINDING_ABI
        in_alloc = rel == ALLOC_PKG
        lints = t.get("lints")
        if in_fuzz:
            pass  # cargo-fuzz crate: not a workspace member; source scan still applies
        elif in_alloc or in_abi:
            # CONSTITUTION 3: unsafe_code lowered to exactly "deny", so that only sys.rs (abi.rs)
            # can allow it.
            want = json.loads(json.dumps(wlints))
            got = json.loads(json.dumps(lints if isinstance(lints, dict) else {}))
            uc = got.get("rust", {}).pop("unsafe_code", None)
            want.get("rust", {}).pop("unsafe_code", None)
            what = "jpdf-alloc" if in_alloc else pdir.name
            if uc != "deny" or got != want:
                r.add(f"{rel}: {what} lints must equal the workspace lints except rust.unsafe_code = \"deny\"")
            targets = [t.get("lib", {}), *(x for k in ("bin", "test", "example", "bench") for x in t.get(k, []))]
            lib = t.get("lib", {})
            lib = lib if isinstance(lib, dict) else {}
            # Cargo reads `crate_type` and `proc_macro` too, in editions before 2024 (R2.1).
            kinds = [lib.get(k, []) for k in ("crate-type", "crate_type")]
            if "build" in t["package"] or (pdir / "build.rs").exists() \
                    or any(k in lib for k in ("proc-macro", "proc_macro")) \
                    or any(not isinstance(k, list) or "proc-macro" in k for k in kinds) \
                    or any(not isinstance(x, dict) or "path" in x for x in targets):
                r.add(f"{rel}: {what} has no build script, no proc-macro and no target `path`")
        elif lints != {"workspace": True}:
            r.add(f"{rel}: must contain exactly `[lints] workspace = true`")
        if in_fuzz:
            continue
        roots = [pdir / "src/lib.rs", pdir / "src/main.rs", *sorted((pdir / "src/bin").glob("*.rs"))]
        for cr in roots:
            attr = ALLOC_DENY if cr == pdir / "src/lib.rs" and (in_alloc or in_abi) \
                else "#![forbid(unsafe_code)]"
            if cr.exists() and attr not in cr.read_text():
                r.add(f"{cr.relative_to(root)}: missing {attr}")


def issue_open(n: int) -> bool | None:
    tok = os.environ.get("GH_TOKEN") or os.environ.get("GITHUB_TOKEN")
    if not tok:
        return None
    req = urllib.request.Request(f"https://api.github.com/repos/{REPO}/issues/{n}",
                                 headers={"Authorization": f"Bearer {tok}", "User-Agent": "jpdf-judge"})
    try:
        with urllib.request.urlopen(req, timeout=20) as resp:
            return json.load(resp).get("state") == "open"
    except Exception:
        return None


def check_sources(root: Path, r: Report):
    for f in walk(root, (".rs",)):
        rel = f.relative_to(root).as_posix()
        src = read_rust(f)
        alloc = rel == ALLOC_UNSAFE and is_protected(rel, protected_list())
        abi = rel in BINDING_ABI.values() and is_protected(rel, protected_list())
        if alloc:
            check_alloc_unsafe(src, r)
        if abi:
            check_abi_unsafe(rel, src, r)
        alloc = alloc or abi  # both may hold `unsafe` and allow unsafe_code
        seen: set[str] = set()
        for code in rust_views(src):
            for i, line in enumerate(code.split("\n"), 1):  # rustc counts lines at LF only
                msgs = []
                if _UNSAFE.search(line) and not alloc:
                    msgs.append(f"{rel}:{i}: `unsafe` is forbidden in first-party code")
                for m in _ALLOW.finditer(line):
                    bad = [n for n in re.findall(r"[a-z_]+", m.group(2))
                           if n in DENIED and not (alloc and n == "unsafe_code")]
                    if bad:
                        msgs.append(f"{rel}:{i}: relaxing denied lint(s) {bad}")
                for msg in msgs:
                    if msg not in seen:
                        seen.add(msg)
                        r.add(msg)
        for m in _IGNORE.finditer(src):
            link = m.group(1) or ""
            mm = re.fullmatch(rf"https://github\.com/{REPO}/issues/(\d+)", link)
            line = src[: m.start()].count("\n") + 1
            if not mm:
                r.add(f"{rel}:{line}: #[ignore] needs = \"https://github.com/{REPO}/issues/<n>\"")
            elif issue_open(int(mm.group(1))) is False:
                r.add(f"{rel}:{line}: #[ignore] links to closed issue #{mm.group(1)}")
    for f in walk(root, (".swift",)):
        for i, line in enumerate(f.read_text("utf-8", "replace").splitlines(), 1):
            if _SWIFT_BAD.search(line.split("//")[0]):
                r.add(f"{f.relative_to(root)}:{i}: unsafe Swift memory API (native layer must stay safe and thin)")
    for f in walk(root, (".ts", ".tsx", ".js", ".jsx")):
        if "/node_modules/" in f.as_posix():
            continue
        for i, line in enumerate(f.read_text("utf-8", "replace").splitlines(), 1):
            if _TS_BAD.search(line):
                r.add(f"{f.relative_to(root)}:{i}: forbidden web API (eval/innerHTML/dangerouslySetInnerHTML)")


def check_alloc_unsafe(src: str, r: Report) -> None:
    """The allocator exception's file (CONSTITUTION 3) holds a `GlobalAlloc` over `System` and its
    counters only: every `unsafe` in one of the _ALLOC_OK forms; no FFI, linker attributes, code
    inclusion, macros or modules; at most ALLOC_MAX_LINES non-blank lines of code. It reads every
    view rust_views gives (strip_rust keeps line breaks, so line numbers and the cap count real
    lines; lines end at LF only, as rustc counts them) and reports each finding once."""
    msgs: list[str] = []
    most = 0
    for code in rust_views(src):
        lines = code.split("\n")
        for m in _ALLOC_BAD.finditer(code):  # the whole text: a token may span lines (`include\n!`)
            i = code.count("\n", 0, m.start()) + 1
            token = " ".join(m.group(0).split())
            msgs.append(f"{ALLOC_UNSAFE}:{i}: `{token}` is not allowed in the allocator exception")
        for m in _UNSAFE.finditer(code):
            if not _ALLOC_OK.match(code, m.start()):
                i = code.count("\n", 0, m.start()) + 1
                msgs.append(f"{ALLOC_UNSAFE}:{i}: `unsafe` here is not the GlobalAlloc impl, one of its "
                            f"methods, or a block forwarding to System")
        if len(re.findall(r"\bunsafe\s+impl\b", code)) > 1:
            msgs.append(f"{ALLOC_UNSAFE}: more than one `unsafe impl`")
        most = max(most, sum(1 for line in lines if line.strip()))
    if most > ALLOC_MAX_LINES:
        msgs.append(f"{ALLOC_UNSAFE}: {most} lines of code, over the allocator exception's {ALLOC_MAX_LINES}")
    for msg in dict.fromkeys(msgs):
        r.add(msg)


def _abi_is_call(code: str, bang: int) -> bool:
    """Whether the `!` at `bang` (a bracket follows it) ends a macro name; see _ABI_BANG."""
    j = bang - 1
    while j >= 0 and code[j] in _ABI_WS:
        j -= 1
    if j < 0 or code[j] in _ABI_NOT_CALL:
        return False
    k = j
    while k >= 0 and (code[k].isascii() and (code[k].isalnum() or code[k] == "_")):
        k -= 1
    if k >= 0 and code[k] == "'" and k < j:
        return False  # a loop label or lifetime (`break 'a !(x)`, S4.2), never a macro name
    word = code[k + 1:j + 1]
    return not (word in _RUST_KEYWORDS and (k < 0 or code[k] in _ABI_WS or code[k] in _ABI_NOT_CALL - {"#"}))


def check_abi_unsafe(rel: str, src: str, r: Report) -> None:
    """A binding's ABI file (CONSTITUTION 3, ADR 0037): none of _ABI_BAD and at most ABI_MAX_LINES
    non-blank lines of code in every view rust_views gives. What each export does is the owner's
    review, not this check's."""
    msgs: list[str] = []
    most = 0
    for code in rust_views(src):
        for m in _ABI_BAD.finditer(code):
            i = code.count("\n", 0, m.start()) + 1
            msgs.append(f"{rel}:{i}: `{' '.join(m.group(0).split())}` is not allowed in a binding's ABI file")
        for m in _ABI_BANG.finditer(code):
            if not _abi_is_call(code, m.start()):
                continue
            i = code.count("\n", 0, m.start()) + 1
            msgs.append(f"{rel}:{i}: a macro call (a `!` and a bracket after a name): a binding's ABI file "
                        f"calls no macro")
        most = max(most, sum(1 for line in code.split("\n") if line.strip()))
    if most > ABI_MAX_LINES:
        msgs.append(f"{rel}: {most} lines of code, over the bindings exception's {ABI_MAX_LINES}")
    for msg in dict.fromkeys(msgs):
        r.add(msg)


def code_lines(text: str) -> list[str]:
    """The stripped lines of `text` that are neither blank nor `//` comments. Lines end at "\n" only,
    as a Rust `//` comment does: splitlines() also breaks at \r, \f, U+2028 and others, which would
    let a comment hide the line after the separator from rustc but not from this check."""
    return [line.strip() for line in text.split("\n") if line.strip() and not line.strip().startswith("//")]


def check_alloc_crate(root: Path, r: Report) -> None:
    """crates/jpdf-alloc only denies unsafe_code, so everything in it but sys.rs must sit under a
    forbid: lib.rs's code is exactly ALLOC_LIB_CODE plus `pub use safe::...;` re-exports;
    src/safe.rs exists (not src/safe/mod.rs); every other .rs file in the crate, in any directory
    but the crate's own target/, starts with #![forbid(unsafe_code)] (after `//` comment lines);
    no symlinks. The bindings with an ABI file (ADR 0037) are held the same way, with abi.rs in
    sys.rs's place and ABI_LIB_CODE as lib.rs's fixed code."""
    _check_exception_crate(root, ALLOC_DIR, ALLOC_LIB_CODE, ALLOC_UNSAFE, r)
    for d, abi in BINDING_ABI.items():
        _check_exception_crate(root, d, ABI_LIB_CODE, abi, r)


def _check_exception_crate(root: Path, crate: str, lib_code: list[str], unsafe_file: str, r: Report) -> None:
    parts = crate.split("/")
    for i in range(1, len(parts) + 1):
        # walk() doesn't follow a directory symlink, and the signature check matches paths as
        # spelled, so the crate directory and the ones above it must be real (PR #961, S1.2).
        if (root.joinpath(*parts[:i])).is_symlink():
            return r.add(f"{'/'.join(parts[:i])}: a symlink on the path to {crate}, which must be a real directory")
    top = root / crate
    if not top.exists():
        return
    lib_rel, safe_rel = f"{crate}/src/lib.rs", f"{crate}/src/safe.rs"
    lib = root / lib_rel
    code = code_lines(lib.read_bytes().decode("utf-8", "replace")) if lib.is_file() and not lib.is_symlink() else []
    n = len(lib_code)
    if code[:n] != lib_code or not all(_ALLOC_REEXPORT.fullmatch(line) for line in code[n:]):
        r.add(f"{lib_rel}: its code must be exactly {' '.join(lib_code)} and then only "
              f"`pub use safe::...;` lines")
    if not (root / safe_rel).is_file() or (top / "src/safe/mod.rs").exists():
        r.add(f"{safe_rel}: must exist, and src/safe/mod.rs must not")
    for dp, dns, fns in os.walk(top):
        if Path(dp) == top:
            dns[:] = [d for d in dns if d != "target"]
        for name in [*dns, *fns]:
            p = Path(dp) / name
            rel = p.relative_to(root).as_posix()
            if p.is_symlink():
                r.add(f"{rel}: symlinks are not allowed in {crate}")
                continue
            if name in fns and name.endswith(".rs") and rel not in (lib_rel, unsafe_file):
                first = next(iter(code_lines(p.read_bytes().decode("utf-8", "replace"))), "")
                if first != ALLOC_FORBID:
                    r.add(f"{rel}: must start with {ALLOC_FORBID} (after `//` comment lines)")


def check_specs(root: Path, r: Report):
    sd = root / "specs"
    if not sd.exists():
        return
    for f in sd.rglob("*.md"):
        rel = f.relative_to(sd).as_posix()
        if "/" not in rel or rel.split("/")[0] in ("journeys", "ui") or f.name.startswith(("README", "_")):
            continue
        heads = set(re.findall(r"^##\s+(\w+)", f.read_text("utf-8", "replace"), re.M))
        missing = [s for s in SPEC_SECTIONS if s not in heads]
        if missing:
            r.add(f"specs/{rel}: missing checklist section(s) {missing} (see specs/_TEMPLATE.md)")


def _toml(path: Path, r: Report) -> dict | None:
    """The file parsed as TOML, or None after reporting it by name (CONSTITUTION 9)."""
    try:
        return tomllib.loads(path.read_text())
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError) as e:
        r.add(f"{path.parent.name}/{path.name}: unreadable ({type(e).__name__})")
        return None


# audits.toml keys cargo vet reads. Only `trusted` may hold entries: the owner's trust at
# safe-to-run (CONSTITUTION 9); `audits`, `wildcard-audits` and `criteria` stay empty.
AUDITS_KEYS = {"audits", "wildcard-audits", "criteria", "trusted"}
# config.toml: only these top-level keys, and `imports` only the four organisations of
# CONSTITUTION 9 at these exact URLs, each with no key but `url` (no criteria-map, no exclude).
CONFIG_KEYS = {"cargo-vet", "imports", "policy", "exemptions"}
IMPORTS = {
    "bytecode-alliance": "https://raw.githubusercontent.com/bytecodealliance/wasmtime/main/supply-chain/audits.toml",
    "google": "https://raw.githubusercontent.com/google/supply-chain/main/audits.toml",
    "mozilla": "https://raw.githubusercontent.com/mozilla/supply-chain/main/audits.toml",
    "zcash": "https://raw.githubusercontent.com/zcash/rust-ecosystem/main/supply-chain/audits.toml",
}


def check_vet_config(c: dict, r: Report):
    for k in sorted(set(c) - CONFIG_KEYS):
        r.add(f"supply-chain/config.toml: unknown key {k!r} is not allowed")
    head = c.get("cargo-vet", {})
    if not isinstance(head, dict) or set(head) - {"version"}:
        r.add("supply-chain/config.toml: [cargo-vet] may hold only `version`")
    imports = c.get("imports", {})
    if not isinstance(imports, dict):
        return r.add("supply-chain/config.toml: imports is not a table")
    for name, e in sorted(imports.items()):
        if IMPORTS.get(name) is None or not isinstance(e, dict) or e != {"url": IMPORTS[name]}:
            r.add(f"supply-chain/config.toml: import {name!r} is not one of CONSTITUTION 9's four at its URL")


def check_vet_store(root: Path, r: Report):
    """cargo vet reads its store location from the root manifest's `workspace.metadata.vet` or
    `package.metadata.vet`; a store anywhere but the protected `supply-chain/` would make every
    check here look at the wrong files (CONSTITUTION 9). An unreadable root manifest is refused."""
    m = root / "Cargo.toml"
    if not m.exists():
        return
    t = _toml(m, r)
    if t is None:
        return
    for sect in ("workspace", "package"):
        s = t.get(sect)
        meta = s.get("metadata") if isinstance(s, dict) else None
        if isinstance(meta, dict) and "vet" in meta:
            r.add(f"Cargo.toml: {sect}.metadata.vet is not allowed (the vet store is supply-chain/)")


def check_supply_chain(root: Path, r: Report):
    check_vet_store(root, r)
    cfg = root / "supply-chain/config.toml"
    aud = root / "supply-chain/audits.toml"
    if not cfg.exists():
        return r.add("supply-chain/config.toml missing (cargo vet)")
    c = _toml(cfg, r)
    if c is not None and (c.get("exemptions") or "[[exemptions." in cfg.read_text()):
        r.add("supply-chain/config.toml: exemptions are not allowed (imported audits only)")
    if c is not None:
        check_vet_config(c, r)
    if not aud.exists():
        return
    a = _toml(aud, r)
    if a is None:
        return
    for k in sorted(set(a) - AUDITS_KEYS):
        r.add(f"supply-chain/audits.toml: unknown key {k!r} is not allowed")
    for k in ("audits", "wildcard-audits", "criteria"):
        if a.get(k):
            r.add(f"supply-chain/audits.toml: own {k} entries are not allowed (CONSTITUTION 9)")
    trusted = a.get("trusted", {})
    if not isinstance(trusted, dict):
        return r.add("supply-chain/audits.toml: trusted is not a table")
    for crate, entries in sorted(trusted.items()):
        for e in entries if isinstance(entries, list) else [entries]:
            crit = e.get("criteria") if isinstance(e, dict) else None
            if crit not in ("safe-to-run", ["safe-to-run"]):
                r.add(f"supply-chain/audits.toml: trust for {crate} must be criteria = \"safe-to-run\" only (CONSTITUTION 9)")


# CONSTITUTION 8 and 9: the product is the code that runs on users' machines: the members under
# PRODUCT_DIRS, plus the tools that will ship to users, pinned by package name and directory.
# Each pinned tool must be a workspace member at its directory, or the graph counts as
# unreadable (fail closed), so a rename or a move can't turn it into tooling. Tooling is a closed
# set: a member under TOOLING_DIRS that is not a shipped tool. A member in neither set is product
# (ADR 0036 clause 2: what the check can't classify fails closed; #951). Every package the
# product members reach through normal or build edges is product too.
PRODUCT_DIRS = ("crates/", "bindings/")
SHIPPED_TOOLS = {"jpdf-cli": "tools/jpdf-cli/"}
TOOLING_DIRS = ("tools/", "xtask/")
VET_CRITERIA = {"safe-to-run", "safe-to-deploy"}  # each implies safe-to-run


def product_reach(root: Path, meta: dict) -> set[str] | None:
    """Package ids under the product rules: the members under PRODUCT_DIRS or a SHIPPED_TOOLS
    directory, named in SHIPPED_TOOLS, or outside TOOLING_DIRS, and all they reach through normal
    or build edges, never dev edges. None when the graph can't be read, has no seed, or a SHIPPED_TOOLS package isn't a
    member under its directory; callers then treat every package as product (fail closed)."""
    try:
        rootr = root.resolve()
        by_id = {p["id"]: p for p in meta["packages"]}
        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
        rel = {pid: Path(by_id[pid]["manifest_path"]).resolve().relative_to(rootr).as_posix()
               for pid in meta["workspace_members"]}
        dirs = PRODUCT_DIRS + tuple(SHIPPED_TOOLS.values())
        for name, d in SHIPPED_TOOLS.items():
            if not any(by_id[pid]["name"] == name and rel[pid] == d + "Cargo.toml" for pid in rel):
                return None
        seeds = [pid for pid in rel if rel[pid].startswith(dirs) or by_id[pid]["name"] in SHIPPED_TOOLS
                 or not rel[pid].startswith(TOOLING_DIRS)]
        seen, stack = set(seeds), list(seeds)
        while stack:
            for d in nodes[stack.pop()]["deps"]:
                if any(k.get("kind") != "dev" for k in d["dep_kinds"]) and d["pkg"] not in seen:
                    seen.add(d["pkg"])
                    stack.append(d["pkg"])
        return seen if seeds else None
    except (KeyError, TypeError, ValueError, AttributeError):
        return None


def deny_args(root: Path, meta: dict) -> list[str]:
    """The `cargo deny` arguments that confine a run with the strict `deny.toml` to the product
    graph (CONSTITUTION 10, #954): no dev-dependencies, and every workspace member outside product
    reach excluded as a root. CI runs the whole graph a second time with
    ops/judge/deny-tooling.toml, the wider list for tools. `cargo deny --exclude NAME` drops every
    package of that name, so a tooling member that shares its name with any other package (a
    registry crate the product reaches, say) excludes nothing at all: the list is empty. Empty too
    when the graph can't be read or a name isn't a plain package name: then the strict list
    covers everything (fail closed)."""
    product = product_reach(root, meta)
    if product is None:
        return []
    try:
        by_id = {p["id"]: p for p in meta["packages"]}
        members = set(meta["workspace_members"])
        tooling = sorted({by_id[i]["name"] for i in members if i not in product})
        others = {p["name"] for p in meta["packages"] if p["id"] not in members or p["id"] in product}
    except (KeyError, TypeError):
        return []
    if any(not isinstance(n, str) or not re.fullmatch(r"[A-Za-z][A-Za-z0-9_-]*", n) or n in others
           for n in tooling):
        return []
    return ["--exclude-dev", *(x for n in tooling for x in ("--exclude", n))]


def cargo_metadata(root: Path) -> tuple[dict | None, str]:
    p = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked", "--all-features"], cwd=root,
                       capture_output=True, text=True, check=False)
    if p.returncode != 0:
        return None, p.stderr[-500:]
    try:
        return json.loads(p.stdout), ""
    except ValueError as e:
        return None, f"unreadable output: {e}"


def check_abi_reach(root: Path, meta: dict, r: Report) -> None:
    """A first-party proc-macro crate passes no admission and isn't protected, so one that a
    binding with an ABI file reaches (normal or build edges) could change, unsigned, what the
    owner's abi.rs expands to through an attribute or derive (ADR 0037; R5.1 of PR #961). Each
    such workspace package with a proc-macro target is refused; with an ABI crate in the graph
    and no readable graph, that is reported instead (fail closed)."""
    rootr = root.resolve()
    by_id: dict = {}
    rel: dict = {}
    for p in meta.get("packages", []) if isinstance(meta, dict) else []:
        try:  # a package that can't be placed under the root can't be an ABI crate
            by_id[p["id"]] = p
            if p.get("source") is None:
                rel[p["id"]] = Path(p["manifest_path"]).resolve().parent.relative_to(rootr).as_posix()
        except (KeyError, TypeError, ValueError, AttributeError):
            continue
    abi = [pid for pid, d in rel.items() if d in BINDING_ABI]
    if not abi:
        return
    try:
        nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
        seen, stack = set(abi), list(abi)
        while stack:
            for d in nodes[stack.pop()]["deps"]:
                if any(k.get("kind") != "dev" for k in d["dep_kinds"]) and d["pkg"] not in seen:
                    seen.add(d["pkg"])
                    stack.append(d["pkg"])
        hits = sorted(rel[pid] for pid in seen if pid in rel
                      and any("proc-macro" in t.get("kind", []) for t in by_id[pid].get("targets", [])))
    except (KeyError, TypeError, AttributeError):
        return r.add("cargo metadata: the dependency graph of the bindings can't be read (ADR 0037)")
    for d in hits:
        r.add(f"{d}: a first-party proc-macro crate that a binding with an ABI file reaches (ADR 0037)")


def _criteria_ok(v) -> bool:
    if isinstance(v, str):
        return v in VET_CRITERIA
    return isinstance(v, list) and all(isinstance(x, str) for x in v) and any(x in VET_CRITERIA for x in v)


def check_vet_policy(root: Path, meta: dict, product: set[str] | None, r: Report):
    """A cargo vet `policy` entry overrides what reverse dependencies require, so one is allowed
    only on a tooling workspace member (outside product reach), and only to keep it at
    safe-to-run or above (CONSTITUTION 9). Keys may be `name` or `name:version`."""
    cfg = root / "supply-chain/config.toml"
    if not cfg.exists():
        return  # check_supply_chain reports it
    try:
        c = tomllib.loads(cfg.read_text())
    except (OSError, UnicodeDecodeError, tomllib.TOMLDecodeError):
        return  # check_supply_chain reports it
    pol = c.get("policy", {})
    if not isinstance(pol, dict):
        return r.add("supply-chain/config.toml: policy is not a table")
    if not pol:
        return
    try:
        by_id = {p["id"]: p for p in meta["packages"]}
        members = {by_id[i]["name"] for i in meta["workspace_members"] if product is None or i not in product}
        prod_names = {p["name"] for p in meta["packages"] if product is None or p["id"] in product}
    except (KeyError, TypeError):
        members, prod_names = set(), set()
    if product is None:
        members = set()
    for key, ent in sorted(pol.items()):
        name = key.split(":", 1)[0]
        if name not in members or name in prod_names:
            r.add(f"supply-chain/config.toml: policy for {key} is not allowed: only a tooling workspace member may have one (CONSTITUTION 9)")
            continue
        if not isinstance(ent, dict):
            r.add(f"supply-chain/config.toml: policy for {key} is not a table")
            continue
        for k in sorted(set(ent) - {"criteria", "dev-criteria", "notes"}):
            r.add(f"supply-chain/config.toml: policy for {key}: {k} is not allowed")
        for k in ("criteria", "dev-criteria"):
            if k in ent and not _criteria_ok(ent[k]):
                r.add(f"supply-chain/config.toml: policy for {key}: {k} must include safe-to-run or safe-to-deploy")


# Dependency packages (#629): rustc reads more than the `.rs` files `walk` yields. `mod build;`
# loads src/build/mod.rs, which `walk` prunes; include!("x") and #[path = "x"] read files of
# any name, also in another package's directory, and the name can be built by a macro; a
# case-insensitive file system (macOS) finds `mod imp;` in src/IMP.RS. So every file of every
# dependency package is scanned as Rust, except a file rustc surely can't read as Rust source.
_CONTROL = re.compile(r"[\x00-\x1f\x7f]")
_RUST_WS = "\t\n\x0b\x0c\r \x85\u200e\u200f\u2028\u2029"  # Pattern_White_Space
_LITERAL_START = re.compile(r"\"|/\*|'(?=\\|.')", re.S)


def lexes_as_rust(text: str) -> bool:
    """False when rustc's lexer surely rejects `text`: it holds a backtick, a character rustc
    lexes only inside comments and literals, with no comment or literal open there. That is a
    backtick before the first point where one could open (a `"`, a `/*`, or a `'` that can
    start a char literal: one followed by a backslash or, a character later, by another `'`;
    any other `'` starts a lifetime or is an error), with no `//` before it on its line, and
    not on a first line that starts with `#!` (after a byte order mark): rustc drops such a
    line as a shebang. A text that starts with `-` after rustc's whitespace, at its start or
    after such a shebang line, could be a frontmatter block (`---`, unstable today), so it
    counts as Rust. This reads the raw text, not
    strip_rust's view (which can misread, #554). True otherwise. Linear in the length."""
    first = 1 if text.startswith("\ufeff") else 0
    if text[first:].lstrip(_RUST_WS).startswith("-"):
        return True
    if text.startswith("#!", first):
        nl = text.find("\n", first)
        if nl < 0 or text[nl + 1:].lstrip(_RUST_WS).startswith("-"):
            return True
        first = nl + 1
    m = _LITERAL_START.search(text)
    stop = m.start() if m else len(text)
    i = text.find("`", first, stop)
    prev = -1  # the previous backtick, which had a `//` before it on its line
    while i >= 0:
        nl = text.rfind("\n", prev + 1, i)
        if prev < 0 or nl >= 0:  # a new line: only its own text decides
            if text.find("//", nl + 1, i) < 0:
                return False
        prev = i
        i = text.find("`", i + 1, stop)
    return True


def dep_file_hit(name: str, data: bytes) -> bool:
    """Whether a dependency file holds `unsafe` in code that rustc could compile. Every file is
    a candidate, whatever its name: include! and #[path] read any file, and a case-insensitive
    file system (macOS) finds `mod imp;` in IMP.RS. A file whose name ends in `.rs` (in any
    case) is scanned as main scans it: decoded with replacement characters and no newline
    translation (`read_rust`), never skipped. Any other file is skipped only when rustc surely can't
    read it as Rust source: it isn't valid UTF-8, or `lexes_as_rust` says no."""
    if name.casefold().endswith(".rs"):
        text = data.decode("utf-8", "replace")  # as read_rust reads it: no newline translation
        return any(_UNSAFE.search(v) for v in rust_views(text))
    try:
        text = data.decode("utf-8")
    except UnicodeDecodeError:
        return False  # rustc reads only UTF-8 source
    return any(_UNSAFE.search(v) for v in rust_views(text)) and lexes_as_rust(text)


def scan_dep(pdir: Path) -> tuple[list[str], list[str]]:
    """Walk one dependency package whole (no directory is pruned) and return (hits, bad): the
    files `dep_file_hit` flags, and the entries that fail the package unread (fail closed):
    symlinks, files that aren't regular (a FIFO would block the read), and files and
    directories that can't be read. Files are read one at a time."""
    hits: list[str] = []
    bad: list[str] = []
    for dp, dns, fns in os.walk(pdir, onerror=lambda e: bad.append(os.path.relpath(e.filename, pdir))):
        for n in [*dns, *fns]:
            p = Path(dp) / n
            rel = p.relative_to(pdir).as_posix()
            try:
                st = os.lstat(p)  # a symlink is neither a directory nor a regular file here
                if not (stat.S_ISDIR(st.st_mode) or stat.S_ISREG(st.st_mode)):
                    bad.append(rel)
                elif stat.S_ISREG(st.st_mode) and dep_file_hit(n, p.read_bytes()):
                    hits.append(rel)
            except OSError:
                bad.append(rel)
    return hits, bad


def safe_path(rel: str) -> str:
    """A path from a dependency, printed with control characters escaped (it reaches the log)."""
    return _CONTROL.sub(lambda m: f"\\x{ord(m.group()):02x}", rel)


def check_deps(root: Path, r: Report):
    allow: dict[str, str] = {}
    al = Path(__file__).resolve().parent / "unsafe-allowlist.txt"
    for line in al.read_text().splitlines():
        parts = line.split("#")[0].split()
        if parts:
            allow[parts[0]] = (parts[1] if len(parts) > 1 else "github.com/rustcrypto/").lower()
    meta, err = cargo_metadata(root)
    if meta is None:
        return r.add(f"cargo metadata failed: {err}")
    product = product_reach(root, meta)
    check_vet_policy(root, meta, product, r)
    check_abi_reach(root, meta, r)
    for pkg in meta["packages"]:
        if pkg.get("source") is None:
            continue  # first-party, scanned above
        hits, bad = scan_dep(Path(pkg["manifest_path"]).parent)
        for b in bad:
            r.add(f"dependency {pkg['name']} {pkg['version']}: {safe_path(b)} can't be scanned (a symlink, not a regular file, or unreadable)")
        if hits and (product is None or pkg.get("id") in product):  # tooling: CONSTITUTION 8
            repo = (pkg.get("repository") or "").lower()
            if pkg["name"] in allow and allow[pkg["name"]] in repo:
                continue
            r.add(f"dependency {pkg['name']} {pkg['version']} contains `unsafe` ({len(hits)} files) and is not allowlisted")


JUDGE_DIR = Path(__file__).resolve().parent


def protected_list() -> list[str]:
    return [l.strip() for l in (JUDGE_DIR / "protected.txt").read_text().splitlines()
            if l.strip() and not l.startswith("#")]


def is_protected(rel: str, plist: list[str]) -> bool:
    return any(rel == p.rstrip("/") or (p.endswith("/") and rel.startswith(p)) for p in plist)


def check_protected_signatures(root: Path, base: str, head: str, r: Report,
                               signers: Path | None = None) -> None:
    """Protected paths change only through commits signed by the owner (CONSTITUTION 12).

    The agent shares the owner's GitHub account, so authorship proves nothing; a signature by a
    key the agent cannot reach does. Every commit in the PR must verify, so nobody can stack an
    unsigned commit on top of a signed one.
    """
    signers = signers or JUDGE_DIR / "allowed_signers"
    git = ["git", "-C", str(root)]
    d = subprocess.run([*git, "diff", "--name-only", f"{base}...{head}"], capture_output=True, text=True, check=False)
    if d.returncode != 0:
        return r.add(f"cannot diff {base[:12]}...{head[:12]}: {d.stderr.strip()[-300:]}")
    plist = protected_list()
    hits = [f for f in d.stdout.splitlines() if is_protected(f, plist)]
    if not hits:
        return
    revs = subprocess.run([*git, "rev-list", f"{base}..{head}"], capture_output=True, text=True, check=False)
    commits = revs.stdout.split()
    if revs.returncode != 0 or not commits:
        return r.add(f"cannot list commits {base[:12]}..{head[:12]}")
    bad = []
    for c in commits:
        v = subprocess.run([*git, "-c", "gpg.format=ssh", "-c", f"gpg.ssh.allowedSignersFile={signers}",
                            "verify-commit", c], capture_output=True, text=True, check=False)
        if v.returncode != 0:
            bad.append(c[:12])
    if bad:
        r.add(f"protected path(s) changed ({', '.join(hits[:5])}) but commit(s) {', '.join(bad[:10])} "
              f"are not signed by the owner's key (ops/judge/allowed_signers). Agents: write "
              f"ops/proposals/<topic>.md instead.")


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--root", type=Path, required=True)
    ap.add_argument("--deps", action="store_true")
    ap.add_argument("--summary", type=Path)
    ap.add_argument("--signed-range", nargs=2, metavar=("BASE", "HEAD"))
    ap.add_argument("--deny-args", action="store_true",
                    help="print, one per line, the cargo deny arguments of the product-only run (#954) and exit")
    a = ap.parse_args()
    if a.deny_args:
        meta, _ = cargo_metadata(a.root)
        args = deny_args(a.root, meta) if meta is not None else []
        if args:  # nothing at all otherwise: an empty line would become an empty argument
            print("\n".join(args))
        return
    r = Report()
    check_toolchain(a.root, r)
    wl = check_workspace(a.root, r)
    check_packages(a.root, wl, r)
    check_sources(a.root, r)
    check_alloc_crate(a.root, r)
    check_specs(a.root, r)
    check_supply_chain(a.root, r)
    if a.deps:
        check_deps(a.root, r)
    if a.signed_range:
        check_protected_signatures(a.root, a.signed_range[0], a.signed_range[1], r)
    text = "## Policy: " + ("PASS" if not r.v else f"FAIL ({len(r.v)})") + "\n\n" + "".join(f"- {v}\n" for v in r.v[:200])
    print(text)
    if a.summary:
        a.summary.write_text(text)
    sys.exit(1 if r.v else 0)


if __name__ == "__main__":
    main()
