#!/usr/bin/env python3
"""Owner-approved test-count drops: the owner's /allow-test-drop N on a PR. PROTECTED.

usage: test_drop.py --repo OWNER/REPO --owner LOGIN --head SHA [--baseline-sha SHA] [--pr N] --out FILE

The ratchet's "passing test count may not drop" (AUTOMATION.md §6.2) cannot tell a deleted dead
test from a lost one, so the owner can accept a drop of at most N tests with an untagged comment
on the PR whose first word is /allow-test-drop (any ASCII case) and whose second word is N.
Agents share the owner's account but every agent comment carries the agent tag (guard-enforced),
so the same trust rule as /hold and /release (owner-commands.yml) applies. The owner's newest
such comment on a PR wins, so `/allow-test-drop 0` withdraws an earlier one.

The allowance has two parts (#1362):
  - own: this PR's approval N (--pr, pull_request runs), in full;
  - merged: every PR merged into main after the baseline's commit up to --head (compare API),
    each credited min(its approval, the drop its own pull_request run used). A main run whose
    baseline predates an approved merge (that merge's own main run failed for another reason)
    still accepts the approved drop, but the slack the owner left on one PR (approved 50, used
    10) is never spent by another PR.

"The drop its own run used" is the record the required check `judge-verdict` writes on a
pull_request run: exactly one notice annotation titled jpdf-test-drop with the message
`own-used=<digits>` (ci.yml, verdict-gate). Only that job annotates its own check run, and no
job of ci.yml has checks: write, so no PR code writes it. It is read from the newest successful
pull_request run of ci.yml at the merged PR's final head commit, latest attempt.

Writes {"allowed": own + merged, "own": N, "merged": M, "sources": [...], "errors": [...]} to
--out. Any API error or missing record counts as no credit for that PR (fails closed: the
ratchet then applies in full) and is listed in errors. Comment bodies and annotation messages
are only pattern-matched here, never run.
"""
from __future__ import annotations

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

AGENT_TAG = "🤖 jpdf-agent"
COMMAND = "/allow-test-drop"
ASCII_WS = " \t\n\f\r"
RECORD_TITLE = "jpdf-test-drop"
RECORD_JOB = "judge-verdict"
RECORD_RE = re.compile(r"own-used=([0-9]{1,7})")
SHA_RE = re.compile(r"[0-9a-f]{40}")
LOOKUP_ERRORS = (subprocess.CalledProcessError, json.JSONDecodeError, KeyError, TypeError, AttributeError, ValueError)


class NoRecord(Exception):
    """The merged PR's own used drop cannot be read: it gets no credit."""


def parse_command(body: str) -> int | None:
    """N if the body is `/allow-test-drop N ...` (first word any ASCII case), else None."""
    parts = re.split(r"[ \t\n\f\r]+", body.strip(ASCII_WS))
    if len(parts) < 2 or parts[0].lower() != COMMAND:
        return None
    n = parts[1]
    if not (n.isascii() and n.isdigit()) or len(n) > 6:
        return None
    return int(n)


def approval(comments: list[dict], owner: str) -> tuple[int, str] | None:
    """The owner's newest untagged /allow-test-drop on one PR: (N, comment url), or None."""
    best = None
    for c in comments:
        if (c.get("user") or {}).get("login") != owner:
            continue
        body = c.get("body") or ""
        if AGENT_TAG in body:
            continue
        n = parse_command(body)
        if n is None:
            continue
        key = c.get("created_at") or ""
        if best is None or key >= best[0]:
            best = (key, n, c.get("html_url") or "")
    return None if best is None else (best[1], best[2])


def gh_json(*args: str):
    out = subprocess.run(["gh", "api", *args], check=True, capture_output=True, text=True).stdout
    return json.loads(out) if out.strip() else None


def pr_comments(repo: str, pr: int) -> list[dict]:
    # --paginate --slurp gives one array per page.
    pages = gh_json("--paginate", "--slurp", f"repos/{repo}/issues/{pr}/comments?per_page=100")
    return [c for page in (pages or []) for c in page]


def merged_prs(repo: str, base_sha: str, head_sha: str) -> list[int]:
    """PRs whose merge commits are on head and not on base (main's first-parent squash merges)."""
    cmp = gh_json(f"repos/{repo}/compare/{base_sha}...{head_sha}")
    prs: list[int] = []
    for c in (cmp or {}).get("commits", []):
        for p in gh_json(f"repos/{repo}/commits/{c['sha']}/pulls") or []:
            if p.get("merged_at") and p.get("base", {}).get("ref") == "main" and p["number"] not in prs:
                prs.append(p["number"])
    return prs


