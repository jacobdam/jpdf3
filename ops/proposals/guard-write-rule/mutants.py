#!/usr/bin/env python3
"""Mutants of the proposed write rule (ops/proposals/guard-write-rule.md, Tests): each puts one old
reading back, or breaks one list, limit or fail-closed path, in a copy of the patched guard, and
test-writes.py must fail on each. A mutant whose text isn't found exactly once stops the run.

usage: mutants.py PATCHED_GUARD [NAME ...]   (prints one line per mutant: killed with N failures, or SURVIVED)
"""
import concurrent.futures
import os
import re
import subprocess
import sys
import tempfile

MUTANTS = [
    ("first-word-only finding (ADR 0047 Verification)",
     "        if writer and first is None:\n            first = i\n",
     "        if writer and first is None and i == 0:\n            first = i\n"),
    ("exact-spelling tool name",
     '        names.append(fold(w).rstrip("/").rsplit("/", 1)[-1])',
     '        names.append(w.rstrip("/").rsplit("/", 1)[-1])'),
    ("last-operand-only reading", "    for w in raw[first + 1:]:", "    for w in raw[-1:]:"),
    ("an option test for links",
     "    for w in raw[first + 1:]:",
     '    for w in (raw[first + 1:] if any(x in ("-l", "-s") for x in raw) else raw[-1:]):'),
    ("whitespace-only word split",
     r'''_WORDS = re.compile(r">&(?:[0-9]+|-)(?=[\s(){}&;|<>`]|$)|[<>]+|[^\s(){}&;|<>`]+")''',
     r'''_WORDS = re.compile(r">&(?:[0-9]+|-)(?=\s|$)|[<>]+|[^\s<>]+")'''),
    ("first-letter-only option value",
     "            cands = [body[k:] for k in range(len(body))]",
     "            cands = [body, body[1:]]"),
    ("${HOME} and ${PWD} unexpanded",
     r'''_EXPAND = re.compile(r"\$\{(HOME|PWD)\}|\$(HOME|PWD)(?![A-Za-z0-9_])")''',
     r'''_EXPAND = re.compile(r"\$(HOME|PWD)(?![A-Za-z0-9_])")'''),
    ("~ unexpanded", '    if "~" not in w:\n        return w\n', "    return w\n"),
    ("descendant-only match: no protected ancestors",
     "            if t[-j:] in _FILE_ENTRIES or t[-j:] in _LEADS:",
     "            if t[-j:] in _FILE_ENTRIES:"),
    ("descendant-only match: no home ancestors",
     "        if q == c[:len(q)]:\n            return True\n", ""),
    ("no worktree roots", "        return any(q == r[:len(q)] for r in self.roots)", "        return False"),
    ("option letters read as paths (the empty suffix)",
     "            cands = [body[k:] for k in range(len(body))]",
     "            cands = [body[k:] for k in range(len(body) + 1)]"),
    ("a write let through after a directory word",
     "    if dirs and (first is not None or tree):", "    if False and dirs and (first is not None or tree):"),
    ("no -C test", '        return "C" in raw or', "        return"),
    ("no HOME and PWD names", "    dirs = bool(_DIR_NAMES.search(_EXPAND.sub(\" \", t)))", "    dirs = False"),
    ("no CDPATH test", ' or "cdpath" in raw.casefold() or ', " or "),
    ("no long directory options", "    return bool(n) and any(d.startswith(n) for d in DIR_LONG)", "    return False"),
    ("sed in-place only as -i",
     '    return ("i" in w or "I" in w) if _short(w) else bool(n) and "in-place".startswith(n)',
     '    return w == "-i"'),
    ("perl in-place only as -i", '    return _short(w) and "i" in w', '    return w == "-i"'),
    ("sed a writer without in-place", "(name in SED_TOOLS and sed_after[i + 1])", "(name in SED_TOOLS)"),
    ("in-place read only before the tool", "sed_after[i] = sed_after[i + 1] or _sed_inplace(orig[i])",
     "sed_after[i] = sed_after[i + 1]"),
    ("git subcommand first word only",
     "            while j < end and names[j] not in GIT_KNOWN:\n                j += 2 if orig[j] in GIT_VALUE_OPTS else 1\n",
     ""),
    ("no git value-option skip", "                j += 2 if orig[j] in GIT_VALUE_OPTS else 1", "                j += 1"),
    ("no worktree check", "    if tree:\n        bad =", "    if False:\n        bad ="),
    ("no firmlink cut", "        if q[:len(_FIRM)] == _FIRM:\n            q = q[len(_FIRM):]\n", ""),
    ("not folded", "        f = fold(s)\n", "        f = s\n"),
    ("memory exception dropped", "            if not self.memory.match(raw):", "            if True:"),
    ("a redirection not a writer", '            w = ">"\n', '            continue\n'),
    ("a duplication read as a writer", '        if w.startswith(">&") and len(w) > 2:\n            continue\n', ""),
    ("no inert view", "    check_writes(stripped if _SINGLE_GH_POST.fullmatch(stripped) else cmd, cwd)",
     "    check_writes(cmd, cwd)"),
    ("the inert view without its single-post test",
     "    check_writes(stripped if _SINGLE_GH_POST.fullmatch(stripped) else cmd, cwd)",
     "    check_writes(stripped, cwd)"),
    ("no length cap", "    if len(cmd) > WRITE_MAX:", "    if False:"),
    ("no word cap", '        if (option or "=" in w) and len(w) > WORD_MAX:', "        if False:"),
    ("no = suffixes", '            cands = [w] + [w[k + 1:] for k in range(len(w)) if w[k] == "=" and k + 1 < len(w)]',
     "            cands = [w]"),
    ("no cwd cap", "len(cwd) > CWD_MAX or", "False or"),
    ("no cwd component cap (R2.5)", ' or cwd.count("/") > CWD_PARTS_MAX:', ":"),
    ("relative text normalized before the cwd join (R2.1)",
     '        q = _components(f if f.startswith("/") else self.cwd_fold + "/" + f)',
     '        q = _components(f) if f.startswith("/") else _components(self.cwd_fold) + _components(f)'),
    ("only :/ and :( pathspecs (R2.2)", '        if w.startswith(":"):', '        if w == ":" or w.startswith(":/"):'),
    ("an unreadable event allowed",
     '        print("jpdf guard: BLOCKED: an event the guard can\'t read", file=sys.stderr)\n        sys.exit(2)',
     "        sys.exit(0)"),
    ("a Bash crash allowed", "        if not bash:\n            raise\n", "        raise\n"),
    ("a non-text command allowed", "    if not isinstance(cmd, str) or not isinstance(cwd, str):",
     "    if False:"),
    ("a worktree list failure allowed",
     '        if p.returncode != 0:\n            raise Block("could not list', '        if False:\n            raise Block("could not list'),
    ("find a writer without an action", "(name in FIND_TOOLS and find_after[i + 1])", "(False)"),
    ("~<user> matched in one case only (R1.1)", ", home, w, flags=re.IGNORECASE)", ", home, w)"),
    ("no core.worktree test (R1.2)", ' or "core.worktree" in raw.casefold():', ":"),
    ("git --output not a writer (R1.2)", "            if any(_long_name(orig[k]) and", "            if False and any(_long_name(orig[k]) and"),
    ("git clean without its cwd (R1.3)", '            if sub == "clean":', "            if False:"),
    ("no top-of-tree pathspec (R1.3)", '        if w.startswith(":"):', "        if False:"),
    ("no expansion budget (R1.5)", '    if (len(_EXPAND.findall(t)) + t.count("~")) * max(len(cwd), len(HOME)) > WRITE_MAX:',
     "    if False:"),
    ("a larger length cap (R1.4)", "WRITE_MAX = 65536", "WRITE_MAX = 131072"),
    ("a larger word cap (R1.4)", "WORD_MAX = 256", "WORD_MAX = 384"),
    ("no in-command git alias test (R3.1)", '    if "git" in names and _GIT_CONFIG_WORDS.search(t):', "    if False:"),
    ("patch not always", "        if name in ALWAYS:\n", "        if False:\n"),
    ("no environment write names (#1296)",
     '    env = bool(_ENV_WRITE.search(_ENV_READ.sub(" ", t)))', "    env = False"),
    ("an environment name adds no operand (#1296)",
     "    first, tree, implicit = (-1 if env else None), False, False", "    first, tree, implicit = None, False, False"),
    ("the first word not read with an environment name (#1296)",
     "    for w in raw[first + 1:]:", "    for w in raw[max(first, 0) + 1:]:"),
    ("environment prefixes exact (#1296)", r'(?:%s)[A-Za-z0-9_]*)" % (', r'(?:%s))" % ('),
    ("plain expansions counted (#1296)", '_ENV_WRITE.search(_ENV_READ.sub(" ", t))', "_ENV_WRITE.search(t)"),
    ("an expansion with a default not counted (#1296)",
     r'_ENV_READ = re.compile(r"\$\{%s\}|', r'_ENV_READ = re.compile(r"\$\{%s[^}]*\}|'),
    ("environment names folded (#1296)", r'_ENV_WRITE = re.compile(r"(?<!', r'_ENV_WRITE = re.compile(r"(?i)(?<!'),
    ("no identifier boundary (#1296)", r'_ENV_WRITE = re.compile(r"(?<![A-Za-z0-9_])%s', r'_ENV_WRITE = re.compile(r"%s'),
    ("trace2 keys in exact case (#1296)", r'(?![A-Za-z0-9_])|(?i:%s)" % (', r'(?![A-Za-z0-9_])|(?:%s)" % ('),
    ("a dollar before a quote kept (#1296 R1.1)", '_QUOTE_DOLLAR.sub("", text.replace(', '(text.replace('),
    ("no trace2 keys (#1296)", '"|".join(re.escape(k) for k in GIT_WRITE_KEYS)',
     '"|".join(re.escape(k) + "-" for k in GIT_WRITE_KEYS)'),
]


