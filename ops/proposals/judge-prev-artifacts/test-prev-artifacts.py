#!/usr/bin/env python3
"""Tests for ops/proposals/judge-prev-artifacts.md (#1016): the verdict takes an earlier run's
ratchet baseline and gates report only by the ids that run's judge-artifacts job recorded.

usage: test-prev-artifacts.py [SCRIPT [CI_YML]]   (or cargo xtask protected-tests, once moved)

SCRIPT is the prev_artifacts.py under test (default: ops/judge/prev_artifacts.py if it exists,
else the proposal's copy), CI_YML the workflow (default: .github/workflows/ci.yml), as the
protected-test runner passes its targets (P5). Three parts, each case asserting the published
result (ADR 0036 clause 3):

1. `resolve()` against a fake GitHub API: every way it ends (found, none-ever, legacy, each
   missing branch, each infra branch), with the nearest valid input beside each.
2. `main()` with a fake `gh` on PATH: the output lines, the infra exit, a bad --repo.
3. The workflow: the recorder job's script (cut from CI_YML) run on each input, and the wiring
   the recorder's trust rests on (no job may write check runs; downloads by id).
Exit 0 = all pass.
"""
from __future__ import annotations

import os
import sys

# Run by the protected-test runner, `env python3` may be macOS's 3.9: rerun once under the
# interpreter its `python=` tool names (JPDF_TOOL_PYTHON), as test-arith-lint.py does.
_PY = os.environ.get("JPDF_TOOL_PYTHON")
if _PY and os.environ.get("JPDF_TEST_REEXEC") != _PY:
    os.environ["JPDF_TEST_REEXEC"] = _PY
    os.execv(_PY, [_PY, "-I", os.path.abspath(__file__), *sys.argv[1:]])

import base64
import copy
import importlib.util
import re
import subprocess
import tempfile
import textwrap
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
LIVE = REPO / "ops/judge/prev_artifacts.py"
SCRIPT = Path(sys.argv[1]) if len(sys.argv) > 1 else (LIVE if LIVE.exists() else HERE / "prev_artifacts.py")
CI = Path(sys.argv[2]) if len(sys.argv) > 2 else REPO / ".github/workflows/ci.yml"

spec = importlib.util.spec_from_file_location("prev_artifacts", SCRIPT)
assert spec and spec.loader
P = importlib.util.module_from_spec(spec)
spec.loader.exec_module(P)

R = "o/r"
SHA = "a" * 40
RID = 100
WF = ".github/workflows/ci.yml"
RUNS = f"repos/{R}/actions/workflows/ci.yml/runs?branch=main&status=success&per_page=30"
CONTENTS = f"repos/{R}/contents/{WF}?ref={SHA}"
JOBS = f"repos/{R}/actions/runs/{RID}/jobs?per_page=100"
NOTES = f"repos/{R}/check-runs/555/annotations?per_page=100"
ART = f"repos/{R}/actions/artifacts/"
WITH_JOB = "jobs:\n  verdict:\n    x: 1\n  judge-artifacts:\n    needs: verdict\n"
WITHOUT_JOB = "jobs:\n  verdict:\n    x: 1\n  # judge-artifacts:\n    judge-artifacts:\n"

failures: list[str] = []
count = 0


def check(name: str, ok: bool, detail: str = "") -> None:
    global count
    count += 1
    if not ok:
        failures.append(f"{name}: {detail}")


def b64(text: str) -> str:
    return base64.b64encode(text.encode()).decode()


def run(**over: object) -> dict:
    r = {"id": RID, "event": "push", "head_branch": "main", "conclusion": "success", "path": WF, "head_sha": SHA}
    r.update(over)
    return r


def art(name: str, run_id: int = RID, expired: object = False) -> dict:
    return {"id": 0, "name": name, "workflow_run": {"id": run_id}, "expired": expired}


def note(message: str, title: str = "judge-artifacts", level: str = "notice") -> dict:
    return {"path": ".github", "title": title, "annotation_level": level, "message": message}


