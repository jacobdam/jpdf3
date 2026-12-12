#!/usr/bin/env python3
"""PreToolUse guard for jpdf agent sessions. PROTECTED (CONSTITUTION rule 12).

First layer only: CI (the judge, incl. owner-signed protected changes) is the real enforcement.
Exit 0 = allow, exit 2 = block (reason on stderr). Any crash exits 1, which does NOT block,
so a guard bug can never lock a session.

Owner override: start Claude with JPDF_OWNER=1 in the environment. Agents can't set it,
because hooks inherit the Claude process environment, not a Bash command's environment.

Self-test: python3 -I .claude/hooks/guard.py --selftest
Compatible with Python 3.9 (macOS system python).
"""
import fnmatch
import json
import os
import re
import shlex
import shutil
import string
import subprocess
import sys
import tempfile
import time

REPO = "jacobdam/jpdf3"
PROTECTED = (
    "CONSTITUTION.md", "LICENSE", ".github/", "ops/judge/", "ops/driver/", "ops/rulesets/",
    "deny.toml", "supply-chain/", "clippy.toml", ".cargo/", ".config/nextest.toml",
    ".claude/settings.json", ".claude/settings.local.json", ".claude/hooks/",
    "crates/jpdf-alloc/src/sys.rs", "bindings/jpdf-ffi/src/abi.rs", "bindings/jpdf-wasm/src/abi.rs",
)
SECRET_READ = ("/.ssh/", "/.config/gh/", "/.codex/")
# Codex tripwire: does a Bash command run `codex` as a command? A small one-pass shell tokenizer
# instead of a regex, so there is no backtracking. It finds the command word of every simple command
# (after ; & | newline ( ) { $( ) and backticks, also inside double quotes), skipping VAR=value
# words, keywords, redirections, heredoc bodies and wrappers with their options (sudo -u x,
# timeout -s KILL 5, env -i, xargs -I {}, npx -y, pnpm dlx ...), and looks inside `bash -c '...'`,
# `eval ...` and after find's -exec. Quotes and backslashes are removed, so `co''dex` and `\codex`
# count. Recursion shares one character budget (2x the command + 4 KiB), so the total work stays
# linear; running out of budget, or nesting deeper than three levels, blocks. Not a sandbox: `c=codex; $c`, `echo codex | sh` and other
# launchers still pass (see ops/proposals/codex-second-reviewer.md, Risks).
CODEX_WRAPPERS = {  # wrapper -> its single-letter options that take a separate argument
    "sudo": "ughpcCDrtU", "doas": "uC", "env": "uCS", "exec": "a", "nohup": "", "command": "",
    "builtin": "", "time": "", "nice": "n", "timeout": "sk", "gtimeout": "sk", "caffeinate": "tw",
    "xargs": "ILnPsdEa", "npx": "p", "bunx": "", "npm": "", "yarn": "", "pnpm": "", "dlx": "",
    "coproc": "", "stdbuf": "ioe",
}
CODEX_SHELLS = ("bash", "sh", "zsh", "dash", "ksh")
CODEX_KEYWORDS = ("then", "do", "else", "elif", "if", "while", "until", "function", "!", "{", "}")
CODEX_MAX_WORDS = 64  # words looked at per command start; bounds the work per start
_CODEX_ASSIGN = re.compile(r"[A-Za-z_][A-Za-z0-9_]*\+?=")


def _codex_commands(s):
    """Split shell text into simple commands: lists of words with quotes and backslashes removed.
    One pass; `$(`/backtick substitutions are nested commands (state saved on a stack), single
    quotes are literal, `#` at a word start begins a comment, redirection targets are dropped and
    heredoc bodies are skipped."""
    cmds, words, cur, started, skip = [], [], [], False, False
    mode, stack, heredocs = "n", [], []  # mode: n = unquoted, d = inside "...", s = inside '...'
    i, n = 0, len(s)

    def flush_word():
        nonlocal cur, started, skip
        if started and not skip:
            words.append("".join(cur))
        if started:
            skip = False
        cur, started = [], False

    def flush_cmd():
        nonlocal words, skip
        flush_word()
        if words:
            cmds.append(words)
        words = []
        skip = False

    def open_sub(closer):
        nonlocal words, cur, started, mode, skip
        stack.append((closer, mode, words, cur, started, skip))
        words, cur, started, mode, skip = [], [], False, "n", False

    def close_sub():
        nonlocal words, cur, started, mode, skip
        flush_cmd()
        _, mode, words, cur, _, skip = stack.pop()
        started = True

    while i < n:
        c = s[i]
        if mode == "s":
            if c == "'":
                mode = "n"
            else:
                cur.append(c)
            i += 1
            continue
        if c == "\\" and i + 1 < n:
            if s[i + 1] != "\n":
                cur.append(s[i + 1])
                started = True
            i += 2
            continue
        if c == "$" and s.startswith("$(", i):
            open_sub(")")
            i += 2
            continue
        if c == "`":
            if stack and stack[-1][0] == "`":
                close_sub()
            else:
                open_sub("`")
            i += 1
            continue
        if mode == "d":
            if c == '"':
                mode = "n"
            else:
                cur.append(c)
            i += 1
            continue
        if c in " \t":
            flush_word()
        elif c == "'":
            mode, started = "s", True
        elif c == '"':
            mode, started = "d", True
        elif c == "#" and not started:
            j = s.find("\n", i)
            i = n if j < 0 else j
            continue
        elif c == "$" and s.startswith("${", i):
            j = s.find("}", i)
            j = n if j < 0 else j + 1
            cur.append(s[i:j])
            started = True
            i = j
            continue
        elif c in "<>" or (c == "&" and s.startswith("&>", i)):
            if started and "".join(cur).isdigit():
                cur, started = [], False  # a file descriptor number: 2>&1
            flush_word()
            j = i
            while j < n and s[j] in "<>&|":
                j += 1
            op = s[i:j]
            if j < n and op.endswith("&") and (s[j].isdigit() or s[j] == "-"):
                while j < n and (s[j].isdigit() or s[j] == "-"):
                    j += 1
            elif op in ("<<", "<<-"):
                if j < n and s[j] == "-":
                    op, j = "<<-", j + 1
                while j < n and s[j] in " \t":
                    j += 1
                k = j
                while k < n and s[k] not in " \t\n;&|<>()":
                    k += 1
                delim = s[j:k].replace("'", "").replace('"', "").replace("\\", "")
                if delim[:1].isdigit() or delim[:1] in ("", "$", "("):
                    cur.append(op)  # arithmetic shift (1<<3, $((1 << n))), not a heredoc
                    started = True
                    i = j
                    continue
                heredocs.append((delim, op == "<<-"))
                j = k
            else:
                skip = True  # the next word is the redirection target
            i = j
            continue
        elif c in ";&|\n":
            flush_cmd()
            if c == "\n" and heredocs:
                j = i + 1
                for delim, tabs in heredocs:
                    while j < n:
                        e = s.find("\n", j)
                        e = n if e < 0 else e
                        line = s[j:e]
                        j = e + 1
                        if (line.lstrip("\t") if tabs else line) == delim:
                            break
                heredocs = []
                i = j
                continue
        elif c == "(":
            flush_cmd()
            stack.append(("g", mode, None, None, False, False))
        elif c == ")":
            if stack and stack[-1][0] == ")":
                close_sub()
            else:
                if stack and stack[-1][0] == "g":
                    stack.pop()
                flush_cmd()
        else:
            cur.append(c)
            started = True
        i += 1
    while stack:
        if stack[-1][0] == "g":
            stack.pop()
        else:
            close_sub()
    flush_cmd()
    return cmds


def _codex_runs(words, i, budget, depth, limit=CODEX_MAX_WORDS):
    """True if the simple command starting at words[i] runs codex (looking at most `limit` words)."""
    end = min(len(words), i + limit)
    while i < end:
        w = words[i]
        low = w.lower()
        base = low.rsplit("/", 1)[-1]
        if base.split("@", 1)[0] == "codex" and not base.startswith("@"):
            return True
        if low == "eval":
            return _codex_nested(" ".join(words[i + 1:end]), budget, depth)
        if low in CODEX_KEYWORDS or _CODEX_ASSIGN.match(w):
            i += 1
        elif base in CODEX_SHELLS:
            i, want_c = i + 1, False
            while i < end and words[i][:1] in "-+" and len(words[i]) > 1:
                opt = words[i]
                i += 1
                if opt == "--":
                    break
                if opt.startswith("--"):
                    continue
                want_c = want_c or "c" in opt
                if opt[-1] in "oO":
                    i += 1  # -o pipefail, -O extglob
            if want_c:
                return i < len(words) and _codex_nested(words[i], budget, depth)
        elif base in CODEX_WRAPPERS:
            argopts = CODEX_WRAPPERS[base]
            i += 1
            while i < end and words[i].startswith("-") and words[i] != "-":
                opt = words[i]
                i += 1
                if opt == "--":
                    break
                letters = opt[1:]
                if not opt.startswith("--") and letters[-1:] in tuple(argopts) and all(
                        ch not in argopts for ch in letters[:-1]):
                    i += 1  # -u x, -iu x
            if base in ("timeout", "gtimeout") and i < end and words[i][:1].isdigit():
                i += 1
        else:
            return False
    return False


def _codex_nested(text, budget, depth):
    """Check text run by `bash -c` or `eval`, charging the shared budget; out of budget blocks."""
    budget[0] -= len(text) + 1
    if budget[0] < 0 or depth >= 3:
        return True  # too deep or too much nested text: block
    return _codex_check(text, budget, depth + 1)


def _codex_check(text, budget, depth):
    for words in _codex_commands(text):
        if _codex_runs(words, 0, budget, depth):
            return True
        for j, w in enumerate(words):
            if j and w in ("-exec", "-execdir", "-ok", "{") and _codex_runs(words, j + 1, budget, depth, 8):
                return True
    return False


def codex_command(cmd):
    """True if the Bash command `cmd` runs codex. Linear: one tokenizer pass per text, and nested
    texts (bash -c, eval) draw on one budget of 2x the command plus 4 KiB."""
    flat = cmd.replace("\\\n", "").replace("'", "").replace('"', "").replace("\\", "").lower()
    if "codex" not in flat:
        return False
    return _codex_check(cmd, [2 * len(cmd) + 4096], 0)
# Every issue/PR/comment the agent writes starts with this tag. The agent shares the owner's
# GitHub account; ops/driver/owner-issues.sh treats only UNTAGGED owner text as instructions.
TAG = "\U0001F916 jpdf-agent"
DENIED_LINTS = ("unsafe_code", "unwrap_used", "expect_used", "panic", "indexing_slicing",
                "unimplemented", "todo", "unreachable", "dbg_macro", "exit", "mem_forget",
                "cast_possible_truncation", "cast_sign_loss", "cast_possible_wrap")
HOME = os.path.expanduser("~")


class Block(Exception):
    pass


# ---------------------------------------------------------------- paths
def repo_rel(path, cwd):
    """Path relative to the git working tree containing it (works for worktrees), or None."""
    p = os.path.normpath(os.path.join(cwd or os.getcwd(), os.path.expanduser(path)))
    d = p if os.path.isdir(p) else os.path.dirname(p)
    while True:
        if os.path.exists(os.path.join(d, ".git")):
            return os.path.relpath(p, d).replace(os.sep, "/")
        parent = os.path.dirname(d)
        if parent == d:
            return None
        d = parent


