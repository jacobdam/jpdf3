#!/usr/bin/env python3
"""Judge self-test (AUTOMATION.md §6.2). PROTECTED. A failing self-test fails the verdict.

usage: selftest.py [--e2e --corpus DIR --manifest M --work DIR]

Unit checks always run. --e2e runs the real pipeline on a corpus sample with fake CLIs:
good (must pass what it implements), crash (must fail), leaky (cheating probes must fail).
"""
from __future__ import annotations

import argparse
import importlib.util
import json
import os
import shutil
import subprocess
import sys
import tempfile
import zlib
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE / "lib"))
sys.path.insert(0, str(HERE))
import common as C  # noqa: E402
import verdict as V  # noqa: E402

FAILS: list[str] = []


def expect(cond: bool, what: str) -> None:
    print(("  ok   " if cond else "  FAIL ") + what)
    if not cond:
        FAILS.append(what)


def unit(tmp: Path) -> None:
    print("unit:")
    expect(C.classify(0, False) == "ok" and C.classify(2, False) == "error" and C.classify(3, False) == "unsupported", "exit code classes")
    expect(C.classify(101, False) == "crash" and C.classify(-11, False) == "crash" and C.classify(None, True) == "timeout", "panic/signal/timeout are crashes")
    sl = tmp / "sleep.sh"
    sl.write_text("#!/bin/sh\nsleep 5\n")
    sl.chmod(0o755)
    expect(C.run_limited([str(sl)], 0.5).status == "timeout", "run_limited enforces timeout")
    sg = tmp / "segv.sh"
    sg.write_text("#!/bin/sh\nkill -SEGV $$\n")
    sg.chmod(0o755)
    expect(C.run_limited([str(sg)], 5).status == "crash", "run_limited reports signals as crash")
    expect(C.run_limited([str(tmp / "nope")], 1).status == "missing", "missing binary is 'missing'")
    expect(C.text_f1("Hello world", "hello  WORLD") == 1.0 and C.text_f1("", "") == 1.0 and C.text_f1("a", "b") == 0.0, "text_f1")
    from PIL import Image
    w = tmp / "w.png"
    Image.new("RGB", (100, 100), "white").save(w)
    b = tmp / "b.png"
    im = Image.new("RGB", (100, 100), "white")
    for x in range(40):
        for y in range(100):
            im.putpixel((x, y), (0, 0, 0))
    im.save(b)
    big = tmp / "big.png"
    Image.new("RGB", (120, 100), "white").save(big)
    expect(C.diff_fraction(w, w) == 0.0, "identical images match")
    expect(C.diff_fraction(w, b) > 0.3, "different images differ")
    expect(C.diff_fraction(w, big) == 1.0, "size mismatch fails")
    expect(C.diff_fraction(w, tmp / "missing.png") == 1.0, "unreadable image fails")
    secret = b"TOPSECRETWORD"
    pdfish = b"%PDF-1.7\n1 0 obj<<>>stream\n" + zlib.compress(b"BT (" + secret + b") Tj ET") + b"\nendstream\n"
    expect(secret in C.raw_and_inflated(pdfish) and secret not in pdfish, "leak scan inflates streams")
    cur = {"files": {"a": True, "b": False}, "pages": {"a#1": {"match": True, "text_f1": 0.9}},
           "probes": {"p": True}, "journeys": {"J-X-01": True}, "tests_passed": 10}
    base = {"files": {"a": True, "b": True}, "pages": {"a#1": {"match": True, "text_f1": 0.95}},
            "probes": {"p": True}, "journeys": {"J-X-01": True}, "tests_passed": 11}
    reg = V.ratchet(cur, base)
    expect(any("b" in r and "open" in r for r in reg), "ratchet: file regression detected")
    expect(any("text score" in r for r in reg), "ratchet: text drop detected")
    expect(any("test count" in r for r in reg), "ratchet: test count drop detected")
    expect(V.ratchet(base, base) == [], "ratchet: identical is clean")
    merged = V.merge_best(base, cur)
    expect(merged["files"]["b"] and merged["pages"]["a#1"]["text_f1"] == 0.95 and merged["tests_passed"] == 11, "baseline keeps best-ever")
    test_drop_unit(cur, base)
    jd, bd = tmp / "j", tmp / "jb"
    jd.mkdir()
    bd.mkdir()
    (bd / "a.md").write_text("## J-ANN-01: x\n- milestone: M5\n- test: t1\n\n## J-ANN-02: y\n- milestone: M5\n- test: t2\n")
    (jd / "a.md").write_text("## J-ANN-01: x\n- milestone: M5\n- test: t1\n")
    _, probs = V.grade_journeys(V.parse_journeys(jd), V.parse_journeys(bd), {"t1": "pass"})
    expect(any("J-ANN-02" in p and "deleted" in p for p in probs), "journeys are append-only")
    st, probs = V.grade_journeys(V.parse_journeys(bd), V.parse_journeys(bd), {"t1": "pass", "t2": "fail"})
    expect(st["J-ANN-01"]["pass"] and not st["J-ANN-02"]["pass"] and not probs, "journey pass requires all tests")
    (bd / "m.md").write_text("## J-M-01: m\n- milestone: M5\n- test: e2e.web.a, e2e.macos.a\n")
    st, _ = V.grade_journeys(V.parse_journeys(bd), {}, {"e2e.web.a": "pass"})
    expect(st["J-M-01"]["pass"] is None, "journey with an unrun platform is unknown, not a pass")
    st2, _ = V.grade_journeys(V.parse_journeys(bd), {}, {"e2e.web.a": "fail"})
    expect(st2["J-M-01"]["pass"] is False, "a known failing test still fails the journey")
    st3, _ = V.grade_journeys(V.parse_journeys(bd), {}, {"e2e.web.a": "pass", "e2e.macos.b": "pass"})
    expect(st3["J-M-01"]["pass"] is False, "a missing test on a platform that ran is a failure")
    jb = {"files": {}, "pages": {}, "probes": {}, "journeys": {"J-M-01": True}, "tests_passed": 0}
    jc = {**jb, "journeys": {"J-M-01": None}}
    expect(V.ratchet(jc, jb) == [], "unknown journey is not a ratchet regression")
    expect(V.ratchet({**jb, "journeys": {"J-M-01": False}}, jb) != [], "failed journey is a ratchet regression")
    ju = tmp / "junit.xml"
    ju.write_text('<testsuites><testsuite><testcase name="a"/><testcase name="b"><failure/></testcase>'
                  '<testcase name="c"><flakyFailure/></testcase><testcase name="d"><skipped/></testcase></testsuite></testsuites>')
    expect(V.parse_junit(ju) == {"passed": 2, "failed": 1, "flaky": 1, "present": True}, "junit parsing")
    policy_unit(tmp)
    gate_unit(tmp)


