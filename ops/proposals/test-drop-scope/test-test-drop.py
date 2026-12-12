#!/usr/bin/env python3
"""Tests for ops/proposals/test-drop-scope.md: an /allow-test-drop approval of a merged PR is
credited only up to the drop its own PR run used, never as slack for another PR (#1362).

usage: test-test-drop.py TEST_DROP VERDICT WORKFLOW   (or cargo xtask protected-tests)

TEST_DROP is ops/judge/test_drop.py, VERDICT ops/judge/verdict.py and WORKFLOW
.github/workflows/ci.yml (or copies with the proposal applied). Three parts:
1. test_drop.py over a fake GitHub API (its gh_json replaced): the record parser, the lookup of a
   merged PR's record, the credit sum (the issue's scenario included), merged_prs and main();
2. verdict.py's split of the approved drop (own_used) and the ratchet on the scenario's numbers;
3. ci.yml: the verdict's record step and judge-verdict's notice step, run with python3 and bash
   over scratch files, and the wiring between them (outputs, needs, permissions).
Scratch files go under $SCRATCH when set, else the system temp directory. Needs bash and
python3 (3.11 or later). Exit 0 = every case passes.
"""
import importlib.util
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

FAILS = []
COUNT = [0]
REPO = "o/r"
SHA_A = "a" * 40
SHA_B = "b" * 40
CRU = "https://api.github.com/repos/o/r/check-runs/"


def check(ok, what):
    COUNT[0] += 1
    if not ok:
        FAILS.append(what)
        print("FAIL:", what)


def load(path, name):
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    sys.path.insert(0, str(Path(path).resolve().parent / "lib"))
    spec.loader.exec_module(mod)
    return mod


# ------------------------------------------------------------------ a fake GitHub API
def owner(n, at="2026-12-10T10:00:00Z", url=None):
    return {"user": {"login": "jacobdam"}, "body": f"/allow-test-drop {n}", "created_at": at, "html_url": url or f"c{n}"}


def note(msg, title="jpdf-test-drop", level="notice"):
    return {"annotation_level": level, "title": title, "message": msg}


def pr_api(pr, head, comments, runs=None, jobs=None, anns=None, job_id=None):
    """The API paths test_drop.py reads for one merged PR, with one successful run by default."""
    job_id = job_id or 9000 + pr
    run_id = 5000 + pr
    if runs is None:
        runs = [{"id": run_id, "event": "pull_request", "conclusion": "success", "head_sha": head,
                 "path": ".github/workflows/ci.yml"}]
    if jobs is None:
        jobs = [{"id": job_id, "name": "judge-verdict", "conclusion": "success", "check_run_url": f"{CRU}{job_id}"},
                {"id": job_id + 1, "name": "judge-verdict (full)", "conclusion": "success",
                 "check_run_url": f"{CRU}{job_id + 1}"}]
    api = {
        f"repos/{REPO}/issues/{pr}/comments?per_page=100": [comments],
        f"repos/{REPO}/pulls/{pr}": {"number": pr, "head": {"sha": head}},
        f"repos/{REPO}/actions/workflows/ci.yml/runs?event=pull_request&status=success&head_sha={head}&per_page=100":
            {"workflow_runs": runs},
    }
    for r in runs:
        api[f"repos/{REPO}/actions/runs/{r['id']}/jobs?per_page=100"] = {"jobs": jobs}
    api[f"repos/{REPO}/check-runs/{job_id}/annotations?per_page=100"] = [anns if anns is not None else []]
    return api


def install(T, api, calls=None):
    def gh_json(*args):
        path = [a for a in args if not a.startswith("--")][-1]
        if calls is not None:
            calls.append(path)
        if path not in api:
            raise subprocess.CalledProcessError(1, ["gh", "api", path], "", "HTTP 404")
        return json.loads(json.dumps(api[path]))
    T.gh_json = gh_json


def no_record(T, fn):
    try:
        fn()
    except T.NoRecord:
        return True
    return False


