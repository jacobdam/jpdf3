#!/usr/bin/env python3
"""The ratchet baseline and gates report of the newest successful main run, by id. PROTECTED.

usage: prev_artifacts.py --repo OWNER/NAME --out FILE   (FILE: the step's GITHUB_OUTPUT)

#1016, ADR 0036 clause 1. Any job of a run can upload or replace an artifact by name, so the
verdict takes an earlier run's `ratchet-baseline` and `gates-report` only by the ids that run's
`judge-artifacts` job recorded as a notice on its own check run, which no other job can write.
The run is the newest successful `ci.yml` run on main whose event is `push` or `schedule` (as
before). Appends to FILE:

    status=found|missing|none-ever|legacy
    run_id=<the run's id, or empty>
    baseline_id=<the ratchet-baseline id, or empty>
    gates_id=<the gates-report id, or empty>

Every case is one of these (ADR 0036 clause 2):

- `none-ever`: no such run among the newest 30 (as before).
- `legacy`: the run's own ci.yml (at its head commit) defines no `judge-artifacts` job, so it
  predates the record; the workflow downloads by name, as before #1016. This holds only until
  the first successful run after the change is applied: every later run defines the job.
- `found`: the job is in the run, succeeded, wrote exactly one notice titled `judge-artifacts`
  that reads `ratchet-baseline=<id> gates-report=<id or none>`, and each id names an unexpired
  artifact of that name in that run. `baseline_id` is then a number, `gates_id` a number or
  empty (a push run uploads no gates report).
- `missing`: anything else once the job is defined; `verdict.py` fails it as a judge alarm.

A rerun of failed jobs carries the record job into the new attempt as a new check run with no
annotations, so the record is read from the earliest attempt whose job has the same start.

A failed read of the run list, the run's ci.yml, its jobs (of any attempt) or the annotations,
or of an artifact with any status but 404, prints JUDGE-INFRA-FAILURE and exits 1. An artifact
that reads 404 (deleted) is `missing`. Exit 0 otherwise.
"""
from __future__ import annotations

import argparse
import base64
import json
import re
import subprocess
import sys
from typing import Callable

INFRA_MARKER = "JUDGE-INFRA-FAILURE"
WORKFLOW = ".github/workflows/ci.yml"
JOB = "judge-artifacts"
EVENTS = ("push", "schedule")
NUM = r"[0-9]+"  # not \d, which takes any Unicode digit
RECORD = re.compile(rf"ratchet-baseline=({NUM}) gates-report=({NUM}|none)")
JOB_DEFINED = re.compile(rf"^  {JOB}:[ \t]*$", re.M)
CHECK_RUN = re.compile(rf"https://api\.github\.com/repos/[^/]+/[^/]+/check-runs/({NUM})")


MAX_ATTEMPTS = 50  # GitHub allows at most 50 attempts of a run


class ApiError(Exception):
    def __init__(self, msg: str, status: int | None = None) -> None:
        super().__init__(msg)
        self.status = status  # the HTTP status gh reported, if any


Api = Callable[[str], object]


def gh_api(path: str) -> object:
    p = subprocess.run(["gh", "api", path], capture_output=True, text=True)
    if p.returncode != 0:
        m = re.search(r"\(HTTP ([0-9]{3})\)", p.stderr)
        raise ApiError(f"gh api {path}: {p.stderr.strip()[-300:]}", int(m.group(1)) if m else None)
    try:
        return json.loads(p.stdout)
    except ValueError as e:
        raise ApiError(f"gh api {path}: not JSON: {e}") from e


def artifact_problem(api: Api, repo: str, aid: str, name: str, run_id: int) -> str | None:
    try:
        a = api(f"repos/{repo}/actions/artifacts/{aid}")
    except ApiError as e:
        if e.status != 404:  # only a missing artifact is `missing`; any other failure is infra
            raise
        return f"{name} {aid}: {e}"
    if not isinstance(a, dict):
        return f"{name} {aid}: not an artifact"
    if a.get("name") != name:
        return f"{name} {aid}: named {a.get('name')!r}"
    if (a.get("workflow_run") or {}).get("id") != run_id:
        return f"{name} {aid}: from run {(a.get('workflow_run') or {}).get('id')!r}, not {run_id}"
    if a.get("expired") is not False:
        return f"{name} {aid}: expired"
    return None


