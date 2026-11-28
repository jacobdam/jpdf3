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

_COMMENT = re.compile(r"//[^\n]*|/\*.*?\*/", re.S)
_STRING = re.compile(r'r(#*)".*?"\1|b?"(?:\\.|[^"\\])*"', re.S)
_CHAR = re.compile(r"'(?:\\.|[^'\\])'")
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
_ALLOC_BAD = re.compile(r"\bextern\b|\b(?:global_)?asm!|\bno_mangle\b|\bexport_name\b|\blink_section\b"
                        r"|#!?\s*\[\s*link\b|\binclude(?:_str|_bytes)?!|#!?\s*\[\s*path\b|\bmacro_rules!|\bmod\b")
# Each `unsafe` there starts one of: the impl, an `unsafe fn` named like one of its methods, or a
# block that only passes plain variables to one of those methods of `System`.
_ALLOC_METHOD = r"(?:alloc|alloc_zeroed|dealloc|realloc)"
_ALLOC_OK = re.compile(rf"unsafe\s+impl\s+GlobalAlloc\s+for\s+CappedAlloc\s*\{{|unsafe\s+fn\s+{_ALLOC_METHOD}\s*\("
                       rf"|unsafe\s*\{{\s*System\s*\.\s*{_ALLOC_METHOD}\s*\(\s*\w+(?:\s*,\s*\w+)*\s*,?\s*\)\s*\}}")
# The rest of the crate is kept safe by the compiler, not by a text scan: lib.rs (the one scope
# that only denies unsafe_code) is fixed code that mounts sys.rs and safe.rs, and every other .rs
# file in the crate starts with #![forbid(unsafe_code)], which no allow, mounted file, include or
# macro expansion inside it can lift.
ALLOC_DIR = "crates/jpdf-alloc"
ALLOC_DENY = "#![deny(unsafe_code)]"
ALLOC_FORBID = "#![forbid(unsafe_code)]"
ALLOC_SAFE = "crates/jpdf-alloc/src/safe.rs"
ALLOC_LIB_CODE = [ALLOC_DENY, "mod safe;", "mod sys;", "pub use sys::CappedAlloc;"]
_ALLOC_REEXPORT = re.compile(r"pub use safe::[\w:{}, *]+;")


def strip_rust(src: str) -> str:
    return _CHAR.sub("' '", _STRING.sub('""', _COMMENT.sub(" ", src)))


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
        in_alloc = rel == ALLOC_PKG
        lints = t.get("lints")
        if in_fuzz:
            pass  # cargo-fuzz crate: not a workspace member; source scan still applies
        elif in_alloc:
            # CONSTITUTION 3: unsafe_code lowered to exactly "deny", so that only sys.rs can allow it.
            want = json.loads(json.dumps(wlints))
            got = json.loads(json.dumps(lints if isinstance(lints, dict) else {}))
            uc = got.get("rust", {}).pop("unsafe_code", None)
            want.get("rust", {}).pop("unsafe_code", None)
            if uc != "deny" or got != want:
                r.add(f"{rel}: jpdf-alloc lints must equal the workspace lints except rust.unsafe_code = \"deny\"")
            targets = [t.get("lib", {}), *(x for k in ("bin", "test", "example", "bench") for x in t.get(k, []))]
            if "build" in t["package"] or (pdir / "build.rs").exists() or "proc-macro" in t.get("lib", {}) \
                    or any(not isinstance(x, dict) or "path" in x for x in targets):
                r.add(f"{rel}: jpdf-alloc has no build script, no proc-macro and no target `path`")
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
            attr = ALLOC_DENY if cr.relative_to(root).as_posix() == ALLOC_LIB and in_alloc \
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
        src = f.read_text("utf-8", "replace")
        code = strip_rust(src)
        alloc = rel == ALLOC_UNSAFE and is_protected(rel, protected_list())
        if alloc:
            check_alloc_unsafe(src, r)
        for i, line in enumerate(code.splitlines(), 1):
            if _UNSAFE.search(line) and not alloc:
                r.add(f"{rel}:{i}: `unsafe` is forbidden in first-party code")
            for m in _ALLOW.finditer(line):
                bad = [n for n in re.findall(r"[a-z_]+", m.group(2))
                       if n in DENIED and not (alloc and n == "unsafe_code")]
                if bad:
                    r.add(f"{rel}:{i}: relaxing denied lint(s) {bad}")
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