def run(arg):
    name, src, test, d, k = arg
    path = os.path.join(d, "guard%d.py" % k)
    with open(path, "w") as f:
        f.write(src)
    env = dict(os.environ, GUARD_TEST_NO_TIMING="1")  # timing units would measure the other runs
    p = subprocess.run([sys.executable, "-I", test, path], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, env=env)
    m = re.findall(r"guard-write-rule: (\d+)/(\d+) passed", p.stdout.decode(errors="replace"))
    return name, p.returncode, int(m[-1][1]) - int(m[-1][0]) if m else -1


def main():
    src = open(sys.argv[1]).read()
    test = os.path.join(os.path.dirname(os.path.abspath(__file__)), "test-writes.py")
    d = tempfile.mkdtemp(prefix="mutants.", dir=os.environ.get("SCRATCH") or None)
    jobs = []
    only = sys.argv[2:]  # names to run (a substring each); all when none
    for k, (name, a, b) in enumerate(m for m in MUTANTS if not only or any(o in m[0] for o in only)):
        if src.count(a) != 1:
            sys.exit("mutant %r: its text is found %d times" % (name, src.count(a)))
        jobs.append((name, src.replace(a, b), test, d, k))
    survived = 0
    with concurrent.futures.ThreadPoolExecutor(4) as pool:
        for name, code, fails in pool.map(run, jobs):
            if code == 0:
                survived += 1
                print("SURVIVED: %s" % name, flush=True)
            else:
                print("killed (%s failures): %s" % (fails if fails >= 0 else "crash", name), flush=True)
    print("%d mutants, %d survived" % (len(jobs), survived))
    return 1 if survived else 0


if __name__ == "__main__":
    sys.exit(main())