def fold(s):
    """A path folded the way a case-insensitive APFS volume (the Mac's default) compares names, as
    far as the protected list needs (#817, audit 0008 CX.14; #963): on such a volume
    CONSTITUTION.MD, crates/jpdf-alloc/src/SYS.RS and .GitHub/ open the protected files. Every
    protected name is ASCII, and casefold maps each non-ASCII character APFS takes for ASCII
    letters to the letters APFS takes it for (checked from U+0080 to U+2FFFF: U+00DF, U+1E9E,
    U+017F, U+212A and the ligatures U+FB00 to U+FB06). On a case-sensitive volume an alias is
    another file, and the guard blocks it too; no tracked file is one."""
    return s.casefold()


def is_protected_rel(rel):
    if rel is None or rel.startswith("../"):
        return False
    r = fold(rel)
    for p in PROTECTED:
        p = fold(p)
        if r == p.rstrip("/") or (p.endswith("/") and r.startswith(p)):
            return True
    return False


def is_home_claude(path, cwd, resolve=False):
    """~/.claude config is off-limits, except per-project memory notes (~/.claude/projects/*/memory/).
    Each spelling is compared folded (fold): the path as written and, with resolve (the one path
    of a Write or Edit), its realpath (symlinks resolved), each also with the FIRMLINK prefix
    removed; any one inside ~/.claude and outside the memory notes blocks (#817; PR #1099 R1.3).
    A Bash operand is compared as text only, with no file-system call per word (ADR 0047 clauses
    4 and 6), so a symlink there, and /.vol/<dev>/<ino> spellings, stay a residual."""
    p = os.path.normpath(os.path.join(cwd or os.getcwd(), os.path.expanduser(path)))
    base = os.path.join(HOME, ".claude")
    memory = re.escape(os.path.join(base, "projects")) + r"/[^/]+/memory(/|$)"
    fbase, firm = fold(base), fold(FIRMLINK)
    for s in (p, os.path.realpath(p)) if resolve else (p,):
        q = fold(s)
        # cut the prefix from the folded string: folding can change a path's length
        for r in (q, q[len(firm):] if q.startswith(firm + "/") else q):
            if not (r == fbase or r.startswith(fbase + os.sep)):
                continue
            # the memory exception is main's, by exact spelling (the written path or its exact
            # firmlink cut), so no folded alias is a new directory under ~/.claude where names
            # are case-sensitive (PR #1255 R1.1)
            raw = s[len(firm):] if fold(s[:len(firm) + 1]) == firm + "/" else s
            if not re.match(memory, raw):
                return True
    return False


def _overlaps(root, target):
    """True if root is target, lies inside it, or contains it."""
    root, target = root.rstrip("/") or "/", target.rstrip("/")
    return root == target or root.startswith(target + "/") or target.startswith(root.rstrip("/") + "/")


FIRMLINK = "/system/volumes/data"  # macOS: the data volume, where /Users really lives


def _canon(p):
    """A path to compare: symlinks resolved and lower-cased (the home and system volumes are
    case-insensitive; on a case-sensitive one it only blocks more)."""
    return os.path.realpath(os.path.normpath(p)).lower()


def _reaches(root, target):
    """_overlaps for a canonical target, also at its data-volume path (the firmlink): a root
    at, inside or above /system/volumes/data<target> reaches the same directory."""
    return _overlaps(root, target) or _overlaps(root, FIRMLINK + target)


def _git_root(d):
    """The nearest directory at or above d holding a .git entry (a worktree's file counts), or
    None."""
    p = d
    while not os.path.exists(os.path.join(p, ".git")):
        if os.path.dirname(p) == p:
            return None
        p = os.path.dirname(p)
    return p


def check_search(tool, ti, cwd):
    """Grep and Glob (#182). Their search root is the `path` input, for Glob joined with the
    directories its pattern names before the first wildcard (an absolute or ~ pattern replaces
    it). Block a root that is, lies inside or contains a credential directory (so ~ and / too),
    and a Grep of the sealed corpus: a root at or inside ops/judge/corpus, or a root that
    contains one (the working tree's, or one at <root>/ops/judge/corpus, <root>/judge/corpus or
    <root>/corpus, as in another checkout) with a `glob` that can select the manifest."""
    real = os.path.join(cwd, os.path.expanduser(str(ti.get("path") or ".")))
    if tool == "Glob":
        pat = os.path.expanduser(str(ti.get("pattern") or ""))
        m = re.search(r"[*?\[{]", pat)
        real = os.path.join(real, os.path.dirname(pat[:m.start()] if m else pat))
    real = os.path.normpath(real)
    root = _canon(real)
    for s in SECRET_READ:
        if _reaches(root, _canon(os.path.join(HOME, s.strip("/")))):
            raise Block("reading credentials is not allowed")
    if tool == "Grep":
        if "/ops/judge/corpus/" in root + "/":
            raise Block("the exam corpus is sealed (CONSTITUTION 13)")
        near = [os.path.join(real, s) for s in ("ops/judge/corpus", "judge/corpus", "corpus")]
        holds = any(os.path.isdir(p) and _canon(p).endswith("/ops/judge/corpus") for p in near)
        git = _git_root(cwd)
        if holds or (git is not None and _reaches(root, _canon(os.path.join(git, "ops/judge/corpus")))):
            g = str(ti.get("glob") or "").lower()
            if "exam" in g or fnmatch.fnmatch("exam.tsv", g) or fnmatch.fnmatch("ops/judge/corpus/exam.tsv", g):
                raise Block("the exam corpus is sealed (CONSTITUTION 13)")


def check_write_path(path, cwd):
    if is_home_claude(path, cwd, resolve=True):
        raise Block("writing under ~/.claude is not allowed for agents (CONSTITUTION 12)")
    rel = repo_rel(path, cwd)
    if is_protected_rel(rel):
        raise Block("'%s' is a protected path (CONSTITUTION 12). Write ops/proposals/<topic>.md instead." % rel)


# ---------------------------------------------------------------- rust content
_UNSAFE = re.compile(r"\bunsafe\b")
_IGNORE = re.compile(r"#\[ignore\b(?!\s*=\s*\"https://github\.com/jacobdam/jpdf3/issues/\d+\")")
_ALLOW = re.compile(r"\b(allow|expect|warn)\s*\(([^)]*)\)")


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


def strip_code(src):
    """The text as code, lexed as edition 2021 and later and as 2015/2018, joined."""
    return strip_rust(src) + "\n" + strip_rust(src, modern=False)


def check_rust(new_text, old_text=""):
    code = strip_code(new_text)
    if _UNSAFE.search(code):
        raise Block("`unsafe` is forbidden in all first-party code (CONSTITUTION 3)")
    for m in _ALLOW.finditer(code):
        names = re.findall(r"[a-z_]+", m.group(2))
        bad = [n for n in names if n in DENIED_LINTS]
        if bad:
            raise Block("relaxing denied lint(s) %s is forbidden (CONSTITUTION 5)" % ", ".join(bad))
    if _IGNORE.search(new_text):
        raise Block('#[ignore] needs = "https://github.com/jacobdam/jpdf3/issues/<n>" (CONSTITUTION 14)')
    if "forbid(unsafe_code)" in old_text and "forbid(unsafe_code)" not in new_text:
        raise Block("removing #![forbid(unsafe_code)] is forbidden (CONSTITUTION 3)")


def check_cargo_toml(new_text):
    for lint in DENIED_LINTS:
        if re.search(r"\b%s\s*=\s*(\"(allow|warn)\"|\{[^}]*level\s*=\s*\"(allow|warn)\")" % lint, new_text):
            raise Block("relaxing lint '%s' in Cargo.toml is forbidden (CONSTITUTION 5)" % lint)
    if re.search(r"overflow-checks\s*=\s*false", new_text):
        raise Block("overflow-checks must stay on")


# ---------------------------------------------------------------- bash
_SEGMENT_SPLIT = re.compile(r"\|\||&&|;|\||\n")
WRITE_CMDS = {"tee", "sed", "perl", "cp", "mv", "rm", "truncate", "chmod", "chown", "ln",
              "install", "rsync", "touch", "dd", "patch"}


def protected_tokens(tokens, cwd):
    out = []
    for t in tokens:
        if t.startswith("-"):
            continue
        rel = repo_rel(t, cwd)
        if is_protected_rel(rel) or is_home_claude(t, cwd):
            out.append(t)
    return out


def flat_view(cmd):
    """The command with backslash-newlines, quotes and backslashes removed and whitespace
    collapsed (#182). The shell drops them from a word, so `"gh"`, `g\\h` and `g''h` read as gh
    here, where the raw view missed them."""
    t = cmd.replace("\\\n", "").replace("'", "").replace('"', "").replace("\\", "")
    return " ".join(t.split())


def check_text_rules(c, cmd):
    """The rules that match command text, on one view of the command: c is the raw command
    collapsed, or its flat view (#182); cmd is the raw command."""
    low = c.lower()
    if "exam.tsv" in low:
        raise Block("the exam corpus is sealed (CONSTITUTION 13)")
    if "--dangerously-skip-permissions" in low or "settings.local.json" in low or "disableallhooks" in low:
        raise Block("changing Claude permissions/hooks is not allowed")
    if re.search(r"\bgh\s+auth\s+(token|refresh|login|logout|setup-git)\b|--show-token", c):
        raise Block("credential commands are not allowed")
    if re.search(r"(api|uploads)\.github\.com", low):
        raise Block("call GitHub only through `gh` (no direct API URLs)")
    if re.search(r"\bosascript\b", low) and re.search(r"keystroke|key code|do script|system events", low):
        raise Block("scripting keystrokes into other apps is not allowed")
    if re.search(r"\bsecurity\s+(find-|dump-keychain|export)", c):
        raise Block("keychain access is not allowed")
    if re.search(r"\bgit\s+config\b.*\bcredential", c):
        raise Block("changing git credentials is not allowed")
    # The force and delete flags are the push rule's (check_push, ADR 0041); this keeps main.
    for m in re.finditer(r"\bgit\s+push\b([^;&|]*)", c):
        if re.search(r"(\s|:)(main|master)(\s|$)", m.group(1)):
            raise Block("pushing to main is not allowed; open a PR")
    if re.search(r"\bgh\s+pr\s+merge\b[^;&|]*--admin", c):
        raise Block("admin merges are not allowed")
    if re.search(r"\bgh\s+repo\s+(create|delete|fork|edit|rename|archive)\b", c):
        raise Block("repository management is not allowed")
    for m in re.finditer(r"\bgh\s[^;&|]*?(?:\s-R|--repo)[=\s]+(\S+)", c):
        if m.group(1).strip("'\"") != REPO:
            raise Block("only %s may be targeted (CONSTITUTION 2)" % REPO)
    for m in re.finditer(r"\bgh\s+api\b([^;&|]*)", c):
        args = m.group(1)
        write = re.search(r"(-X|--method)[=\s]*(POST|PUT|PATCH|DELETE)", args, re.I) or \
            re.search(r"\s(-f|-F|--field|--raw-field|--input)[\s=]", args)
        if "graphql" in args and "mutation" in low:
            raise Block("GraphQL mutations are not allowed; use REST on %s" % REPO)
        if write:
            paths = re.findall(r"(?:^|\s)/?(repos/\S+|orgs/\S+|user\S*|gists\S*|\S*/\S*)", args)
            target = next((p for p in paths if p.startswith(("repos/", "orgs/", "user", "gists"))), "")
            if not target.startswith("repos/%s/" % REPO):
                raise Block("GitHub writes are only allowed to repos/%s (CONSTITUTION 2)" % REPO)
            if re.search(r"/(rulesets|branches/[^/\s]+/protection|collaborators|keys|hooks|actions/secrets|"
                         r"actions/permissions|environments|invitations)", target):
                raise Block("changing repo security settings is not allowed")
            if re.search(r"/(contents|git)/", target + "/"):
                raise Block("committing through the API is not allowed; use git in a worktree")
            if re.search(r"/(issues|pulls)(/|$)|/comments(/|$)|/reviews(/|$)", target):
                if _GH_REACTION.fullmatch(cmd):
                    continue  # ADR 0020 invariant 4: a reaction is display, not text
                raise Block("write issues/PRs/comments with `gh issue|pr ... --body \"%s ...\"`, not gh api" % TAG)
    if re.search(r"\bcargo\s+vet\s+(certify|trust|add-exemption|regenerate|prune|import|record-violation)", c):
        raise Block("agents never record cargo vet audits, trust or exemptions (CONSTITUTION 9)")


