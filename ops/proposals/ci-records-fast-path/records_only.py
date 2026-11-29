#!/usr/bin/env python3
"""Records-only classifier for the CI fast path (ADR 0020, The records fast path; #564).

usage: records_only.py --repo DIR BASE HEAD

Prints `true` on stdout when every path the diff BASE..HEAD changes is a record path, else
`false`; one line per changed path (and why it is or isn't a record) goes to stderr. Exit 0
when it classified, 2 on a usage or git error (the workflow reads anything but a clean `true`
as a full run).

A record path (a stricter subset of ADR 0011 §3's record commit, for the PR's whole diff):
- `ops/journal/YYYY-MM-DD/<name>.md`, added or modified, where YYYY-MM-DD is a real calendar
  date and <name> is one path segment of [A-Za-z0-9._-] starting with a letter or digit;
- `ops/lessons/pending/<name>.md`, added only (a file not on BASE), <name> as above and not
  `README` in any letter case.
Each one a regular file of mode 100644 on both sides (a new file: 000000 to 100644). Anything
else (a rename, a delete, a type or mode change, any other path, the legacy
`ops/journal/YYYY-MM-DD.md` files, an empty diff) makes the result `false`.

It runs from the base commit's copy (judge/ops/judge/, ci.yml's `classify` job), so a PR can't
change the rule that grades it. It reads the diff with plumbing (`git diff-tree`), which
ignores the user's diff config, renames and textconv drivers. Python 3.9 compatible.
"""
import datetime
import re
import subprocess
import sys

NAME = r"[A-Za-z0-9][A-Za-z0-9._-]*"
JOURNAL = re.compile(r"ops/journal/([0-9]{4}-[0-9]{2}-[0-9]{2})/(%s)\.md" % NAME)
PENDING = re.compile(r"ops/lessons/pending/(%s)\.md" % NAME)
SHA = re.compile(r"[0-9a-f]{40}|[0-9a-f]{64}")
FILE = "100644"
NONE = "000000"


def real_date(s):
    try:
        datetime.date.fromisoformat(s)
    except ValueError:
        return False
    return True


def classify(entry):
    """(is_record, reason) for one diff-tree entry: (old mode, new mode, status, path)."""
    old, new, status, path = entry
    m = JOURNAL.fullmatch(path)
    if m:
        if not real_date(m.group(1)):
            return False, "journal directory is not a real date"
        if status == "A" and old == NONE and new == FILE:
            return True, "new journal file"
        if status == "M" and old == FILE and new == FILE:
            return True, "edited journal file"
        return False, "journal file with status %s, mode %s -> %s" % (status, old, new)
    m = PENDING.fullmatch(path)
    if m:
        if m.group(1).lower() == "readme":
            return False, "the pending lessons README"
        if status == "A" and old == NONE and new == FILE:
            return True, "new pending lesson"
        return False, "pending lesson with status %s, mode %s -> %s" % (status, old, new)
    return False, "not a record path"


def parse(raw):
    """diff-tree -z output: `:old new oldsha newsha status` NUL `path` NUL, repeated."""
    parts = raw.split(b"\0")
    if parts and parts[-1] == b"":
        parts.pop()
    if len(parts) % 2:
        raise ValueError("odd diff-tree output")
    out = []
    for i in range(0, len(parts), 2):
        head = parts[i].decode("ascii").split(" ")
        if len(head) != 5 or not head[0].startswith(":"):
            raise ValueError("bad diff-tree line %r" % parts[i])
        path = parts[i + 1].decode("utf-8")
        out.append((head[0][1:], head[1], head[4], path))
    return out


def main(argv):
    if len(argv) != 4 or argv[0] != "--repo":
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    repo, base, head = argv[1], argv[2], argv[3]
    for sha in (base, head):
        if not SHA.fullmatch(sha):
            print("not a full commit id: %r" % sha, file=sys.stderr)
            return 2
    cmd = ["git", "-C", repo, "diff-tree", "-r", "-z", "--no-renames", "--no-commit-id",
           "--ignore-submodules=none", base, head, "--"]
    r = subprocess.run(cmd, capture_output=True)
    if r.returncode != 0:
        sys.stderr.write(r.stderr.decode("utf-8", "replace"))
        return 2
    try:
        entries = parse(r.stdout)
    except (ValueError, UnicodeDecodeError) as e:
        print("unreadable diff: %s" % e, file=sys.stderr)
        return 2
    if not entries:
        print("empty diff: full run", file=sys.stderr)
        print("false")
        return 0
    ok = True
    for e in entries:
        rec, why = classify(e)
        ok = ok and rec
        print("%s %s: %s" % ("record" if rec else "FULL  ", e[3], why), file=sys.stderr)
    print("true" if ok else "false")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
