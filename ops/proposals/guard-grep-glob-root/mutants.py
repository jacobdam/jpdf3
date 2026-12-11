"""Hand mutants of the Grep glob rule of ops/proposals/guard-grep-glob-root.md (#1208): each mutant is
the patched copy with one replacement, run through the test; the test must fail on each.

usage: SCRATCH=<dir> python3 -I mutants.py COPY TEST [FIRST LAST]   (COPY: the guard with
guard.diff applied; TEST: test-grep-glob-root.py; FIRST and LAST pick a slice of the list, so
several runs can share it). Writes each mutant under <dir of COPY>/mutant<i>/guard.py.
"""
import os
import subprocess
import sys

copy, test = sys.argv[1], sys.argv[2]
first, last = (int(sys.argv[3]), int(sys.argv[4])) if len(sys.argv) > 4 else (0, 10 ** 6)
src = open(copy, encoding="utf-8").read()
MUTANTS = [
    # the words: no whitespace split, no comma split, JavaScript-only \s missing
    ("        out.add(w)\n        out.update(w.split(\",\"))\n", "        out.update(w.split(\",\"))\n"),
    ("        out.update(w.split(\",\"))\n", "        out.add(w)\n"),
    ('re.compile("[\\\\s\\ufeff]+")', 're.compile("[\\\\s]+")'),
    ("    for w in _GLOB_SPACE.split(g):", "    for w in [g]:"),
    # the braces: no expansion, no nested group, the caps
    ("    alts = _glob_alternatives(word)\n", "    alts = [word]\n"),
    ("            elif c == \",\" and depth == 1:", "            elif c == \",\" and depth >= 1:"),
    ("    if s.count(\"{\") > GLOB_GROUPS:", "    if s.count(\"{\") > GLOB_GROUPS + 1:"),
    ("        if len(todo) + len(done) > GLOB_ALTS:", "        if len(todo) + len(done) > GLOB_ALTS + 8:"),
    ("GLOB_MAX = 1024", "GLOB_MAX = 1025"),
    # the components: no class skip in the split, no escape, no class (a `^` read only as
    # Python reads it is equivalent: Python negates on a leading `^` too)
    ("                cur += s[i:e]\n                i = e\n                continue\n", "                pass\n"),
    ("            out += re.escape(c[i + 1:i + 2])\n", "            out += re.escape(c[i:i + 2])\n"),
    ("                if \"\\\\\" in body or \"[\" in body:\n                    out += \".\"",
     "                if \"\\\\\" in body or \"[\" in body:\n                    out += \"x\""),
    ("    if j < len(s) and s[j] == \"]\":\n        j += 1\n", ""),
    # the alignment: no ** handling, a ** last allowed, empty and . components kept, one component only
    ("        rec = [i for i, c in enumerate(comps) if c == \"**\"]", "        rec = []"),
    ("        if not tail:\n            return True\n", "        if not tail:\n            continue\n"),
    ("        comps = [c for c in _glob_components(a) if c not in (\"\", \".\")]",
     "        comps = [c for c in _glob_components(a) if c != \"\"]"),
    ("zip(reversed(tail), reversed(SEALED_TAIL))", "zip(reversed(tail[-1:]), reversed(SEALED_TAIL))"),
    ("zip(reversed(tail), reversed(SEALED_TAIL))", "zip(tail, SEALED_TAIL)"),
    # the star runs (R1.1 of PR #1437): one `.*` per star
    ("            while i < len(c) and c[i] == \"*\":\n                i += 1\n", "            i += 1\n"),
    # only exclusions (R1.3): not read, a word with braces split at commas, Python's whitespace
    ("    return bool(parts) and all(p.startswith(\"!\") for p in parts)", "    return False"),
    ("        parts += [w] if \"{\" in w and \"}\" in w else w.split(\",\")", "        parts += w.split(\",\")"),
    ("    for w in _JS_SPACE.split(g):\n        parts", "    for w in _GLOB_SPACE.split(g):\n        parts"),
    # the crash: a reversed range fails open again
    ("    except re.error:  # a class Python reads otherwise (a reversed range): it may select it\n        return True",
     "    except KeyError:\n        return True"),
]
dst = os.path.dirname(copy)
survived = 0
for i, (old, new) in enumerate(MUTANTS):
    if not first <= i <= last:
        continue
    assert src.count(old) >= 1, old
    d = os.path.join(dst, "mutant%d" % i)
    os.makedirs(d, exist_ok=True)
    path = os.path.join(d, "guard.py")
    open(path, "w", encoding="utf-8").write(src.replace(old, new, 1))
    p = subprocess.run([sys.executable, test, path], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
    out = p.stdout.decode(errors="replace").strip().splitlines()
    killed = p.returncode != 0
    survived += not killed
    print("%2d %s  %s  (%s)" % (i, "killed  " if killed else "SURVIVED", new.strip()[:70], out[-1] if out else ""))
print("survived:", survived)
