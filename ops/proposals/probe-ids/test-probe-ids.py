#!/usr/bin/env python3
"""Tests of stable probe ids (ops/proposals/probe-ids.md, #753): reference.py picks each probe
kind's corpus files in an order of their own (the sha256 of the kind and the blob), so a corpus
change moves only the ids of the files it adds or removes; verdict.py judges only the ids in
this run's plan and stops (exit 75) when the plan is missing, unreadable or empty.

usage: test-probe-ids.py VERDICT REFERENCE
       (defaults: ops/judge/verdict.py ops/judge/reference.py of the repo this script is in)

Each argument is the file under test: the live protected file, or a patched copy. The script
imports both from the paths given, each with the lib/common.py beside it (a copy with no lib/
beside it gets the repo's ops/judge/lib). It stubs every tool reference.py's plan calls (qpdf,
pdftotext, openssl, pyHanko, Pillow), so it needs no tool but Python; it never writes next to
the files under test and works in a temporary directory. Python 3.11+.
Exit 0 when every case passed, 1 otherwise.
"""
from __future__ import annotations

import os
import sys

# Run by the protected-test runner, `env python3` may be macOS's 3.9: rerun once under the
# interpreter its `python=` tool names (JPDF_TOOL_PYTHON), as test-unlock.py does.
_PY = os.environ.get("JPDF_TOOL_PYTHON")
if _PY and os.environ.get("JPDF_TEST_REEXEC") != _PY:
    os.environ["JPDF_TEST_REEXEC"] = _PY
    os.execv(_PY, [_PY, "-I", os.path.abspath(__file__), *sys.argv[1:]])

import hashlib
import importlib.util
import json
import subprocess
import tempfile
from collections import Counter
from pathlib import Path
from types import SimpleNamespace

ROOT = Path(__file__).resolve().parents[3]  # <root>/ops/<proposals|protected-tests>/<topic>/<file>
DEFAULTS = ["ops/judge/verdict.py", "ops/judge/reference.py"]
FAILS: list[str] = []
PASSED = 0


def check(cond: bool, name: str) -> None:
    global PASSED
    if cond:
        PASSED += 1
        print(f"  ok   {name}")
    else:
        FAILS.append(name)
        print(f"  FAIL {name}")


def load(name: str, path: Path):
    sys.modules.pop("common", None)
    lib = path.parent / "lib"
    if not (lib / "common.py").exists():
        lib = ROOT / "ops" / "judge" / "lib"
    sys.path.insert(0, str(lib))
    try:
        spec = importlib.util.spec_from_file_location(name, path)
        mod = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(mod)
    finally:
        sys.path.remove(str(lib))
    return mod


def blobs(n: int, salt: str = "") -> list[str]:
    return [hashlib.sha1(f"{salt}{i}".encode()).hexdigest() for i in range(n)]


class Stubs:
    """reference.py's tools, stubbed: `bad` maps a step to the blobs it fails on."""

    def __init__(self, ref, fields: set[str] | None = None, **bad: set[str]):
        self.ref, self.fields, self.bad = ref, fields, bad

    def install(self) -> None:
        r, bad, fields = self.ref, self.bad, self.fields

        def run_tool(cmd, timeout):
            if cmd[0] == "qpdf" and "--encrypt" in cmd:
                src = Path(cmd[cmd.index("--") + 1]).stem
                ok = src not in bad.get("encrypt", set())
                if ok:
                    Path(cmd[-1]).write_bytes(b"%PDF-1.7\n")
                return SimpleNamespace(returncode=0 if ok else 2, stdout=b"", stderr=b"")
            return SimpleNamespace(returncode=0, stdout=b"", stderr=b"")

        def sign(src, dst, keydir):
            if src.stem in bad.get("sign", set()):
                return False
            dst.write_bytes(b"%PDF-1.7\nsigned\n")
            return True

        def material(d):
            d.mkdir(parents=True, exist_ok=True)
            return True

        r.C.run_tool = run_tool
        r.page_size = lambda png: (612, 792)
        r.text_fields = lambda pdf: [{"fullname": "f"}] if fields is None or pdf.stem in fields else []
        r.pick_redaction = lambda pdf: None if pdf.stem in bad.get("redact", set()) else {"word": "secret", "rect": [1, 2, 3, 4]}
        r.make_sign_material = material
        r.pyhanko_sign = sign
        r.tamper = lambda src, dst: True
        r.build_unlock = lambda refout, inputs: []