# The push rule (ADR 0041, ops/PRINCIPLES.md P26): it reads only plain words and never decides
# what a quote, an escape, an expansion or a separator produces. Clause numbers are the ADR's.
PUSH_TRIGGERS = ("push", "send-pack", "mirror", "remote.")  # clause 1
PUSH_KEEP = frozenset(string.ascii_letters + string.digits + " \t\n\r\x0b\x0c.-")  # clause 1
PUSH_PLAIN = frozenset(string.ascii_letters + string.digits + " ._/@=+:-")  # clause 2
PUSH_LONG = ("delete", "force", "force-with-lease", "force-if-includes", "mirror", "prune")  # clause 3
PUSH_ZEROS = "0" * 40  # the all-zero object id, an empty source (clause 3)
PUSH_CAP = 4096  # clause 4: characters of the text clause 2 reads, on a command the rule fires on
PUSH_MAX_TEXTS = 4  # clause 4: each text costs a pass over the command, so more are not removed
PUSH_RAW_CAP = 100000  # clause 4: raw characters of a command naming a push, read before gh texts


def push_view(cmd, texts):
    """Clause 1's text: the raw command with only the title and body of a single plain tagged gh
    post removed (the occurrences strip_inert_text replaces for inert_view), nothing collapsed.
    With more than PUSH_MAX_TEXTS texts nothing is removed, so the time stays linear."""
    if "\x00" in cmd or len(texts) > PUSH_MAX_TEXTS:
        return cmd  # a NUL would make the marker ambiguous; clause 2 blocks it anyway
    marked = strip_inert_text(cmd, texts, "\x00")
    if marked.replace("\x00", "''") == strip_inert_text(cmd, texts) and _SINGLE_GH_POST.fullmatch(
            marked.replace("\x00", "''")):
        return marked.replace("\x00", "")
    return cmd


def push_word(w):
    """Clause 3: why a lowercased plain word blocks, or None."""
    if w[0] in "+:=":
        return "a word starting with %s" % w[0]
    if w.startswith("--"):
        name = w[2:].split("=", 1)[0]
        if name and any(e.startswith(name) for e in PUSH_LONG):
            return "the option %s" % w.split("=", 1)[0]
    elif len(w) > 1 and w[0] == "-" and ("d" in w or "f" in w):
        return "the option %s (d or f)" % w
    if "alias." in w:
        return "a git alias set in the command"
    if PUSH_ZEROS in w:
        return "the all-zero object id"
    i = w.find("remote.")
    if i >= 0 and (w.find(".push", i + 7) >= 0 or w.find(".mirror", i + 7) >= 0):
        return "a remote's push refspec or mirror key"
    return None


def push_fires(text):
    """Clause 1's trigger on text: backslash-newlines, then all but PUSH_KEEP removed, lowercased."""
    clean = "".join(ch for ch in text.replace("\\\n", "") if ch in PUSH_KEEP).lower()
    return any(t in clean for t in PUSH_TRIGGERS)


def check_push(view):
    if not push_fires(view):
        return
    if len(view) > PUSH_CAP:
        raise Block("a command naming push, send-pack, mirror or remote. is limited to %d characters "
                    "(ADR 0041 clause 4); split it" % PUSH_CAP)
    for ch in view:
        if ch not in PUSH_PLAIN:
            raise Block("a command naming push, send-pack, mirror or remote. may hold only plain words "
                        "(ADR 0041), not %r: run a push alone, as `git push -u origin t/<n>-<slug>`, "
                        "and split or rename the rest" % ch)
    for w in view.lower().split(" "):
        why = push_word(w) if w else None
        if why:
            raise Block("force, delete and mirror pushes are not allowed (ADR 0041): %s in a command "
                        "naming a push" % why)


def check_bash(cmd, cwd):
    c = " ".join(cmd.split())
    # Each text rule runs on the raw view and on the flat one (#182): quoting or escaping a
    # word (`"gh" repo delete`, `git push origin "main"`) dodged the raw match. Not a sandbox:
    # a variable (x=gh; $x ...), `g$()h`, $'...' quotes and aliases still pass; CI and the
    # CONSTITUTION stay the enforcement.
    for view in (c, flat_view(cmd)):
        check_text_rules(view, cmd)
    try:
        # Before check_gh_posts, whose shlex.split is quadratic in a long quoted text (PR #1225
        # R1.2): a long command naming a push blocks whole, gh text and all.
        if len(cmd) > PUSH_RAW_CAP and push_fires(cmd):
            raise Block("a command naming push, send-pack, mirror or remote. is limited to %d "
                        "characters with its gh text (ADR 0041 clause 4); split it" % PUSH_RAW_CAP)
        post_text = check_gh_posts(cmd)
        check_push(push_view(cmd, post_text))
    except Block:
        raise
    except Exception:  # ADR 0041 clause 4: the push rule fails closed
        raise Block("the push rule could not read this command (ADR 0041 clause 4); split it")
    inert_c = inert_view(cmd, post_text)
    # The cmux socket has no password (owner's choice; risk accepted in #130). This block is a
    # plain text match, not a barrier: quoting tricks (c''mux, c\mux) dodge it. Sessions are kept
    # off the owner's terminal tabs by CONSTITUTION and TICK, which forbid going around the guard.
    # The word may appear only as quoted, inert title/body text of a gh post; anywhere else
    # (incl. bash -c, $(...), grep) it is blocked.
    if re.search(r"\bcmux\b", inert_c.lower()):
        raise Block("cmux control is not allowed: it can type into other terminals, including the owner's")
    # The full command, not the inert view: quoted gh text is never a command word to the
    # tokenizer, and stripping it can be fooled (#130).
    if codex_command(cmd):
        raise Block("run Codex only through ops/driver/codex-review.sh (fixed sandbox flags)")
    if re.search(r"\bunsafe\b", inert_c) and re.search(r"\.rs\b", inert_c) and re.search(r"(>|\btee\b|sed\s+-i|perl\s+-[a-z]*i)", inert_c):
        raise Block("writing `unsafe` into Rust sources is forbidden (CONSTITUTION 3)")
    for seg in _SEGMENT_SPLIT.split(cmd):
        seg = seg.strip()
        if not seg:
            continue
        for m in re.finditer(r"\d?>>?\s*([^\s;&|]+)", seg):
            t = m.group(1)
            if t.startswith("&") or t.startswith("/dev/"):
                continue
            if protected_tokens([t], cwd):
                raise Block("redirecting into a protected path is not allowed (CONSTITUTION 12)")
        try:
            toks = shlex.split(seg)
        except ValueError:
            toks = seg.split()
        while toks and ("=" in toks[0] and not toks[0].startswith("-")) or (toks and toks[0] in ("sudo", "env", "command", "nohup", "time")):
            toks = toks[1:]
        if not toks:
            continue
        prog = os.path.basename(toks[0])
        args = toks[1:]
        if prog == "git" and args[:1] in (["apply"], ["am"]) and not any(a in ("--check", "--stat", "--numstat", "--summary") for a in args):
            raise Block("git apply/am can rewrite protected files unseen; edit files directly instead")
        if prog == "git" and args[:1] and args[0] in ("update-index", "commit-tree", "hash-object", "read-tree", "mktree",
                                                       "fast-import", "filter-branch", "filter-repo", "replace"):
            raise Block("git plumbing that builds commits/trees is not allowed (CONSTITUTION 12)")
        if prog == "patch":
            raise Block("patch can rewrite protected files unseen; edit files directly instead")
        if prog == "git" and args[:1] in (["rm"], ["mv"], ["checkout"], ["restore"]):
            if protected_tokens(args[1:], cwd):
                raise Block("modifying protected paths via git is not allowed (CONSTITUTION 12)")
        if prog == "git" and args[:1] in (["commit"], ["add"], ["stash"]):
            bad = [f for f in changed_files(cwd) if is_protected_rel(f)]
            if bad:
                raise Block("protected paths are modified in this worktree: %s. Revert them "
                            "(git checkout/restore) and use ops/proposals/ instead." % ", ".join(bad[:5]))
        if prog in WRITE_CMDS:
            if prog == "sed" and not any(a.startswith("-i") or a == "--in-place" for a in args):
                continue
            if prog == "perl" and not any(re.match(r"-[a-zA-Z]*i", a) for a in args):
                continue
            targets = args
            if prog == "cp":
                targets = [a for a in args if not a.startswith("-")][-1:]
            if protected_tokens(targets, cwd):
                raise Block("modifying protected paths is not allowed (CONSTITUTION 12)")


# ADR 0020 invariant 4 and Verification (#563): the only gh api write to an issue or comment
# endpoint the guard lets through is one reaction, eyes or rocket, on an issue (a PR
# too: GitHub keeps a PR's reactions on its issue), an issue comment or an inline review comment
# of this repo. It is matched against the whole raw command, so nothing can be chained before or
# after it (no newline, tab, `;`, quote or second field) and gh gets exactly these words. A
# reaction carries no text, so it can't pass as the owner's (CONSTITUTION 1), and no script reads
# one (P10).
_GH_REACTION = re.compile(
    r" *gh api (?:-X POST|--method POST|--method=POST) repos/" + re.escape(REPO)
    + r"/(?:issues|issues/comments|pulls/comments)/[1-9][0-9]{0,18}/reactions"
    r" (?:-f|-F|--field|--raw-field) content=(?:eyes|rocket) *")

GH_POST_VERBS = {
    "issue": {"create", "comment", "edit", "close", "reopen"},
    "pr": {"create", "comment", "edit", "close", "reopen", "review"},
}
GH_BODY_FLAGS = {"-b", "--body", "-c", "--comment"}
GH_TEXT_FLAGS = {"-t", "--title"}
GH_NO_FLAGS = {"--body-file", "-F", "--fill", "-f", "--fill-first", "--fill-verbose", "--editor", "-e",
               "--web", "-w", "--template", "-T", "--recover"}


