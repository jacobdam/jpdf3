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
                   "cast_sign_loss", "cast_possible_wrap"]
DENIED = ["unsafe_code", *REQUIRED_CLIPPY]
SPEC_SECTIONS = ["Persistence", "Undo", "Errors", "Limits", "Security", "Accessibility", "Platforms", "Performance"]
REPO = "jacobdam/jpdf3"

_UNSAFE = re.compile(r"\bunsafe\b")
_ALLOW = re.compile(r"\b(allow|expect|warn)\s*\(([^)]*)\)")
_IGNORE = re.compile(r"#\[ignore\b(?:\s*=\s*\"([^\"]*)\")?")
_SWIFT_BAD = re.compile(r"\b(Unsafe[A-Z]\w*|withUnsafe\w*|unsafeBitCast|unsafeDowncast|Unmanaged|assumingMemoryBound)\b")
_TS_BAD = re.compile(r"\beval\s*\(|\bnew\s+Function\s*\(|dangerouslySetInnerHTML|\.innerHTML\s*=|\.outerHTML\s*=|document\.write\s*\(")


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
        in_bindings = rel.startswith("bindings/")
        lints = t.get("lints")
        if in_fuzz:
            pass  # cargo-fuzz crate: not a workspace member; source scan still applies
        elif in_bindings and lints and lints != {"workspace": True}:
            # Binding generators emit unsafe glue; only unsafe_code may be lowered to deny/allow.
            want = json.loads(json.dumps(wlints))
            got = json.loads(json.dumps(lints))
            uc = got.get("rust", {}).pop("unsafe_code", None)
            want.get("rust", {}).pop("unsafe_code", None)
            if uc not in ("deny", "allow") or got != want:
                r.add(f"{rel}: bindings lints must equal the workspace lints except rust.unsafe_code")
        elif lints != {"workspace": True}:
            r.add(f"{rel}: must contain exactly `[lints] workspace = true`")
        if in_fuzz or in_bindings:
            continue
        roots = [pdir / "src/lib.rs", pdir / "src/main.rs", *sorted((pdir / "src/bin").glob("*.rs"))]
        for cr in roots:
            if cr.exists() and "#![forbid(unsafe_code)]" not in cr.read_text():
                r.add(f"{cr.relative_to(root)}: missing #![forbid(unsafe_code)]")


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
        seen: set[str] = set()
        for code in rust_views(src):
            for i, line in enumerate(code.split("\n"), 1):  # rustc counts lines at LF only
                msgs = []
                if _UNSAFE.search(line):
                    msgs.append(f"{rel}:{i}: `unsafe` is forbidden in first-party code")
                for m in _ALLOW.finditer(line):
                    bad = [n for n in re.findall(r"[a-z_]+", m.group(2)) if n in DENIED]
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


def check_supply_chain(root: Path, r: Report):
    cfg = root / "supply-chain/config.toml"
    aud = root / "supply-chain/audits.toml"
    if not cfg.exists():
        return r.add("supply-chain/config.toml missing (cargo vet)")
    if "[[exemptions." in cfg.read_text():
        r.add("supply-chain/config.toml: exemptions are not allowed (imported audits only)")
    if aud.exists() and re.search(r"^\[\[(audits|trusted)\.", aud.read_text(), re.M):
        r.add("supply-chain/audits.toml: own audits/trust entries are not allowed")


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
    p = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=root,
                       capture_output=True, text=True, check=False)
    if p.returncode != 0:
        return r.add(f"cargo metadata failed: {p.stderr[-500:]}")
    meta = json.loads(p.stdout)
    for pkg in meta["packages"]:
        if pkg.get("source") is None:
            continue  # first-party, scanned above
        hits, bad = scan_dep(Path(pkg["manifest_path"]).parent)
        for b in bad:
            r.add(f"dependency {pkg['name']} {pkg['version']}: {safe_path(b)} can't be scanned (a symlink, not a regular file, or unreadable)")
        if hits:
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
    a = ap.parse_args()
    r = Report()
    check_toolchain(a.root, r)
    wl = check_workspace(a.root, r)
    check_packages(a.root, wl, r)
    check_sources(a.root, r)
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
