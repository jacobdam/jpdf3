#!/usr/bin/env python3
"""Tests for ops/proposals/ci-test-shards.md: the workspace tests run in shards, and a lost shard
report fails a job by name, never a smaller count (ADR 0036 clause 2; ops/PRINCIPLES.md P24).

usage: test-shards.py WORKFLOW   (or cargo xtask protected-tests)

WORKFLOW is .github/workflows/ci.yml (or a copy with the proposal's ci.diff applied). Two parts:
1. behavior: the `run:` blocks of the shard's hand-off step and of untrusted-run's merge step,
   taken from WORKFLOW and run with bash over scratch files: a present report is handed on or
   merged; a missing, truncated or non-JUnit report exits non-zero naming it and writes nothing;
2. structure: every failing branch those steps rely on stays wired: the hand-off and merge steps
   and the shard downloads carry no continue-on-error and no `|| true`, the shard upload errors
   on no files, each leg's SHARD is its matrix value, the shard count agrees across the matrix,
   SHARDS, the downloads and the merge's arguments, and untrusted-run and the verdict need
   untrusted-test. Not checked: a later step that rewrites the merged report (a text scan
   would miss spellings; review covers it).
Scratch trees go under $SCRATCH when set, else the system temp directory. Needs bash and python3
(3.9 or later). Exit 0 = every case passes.
"""
import os
import re
import shutil
import subprocess
import sys
import tempfile

FAILS = []
COUNT = [0]

HANDOFF = "Hand the shard's report to the run job"
MERGE = "Merge the shards' JUnit reports"


def check(ok, what):
    COUNT[0] += 1
    if not ok:
        FAILS.append(what)
        print("FAIL:", what)


def jobs(text):
    """Job name -> its lines (indent 4 or more), from the top-level `jobs:` map."""
    out, cur, inside = {}, None, False
    for line in text.split("\n"):
        if line == "jobs:":
            inside = True
            continue
        if not inside:
            continue
        if line and not line.startswith(" ") and not line.startswith("#"):
            break
        m = re.fullmatch(r"  ([A-Za-z0-9_-]+):", line)
        if m:
            cur = m.group(1)
            out[cur] = []
        elif cur and line.startswith("    "):
            out[cur].append(line)
    return out


def key(lines, k):
    """The value of the job-level key k (four-space indent), or None."""
    for line in lines:
        m = re.fullmatch(r"    %s: (.*)" % re.escape(k), line)
        if m:
            return m.group(1)
    return None


def steps(lines):
    """A job's steps, each a list of lines (from its `      - ` line to the next)."""
    out, cur, inside = [], None, False
    for line in lines:
        if line == "    steps:":
            inside = True
            continue
        if not inside:
            continue
        if re.match(r"    \S", line):
            break
        if line.startswith("      - "):
            cur = [line]
            out.append(cur)
        elif cur is not None and (line.startswith("        ") or not line.strip()):
            cur.append(line)
        elif cur is not None and line.startswith("      #"):
            cur = None
    return out


def step_name(step):
    for line in step:
        m = re.fullmatch(r"      - name: (.*)|        name: (.*)", line)
        if m:
            return (m.group(1) or m.group(2)).strip()
    return None


def find(job_steps, name):
    found = [s for s in job_steps if step_name(s) == name]
    return found[0] if len(found) == 1 else None


def has(step, line_re):
    return any(re.fullmatch(line_re, line) for line in step)


def run_block(step):
    """The step's `run: |` block, dedented, or None."""
    for i, line in enumerate(step):
        if line == "        run: |":
            body = []
            for b in step[i + 1:]:
                if b.strip() and not b.startswith("          "):
                    break
                body.append(b[10:])
            return "\n".join(body).rstrip("\n") + "\n"
    return None


def bash(script, cwd, env=None):
    e = dict(os.environ)
    e.update(env or {})
    return subprocess.run(["bash", "-e", "-c", script], cwd=cwd, env=e, capture_output=True, text=True)


GOOD = ('<?xml version="1.0" encoding="UTF-8"?>\n<testsuites name="nextest-run" tests="2">'
        '<testsuite name="{s}" tests="2"><testcase classname="{s}" name="a"/>'
        '<testcase classname="{s}" name="b"><failure message="x"/></testcase></testsuite></testsuites>\n')
SINGLE = '<testsuite name="lone" tests="1"><testcase classname="lone" name="c"/></testsuite>\n'