# ------------------------------------------------------------------ 1. test_drop.py
def test_drop_cases(T):
    rec = T.record_from_annotations
    check(rec([note("own-used=10")]) == 10, "record: one notice")
    check(rec([note("own-used=0")]) == 0, "record: zero is a record")
    check(rec([note("own-used=9999999")]) == 9999999, "record: seven digits")
    check(rec([note("x", title="other"), note("own-used=3"), "junk", None]) == 3, "record: other titles and junk ignored")
    for bad, why in (([], "none"), ([note("own-used=1"), note("own-used=1")], "two"),
                     ([note("own-used=1", level="warning")], "warning"), ([note("own-used=12345678")], "eight digits"),
                     ([note("own-used=")], "empty"), ([note("own-used=10 ")], "trailing space"),
                     ([note("own-used=10\n")], "trailing newline"), ([note("own-used=١٠")], "Arabic-Indic"),
                     ([note("own-used=-1")], "negative"), ([note("allowed=10")], "other key"),
                     ([{"annotation_level": "notice", "title": "jpdf-test-drop", "message": 10}], "number message"),
                     ([note("own-used=10", title="jpdf-test-drop ")], "near title only")):
        check(no_record(T, lambda b=bad: rec(b)), f"record: refused ({why})")

    def used(api):
        install(T, api)
        return T.used_drop(REPO, 7)

    base = pr_api(7, SHA_A, [owner(50)], anns=[note("own-used=10")])
    check(used(base) == 10, "used_drop: the merged PR's record")
    two = pr_api(7, SHA_A, [], runs=[
        {"id": 5001, "event": "pull_request", "conclusion": "success", "head_sha": SHA_A, "path": ".github/workflows/ci.yml"},
        {"id": 5003, "event": "pull_request", "conclusion": "success", "head_sha": SHA_A, "path": ".github/workflows/ci.yml"},
        {"id": 5009, "event": "push", "conclusion": "success", "head_sha": SHA_A, "path": ".github/workflows/ci.yml"},
        {"id": 5008, "event": "pull_request", "conclusion": "failure", "head_sha": SHA_A, "path": ".github/workflows/ci.yml"},
        {"id": 5007, "event": "pull_request", "conclusion": "success", "head_sha": SHA_B, "path": ".github/workflows/ci.yml"},
        {"id": 5006, "event": "pull_request", "conclusion": "success", "head_sha": SHA_A, "path": ".github/workflows/other.yml"},
        {"id": True, "event": "pull_request", "conclusion": "success", "head_sha": SHA_A, "path": ".github/workflows/ci.yml"}],
        anns=[note("own-used=4")])
    calls = []
    install(T, two, calls)
    check(T.used_drop(REPO, 7) == 4 and f"repos/{REPO}/actions/runs/5003/jobs?per_page=100" in calls,
          "used_drop: newest successful pull_request ci.yml run at the head (5003), others filtered")
    for bogus in (99999.0, "99999"):
        api = pr_api(7, SHA_A, [], runs=[
            {"id": 5003, "event": "pull_request", "conclusion": "success", "head_sha": SHA_A, "path": ".github/workflows/ci.yml"},
            {"id": bogus, "event": "pull_request", "conclusion": "success", "head_sha": SHA_A, "path": ".github/workflows/ci.yml"}],
            anns=[note("own-used=4")])
        api[f"repos/{REPO}/actions/runs/{bogus}/jobs?per_page=100"] = {"jobs": [
            {"id": 9100, "name": "judge-verdict", "conclusion": "success", "check_run_url": f"{CRU}9100"}]}
        api[f"repos/{REPO}/check-runs/9100/annotations?per_page=100"] = [[note("own-used=99")]]
        try:
            install(T, api)
            ok = T.used_drop(REPO, 7) == 4
        except Exception:  # noqa: BLE001 - a mutant that keeps the bogus id may raise
            ok = False
        check(ok, f"used_drop: a run id {bogus!r} (not an int) is never picked, even as the largest")
    refusals = {
        "head sha not 40 hex": {**base, f"repos/{REPO}/pulls/7": {"head": {"sha": SHA_A.upper()}}},
        "no head": {**base, f"repos/{REPO}/pulls/7": {}},
        "no successful run": pr_api(7, SHA_A, [], runs=[]),
        "no judge-verdict job": pr_api(7, SHA_A, [], jobs=[]),
        "judge-verdict failed": pr_api(7, SHA_A, [], jobs=[{"id": 9007, "name": "judge-verdict", "conclusion": "failure",
                                                           "check_run_url": f"{CRU}9007"}],
                                       anns=[note("own-used=1")]),
        "two judge-verdict jobs": pr_api(7, SHA_A, [], jobs=[
            {"id": 9007, "name": "judge-verdict", "conclusion": "success", "check_run_url": f"{CRU}9007"},
            {"id": 9008, "name": "judge-verdict", "conclusion": "success", "check_run_url": f"{CRU}9008"}]),
        "check run url of another repo": pr_api(7, SHA_A, [], jobs=[
            {"id": 9007, "name": "judge-verdict", "conclusion": "success",
             "check_run_url": "https://api.github.com/repos/x/r/check-runs/9007"}], anns=[note("own-used=1")]),
        "check run url of another id": pr_api(7, SHA_A, [], jobs=[
            {"id": 9007, "name": "judge-verdict", "conclusion": "success", "check_run_url": f"{CRU}9001"}],
            anns=[note("own-used=1")]),
        "no record": pr_api(7, SHA_A, [], anns=[]),
    }
    for why, api in refusals.items():
        check(no_record(T, lambda a=api: used(a)), f"used_drop: refused ({why})")
    paged = pr_api(7, SHA_A, [], anns=[])
    paged[f"repos/{REPO}/check-runs/9007/annotations?per_page=100"] = [[note("own-used=2")], [note("own-used=2")]]
    check(no_record(T, lambda: used(paged)), "used_drop: records on two annotation pages count as two")
    gone = dict(base)
    del gone[f"repos/{REPO}/check-runs/9007/annotations?per_page=100"]
    try:
        used(gone)
        check(False, "used_drop: an API error propagates")
    except subprocess.CalledProcessError:
        check(True, "used_drop: an API error propagates")

    # The allowance: own in full, merged credited min(approval, used).
    A = pr_api(10, SHA_A, [owner(50)], anns=[note("own-used=10")])
    B = pr_api(11, SHA_B, [], anns=[])
    install(T, {**A, **B})
    got = T.allowance(REPO, "jacobdam", 11, [10])
    check((got["allowed"], got["own"], got["merged"]) == (10, 0, 10),
          f"#1362 scenario, B's PR run: A's 50 credited 10, B 0 -> allowed 10 (got {got['allowed']})")
    got = T.allowance(REPO, "jacobdam", None, [10, 11])
    check((got["allowed"], got["own"], got["merged"]) == (10, 0, 10), "#1362 scenario, B's main run: allowed 10")
    check(got["sources"] == [{"pr": 10, "kind": "merged", "allowed": 50, "used": 10, "credited": 10, "comment": "c50"}],
          "sources: the merged credit, with its approval and record")
    B2 = pr_api(11, SHA_B, [owner(40)], anns=[])
    install(T, {**A, **B2})
    got = T.allowance(REPO, "jacobdam", 11, [10])
    check((got["allowed"], got["own"], got["merged"]) == (50, 40, 10), "own approval in full, plus the merged credit")
    check(got["sources"][0]["kind"] == "own" and got["sources"][0]["credited"] == 40, "own source first")
    install(T, {**pr_api(10, SHA_A, [owner(5)], anns=[note("own-used=10")])})
    check(T.allowance(REPO, "jacobdam", None, [10])["merged"] == 5, "merged credit capped by the approval (5 < used 10)")
    install(T, {**pr_api(10, SHA_A, [owner(50)], anns=[])})
    got = T.allowance(REPO, "jacobdam", None, [10])
    check(got["allowed"] == 0 and any("no used-drop record" in e for e in got["errors"]),
          "merged PR with an approval and no record: no credit, an error")
    calls = []
    install(T, {**pr_api(10, SHA_A, [owner(0), owner(50, at="2026-12-09T00:00:00Z")], anns=[note("own-used=9")])}, calls)
    got = T.allowance(REPO, "jacobdam", None, [10])
    check(got["allowed"] == 0 and not any("pulls" in c for c in calls), "withdrawn approval (0 newest): no credit, no lookup")
    install(T, {**pr_api(10, SHA_A, [], anns=[note("own-used=9")])})
    check(T.allowance(REPO, "jacobdam", None, [10])["allowed"] == 0, "merged PR without an approval: no credit")
    install(T, {})
    got = T.allowance(REPO, "jacobdam", 11, [10])
    check(got["allowed"] == 0 and len(got["errors"]) == 2, "comment lookup errors: no credit, both listed")
    api = {**A, f"repos/{REPO}/pulls/10": {"head": {"sha": SHA_A}}}
    del api[f"repos/{REPO}/check-runs/9010/annotations?per_page=100"]
    install(T, api)
    got = T.allowance(REPO, "jacobdam", None, [10])
    check(got["allowed"] == 0 and any("lookup failed" in e for e in got["errors"]), "record API error: no credit, an error")
    install(T, {**pr_api(10, SHA_A, [owner(50)], anns=[note("own-used=10")])})
    got = T.allowance(REPO, "jacobdam", 10, [10])
    check((got["own"], got["merged"]) == (50, 0), "--pr also in the merged list: counted once, as own")

    # merged_prs over the compare API.
    install(T, {f"repos/{REPO}/compare/{SHA_A}...{SHA_B}": {"commits": [{"sha": "c1"}, {"sha": "c2"}, {"sha": "c3"}]},
                f"repos/{REPO}/commits/c1/pulls": [{"number": 10, "merged_at": "t", "base": {"ref": "main"}}],
                f"repos/{REPO}/commits/c2/pulls": [{"number": 12, "merged_at": None, "base": {"ref": "main"}},
                                                   {"number": 13, "merged_at": "t", "base": {"ref": "other"}}],
                f"repos/{REPO}/commits/c3/pulls": [{"number": 10, "merged_at": "t", "base": {"ref": "main"}},
                                                   {"number": 11, "merged_at": "t", "base": {"ref": "main"}}]})
    check(T.merged_prs(REPO, SHA_A, SHA_B) == [10, 11], "merged_prs: merged into main, once each, in order")

    # main(): the whole run, written to --out.
    with tempfile.TemporaryDirectory(dir=os.environ.get("SCRATCH")) as d:
        out = Path(d) / "td.json"

        def run_main(api, *argv):
            install(T, api)
            old = sys.argv
            sys.argv = ["test_drop.py", "--repo", REPO, "--owner", "jacobdam", "--head", SHA_B, "--out", str(out), *argv]
            try:
                T.main()
            finally:
                sys.argv = old
            return json.loads(out.read_text())

        cmp = {f"repos/{REPO}/compare/{SHA_A}...{SHA_B}": {"commits": [{"sha": "c1"}]},
               f"repos/{REPO}/commits/c1/pulls": [{"number": 10, "merged_at": "t", "base": {"ref": "main"}}]}
        got = run_main({**cmp, **A, **B}, "--baseline-sha", SHA_A, "--pr", "11")
        check((got["allowed"], got["own"], got["merged"], got["errors"]) == (10, 0, 10, []),
              "main(), PR run: the merged PR's credit only")
        got = run_main({**cmp, **A, **B}, "--baseline-sha", SHA_A)
        check((got["allowed"], got["merged"]) == (10, 10), "main(), main run: the merged PR's credit")
        got = run_main({**A, **B2}, "--baseline-sha", SHA_A, "--pr", "11")
        check(got["allowed"] == 40 and got["errors"][0].startswith("merged PRs since baseline"),
              "main(): compare error listed, own approval still counted")
        got = run_main({**B2}, "--baseline-sha", SHA_B, "--pr", "11")
        check(got["allowed"] == 40 and got["errors"] == [], "main(): baseline at head reads no compare")


