#!/usr/bin/env python3
"""Tests for ops/proposals/guard-reactions.md (#563, ADR 0020 task 3): the guard allows exactly
the reaction writes of ADR 0020's Verification section and blocks each near miss.

usage: test-reactions.py PATH   (or cargo xtask protected-tests)

PATH is the guard under test: .claude/hooks/guard.py or a copy of it. The test copies it into a
fresh tree (a `.git` directory and `.claude/hooks/guard.py`, under $SCRATCH when set, else the
system temp directory), then runs it the way the PreToolUse hook does: `python3 -I guard.py`
with the event as JSON on stdin and JPDF_OWNER removed from the environment, so exit 0 is allow
and 2 is block. Every case must give its expected code; any other code (1: the guard crashed,
which fails open) is a failure. Then it runs the copy's own `--selftest` in that tree.

Run against main's guard, every "allow" case fails (main blocks all gh api writes to issue and
comment endpoints) and every "block" case passes; with the proposal applied, all pass.
Python 3.9 compatible (the macOS system python runs the guard). Exit 0 = all pass.
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile

REPO = "repos/jacobdam/jpdf3"
PATHS = ("issues/5", "issues/comments/7", "pulls/comments/8")
METHODS = ("-X POST", "--method POST", "--method=POST")
FLAGS = ("-f", "-F", "--field", "--raw-field")
CONTENTS = ("eyes", "rocket")


def allowed():
    out = []
    for path in PATHS:
        for method in METHODS:
            for flag in FLAGS:
                for content in CONTENTS:
                    out.append("gh api %s %s/%s/reactions %s content=%s" % (method, REPO, path, flag, content))
    # the largest number the pattern takes (19 digits), and surrounding spaces
    out.append("gh api -X POST %s/issues/%s/reactions -f content=eyes" % (REPO, "9" * 19))
    out.append("  gh api --method=POST %s/issues/comments/1/reactions -f content=rocket  " % REPO)
    return out


OK = "gh api -X POST %s/issues/5/reactions -f content=eyes" % REPO
OK_M = "gh api --method=POST %s/issues/comments/7/reactions -f content=rocket" % REPO
INLINE = "gh api -X POST %s/pulls/comments/8/reactions -f content=eyes" % REPO

BLOCKED = [
    # another repo, or a repo whose name only starts like ours
    ("another repo", "gh api -X POST repos/other/repo/issues/5/reactions -f content=eyes"),
    ("another repo, --method=POST", "gh api --method=POST repos/other/repo/issues/5/reactions -f content=eyes"),
    ("repo name with a suffix", "gh api -X POST repos/jacobdam/jpdf3x/issues/5/reactions -f content=eyes"),
    ("repo name as a prefix", "gh api -X POST repos/jacobdam/jpdf/issues/5/reactions -f content=eyes"),
    ("another owner", "gh api -X POST repos/jacobdamx/jpdf3/issues/5/reactions -f content=eyes"),
    # another content value
    ("content heart", OK.replace("=eyes", "=heart")),
    ("content +1", OK.replace("=eyes", "=+1")),
    ("content laugh, --method=POST", OK_M.replace("=rocket", "=laugh")),
    ("content Eyes (case)", OK.replace("=eyes", "=Eyes")),
    ("content eyess", OK.replace("=eyes", "=eyess")),
    ("content empty", OK.replace("=eyes", "=")),
    ("content from a file", OK.replace("-f content=eyes", "-F content=@eyes")),
    ("two content words", OK + " rocket"),
    # a second field, or the field under another name
    ("second field -f body", OK + " -f body=x"),
    ("second field before", OK.replace("-f content=eyes", "-f body=x -f content=eyes")),
    ("second content field", OK + " -f content=rocket"),
    ("-f body=eyes", OK.replace("-f content=", "-f body=")),
    ("-F body=eyes", OK.replace("-f content=", "-F body=")),
    ("--field body=eyes", OK.replace("-f content=", "--field body=")),
    ("--raw-field body=eyes", OK.replace("-f content=", "--raw-field body=")),
    ("-f contents=eyes", OK.replace("content=", "contents=")),
    ("--field=content=eyes", OK.replace("-f content=", "--field=content=")),
    ("-fcontent=eyes", OK.replace("-f content=", "-fcontent=")),
    ("no field", OK.replace(" -f content=eyes", "")),
    ("--input content=eyes (a file named so)", OK.replace("-f content=", "--input content=")),
    ("-H content=eyes", OK.replace("-f content=", "-H content=")),
    ("-q content=eyes", OK.replace("-f content=", "-q content=")),
    ("--jq content=eyes", OK.replace("-f content=", "--jq content=")),
    # input from a file or stdin
    ("--input file", OK.replace("-f content=eyes", "--input body.json")),
    ("--input -", OK.replace("-f content=eyes", "--input -")),
    ("--input plus the field", OK + " --input body.json"),
    # another method, or none, or another spelling
    ("--method=PATCH", OK.replace("-X POST", "--method=PATCH")),
    ("--method=DELETE", OK.replace("-X POST", "--method=DELETE")),
    ("-X DELETE", OK.replace("-X POST", "-X DELETE")),
    ("-X PUT", OK.replace("-X POST", "-X PUT")),
    ("-X post (case)", OK.replace("-X POST", "-X post")),
    ("-XPOST", OK.replace("-X POST", "-XPOST")),
    ("no method (gh defaults to POST)", OK.replace("-X POST ", "")),
    ("two methods", OK.replace("-X POST", "-X POST -X DELETE")),
    ("method after the path", "gh api %s/issues/5/reactions -X POST -f content=eyes" % REPO),
    ("field before the path", "gh api -X POST -f content=eyes %s/issues/5/reactions" % REPO),
    # extra flags
    ("extra -H header", OK + " -H 'Accept: application/vnd.github+json'"),
    ("extra -H, bare", OK.replace("-X POST", "-X POST -H X-Y:z")),
    ("--hostname", OK + " --hostname github.com"),
    ("--hostname before", OK.replace("gh api", "gh api --hostname example.com")),
    ("--paginate", OK + " --paginate"),
    ("--jq", OK + " --jq .id"),
    ("-R other repo", OK + " -R other/repo"),
    # the path
    ("query string", OK.replace("/reactions", "/reactions?x=1")),
    ("path with ..", OK.replace("issues/5/", "issues/5/../5/")),
    ("path to the comments via ..", OK.replace("issues/5/reactions", "issues/5/reactions/../comments")),
    ("trailing segment", OK.replace("/reactions", "/reactions/1")),
    ("trailing slash", OK.replace("/reactions", "/reactions/")),
    ("PR path pulls/<n>", OK.replace("issues/5", "pulls/5")),
    ("pulls/<n>/comments", OK.replace("issues/5", "pulls/5/comments")),
    ("issue comments list", OK.replace("issues/5/reactions", "issues/5/comments")),
    ("a review", OK.replace("issues/5", "pulls/5/reviews/9")),
    ("commit comments", OK.replace("issues/5", "comments/9")),
    ("leading slash", OK.replace(" repos/", " /repos/")),
    ("number 0", OK.replace("issues/5", "issues/0")),
    ("leading zero", OK.replace("issues/5", "issues/05")),
    ("20 digits", OK.replace("issues/5", "issues/" + "9" * 20)),
    ("no number", OK.replace("issues/5", "issues")),
    ("letters as number", OK.replace("issues/5", "issues/x")),
    ("full URL", OK.replace(" repos/", " https://api.github.com/repos/")),
    # anything chained, quoted, expanded or prefixed
    ("chained ;", OK + "; ls"),
    ("chained && second write", OK + " && gh api %s/issues/5/comments -f body=x" % REPO),
    ("chained ||", OK + " || ls"),
    ("piped", OK + " | sh"),
    ("newline then a command", OK + "\nls"),
    ("trailing newline alone", OK + "\n"),
    ("leading newline", "\n" + OK),
    ("CR then a command", OK + "\rls"),
    ("tab between words", OK.replace(" -f", "\t-f")),
    ("background &", OK + " &"),
    ("redirect", OK + " > out"),
    ("comment #", OK + " #x"),
    ("quoted content", OK.replace("content=eyes", "'content=eyes'")),
    ("double-quoted content", OK.replace("content=eyes", '"content=eyes"')),
    ("command substitution as the number", OK.replace("issues/5", "issues/$(echo 5)")),
    ("backticks", OK.replace("issues/5", "issues/`echo 5`")),
    ("variable", OK.replace("issues/5", "issues/$N")),
    ("env prefix", "GH_HOST=example.com " + OK),
    ("env wrapper", "env " + OK),
    ("command before", "ls; " + OK),
    ("bash -c", "bash -c '%s'" % OK),
    ("echo prefix", "echo x && " + OK),
    ("two reactions in one call", OK + "; " + INLINE),
    # the existing comment-write block still holds
    ("comment write", "gh api %s/issues/5/comments -f body=x" % REPO),
    ("comment write, -X POST", "gh api -X POST %s/issues/5/comments -f body=x" % REPO),
]


def make_tree(src):
    base = os.environ.get("SCRATCH") or None
    root = tempfile.mkdtemp(prefix="guard-reactions.", dir=base)
    os.mkdir(os.path.join(root, ".git"))
    hooks = os.path.join(root, ".claude", "hooks")
    os.makedirs(hooks)
    dst = os.path.join(hooks, "guard.py")
    shutil.copyfile(src, dst)
    return root, dst


def run_guard(guard, root, command):
    env = dict(os.environ)
    env.pop("JPDF_OWNER", None)  # the owner override allows everything
    event = {"tool_name": "Bash", "tool_input": {"command": command}, "cwd": root}
    p = subprocess.run([sys.executable, "-I", guard], input=json.dumps(event).encode(),
                       stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=root, env=env, timeout=60)
    return p.returncode, p.stderr.decode(errors="replace").strip()


def main():
    if len(sys.argv) != 2 or not os.path.isfile(sys.argv[1]):
        print(__doc__.strip().splitlines()[3], file=sys.stderr)
        return 2
    root, guard = make_tree(sys.argv[1])
    ok = bad = 0
    try:
        cases = [("allow: " + c, c, 0) for c in allowed()] + [("block: " + n, c, 2) for n, c in BLOCKED]
        for name, command, want in cases:
            got, err = run_guard(guard, root, command)
            if got == want:
                ok += 1
            else:
                bad += 1
                print("FAIL %s -> exit %d, expected %d %s" % (name, got, want, err[:200]))
        env = dict(os.environ)
        env.pop("JPDF_OWNER", None)
        p = subprocess.run([sys.executable, "-I", guard, "--selftest"], stdout=subprocess.PIPE,
                           stderr=subprocess.STDOUT, cwd=root, env=env, timeout=600)
        if p.returncode == 0:
            ok += 1
        else:
            bad += 1
            print("FAIL guard --selftest:\n" + p.stdout.decode(errors="replace"))
    finally:
        shutil.rmtree(root, ignore_errors=True)
    print("guard-reactions: %d passed, %d failed" % (ok, bad))
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