def record_from_annotations(annotations: list) -> int:
    """The used drop in a judge-verdict check run's annotations: exactly one jpdf-test-drop notice."""
    recs = [a for a in annotations if isinstance(a, dict) and a.get("title") == RECORD_TITLE]
    if len(recs) != 1:
        raise NoRecord(f"{len(recs)} {RECORD_TITLE} annotations, want exactly 1")
    a = recs[0]
    if a.get("annotation_level") != "notice":
        raise NoRecord(f"{RECORD_TITLE} annotation level {a.get('annotation_level')!r}, want notice")
    msg = a.get("message")
    m = RECORD_RE.fullmatch(msg) if isinstance(msg, str) else None
    if not m:
        raise NoRecord(f"{RECORD_TITLE} annotation message {str(msg)[:40]!r}, want own-used=<digits>")
    return int(m.group(1))


def used_drop(repo: str, pr: int) -> int:
    """The drop PR #pr's own newest successful pull_request run recorded (NoRecord if none)."""
    pull = gh_json(f"repos/{repo}/pulls/{pr}") or {}
    head = (pull.get("head") or {}).get("sha")
    if not isinstance(head, str) or not SHA_RE.fullmatch(head):
        raise NoRecord(f"head sha {str(head)[:44]!r}")
    runs = (gh_json(f"repos/{repo}/actions/workflows/ci.yml/runs?event=pull_request&status=success"
                    f"&head_sha={head}&per_page=100") or {}).get("workflow_runs") or []
    runs = [r for r in runs if isinstance(r, dict) and isinstance(r.get("id"), int) and not isinstance(r.get("id"), bool)
            and r.get("event") == "pull_request" and r.get("conclusion") == "success"
            and r.get("head_sha") == head and r.get("path") == ".github/workflows/ci.yml"]
    if not runs:
        raise NoRecord(f"no successful pull_request ci.yml run at {head[:12]}")
    run = max(runs, key=lambda r: r["id"])
    jobs = (gh_json(f"repos/{repo}/actions/runs/{run['id']}/jobs?per_page=100") or {}).get("jobs") or []
    jobs = [j for j in jobs if isinstance(j, dict) and j.get("name") == RECORD_JOB]
    if len(jobs) != 1 or jobs[0].get("conclusion") != "success":
        raise NoRecord(f"run {run['id']}: {len(jobs)} {RECORD_JOB} jobs, want exactly 1 that succeeded")
    jid = jobs[0].get("id")
    if not isinstance(jid, int) or isinstance(jid, bool) or jobs[0].get("check_run_url") != \
            f"https://api.github.com/repos/{repo}/check-runs/{jid}":
        raise NoRecord(f"run {run['id']}: {RECORD_JOB} check run url {str(jobs[0].get('check_run_url'))[:80]!r}")
    ann = gh_json("--paginate", "--slurp", f"repos/{repo}/check-runs/{jid}/annotations?per_page=100") or []
    return record_from_annotations([a for page in ann for a in (page if isinstance(page, list) else [])])


def allowance(repo: str, owner: str, pr: int | None, merged: list[int]) -> dict:
    errors: list[str] = []
    sources: list[dict] = []
    own = merged_credit = 0
    for p in ([pr] if pr else []) + [m for m in merged if m != pr]:
        try:
            got = approval(pr_comments(repo, p), owner)
        except LOOKUP_ERRORS as e:
            errors.append(f"comments of PR #{p}: {e}")
            continue
        if not got or got[0] <= 0:
            continue
        if p == pr:
            own = got[0]
            sources.append({"pr": p, "kind": "own", "allowed": got[0], "credited": got[0], "comment": got[1]})
            continue
        try:
            used = used_drop(repo, p)
        except NoRecord as e:
            errors.append(f"PR #{p} /allow-test-drop {got[0]}: no used-drop record, no credit: {e}")
            continue
        except LOOKUP_ERRORS as e:
            errors.append(f"PR #{p} /allow-test-drop {got[0]}: used-drop lookup failed, no credit: {e}")
            continue
        credit = min(got[0], used)
        merged_credit += credit
        sources.append({"pr": p, "kind": "merged", "allowed": got[0], "used": used, "credited": credit, "comment": got[1]})
    return {"allowed": own + merged_credit, "own": own, "merged": merged_credit, "sources": sources, "errors": errors}


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--repo", required=True)
    ap.add_argument("--owner", required=True)
    ap.add_argument("--head", required=True)
    ap.add_argument("--baseline-sha", default="")
    ap.add_argument("--pr", type=int)
    ap.add_argument("--out", type=Path, required=True)
    a = ap.parse_args()
    errors: list[str] = []
    prs: list[int] = []
    if a.baseline_sha and a.baseline_sha != a.head:
        try:
            prs = merged_prs(a.repo, a.baseline_sha, a.head)
        except LOOKUP_ERRORS as e:
            errors.append(f"merged PRs since baseline {a.baseline_sha[:12]}: {e}")
    out = allowance(a.repo, a.owner, a.pr, prs)
    out["errors"] = errors + out["errors"]
    a.out.parent.mkdir(parents=True, exist_ok=True)
    a.out.write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps(out))


if __name__ == "__main__":
    sys.exit(main())
