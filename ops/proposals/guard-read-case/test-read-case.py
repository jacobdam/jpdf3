#!/usr/bin/env python3
"""Tests for ops/proposals/guard-read-case.md (#1100): the guard's Read rules compare folded
spellings, so a case alias of a credential directory or of the sealed exam manifest is blocked
as the exact spelling is, and the near misses stay allowed.

usage: test-read-case.py PATH   (or cargo xtask protected-tests)

PATH is the guard under test: .claude/hooks/guard.py or a copy of it. The test copies it into a
fresh tree (a `.git` directory and `.claude/hooks/guard.py`, under $SCRATCH when set, else the
system temp directory), then runs it the way the PreToolUse hook does: `python3 -I guard.py`
with a Read event as JSON on stdin and JPDF_OWNER removed from the environment, so exit 0 is
allow and 2 is block. Every case must give its expected code; any other code (1: the guard
crashed, which fails open) is a failure. Then it runs the copy's own `--selftest` in that tree.
The guard never opens the file a Read event names, so no case reads a credential or the corpus.

Run against main's guard (17e734b), every block case that changes a letter's case, uses the long
s or doubles a slash fails, and the rest pass; with the proposal applied, all pass.
Python 3.9 compatible (the macOS system python runs the guard). Exit 0 = all pass.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile

HOME = os.path.expanduser("~")
LONG_S = chr(0x17F)  # casefolds to "s"

# Each credential directory of the guard's SECRET_READ, as written there, with a file inside.
SECRETS = ((".ssh", "id_ed25519"), (".config/gh", "hosts.yml"), (".codex", "auth.json"))


def spellings(d):
    """Case aliases of a directory spelling: all upper, the second character of each segment
    upper, the last letter upper, and the long s for each s."""
    out = [d.upper(), "/".join(s[:1] + s[1:2].upper() + s[2:] for s in d.split("/")),
           d[:-1] + d[-1].upper()]
    if "s" in d:
        out.append(d.replace("s", LONG_S))
    return out


def secret_cases():
    block, allow = [], []
    for d, f in SECRETS:
        for alias in [d] + spellings(d):
            block.append(("~/%s/%s" % (alias, f)))
            block.append(os.path.join(HOME, alias, f))
            block.append(os.path.join(HOME, "x", "..", alias, f.upper()))
        # the directory itself, folded
        block.append(os.path.join(HOME, d.upper()))
        # near misses: a longer name, a sibling, a parent
        allow.append(os.path.join(HOME, d + "x", f))
        allow.append(os.path.join(HOME, d.upper() + "-notes", f))
        allow.append(os.path.join(HOME, os.path.dirname(d) or ".", "notes.txt"))
    return block, allow


EXAM = "ops/judge/corpus/exam.tsv"


def exam_cases(root):
    block, allow = [], []
    segs = EXAM.split("/")
    variants = [EXAM, EXAM.upper(), "OPS/Judge/Corpus/Exam.TSV", "ops/judge/corpus/EXAM.tsv",
                "ops/judge/corpus/exam.TSV", "ops/judge//corpus/exam.tsv", "ops/judge//corpus/EXAM.tsv",
                "ops/judge/./Corpus/exam.tsv", "ops/x/../judge/corpus/Exam.tsv"]
    # each segment alone in upper case
    for i in range(len(segs)):
        variants.append("/".join(s.upper() if j == i else s for j, s in enumerate(segs)))
    for v in variants:
        block.append(os.path.join(root, v))
        block.append(v)
    block.append(os.path.join(root, "other", "checkout", "OPS", "judge", "corpus", "exam.tsv"))
    # main blocks this on the raw spelling alone (normalized, it is ops/judge/x/...): the change
    # keeps the raw check, folded, so it never allows what main blocks or a case alias of it
    block.append("ops/judge/corpus/../x/exam.tsv")
    block.append(os.path.join(root, "ops/judge/corpus/../x/exam.tsv"))
    block.append("OPS/judge/corpus/../x/EXAM.tsv")
    for v in ("ops/judge/corpus/train.tsv", "ops/judge/corpus/README.md", "ops/judge/verdict.py",
              "ops/judge/corpus/exam.tsv.md", "docs/EXAM.tsv", "ops/judge/exam.tsv", "crates/x/EXAMPLE.rs"):
        allow.append(os.path.join(root, v))
    return block, allow


def make_tree(src):
    base = os.environ.get("SCRATCH") or None
    root = tempfile.mkdtemp(prefix="guard-read-case.", dir=base)
    os.mkdir(os.path.join(root, ".git"))
    hooks = os.path.join(root, ".claude", "hooks")
    os.makedirs(hooks)
    dst = os.path.join(hooks, "guard.py")
    shutil.copyfile(src, dst)
    return root, dst


def cwd_cases(root):
    """Relative paths resolved against the event's cwd: (file_path, cwd, expected exit)."""
    ops = os.path.join(root, "ops")
    return [("judge/corpus/EXAM.tsv", ops, 2), ("judge/corpus/exam.tsv", ops, 2),
            ("../ops/judge/corpus/exam.tsv", os.path.join(root, "crates"), 2),
            ("../.SSH/id_ed25519", os.path.join(HOME, "x"), 2),
            ("judge/corpus/train.tsv", ops, 0), ("judge/verdict.py", ops, 0)]


# A non-string file_path is read as its str(): a list holding a credential spelling blocks, and
# a number or null names nothing (on main, each crashes the guard, which fails open).
ODD = [(["~/.SSH/id_ed25519"], 2), ([os.path.join(HOME, ".codex", "auth.json")], 2),
       (5, 0), (None, 0)]


def run_guard(guard, root, file_path, cwd=None):
    env = dict(os.environ)
    env.pop("JPDF_OWNER", None)  # the owner override allows everything
    event = {"tool_name": "Read", "tool_input": {"file_path": file_path}, "cwd": cwd or root}
    p = subprocess.run([sys.executable, "-I", guard], input=json.dumps(event).encode(),
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=root, env=env, timeout=60)
    return p.returncode, p.stderr.decode(errors="replace").strip()


def main():
    if len(sys.argv) != 2 or not os.path.isfile(sys.argv[1]):
        print(__doc__.strip().splitlines()[4], file=sys.stderr)
        return 2
    root, guard = make_tree(sys.argv[1])
    ok = bad = 0
    try:
        sb, sa = secret_cases()
        eb, ea = exam_cases(root)
        cases = ([("block", p, None, 2) for p in sb + eb] + [("allow", p, None, 0) for p in sa + ea]
                 + [("cwd", p, c, w) for p, c, w in cwd_cases(root)]
                 + [("odd", p, None, w) for p, w in ODD])
        for kind, path, cwd, want in cases:
            got, err = run_guard(guard, root, path, cwd)
            if got == want:
                ok += 1
            else:
                bad += 1
                print("FAIL %s: %s (cwd %s) -> exit %d, expected %d %s"
                      % (kind, ascii(path), cwd, got, want, err[:200]))
        env = dict(os.environ)
        env.pop("JPDF_OWNER", None)
        p = subprocess.run([sys.executable, "-I", guard, "--selftest"], stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, cwd=root, env=env, timeout=600)
        if p.returncode == 0:
            ok += 1
        else:
            bad += 1
            print("FAIL guard --selftest:\n" + p.stdout.decode(errors="replace")[-2000:])
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("guard-read-case: %d passed, %d failed" % (ok, bad))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