def strip_rust_lines(src: str) -> str:
    """strip_rust, but each comment, string or char literal keeps its line breaks."""
    def keep(text: str):
        return lambda m: text + "\n" * m.group(0).count("\n")
    return _CHAR.sub(keep("' '"), _STRING.sub(keep('""'), _COMMENT.sub(keep(" "), src)))


def check_alloc_unsafe(src: str, r: Report) -> None:
    """The allocator exception's file (CONSTITUTION 3) holds a `GlobalAlloc` over `System` and its
    counters only: every `unsafe` in one of the _ALLOC_OK forms; no FFI, linker attributes, code
    inclusion, macros or modules; at most ALLOC_MAX_LINES non-blank lines of code."""
    code = strip_rust_lines(src)
    lines = code.splitlines()
    for i, line in enumerate(lines, 1):
        for m in _ALLOC_BAD.finditer(line):
            r.add(f"{ALLOC_UNSAFE}:{i}: `{m.group(0)}` is not allowed in the allocator exception")
    for m in _UNSAFE.finditer(code):
        if not _ALLOC_OK.match(code, m.start()):
            i = code.count("\n", 0, m.start()) + 1
            r.add(f"{ALLOC_UNSAFE}:{i}: `unsafe` here is not the GlobalAlloc impl, one of its methods, or a "
                  f"block forwarding to System")
    if len(re.findall(r"\bunsafe\s+impl\b", code)) > 1:
        r.add(f"{ALLOC_UNSAFE}: more than one `unsafe impl`")
    n = sum(1 for line in lines if line.strip())
    if n > ALLOC_MAX_LINES:
        r.add(f"{ALLOC_UNSAFE}: {n} lines of code, over the allocator exception's {ALLOC_MAX_LINES}")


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
    no symlinks."""
    top = root / ALLOC_DIR
    if not top.exists():
        return
    lib = root / ALLOC_LIB
    code = code_lines(lib.read_bytes().decode("utf-8", "replace")) if lib.is_file() and not lib.is_symlink() else []
    n = len(ALLOC_LIB_CODE)
    if code[:n] != ALLOC_LIB_CODE or not all(_ALLOC_REEXPORT.fullmatch(line) for line in code[n:]):
        r.add(f"{ALLOC_LIB}: its code must be exactly {' '.join(ALLOC_LIB_CODE)} and then only "
              f"`pub use safe::...;` lines")
    if not (root / ALLOC_SAFE).is_file() or (top / "src/safe/mod.rs").exists():
        r.add(f"{ALLOC_SAFE}: must exist, and src/safe/mod.rs must not")
    for dp, dns, fns in os.walk(top):
        if Path(dp) == top:
            dns[:] = [d for d in dns if d != "target"]
        for name in [*dns, *fns]:
            p = Path(dp) / name
            rel = p.relative_to(root).as_posix()
            if p.is_symlink():
                r.add(f"{rel}: symlinks are not allowed in {ALLOC_DIR}")
                continue
            if name in fns and name.endswith(".rs") and rel not in (ALLOC_LIB, ALLOC_UNSAFE):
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


def check_supply_chain(root: Path, r: Report):
    cfg = root / "supply-chain/config.toml"
    aud = root / "supply-chain/audits.toml"
    if not cfg.exists():
        return r.add("supply-chain/config.toml missing (cargo vet)")
    if "[[exemptions." in cfg.read_text():
        r.add("supply-chain/config.toml: exemptions are not allowed (imported audits only)")
    if aud.exists() and re.search(r"^\[\[(audits|trusted)\.", aud.read_text(), re.M):
        r.add("supply-chain/audits.toml: own audits/trust entries are not allowed")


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
        pdir = Path(pkg["manifest_path"]).parent
        hits = 0
        for f in walk(pdir, (".rs",)):
            if _UNSAFE.search(strip_rust(f.read_text("utf-8", "replace"))):
                hits += 1
        if hits:
            repo = (pkg.get("repository") or "").lower()
            if pkg["name"] in allow and allow[pkg["name"]] in repo:
                continue
            r.add(f"dependency {pkg['name']} {pkg['version']} contains `unsafe` ({hits} files) and is not allowlisted")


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