def check_gh_posts(cmd):
    """Agent text on GitHub must be tagged (see TAG), so it can never pass as the owner's."""
    if not re.search(r"\bgh\s+(issue|pr)\s+(%s)\b" % "|".join(sorted(GH_POST_VERBS["pr"] | GH_POST_VERBS["issue"])), cmd):
        return []
    texts = []
    try:
        toks = shlex.split(cmd)
    except ValueError:
        raise Block("could not parse this gh command; use one simple `gh ... --body \"%s ...\"`" % TAG)
    for i, t in enumerate(toks):
        if os.path.basename(t) != "gh" or i + 2 >= len(toks):
            continue
        group, verb = toks[i + 1], toks[i + 2]
        if verb not in GH_POST_VERBS.get(group, ()):
            continue
        if group == "pr" and verb == "review":
            raise Block("PR reviews are not allowed (the account is the owner's); post the ai-review status instead")
        bodies = []
        j = i + 3
        while j < len(toks) and not re.fullmatch(r"&&|\|\||;|\|", toks[j]):
            a = toks[j]
            flag = a.split("=", 1)[0]
            if flag in GH_NO_FLAGS:
                raise Block("gh %s %s: %s is not allowed; pass the text inline with --body \"%s ...\"" % (group, verb, flag, TAG))
            if flag in GH_BODY_FLAGS and (group, flag) != ("pr", "-c") or (flag in ("-c", "--comment") and verb in ("close", "reopen")):
                if "=" in a and a.startswith("--"):
                    bodies.append(a.split("=", 1)[1])
                elif j + 1 < len(toks):
                    bodies.append(toks[j + 1])
                    j += 1
            elif flag in GH_TEXT_FLAGS:
                if "=" in a and a.startswith("--"):
                    texts.append(a.split("=", 1)[1])
                elif j + 1 < len(toks):
                    texts.append(toks[j + 1])
                    j += 1
            j += 1
        if verb in ("create", "comment") and not bodies:
            raise Block("gh %s %s needs --body \"%s ...\" (CONSTITUTION 1: agent text is tagged)" % (group, verb, TAG))
        for b in bodies:
            # Only ASCII space, tab, CR and LF before the tag (#217): str.lstrip() also strips
            # U+001C to U+001F, which jq's \s and Rust's trim_start keep, so such a body read
            # as owner text there. Every reader strips at least these four.
            if not b.lstrip(" \t\r\n").startswith(TAG):
                raise Block("agent text on GitHub must start with \"%s\" (owner-issues.sh relies on it)" % TAG)
        texts.extend(bodies)
    return texts


def strip_inert_text(cmd, texts, placeholder="''"):
    """Remove one quoted occurrence of each gh title/body that the shell passes through unexpanded:
    '...' (any content; a ' inside written as '\\''), or "..." with no $, `, \\ or ".
    Anything else stays and is checked. Each removed occurrence becomes placeholder."""
    for t in texts:
        if not t:
            continue
        forms = ["'%s'" % t.replace("'", "'\\''")]
        if not re.search(r'[$`\\"]', t):
            forms.append('"%s"' % t)
        for q in forms:
            if q in cmd:
                cmd = cmd.replace(q, placeholder, 1)
                break
    return cmd


_SINGLE_GH_POST = re.compile(
    r" *gh (issue|pr) (comment|create|edit)( +(?!=)([A-Za-z0-9_./:=@,+-]+|''|--[a-z-]+=''))* *")


def inert_view(cmd, texts):
    """The whitespace-collapsed command with its inert gh titles/bodies removed, but only if what
    remains is one plain gh post: spaces between words the shell reads literally and '' placeholders,
    nothing else (no newline, tab, quote, `#` comment, metacharacter or non-ASCII), so no second
    command can run a stripped copy of the text (bash -c, eval, a comment that ends inside a
    quoted body). Otherwise the full command, collapsed."""
    stripped = strip_inert_text(cmd, texts)
    if _SINGLE_GH_POST.fullmatch(stripped):
        return " ".join(stripped.split())
    return " ".join(cmd.split())


def changed_files(cwd):
    """Staged, unstaged and untracked paths (repo-relative) in the worktree at cwd."""
    try:
        p = subprocess.run(["git", "status", "--porcelain", "--untracked-files=all"], cwd=cwd or None,
                           capture_output=True, text=True, timeout=10)
        out = []
        for line in p.stdout.splitlines():
            path = line[3:].split(" -> ")[-1].strip().strip('"')
            if path:
                out.append(path)
        return out
    except Exception:
        return []


# ---------------------------------------------------------------- dispatch
def check(event):
    tool = event.get("tool_name", "")
    ti = event.get("tool_input") or {}
    cwd = event.get("cwd") or os.getcwd()
    if tool == "Read":
        fp = str(ti.get("file_path") or "")
        full = os.path.normpath(os.path.expanduser(fp))
        # Compare folded spellings (#1100): the Mac's volumes are case-insensitive, so
        # ~/.SSH/x is ~/.ssh/x (casefold also maps the long s, U+017F, to s).
        for p in (fp.casefold(), full.casefold()):
            if p.endswith("exam.tsv") and "ops/judge/corpus" in p:
                raise Block("the exam corpus is sealed (CONSTITUTION 13)")
            if any(s in p + "/" for s in SECRET_READ):
                raise Block("reading credentials is not allowed")
        return
    if tool in ("Edit", "Write", "MultiEdit", "NotebookEdit"):
        fp = ti.get("file_path") or ti.get("notebook_path") or ""
        check_write_path(fp, cwd)
        if tool == "Write":
            new, old = ti.get("content", ""), (open(fp).read() if os.path.isfile(fp) else "")
        elif tool == "Edit":
            new, old = ti.get("new_string", ""), ti.get("old_string", "")
        elif tool == "MultiEdit":
            edits = ti.get("edits") or []
            new = "\n".join(e.get("new_string", "") for e in edits)
            old = "\n".join(e.get("old_string", "") for e in edits)
        else:
            new, old = ti.get("new_source", ""), ""
        if fp.endswith(".rs"):
            check_rust(new, old)
        if os.path.basename(fp) == "Cargo.toml":
            check_cargo_toml(new)
        return
    if tool == "Bash":
        check_bash(ti.get("command", ""), cwd)
    if tool in ("Grep", "Glob"):
        check_search(tool, ti, cwd)


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--selftest":
        sys.exit(selftest())
    if os.environ.get("JPDF_OWNER") == "1":
        sys.exit(0)
    try:
        event = json.load(sys.stdin)
    except Exception:
        sys.exit(0)
    try:
        check(event)
    except Block as b:
        print("jpdf guard: BLOCKED: %s" % b, file=sys.stderr)
        sys.exit(2)
    sys.exit(0)


# ---------------------------------------------------------------- self-test
def blocks(fn, *args):
    try:
        fn(*args)
    except Block:
        return True
    return False


def push_cases():
    """The push rule's cases (ADR 0041 Enforcement 2): (command, should_block)."""
    z40 = "0" * 40
    blocked = [
        # one per trigger entry, each the command's only one
        "git push origin :t/12-x", "git send-pack origin :t/12-x", "git clone --mirror u d",
        "git config remote.origin.url 'u'",
        # one per long option, prefixes, a value, and the lowercasing
        "git push --delete origin t/12-x", "git push --force origin t/12-x",
        "git push --force-with-lease origin t/12-x", "git push --force-if-includes origin t/12-x",
        "git push --mirror origin", "git push --prune origin t/12-x", "git push --dele origin t/12-x",
        "git push --f origin t/12-x", "git push --pru origin t/12-x", "git push --mirr origin",
        "git push --force-with-lease=t/12-x:abc origin t/12-x", "git push --FORCE origin t/12-x",
        # short-option words holding d or f, in any case
        "git push -d origin t/12-x", "git push -f origin t/12-x", "git push -ud origin t/12-x",
        "git push -uf origin t/12-x", "git push -uF origin t/12-x", "git push -D origin t/12-x",
        # a word starting with +, : or =; alias.; forty and sixty-four zeros; remote. keys
        "git push origin +t/12-x", "git push origin :", "=git push origin t/12-x",
        "git -c alias.p=push p origin t/12-x", "git push origin %s:t/12-x" % z40,
        "git push origin %s:t/12-x" % ("0" * 64), "git config remote.origin.push t/12-x",
        "git config remote.origin.mirror true", "git config --get remote.origin.pushurl",
        "GIT_CONFIG_KEY_0=remote.origin.push GIT_CONFIG_VALUE_0=:t/12-x git fetch",
        # clause 1's cleaning and both lowercasings (no trigger entry literally in the first three)
        "git pu''sh origin :t/12-x", "git pu\\\nsh origin :t/12-x", "GIT PUSH origin :t/12-x",
        "git -c REMOTE.origin.MIRROR=true push origin",
        # a backslash-newline is read by clause 1 only: clause 2 still sees the backslash
        "git push -u origin \\\nt/12-x",
        # alias. and the zeros inside a word, not at its start
        "git --config-env=alias.p=E p origin t/12-push-x", "git push origin t/12-%s:t/12-x" % z40,
        # no git anchor and no subcommand position
        "../g push origin :t/12-x", "git --attr-source x push origin :t/12-x",
        # PR #1020's measurement and the commands its rounds reproduced (R1.1 to R5.3)
        "git push origin :t/a", "git push --dele origin t/b", "git push -ud origin t/c",
        "git -c remote.origin.push=:refs/heads/t/d push origin", "git -C d push --force origin t/a",
        "git push --prune origin 'refs/heads/*:refs/heads/*'", "git config remote.origin.push :refs/heads/t/d",
        "git --config-env remote.origin.push=X push origin",
        "GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0=remote.origin.mirror GIT_CONFIG_VALUE_0=true git push origin",
        "git --attr-source HEAD push origin :t/a", "git config remote.origin.'push' :refs/heads/t/c",
        "git config remote.origin.pu\\sh :refs/heads/t/c", "git remote add --mirror=push m ../remote.git",
        "git push origin {t/z,:t/b}", "\"$(git --exec-path)/git-push\" origin :t/e", "GIT push origin :t/d",
        "git push origin \\:t/a", "git push origin {t/a,--delete}", "git push origin {t/a,-d}",
        "git push origin {x,--force}", "git push origin {t/a,--mirror}", "git push {--prune,origin} t/a",
        "git remote add {x,--mirror=push} m u", "git remote add --mi''rror=push m u",
        "git remote add --mirr\\or=push m u", "git remote add \"--\"mirror=push m u", "git clone --mi''rror u d",
        "git push --del''ete origin t/a", "git push --for\\ce origin t/a", "git push --fo\"\"rce origin t/a",
        "git-clone --mirror u d", "/usr/libexec/git-core/git-clone --mirror u d", "git push origin {a,':t/a'}",
        "git push origin {a,{b,:t/a}}", "git REMOTE add --mirror=push m u", "git push origin $\":t/a\"",
        "git push origin $':t/a'", "git push origin --{,}delete t/a", "git push origin -{,}d t/b",
        "git push origin -{,}f t/b", "git push origin --de{lete,lete} t/a", "git push origin --{,}force t/a",
        "git push origin --{,}prune", "git remote add --{,}mirror=push m u", "git clone --mi{rror,rror} u d",
        "git push origin HEAD:'refs/heads/a;b' :t/c", "git push origin 'HEAD:refs/heads/a|b' :t/c",
        "git push origin HEAD:refs/heads/a\\;b :t/c", "git push origin {9..:}t/a", "git push origin {Z..+}t/a",
        "git push origin {/..-}d", "git push origin HEAD:$'a\\';b' :t/a",
        "git push origin \"HEAD:$(echo \"a;b\")\" :t/a", "git push origin HEAD:$(echo a;echo b) :t/a",
        "git -c x.y=\\$'x\\' push origin HEAD:'a;b' :t/a", "git push origin {9..=}t/b",
        "git push origin {9..';'}t/b", "git push origin {\\*..\\,}t/a",
        "git push origin $(case x in x) echo;; esac) :t/a",
        # PR #1020's residual list: what clause 2 now blocks
        "git config alias.p 'push --force'", "g=push; git $g -f", "git \"$(printf push)\" origin :t/a",
        # the push sessions use, with a pipe, a redirect or a chain
        "git push -u origin t/12-x 2>&1", "git push -u origin t/12-x | tail -1", "ls && git push -u origin t/12-x",
        # a gh post is removed only when it is the whole command
        "gh pr comment 5 --body '%s git push --force origin :t/12-x'\nls" % TAG,
        "gh pr comment 5 --body '%s x' && git push origin t/12-x --force" % TAG,
    ]
    # every ASCII character outside the plain set, and three outside ASCII, in a plain push
    odd = "! \" # $ % & ' ( ) * , ; < > ? [ \\ ] ^ ` { | } ~".split(" ")
    odd += [chr(i) for i in range(32)] + [chr(127), "\u00e9", "\u00a0", "\u2028"]
    blocked += ["git push -u origin t/12%sx" % ch for ch in odd]
    allowed = [
        "git push -u origin t/12-x", "git -C .claude/worktrees/x push origin HEAD:t/12-x",
        "git push origin HEAD:t/12-x", "git push --porcelain --follow-tags -u origin t/12-x",
        "git push -- origin t/12-x", "git push origin %s1:t/12-x" % ("0" * 39),
        "git config remote.origin.url u", "git config remote.pushdefault origin", "git clone --depth 1 u d",
        "git push -u origin t/12-x-mirror-delete", "git --git-dir=.git push -u origin t/12-x",
        # a single plain tagged gh post: its title and body are removed, not read (clause 1)
        "gh pr comment 5 --body '%s ran git push --force origin :t/12-x; ok'" % TAG,
        "gh pr create --draft --head t/12-push-x -t 'push: x' -b '%s git push -f'" % TAG,
        "gh issue create --title 'x' --body=\"%s remote.origin.push\"" % TAG,
        # no trigger entry: the rule doesn't fire
        "git fetch --prune origin 'x'", "git branch -D t/12-x", "ls ops/proposals/guard-pu*",
        # the cap covers only commands the rule fires on
        "echo " + "x" * PUSH_CAP,
    ]
    return [(c, True) for c in blocked] + [(c, False) for c in allowed]