def world(record: str = "ratchet-baseline=7 gates-report=none") -> dict:
    return {
        RUNS: {"workflow_runs": [run()]},
        CONTENTS: {"content": b64(WITH_JOB)},
        JOBS: {"jobs": [
            {"name": "judge-verdict (full)", "conclusion": "success",
             "check_run_url": f"https://api.github.com/repos/{R}/check-runs/554"},
            {"name": "judge-artifacts", "conclusion": "success",
             "check_run_url": f"https://api.github.com/repos/{R}/check-runs/555"}]},
        NOTES: [note("Due to capacity constraints, jobs may queue.", title=""), note(record)],
        ART + "7": art("ratchet-baseline"),
        ART + "8": art("gates-report"),
    }


def fake(w: dict):
    def api(path: str) -> object:
        if path not in w:
            raise AssertionError(f"unexpected call {path}")
        v = w[path]
        if isinstance(v, Exception):
            raise v
        return copy.deepcopy(v)
    return api


def expect(name: str, w: dict, status: str, baseline: str = "", gates: str = "", run_id: str | None = None) -> None:
    try:
        out, log = P.resolve(fake(w), R)
    except P.ApiError as e:
        check(name, False, f"infra {e}")
        return
    except AssertionError as e:
        check(name, False, str(e))
        return
    want = {"status": status, "run_id": run_id if run_id is not None else (str(RID) if status != "none-ever" else ""),
            "baseline_id": baseline, "gates_id": gates}
    check(name, out == want, f"got {out}, want {want}; log {log}")
    check(name + " (logs a line)", len(log) == 1 and bool(log[0]), f"log {log}")


def expect_infra(name: str, w: dict) -> None:
    try:
        out, _ = P.resolve(fake(w), R)
    except P.ApiError:
        check(name, True)
        return
    except AssertionError as e:
        check(name, False, str(e))
        return
    check(name, False, f"no infra failure, got {out}")


def mut(f) -> dict:
    w = world()
    f(w)
    return w


# ---------------------------------------------------------------- 1. resolve()
expect("found, push run, no gates report", world(), "found", "7")
expect("found, schedule run with gates report", mut(lambda w: (
    w[RUNS]["workflow_runs"].__setitem__(0, run(event="schedule")),
    w[NOTES].__setitem__(1, note("ratchet-baseline=7 gates-report=8")))), "found", "7", "8")

# The run: the newest one passing every filter; none-ever when none does.
expect("none-ever: no runs", mut(lambda w: w[RUNS].__setitem__("workflow_runs", [])), "none-ever")
for field, bad in [("event", "pull_request"), ("event", "workflow_dispatch"), ("head_branch", "mainx"),
                   ("conclusion", "failure"), ("path", ".github/workflows/other.yml"), ("id", "100")]:
    expect(f"none-ever: the only run has {field}={bad!r}",
           mut(lambda w, f=field, b=bad: w[RUNS].__setitem__("workflow_runs", [run(**{f: b})])), "none-ever")
    expect(f"skips a newer run with {field}={bad!r}",
           mut(lambda w, f=field, b=bad: w[RUNS].__setitem__("workflow_runs", [run(**{f: b}), run()])), "found", "7")
expect("takes the newest of two good runs (an older one is never read)", mut(lambda w: w[RUNS].__setitem__(
    "workflow_runs", [run(), run(id=99, head_sha="b" * 40)])), "found", "7")

