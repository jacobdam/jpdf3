#!/usr/bin/env python3
"""Hand mutants of the proposed ops/driver/owner-issues.sh (ops/proposals/owner-feed-rules.md).

usage: mutants.py SCRIPT TEST
Applies each MUTANTS entry (one exact text replacement) to a copy of SCRIPT, runs TEST on the copy
and reports whether the test fails (killed) or passes (survived). Writes only under a fresh
temporary directory ($SCRATCH if set). Exit 0 when every mutant is killed.
"""

import os
import subprocess
import sys
import tempfile

# (name, old text, new text): each old text occurs exactly once in SCRIPT.
MUTANTS = [
    ("no same-conversation check", "| select(.n == $c) ", ""),
    ("no URL end check", '\n      + "(?=$|[\\\\s.,;:!?)])") as $re', ") as $re"),
    ("hyphen ends a URL", "(?=$|[\\\\s.,;:!?)])", "(?=$|[-\\\\s.,;:!?)])"),
    ("only . and ) end a URL", "(?=$|[\\\\s.,;:!?)])", "(?=$|[\\\\s.)])"),
    ("letters end a URL", "(?=$|[\\\\s.,;:!?)])", "(?=$|[\\\\sa-z.,;:!?)])"),
    ("same-second edit handled", "($u // $t) >= $d end", "($u // $t) > $d end"),
    ("reviews read their edit time", "select(pending(.submitted_at; null))",
     "select(pending(.submitted_at; .updated_at))"),
    ("same-second body edit before", "$i.lastEditedAt >= .created_at", "$i.lastEditedAt > .created_at"),
    ("edit compared the wrong way", "$i.lastEditedAt >= .created_at", "$i.lastEditedAt <= .created_at"),
    ("any author's tagged issue", '($i.author.login // "") == $owner and ', ""),
    ("untagged issues too", ' and (($i.body // "") | test("^\\\\s*" + ($tag | esc)))', ""),
    ("no leading whitespace in the tag test", 'test("^\\\\s*" + ($tag | esc)))\n              then',
     'test("^" + ($tag | esc)))\n              then'),
    ("missing issue passes", '($is["i" + $n] // error("owner-issues: issue \\($n) missing from the GraphQL reply"))',
     '($is["i" + $n] // {})'),
    ("PR comments queried", 'capture("^https://github\\\\.com/[^/]+/[^/]+/issues/(?<n>[0-9]+)#issuecomment-")][0].n\n  | select',
     'capture("^https://github\\\\.com/[^/]+/[^/]+/(issues|pull)/(?<n>[0-9]+)#issuecomment-")][0].n\n  | select'),
    ("no query at all", 'if [[ -n "$inums" ]]; then', 'if false; then'),
]


def main() -> int:
    script, test = sys.argv[1], sys.argv[2]
    text = open(script, encoding="utf-8").read()
    base = tempfile.mkdtemp(dir=os.environ.get("SCRATCH"))
    survived = 0
    for i, (name, old, new) in enumerate(MUTANTS):
        if text.count(old) != 1:
            print(f"SETUP {name}: old text found {text.count(old)} times")
            return 2
        path = os.path.join(base, f"m{i}.sh")
        with open(path, "w", encoding="utf-8") as f:
            f.write(text.replace(old, new))
        os.chmod(path, 0o755)
        r = subprocess.run([test, path], capture_output=True, text=True,
                           env=dict(os.environ, SCRATCH=base))
        killed = r.returncode != 0
        survived += not killed
        print(f"{'killed  ' if killed else 'SURVIVED'} {name}")
    print(f"{len(MUTANTS) - survived} killed, {survived} survived")
    return 0 if survived == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