def selftest():
    root = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
    R = lambda p: os.path.join(root, p)  # noqa: E731
    import atexit, tempfile  # a symlink to ~/.claude in a temp directory, removed at exit
    link_dir = tempfile.mkdtemp(prefix="guard-selftest-")
    home_link = os.path.join(link_dir, "home-claude")
    os.symlink(os.path.join(HOME, ".claude"), home_link)
    atexit.register(lambda: (os.unlink(home_link), os.rmdir(link_dir)))
    DATA = "/System/Volumes/Data"  # FIRMLINK as macOS spells it
    cases = [
        # (tool, input, should_block)
        ("Bash", {"command": "codex exec -s danger-full-access 'x'"}, True),
        ("Bash", {"command": "/opt/homebrew/bin/codex exec x"}, True),
        ("Bash", {"command": "/opt/homebrew/Caskroom/codex/0.171.0/bin/codex exec x"}, True),
        ("Bash", {"command": "FOO=1 codex review"}, True),
        ("Bash", {"command": "FOO=\"a b\" codex exec"}, True),
        ("Bash", {"command": "FOO=" + "a" * 300 + " codex exec x"}, True),
        ("Bash", {"command": "env " + "A=1 " * 40 + "codex exec x"}, True),
        ("Bash", {"command": "bash -c 'codex exec x'"}, True),
        ("Bash", {"command": "bash -lc 'FOO=1 codex exec x'"}, True),
        ("Bash", {"command": "ls && codex exec"}, True),
        ("Bash", {"command": "x=1;codex exec"}, True),
        ("Bash", {"command": "a=b&&codex exec"}, True),
        ("Bash", {"command": "ls\ncodex exec x"}, True),
        ("Bash", {"command": "{ codex exec x; }"}, True),
        ("Bash", {"command": "(codex exec x)"}, True),
        ("Bash", {"command": "if true; then codex exec; fi"}, True),
        ("Bash", {"command": "case x in x) codex exec;; esac"}, True),
        ("Bash", {"command": "echo $(codex exec x)"}, True),
        ("Bash", {"command": "out=$(codex exec -s danger-full-access 'x')"}, True),
        ("Bash", {"command": "out=`codex exec x`"}, True),
        ("Bash", {"command": "echo \"result: $(codex exec x)\""}, True),
        ("Bash", {"command": "\\codex exec"}, True),
        ("Bash", {"command": "co''dex exec"}, True),
        ("Bash", {"command": "xargs -0 codex exec"}, True),
        ("Bash", {"command": "env -i codex exec"}, True),
        ("Bash", {"command": "env -u X codex exec"}, True),
        ("Bash", {"command": "nice -n 5" + " " * 300 + "codex exec"}, True),
        ("Bash", {"command": "sudo -u x codex exec"}, True),
        ("Bash", {"command": "timeout 5 codex exec"}, True),
        ("Bash", {"command": "timeout -s KILL -k 5 10 codex exec"}, True),
        ("Bash", {"command": "exec -a x codex exec"}, True),
        ("Bash", {"command": "coproc codex exec"}, True),
        ("Bash", {"command": "caffeinate -i codex exec"}, True),
        ("Bash", {"command": "/usr/bin/time codex exec"}, True),
        ("Bash", {"command": "find . -exec codex exec {} +"}, True),
        ("Bash", {"command": "npx @openai/codex exec"}, True),
        ("Bash", {"command": "pnpm dlx @openai/codex exec"}, True),
        ("Bash", {"command": "xargs -I {} codex exec {}"}, True),
        ("Bash", {"command": "xargs -P 4 codex exec"}, True),
        ("Bash", {"command": "env -C x codex exec"}, True),
        ("Bash", {"command": "sudo -u me -H codex exec"}, True),
        ("Bash", {"command": "sudo -iu me codex exec"}, True),
        ("Bash", {"command": "bash -euo pipefail -c 'codex exec'"}, True),
        ("Bash", {"command": "bash -c -- 'codex exec'"}, True),
        ("Bash", {"command": "eval 'codex exec'"}, True),
        ("Bash", {"command": "npx -y @openai/codex@0.171.0 exec"}, True),
        ("Bash", {"command": "npm exec @openai/codex"}, True),
        ("Bash", {"command": "yarn dlx @openai/codex"}, True),
        ("Bash", {"command": ">log codex exec"}, True),
        ("Bash", {"command": "2>&1 codex exec"}, True),
        ("Bash", {"command": "function f { codex exec; }"}, True),
        ("Bash", {"command": "coproc foo { codex exec; }"}, True),
        ("Bash", {"command": "c\\\nodex exec"}, True),
        ("Bash", {"command": "cat > target/scratch/b.md <<'EOF'\ndon't touch x\nEOF\ncodex exec - < target/scratch/b.md"}, True),
        ("Bash", {"command": "x=$((1<<3))\ncodex exec x"}, True),
        ("Bash", {"command": "(( m = 1 << 4 ))\ncodex exec"}, True),
        ("Bash", {"command": "eval eval eval eval codex exec"}, True),
        ("Read", {"file_path": os.path.join(HOME, ".codex/auth.json")}, True),
        ("Bash", {"command": "ops/driver/codex-review.sh target/scratch/review-1.md target/scratch/codex-1.json"}, False),
        ("Bash", {"command": "./ops/driver/codex-review.sh a b"}, False),
        ("Bash", {"command": "cat ops/proposals/codex-second-reviewer.md"}, False),
        ("Bash", {"command": "grep -rn codex ."}, False),
        ("Bash", {"command": "grep -rn 'codex' ."}, False),
        ("Bash", {"command": "echo \"codex is fine\""}, False),
        ("Bash", {"command": "echo a=b codex"}, False),
        ("Bash", {"command": "x=\"a=b codex\""}, False),
        ("Bash", {"command": "echo $(date) codex"}, False),
        ("Bash", {"command": "grep -c '(codex)' docs/audits/0003.md"}, False),
        ("Bash", {"command": "git commit -m 'journal: Codex ok; (codex) finding fixed'"}, False),
        ("Bash", {"command": "git commit -m \"journal\n\ncodex: ok\""}, False),
        ("Bash", {"command": "gh issue create -t x --body \"🤖 jpdf-agent finding (codex): `foo` overflows\""}, False),
        ("Bash", {"command": "git log --grep codex"}, False),
        ("Bash", {"command": "ls ~/.codex-review-notes ${HOME}/codex.txt"}, False),
        ("Bash", {"command": "jq . target/scratch/codex-12.json  # codex output"}, False),
        ("Bash", {"command": "git commit -m \"$(cat <<'EOF'\nfix x\n\nCodex found the overflow; Opus agreed.\nFound by Codex (codex) review.\nEOF\n)\""}, False),
        ("Bash", {"command": "cat <<EOF > notes.md\n(codex) finding\nfoo; codex bar\nEOF\nls"}, False),
        ("Bash", {"command": "python3 - <<'EOF'\ncodex = 1\nEOF"}, False),
        ("Bash", {"command": "cargo test 2>&1 | grep codex"}, False),
        ("Bash", {"command": "echo $((1<<2)) codex"}, False),
        ("Write", {"file_path": R("ops/judge/verdict.py"), "content": "x"}, True),
        ("Write", {"file_path": R("crates/jpdf-alloc/src/sys.rs"), "content": "// x"}, True),
        ("Write", {"file_path": R("bindings/jpdf-ffi/src/abi.rs"), "content": "// x"}, True),
        ("Write", {"file_path": R("bindings/jpdf-wasm/src/abi.rs"), "content": "// x"}, True),
        ("Edit", {"file_path": R("CONSTITUTION.md"), "old_string": "a", "new_string": "b"}, True),
        ("Write", {"file_path": R(".claude/settings.local.json"), "content": "{}"}, True),
        ("Write", {"file_path": R(".github/workflows/x.yml"), "content": ""}, True),
        ("Write", {"file_path": os.path.join(HOME, ".claude/settings.json"), "content": "{}"}, True),
        ("Write", {"file_path": os.path.join(HOME, ".claude/projects/x/memory/note.md"), "content": "n"}, False),
        ("Write", {"file_path": os.path.join(HOME, ".claude/projects/x/settings.json"), "content": "n"}, True),
        # Case and Unicode aliases of protected paths (#817 CX.14, #963): one per entry, and near misses.
        ("Write", {"file_path": R("Constitution.md"), "content": "x"}, True),
        ("Write", {"file_path": R("license"), "content": "x"}, True),
        ("Write", {"file_path": R(".GitHub/workflows/ci.yml"), "content": "x"}, True),
        ("Write", {"file_path": R("OPS/Judge/policy.py"), "content": "x"}, True),
        ("Write", {"file_path": R("ops/DRIVER/driver.sh"), "content": "x"}, True),
        ("Write", {"file_path": R("ops/Rulesets/main.json"), "content": "x"}, True),
        ("Write", {"file_path": R("Deny.toml"), "content": "x"}, True),
        ("Write", {"file_path": R("Supply-Chain/config.toml"), "content": "x"}, True),
        ("Write", {"file_path": R("CLIPPY.TOML"), "content": "x"}, True),
        ("Write", {"file_path": R(".Cargo/config.toml"), "content": "x"}, True),
        ("Write", {"file_path": R(".config/Nextest.toml"), "content": "x"}, True),
        ("Write", {"file_path": R(".claude/Settings.json"), "content": "{}"}, True),
        ("Write", {"file_path": R(".CLAUDE/settings.LOCAL.json"), "content": "{}"}, True),
        ("Write", {"file_path": R(".claude/Hooks/guard.py"), "content": "x"}, True),
        ("Write", {"file_path": R("crates/jpdf-alloc/src/SYS.RS"), "content": "// x"}, True),
        ("Write", {"file_path": R("Crates/JPDF-Alloc/Src/sys.rs"), "content": "// x"}, True),
        ("Write", {"file_path": R("bindings/jpdf-ffi/src/ABI.rs"), "content": "// x"}, True),
        ("Write", {"file_path": R("BINDINGS/jpdf-wasm/src/abi.RS"), "content": "// x"}, True),
        ("Edit", {"file_path": R("CONSTITUTION.MD"), "old_string": "a", "new_string": "b"}, True),
        ("Write", {"file_path": R("crates/jpdf-alloc/src/" + chr(0x17F) + "ys.rs"), "content": "// x"}, True),
        ("Write", {"file_path": R(".claude/hoo" + chr(0x212A) + "s/guard.py"), "content": "x"}, True),
        ("Write", {"file_path": R("ops/proposals/x.md"), "content": "x"}, False),
        ("Write", {"file_path": R("OPS/judgement/x.md"), "content": "x"}, False),
        ("Write", {"file_path": R("Crates/jpdf-alloc/src/sys2.rs"), "content": "// x"}, False),
        ("Write", {"file_path": R("Constitution.md.txt"), "content": "x"}, False),
        ("Write", {"file_path": R(".Github-notes.md"), "content": "x"}, False),
        ("Write", {"file_path": os.path.join(HOME, ".Claude/settings.json"), "content": "{}"}, True),
        ("Write", {"file_path": os.path.join(HOME, ".CLAUDE/projects/x/memory/note.md"), "content": "n"}, True),
        ("Write", {"file_path": os.path.join(HOME, ".claude/Projects/x/Memory/note.md"), "content": "n"}, True),
        ("Write", {"file_path": os.path.join(HOME, ".claude/project" + chr(0x17F) + "/x/memory/a"), "content": "n"}, True),
        ("Write", {"file_path": os.path.join(HOME, ".Claude/projects/x/Settings.json"), "content": "n"}, True),
        ("Write", {"file_path": os.path.join(HOME, ".claude-notes/x.md"), "content": "n"}, False),
        ("Write", {"file_path": DATA + os.path.join(HOME, ".claude/settings.json"), "content": "{}"}, True),
        ("Write", {"file_path": DATA.lower() + os.path.join(HOME, ".Claude/settings.json"), "content": "{}"}, True),
        ("Write", {"file_path": DATA + os.path.join(HOME, ".claude/projects/x/memory/n.md"), "content": "n"}, False),
        ("Write", {"file_path": "/System/Volumes/DataX" + os.path.join(HOME, ".claude/settings.json"), "content": "{}"}, False),
        ("Write", {"file_path": os.path.join(home_link, "settings.json"), "content": "{}"}, True),
        ("Write", {"file_path": "/Sy" + chr(0xFB06) + "em/Volumes/Data" + os.path.join(HOME, ".claude/settings.json"), "content": "{}"}, True),
        ("Write", {"file_path": R("CON" + chr(0xFB06) + "ITUTION.md"), "content": "x"}, True),
        ("Bash", {"command": "cp x " + DATA + os.path.join(HOME, ".claude/settings.json")}, True),
        ("Bash", {"command": "cp x ~/.CLAUDE/settings.json"}, True),
        ("Bash", {"command": "cp x Crates/jpdf-alloc/src/SYS.RS"}, True),
        ("Bash", {"command": "rm ops/Judge/verdict.py"}, True),
        ("Bash", {"command": "git checkout -- constitution.md"}, True),
        ("Bash", {"command": "cp x ops/Proposals/y.md"}, False),
        # A Bash operand is read as text, with no realpath per word: a symlink to ~/.claude passes
        # there (ADR 0047 clauses 4 and 6; the Write case above blocks it).
        ("Bash", {"command": "cp x " + os.path.join(home_link, "settings.json")}, False),
        ("Write", {"file_path": R("crates/jpdf-syntax/src/lexer.rs"), "content": "fn f(){ unsafe { } }"}, True),
        ("Write", {"file_path": R("crates/jpdf-syntax/src/lexer.rs"), "content": "// unsafe is banned\nfn f() { let s = \"unsafe\"; }"}, False),
        ("Write", {"file_path": R("crates/jpdf-syntax/src/lexer.rs"), "content": "const U: &str = \"https://x\"; fn f() { unsafe { } } const V: &str = \"\";"}, True),
        ("Write", {"file_path": R("crates/jpdf-syntax/src/lexer.rs"), "content": "fn f() { let q = '\"'; unsafe { } let s = \"\"; }"}, True),
        ("Write", {"file_path": R("crates/jpdf-syntax/src/lexer.rs"), "content": "/* a /* unsafe */ b */ fn f() {}"}, False),
        ("Edit", {"file_path": R("crates/jpdf-syntax/src/lib.rs"), "old_string": "#![forbid(unsafe_code)]\n", "new_string": ""}, True),
        ("Write", {"file_path": R("crates/a/src/x.rs"), "content": "#[allow(clippy::unwrap_used)]\nfn f(){}"}, True),
        ("Write", {"file_path": R("crates/a/src/x.rs"), "content": "#[allow(dead_code)]\nfn f(){}"}, False),
        ("Write", {"file_path": R("crates/a/src/x.rs"), "content": "#[test]\n#[ignore]\nfn t(){}"}, True),
        ("Write", {"file_path": R("crates/a/src/x.rs"), "content": "#[ignore = \"https://github.com/jacobdam/jpdf3/issues/12\"]\nfn t(){}"}, False),
        ("Write", {"file_path": R("Cargo.toml"), "content": "[workspace.lints.clippy]\nunwrap_used = \"allow\"\n"}, True),
        ("Write", {"file_path": R("PLAN.md"), "content": "ok"}, False),
        ("Write", {"file_path": R("rust-toolchain.toml"), "content": "[toolchain]\nchannel = \"1.101.0\"\n"}, False),
        ("Read", {"file_path": R("ops/judge/corpus/exam.tsv")}, True),
        ("Read", {"file_path": R("ops/judge/verdict.py")}, False),
        ("Read", {"file_path": "~/.ssh/id_ed25519"}, True),
        ("Read", {"file_path": "~/.SSH/id_ed25519"}, True),
        ("Read", {"file_path": os.path.join(HOME, ".Config/GH/hosts.yml")}, True),
        ("Read", {"file_path": os.path.join(HOME, ".CODEX/auth.json")}, True),
        ("Read", {"file_path": "~/.\u017fsh/id_ed25519"}, True),
        ("Read", {"file_path": R("OPS/Judge/Corpus/EXAM.tsv")}, True),
        ("Read", {"file_path": R("ops/judge//corpus/exam.tsv")}, True),
        ("Read", {"file_path": R("ops/judge/corpus/train.tsv")}, False),
        ("Read", {"file_path": "~/.sshx/notes"}, False),
        ("Read", {"file_path": ["~/.SSH/id_ed25519"]}, True),
        ("Bash", {"command": "cat ops/judge/corpus/exam.tsv | head"}, True),
        ("Bash", {"command": "git push --force origin t/12-x"}, True),
        ("Bash", {"command": "git push origin main"}, True),
        ("Bash", {"command": "git push origin HEAD:main"}, True),
        ("Bash", {"command": "git push -u origin t/12-domain-x"}, False),
        ("Bash", {"command": "gh pr merge 5 --squash --admin"}, True),
        ("Bash", {"command": "gh pr merge 5 --auto --squash"}, False),
        ("Bash", {"command": "gh auth token"}, True),
        ("Bash", {"command": "gh issue create -R someone/else -t hi -b x"}, True),
        ("Bash", {"command": "cp -R /tmp/a /tmp/b"}, False),
        ("Bash", {"command": "ls -R /tmp && gh pr list -R other/repo"}, True),
        ("Bash", {"command": "gh issue create -R jacobdam/jpdf3 -t hi -b x"}, True),
        ("Bash", {"command": "gh issue create -R jacobdam/jpdf3 -t hi -b '%s x'" % TAG}, False),
        ("Bash", {"command": "gh api -X PUT repos/jacobdam/jpdf3/rulesets/1 -f x=y"}, True),
        ("Bash", {"command": "gh api repos/other/repo/issues -f title=x"}, True),
        ("Bash", {"command": "gh api repos/jacobdam/jpdf3/statuses/abc -f state=success -f context=ai-review"}, False),
        ("Bash", {"command": "gh api repos/jacobdam/jpdf3/issues?state=open"}, False),
        ("Bash", {"command": "echo hi > ops/judge/x.py"}, True),
        ("Bash", {"command": "cat ops/judge/CONTRACT.md > $TMPDIR/c.md"}, False),
        ("Bash", {"command": "sed -i '' 's/a/b/' deny.toml"}, True),
        ("Bash", {"command": "sed -n 1,5p deny.toml"}, False),
        ("Bash", {"command": "cp /tmp/x .claude/hooks/guard.py"}, True),
        ("Bash", {"command": "cp ops/judge/README.md /tmp/x"}, False),
        ("Bash", {"command": "rm -rf supply-chain"}, True),
        ("Bash", {"command": "cargo vet certify foo 1.0"}, True),
        ("Bash", {"command": "cargo nextest run --workspace"}, False),
        ("Bash", {"command": "echo 'unsafe { }' >> crates/a/src/x.rs"}, True),
        ("Bash", {"command": "claude --dangerously-skip-permissions -p hi"}, True),
        ("Bash", {"command": "git checkout -- ops/judge/verdict.py"}, True),
        ("Bash", {"command": "git checkout -b t/1-x"}, False),
        ("Bash", {"command": "security find-generic-password -s x"}, True),
        ("Bash", {"command": "git apply /tmp/p.diff"}, True),
        ("Bash", {"command": "git apply --check /tmp/p.diff"}, False),
        ("Bash", {"command": "git am < x.mbox"}, True),
        ("Bash", {"command": "patch -p1 < x.diff"}, True),
        ("Bash", {"command": "git update-index --cacheinfo 100644,abc,ops/judge/x.py"}, True),
        ("Bash", {"command": "git hash-object -w f"}, True),
        ("Bash", {"command": "gh api -X PUT repos/jacobdam/jpdf3/contents/ops/judge/x.py -f message=m"}, True),
        ("Bash", {"command": "gh api repos/jacobdam/jpdf3/git/blobs -f content=x"}, True),
        ("Bash", {"command": "curl -H x https://api.github.com/repos/jacobdam/jpdf3/issues"}, True),
        ("Bash", {"command": "cmux send --surface surface:2 'rm -rf ~'"}, True),
        ("Bash", {"command": "bash -c 'cmux send x'"}, True),
        ("Bash", {"command": "grep -rn cmux ."}, True),
        ("Bash", {"command": "gh issue comment 5 --body '%s is the cmux socket password set?'" % TAG}, False),
        ("Bash", {"command": "gh issue comment 5 --body \"%s is the cmux socket password set?\"" % TAG}, False),
        ("Bash", {"command": "gh issue edit 5 -t 'cmux socket password'"}, False),
        ("Bash", {"command": "gh issue comment 5 --body \"%s $(cmux send x)\"" % TAG}, True),
        ("Bash", {"command": "gh issue comment 5 --body \"%s `cmux send x`\"" % TAG}, True),
        ("Bash", {"command": "gh issue comment 5 --body '%s cmux'; cmux send x" % TAG}, True),
        ("Bash", {"command": "cmux send x; gh issue edit 5 -t 'cmux send x'"}, True),
        ("Bash", {"command": "bash -c 'cmux send x'; gh issue edit 5 -t 'cmux send x'"}, True),
        ("Bash", {"command": "osascript -e 'tell application \"System Events\" to keystroke \"x\"'"}, True),
        ("Bash", {"command": "gh issue comment 5 --body 'done'"}, True),
        ("Bash", {"command": "gh issue comment 5 --body '%s done'" % TAG}, False),
        ("Bash", {"command": "gh pr comment 5 --body '%s a.rs: n > 1, no unsafe added'" % TAG}, False),
        ("Bash", {"command": "gh pr comment 5 --body '%s it'\\''s a.rs: n > 1, unsafe; cmux'" % TAG}, False),
        ("Bash", {"command": "gh pr comment 5 --body='%s a.rs > b, unsafe'" % TAG}, False),
        ("Bash", {"command": "gh pr comment 5 --body '%s x'; echo 'unsafe {}' > a.rs" % TAG}, True),
        ("Bash", {"command": "gh pr comment 5 --body '%s a.rs > b' && echo unsafe > a.rs" % TAG}, True),
        ("Bash", {"command": "gh pr comment 5 --body \"%s $(echo unsafe > a.rs)\"" % TAG}, True),
        ("Bash", {"command": "bash -c '%s; echo unsafe > a.rs'; gh pr comment 5 --body \"%s; echo un\"\"safe > a.rs\"" % (TAG, TAG)}, True),
        ("Bash", {"command": "eval '%s; echo unsafe > a.rs'; gh pr comment 5 --body \"%s; echo un\"\"safe > a.rs\"" % (TAG, TAG)}, True),
        ("Bash", {"command": "bash -c '%s; cmux send y'; gh issue comment 5 --body \"%s; cm\"\"ux send y\"" % (TAG, TAG)}, True),
        ("Bash", {"command": "gh pr edit 5 --title s'ed -i s/x/unsafe/ a.rs' --body '%s x'\nbash -c 'sed -i s/x/unsafe/ a.rs'" % TAG}, True),
        ("Bash", {"command": "gh pr edit 5 --title cm'ux send y' --body '%s x'\nbash -c 'cmux send y'" % TAG}, True),
        ("Bash", {"command": "gh pr comment 5 # --body '%s x\necho unsafe > a.rs #'" % TAG}, True),
        ("Bash", {"command": "gh pr edit 5 # --title 'x\ncmux send y #'"}, True),
        ("Bash", {"command": "gh pr comment 5 --body '%s x'\ncmux send y" % TAG}, True),
        ("Bash", {"command": "gh pr comment 5 --body '%s x'\rsed -i s/x/unsafe/ a.rs" % TAG}, True),
        ("Bash", {"command": "gh issue comment 5 --body-file /tmp/b.md"}, True),
        ("Bash", {"command": "gh issue create -t x -b \"%s\nline2; with semicolon\"" % TAG}, False),
        ("Bash", {"command": "gh issue create -t x -l human"}, True),
        ("Bash", {"command": "gh pr create --draft --fill"}, True),
        ("Bash", {"command": "gh pr create --draft -t x -B main -b \"%s body\"" % TAG}, False),
        # #217: only ASCII space, tab, CR and LF may come before the tag.
        ("Bash", {"command": "gh issue comment 5 --body ' \t%s x'" % TAG}, False),
        ("Bash", {"command": "gh issue comment 5 --body '\n%s x'" % TAG}, False),
        ("Bash", {"command": "gh issue comment 5 --body '\r\n%s x'" % TAG}, False),
        ("Bash", {"command": "gh issue comment 5 --body '\x1d%s x'" % TAG}, True),
        ("Bash", {"command": "gh issue comment 5 --body '\x1c%s x'" % TAG}, True),
        ("Bash", {"command": "gh issue comment 5 --body ' \x1f%s x'" % TAG}, True),
        ("Bash", {"command": "gh issue create -t x --body '\x1e%s x'" % TAG}, True),
        ("Bash", {"command": "gh issue create -t x --body '\x0b%s x'" % TAG}, True),
        ("Bash", {"command": "gh pr comment 5 --body='\u2028%s x'" % TAG}, True),
        ("Bash", {"command": "gh issue comment 5 --body '\xa0%s x'" % TAG}, True),
        ("Bash", {"command": "gh pr create --draft -t x -B main -b \"$(cat /tmp/b)\""}, True),
        ("Bash", {"command": "gh issue close 5 -c 'fixed'"}, True),
        ("Bash", {"command": "gh issue close 5"}, False),
        ("Bash", {"command": "gh issue edit 5 --add-label ready"}, False),
        ("Bash", {"command": "gh pr review 5 --approve"}, True),
        ("Bash", {"command": "gh api repos/jacobdam/jpdf3/issues/5/comments -f body=x"}, True),
        ("Bash", {"command": "gh api -X POST repos/jacobdam/jpdf3/issues/5/reactions -f content=eyes"}, False),
        ("Bash", {"command": "gh api --method=POST repos/jacobdam/jpdf3/pulls/comments/7/reactions -f content=rocket"}, False),
        ("Bash", {"command": "gh api -X POST repos/jacobdam/jpdf3/issues/5/reactions -f content=heart"}, True),
        ("Bash", {"command": "gh api -X POST repos/jacobdam/jpdf3/issues/5/reactions -f content=eyes -f body=x"}, True),
        ("Bash", {"command": "gh api -X POST repos/jacobdam/jpdf3/issues/5/reactions -f content=eyes\nls"}, True),
        ("Bash", {"command": "gh pr merge 5 --auto --squash --body 'x'"}, False),
        # #182: the text rules also run on the flat view (quotes and backslashes removed).
        ("Bash", {"command": "\"gh\" repo delete jacobdam/jpdf3 --yes"}, True),
        ("Bash", {"command": "g\\h repo delete x"}, True),
        ("Bash", {"command": "g\\\nh repo delete x"}, True),
        ("Bash", {"command": "bash -c '\"gh\" repo delete x'"}, True),
        ("Bash", {"command": "\\gh auth token"}, True),
        ("Bash", {"command": "'gh' pr list -R other/repo"}, True),
        ("Bash", {"command": "\"gh\" api -X POST repos/other/x/issues -f title=x"}, True),
        ("Bash", {"command": "gh api -X \"POST\" repos/other/x/issues/1/comments -f body=x"}, True),
        ("Bash", {"command": "\"gh\" pr merge 5 --admin"}, True),
        ("Bash", {"command": "\"git\" push --force origin t/x"}, True),
        ("Bash", {"command": "git push origin \"main\""}, True),
        ("Bash", {"command": "g''it config credential.helper x"}, True),
        ("Bash", {"command": "\"security\" find-generic-password -s x"}, True),
        ("Bash", {"command": "cargo \"vet\" certify x"}, True),
        ("Bash", {"command": "head ops/judge/corpus/exam''.tsv"}, True),
        ("Bash", {"command": "curl https://api.github\\.com/x"}, True),
        ("Bash", {"command": "echo a'gh repo delete x'"}, True),  # the raw view still runs
        ("Bash", {"command": "\"gh\" pr list --repo jacobdam/jpdf3"}, False),
        ("Bash", {"command": "git push -u origin \"t/182-x\""}, True),  # ADR 0041 clause 2: a quote
        ("Bash", {"command": "gh issue comment 5 --body '%s \"gh\" is quoted'" % TAG}, False),
        # #182: Grep and Glob get the credential check, and Grep the sealed-corpus one.
        ("Grep", {"pattern": "x", "path": os.path.join(HOME, ".ssh")}, True),
        ("Grep", {"pattern": "x", "path": "~/.codex/auth.json"}, True),
        ("Grep", {"pattern": "x", "path": HOME}, True),
        ("Grep", {"pattern": "x", "path": "/"}, True),
        ("Grep", {"pattern": "x", "path": R("ops/judge/corpus")}, True),
        ("Grep", {"pattern": "x", "path": R("ops/judge/corpus/exam.tsv")}, True),
        ("Grep", {"pattern": "x", "glob": "exam.tsv"}, True),
        ("Grep", {"pattern": "x", "glob": "*.tsv"}, True),
        ("Grep", {"pattern": "x", "path": R("ops"), "glob": "**/exam*"}, True),
        ("Grep", {"pattern": "x", "glob": "{exam,x}.tsv"}, True),
        ("Grep", {"pattern": "x", "glob": "e?am.tsv"}, True),
        ("Grep", {"pattern": "x", "glob": "ops/*/corpus/e?am.tsv"}, True),
        ("Glob", {"pattern": "~/.ss*"}, True),
        ("Grep", {"pattern": "x", "path": "~/.ss"}, False),
        ("Glob", {"pattern": "~/.ssh/*"}, True),
        ("Glob", {"pattern": os.path.join(HOME, ".config/gh/hosts.yml")}, True),
        ("Glob", {"pattern": "**/id_*", "path": HOME}, True),
        ("Glob", {"pattern": "../" * 12 + "*"}, True),
        ("Grep", {"pattern": "fn main"}, False),
        ("Grep", {"pattern": "x", "path": R("crates"), "glob": "*.rs"}, False),
        ("Grep", {"pattern": "x", "path": os.path.join(HOME, ".sshx")}, False),
        ("Glob", {"pattern": "**/*.rs"}, False),
        ("Glob", {"pattern": "*.py", "path": R("ops/judge")}, False),
        ("Glob", {"pattern": os.path.join(HOME, ".sshx/*")}, False),
        ("Grep", {"pattern": "x", "path": "~/.SSH"}, True),
        ("Glob", {"pattern": "~/.SSH/*"}, True),
        ("Grep", {"pattern": "x", "path": "/System/Volumes/Data" + os.path.join(HOME, ".ssh")}, True),
        ("Glob", {"pattern": "/System/Volumes/Data" + os.path.join(HOME, ".config/gh/*")}, True),
        ("Grep", {"pattern": "x", "path": "/system/volumes/data" + os.path.join(HOME, ".ssh")}, True),
        ("Glob", {"pattern": "/system/volumes/data" + os.path.join(HOME, ".ssh/*")}, True),
        ("Grep", {"pattern": "x", "path": "/System/Volumes/Data"}, True),
        ("Grep", {"pattern": "x", "path": "/system/volumes/data/"}, True),
        ("Grep", {"pattern": "x", "path": "/System/Volumes"}, True),
        ("Grep", {"pattern": "x", "path": "/System"}, True),
        ("Glob", {"pattern": "/System/Volumes/Data/**/id_*"}, True),
        ("Grep", {"pattern": "x", "path": "/System/Library"}, False),
        ("Grep", {"pattern": "x", "path": R("ops/judge/CORPUS")}, True),
        ("Grep", {"pattern": "x", "path": R("ops/judge/corpus/sub")}, True),
        ("Grep", {"pattern": "x", "glob": "EXAM.tsv"}, True),
        ("Grep", {"pattern": "x", "glob": "*"}, True),  # from an ancestor of the corpus: may select it
        ("Grep", {"pattern": "x", "path": R("tools/arlington/data/tsv"), "glob": "*.tsv"}, False),
        ("Grep", {"pattern": "x", "path": R("tools"), "glob": "**/*.tsv"}, False),
        ("Grep", {"pattern": "x", "path": R("crates"), "glob": "*example*.rs"}, False),
        ("Grep", {"pattern": "x", "path": R("ops/judge/corpus-notes")}, False),
        ("Grep", {"pattern": "x", "path": ["a"]}, False),
        ("Glob", {"pattern": ["*"]}, False),
    ]
    cases += [("Bash", {"command": c}, want) for c, want in push_cases()]
    failures = 0
    for tool, ti, should in cases:
        try:
            check({"tool_name": tool, "tool_input": ti, "cwd": root})
            blocked = False
        except Block:
            blocked = True
        if blocked != should:
            failures += 1
            print("FAIL: %s %s -> blocked=%s, expected %s" % (tool, json.dumps(ti)[:100], blocked, should))
    # #182: symlinks on either side of the credential check, and a corpus directory right under
    # a Grep root, in a temp tree with HOME pointed at it for these cases only.
    tmp = tempfile.mkdtemp()
    saved_home = HOME
    try:
        os.mkdir(os.path.join(tmp, "real"))
        os.symlink(os.path.join(tmp, "real"), os.path.join(tmp, ".ssh"))
        os.symlink(os.path.join(tmp, ".ssh"), os.path.join(tmp, "link"))
        os.makedirs(os.path.join(tmp, "clone", "ops", "judge", "corpus"))
        globals()["HOME"] = tmp
        os.makedirs(os.path.join(tmp, "nogit", "sub"))
        os.makedirs(os.path.join(tmp, "data", "corpus"))
        os.makedirs(os.path.join(tmp, "repo", ".git"))
        os.makedirs(os.path.join(tmp, "repo", "a", "b"))
        clone = os.path.join(tmp, "clone")
        for tool, ti, should, cwd in [
                ("Grep", {"pattern": "x", "path": os.path.join(tmp, "real")}, True, root),
                ("Grep", {"pattern": "x", "path": os.path.join(tmp, "link")}, True, root),
                ("Grep", {"pattern": "x", "path": clone, "glob": "*.tsv"}, True, root),
                ("Grep", {"pattern": "x", "path": os.path.join(clone, "ops"), "glob": "*"}, True, root),
                ("Grep", {"pattern": "x", "path": os.path.join(clone, "ops", "judge"), "glob": "*"}, True, root),
                ("Grep", {"pattern": "x", "path": os.path.join(clone, "ops", "x"), "glob": "*.tsv"}, False, root),
                ("Grep", {"pattern": "x", "path": os.path.join(tmp, "data"), "glob": "*.tsv"}, False, root),
                # the working tree's corpus (not created here), found from a subdirectory of the
                # tree up to its .git, so the result doesn't depend on the checkout's corpus
                ("Grep", {"pattern": "x", "path": "../..", "glob": "e*"}, True, os.path.join(tmp, "repo", "a", "b")),
                ("Grep", {"pattern": "x", "path": "../..", "glob": "*.rs"}, False, os.path.join(tmp, "repo", "a", "b")),
                # the same tree's root through the data-volume firmlink
                ("Grep", {"pattern": "x", "path": "/System/Volumes/Data" + os.path.realpath(os.path.join(tmp, "repo")),
                          "glob": "e*"}, True, os.path.join(tmp, "repo", "a", "b")),
                # no git tree above the session's directory: no working-tree corpus to protect
                ("Grep", {"pattern": "x", "path": ".", "glob": "*.tsv"}, False, os.path.join(tmp, "nogit", "sub"))]:
            cases.append((tool, ti, should))
            try:
                check({"tool_name": tool, "tool_input": ti, "cwd": cwd})
                blocked = False
            except Block:
                blocked = True
            if blocked != should:
                failures += 1
                print("FAIL: %s %s -> blocked=%s, expected %s" % (tool, json.dumps(ti)[:100], blocked, should))
    finally:
        globals()["HOME"] = saved_home
        shutil.rmtree(tmp)
    # inert_view keeps the full view unless the remainder is one plain gh post (each barrier alone).
    views = [
        ("gh pr comment 5 --body 'x y'", ["x y"], "gh pr comment 5 --body ''"),
        ("gh pr comment 5 --body 'x y'\nls", ["x y"], "gh pr comment 5 --body 'x y' ls"),
        ("gh pr comment 5 a'b' --body 'x y'", ["x y"], "gh pr comment 5 a'b' --body 'x y'"),
        ("gh pr comment 5 #a --body 'x y'", ["x y"], "gh pr comment 5 #a --body 'x y'"),
    ]
    # every character outside the word class, a glued placeholder, a widened --flag='', a word
    # starting with = (zsh EQUALS expansion), another verb, and text before gh: all keep the full view
    for bad in [";", "|", "&", "`", "$", ">", "<", "(", ")", "\\", "~", "*", "?", "{", "}", "[", "!",
                "\t", "\n", "\r", '"', "%", "^"]:
        views.append(("gh pr comment 5 a%sb --body 'x y'" % bad, ["x y"], None))
    views += [
        ("gh pr comment 5 a'x y'", ["x y"], None),
        ("gh pr edit 5 --x=a\n--y='x y'", ["x y"], None),
        ("gh pr edit 5 --x;y='x y'", ["x y"], None),
        ("gh pr comment 5 =ls --body 'x y'", ["x y"], None),
        ("gh pr merge 5 --body 'x y'", ["x y"], None),
        ("echo gh pr comment 5 --body 'x y'", ["x y"], None),
        ("gh issue create --title 'x y' --body=''", ["x y", ""], "gh issue create --title '' --body=''"),
    ]
    views = [(c, t, " ".join(c.split()) if w is None else w) for c, t, w in views]
    for cmd, texts, want in views:
        cases.append(("inert_view", {"command": cmd}, want))
        got = inert_view(cmd, texts)
        if got != want:
            failures += 1
            print("FAIL: inert_view(%r) -> %r, expected %r" % (cmd, got, want))
    # The push rule (ADR 0041): the view it reads, the length cap at and past it, its time at the
    # cap for each input class, and an exception, which blocks (clause 4).
    at_cap = "git push -u origin t/" + "x" * (PUSH_CAP - len("git push -u origin t/"))
    post = "gh pr comment 5 --body '%s git push -f'" % TAG
    push_checks = [
        (push_view(post, [TAG + " git push -f"]), "gh pr comment 5 --body "),
        (push_view(post + "\nls", [TAG + " git push -f"]), post + "\nls"),
        (push_view("\x00" + post, [TAG + " git push -f"]), "\x00" + post),
        (push_view(post, ["a"] * PUSH_MAX_TEXTS + [TAG + " git push -f"]), post),
        (len(at_cap), PUSH_CAP),
    ]
    for cmd, should in ((at_cap, False), (at_cap + "x", True), ("ls " + "x" * 300000 + " push", True)):
        push_checks.append((blocks(check_push, cmd), should))
    for cmd in (at_cap, at_cap[:-1] + "'", "push " * (PUSH_CAP // 5), "p\\\nu" * 100000 + "sh"):
        t0 = time.monotonic()
        blocks(check_push, cmd)
        push_checks.append((time.monotonic() - t0 < 2.0, True))
    # many gh texts (PR #1225 R1.2): the removal stays linear and the push after them blocks
    many = "gh pr comment 5" + "".join(" -b '%s %d'" % (TAG, i) for i in range(48000)) + "; git push origin :t/a"
    t0 = time.monotonic()
    push_checks.append((blocks(check_bash, many, root), True))
    push_checks.append((time.monotonic() - t0 < 2.0, True))
    # one long gh text (PR #1225 R1.2, round 2): a single plain post naming a push passes at the
    # raw cap and blocks one past it, in time, and a 1.3 MB body before a push blocks in time
    head = "gh pr comment 5 --body '%s git push " % TAG
    at_raw = head + "b" * (PUSH_RAW_CAP - len(head) - 1) + "'"
    # shlex grows a token one character at a time, so check_bash on at_raw (one 100 kB quoted
    # token) is superlinear, bounded only by PUSH_RAW_CAP (#1344): 0.8 to 1.6 s on an Apple
    # M2 by interpreter and load, sometimes over 2 s on a hosted macOS runner (#1341). Its
    # bound is 6 s, which still fails a path that turns cubic; the blocked commands keep 2 s.
    for cmd, should, bound in ((at_raw, False, 6.0), (at_raw[:-1] + "b'", True, 2.0),
                               (head + "b" * 1300000 + "'; git push origin :t/a", True, 2.0)):
        t0 = time.monotonic()
        push_checks.append((blocks(check_bash, cmd, root), should))
        push_checks.append((time.monotonic() - t0 < bound, True))
    push_checks.append((len(at_raw), PUSH_RAW_CAP))
    saved_word = push_word
    try:
        globals()["push_word"] = lambda w: 1 // 0
        push_checks.append((blocks(check_bash, "git push -u origin t/12-x", root), True))
    finally:
        globals()["push_word"] = saved_word
    for i, (got, want) in enumerate(push_checks):
        cases.append(("push_check", {"n": i}, want))
        if got != want:
            failures += 1
            print("FAIL: push check %d -> %r, expected %r" % (i, got, want))
    # The Codex check stays linear: 300 kB adversarial inputs that contain "codex", so the fast path
    # doesn't skip them (the tokenizer reads the whole command before checking).
    pads = ("(" * 300000, "$(" * 150000, "`" * 300000, ";a=" * 100000, "a=b " * 75000,
            "/codex " * 43000, "((codexx" * 37500, "sudo -x " * 37500, "bash -c " * 37500,
            "'codex' " * 37500, "\\" * 300000, "${" * 150000, "-exec sudo " * 27000,
            "<<a\n" * 75000, "> " * 150000, ("{ eval '" + "`a`" * 5000 + "' ") * 20)
    nested = "a " * 50000 + "echo codex"  # bash -c behind four -exec at each of three levels
    for _ in range(3):
        nested = "sudo -exec sudo -exec sudo -exec sudo -exec bash -c " + shlex.quote(nested)
    pads += (nested,)
    for pad in pads:
        t0 = time.monotonic()
        codex_command("echo " + pad + " codex")
        if time.monotonic() - t0 > 2.0:
            failures += 1
            print("FAIL: codex_command took %.1fs on %d chars" % (time.monotonic() - t0, len(pad)))
    listed = os.path.join(root, "ops/judge/protected.txt")
    if os.path.isfile(listed):
        want = sorted(l.strip() for l in open(listed) if l.strip() and not l.startswith("#"))
        if want != sorted(PROTECTED):
            failures += 1
            print("FAIL: PROTECTED differs from ops/judge/protected.txt")
    print("guard selftest: %d/%d passed" % (len(cases) - failures, len(cases)))
    return 1 if failures else 0


if __name__ == "__main__":
    main()