# ------------------------------------------------------------------ 2. verdict.py
def verdict_cases(V):
    for v, want in ((5, 5), (0, 0), (-3, 0), (True, 0), ("5", 0), (None, 0), (2.0, 0)):
        check(V.count(v) == want, f"count({v!r}) == {want}")
    for approved, merged, own, want in ((0, 0, 5, 0), (10, 0, 50, 10), (15, 10, 50, 5), (10, 10, 50, 0),
                                        (10, 15, 0, 0), (60, 10, 50, 50), (5, 0, 0, 0)):
        check(V.own_used(approved, merged, own) == want, f"own_used({approved}, {merged}, {own}) == {want}")
    base = {"files": {}, "pages": {}, "probes": {}, "journeys": {}, "tests_passed": 1000}
    cur = {**base, "tests_passed": 950}
    check(any("test count" in r for r in V.ratchet(cur, base, 10)), "#1362 scenario: a drop of 50 with credit 10 regresses")
    check(V.approved_drop(cur, base, 10) == 0, "#1362 scenario: nothing approved, the baseline keeps 1000")
    a_only = {**base, "tests_passed": 990}
    check(V.approved_drop(a_only, base, 10) == 10 and V.own_used(10, 10, 0) == 0, "A's own drop: credited by its record")
    # drop_allowance and drop_record: the path main() takes from test_drop.json to report.json.
    td = {"allowed": 60, "own": 50, "merged": 10, "sources": [], "errors": []}
    check(V.drop_allowance(td) == (50, 10), "drop_allowance: (own, merged)")
    check(V.drop_allowance({"allowed": 60}) == (0, 0), "drop_allowance: an old output with only allowed counts 0")
    check(V.drop_allowance({"own": "5", "merged": True}) == (0, 0), "drop_allowance: non-int parts count 0")
    for approved, want in ((15, 5), (10, 0), (60, 50), (0, 0)):
        got = V.drop_record(td, approved)
        check(got == {"approved": approved, "own_used": want}, f"drop_record: approved {approved} -> own_used {want} (got {got})")
    # R1.1: X (approved 30, used 30) merged, its credit unreadable in A's run; A (approved 50) drops 10:
    # the run approves 40 within A's own 50, but must not record 40 as A's own use.
    td_err = {"allowed": 50, "own": 50, "merged": 0, "sources": [], "errors": ["PR #9 ...: used-drop lookup failed"]}
    x_red = {**base, "tests_passed": 960}
    approved = V.approved_drop(x_red, base, sum(V.drop_allowance(td_err)))
    check(approved == 40 and V.drop_record(td_err, approved) == {"approved": 40, "own_used": 0},
          "drop_record: any lookup error records own_used 0 (no merged drop moves into this PR's record)")
    for bad in ({**td, "errors": None}, {k: v for k, v in td.items() if k != "errors"}, {**td, "errors": "x"}, {}):
        check(V.drop_record(bad, 15)["own_used"] == 0, f"drop_record: no error list -> own_used 0 ({sorted(bad)})")