# Infra: every read before the record.
for name, f in [
    ("run list error", lambda w: w.__setitem__(RUNS, P.ApiError("HTTP 502"))),
    ("run list shape", lambda w: w.__setitem__(RUNS, {"total_count": 0})),
    ("head_sha not a sha", lambda w: w[RUNS].__setitem__("workflow_runs", [run(head_sha="main")])),
    ("ci.yml read error", lambda w: w.__setitem__(CONTENTS, P.ApiError("HTTP 404"))),
    ("ci.yml no content", lambda w: w.__setitem__(CONTENTS, {"type": "dir"})),
    ("ci.yml not UTF-8", lambda w: w.__setitem__(CONTENTS, {"content": base64.b64encode(b"\xff\xfe").decode()})),
    ("jobs read error", lambda w: w.__setitem__(JOBS, P.ApiError("HTTP 500"))),
    ("jobs shape", lambda w: w.__setitem__(JOBS, {"total_count": 2})),
    ("annotations read error", lambda w: w.__setitem__(NOTES, P.ApiError("HTTP 500"))),
    ("annotations shape", lambda w: w.__setitem__(NOTES, {"message": "x"})),
]:
    expect_infra("infra: " + name, mut(f))

# Legacy: the run's own ci.yml defines no judge-artifacts job (a comment or deeper key isn't one).
expect("legacy: ci.yml without the job", mut(lambda w: w.__setitem__(CONTENTS, {"content": b64(WITHOUT_JOB)})), "legacy")
expect("found: the job key with trailing spaces", mut(lambda w: w.__setitem__(
    CONTENTS, {"content": b64("jobs:\n  judge-artifacts:  \n")})), "found", "7")

# Missing: the job.
expect("missing: no judge-artifacts job in the run", mut(lambda w: w[JOBS]["jobs"].pop()), "missing")
expect("missing: two judge-artifacts jobs", mut(lambda w: w[JOBS]["jobs"].append(dict(w[JOBS]["jobs"][1]))), "missing")
for concl in ["skipped", "failure", "cancelled", None]:
    expect(f"missing: job concluded {concl!r}", mut(lambda w, c=concl: w[JOBS]["jobs"][1].__setitem__("conclusion", c)), "missing")
for url in ["https://api.github.com/repos/o/r/check-runs/", "https://api.github.com/repos/o/r/check-runs/555/x",
            "https://evil.example/repos/o/r/check-runs/555", "https://api.github.com/repos/o/r/check-runs/\u0665\u0665\u0665", None]:
    expect(f"missing: check run url {url!r}", mut(lambda w, u=url: w[JOBS]["jobs"][1].__setitem__("check_run_url", u)), "missing")

# Missing: the annotation.
expect("missing: no record notice", mut(lambda w: w[NOTES].pop()), "missing")
expect("missing: two record notices", mut(lambda w: w[NOTES].append(note("ratchet-baseline=7 gates-report=none"))), "missing")
expect("missing: record as a warning", mut(lambda w: w[NOTES].__setitem__(
    1, note("ratchet-baseline=7 gates-report=none", level="warning"))), "missing")
expect("missing: title differs by case", mut(lambda w: w[NOTES].__setitem__(
    1, note("ratchet-baseline=7 gates-report=none", title="Judge-artifacts"))), "missing")
for msg in "ratchet-baseline=7 | ratchet-baseline=7 gates-report= | ratchet-baseline=7  gates-report=none | " \
           " ratchet-baseline=7 gates-report=none | ratchet-baseline=7 gates-report=none\n | ratchet-baseline=x gates-report=none | " \
           "ratchet-baseline=7 gates-report=None | ratchet-baseline=\u0667 gates-report=none | " \
           "gates-report=none ratchet-baseline=7 | ratchet-baseline= gates-report=none".split(" | "):
    expect(f"missing: record {msg!r}", mut(lambda w, m=msg: w[NOTES].__setitem__(1, note(m))), "missing")

# Missing: each artifact (404, another name, another run, expired or unknown expiry).
for which, aid, name, rec in [("baseline", "7", "ratchet-baseline", "ratchet-baseline=7 gates-report=8"),
                              ("gates", "8", "gates-report", "ratchet-baseline=7 gates-report=8")]:
    for why, val in [("404", P.ApiError("HTTP 404")), ("another name", art("gates-report" if which == "baseline" else "ratchet-baseline")),
                     ("another run", art(name, run_id=99)), ("no run", {"name": name, "expired": False}),
                     ("expired", art(name, expired=True)), ("expiry unknown", art(name, expired=None)), ("not a dict", [1])]:
        expect(f"missing: {which} artifact {why}",
               mut(lambda w, r=rec, a=aid, v=val: (w[NOTES].__setitem__(1, note(r)), w.__setitem__(ART + a, v))), "missing")