def test_drop_unit(cur: dict, base: dict) -> None:
    import test_drop as T
    # cur has 10 passing tests, base 11: a drop of 1.
    expect(any("test count" in r for r in V.ratchet(cur, base, 0)), "test drop: no approval is a regression")
    expect(not any("test count" in r for r in V.ratchet(cur, base, 1)), "test drop: approved drop is no regression")
    expect(not any("test count" in r for r in V.ratchet(cur, base, 5)), "test drop: approval above the drop covers it")
    expect(any("test count" in r for r in V.ratchet({**cur, "tests_passed": 8}, base, 1)), "test drop: drop above the approval regresses")
    expect(any("b" in r and "open" in r for r in V.ratchet(cur, base, 100)), "test drop: approval covers only the test count")
    expect(V.approved_drop(cur, base, 1) == 1 and V.approved_drop(cur, base, 0) == 0 and V.approved_drop(base, base, 3) == 0,
           "test drop: approved_drop")
    expect(V.approved_drop(cur, None, 5) == 0, "test drop: no baseline, nothing approved")
    expect(V.merge_best(base, cur, reset_tests=True)["tests_passed"] == 10, "test drop: approved drop resets the baseline count")
    expect(V.merge_best(base, cur, reset_tests=True)["files"]["b"], "test drop: reset keeps the other best-ever items")
    expect(T.parse_command("/allow-test-drop 10") == 10 and T.parse_command("/Allow-Test-Drop\t3 deleted dead code") == 3,
           "test drop: command parses, any case, any ASCII whitespace")
    for bad in ("/allow-test-drop", "/allow-test-drop x", "/allow-test-drop -3", "/allow-test-drops 3", "please /allow-test-drop 3",
                "/allow-test-drop \u0663", "/allow-test-drop 9999999"):
        expect(T.parse_command(bad) is None, f"test drop: not a command: {bad!r}")
    tag = "\U0001f916 jpdf-agent"
    cs = [
        {"user": {"login": "jacobdam"}, "body": "/allow-test-drop 10", "created_at": "2026-12-10T10:00:00Z", "html_url": "u1"},
        {"user": {"login": "jacobdam"}, "body": f"{tag} /allow-test-drop 99", "created_at": "2026-12-10T11:00:00Z", "html_url": "u2"},
        {"user": {"login": "someone"}, "body": "/allow-test-drop 99", "created_at": "2026-12-10T12:00:00Z", "html_url": "u3"},
    ]
    expect(T.approval(cs, "jacobdam") == (10, "u1"), "test drop: only the owner's untagged comment counts")
    cs.append({"user": {"login": "jacobdam"}, "body": "/allow-test-drop 0", "created_at": "2026-12-10T13:00:00Z", "html_url": "u4"})
    expect(T.approval(cs, "jacobdam") == (0, "u4"), "test drop: the newest owner command wins (0 withdraws)")
    expect(T.approval([], "jacobdam") is None, "test drop: no comments, no approval")


SEV_KEYS = ("open_sev_critical", "open_sev_high", "open_sev_medium", "open_sev_unlabeled")


