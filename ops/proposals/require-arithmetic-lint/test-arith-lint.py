#!/usr/bin/env python3
"""Tests for ops/proposals/require-arithmetic-lint.md (#547): the judge requires
clippy::arithmetic_side_effects at deny or forbid, and reports a local relaxation of it.

usage: test-arith-lint.py [PATH]   (or cargo xtask protected-tests, once moved there)

PATH is the policy under test (default: the live ops/judge/policy.py), as the protected-test
runner passes its target (P5). Each case copies it into a scratch judge directory next to a copy
of ops/judge/lib and ops/judge/protected.txt, builds a fixture tree and runs `policy.py --root
<tree>` under this interpreter (Python 3.11+, for policy.py's tomllib). A case passes only on
exit 0 (a clean tree) or on exit 1 with the expected message, so a crashed run passes nothing.
Against main's policy.py the ten "reported" cases fail; against main's policy.py with
policy.diff applied, or ops/proposals/allocator-exception/policy.py, every case passes.
Exit 0 = all pass.
"""
from __future__ import annotations

import os
import sys

# Run by the protected-test runner, `env python3` may be macOS's 3.9: rerun once under the
# interpreter its `python=` tool names (JPDF_TOOL_PYTHON), as test-strip.py does.
_PY = os.environ.get("JPDF_TOOL_PYTHON")
if _PY and os.environ.get("JPDF_TEST_REEXEC") != _PY:
    os.environ["JPDF_TEST_REEXEC"] = _PY
    os.execv(_PY, [_PY, "-I", os.path.abspath(__file__), *sys.argv[1:]])

import argparse
import shutil
import subprocess
import tempfile
from pathlib import Path

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[2]
LINT = "arithmetic_side_effects"
OTHER = ["unwrap_used", "expect_used", "panic", "indexing_slicing", "unimplemented", "todo", "unreachable",
         "dbg_macro", "exit", "mem_forget", "cast_possible_truncation", "cast_sign_loss", "cast_possible_wrap"]
WS_MSG = f"workspace.lints.clippy.{LINT} must be deny/forbid"
LOCAL_MSG = f"relaxing denied lint(s) ['{LINT}']"
FAILS: list[str] = []


def workspace(line: str | None) -> str:
    lints = "".join(f'{n} = "deny"\n' for n in OTHER)
    if line is not None:
        lints += line + "\n"
    return ('[workspace]\nmembers = ["crates/x"]\n\n[workspace.lints.rust]\nunsafe_code = "forbid"\n\n'
            f'[workspace.lints.clippy]\n{lints}\n'
            '[profile.release]\noverflow-checks = true\n\n[profile.dev]\noverflow-checks = true\n')


def run(policy: Path, ws: str, lib: str) -> tuple[int, str]:
    with tempfile.TemporaryDirectory() as td:
        t = Path(td)
        judge = t / "judge"
        judge.mkdir()
        shutil.copy(policy, judge / "policy.py")
        shutil.copytree(REPO / "ops/judge/lib", judge / "lib")
        protected = policy.parent / "protected.txt"
        shutil.copy(protected if protected.exists() else REPO / "ops/judge/protected.txt", judge / "protected.txt")
        root = t / "tree"
        (root / "crates/x/src").mkdir(parents=True)
        (root / "supply-chain").mkdir()
        (root / "supply-chain/config.toml").write_text("")
        (root / "rust-toolchain.toml").write_text('[toolchain]\nchannel = "1.91.1"\n')
        (root / "Cargo.toml").write_text(ws)
        (root / "crates/x/Cargo.toml").write_text('[package]\nname = "x"\nversion = "0.0.0"\n\n[lints]\nworkspace = true\n')
        (root / "crates/x/src/lib.rs").write_text("#![forbid(unsafe_code)]\n" + lib)
        p = subprocess.run([sys.executable, "-I", str(judge / "policy.py"), "--root", str(root)],
                           capture_output=True, text=True)
        return p.returncode, p.stdout + p.stderr


def case(policy: Path, name: str, ws: str, lib: str, want: str | None) -> None:
    # A clean fixture exits 0; a reported one exits 1 with the message. Any other exit (an
    # interpreter without tomllib, a crash) fails the case, so no case passes on a broken run.
    code, out = run(policy, ws, lib)
    ok = (code == 1 and want in out) if want else code == 0
    print(f"  {'ok  ' if ok else 'FAIL'} {name}")
    if not ok:
        FAILS.append(f"{name}: wanted {want or 'no lint finding'}, got:\n{out}")


def main() -> None:
    if sys.version_info < (3, 11):
        sys.exit("test-arith-lint: needs Python 3.11+ (policy.py imports tomllib)")
    ap = argparse.ArgumentParser()
    ap.add_argument("policy", type=Path, nargs="?", default=REPO / "ops/judge/policy.py")
    policy = ap.parse_args().policy.resolve()
    deny = workspace(f'{LINT} = "deny"')
    fn = "pub fn f(a: u8) -> u8 { a.wrapping_add(1) }\n"
    print(f"test-arith-lint: {policy}")
    # The workspace level (Cargo.toml).
    case(policy, "workspace deny passes (control)", deny, fn, None)
    case(policy, "workspace forbid passes (near miss)", workspace(f'{LINT} = "forbid"'), fn, None)
    case(policy, "workspace table form at deny passes (near miss)",
         workspace(f'{LINT} = {{ level = "deny", priority = 1 }}'), fn, None)
    case(policy, "workspace allow is reported", workspace(f'{LINT} = "allow"'), fn, f"{WS_MSG}, got 'allow'")
    case(policy, "workspace warn is reported", workspace(f'{LINT} = "warn"'), fn, f"{WS_MSG}, got 'warn'")
    case(policy, "workspace table form at allow is reported",
         workspace(f'{LINT} = {{ level = "allow", priority = 1 }}'), fn, f"{WS_MSG}, got 'allow'")
    case(policy, "workspace line removed is reported", workspace(None), fn, f"{WS_MSG}, got None")
    # A local relaxation (a .rs attribute).
    for attr in (f"#[allow(clippy::{LINT})]", f"#![allow(clippy::{LINT})]", f"#[expect(clippy::{LINT})]",
                 f"#[warn(clippy::{LINT})]", f"#[cfg_attr(test, allow(clippy::{LINT}))]",
                 f"#[allow(clippy::unwrap_used, clippy::{LINT})]"):
        want = LOCAL_MSG if "unwrap_used" not in attr else f"relaxing denied lint(s) ['unwrap_used', '{LINT}']"
        case(policy, f"local {attr} is reported", deny, f"{attr}\n{fn}", f"lib.rs:2: {want}")
    for attr in (f"#![deny(clippy::{LINT})]", f"#[forbid(clippy::{LINT})]", f"#[allow(clippy::{LINT}_x)]"):
        case(policy, f"local {attr} passes (near miss)", deny, f"{attr}\n{fn}", None)
    print(f"test-arith-lint: {'PASS' if not FAILS else 'FAIL'} ({len(FAILS)} failures)")
    for f in FAILS:
        print(f, file=sys.stderr)
    sys.exit(1 if FAILS else 0)


if __name__ == "__main__":
    main()
