#!/usr/bin/env python3
"""Hand mutants for ops/proposals/ci-docs-fast-path.md: each line of MUTANTS replaces one exact
text in the classifier or the workflow copy, and the test must fail on the mutated copy. A
mutant whose text isn't found is an error, not a kill.

usage: mutants.py TEST CLASSIFIER WORKFLOW   (the proposal's copies; scratch under $SCRATCH)
Exit 0 when every mutant is killed.
"""
import os
import shutil
import subprocess
import sys
import tempfile

C, W = "classifier", "workflow"
MUTANTS = [  # (file, old, new, what it breaks)
    (C, 'if not path.endswith(".md"):', 'if False:', "any file type under ops/ and docs/"),
    (C, 'if not all(SEGMENT.fullmatch(seg) for seg in path.split("/")):', 'if False:', "dot segments and spaces"),
    (C, 'SEGMENT = re.compile(NAME)', 'SEGMENT = re.compile(r"[^/]+")', "any segment"),
    (C, 'low.startswith(DOC_EXCLUDED)', 'path.startswith(DOC_EXCLUDED)', "ops/Judge/ passes (case folding)"),
    (C, 'and not low.startswith(DOC_EXCLUDED)', '', "protected ops paths pass"),
    (C, '"ops/judge/", "ops/driver/", "ops/rulesets/", "ops/protected-tests/"', '"ops/judge/", "ops/driver/", "ops/rulesets/"', "ADR 0014 tests pass"),
    (C, '"ops/judge/", "ops/driver/"', '"ops/judge"', "ops/judge without the slash: ops/judgement.md refused, ops/driver passes"),
    (C, 'DOC_DIRS = ("docs/", "ops/")', 'DOC_DIRS = ("docs", "ops")', "Docs-like prefixes: ops-x/, docsx/"),
    (C, 'top = path in DOC_TOP', 'top = path.lower() in [t.lower() for t in DOC_TOP] or path.endswith(".md") and "/" not in path', "any top-level Markdown, CONSTITUTION.md included"),
    (C, 'top = path in DOC_TOP', 'top = path.lower() in [t.lower() for t in DOC_TOP]', "claude.md passes"),
    (C, 'under = path.startswith(DOC_DIRS)', 'under = "/" in path', "any directory"),
    (C, 'if status == "A" and old == NONE and new == FILE:\n        return True, "new docs file"', 'if status == "A":\n        return True, "new docs file"', "new 100755, 120000, 160000 docs pass"),
    (C, 'if status == "M" and old == FILE and new == FILE:\n        return True, "edited docs file"', 'if status in "MD":\n        return True, "edited docs file"', "deletes and mode changes pass"),
    # Equivalent, not listed: `docs = "--docs" in argv` (a `--docs` not first fails the usage
    # check either way).
    (C, '(classify_doc if docs else classify)(e)', 'classify_doc(e)', "records mode passes docs"),
    (C, '(classify_doc if docs else classify)(e)', 'classify(e)', "--docs ignored"),
    (W, '[ "$docs" = true ] || docs=false', ':', "any docs output is passed on"),
    (W, '"$GITHUB_SHA") || docs=false', '"$GITHUB_SHA") || true', "a failing docs classifier's output counts"),
    (W, '              if [ "$out" != true ]; then\n', '              if true; then\n', "records PR also docs only"),
    (W, '--docs --repo pr "$p1" "$GITHUB_SHA"', '--docs --repo pr "$p2" "$GITHUB_SHA"', "docs diff against the head"),
    (W, '  [ "$p2" = "$HEAD_SHA" ]; then', '  true; then', "a merge of another head"),
    (W, "    if: needs.classify.outputs.docs_only == 'true'\n", "    if: always()\n", "docs-checks on every run"),
    (W, '        run: cargo xtask check-instructions\n', '        run: "true"\n', "check-instructions not run"),
    (W, '        run: cargo xtask check-specs\n', '        run: "true"\n', "check-specs not run"),
    (W, '      - name: cargo xtask check-instructions\n', '      - name: cargo xtask check-instructions\n        continue-on-error: true\n', "a failing check-instructions leaves docs-checks green"),
    (W, "  project-linux:\n    needs: classify\n    if: needs.classify.outputs.records_only != 'true' && needs.classify.outputs.docs_only != 'true'",
     "  project-linux:\n    needs: classify\n    if: needs.classify.outputs.records_only != 'true'", "project-linux runs on docs only (harmless, but the gate never sees it)"),
    (W, "  policy:\n    needs: classify\n    if: needs.classify.outputs.records_only != 'true'",
     "  policy:\n    needs: classify\n    if: needs.classify.outputs.records_only != 'true' && needs.classify.outputs.docs_only != 'true'", "policy skipped on docs only"),
    (W, '    needs: [classify, verdict, policy, docs-checks]', '    needs: [classify, verdict]', "gate can't see policy or docs-checks"),
    (W, 'and p.get("result") == "success" and d.get("result") == "success"):', 'and d.get("result") == "success"):', "gate: policy not required"),
    (W, 'and p.get("result") == "success" and d.get("result") == "success"):', 'and p.get("result") == "success"):', "gate: docs-checks not required"),
    (W, 'if (ro == "false" and do == "true" and fast_ok and', 'if (ro == "false" and do == "true" and', "gate: docs only on a push or another base"),
    (W, 'if (ro == "false" and do == "true" and fast_ok and v.get("result") == "skipped"', 'if (ro == "false" and do == "true" and fast_ok', "gate: docs only with a run full verdict"),
    (W, 'if ro == "true" and do == "false" and fast_ok', 'if ro == "true" and fast_ok', "gate: records only without docs_only"),
    (W, 'if ro == "false" and do == "false" and v.get("result") == "success":', 'if ro == "false" and v.get("result") == "success":', "gate: full pass without docs_only"),
]


def main(argv):
    if len(argv) != 3:
        print(__doc__.strip().splitlines()[4], file=sys.stderr)
        return 2
    test = os.path.abspath(argv[0])
    src = {C: os.path.abspath(argv[1]), W: os.path.abspath(argv[2])}
    texts = {k: open(v).read() for k, v in src.items()}
    tmp = tempfile.mkdtemp(prefix="df-mutants-", dir=os.environ.get("SCRATCH") or None)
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
            r = subprocess.run([sys.executable, "-I", test, paths[C], paths[W]],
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