def resolve(api: Api, repo: str) -> tuple[dict[str, str], list[str]]:
    """The outputs and the log lines. Raises ApiError on an infra failure."""
    out = {"status": "none-ever", "run_id": "", "baseline_id": "", "gates_id": ""}
    runs = api(f"repos/{repo}/actions/workflows/ci.yml/runs?branch=main&status=success&per_page=30")
    if not isinstance(runs, dict) or not isinstance(runs.get("workflow_runs"), list):
        raise ApiError("run list: no workflow_runs")
    picked = [r for r in runs["workflow_runs"] if isinstance(r, dict) and r.get("event") in EVENTS
              and r.get("head_branch") == "main" and r.get("conclusion") == "success"
              and r.get("path") == WORKFLOW and isinstance(r.get("id"), int)]
    if not picked:
        return out, ["no successful push or schedule run of ci.yml on main among the newest 30"]
    run = picked[0]
    rid, sha = run["id"], str(run.get("head_sha", ""))
    out["run_id"] = str(rid)
    if not re.fullmatch(r"[0-9a-f]{40}", sha):
        raise ApiError(f"run {rid}: head_sha {sha!r}")
    wf = api(f"repos/{repo}/contents/{WORKFLOW}?ref={sha}")
    try:
        text = base64.b64decode(wf["content"]).decode()  # type: ignore[index]
    except (TypeError, KeyError, ValueError) as e:
        raise ApiError(f"run {rid}: ci.yml at {sha}: {e!r}") from e
    if not JOB_DEFINED.search(text):
        out["status"] = "legacy"
        return out, [f"run {rid}: its ci.yml defines no {JOB} job, so it predates the record: by name, as before"]
    out["status"] = "missing"
    jobs = api(f"repos/{repo}/actions/runs/{rid}/jobs?per_page=100")
    if not isinstance(jobs, dict) or not isinstance(jobs.get("jobs"), list):
        raise ApiError(f"run {rid}: no jobs list")
    mine = [j for j in jobs["jobs"] if isinstance(j, dict) and j.get("name") == JOB]
    if len(mine) != 1:
        return out, [f"run {rid}: {len(mine)} jobs named {JOB}, expected 1"]
    if mine[0].get("conclusion") != "success":
        return out, [f"run {rid}: {JOB} concluded {mine[0].get('conclusion')!r}"]
    # A `rerun --failed` carries the jobs it doesn't rerun into the new attempt as new check runs
    # with the same `started_at` and no annotations: the record is on the check run of the
    # earliest attempt that has this job with that start.
    started, last = mine[0].get("started_at"), run.get("run_attempt")
    if not isinstance(started, str) or not started:
        return out, [f"run {rid}: {JOB} has no started_at"]
    if not isinstance(last, int) or isinstance(last, bool) or not 1 <= last <= MAX_ATTEMPTS:
        raise ApiError(f"run {rid}: run_attempt {last!r}")
    ran = None
    for n in range(1, last + 1):
        att = api(f"repos/{repo}/actions/runs/{rid}/attempts/{n}/jobs?per_page=100")
        if not isinstance(att, dict) or not isinstance(att.get("jobs"), list):
            raise ApiError(f"run {rid}: no jobs list for attempt {n}")
        same = [j for j in att["jobs"] if isinstance(j, dict) and j.get("name") == JOB and j.get("started_at") == started]
        if len(same) > 1:
            return out, [f"run {rid}: attempt {n} has {len(same)} {JOB} jobs started at {started}"]
        if same:
            ran = same[0]
            break
    if ran is None or ran.get("conclusion") != "success":
        return out, [f"run {rid}: no attempt ran the {JOB} job that started at {started} with success"]
    m = CHECK_RUN.fullmatch(str(ran.get("check_run_url", "")))
    if not m:
        return out, [f"run {rid}: {JOB} check run url {ran.get('check_run_url')!r}"]
    notes = api(f"repos/{repo}/check-runs/{m.group(1)}/annotations?per_page=100")
    if not isinstance(notes, list):
        raise ApiError(f"run {rid}: annotations not a list")
    recs = [n for n in notes if isinstance(n, dict) and n.get("title") == JOB]
    if len(recs) != 1:
        return out, [f"run {rid}: {len(recs)} notices titled {JOB}, expected 1"]
    if recs[0].get("annotation_level") != "notice":
        return out, [f"run {rid}: the {JOB} annotation is a {recs[0].get('annotation_level')!r}"]
    rec = RECORD.fullmatch(str(recs[0].get("message", "")))
    if not rec:
        return out, [f"run {rid}: unreadable record {recs[0].get('message')!r}"]
    baseline, gates = rec.group(1), rec.group(2)
    problems = [p for p in (artifact_problem(api, repo, baseline, "ratchet-baseline", rid),
                            None if gates == "none" else artifact_problem(api, repo, gates, "gates-report", rid))
                if p]
    if problems:
        return out, [f"run {rid}: {p}" for p in problems]
    out.update(status="found", baseline_id=baseline, gates_id="" if gates == "none" else gates)
    return out, [f"run {rid}: ratchet-baseline {baseline}, gates-report {gates}"]


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True)
    ap.add_argument("--out", required=True)
    a = ap.parse_args()
    if not re.fullmatch(r"[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+", a.repo):
        sys.exit(f"--repo {a.repo!r}")
    try:
        out, log = resolve(gh_api, a.repo)
    except ApiError as e:
        print(f"{INFRA_MARKER}: {e}")
        sys.exit(1)
    for line in log:
        print(line)
    with open(a.out, "a") as f:
        f.writelines(f"{k}={v}\n" for k, v in out.items())
    print("outputs:", out)


if __name__ == "__main__":
    main()