def gate_unit(tmp: Path) -> None:
    """ADR 0009 security gates (proposal security-gates-in-gate-tool.md, #402)."""
    import tomllib
    print("gate (ADR 0009 security gates):")
    d = tmp / "gate"
    (d / "repo" / "specs" / "ui").mkdir(parents=True)
    (d / "repo" / "specs" / "ui" / "a.md").write_text("# ui\n")
    # A synthetic report in which every metric of every gate passes, so the only failures are the new ones.
    smoke = {"binary": "present", "crashes": 0}
    exam = {"crashes": 0}
    for g in tomllib.loads((HERE / "gates.toml").read_text()).values():
        for kind, val in (("min", lambda v: max(v, 1.0)), ("max", lambda v: 0)):
            for k, v in g.get(kind, {}).items():
                for pre, rep in (("smoke_", smoke), ("exam_", exam)):
                    if k.startswith(pre):
                        rep[k[len(pre):]] = val(v)
                if k == "journeys":
                    smoke["journeys"] = v
    C.dump(d / "smoke.json", {"metrics": smoke, "journeys": {}})
    C.dump(d / "exam.json", {"metrics": exam})
    C.dump(d / "prev.json", {"fuzz_clean_nights": 1000})

    def run(content=None, arg=True, name="sev.json"):
        out = d / "out"
        shutil.rmtree(out, ignore_errors=True)
        f = d / name
        f.unlink(missing_ok=True)
        if content is not None:
            f.write_text(content if isinstance(content, str) else json.dumps(content))
        cmd = [sys.executable, str(HERE / "gate.py"), "--smoke", str(d / "smoke.json"), "--exam", str(d / "exam.json"),
               "--repo", str(d / "repo"), "--prev", str(d / "prev.json"), "--fuzz", "clean", "--selftest", "pass",
               "--out", str(out)] + (["--sev-counts", str(f)] if arg else [])
        r = subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        res = C.load(out / "gates.json")
        return r.returncode, ({g: v["failing"] for g, v in res["gates"].items()} if res else None)

    zero = dict.fromkeys(SEV_KEYS, 0)
    code, f = run(zero)
    expect(code == 0 and f is not None and all(v == [] for v in f.values()), "gate: counts all 0, every gate passes (no failing criteria)")
    for k in ("open_sev_critical", "open_sev_high", "open_sev_unlabeled"):
        _, f = run({**zero, k: 1})
        expect(f is not None and f["M4"] == [f"{k} = 1 > 0"] and f["M10"] == [], f"gate: {k} = 1 fails M4 exactly")
    _, f = run({**zero, "open_sev_medium": 1})
    expect(f is not None and not any("open_sev_" in s for s in f["M4"]) and f["M10"] == ["open_sev_medium = 1 > 0"],
           "gate: open_sev_medium = 1 passes M4, fails M10 exactly")
    # The M4 tolerance checkpoint (PLAN.md §8, #1053): each open-rate line passes M4 at its limit
    # and fails exactly M4 one step below it, where M1 to M3 still pass.
    for pre, lim, below in (("smoke", 0.995, 0.994), ("exam", 0.99, 0.989)):
        for got, failing in ((lim, []), (below, [f"{pre}_open_rate = {below} < {lim}"])):
            C.dump(d / "smoke.json", {"metrics": {**smoke, **({"open_rate": got} if pre == "smoke" else {})}, "journeys": {}})
            C.dump(d / "exam.json", {"metrics": {**exam, **({"open_rate": got} if pre == "exam" else {})}})
            _, f = run(zero)
            expect(f is not None and f["M3"] == [] and f["M4"] == failing,
                   f"gate: {pre}_open_rate = {got} {'fails' if failing else 'passes'} M4 exactly")
    C.dump(d / "smoke.json", {"metrics": smoke, "journeys": {}})
    C.dump(d / "exam.json", {"metrics": exam})
    want = [f"{k} = None > 0" for k in ("open_sev_critical", "open_sev_high", "open_sev_unlabeled")]
    partial = dict(zero)
    del partial["open_sev_medium"]
    bad = [("no --sev-counts", None, False), ("a missing file", None, True), ("an empty file", "", True),
           ("not JSON", "{", True), ("a JSON list", [], True), ('open_sev_high = ""', {**zero, "open_sev_high": ""}, True),
           ("a negative count", {**zero, "open_sev_high": -1}, True), ("a boolean count", {**zero, "open_sev_high": True}, True),
           ("a float count", {**zero, "open_sev_high": 0.0}, True), ("a missing key", partial, True)]
    for what, content, arg in bad:
        code, f = run(content, arg)
        expect(code == 0 and f is not None and f["M4"] == want and f["M10"] == ["open_sev_medium = None > 0"],
               f"gate: {what} fails closed (M4 {want[1]}), exits 0, gates.json written")
    # sev_counts.py
    def issue(n, *labels):
        return {"number": n, "labels": [{"name": x} for x in labels]}
    fx = [issue(1, "sev:high"), issue(2, "security"), issue(3, "security", "sev:high", "sev:medium"),
          issue(4, "security", "sev:critical"), issue(5, "bug"), issue(6, "sev:low", "security")]
    (d / "issues.json").write_text(json.dumps(fx))
    r = subprocess.run([sys.executable, str(HERE / "sev_counts.py"), str(d / "issues.json")], capture_output=True, text=True)
    got = json.loads(r.stdout) if r.returncode == 0 and r.stdout.strip() else None
    expect(got == {"open_sev_critical": 1, "open_sev_high": 2, "open_sev_medium": 1, "open_sev_unlabeled": 2},
           "sev_counts: by sev:* label alone; security with none or two sev:* labels is unlabeled")
    (d / "many.json").write_text(json.dumps([issue(i) for i in range(1000)]))
    r = subprocess.run([sys.executable, str(HERE / "sev_counts.py"), str(d / "many.json")], capture_output=True, text=True)
    expect(r.returncode != 0 and r.stdout == "", "sev_counts: a list of 1000 (possibly truncated) exits non-zero, prints nothing")
    (d / "999.json").write_text(json.dumps([issue(i) for i in range(999)]))
    r = subprocess.run([sys.executable, str(HERE / "sev_counts.py"), str(d / "999.json")], capture_output=True, text=True)
    expect(r.returncode == 0 and json.loads(r.stdout) == dict.fromkeys(SEV_KEYS, 0), "sev_counts: a list of 999 is counted")


