"""Hand mutants of the Read rules of ops/proposals/guard-read-case.md (#1100): each mutant is the
patched copy with one replacement, run through the test; the test must fail on each.

usage: SCRATCH=<dir> python3 -I mutants.py COPY TEST   (COPY: the guard with guard.diff applied;
TEST: test-read-case.py). Writes the mutant next to COPY, under mutant/.claude/hooks/guard.py.
"""
import os
import subprocess
import sys

copy, test = sys.argv[1], sys.argv[2]
src = open(copy, encoding="utf-8").read()
LOOP = "for p in (fp.casefold(), full.casefold()):"
MUTANTS = [
    (LOOP, "for p in (fp, full):"),
    (LOOP, "for p in (fp.casefold(), full):"),
    (LOOP, "for p in (fp, full.casefold()):"),
    (LOOP, "for p in (fp.casefold(),):"),
    (LOOP, "for p in (full.casefold(),):"),
    (LOOP, "for p in (fp.lower(), full.lower()):"),
    ('if p.endswith("exam.tsv") and "ops/judge/corpus" in p:',
     'if p.endswith("exam.tsv") and "ops/judge/corpus" in fp:'),
    ("if any(s in p + \"/\" for s in SECRET_READ):", "if any(s in full + \"/\" for s in SECRET_READ):"),
    ('fp = str(ti.get("file_path") or "")', 'fp = ti.get("file_path", "")'),
    ("full = os.path.normpath(os.path.expanduser(fp))",
     "full = os.path.normpath(os.path.join(cwd, os.path.expanduser(fp)))"),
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
