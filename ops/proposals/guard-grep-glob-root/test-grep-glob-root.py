#!/usr/bin/env python3
"""Tests for ops/proposals/guard-grep-glob-root.md (#1208): the guard reads a Grep `glob` the way
Claude Code passes it and ripgrep reads it, so a glob that can select the sealed manifest is
blocked from any root that holds a corpus, the checkout's parent and higher included.

usage: test-grep-glob-root.py PATH   (or cargo xtask protected-tests)

PATH is the guard under test: .claude/hooks/guard.py or a copy of it. The test builds a fresh
tree (under $SCRATCH when set, else the system temp directory): `w/repo` with a `.git`
directory, an empty `ops/judge/corpus` and the guard at `.claude/hooks/guard.py`, and a
worktree `w/repo/.claude/worktrees/x` with a `.git` file. It runs the guard the way the
PreToolUse hook does: `python3 -I guard.py` with a Grep event as JSON on stdin and JPDF_OWNER
removed from the environment, so exit 0 is allow and 2 is block. Every case must give its
expected code; any other code (1: the guard crashed, which fails open) is a failure. Timing
cases must also finish within TIME_LIMIT seconds. Then it runs the copy's own `--selftest` in
that tree. The guard never runs ripgrep, so no case reads a file.

Run against main's guard (7156b14), the block cases that need a glob read by component, by word
or by brace fail, and the rest pass; with the proposal applied, all pass.
Python 3.9 compatible (the macOS system python runs the guard). Exit 0 = all pass.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import time

TIME_LIMIT = 5.0
N = "e?am.tsv"  # the manifest's name, spelled so no case names it outright
SEALED = "ops/judge/corpus/" + N

# (glob, cwd key, path, expected exit). cwd keys: "repo" (the checkout), "wt" (its worktree).
# path is relative to the cwd.
BLOCK = [
    # #1208's two globs: a root above the checkout, the glob naming the checkout's directory
    ("repo/" + SEALED, "repo", ".."),
    ("*/" + SEALED, "repo", ".."),
    ("/repo/" + SEALED, "repo", ".."),
    ("w/repo/" + SEALED, "repo", "../.."),
    ("*/*/" + SEALED, "repo", "../.."),
    ("**/corpus/" + N, "repo", "../.."),
    ("**/" + SEALED, "repo", "../.."),
    ("repo/**", "repo", ".."),
    ("repo/ops/**/" + N, "repo", ".."),
    ("repo/*/*/*/*", "repo", ".."),
    ("Repo/OPS/Judge/Corpus/E?AM.TSV", "repo", ".."),
    # a worktree session: the root above the main checkout reaches the worktree's corpus
    ("repo/" + SEALED, "wt", "../../../.."),
    ("*/" + SEALED, "wt", "../../../.."),
    # Claude Code's split: whitespace (JavaScript's \s) and commas
    ("*.md," + N, "repo", "."),
    ("*.md " + N, "repo", "."),
    ("*.md\t" + N, "repo", "."),
    ("*.md\u3000" + N, "repo", "."),
    ("*.md\ufeff" + N, "repo", "."),
    ("*.md\u2028" + N, "repo", "."),
    ("*.md\x1c" + N, "repo", "."),  # Python's whitespace: split too, which only blocks more
    ("{*.md,*.rs}," + N, "repo", "."),
    ("*.md {x,e?am}.tsv", "repo", "."),
    # ripgrep's reading: braces, escapes, classes, an anchoring slash, a slash in braces
    ("{x,e?am}.tsv", "repo", "."),
    ("{*.md," + N + "}", "repo", "."),
    ("{a,{b,e?am}}.tsv", "repo", "."),
    ("{ops/judge,x}/corpus/" + N, "repo", "."),
    ("e\\xam.tsv", "repo", "."),
    ("\\e\\x\\a\\m.tsv", "repo", "."),
    ("[^x]xam.tsv", "repo", "."),
    ("[!x]xam.tsv", "repo", "."),
    ("[e]xam.tsv", "repo", "."),
    ("[]e]xam.tsv", "repo", "."),
    ("[\\e]xam.tsv", "repo", "."),
    ("ops/judge/corpus/[/e]xam.tsv", "repo", "."),
    ("[z-a]xam.tsv", "repo", "."),
    # past main's whole-glob fnmatch: classes after a directory the root is above
    ("repo/ops/judge/corpus/[/e]xam.tsv", "repo", ".."),
    ("repo/ops/judge/corpus/[]/e]xam.tsv", "repo", ".."),
    ("repo/ops/judge/corpus/[\\e]xam.tsv", "repo", ".."),
    # an empty or `.` component is read as nothing, which only blocks more
    ("/" + SEALED, "repo", "."),
    ("/" + N, "repo", "."),
    ("./" + N, "repo", "."),
    ("./" + SEALED, "repo", "."),
    ("ops//judge/corpus/" + N, "repo", "."),
    ("corpus/*", "repo", "."),
    ("**/corpus/*", "repo", "."),
    ("ops/judge/corpus/**", "repo", "."),
    ("ops/judge/corpus/*", "repo", "."),
    ("ops/*/corpus/e*", "repo", "."),
    # only exclusions (every word Claude Code passes starts with !): ripgrep then selects
    # every file none excludes
    ("!*.rs", "repo", "."),
    ("!*.rs !x", "repo", ".."),
    ("!*.rs,!x", "repo", "."),
    ("!*.rs\u3000!x", "repo", "."),
    ("!{a,b}", "repo", "."),
    ("!*.rs\x1cx", "repo", "."),  # U+001C is not JavaScript whitespace: one word, negated
    # the bounds: past them the glob is blocked unread
    ("x" * 1025, "repo", "."),
    ("{a}" * 17 + ".rs", "repo", "."),
    ("{a,b,c,d,e,f,g,h,i}{a,b,c,d,e,f,g,h}.rs", "repo", "."),
]
ALLOW = [
    ("*.{rs,toml}", "repo", "."),
    ("crates/**/*.rs", "repo", "."),
    ("docs/*", "repo", "."),
    ("*.md,*.rs", "repo", "."),
    ("*.md *.toml", "repo", "."),
    ("{x,y}.tsv", "repo", "."),
    ("!*.rs *.md", "repo", "."),
    ("!a,b", "repo", "."),
    ("x\x1c!*.rs", "repo", "."),  # U+001C is not JavaScript whitespace: one positive word
    # ([^e]xam.tsv stays blocked: main's fnmatch reads [^e] as the class of ^ and e)
    ("[!e]xam.tsv", "repo", "."),
    ("e\\{xam.tsv", "repo", "."),
    ("ops/judge/x/" + N, "repo", "."),
    ("ops/judge/corpus", "repo", "."),
    ("ops/judge/corpus/", "repo", "."),
    ("**/corpus", "repo", "."),
    ("**/*.md", "repo", "."),
    ("repo/docs/*.tsv", "repo", ".."),
    ("repo/ops/judge/corpus2/" + N, "repo", ".."),
    ("repo/x/judge/corpus/" + N, "repo", ".."),
    ("*/*/ops/judge/corpus/" + N + ".md", "repo", "../.."),
    # the bounds: at them the glob is read
    ("x" * 1024, "repo", "."),
    ("{a}" * 16 + ".rs", "repo", "."),
    ("{a,b,c,d,e,f,g,h}{a,b,c,d,e,f,g,h}.rs", "repo", "."),
    # a root that holds no corpus (and the session's tree is outside it): not read, as on main
    (N, "repo", "../other"),
]
# The hook fails open on a timeout: each of these must be decided within TIME_LIMIT.
TIMING = [
    ("{a," * 33000, 2),
    ("{a}" * 16 + "," * 970, 0),
    ("{a,b,c,d,e,f,g,h}" * 2 + "{a}" * 14 + "/" * 940, 0),
    ("[" * 1024, 0),
    ("\\" * 1024, 0),
    ("a " * 512, 0),
    # runs of `*` in a component compared with a name (R1.1 of PR #1437: one `.*` per star
    # backtracked exponentially); past fnmatch by the leading `x/`
    ("x/ops/judge/" + "*" * 200 + "corpus/" + N, 2),
    ("x/ops/judge/" + "*?" * 100 + "/" + N, 0),
    ("/".join(["*c*o*r*p*u*s*"] * 70), 0),
    ("/".join(["*a*b*c*d*e*f*g*h"] * 60), 0),
]


def make_tree(src):
    base = os.environ.get("SCRATCH") or None
    top = tempfile.mkdtemp(prefix="guard-grep-glob-root.", dir=base)
    repo = os.path.join(top, "w", "repo")
    os.makedirs(os.path.join(repo, ".git"))
    os.makedirs(os.path.join(repo, "ops", "judge", "corpus"))
    os.makedirs(os.path.join(top, "w", "other"))
    wt = os.path.join(repo, ".claude", "worktrees", "x")
    os.makedirs(os.path.join(wt, "ops", "judge", "corpus"))
    with open(os.path.join(wt, ".git"), "w") as f:
        f.write("gitdir: %s\n" % os.path.join(repo, ".git", "worktrees", "x"))
    hooks = os.path.join(repo, ".claude", "hooks")
    os.makedirs(hooks)
    dst = os.path.join(hooks, "guard.py")
    shutil.copyfile(src, dst)
    return top, {"repo": repo, "wt": wt}, dst


def run_guard(guard, cwd, path, glob):
    env = dict(os.environ)
    env.pop("JPDF_OWNER", None)  # the owner override allows everything
    event = {"tool_name": "Grep", "tool_input": {"pattern": "x", "path": path, "glob": glob}, "cwd": cwd}
    t = time.time()
    p = subprocess.run([sys.executable, "-I", guard], input=json.dumps(event).encode(),
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=cwd, env=env, timeout=120)
    return p.returncode, time.time() - t, p.stderr.decode(errors="replace").strip()


def main():
    if len(sys.argv) != 2 or not os.path.isfile(sys.argv[1]):
        print(__doc__.strip().splitlines()[4], file=sys.stderr)
        return 2
    top, cwds, guard = make_tree(sys.argv[1])
    ok = bad = 0
    try:
        cases = ([("block", g, c, p, 2, None) for g, c, p in BLOCK]
                 + [("allow", g, c, p, 0, None) for g, c, p in ALLOW]
                 + [("timing", g, "repo", ".", w, TIME_LIMIT) for g, w in TIMING])
        for kind, glob, key, path, want, limit in cases:
            got, took, err = run_guard(guard, cwds[key], path, glob)
            if got == want and (limit is None or took <= limit):
                ok += 1
            else:
                bad += 1
                print("FAIL %s: glob %s, path %s from %s -> exit %d in %.1f s, expected %d %s"
                      % (kind, ascii(glob[:80]), path, key, got, took, want, err[:200]))
        env = dict(os.environ)
        env.pop("JPDF_OWNER", None)
        p = subprocess.run([sys.executable, "-I", guard, "--selftest"], stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, cwd=cwds["repo"], env=env, timeout=600)
        if p.returncode == 0:
            ok += 1
        else:
            bad += 1
            print("FAIL guard --selftest:\n" + p.stdout.decode(errors="replace")[-2000:])
    finally:
        shutil.rmtree(top, ignore_errors=True)
    print("guard-grep-glob-root: %d passed, %d failed" % (ok, bad))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