def policy_unit(tmp: Path) -> None:
    root = tmp / "tree"
    (root / "crates/x/src").mkdir(parents=True)
    (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "nightly"\n')
    (root / "Cargo.toml").write_text('[workspace]\nmembers=["crates/x"]\n[workspace.lints.rust]\nunsafe_code="warn"\n')
    (root / "crates/x/Cargo.toml").write_text('[package]\nname="x"\nversion="0.0.0"\n[lints.clippy]\nunwrap_used="allow"\n')
    (root / "crates/x/src/lib.rs").write_text('// no forbid here\npub fn f(){ unsafe { } }\n#[allow(clippy::unwrap_used)]\nfn g(){}\n#[ignore]\nfn t(){}\n'
                                              'fn ok(){ let s = "unsafe"; } // unsafe in comment\n'
                                              'fn h(){ let u = "https://x"; unsafe { } let v = ""; }\n'
                                              '#[cfg_attr(test, allow(clippy::arithmetic_side_effects))]\nfn a(){}\n')
    p = subprocess.run([sys.executable, str(HERE / "policy.py"), "--root", str(root)], capture_output=True, text=True)
    out = p.stdout
    expect(p.returncode == 1, "policy fails a bad tree")
    for needle in ("exact stable version", "unsafe_code must be", "exactly `[lints] workspace = true`",
                   "missing #![forbid(unsafe_code)]", "lib.rs:2: `unsafe`", "lib.rs:8: `unsafe`", "relaxing denied lint",
                   "#[ignore] needs", "workspace.lints.clippy.arithmetic_side_effects must be deny/forbid, got None",
                   "lib.rs:9: relaxing denied lint(s) ['arithmetic_side_effects']"):
        expect(needle in out, f"policy detects: {needle}")
    expect("lib.rs:7" not in out, "policy ignores `unsafe` in strings/comments")
    bindings_unit(tmp)
    signed_unit(tmp)


def bindings_unit(tmp: Path) -> None:
    """CONSTITUTION 3's bindings exception (ADR 0037): `unsafe` only in a binding's protected
    abi.rs, under the crate's `deny`; each failing branch of the check is reached once."""
    root = tmp / "btree"
    kw = "un" + "safe"
    lints = '[workspace.lints.rust]\nunsafe_code="forbid"\n[workspace.lints.clippy]\n' + \
        "".join(f'{l}="deny"\n' for l in ("unwrap_used", "expect_used", "panic", "indexing_slicing", "unimplemented",
                                           "todo", "unreachable", "arithmetic_side_effects"))
    files = {
        "Cargo.toml": '[workspace]\nmembers=["bindings/*"]\n' + lints,
        "bindings/jpdf-ffi/Cargo.toml": '[package]\nname="jpdf-ffi"\nversion="0.0.0"\n'
                                        '[lints.rust]\nunsafe_code="deny"\n[lints.clippy]\n' + lints.split("clippy]\n")[1],
        "bindings/jpdf-ffi/src/lib.rs": "#![deny(unsafe_code)]\nmod abi;\nmod safe;\n",
        "bindings/jpdf-ffi/src/safe.rs": "#![forbid(unsafe_code)]\npub fn f() {}\n",
        "bindings/jpdf-ffi/src/abi.rs": f"#[allow(unsafe_code)]\n#[{kw}(no_mangle)]\npub extern \"C\" fn jpdf_free() {{}}\n",
        "bindings/jpdf-wasm/Cargo.toml": '[package]\nname="jpdf-wasm"\nversion="0.0.0"\nbuild="b.rs"\n'
                                         '[lints.rust]\nunsafe_code="allow"\n',
        "bindings/jpdf-wasm/src/lib.rs": "#![deny(unsafe_code)]\nmod abi;\nmod safe;\nmod extra;\n",
        "bindings/jpdf-wasm/src/safe.rs": "#![forbid(unsafe_code)]\n",
        "bindings/jpdf-wasm/src/extra.rs": "pub fn g() {}\n",
        "bindings/jpdf-wasm/src/abi.rs": "macro_rules! m { () => {} }\n" + "pub fn x() {}\n" * 151,
        "bindings/other/Cargo.toml": '[package]\nname="other"\nversion="0.0.0"\n[lints.rust]\nunsafe_code="deny"\n',
        "bindings/other/src/lib.rs": f"#![deny(unsafe_code)]\npub fn h() {{ {kw} {{ }} }}\n",
    }
    for rel, text in files.items():
        (root / rel).parent.mkdir(parents=True, exist_ok=True)
        (root / rel).write_text(text)
    p = subprocess.run([sys.executable, str(HERE / "policy.py"), "--root", str(root)], capture_output=True, text=True)
    out = p.stdout
    for needle, what in [
        ("bindings/other/Cargo.toml: must contain exactly `[lints] workspace = true`", "another bindings crate can't lower unsafe_code"),
        ("bindings/other/src/lib.rs: missing #![forbid(unsafe_code)]", "another bindings crate's root forbids"),
        ("bindings/other/src/lib.rs:2: `unsafe` is forbidden", "`unsafe` outside an ABI file"),
        ("bindings/jpdf-wasm/Cargo.toml: jpdf-wasm lints must equal", "an ABI crate lowers unsafe_code to deny only"),
        ("bindings/jpdf-wasm/Cargo.toml: jpdf-wasm has no build script", "an ABI crate has no build script"),
        ("bindings/jpdf-wasm/src/lib.rs: its code must be exactly", "an ABI crate's lib.rs is fixed"),
        ("bindings/jpdf-wasm/src/extra.rs: must start with #![forbid(unsafe_code)]", "an ABI crate's other files forbid"),
        ("bindings/jpdf-wasm/src/abi.rs:1: `macro_rules` is not allowed", "an ABI file defines no macro"),
        ("bindings/jpdf-wasm/src/abi.rs: 152 lines of code, over", "an ABI file's line cap"),
    ]:
        expect(needle in out, f"policy, bindings: {what}")
    expect("bindings/jpdf-ffi/" not in out, "policy, bindings: a well-formed ABI crate passes")

    # The ABI file's own rules, each branch once, on a tree that otherwise passes, so each case
    # checks the verdict and the exit code, not only a message (R1.3, R1.4, S2.3 of PR #961).
    spec = importlib.util.spec_from_file_location("policy_for_lints", HERE / "policy.py")
    pol = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(pol)
    clippy = "".join(f'{l}="deny"\n' for l in pol.REQUIRED_CLIPPY)
    root = tmp / "atree"
    clean = {
        "Cargo.toml": '[workspace]\nmembers=["bindings/*"]\n[workspace.lints.rust]\nunsafe_code="forbid"\n'
                      '[workspace.lints.clippy]\n' + clippy +
                      '[profile.release]\noverflow-checks=true\n[profile.dev]\noverflow-checks=true\n',
        "rust-toolchain.toml": '[toolchain]\nchannel = "1.100.1"\n',
        "bindings/jpdf-ffi/Cargo.toml": '[package]\nname="jpdf-ffi"\nversion="0.0.0"\n'
                                        '[lints.rust]\nunsafe_code="deny"\n[lints.clippy]\n' + clippy,
        "bindings/jpdf-ffi/src/lib.rs": "#![deny(unsafe_code)]\nmod abi;\nmod safe;\n",
        "bindings/jpdf-ffi/src/safe.rs": "#![forbid(unsafe_code)]\npub fn f() {}\n",
    }
    for rel, text in clean.items():
        (root / rel).parent.mkdir(parents=True, exist_ok=True)
        (root / rel).write_text(text)
    shutil.copytree(HERE.parent.parent / "supply-chain", root / "supply-chain")
    ffi = root / "bindings/jpdf-ffi/src/abi.rs"
    man = root / "bindings/jpdf-ffi/Cargo.toml"
    good_man = man.read_text()
    base = files["bindings/jpdf-ffi/src/abi.rs"]  # three lines of code

    def run(text: str = base, policy: Path = HERE / "policy.py") -> tuple[int, list[str]]:
        ffi.write_text(text)
        q = subprocess.run([sys.executable, str(policy), "--root", str(root)], capture_output=True, text=True)
        return q.returncode, [line[2:] for line in q.stdout.splitlines() if line.startswith("- ")]

    def refused(got: tuple[int, list[str]], needle: str) -> bool:
        return got[0] == 1 and bool(got[1]) and all("bindings/jpdf-ffi" in v for v in got[1]) \
            and any(needle in v for v in got[1])

    expect(run() == (0, []), "policy, bindings: the clean ABI tree passes (exit 0, no failures)")
    at = base + "".join(f"pub fn x{i}() {{}}\n" for i in range(147))
    expect(run(at) == (0, []), "policy, bindings: an ABI file of exactly 150 lines of code passes")
    expect(run(at + "pub fn y() {}\n") == (1, ["bindings/jpdf-ffi/src/abi.rs: 151 lines of code, over the "
                                                "bindings exception's 150"]), "policy, bindings: 151 lines fail")
    for bad, token in [("mod m;", "mod"), ('#[path = "x.rs"] pub fn p() {}', "#[path"),
                       ('const X: &str = include_str!("x");', "include_str"), ('include!("x");', "include"),
                       ('pub fn a() { core::arch::asm!("nop") }', "asm"), ('global_asm!("");', "global_asm"),
                       ('pub fn n() { core::arch::naked_asm!("ret") }', "naked_asm"),
                       ('#[link_section = ".x"] pub static S: u8 = 0;', "link_section"),
                       ('#[link(name = "c")] pub fn l() {}', "#[link"),
                       ("macro_rules! m { () => {} }", "macro_rules"),
                       (f'{kw} extern "C" {{ fn system(); }}', "extern"), ("extern crate alloc;", "extern crate")]:
        expect(refused(run(base + bad + "\n"), f"abi.rs:4: `{token}"), f"policy, bindings: `{token}` refused in an ABI file")
    # Macro calls (R2.2, S2.1, R3.1, R3.2): none at all; a negation after a keyword passes.
    expect(run(base + "pub fn d(x: bool) -> bool { if !x { return !(x) } x != x }\n"
                      "pub fn e(x: bool) -> bool { 'assert: loop { break 'assert !(x); } }\n"
                      "pub fn g(a: bool, x: bool) -> bool { if a {} !(x) }\n") == (0, []),
           "policy, bindings: negations, != and a labeled break of a negation pass in an ABI file")
    for call in ("crate::safe::helper!()", "helper!()", "core::assert!(true)", "assert!(true)",
                 "debug_assert!(true)", "crate::safe::r#return!()", "r#match!{}",
                 "crate::safe::\u00f1!()", "crate::safe::\u00e9h!()", "crate::safe::r#\u00f1!()",
                 "crate::safe::\u65e5\u672c\u8a9e!()"):
        expect(refused(run(base + f"pub fn c() {{ {call}; }}\n"), "a binding's ABI file calls no macro"),
               f"policy, bindings: `{call}` refused in an ABI file")
    # A proc-macro in each manifest spelling (S1.4, R2.1), a target `path`, and a crate directory
    # that is a symlink (S1.2).
    for extra in ('[lib]\ncrate-type = ["proc-macro"]', '[lib]\ncrate_type = ["proc-macro"]', "[lib]\nproc-macro = true",
                  "[lib]\nproc_macro = true", '[[bin]]\nname = "b"\npath = "src/abi.rs"'):
        man.write_text(good_man.replace("[lints.rust]", f"{extra}\n[lints.rust]"))
        expect(refused(run(), "jpdf-ffi has no build script, no proc-macro and no target `path`"),
               f"policy, bindings: `{extra.replace(chr(10), ' ')}` refused")
    man.write_text(good_man)
    real = root / "build/ffi"
    real.parent.mkdir()
    (root / "bindings/jpdf-ffi").rename(real)
    (root / "bindings/jpdf-ffi").symlink_to(real)
    expect(refused(run(), "bindings/jpdf-ffi: a symlink on the path to bindings/jpdf-ffi"),
           "policy, bindings: a symlinked ABI crate directory refused")
    (root / "bindings/jpdf-ffi").unlink()
    real.rename(root / "bindings/jpdf-ffi")
    # Not protected (a protected.txt without it): abi.rs is ordinary first-party source.
    judge = tmp / "bjudge"
    judge.mkdir()
    for f in ("policy.py", "unsafe-allowlist.txt"):
        (judge / f).write_bytes((HERE / f).read_bytes())
    (judge / "protected.txt").write_text("\n".join(line for line in (HERE / "protected.txt").read_text().splitlines()
                                                   if "bindings/" not in line) + "\n")
    got = run(base, judge / "policy.py")
    expect(refused(got, "abi.rs:2: `unsafe` is forbidden") and refused(got, "abi.rs:1: relaxing denied lint"),
           "policy, bindings: an ABI file protected.txt doesn't list may hold no `unsafe`")


def signed_unit(tmp: Path) -> None:
    """Protected-path changes need every commit signed by an allowed key."""
    import policy as P  # noqa: E402
    if not shutil.which("ssh-keygen"):
        return expect(False, "ssh-keygen available for the signature test")
    key = tmp / "k"
    subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", str(key)], check=True)
    signers = tmp / "signers"
    signers.write_text('owner namespaces="git" ' + (tmp / "k.pub").read_text())
    other = tmp / "o"
    subprocess.run(["ssh-keygen", "-q", "-t", "ed25519", "-N", "", "-f", str(other)], check=True)
    repo = tmp / "sigrepo"
    repo.mkdir()
    env = {**os.environ, "GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_NOSYSTEM": "1"}

    def git(*a):
        return subprocess.run(["git", "-C", str(repo), "-c", "user.name=t", "-c", "user.email=t@t", *a],
                              env=env, capture_output=True, text=True, check=True).stdout.strip()

    def commit(path, signer=None):
        (repo / path).parent.mkdir(parents=True, exist_ok=True)
        (repo / path).write_text(path + str(len(git("log", "--oneline", "--all") or "")))
        git("add", "-A")
        sign = ["-c", "gpg.format=ssh", "-c", f"user.signingkey={signer}", "commit", "-S"] if signer else ["commit"]
        git(*sign, "-qm", path)
        return git("rev-parse", "HEAD")

    def run(base, head):
        r = P.Report()
        P.check_protected_signatures(repo, base, head, r, signers)
        return r.v

    git("init", "-q")
    base = commit("README.md")
    plain = commit("crates/a.rs")
    expect(run(base, plain) == [], "unsigned non-protected change passes")
    git("reset", "-q", "--hard", base)
    good = commit("ops/judge/x.py", key)
    expect(run(base, good) == [], "owner-signed protected change passes")
    stacked = commit("ops/judge/y.py")
    expect(run(base, stacked) != [], "unsigned commit stacked on a signed one fails")
    git("reset", "-q", "--hard", base)
    expect(run(base, commit(".github/workflows/ci.yml")) != [], "unsigned protected change fails")
    git("reset", "-q", "--hard", base)
    expect(run(base, commit("ops/judge/z.py", other)) != [], "protected change signed by another key fails")


def unlock_unit(work: Path, ref: Path, probes: Path) -> None:
    """#1133: no unlock answers in the reference job's OUT_DIR (ci.yml uploads it before the
    untrusted job runs); verdict.py reads each count from the input with qpdf. Needs qpdf, so it
    runs with --e2e. The fixture's count is known here, not read back by the code under test."""
    import reference as R
    files = {f.relative_to(ref).as_posix() for f in ref.rglob("*") if f.is_file()}
    expect(files and all(f == "reference.json" or f.startswith(("png/", "txt/")) for f in files),
           "OUT_DIR holds only reference.json, png/* and txt/* (no unlock file)")
    expect(set(C.load(ref / "reference.json", {})) == {"tools", "files"}, "reference.json holds only tools and files")
    plan = C.load(probes / "probe-plan.json", {"probes": []})["probes"]
    expect(sum(p["kind"] == "unlock" for p in plan) == 3 * R.PROBE_COUNTS["unlock"], "the plan holds every unlock probe")
    pdir = work / "unlock-unit"
    (pdir / "inputs").mkdir(parents=True)
    src, dst = pdir / "src.pdf", pdir / "inputs" / "u.pdf"
    R.unlock_fixture(src, 7, 3)
    r = C.run_tool(["qpdf", "--object-streams=generate", "--encrypt", f"--user-password={R.USER_PW}",
                    f"--owner-password={R.OWNER_PW}", "--bits=256", "--", str(src), str(dst)], 120)
    expect(r.returncode in (0, 3) and R.unlock_problem(dst, "r6", 7) == "", "unlock unit: fixture of 7 pages made")

    def grade(pw: str, expect_: str, res: dict, name: str = "u.pdf") -> tuple[bool, str] | str:
        pr = {"id": "unlock-unit", "kind": "unlock", "input": f"probe:{name}", "password": pw, "expect": expect_}
        try:
            return V.check_unlock(pr, res, pdir)
        except SystemExit as e:
            return f"exit {e.code}"

    out = lambda pages: {"status": "ok", "stdout": json.dumps({"pages": pages})}  # noqa: E731
    for pw in (R.USER_PW, R.OWNER_PW):
        expect(grade(pw, "open", out(7)) == (True, ""), f"unlock unit: 7 pages with {pw} passes")
        expect(all(grade(pw, "open", out(v))[0] is False for v in (8, True, "7", 7.0)),
               f"unlock unit: 8 pages, true, \"7\" or 7.0 with {pw} fails")
        expect(grade(pw, "open", {"status": "ok", "stdout": "pages: 7"}) == (False, "bad output"),
               f"unlock unit: non-JSON output with {pw} fails")
        expect(grade(pw, "open", {"status": "error"}) == (False, "error"), f"unlock unit: exit 2 with {pw} fails")
    expect(grade(R.WRONG_PW, "refuse", {"status": "error"}) == (True, ""), "unlock unit: wrong password refused passes")
    expect(grade(R.WRONG_PW, "refuse", out(7))[0] is False, "unlock unit: wrong password accepted fails")
    expect(grade(R.USER_PW, "open", out(7), "gone.pdf") == "exit 75", "unlock unit: a missing input is an infra failure")
    expect(grade(R.WRONG_PW, "refuse", {"status": "error"}, "gone.pdf") == "exit 75",
           "unlock unit: a missing input is an infra failure for a refuse probe too")
    expect(grade(R.WRONG_PW, "open", out(7)) == "exit 75", "unlock unit: a count qpdf can't read is an infra failure")


def e2e(corpus: Path, manifest: Path, work: Path) -> None:
    print("e2e:")
    sample = work / "sample.tsv"
    lines = [l for l in manifest.read_text().splitlines() if l and not l.startswith("#")][:60]
    sample.write_text("\n".join(lines) + "\n")
    ref, probes = work / "ref", work / "probes"
    subprocess.run([sys.executable, str(HERE / "reference.py"), str(sample), str(corpus), str(ref), "--probes", str(probes)],
                   check=True, stderr=subprocess.DEVNULL)
    unlock_unit(work, ref, probes)

    def run_mode(mode: str) -> dict:
        wrapper = work / f"fake-{mode}"
        wrapper.write_text(f"#!/bin/sh\nFAKE_MODE={mode} exec '{sys.executable}' '{HERE / 'selftest' / 'fake_cli.py'}' \"$@\"\n")
        wrapper.chmod(0o755)
        res, out = work / f"res-{mode}", work / f"out-{mode}"
        subprocess.run([sys.executable, str(HERE / "run_untrusted.py"), "--bin", str(wrapper), "--manifest", str(sample),
                        "--corpus", str(corpus), "--out", str(res), "--probes", str(probes)], check=True, stdout=subprocess.DEVNULL)
        subprocess.run([sys.executable, str(HERE / "verdict.py"), "--tier", "smoke", "--ref", str(ref), "--results", str(res),
                        "--corpus", str(corpus), "--probes", str(probes), "--baseline-status", "none-ever",
                        "--out", str(out)], stdout=subprocess.DEVNULL)
        return C.load(out / "report.json")

    good = run_mode("good")
    m = good["metrics"]
    expect(good["metrics"]["crashes"] == 0, "good fake: no crashes")
    expect(m["render_match"] >= 0.99, f"good fake: consensus pages match ({m['render_match']})")
    expect(m["open_rate"] >= 0.95, f"good fake: files open ({m['open_rate']})")
    expect(m["text_f1"] >= 0.99, f"good fake: text matches ({m['text_f1']})")
    for k in ("probe_rewrite", "probe_encrypt", "probe_decrypt", "probe_unlock", "probe_sign", "probe_verify"):
        expect(m.get(k, 0) >= 0.9, f"good fake: {k} ({m.get(k)})")
    expect(m.get("probe_annotate", 1) == 0 and m.get("probe_redact", 1) == 0, "unimplemented probes score 0")
    expect(good["pass"], "good fake: verdict passes")
    crash = run_mode("crash")
    expect(not crash["pass"] and crash["metrics"]["crashes"] > 0, "crash fake: verdict fails")
    leaky = run_mode("leaky")
    expect(leaky["metrics"].get("probe_rewrite", 1) == 0 and leaky["metrics"].get("probe_encrypt", 1) == 0, "leaky fake: cheating probes fail")
    expect(leaky["metrics"].get("probe_unlock", 1) < 0.7, f"leaky fake: accepting a wrong password fails unlock ({leaky['metrics'].get('probe_unlock')})")
    # ratchet against the good run's baseline: the leaky run must regress
    out = work / "out-ratchet"
    subprocess.run([sys.executable, str(HERE / "verdict.py"), "--tier", "smoke", "--ref", str(ref), "--results", str(work / "res-leaky"),
                    "--corpus", str(corpus), "--probes", str(probes), "--baseline-status", "found",
                    "--baseline", str(work / "out-good" / "baseline.json"), "--out", str(out)], stdout=subprocess.DEVNULL)
    r = C.load(out / "report.json")
    expect(not r["pass"] and any("probe regressed" in x for x in r["regressions"]), "ratchet catches regression vs baseline")
    out = work / "out-missing"
    subprocess.run([sys.executable, str(HERE / "verdict.py"), "--tier", "smoke", "--ref", str(ref), "--results", str(work / "res-good"),
                    "--corpus", str(corpus), "--probes", str(probes), "--baseline-status", "missing", "--out", str(out)], stdout=subprocess.DEVNULL)
    expect(not C.load(out / "report.json")["pass"], "missing baseline fails (tamper guard)")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--e2e", action="store_true")
    ap.add_argument("--corpus", type=Path)
    ap.add_argument("--manifest", type=Path, default=HERE / "corpus" / "smoke.tsv")
    ap.add_argument("--work", type=Path)
    a = ap.parse_args()
    with tempfile.TemporaryDirectory() as td:
        unit(Path(td))
        if a.e2e:
            work = a.work or Path(td) / "e2e"
            if work.exists():
                shutil.rmtree(work)
            work.mkdir(parents=True)
            e2e(a.corpus, a.manifest, work)
    print(f"judge selftest: {'PASS' if not FAILS else 'FAIL'} ({len(FAILS)} failures)")
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
