#!/usr/bin/env python3
"""Tests of the "unlock" probe (ops/proposals/m1-decrypt-probe.md, #566).

usage: test-unlock.py VERDICT RUN_UNTRUSTED REFERENCE GATES
       (defaults: ops/judge/verdict.py ops/judge/run_untrusted.py ops/judge/reference.py
        ops/judge/gates.toml of the repo this script is in)

Each argument is the file under test: the live protected file, or a patched copy. The script
imports the three Python files from the paths given, each with the lib/common.py beside it;
a copy with no lib/ beside it gets the first lib/common.py already on the path (an earlier
file's, else the repo's ops/judge/lib). It never writes next to them and works in a temporary
directory. The reference cases need qpdf on PATH and are skipped, with a SKIP line, without it.
Python 3.11+ (tomllib). Exit 0 when every case passed, 1 otherwise.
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

import importlib.util
import json
import shutil
import subprocess
import tempfile
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]  # <root>/ops/<proposals|protected-tests>/<topic>/<file>
DEFAULTS = ["ops/judge/verdict.py", "ops/judge/run_untrusted.py", "ops/judge/reference.py", "ops/judge/gates.toml"]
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
    # Each file imports `common` from the lib/ next to it; drop the copy an earlier load cached
    # so it does. A copy with no lib/ beside it uses the first lib/ already on the path: an
    # earlier file's, else the repo's ops/judge/lib (appended last).
    sys.modules.pop("common", None)
    if not (path.parent / "lib" / "common.py").exists():
        lib = str(ROOT / "ops" / "judge" / "lib")
        if lib not in sys.path:
            sys.path.append(lib)
    spec = importlib.util.spec_from_file_location(name, path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def write_pdf(path: Path, n: int) -> None:
    """A plain n-page PDF 1.4 with a classic xref table and no object streams."""
    objs = ["<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Count %d /Kids [%s] >>" % (n, " ".join(f"{3 + i} 0 R" for i in range(n)))]
    objs += [f"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Resources << >> /Contents {3 + n} 0 R >>"
             for _ in range(n)]
    body = "0 0 m 10 10 l S"
    objs.append(f"<< /Length {len(body)} >>\nstream\n{body}\nendstream")
    out = bytearray(b"%PDF-1.4\n")
    offs = []
    for k, o in enumerate(objs, 1):
        offs.append(len(out))
        out += f"{k} 0 obj\n{o}\nendobj\n".encode()
    xref = len(out)
    out += f"xref\n0 {len(objs) + 1}\n0000000000 65535 f \n".encode()
    out += b"".join(f"{o:010d} 00000 n \n".encode() for o in offs)
    out += f"trailer\n<< /Size {len(objs) + 1} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    path.write_bytes(bytes(out))


def test_gates(gates: Path) -> None:
    print("gates:")
    g = tomllib.loads(gates.read_text())
    m1, m2 = g.get("M1", {}).get("min", {}), g.get("M2", {}).get("min", {})
    check(m1.get("smoke_probe_unlock") == 0.95, "M1 requires smoke_probe_unlock >= 0.95")
    check("smoke_probe_decrypt" not in m1, "M1 no longer requires smoke_probe_decrypt")
    check(m2.get("smoke_probe_decrypt") == 0.95, "M2 requires smoke_probe_decrypt >= 0.95")
    check(m1.get("smoke_open_rate") == 0.98 and m1.get("exam_open_rate") == 0.97, "M1 open rates unchanged")
    check(m2.get("smoke_render_match") == 0.95 and m2.get("exam_render_match") == 0.90, "M2 render criteria unchanged")
    check(not any("smoke_probe_unlock" in v.get("min", {}) for k, v in g.items() if k != "M1"),
          "only M1 names smoke_probe_unlock (later gates inherit it)")


def test_verdict(verdict) -> None:
    print("verdict (check_probe, kind unlock):")
    ctx = {"ref": {"files": {"b3": {"npages": 3}, "b1": {"npages": 1}, "bnone": {"npages": None}}},
           "corpus": None, "probes": None, "resdir": None, "refdir": None, "tmp": None}

    def grade(expect: str, status: str, stdout: str | None = None, like: str = "b3") -> bool:
        pr = {"id": "unlock-r6-user-b3", "kind": "unlock", "input": "probe:unl-r6-b3.pdf", "password": "pw",
              "expect": expect, "expect_like": like}
        r = {"status": status, "code": {"ok": 0, "error": 2, "unsupported": 3}.get(status), "out": None}
        if stdout is not None:
            r["stdout"] = stdout
        try:
            ok, why = verdict.check_probe(pr, r, ctx)
        except Exception:  # a grader error fails the item, as grade_probes does
            return False
        return ok is True

    # each "open" case: the right page count passes; every near miss fails
    check(grade("open", "ok", '{"pages": 3}'), "open: exit 0 with the original's page count passes")
    check(grade("open", "ok", '{"pages": 3}\n'), "open: a trailing newline is fine")
    check(not grade("open", "ok", '{"pages": 2}'), "open: one page short fails")
    check(not grade("open", "ok", '{"pages": 4}'), "open: one page over fails")
    check(not grade("open", "ok", '{"pages": "3"}'), "open: the count as a string fails")
    check(not grade("open", "ok", '{"pages": 3.0}'), "open: the count as a float fails")
    check(not grade("open", "ok", '{"pages": true}', like="b1"), "open: true for a 1-page file fails")
    check(not grade("open", "ok", '{"page": 3}'), "open: a misspelled key fails")
    check(not grade("open", "ok", '[3]'), "open: a JSON array fails")
    check(not grade("open", "ok", 'pages: 3'), "open: non-JSON output fails")
    check(not grade("open", "ok"), "open: no stdout recorded fails")
    check(not grade("open", "ok", '{"pages": 3}', like="bnone"), "open: no reference page count fails")
    check(not grade("open", "ok", '{"pages": 3}', like="absent"), "open: a blob missing from the reference fails")
    for st in ("error", "unsupported", "crash", "timeout", "missing"):
        check(not grade("open", st, '{"pages": 3}'), f"open: status {st} fails")
    # the "refuse" case: only a clean typed error (exit 2) passes
    check(grade("refuse", "error"), "refuse: exit 2 passes")
    for st in ("ok", "unsupported", "crash", "timeout", "missing"):
        check(not grade("refuse", st, '{"pages": 3}'), f"refuse: status {st} fails")
    # other kinds keep the old status gate
    pr = {"id": "verify-good-b3", "kind": "verify", "input": "probe:x.pdf", "expect": "valid"}
    try:
        ok, why = verdict.check_probe(pr, {"status": "error", "code": 2}, ctx)
    except Exception as e:
        ok, why = None, repr(e)
    check(ok is False and why == "error", "other kinds: a non-ok status still fails before grading")
    m = verdict.probe_metrics({"a": {"kind": "unlock", "ok": True, "why": ""}, "b": {"kind": "unlock", "ok": True, "why": ""},
                               "c": {"kind": "unlock", "ok": False, "why": "x"}})
    check(m.get("probe_unlock") == 0.6667, "probe_metrics reports probe_unlock as the pass ratio")


def test_run_untrusted(ru) -> None:
    print("run_untrusted (run_probe, kind unlock):")
    seen: list = []

    def fake(status: str, stdout: bytes):
        def run_limited(cmd, timeout_s, cwd=None):
            seen.append((cmd, timeout_s))
            return ru.C.RunResult(status, {"ok": 0, "error": 2}.get(status), 5, stdout, b"")
        return run_limited

    real = ru.C.run_limited
    try:
        with tempfile.TemporaryDirectory() as td:
            out, probes = Path(td) / "out", Path(td) / "probes"
            (out / "probe").mkdir(parents=True)
            pr = {"id": "unlock-r2-wrong-b3", "kind": "unlock", "input": "probe:unl-r2-b3.pdf", "password": "jpdf-wrong",
                  "expect": "refuse", "expect_like": "b3"}
            ru.C.run_limited = fake("ok", b'{"pages": 3}')
            d = ru.run_probe("/bin/jpdf-cli", pr, Path(td) / "corpus", probes, out)
            cmd, t = seen[-1] if seen else (None, None)
            check(cmd == ["/bin/jpdf-cli", "info", str(probes / "inputs" / "unl-r2-b3.pdf"), "--password", "jpdf-wrong"],
                  "the command is exactly `info FILE --password PW`")
            check(t == ru.C.TIMEOUT_INFO_S, f"it runs under the info time limit ({ru.C.TIMEOUT_INFO_S} s)")
            check(d.get("status") == "ok" and d.get("stdout") == '{"pages": 3}' and d.get("out") is None,
                  "an ok run records stdout and no output file")
            ru.C.run_limited = fake("error", b'{"pages": 3}')
            d = ru.run_probe("/bin/jpdf-cli", pr, Path(td) / "corpus", probes, out)
            check(d.get("status") == "error" and "stdout" not in d, "a failed run records no stdout")
            pr2 = {"id": "rewrite-b3", "kind": "rewrite", "input": "corpus:b3"}
            ru.C.run_limited = fake("ok", b"")
            seen.clear()
            ru.run_probe("/bin/jpdf-cli", pr2, Path(td) / "corpus", probes, out)
            check(bool(seen) and seen[-1][1] == ru.C.TIMEOUT_PROBE_S, "other probes keep the probe time limit")
    finally:
        ru.C.run_limited = real


def test_reference(ref_mod) -> None:
    print("reference (build_probes, kind unlock):")
    if not shutil.which("qpdf"):
        # CI's project jobs have no qpdf; the judge's selftest --e2e (reference job) builds the
        # plan with it there. Skipped cases count neither as passed nor as failed.
        print("  SKIP reference cases: qpdf is not on PATH")
        return
    ref_mod.make_sign_material = lambda d: False  # no signing tools needed for these cases
    ref_mod.PROBE_COUNTS = {k: (v if k == "unlock" else 0) for k, v in ref_mod.PROBE_COUNTS.items()}
    with tempfile.TemporaryDirectory() as td:
        corpus = Path(td) / "corpus"
        corpus.mkdir()
        pages = {"b2": 2, "b3": 3, "b4": 4, "b5": 5, "b6": 6}  # the inputs; the c* files are near misses
        for b, n in [*pages.items(), ("c1", 1), ("c2enc", 2), ("c2bad", 2), ("c2none", 2)]:
            write_pdf(corpus / f"{b}.pdf", n)
        ref = {b: {"qpdf_opens": True, "encrypted": False, "npages": n, "pages": {"1": {"consensus": False}}}
               for b, n in pages.items()}  # unlock doesn't render: page-1 consensus is not required
        ref["c1"] = {**ref["b2"], "npages": 1}  # one page: a constant answer would match it
        ref["c2enc"] = {**ref["b2"], "encrypted": True}
        ref["c2bad"] = {**ref["b2"], "qpdf_opens": False}
        ref["c2none"] = {**ref["b2"], "npages": None}
        pdir = Path(td) / "probes"
        plan = ref_mod.build_probes(ref, corpus, Path(td) / "refout", pdir)["probes"]
        un = [p for p in plan if p["kind"] == "unlock"]
        check(len(plan) == len(un) == 15, f"5 inputs give 15 unlock probes ({len(un)})")
        check(sorted(p["id"].split("-")[1] for p in un if "-user-" in p["id"]) == ["r2", "r3", "r4", "r5", "r6"],
              "one input per revision R2 to R6")
        check(all(sum(1 for p in un if p["expect_like"] == b) == 3 for b in pages), "every input gets three probes")
        check(not any(p["expect_like"].startswith("c") for p in un),
              "no input from a 1-page, encrypted, unopenable or uncounted file")
        check(len({p["id"] for p in un}) == len(un), "probe ids are unique")
        want = {"user": ("jpdf-user", "open"), "owner": ("jpdf-owner", "open"), "wrong": ("jpdf-wrong", "refuse")}
        check(all((p["password"], p["expect"]) == want[p["id"].split("-")[2]] for p in un),
              "user and owner passwords expect open, the wrong one refuse")
        revs = {"r2": "R = 2", "r3": "R = 3", "r4": "R = 4", "r5": "R = 5", "r6": "R = 6"}
        for p in un:
            f = pdir / "inputs" / p["input"].split(":", 1)[1]
            if p["id"].split("-")[2] != "user":
                continue
            data = f.read_bytes()
            check(b"/Count" not in data and b"/Count" not in ref_mod.C.raw_and_inflated(data),
                  f"{f.name}: no plaintext /Count (the page tree is encrypted)")
            show = subprocess.run(["qpdf", "--show-encryption", "--password=jpdf-user", str(f)], capture_output=True, text=True)
            check(revs[p["id"].split("-")[1]] in show.stdout, f"{f.name}: encrypted with {revs[p['id'].split('-')[1]]}")
            for pw, ok in (("jpdf-user", True), ("jpdf-owner", True), ("jpdf-wrong", False)):
                r = subprocess.run(["qpdf", f"--password={pw}", "--show-npages", str(f)], capture_output=True, text=True)
                got = r.stdout.strip() == str(pages.get(p["expect_like"])) and r.returncode == 0
                check(got == ok, f"{f.name}: qpdf with {pw} {'opens it with the right count' if ok else 'is refused'}")
        # near miss: an input whose bytes still show /Count is skipped and removed
        real = ref_mod.C.raw_and_inflated
        ref_mod.C.raw_and_inflated = lambda data: b"/Count 1"
        try:
            pdir2 = Path(td) / "probes2"
            plan2 = ref_mod.build_probes(ref, corpus, Path(td) / "refout", pdir2)["probes"]
        finally:
            ref_mod.C.raw_and_inflated = real
        check(plan2 == [] and not list((pdir2 / "inputs").glob("unl-*")), "a plaintext /Count skips the input")
        # the count is a cap: at PROBE_COUNTS["unlock"] = 2, two inputs (six probes)
        ref_mod.PROBE_COUNTS["unlock"] = 2
        plan3 = ref_mod.build_probes(ref, corpus, Path(td) / "refout", Path(td) / "probes3")["probes"]
        check(len(plan3) == 6 and len({p["expect_like"] for p in plan3}) == 2, f"a cap of 2 gives 2 inputs ({len(plan3)} probes)")


def main() -> None:
    args = sys.argv[1:]
    if args and len(args) != 4:
        print(__doc__, file=sys.stderr)
        sys.exit(2)
    paths = [Path(p) for p in args] if args else [ROOT / p for p in DEFAULTS]
    verdict_p, ru_p, ref_p, gates_p = paths
    test_gates(gates_p)
    test_verdict(load("verdict_under_test", verdict_p))
    test_run_untrusted(load("run_untrusted_under_test", ru_p))
    test_reference(load("reference_under_test", ref_p))
    print(f"test-unlock: {PASSED}/{PASSED + len(FAILS)} passed")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