expect("found: gates none reads no gates artifact", mut(lambda w: w.__delitem__(ART + "8")), "found", "7")

# ---------------------------------------------------------------- 2. main() with a fake gh
with tempfile.TemporaryDirectory() as tmp:
    t = Path(tmp)
    (t / "bin").mkdir()
    answers = {k: v for k, v in world().items() if not isinstance(v, Exception)}
    import json
    (t / "answers.json").write_text(json.dumps({k.replace(R, "jacobdam/jpdf3"): v for k, v in answers.items()}))
    gh = t / "bin" / "gh"
    gh.write_text(textwrap.dedent(f"""\
        #!{sys.executable} -I
        import json, os, sys
        if os.environ.get("FAKE_GH_FAIL"):
            sys.stderr.write("HTTP 502: Bad Gateway\\n"); sys.exit(1)
        a = json.load(open({str(t / 'answers.json')!r}))
        p = sys.argv[2]
        if sys.argv[1] != "api" or p not in a:
            sys.stderr.write("HTTP 404: " + p + "\\n"); sys.exit(1)
        print(json.dumps(a[p]))
        """))
    gh.chmod(0o755)
    env = {"PATH": f"{t / 'bin'}:/usr/bin:/bin", "HOME": tmp}

    def main_run(*args: str, extra: dict | None = None) -> subprocess.CompletedProcess:
        return subprocess.run([sys.executable, "-I", str(SCRIPT), *args], capture_output=True, text=True,
                              env={**env, **(extra or {})})

    out = t / "out"
    p = main_run("--repo", "jacobdam/jpdf3", "--out", str(out))
    lines = out.read_text().splitlines() if out.exists() else []
    check("main: found writes the four outputs", p.returncode == 0 and lines ==
          ["status=found", f"run_id={RID}", "baseline_id=7", "gates_id="], f"{p.returncode} {lines} {p.stderr}")
    out.unlink(missing_ok=True)
    p = main_run("--repo", "jacobdam/jpdf3", "--out", str(out), extra={"FAKE_GH_FAIL": "1"})
    check("main: an infra failure exits 1 with the marker and writes nothing",
          p.returncode == 1 and P.INFRA_MARKER in p.stdout and not out.exists(), f"{p.returncode} {p.stdout} {p.stderr}")
    for bad in ["jacobdam/jpdf3/x", "jacobdam", "-R/x", "a b/c", "o/r?x=1"]:
        p = main_run("--repo", bad, "--out", str(out))
        check(f"main: --repo {bad!r} refused before any read", p.returncode != 0 and not out.exists()
              and "--repo" in p.stderr and P.INFRA_MARKER not in p.stdout, f"{p.returncode} {p.stdout} {p.stderr}")

# ---------------------------------------------------------------- 3. the workflow
ci = CI.read_text()
jobs = {m.group(1): m.start() for m in re.finditer(r"^  ([a-z][a-z0-9-]*):[ \t]*$", ci, re.M)}
order = sorted(jobs.items(), key=lambda kv: kv[1])
blocks = {name: ci[start:(order[i + 1][1] if i + 1 < len(order) else len(ci))] for i, (name, start) in enumerate(order)}
rec = blocks.get("judge-artifacts", "")
check("ci: a judge-artifacts job exists", bool(rec), f"jobs {sorted(jobs)}")
check("ci: no job may write check runs or take every permission",
      not re.search(r"^\s*(checks:\s*write|permissions:\s*write)", ci, re.M), "found a grant")