def write(path, text):
    os.makedirs(os.path.dirname(path), exist_ok=True)
    with open(path, "w", encoding="utf-8") as f:
        f.write(text)


def part1(js, tmp):
    test_steps = steps(js.get("untrusted-test") or [])
    run_steps = steps(js.get("untrusted-run") or [])
    hand = find(test_steps, HANDOFF)
    merge = find(run_steps, MERGE)
    check(hand is not None, "untrusted-test has one step %r" % HANDOFF)
    check(merge is not None, "untrusted-run has one step %r" % MERGE)
    hb = run_block(hand) if hand else None
    mb = run_block(merge) if merge else None
    check(hb is not None, "the hand-off step has a run block")
    check(mb is not None, "the merge step has a run block")

    if hb:
        d = os.path.join(tmp, "hand-present")
        write(os.path.join(d, "pr/target/nextest/ci/junit.xml"), GOOD.format(s="s1"))
        r = bash(hb, d, {"SHARD": "1"})
        check(r.returncode == 0, "hand-off: a present report exits 0 (%d: %s)" % (r.returncode, r.stdout + r.stderr))
        check(os.path.isfile(os.path.join(d, "test-out/junit.xml")), "hand-off: a present report is copied")
        d = os.path.join(tmp, "hand-missing")
        os.makedirs(os.path.join(d, "pr/target/nextest/ci"))
        r = bash(hb, d, {"SHARD": "2"})
        out = r.stdout + r.stderr
        check(r.returncode != 0, "hand-off: a missing report exits non-zero")
        check("shard 2" in out, "hand-off: a missing report names the shard (%r)" % out.strip())
        check(not os.path.exists(os.path.join(d, "test-out/junit.xml")), "hand-off: a missing report hands on nothing")

    if mb:
        cases = [
            ("two good reports", {"1": GOOD.format(s="s1"), "2": GOOD.format(s="s2")}, None),
            ("a testsuite root", {"1": GOOD.format(s="s1"), "2": SINGLE}, None),
            ("a truncated report", {"1": GOOD.format(s="s1"), "2": GOOD.format(s="s2")[:120]}, "junit/2/junit.xml"),
            ("a missing report", {"2": GOOD.format(s="s2")}, "junit/1/junit.xml"),
            ("a non-JUnit root", {"1": GOOD.format(s="s1"), "2": "<x/>\n"}, "junit/2/junit.xml"),
            ("an empty file", {"1": "", "2": GOOD.format(s="s2")}, "junit/1/junit.xml"),
        ]
        for name, files, bad in cases:
            d = os.path.join(tmp, "merge-" + re.sub(r"\W+", "-", name))
            os.makedirs(os.path.join(d, "results/smoke"))
            for n, text in files.items():
                write(os.path.join(d, "junit", n, "junit.xml"), text)
            r = bash(mb, d)
            out_file = os.path.join(d, "results/smoke/junit.xml")
            msg = (r.stdout + r.stderr).strip()
            if bad is None:
                check(r.returncode == 0, "merge, %s: exits 0 (%d: %s)" % (name, r.returncode, msg))
                ok = os.path.isfile(out_file)
                check(ok, "merge, %s: writes the report" % name)
                if ok:
                    text = open(out_file, encoding="utf-8").read()
                    want = 4 if name == "two good reports" else 3
                    check(text.count("<testcase ") == want, "merge, %s: keeps all %d testcases" % (name, want))
                    check("<failure" in text, "merge, %s: keeps the failure" % name)
            else:
                check(r.returncode != 0, "merge, %s: exits non-zero" % name)
                check(bad in msg, "merge, %s: names %s (%r)" % (name, bad, msg))
                check(not os.path.exists(out_file), "merge, %s: writes no report" % name)


