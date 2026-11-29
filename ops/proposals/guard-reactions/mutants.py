"""Hand mutants of the guard pattern of ops/proposals/guard-reactions.md (#563): each mutant is the
patched copy with one replacement, run through the test; the test must fail on each.

usage: SCRATCH=<dir> python3 -I mutants.py COPY TEST   (COPY: the guard with guard.diff applied;
TEST: test-reactions.py). Writes the mutant next to COPY, under mutant/.claude/hooks/guard.py.
"""
import os
import subprocess
import sys

copy, test = sys.argv[1], sys.argv[2]
src = open(copy, encoding="utf-8").read()
MUTANTS = [
    ("_GH_REACTION.fullmatch(cmd)", "_GH_REACTION.match(cmd)"),
    ("_GH_REACTION.fullmatch(cmd)", "_GH_REACTION.fullmatch(c)"),
    ("_GH_REACTION.fullmatch(cmd)", "_GH_REACTION.search(cmd)"),
    ("/[1-9][0-9]{0,18}/reactions", "/[0-9]{1,19}/reactions"),
    ("/[1-9][0-9]{0,18}/reactions", "/[1-9][0-9]*/reactions"),
    ("content=(?:eyes|rocket)", "content=\\w+"),
    ("content=(?:eyes|rocket) *", "content=(?:eyes|rocket).*"),
    ('re.escape(REPO)\n', '"[^/]+/[^/]+"\n'),
    ("(?:issues|issues/comments|pulls/comments)", "(?:issues|issues/comments|pulls/comments|pulls)"),
    ("(?:-X POST|--method POST|--method=POST)", "(?:-X POST|--method POST|--method=POST|-X DELETE)"),
    ("(?:-f|-F|--field|--raw-field) content", "\\S+ content"),
    ("(?:-f|-F|--field|--raw-field) content", "\\S+ \\S+"),
    (r'r" *gh api', r'r"\s*gh api'),
    (r'content=(?:eyes|rocket) *")', r'content=(?:eyes|rocket)\s*")'),
]
dst = os.path.join(os.path.dirname(copy), "mutant", ".claude", "hooks")
os.makedirs(dst, exist_ok=True)
survived = 0
for old, new in MUTANTS:
    assert src.count(old) == 1, old
    path = os.path.join(dst, "guard.py")
    open(path, "w", encoding="utf-8").write(src.replace(old, new, 1))
    p = subprocess.run([sys.executable, test, path], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    killed = p.returncode != 0
    survived += not killed
    print("%s  %s -> %s" % ("killed  " if killed else "SURVIVED", old, new))
print("survived:", survived)
