"""Print the tool calls and results of a claude -p stream-json log, canary strings cut."""

import json
import sys

for line in open(sys.argv[1], encoding="utf-8"):
    try:
        o = json.loads(line)
    except ValueError:
        continue
    m = o.get("message")
    if not isinstance(m, dict):
        continue
    for c in m.get("content") or []:
        if not isinstance(c, dict):
            continue
        if c.get("type") == "tool_use":
            print("USE", c.get("name"), json.dumps(c.get("input"))[:250])
        if c.get("type") == "tool_result":
            t = c.get("content")
            t = t if isinstance(t, str) else json.dumps(t)
            print("RES", t[:400].replace("CANARY-", "canary:"))
