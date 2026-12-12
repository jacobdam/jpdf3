#!/usr/bin/env python3
"""Tests of the "unlock" probe (ops/proposals/m1-decrypt-probe.md, #566; ops/proposals/unlock-answers.md,
#1133: the drawn counts are written nowhere, and verdict.py reads each from its input with qpdf).

usage: test-unlock.py VERDICT RUN_UNTRUSTED REFERENCE GATES
       (defaults: ops/judge/verdict.py ops/judge/run_untrusted.py ops/judge/reference.py
        ops/judge/gates.toml of the repo this script is in)

Each argument is the file under test: the live protected file, or a patched copy. The script
imports the three Python files from the paths given, each with the lib/common.py beside it;
a copy with no lib/ beside it gets the first lib/common.py already on the path (an earlier
file's, else the repo's ops/judge/lib). It never writes next to them and works in a temporary
directory. The reference cases and the verdict's cases with a real qpdf need qpdf on PATH. The
manifest entry lists qpdf as a tool and CI's project jobs install it (#754), so under the runner a
missing qpdf fails the entry; run by hand without it, those cases are skipped with a SKIP line.
The verdict's count cases also run with its qpdf call stubbed, so they run without qpdf too.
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
import re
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


def encrypted_fixture(ref_mod, path: Path, pages: int, user: str, owner: str) -> bool:
    """An unlock-style input of `pages` pages, made with reference.py's own fixture and qpdf."""
    src = path.with_suffix(".src")
    ref_mod.unlock_fixture(src, pages, 2)
    r = subprocess.run(["qpdf", "--object-streams=generate", "--encrypt", f"--user-password={user}",
                        f"--owner-password={owner}", "--bits=256", "--", str(src), str(path)], capture_output=True)
    src.unlink()
    return r.returncode in (0, 3) and path.exists()