# ------------------------------------------------------------------ 3. ci.yml
def job(text, name):
    lines, out, inside = text.split("\n"), [], False
    for line in lines:
        if line == f"  {name}:":
            inside = True
            continue
        if inside and line and not line.startswith("    ") and not line.lstrip().startswith("#"):
            break
        if inside:
            out.append(line)
    return out


def step(lines, name):
    """(step lines, run block) of `- name: NAME` in a job's lines."""
    for i, line in enumerate(lines):
        if line.strip() == f"- name: {name}":
            ind = len(line) - len(line.lstrip())
            body = []
            for nxt in lines[i + 1:]:
                if nxt.strip() and len(nxt) - len(nxt.lstrip()) <= ind:
                    break
                body.append(nxt)
            run, block = [], False
            for b in body:
                if b.strip() == "run: |":
                    block, rind = True, len(b) - len(b.lstrip()) + 2
                    continue
                if block:
                    run.append(b[rind:] if b.strip() else "")
            return body, "\n".join(run) + "\n"
    return None, None


def ci_cases(text, tmp):
    verdict, gate = job(text, "verdict"), job(text, "verdict-gate")
    check("    outputs:" in verdict and "      own_test_drop: ${{ steps.drop-record.outputs.own_used }}" in verdict,
          "verdict: own_test_drop output from the drop-record step")
    check("      checks: read     # read a merged PR's used-drop record on its judge-verdict check run (test_drop.py)" in verdict,
          "verdict: checks: read")
    code = "\n".join(re.sub(r"(^|\s)#.*", "", line) for line in text.split("\n"))
    check(not re.search(r"checks\W*:\s*\W*write|write-all", code), "ci.yml: no job has checks: write")
    check("    needs: [classify, verdict]" in gate and "    name: judge-verdict" in gate,
          "judge-verdict (the record's job) needs the verdict")
    body, rec = step(verdict, "This PR's used test-count drop (pull_request)")
    check(body is not None and "        id: drop-record" in body
          and "        if: github.event_name == 'pull_request'" in body and not any("continue-on-error" in b for b in body),
          "verdict: drop-record step, pull_request only, no continue-on-error")
    order = [l.strip() for l in verdict if l.strip().startswith("- name:")]
    check(order.index("- name: This PR's used test-count drop (pull_request)") == order.index("- name: Verdict (smoke)") + 1,
          "verdict: drop-record right after the smoke verdict")
    for report, want in (({"test_drop": {"approved": 3, "own_used": 3}}, "own_used=3\n"),
                         ({"test_drop": {"approved": 0, "own_used": 0}}, "own_used=0\n"),
                         ({"test_drop": {"own_used": 9999999}}, "own_used=9999999\n"),
                         ({"pass": True}, "own_used=0\n"), ({"test_drop": None}, None), ({"test_drop": {}}, None),
                         ({"test_drop": {"own_used": True}}, None), ({"test_drop": {"own_used": "3"}}, None),
                         ({"test_drop": {"own_used": -1}}, None), ({"test_drop": {"own_used": 10000000}}, None)):
        d = tmp / f"rec{COUNT[0]}"
        (d / "report").mkdir(parents=True)
        (d / "report" / "report.json").write_text(json.dumps(report))
        gout = d / "out"
        gout.write_text("")
        r = subprocess.run(["bash", "-e", "-c", rec], cwd=d, env={**os.environ, "GITHUB_OUTPUT": str(gout)},
                           capture_output=True, text=True)
        ok = (r.returncode == 0 and gout.read_text() == want) if want else (r.returncode != 0 and gout.read_text() == "")
        check(ok, f"drop-record step on {report}: {want!r}")
    body, note_run = step(gate, "Record this PR's used test-count drop (pull_request)")
    check(body is not None
          and "        if: github.event_name == 'pull_request' && needs.verdict.result == 'success'" in body
          and "          OWN_USED: ${{ needs.verdict.outputs.own_test_drop }}" in body,
          "judge-verdict: notice step on a successful pull_request verdict, from the verdict's output")
    for val, ok_ in (("10", True), ("0", True), ("9999999", True), ("", False), ("12345678", False), ("1a", False),
                     ("١", False), (" 1", False), ("1\n::notice title=jpdf-test-drop::own-used=99", False),
                     ("-1", False)):
        for loc in ("C", "C.UTF-8"):
            r = subprocess.run(["bash", "-e", "-c", note_run], env={**os.environ, "OWN_USED": val, "LC_ALL": loc},
                               capture_output=True, text=True)
            if ok_:
                good = r.returncode == 0 and r.stdout == f"::notice title=jpdf-test-drop::own-used={val}\n"
            else:
                good = r.returncode != 0 and "::" not in r.stdout
            check(good, f"notice step, OWN_USED={val!r}, LC_ALL={loc}: {'one notice' if ok_ else 'refused, no command'}")


def main():
    if len(sys.argv) != 4:
        sys.exit(__doc__)
    T = load(sys.argv[1], "test_drop_under_test")
    V = load(sys.argv[2], "verdict_under_test")
    test_drop_cases(T)
    verdict_cases(V)
    with tempfile.TemporaryDirectory(dir=os.environ.get("SCRATCH")) as d:
        ci_cases(Path(sys.argv[3]).read_text(), Path(d))
    print(f"{COUNT[0] - len(FAILS)}/{COUNT[0]} cases pass")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
