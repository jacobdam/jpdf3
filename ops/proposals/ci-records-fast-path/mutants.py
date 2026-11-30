#!/usr/bin/env python3
"""Hand mutants for ops/proposals/ci-records-fast-path.md (#564): each line of MUTANTS replaces
one exact text in the classifier or the workflow copy, and test-records-only.py must fail on the
mutated copy. A mutant whose text isn't found is an error, not a kill.

usage: mutants.py CLASSIFIER WORKFLOW   (the proposal's copies; scratch under $SCRATCH)
Exit 0 when every mutant is killed.
"""
import os
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
C, W = "classifier", "workflow"
MUTANTS = [  # (file, old, new, what it breaks)
    (C, 'JOURNAL.fullmatch(path)', 'JOURNAL.match(path)', "prefix match: deeper paths and other suffixes"),
    (C, 'PENDING.fullmatch(path)', 'PENDING.search(path)', "search: any path containing a lesson name"),
    (C, 'NAME = r"[A-Za-z0-9][A-Za-z0-9._-]*"', 'NAME = r"[^/]+"', "any name, dot files and spaces"),
    (C, 'NAME = r"[A-Za-z0-9][A-Za-z0-9._-]*"', 'NAME = r".+"', "names with slashes"),
    (C, 'if not real_date(m.group(1)):', 'if False:', "no calendar check"),
    (C, 'if status == "M" and old == FILE and new == FILE:', 'if status == "M":', "mode changes pass"),
    (C, 'if status == "A" and old == NONE and new == FILE:\n            return True, "new journal file"',
     'if status == "A":\n            return True, "new journal file"', "new 100755, 120000, 160000 pass"),
    (C, 'if status == "A" and old == NONE and new == FILE:\n            return True, "new pending lesson"',
     'if status in "AM" and new == FILE:\n            return True, "new pending lesson"', "edited lessons pass"),
    (C, 'if m.group(1).lower() == "readme":', 'if m.group(1) == "README":', "readme.md passes"),
    (C, '        print("false")\n        return 0', '        print("true")\n        return 0', "empty diff passes"),
    (C, '        ok = ok and rec', '        ok = ok or rec', "one record among others passes"),
    (C, '        if not SHA.fullmatch(sha):', '        if False:', "ref names and options reach git"),
    (W, '[ "$out" = true ] || out=false', ':', "any classifier output is passed on"),
    (W, '"$GITHUB_SHA") || out=false', '"$GITHUB_SHA") || true', "a failing classifier's output counts"),
    (W, 'if [ "$EVENT" = pull_request ] && [ -n', 'if [ -n', "pushes can be records only"),
    (W, '[ -n "$BASE_REF" ] && [ "$BASE_REF" = "$DEFAULT_BRANCH" ] &&', '[ -n "$BASE_REF" ] &&', "any base branch"),
    (W, '[ -n "$BASE_REF" ] && [ "$BASE_REF"', '[ "$BASE_REF"', "an empty base ref equal to an empty default"),
    (W, '[ "$p2" = "$HEAD_SHA" ] &&', '', "a merge of another head"),
    (W, '! git -C pr rev-parse --verify --quiet "$GITHUB_SHA^3" >/dev/null &&', '', "an octopus merge"),
    (W, 'records_only.py --repo pr "$p1" "$GITHUB_SHA"', 'records_only.py --repo pr "$p2" "$GITHUB_SHA"', "diff against the head"),
    (W, 'event == "pull_request" and into_default and', 'event == "pull_request" and', "gate: records only on any base"),
    (W, '          EVENT: ${{ github.event_name }}\n          BASE_REF: ${{ github.event.pull_request.base.ref }}\n          DEFAULT_BRANCH: ${{ github.event.repository.default_branch }}\n        run: |\n          python3',
     '          EVENT: pull_request\n          BASE_REF: ${{ github.event.pull_request.base.ref }}\n          DEFAULT_BRANCH: ${{ github.event.repository.default_branch }}\n        run: |\n          python3',
     "gate: a constant event"),
    (W, 'judge/ops/judge/records_only.py --repo pr', 'pr/ops/judge/records_only.py --repo pr', "the PR's classifier"),
    (W, 'if ro == "true" and event == "pull_request" and into_default and v.get("result") == "skipped":',
     'if ro == "true" and into_default and v.get("result") == "skipped":', "gate: records only on a push"),
    (W, 'if ro == "true" and event == "pull_request" and into_default and v.get("result") == "skipped":',
     'if ro == "true" and event == "pull_request" and into_default:', "gate: records only although the full verdict ran"),
    (W, 'if ro == "false" and v.get("result") == "success":', 'if v.get("result") == "success":',
     "gate: a full pass without a classifier output"),
    (W, 'if c.get("result") != "success":', 'if False:', "gate: a failed classifier"),
    (W, 'if ro == "false" and v.get("result") == "success":', 'if ro == "false" and v.get("result") in ("success", "skipped"):',
     "gate: skipped counts as success"),
    (W, "  policy:\n    needs: classify\n    if: needs.classify.outputs.records_only != 'true'\n",
     "  policy:\n    needs: classify\n    if: always()\n", "policy runs on records only (or never skips)"),
    (W, "    if: always() && needs.classify.outputs.records_only != 'true'\n    runs-on: ubuntu-24.04\n    timeout-minutes: 60\n    permissions:",
     "    if: needs.classify.outputs.records_only != 'true'\n    runs-on: ubuntu-24.04\n    timeout-minutes: 60\n    permissions:",
     "full verdict skipped when an upstream job fails"),
    (W, "    needs: [classify, verdict]\n    if: always()\n", "    needs: [classify, verdict]\n", "the gate is skipped on failure"),
    (W, "    name: judge-verdict (full)\n", "    name: judge-verdict\n", "two jobs named judge-verdict"),
    (W, "    needs: [classify, reference, policy, untrusted, project-linux, project-macos]\n",
     "    needs: [classify, reference, untrusted, project-linux, project-macos]\n", "verdict ignores policy"),
]


def main(argv):
    if len(argv) != 2:
        print(__doc__.strip().splitlines()[4], file=sys.stderr)
        return 2
    src = {C: os.path.abspath(argv[0]), W: os.path.abspath(argv[1])}
    texts = {k: open(v).read() for k, v in src.items()}
    tmp = tempfile.mkdtemp(prefix="rf-mutants-", dir=os.environ.get("SCRATCH") or None)
    survived, missing = [], []
    try:
        for i, (which, old, new, what) in enumerate(MUTANTS):
            if texts[which].count(old) != 1:
                missing.append((i, what))
                continue
            paths = {}
            for k in (C, W):
                paths[k] = os.path.join(tmp, "%d-%s" % (i, os.path.basename(src[k])))
                with open(paths[k], "w") as f:
                    f.write(texts[k].replace(old, new) if k == which else texts[k])
            r = subprocess.run([sys.executable, "-I", os.path.join(HERE, "test-records-only.py"), paths[C], paths[W]],
                               capture_output=True, text=True, env=dict(os.environ, SCRATCH=tmp))
            killed = r.returncode != 0
            print("%-8s %2d %s" % ("killed" if killed else "SURVIVED", i, what))
            if not killed:
                survived.append((i, what))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    for i, what in missing:
        print("MISSING  %2d %s (text not found exactly once)" % (i, what))
    print("%d mutants, %d survived, %d missing" % (len(MUTANTS), len(survived), len(missing)))
    return 1 if survived or missing else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
