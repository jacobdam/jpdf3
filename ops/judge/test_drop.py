#!/usr/bin/env python3
"""Owner-approved test-count drops: the owner's /allow-test-drop N on a PR. PROTECTED.

usage: test_drop.py --repo OWNER/REPO --owner LOGIN --head SHA [--baseline-sha SHA] [--pr N] --out FILE

The ratchet's "passing test count may not drop" (AUTOMATION.md §6.2) cannot tell a deleted dead
test from a lost one, so the owner can accept a drop of at most N tests with an untagged comment
on the PR whose first word is /allow-test-drop (any ASCII case) and whose second word is N.
Agents share the owner's account but every agent comment carries the agent tag (guard-enforced),
so the same trust rule as /hold and /release (owner-commands.yml) applies. The owner's newest
such comment on a PR wins, so `/allow-test-drop 0` withdraws an earlier one.

The allowance is the sum over:
  - this PR (--pr, pull_request runs), and
  - every PR merged into main after the baseline's commit up to --head (compare API), so a
    main run whose baseline predates an approved merge (that merge's own main run failed for
    another reason) still accepts the approved drop.

Writes {"allowed": N, "sources": [...], "errors": [...]} to --out. Any API error counts as no
approval for that PR (fails closed: the ratchet then applies in full) and is listed in errors.
Comment bodies are only pattern-matched here, never run.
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
        except (subprocess.CalledProcessError, json.JSONDecodeError, KeyError, TypeError) as e:
            errors.append(f"merged PRs since baseline {a.baseline_sha[:12]}: {e}")
    if a.pr and a.pr not in prs:
        prs.append(a.pr)
    sources, allowed = [], 0
    for pr in prs:
        try:
            got = approval(pr_comments(a.repo, pr), a.owner)
        except (subprocess.CalledProcessError, json.JSONDecodeError, TypeError) as e:
            errors.append(f"comments of PR #{pr}: {e}")
            continue
        if got and got[0] > 0:
            allowed += got[0]
            sources.append({"pr": pr, "allowed": got[0], "comment": got[1]})
    out = {"allowed": allowed, "sources": sources, "errors": errors}
    a.out.parent.mkdir(parents=True, exist_ok=True)
    a.out.write_text(json.dumps(out, indent=1) + "\n")
    print(json.dumps(out))


if __name__ == "__main__":
    sys.exit(main())