def part2(text, js):
    t = js.get("untrusted-test") or []
    check(bool(t), "an untrusted-test job exists")
    tt = "\n".join(t)
    m = re.search(r"(?m)^        shard: \[([0-9, ]+)\]$", tt)
    shards = [int(x) for x in m.group(1).split(",")] if m else []
    check(shards == list(range(1, len(shards) + 1)) and len(shards) >= 2,
          "the matrix lists shards 1..N, N >= 2 (%r)" % shards)
    n = len(shards)
    check(re.search(r"(?m)^      SHARDS: %d$" % n, tt) is not None, "SHARDS is the matrix's count, %d" % n)
    check(re.search(r"(?m)^      fail-fast: false$", tt) is not None, "one failing shard doesn't cancel the other")
    ts = steps(t)
    tests = find(ts, "tests (graded by the judge from JUnit)")
    check(tests is not None and has(tests, r'.*--partition "hash:\$SHARD/\$SHARDS"'),
          "the tests step partitions by SHARD and SHARDS")
    # Every test in exactly one shard: each leg's SHARD is its own matrix value.
    check(tests is not None and has(tests, r"          SHARD: \$\{\{ matrix\.shard \}\}"),
          "the tests step takes SHARD from the matrix")
    check(re.search(r"(?m)^      SHARD:", tt) is None, "no job-level SHARD overrides the matrix")
    hand = find(ts, HANDOFF)
    check(hand is not None and has(hand, r"          SHARD: \$\{\{ matrix\.shard \}\}"),
          "the hand-off names the shard from the matrix")
    if hand:
        check(not has(hand, r"\s*continue-on-error:.*"), "the hand-off step has no continue-on-error")
        check("|| true" not in "\n".join(hand), "the hand-off step has no `|| true`")
    ups = [s for s in ts if has(s, r"          name: untrusted-junit-\$\{\{ matrix\.shard \}\}")]
    check(len(ups) == 1, "one step uploads untrusted-junit-<shard>")
    if ups:
        check(has(ups[0], r"          if-no-files-found: error"), "the shard upload errors on no files")
        check(not has(ups[0], r"\s*continue-on-error:.*"), "the shard upload has no continue-on-error")
        check(not has(ups[0], r"\s*if: .*"), "the shard upload runs on every success")

    r = js.get("untrusted-run") or []
    needs = key(r, "needs") or ""
    check(re.search(r"[\[ ]untrusted-test[,\]]", needs) is not None, "untrusted-run needs untrusted-test")
    rs = steps(r)
    for i in range(1, n + 1):
        dl = find(rs, "JUnit of test shard %d" % i)
        check(dl is not None, "untrusted-run downloads shard %d's report" % i)
        if dl:
            check(has(dl, r"          name: untrusted-junit-%d" % i), "shard %d's download names untrusted-junit-%d" % (i, i))
            check(has(dl, r"          path: junit/%d" % i), "shard %d's download goes to junit/%d" % (i, i))
            check(not has(dl, r"\s*continue-on-error:.*"), "shard %d's download has no continue-on-error" % i)
            check(not has(dl, r"\s*if: .*"), "shard %d's download runs on every success" % i)
    extra = [step_name(s) for s in rs if (step_name(s) or "").startswith("JUnit of test shard ")]
    check(len(extra) == n, "one download per shard, no more (%r)" % extra)
    merge = find(rs, MERGE)
    if merge:
        body = "\n".join(merge)
        check(not has(merge, r"\s*continue-on-error:.*"), "the merge step has no continue-on-error")
        check(not has(merge, r"\s*if: .*"), "the merge step runs on every success")
        check("|| true" not in body, "the merge step has no `|| true`")
        args = re.findall(r"junit/(\d+)/junit\.xml", body)
        check(sorted(int(a) for a in args) == list(range(1, n + 1)), "the merge reads every shard's report (%r)" % args)
        check("results/smoke/junit.xml" in body, "the merge writes results/smoke/junit.xml")
        names = [step_name(s) for s in rs]
        check(MERGE in names and all(names.index(MERGE) > names.index("JUnit of test shard %d" % i)
                                     for i in range(1, n + 1) if "JUnit of test shard %d" % i in names),
              "the merge runs after the downloads")
        up = [k for k, s in enumerate(rs) if has(s, r"          name: results-smoke")]
        check(len(up) == 1 and up[0] > names.index(MERGE), "results-smoke is uploaded after the merge")

    v = js.get("verdict") or []
    check(re.search(r"[\[ ]untrusted-test[,\]]", key(v, "needs") or "") is not None, "the verdict needs untrusted-test")
    u = "\n".join(js.get("untrusted") or [])
    check("nextest/ci/junit.xml" not in u, "the untrusted job no longer hands on a JUnit report")


def main(argv):
    if len(argv) != 2:
        print(__doc__.strip().splitlines()[3], file=sys.stderr)
        return 2
    with open(argv[1], encoding="utf-8") as f:
        text = f.read()
    js = jobs(text)
    base = os.environ.get("SCRATCH") or None
    tmp = tempfile.mkdtemp(prefix="ci-test-shards-", dir=base)
    try:
        part1(js, tmp)
        part2(text, js)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print("%d checks, %d failed" % (COUNT[0], len(FAILS)))
    return 1 if FAILS else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