def test_verdict(verdict, ref_mod) -> None:
    print("verdict (check_probe, kind unlock):")
    with tempfile.TemporaryDirectory() as td:
        refdir = Path(td) / "ref"
        refdir.mkdir()
        probes = Path(td) / "probes"
        (probes / "inputs").mkdir(parents=True)
        ctx = {"ref": {"files": {}}, "corpus": None, "probes": probes, "resdir": None, "refdir": refdir, "tmp": None}

        def outcome(expect: str, status: str, stdout: str | None = None, inp: str = "unl-r6-0.pdf",
                    pw: str = "pw", c: dict = ctx):
            """(ok, why), or the exit code when the verdict stops, or "error" when it raises."""
            pr = {"id": "unlock-r6-user-0", "kind": "unlock", "input": f"probe:{inp}", "password": pw, "expect": expect}
            r = {"status": status, "code": {"ok": 0, "error": 2, "unsupported": 3}.get(status), "out": None}
            if stdout is not None:
                r["stdout"] = stdout
            try:
                return verdict.check_probe(pr, r, c)
            except SystemExit as e:
                return e.code
            except Exception:  # a grader error fails the item, as grade_probes does
                return "error"

        def grade(*a, **k) -> bool:
            got = outcome(*a, **k)
            return isinstance(got, tuple) and got[0] is True

        # #1133: a missing input stops the verdict (exit 75) whatever is expected, before qpdf runs
        for expect, st in (("open", "ok"), ("refuse", "error")):
            got = outcome(expect, st, '{"pages": 3}', inp="unl-r6-9.pdf")
            check(got == 75, f"{expect}: a missing input stops the verdict, exit 75 ({got})")
        # the refuse case needs no count: only a clean typed error (exit 2) passes
        (probes / "inputs" / "unl-r2-5.pdf").write_bytes(b"not read for a refuse probe")
        check(grade("refuse", "error", inp="unl-r2-5.pdf"), "refuse: exit 2 passes")
        for st in ("ok", "unsupported", "crash", "timeout", "missing"):
            check(not grade("refuse", st, '{"pages": 3}', inp="unl-r2-5.pdf"), f"refuse: status {st} fails")
        # other kinds keep the old status gate
        pr = {"id": "verify-good-b3", "kind": "verify", "input": "probe:x.pdf", "expect": "valid"}
        try:
            ok, why = verdict.check_probe(pr, {"status": "error", "code": 2}, ctx)
        except Exception as e:
            ok, why = None, repr(e)
        check(ok is False and why == "error", "other kinds: a non-ok status still fails before grading")
        # the count cases without qpdf (run on Linux CI, #1133 R1.1): the verdict module's qpdf
        # call is stubbed to print each input's count, so every output form and status is graded
        stub_counts = {"unl-r6-0.pdf": (0, b"3\n"), "unl-r6-1.pdf": (0, b"1\n"),
                       "unl-r6-3.pdf": (2, b""), "unl-r6-4.pdf": (0, b"three\n"), "unl-r6-5.pdf": (0, b"")}
        calls: list = []

        def fake_qpdf(cmd, timeout_s=120):
            calls.append(cmd)
            code, out = stub_counts.get(Path(cmd[-1]).name, (2, b""))
            return subprocess.CompletedProcess(cmd, code, out, b"")

        for name in stub_counts:
            (probes / "inputs" / name).write_bytes(b"stub input")
        real_run_tool = verdict.C.run_tool
        verdict.C.run_tool = fake_qpdf
        try:
            check(grade("open", "ok", '{"pages": 3}'), "stub: exit 0 with the input's page count passes")
            check(calls and calls[-1] == ["qpdf", "--password=pw", "--show-npages", str(probes / "inputs" / "unl-r6-0.pdf")],
                  "stub: the count is read with exactly `qpdf --password=<plan password> --show-npages <input>`")
            check(grade("open", "ok", '{"pages": 3}\n'), "stub: a trailing newline is fine")
            check(grade("open", "ok", '{"pages": 1}', inp="unl-r6-1.pdf"), "stub: the count is read per input")
            for out, why in (('{"pages": 2}', "one page short"), ('{"pages": 4}', "one page over"),
                             ('{"pages": "3"}', "the count as a string"), ('{"pages": 3.0}', "the count as a float"),
                             ('{"page": 3}', "a misspelled key"), ('[3]', "a JSON array"), ('pages: 3', "non-JSON output"),
                             ('null', "null"), (None, "no stdout recorded")):
                check(not grade("open", "ok", out), f"stub: {why} fails")
            check(not grade("open", "ok", '{"pages": true}', inp="unl-r6-1.pdf"), "stub: true for a 1-page input fails")
            for st in ("error", "unsupported", "crash", "timeout", "missing"):
                check(not grade("open", st, '{"pages": 3}'), f"stub: status {st} fails")
            # a count qpdf can't read is the judge's fault: the verdict stops, whatever the CLI did
            for inp, what in (("unl-r6-3.pdf", "qpdf exits 2"), ("unl-r6-4.pdf", "qpdf prints no integer"),
                              ("unl-r6-5.pdf", "qpdf prints nothing")):
                for st in ("ok", "error"):
                    got = outcome("open", st, '{"pages": 3}', inp=inp)
                    check(got == 75, f"stub: {what} stops the verdict, exit 75, for CLI status {st} ({got})")
            calls.clear()
            check(grade("refuse", "error", inp="unl-r6-3.pdf") and not calls, "stub: a refuse probe runs no qpdf")
        finally:
            verdict.C.run_tool = real_run_tool
        for name in stub_counts:
            (probes / "inputs" / name).unlink()
        if not shutil.which("qpdf"):
            print("  SKIP verdict cases with a real qpdf: qpdf is not on PATH")
        else:
            made = [encrypted_fixture(ref_mod, probes / "inputs" / name, n, "pw", "pw-owner")
                    for name, n in (("unl-r6-0.pdf", 3), ("unl-r6-1.pdf", 1))]
            check(all(made), "fixtures of 3 and 1 pages made with qpdf")
            # a decoy count file where unlock.json was: the verdict reads no count from the reference dir
            (refdir / "unlock.json").write_text(json.dumps({"unl-r6-0.pdf": {"pages": 5}, "unl-r6-1.pdf": {"pages": 5}}))
            check(grade("open", "ok", '{"pages": 3}'), "qpdf: exit 0 with the input's page count passes")
            check(grade("open", "ok", '{"pages": 3}', pw="pw-owner"), "qpdf: the owner password reads the same count")
            check(grade("open", "ok", '{"pages": 1}', inp="unl-r6-1.pdf"), "qpdf: the count is read per input")
            check(not grade("open", "ok", '{"pages": 5}'), "qpdf: the count in a reference-dir unlock.json fails")
            check(not grade("open", "ok", '{"pages": 4}'), "qpdf: one page over fails")
            (probes / "inputs" / "unl-r6-2.pdf").write_bytes(b"not a PDF")
            for st in ("ok", "error"):
                got = outcome("open", st, '{"pages": 3}', pw="jpdf-wrong")
                check(got == 75, f"qpdf: a plan password qpdf refuses stops the verdict, for CLI status {st} ({got})")
                got = outcome("open", st, '{"pages": 3}', inp="unl-r6-2.pdf")
                check(got == 75, f"qpdf: an input qpdf can't open stops the verdict, for CLI status {st} ({got})")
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
            pr = {"id": "unlock-r2-wrong-0", "kind": "unlock", "input": "probe:unl-r2-0.pdf", "password": "jpdf-wrong",
                  "expect": "refuse"}
            ru.C.run_limited = fake("ok", b'{"pages": 3}')
            d = ru.run_probe("/bin/jpdf-cli", pr, Path(td) / "corpus", probes, out)
            cmd, t = seen[-1] if seen else (None, None)
            check(cmd == ["/bin/jpdf-cli", "info", str(probes / "inputs" / "unl-r2-0.pdf"), "--password", "jpdf-wrong"],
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


def plaintext_guesses(data: bytes) -> dict:
    """Page counts a CLI that checks the password but decrypts nothing could print.

    Read from what stays in plaintext: the object stream's /N and the xref stream's /Size
    (object counts), and the number of streams (AS.7's reviewer counted stream dictionaries).
    """
    n = sum(int(x) for x in re.findall(rb"/N (\d+)", data))
    size = max([int(x) for x in re.findall(rb"/Size (\d+)", data)] or [0])
    guesses = {f"/N - {k}": n - k for k in range(12)}
    guesses |= {f"/Size - {k}": size - k for k in range(16)}
    return guesses | {"the number of streams": len(re.findall(rb"\bstream\r?\n", data)), "the minimum, 2": 2}


def test_reference(ref_mod) -> None:
    print("reference (build_probes, kind unlock):")
    if not shutil.which("qpdf"):
        # a hand run only: the runner fails the entry when qpdf (one of its tools) is missing.
        # Skipped cases count neither as passed nor as failed.
        print("  SKIP reference cases: qpdf is not on PATH")
        return
    ref_mod.make_sign_material = lambda d: False  # no signing tools needed for these cases
    counts = dict(ref_mod.PROBE_COUNTS)
    check(counts.get("unlock") == 25, "PROBE_COUNTS gives unlock 25 inputs, 5 per revision")
    ref_mod.PROBE_COUNTS = {k: (v if k == "unlock" else 0) for k, v in counts.items()}
    revs = ["r2", "r3", "r4", "r5", "r6"]
    real_fixture = ref_mod.unlock_fixture
    drawn: list[int] = []

    def recording_fixture(path, pages, pad):  # the count reference.py drew, in draw order
        drawn.append(pages)
        return real_fixture(path, pages, pad)

    def draw(refout: Path, pdir: Path) -> tuple[list, dict]:
        drawn.clear()
        plan = ref_mod.build_probes({}, corpus, refout, pdir)["probes"]
        return plan, {f"unl-{revs[i % 5]}-{i}.pdf": n for i, n in enumerate(drawn)}

    ref_mod.unlock_fixture = recording_fixture
    with tempfile.TemporaryDirectory() as td:
        corpus, refout, pdir = Path(td) / "corpus", Path(td) / "ref", Path(td) / "probes"
        corpus.mkdir()
        # an empty corpus: the inputs are fixtures reference.py writes, so no corpus file is needed
        try:
            plan, want = draw(refout, pdir)
        except SystemExit as e:
            plan, want = [], {}
            check(False, f"build_probes runs (it exited {e.code})")
        un = [p for p in plan if p["kind"] == "unlock"]
        files = sorted({p["input"].split(":", 1)[1] for p in un})
        check(len(plan) == len(un) == 75 and len(files) == 25, f"25 inputs give 75 unlock probes ({len(un)}, {len(files)})")
        check(all(sum(1 for f in files if f.startswith(f"unl-{r}-")) == 5 for r in revs), "5 inputs per revision R2 to R6")
        check(all(sum(1 for p in un if p["input"] == f"probe:{f}") == 3 for f in files), "every input gets three probes")
        check(len({p["id"] for p in un}) == len(un), "probe ids are unique")
        names = [f"unl-{revs[i % 5]}-{i}.pdf" for i in range(25)]
        check(files == sorted(names), "the inputs are named exactly unl-<rev>-<i>.pdf (no count in a name)")
        check(sorted(p["id"] for p in un) == sorted(f"unlock-{revs[i % 5]}-{who}-{i}" for i in range(25)
                                                    for who in ("user", "owner", "wrong"))
              and all(p["input"] == f"probe:unl-{p['id'].split('-')[1]}-{p['id'].split('-')[3]}.pdf" for p in un),
              "the ids are exactly unlock-<rev>-<role>-<i>, each on its own input (no count in an id)")
        roles = {"user": ("jpdf-user", "open"), "owner": ("jpdf-owner", "open"), "wrong": ("jpdf-wrong", "refuse")}
        check(all((p["password"], p["expect"]) == roles[p["id"].split("-")[2]] for p in un),
              "user and owner passwords expect open, the wrong one refuse")
        check(all(set(p) == {"id", "kind", "input", "password", "expect"} for p in un),
              "the plan holds no expected count (it goes to the untrusted job)")
        check(sorted(want) == files and all(type(v) is int and 2 <= v <= 64 for v in want.values()),
              "one count drawn per input, 2 to 64")
        # #1133: the reference dir is uploaded before the untrusted job runs, so the draw leaves
        # nothing there, and nothing but the inputs in the probe dir
        check(not [f for f in refout.rglob("*")], "the reference dir gets nothing from the unlock draw")
        check(sorted(f.relative_to(pdir).as_posix() for f in pdir.rglob("*") if f.is_file())
              == sorted(f"inputs/{f}" for f in files), "the probe dir holds only the inputs")
        check(len(set(want.values())) >= 5, f"the counts vary ({sorted(want.values())})")
        hits = {}
        for f in files:
            path = pdir / "inputs" / f
            data = path.read_bytes()
            rev = f.split("-")[1]
            check(b"/Count" not in data and b"/Count" not in ref_mod.C.raw_and_inflated(data),
                  f"{f}: no plaintext /Count (the page tree is encrypted)")
            show = subprocess.run(["qpdf", "--show-encryption", "--password=jpdf-user", str(path)], capture_output=True, text=True)
            check(f"R = {rev[1:]}\n" in show.stdout, f"{f}: encrypted with R{rev[1:]}")
            for pw, ok in (("jpdf-user", True), ("jpdf-owner", True), ("jpdf-wrong", False)):
                r = subprocess.run(["qpdf", f"--password={pw}", "--show-npages", str(path)], capture_output=True, text=True)
                got = r.returncode == 0 and r.stdout.strip() == str(want.get(f))
                check(got == ok and (ok or r.returncode != 0),
                      f"{f}: qpdf with {pw} {'opens it with the drawn count' if ok else 'is refused'}")
            for name, guess in plaintext_guesses(data).items():
                hits[name] = hits.get(name, 0) + (guess == want.get(f))
        for name, n in hits.items():
            check(n <= 5, f"a CLI printing {name} matches at most 5 of 25 inputs ({n})")
        # a second run draws new counts
        again, want2 = draw(Path(td) / "ref2", Path(td) / "probes2")
        check(again == plan and want2 != want, "a second run gives the same plan and new counts")
        if not all(any(f.startswith(f"unl-{r}-") for f in files) for r in ("r5", "r6")) or not hasattr(ref_mod, "unlock_problem"):
            check(False, "an R5 and an R6 input and unlock_problem exist (the remaining cases need them)")
            ref_mod.PROBE_COUNTS, ref_mod.unlock_fixture = counts, real_fixture
            return
        # unlock_problem: each check refuses a near miss and accepts the real input
        f6 = pdir / "inputs" / next(f for f in files if f.startswith("unl-r6-"))
        f5 = pdir / "inputs" / next(f for f in files if f.startswith("unl-r5-"))
        n6 = want[f6.name]
        check(ref_mod.unlock_problem(f6, "r6", n6) == "", "unlock_problem accepts a confirmed input")
        check(ref_mod.unlock_problem(f6, "r6", n6 + 1) != "", "unlock_problem refuses a count one over")
        check(ref_mod.unlock_problem(f5, "r6", want[f5.name]) != "", "unlock_problem refuses the wrong revision")
        check(ref_mod.unlock_problem(pdir / "inputs" / "absent.pdf", "r6", 2) != "", "unlock_problem refuses a missing file")
        plain = Path(td) / "plain.pdf"
        ref_mod.unlock_fixture(plain, 4, 3)
        check(ref_mod.unlock_problem(plain, "r6", 4) != "", "unlock_problem refuses an unencrypted file (plaintext /Count)")
        r = subprocess.run(["qpdf", "--show-npages", str(plain)], capture_output=True, text=True)
        check(r.returncode == 0 and r.stdout.strip() == "4" and plain.read_bytes().count(b"/JPDFPad") == 4,
              "unlock_fixture writes the page count and the padding asked for")
        real_wrong = ref_mod.WRONG_PW
        ref_mod.WRONG_PW = "jpdf-owner"  # a "wrong" password that opens the file
        try:
            check(ref_mod.unlock_problem(f6, "r6", n6) != "", "unlock_problem refuses an input the wrong password opens")
        finally:
            ref_mod.WRONG_PW = real_wrong

        # a missing revision stops the job (CX.7): qpdf failing on R6, or a plaintext /Count
        def stops(patch) -> bool:
            real = (ref_mod.C.run_tool, ref_mod.C.raw_and_inflated)
            patch()
            try:
                ref_mod.build_probes({}, corpus, Path(td) / "ref3", Path(td) / "probes3")
            except SystemExit as e:
                return e.code == 75
            finally:
                ref_mod.C.run_tool, ref_mod.C.raw_and_inflated = real
            return False

        run_tool = ref_mod.C.run_tool

        def fail_r6(cmd, timeout_s=120):
            if "--encrypt" in cmd and "--bits=256" in cmd and "--force-R5" not in cmd:
                return subprocess.CompletedProcess(cmd, 2, b"", b"")
            return run_tool(cmd, timeout_s)

        check(stops(lambda: setattr(ref_mod.C, "run_tool", fail_r6)), "qpdf failing on R6 stops the job as an infra failure")
        check(stops(lambda: setattr(ref_mod.C, "raw_and_inflated", lambda data: b"/Count 1")),
              "an input with a plaintext /Count stops the job as an infra failure")
    ref_mod.PROBE_COUNTS, ref_mod.unlock_fixture = counts, real_fixture


def main() -> None:
    args = sys.argv[1:]
    if args and len(args) != 4:
        print(__doc__, file=sys.stderr)
        sys.exit(2)
    paths = [Path(p) for p in args] if args else [ROOT / p for p in DEFAULTS]
    verdict_p, ru_p, ref_p, gates_p = paths
    test_gates(gates_p)
    test_verdict(load("verdict_under_test", verdict_p), load("reference_for_fixtures", ref_p))
    test_run_untrusted(load("run_untrusted_under_test", ru_p))
    test_reference(load("reference_under_test", ref_p))
    print(f"test-unlock: {PASSED}/{PASSED + len(FAILS)} passed")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
