"""Hand mutants of the push rule (ADR 0041 Verification): each must fail the guard's self-test.
Layout (all under a worktree's target/scratch/): work/guard.py is main's guard with guard.diff
applied, made with Write or Python (the session guard blocks git apply, patch and cp of it);
g/ is a git init tree holding .claude/hooks/guard.py and ops/judge/protected.txt, committed,
so the self-test finds its root. Run from work/: python3 -I mutants.py. The one survivor is
equivalent: every prefix of `force` is a prefix of `force-with-lease`."""
import subprocess
import sys

SRC = open("guard.py").read()
DST = "../g/.claude/hooks/guard.py"

PLAIN = 'PUSH_PLAIN = frozenset(string.ascii_letters + string.digits + " ._/@=+:-")'
odd = "! \" # $ % & ' ( ) * , ; < > ? [ \\ ] ^ ` { | } ~".split(" ")
odd += [chr(i) for i in range(32)] + [chr(127), "é", " ", " "]

M = []
for ch in odd:
    M.append(("plain+%r" % ch, PLAIN, PLAIN[:-1] + " + chr(%d))" % ord(ch)))
TRIG = 'PUSH_TRIGGERS = ("push", "send-pack", "mirror", "remote.")'
for t in ("push", "send-pack", "mirror", "remote."):
    M.append(("no trigger " + t, TRIG, TRIG.replace('"%s", ' % t, "").replace(', "%s"' % t, "")))
LONG = 'PUSH_LONG = ("delete", "force", "force-with-lease", "force-if-includes", "mirror", "prune")'
for e in ("delete", "force", "force-with-lease", "force-if-includes", "mirror", "prune"):
    M.append(("no long " + e, LONG, LONG.replace('"%s", ' % e, "").replace(', "%s"' % e, "")))
M += [
    ("collapse whitespace", '    if not push_fires(view):',
     '    view = " ".join(view.split())\n    if not push_fires(view):'),
    ("trigger on raw text", 'clean = "".join(ch for ch in text.replace("\\\\\\n", "") if ch in PUSH_KEEP).lower()',
     'clean = text.lower()'),
    ("keep continuations", 'for ch in text.replace("\\\\\\n", "") if', 'for ch in text if'),
    ("no trigger lowercase", 'if ch in PUSH_KEEP).lower()', 'if ch in PUSH_KEEP)'),
    ("no word lowercase", 'for w in view.lower().split(" "):', 'for w in view.split(" "):'),
    ("start at git word", 'for w in view.lower().split(" "):',
     'ws = view.lower().split(" ")\n    for w in (ws[ws.index("git"):] if "git" in ws else []):'),
    ("start after push word", 'for w in view.lower().split(" "):',
     'ws = view.lower().split(" ")\n    for w in (ws[ws.index("push") + 1:] if "push" in ws else []):'),
    ("value-skip list", 'for w in view.lower().split(" "):',
     'ws = view.lower().split(" ")\n    ws = [w for i, w in enumerate(ws) if i == 0 or ws[i - 1] not in '
     '("-c", "--git-dir", "--work-tree", "--namespace", "--config-env", "--attr-source")]\n    for w in ws:'),
    ("no +", 'if w[0] in "+:=":', 'if w[0] in ":=":'),
    ("no :", 'if w[0] in "+:=":', 'if w[0] in "+=":'),
    ("no =", 'if w[0] in "+:=":', 'if w[0] in "+:":'),
    ("no short d", '("d" in w or "f" in w)', '("f" in w)'),
    ("no short f", '("d" in w or "f" in w)', '("d" in w)'),
    ("exact long names", 'any(e.startswith(name) for e in PUSH_LONG)', 'name in PUSH_LONG'),
    ("no alias", 'if "alias." in w:', 'if False:'),
    ("no zeros", 'if PUSH_ZEROS in w:', 'if False:'),
    ("39 zeros", 'PUSH_ZEROS = "0" * 40', 'PUSH_ZEROS = "0" * 41'),
    ("no .push", 'w.find(".push", i + 7) >= 0 or ', ''),
    ("no .mirror", ' or w.find(".mirror", i + 7) >= 0', ''),
    ("cap >=", 'if len(view) > PUSH_CAP:', 'if len(view) >= PUSH_CAP:'),
    ("cap +1", 'if len(view) > PUSH_CAP:', 'if len(view) > PUSH_CAP + 1:'),
    ("no cap", 'if len(view) > PUSH_CAP:', 'if False:'),
    ("no post removal", '    if "\\x00" in cmd or len(texts) > PUSH_MAX_TEXTS:', '    if True:'),
    ("placeholder kept", 'return marked.replace("\\x00", "")', 'return marked.replace("\\x00", "\'\'")'),
    ("post removal not single", 'if marked.replace("\\x00", "\'\'") == strip_inert_text(cmd, texts) and',
     'if marked.replace("\\x00", "\'\'") == strip_inert_text(cmd, texts) or'),
    ("fail open", '    except Exception:  # ADR 0041 clause 4: the push rule fails closed\n        raise Block',
     '    except Exception:  # ADR 0041 clause 4: the push rule fails closed\n        return\n        raise Block'),
    ("no check_push call", '        check_push(push_view(cmd, post_text))', '        pass'),
    # PR #1225 round 1 (R1.2 to R1.5)
    ("no text bound", ' or len(texts) > PUSH_MAX_TEXTS:', ':'),
    ("clause 2 over joined", '    for ch in view:', '    for ch in view.replace("\\\\\\n", ""):'),
    ("alias at start only", 'if "alias." in w:', 'if w.startswith("alias."):'),
    ("zeros at start only", 'if PUSH_ZEROS in w:', 'if w.startswith(PUSH_ZEROS):'),
    # PR #1225 round 2 (R1.2 not closed): the raw cap before check_gh_posts
    ("no raw cap", '        if len(cmd) > PUSH_RAW_CAP and push_fires(cmd):', '        if False:'),
    ("raw cap >=", 'if len(cmd) > PUSH_RAW_CAP and', 'if len(cmd) >= PUSH_RAW_CAP and'),
    ("raw cap +1", 'if len(cmd) > PUSH_RAW_CAP and', 'if len(cmd) > PUSH_RAW_CAP + 1 and'),
    ("cap before trigger", '    if not push_fires(view):\n        return\n    if len(view) > PUSH_CAP:',
     '    if len(view) > PUSH_CAP:\n        raise Block("cap")\n    if not push_fires(view):\n        return\n    if len(view) > PUSH_CAP:'),
]

survived = []
for name, old, new in M:
    n = SRC.count(old)
    if n != 1:
        print("BAD ANCHOR (%d): %s" % (n, name))
        survived.append(name)
        continue
    open(DST, "w").write(SRC.replace(old, new))
    subprocess.run(["git", "-C", "../g", "add", "-A"], check=True)
    subprocess.run(["git", "-C", "../g", "-c", "commit.gpgsign=false", "commit", "-qm", "m"],
                   capture_output=True)
    r = subprocess.run([sys.executable, "-I", ".claude/hooks/guard.py", "--selftest"], cwd="../g",
                       capture_output=True, text=True)
    if r.returncode == 0:
        survived.append(name)
        print("SURVIVED: %s" % name)
open(DST, "w").write(SRC)
subprocess.run(["git", "-C", "../g", "add", "-A"], check=True)
subprocess.run(["git", "-C", "../g", "-c", "commit.gpgsign=false", "commit", "-qm", "restore"], capture_output=True)
print("%d mutants, %d killed, %d survived" % (len(M), len(M) - len(survived), len(survived)))