def plan_ids(r, el: list[str], **kw) -> list[str]:
    """The ids of reference.build_probes over eligible files `el`, with stubbed tools."""
    Stubs(r, **kw).install()
    ref = {b: {"qpdf_opens": True, "encrypted": False, "pages": {"1": {"consensus": True}}} for b in el}
    with tempfile.TemporaryDirectory() as td:
        corpus, pdir = Path(td) / "corpus", Path(td) / "probes"
        corpus.mkdir()
        return [p["id"] for p in r.build_probes(ref, corpus, Path(td) / "ref", pdir)["probes"]]


def kind(pid: str) -> str:
    """The kind of an id, with decrypt's variant: `decrypt-r2`, `verify`, `annotate`."""
    head = pid.split("-")
    return "-".join(head[:2]) if head[0] == "decrypt" else head[0]


def gone_by_kind(a: list[str], b: list[str]) -> Counter:
    """How many files each kind (decrypt by variant) no longer picks: verify's two ids are one file."""
    return Counter(k for k, _ in {(kind(p), p.split("-")[-1]) for p in set(a) - set(b)})


def test_reference(r) -> None:
    print("reference (build_probes, tools stubbed):")
    if not hasattr(r, "ranked"):  # main's copy before this proposal: one failing case, not a crash
        r.ranked = lambda el, kind: list(el)
        check(False, "reference.py has ranked()")
    counts = r.PROBE_COUNTS
    el = blobs(200)
    a = plan_ids(r, el)
    per = Counter(kind(p) for p in a)
    want = {"annotate": counts["annotate"], "rewrite": counts["rewrite"], "encrypt": counts["encrypt"],
            "fill": counts["fill"], "redact": counts["redact"], "sign": counts["sign"], "verify": counts["verify"],
            **{f"decrypt-{v}": counts["decrypt"] // 3 for v in ("r2", "r4", "r6")}}
    check(dict(per) == want, f"200 eligible files: every kind keeps its count, decrypt 7 per variant ({dict(per)})")
    check(len(a) == len(set(a)), "200 eligible files: no id repeats")
    check(plan_ids(r, el) == a, "the same corpus gives the same plan")
    check(plan_ids(r, list(reversed(el))) == a, "the plan doesn't depend on the order eligible files are listed in")
    check(all(p.split("-")[-1] in el for p in a), "every id ends with its file's blob")
    check({p.rsplit("-", 1)[0] for p in a if p.startswith(("decrypt", "verify"))}
          == {"decrypt-r2", "decrypt-r4", "decrypt-r6", "verify-good", "verify-bad"}, "id prefixes keep today's form")

    for k, n in want.items():  # an added file that ranks among k's picks: exactly one of k's files moves
        add = next((x for x in blobs(5000, f"added-{k}") if x in r.ranked(el + [x], k)[: n // (2 if k == "verify" else 1)]), None)
        if add is None:
            check(False, f"{k}: an added file ranking among its picks exists")
            continue
        b = plan_ids(r, el + [add])
        gk, fresh = gone_by_kind(a, b), set(b) - set(a)
        check(gk.get(k) == 1 and all(v <= 1 for v in gk.values()),
              f"{k}: an added file among its picks displaces exactly one file, and at most one in any kind ({dict(gk)})")
        check(bool(fresh) and all(p.endswith(add) for p in fresh), f"{k}: every new id names the added file")
    low = ["0" * 39 + str(i) for i in range(3)]  # sorts before every other blob, the old position-based worst case
    c = plan_ids(r, el + low)
    gk = gone_by_kind(a, c)
    check(sum(gk.values()) <= 3 * len(want), f"three files sorting first displace at most three files per kind ({sum(gk.values())})")
    check(all(v <= 3 for v in gk.values()), f"... and at most three in any one kind ({dict(gk)})")
    picked = {p.split("-")[-1] for p in a}
    unpicked = next(x for x in el if x not in picked)
    check(plan_ids(r, [x for x in el if x != unpicked]) == a, "removing a file no kind picked changes nothing")
    victim = a[0].split("-")[-1]
    d = plan_ids(r, [x for x in el if x != victim])
    check(all(p.endswith(victim) for p in set(a) - set(d)), "removing a picked file removes only that file's ids")

    sub = el[:120]
    check(r.ranked(sub, "annotate") == [x for x in r.ranked(el, "annotate") if x in set(sub)],
          "ranked: a subset keeps the superset's order")
    check(r.ranked(el, "annotate") != r.ranked(el, "rewrite"), "ranked: each kind has its own order")
    check(sorted(r.ranked(el, "sign")) == sorted(el), "ranked: a permutation of the eligible files")

    e49 = blobs(49, "seven")
    p49 = plan_ids(r, e49)
    check(len(p49) == len(set(p49)), "49 eligible files (a multiple of 7): no id repeats")
    check(Counter(kind(p) for p in p49)["annotate"] == counts["annotate"], "49 eligible files: annotate keeps 40 distinct files")
    e5 = blobs(5, "few")
    p5 = plan_ids(r, e5)
    check(len(p5) == len(set(p5)) and Counter(kind(p) for p in p5)["annotate"] == 5, "5 eligible files: each picked once")
    check(plan_ids(r, []) == [], "no eligible file: no corpus probe (unlock is stubbed out)")

    first_r2 = r.ranked(el, "decrypt-r2")[0]
    e = plan_ids(r, el, encrypt={first_r2})
    check(f"decrypt-r2-{first_r2}" not in e and Counter(kind(p) for p in e)["decrypt-r2"] == counts["decrypt"] // 3,
          "a file qpdf can't encrypt is passed over and the variant keeps its count")
    check(set(a) - set(e) == {f"decrypt-r2-{first_r2}"}, "... and only that id changes")
    first_v = r.ranked(el, "verify")[0]
    v = plan_ids(r, el, sign={first_v})
    check(not any(p.endswith(first_v) and p.startswith("verify") for p in v)
          and Counter(kind(p) for p in v)["verify"] == counts["verify"], "a file pyHanko can't sign is passed over, verify keeps 20")
    first_x = r.ranked(el, "redact")[0]
    x = plan_ids(r, el, redact={first_x})
    check(f"redact-{first_x}" not in x and Counter(kind(p) for p in x)["redact"] == counts["redact"],
          "a file with no word to redact is passed over, redact keeps its count")
    few = set(el[:3])
    f = plan_ids(r, el, fields=few)
    check({p for p in f if p.startswith("fill-")} == {f"fill-{b}" for b in few}, "fill takes every file with a text field when fewer than its count")


def run_verdict(verdict: Path, td: Path, plan, baseline: dict | None, probes_arg: bool = True, raw: str | None = None) -> tuple[int, dict | None]:
    ref, res, corpus, pdir, out = (td / n for n in ("ref", "res", "corpus", "probes", "out"))
    for d in (ref, res, corpus, pdir):
        d.mkdir(exist_ok=True)
    (ref / "reference.json").write_text(json.dumps({"tools": {}, "files": {}}))
    (res / "results.json").write_text(json.dumps({"binary": "x", "files": {}, "probes": {}}))
    pf = pdir / "probe-plan.json"
    pf.unlink(missing_ok=True)
    if raw is not None:
        pf.write_text(raw)
    elif plan is not None:
        pf.write_text(json.dumps(plan))
    args = [sys.executable, str(verdict), "--tier", "smoke", "--ref", str(ref), "--results", str(res),
            "--corpus", str(corpus), "--out", str(out)]
    if probes_arg:
        args += ["--probes", str(pdir)]
    if baseline is None:
        args += ["--baseline-status", "none-ever"]
    else:
        (td / "base.json").write_text(json.dumps(baseline))
        args += ["--baseline-status", "found", "--baseline", str(td / "base.json")]
    rc = subprocess.run(args, capture_output=True).returncode
    report = json.loads((out / "report.json").read_text()) if (out / "report.json").exists() and rc != 75 else None
    if (out / "report.json").exists():
        (out / "report.json").unlink()
    return rc, report


def test_verdict(V, verdict_path: Path) -> None:
    print("verdict (ratchet, not_judged, main):")
    if not hasattr(V, "not_judged"):  # main's copy before this proposal: one failing case, not a crash
        V.not_judged = lambda cur, base: None
        check(False, "verdict.py has not_judged()")
    base = {"files": {}, "pages": {}, "journeys": {}, "tests_passed": 0,
            "probes": {"kept": True, "gone": True, "was-failing": False, "failing-gone": False}}
    cur = {"files": {}, "pages": {}, "journeys": {}, "tests_passed": 0, "probes": {"kept": True, "was-failing": False}}
    check(V.ratchet(cur, base) == [], "a passing baseline id not in this plan is not judged")
    check(V.ratchet({**cur, "probes": {"kept": False, "was-failing": False}}, base) == ["probe regressed: kept"],
          "a passing baseline id in the plan that fails regresses")
    check(V.ratchet({**cur, "probes": {}}, base) == [], "an empty current probe set judges nothing (main() refuses it first)")
    check(V.not_judged(cur, base) == ["gone"], "not_judged lists the passing baseline ids the plan lacks, only those")
    check(V.not_judged(cur, None) == [] and V.not_judged(cur, {}) == [], "not_judged with no baseline is empty")
    plan = [{"id": "kept", "kind": "rewrite", "input": "corpus:x"}]
    probes, _ = V.grade_probes(plan, {"probes": {}}, {})
    check(probes == {"kept": {"kind": "rewrite", "ok": False, "why": "missing"}}, "a plan id with no result is graded, as a failure")
    snap = V.snapshot({"files": {}, "pages": {}}, probes, {}, {"passed": 0})
    check(V.ratchet(snap, base) == ["probe regressed: kept"], "... so a passing baseline id with no result regresses")

    with tempfile.TemporaryDirectory() as t:
        td = Path(t)
        for what, kw in (("no plan file", {"plan": None}), ("no --probes", {"plan": {"probes": plan}, "probes_arg": False}),
                         ("an empty plan", {"plan": {"probes": []}}), ("probes not a list", {"plan": {"probes": {"kept": 1}}}),
                         ("a plan that is a list", {"plan": plan}), ("a plan of non-objects", {"plan": {"probes": ["kept"]}}),
                         ("no probes key", {"plan": {}}), ("bad JSON", {"plan": None, "raw": "{not json"})):
            rc, _ = run_verdict(verdict_path, td, baseline={"probes": {"kept": True}, "tests_passed": 0}, **kw)
            check(rc == 75, f"{what}: the verdict stops as an infra failure ({rc})")
        rc, rep = run_verdict(verdict_path, td, {"probes": plan}, {"probes": {"kept": False, "gone": True}, "tests_passed": 0})
        check(rc == 0 and rep and rep["pass"] and rep["regressions"] == [], f"a passing baseline id not in the plan: the verdict passes ({rc})")
        check(bool(rep) and any("1 passing baseline probe(s) not in this run's plan" in n and "gone" in n for n in rep["notes"]),
              "... and its note names the id")
        rc, rep = run_verdict(verdict_path, td, {"probes": plan}, {"probes": {"kept": True}, "tests_passed": 0})
        check(rc == 1 and rep and rep["regressions"] == ["probe regressed: kept"], f"a passing baseline id in the plan that fails: the verdict fails ({rc})")
        check(bool(rep) and not any("not judged" in n for n in rep["notes"]), "... with no not-judged note")
        rc, rep = run_verdict(verdict_path, td, {"probes": plan}, None)
        check(rc == 0 and rep and rep["pass"], f"a readable plan with no baseline passes ({rc})")


def main() -> None:
    args = sys.argv[1:]
    if args and len(args) != 2:
        print(__doc__, file=sys.stderr)
        sys.exit(2)
    verdict_p, ref_p = [Path(p) for p in args] if args else [ROOT / p for p in DEFAULTS]
    test_verdict(load("verdict_under_test", verdict_p), verdict_p)
    test_reference(load("reference_under_test", ref_p))
    print(f"test-probe-ids: {PASSED}/{PASSED + len(FAILS)} passed")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