check("ci: judge-artifacts takes no token", re.search(r"^    permissions: \{\}[ \t]*$", rec, re.M) is not None, rec[:300])
check("ci: judge-artifacts runs on a successful main verdict only",
      "if: needs.verdict.result == 'success' && github.ref == 'refs/heads/main' && github.event_name != 'pull_request'" in rec, "")
check("ci: judge-artifacts runs no action and checks out nothing", "uses:" not in rec, "")
ver = blocks.get("verdict", "")
check("ci: verdict outputs the ids of its own uploads",
      "baseline_id: ${{ steps.publish.outputs.artifact-id }}" in ver and "gates_id: ${{ steps.gates.outputs.artifact-id }}" in ver, "")
check("ci: the ids come from the ratchet-baseline and gates-report uploads",
      re.search(r"id: publish\n(?:.*\n){0,3}\s+uses: actions/upload-artifact@[^\n]*\n\s+with:\n\s+name: ratchet-baseline\n", ver) is not None
      and re.search(r"id: gates\n(?:.*\n){0,3}\s+uses: actions/upload-artifact@[^\n]*\n\s+with:\n\s+name: gates-report\n", ver) is not None, "")
check("ci: verdict reads checks", re.search(r"^      checks: read\b", ver, re.M) is not None, "")
check("ci: verdict locates the record with prev_artifacts.py",
      'python3 -I judge/ops/judge/prev_artifacts.py --repo "$GITHUB_REPOSITORY" --out "$GITHUB_OUTPUT"' in ver, "")
dl = re.findall(r"artifact-ids: \$\{\{ steps\.base\.outputs\.(\w+) \}\}\n\s+run-id: \$\{\{ steps\.base\.outputs\.run_id \}\}", ver)
check("ci: both downloads go by the recorded id and run", sorted(dl) == ["baseline_id", "gates_id"], f"{dl}")
by_name = re.findall(r"-n (ratchet-baseline|gates-report)\b", ver)
check("ci: a by-name download only under the legacy step",
      len(by_name) == 2 and re.search(r"if: steps\.base\.outputs\.status == 'legacy'\n(?:.*\n){0,6}.*-n ratchet-baseline", ver) is not None,
      f"{by_name}")

m = re.search(r"python3 -I - <<'RECORD'\n(.*?)\n\s*RECORD\n", rec, re.S)
check("ci: the recorder script is found", m is not None, "")
if m:
    body = textwrap.dedent(m.group(1))

    def record(b: str, g: str, nightly: str) -> subprocess.CompletedProcess:
        return subprocess.run([sys.executable, "-I", "-c", body], capture_output=True, text=True,
                              env={"BASELINE_ID": b, "GATES_ID": g, "NIGHTLY": nightly, "PATH": "/usr/bin:/bin"})

    for b, g, nightly, want in [
        ("7", "", "false", "::notice title=judge-artifacts::ratchet-baseline=7 gates-report=none"),
        ("7", "8", "true", "::notice title=judge-artifacts::ratchet-baseline=7 gates-report=8"),
        ("", "", "false", None), ("x", "", "false", None), ("\u0667", "", "false", None), ("7 ", "", "false", None),
        ("7", "", "true", None), ("7", "x", "true", None), ("7", "8", "false", None), ("7", "8\n", "true", None),
    ]:
        p = record(b, g, nightly)
        if want is None:
            check(f"recorder refuses {b!r} {g!r} nightly={nightly}", p.returncode != 0 and p.stdout == "", f"{p.stdout!r}")
        else:
            check(f"recorder prints {b!r} {g!r} nightly={nightly}", p.returncode == 0 and p.stdout == want + "\n", f"{p.stdout!r} {p.stderr}")
            note_msg = want.split("::", 2)[2]
            check(f"recorder output reads back ({note_msg})", P.RECORD.fullmatch(note_msg) is not None, "")

for f in failures:
    print("FAIL", f)
print(f"{count - len(failures)}/{count} passed ({SCRIPT}, {CI})")
sys.exit(1 if failures else 0)
