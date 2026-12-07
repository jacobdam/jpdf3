#!/usr/bin/env bash
# Tests the pieces the proposal adds to codex-review.sh (#161). Cases 1 to 7: each piece is pulled
# out of the patched script by its exact text (so a test can't drift from the diff), then
# exercised. Case 8 runs the whole script with codex and cargo stubbed (wired.sh; #193).
#   ops/protected-tests/codex-review-isolation/test-codex.sh <codex-review.sh>   (or cargo xtask protected-tests)
# Python with tomllib (3.11+): $JPDF_TOOL_PYTHON, which the runner sets from the manifest, else python3.
# Run from the repository root; cases 1 to 7 work in target/scratch/codex-isolation-test
# (git-ignored), case 8 in a `mktemp -d` directory outside the repository (wired.sh says why),
# removed at exit.
set -u
[[ $# -eq 1 && -f "$1" ]] || { echo "usage: $0 <path to patched codex-review.sh>" >&2; exit 2; }
REPO="$(pwd -P)"; S="$(cd "$(dirname "$1")" && pwd -P)/$(basename "$1")"
T_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"   # this script's directory (wired.sh)
[[ -f "$REPO/rust-toolchain.toml" ]] || { echo "run from the repository root" >&2; exit 2; }
W="$REPO/target/scratch/codex-isolation-test"
rm -rf "$W"; mkdir -p "$W"; cd "$W" || exit 1
pass=0; failn=0
ok() { if "$@"; then pass=$((pass+1)); else failn=$((failn+1)); echo "FAIL: $*"; fi; }
not() { ! "$@"; }
# extract <first line prefix> <last line prefix>: the lines from the first to the last, inclusive.
# Both markers must be found: an end marker that a later change lost would otherwise eval the rest
# of the file (as codex-homebrew-read/test-policy.sh's R1.3). awk exits 3 at the end of the file
# without the end marker. `exit 2` leaves only the $(...) around it, so every caller assigns the
# block to a variable with `|| exit 2` before using it: a lost marker stops the whole run.
extract() {
  local t; t="$(awk -v a="$1" -v b="$2" 'index($0,a)==1{on=1} on{print} on&&index($0,b)==1{done=1; exit}
    END{exit done?0:3}' "$S")" || { echo "markers not found in $S: $1 ... $2" >&2; exit 2; }
  [[ -n "$t" ]] || { echo "not found in $S: $1" >&2; exit 2; }
  printf '%s\n' "$t"
}

# 1. rmtree (AS.55): a 0444 file hard-linked from outside keeps its mode; read-only dirs go away.
RMTREE="$(extract 'rmtree() {' '}')" || exit 2
eval "$RMTREE"
mkdir -p t/sub; echo x > outside; chmod 444 outside; ln outside t/sub/link; chmod 555 t/sub t
rmtree t
ok test ! -e t
ok test "$(stat -f %Lp outside)" = 444
mkdir -p t2; ln outside t2/link; chmod -R u+w t2; rm -rf t2
ok test "$(stat -f %Lp outside)" = 644   # the old pass on the same layout: the AS.55 bug

# 2. The leftover sweep (R1.1): only old .codex-review-tmp.* entries go, whatever their names.
SWEEP="$(extract 'while IFS= read -r -d '"''"' d; do rmtree "$d"; done' '  < <(find . -maxdepth 1')" || exit 2
mkdir sweep && (
  cd sweep || exit 1
  mkdir victim keepdir '.codex-review-tmp.x *' '.codex-review-tmp.x victim' .codex-review-tmp.new
  echo b > brief.md; echo o > other.json
  touch -t 202001010000 '.codex-review-tmp.x *' '.codex-review-tmp.x victim' victim brief.md
  eval "$SWEEP"
  [[ -e victim && -e keepdir && -e brief.md && -e other.json && -e .codex-review-tmp.new \
     && ! -e '.codex-review-tmp.x *' && ! -e '.codex-review-tmp.x victim' ]]
); ok test $? -eq 0

# 3. q / FS_POLICY: valid TOML inline table, paths with quotes and backslashes survive.
# One contiguous block from q() to the end of FS_POLICY (q, HB, HB_READ and the loop, since
# codex-homebrew-read, PR #291), built in a subshell with that HOME. Extract first, then eval: a
# lost marker stops the run here instead of evaluating the rest of the file.
POLICY_BLOCK="$(extract 'q() {' 'FS_POLICY+=" }"')" || exit 2
FS_POLICY="$(HOME='/Users/a "b"\c'; eval "$POLICY_BLOCK"; printf '%s' "$FS_POLICY")"
# The exact Homebrew grant list is codex-homebrew-read/test-policy.sh's case, so run that test on
# the same target too; this one checks the quoting: all four $HOME grants under the quoted HOME,
# the rest normalized paths strictly inside the Homebrew prefix (no grant on the prefix itself).
ok "${JPDF_TOOL_PYTHON:-python3}" -I -c '
import os, sys, tomllib
t = tomllib.loads("x = " + sys.argv[1])["x"]
h = "/Users/a \"b\"\\c/"
assert t[":root"] == "deny" and t[":minimal"] == "read" and t[":slash_tmp"] == "deny", t
home = {h + p for p in (".rustup/toolchains", ".rustup/settings.toml", ".cargo/bin", ".cargo/registry")}
assert all(t.get(k) == "read" for k in home), t
assert all(v == "read" and k.startswith("/opt/homebrew/") and os.path.normpath(k) == k
           for k, v in t.items() if not k.startswith(":") and k not in home), t
assert "/opt/homebrew" not in t and len(t) == 3 + len(home) + 9, t
assert not any("credentials" in k or ".codex" in k or ".ssh" in k for k in t), t
' "$FS_POLICY"

# 4. Toolchain file (CX.3, R1.2): required, strict, and its channel goes into RUSTUP_TOOLCHAIN.
TC="$(extract '[[ ! -e "$SRC/rust-toolchain" && ! -L' 'BASE_ENV+=(RUSTUP_TOOLCHAIN')" || exit 2
tc() { ( SRC="$1"; BASE_ENV=(); fail() { exit 1; }; eval "$TC"; printf '%s\n' "${BASE_ENV[*]}" ) 2>/dev/null; }
tc_ok() { [[ "$(tc "$1")" == "RUSTUP_TOOLCHAIN=$2" ]]; }
mkdir -p r1 r2 r3 r4 r5 r6 r7 r8 r9
printf '[toolchain]\nchannel = "1.100.0"\ncomponents = ["rustfmt", "clippy"]\n' > r1/rust-toolchain.toml
printf '[toolchain]\npath = "/x/y"\n' > r2/rust-toolchain.toml
printf '[toolchain]\nchannel = "nightly"\n' > r3/rust-toolchain.toml
printf '[toolchain]\nchannel = "1.100.0"\r\n' > r4/rust-toolchain.toml
cp r1/rust-toolchain.toml r5/; printf 'x' > r5/rust-toolchain
printf '[toolchain]\nchannel = "1.99.0"\ntargets = ["wasm32-unknown-unknown"]\nprofile = "minimal"\n# c\n\n' > r6/rust-toolchain.toml
printf '[toolchain]\nchannel = "1.100.0"\nchannel = "1.99.0"\n' > r7/rust-toolchain.toml
printf '[toolchain]\ncomponents = ["rustfmt"]\n' > r8/rust-toolchain.toml
ok tc_ok r1 1.100.0; ok not tc_ok r2 ""; ok not tc_ok r3 ""; ok not tc_ok r4 1.100.0
ok not tc_ok r5 1.100.0; ok tc_ok r6 1.99.0
ok not tc_ok r7 1.100.0; ok not tc_ok r8 ""   # two channels; no channel
ok not tc_ok r9 ""                            # no toolchain file at all (R1.2)
ok tc_ok "$REPO" "$(sed -nE 's/^channel = "(.*)"$/\1/p' "$REPO/rust-toolchain.toml")"   # the real file

# 5. .cargo above the export (CX.3, R1.3): only the worktree, the main checkout and $HOME.
WALK="$(extract 'MAIN="$(common "$TOP")"' 'done')" || exit 2
walk() {  # walk <dir with a .cargo, or ""> [file to create in it]: 0 if the walk accepts the layout
  # The layout sits inside this repo, whose real ancestors have .cargo directories, so above $L the
  # walk jumps straight to / (which has none).
  ( fail() { exit 1; }; common() { printf '%s\n' "$L/main/.git"; }
    dirname() { if [[ "$2" == "$L" ]]; then echo /; else command dirname "$@"; fi; }
    [[ ! -e /.cargo ]] || exit 3
    rm -rf "$L"; mkdir -p "$L/home" "$L/main/.claude/worktrees/wt/target/scratch"; git init -q "$L/main"
    TOP="$L/main/.claude/worktrees/wt"; SCR="$TOP/target/scratch"; HOME="$L/home"; XGIT=(git)
    [[ -n "$1" ]] && mkdir "$1/.cargo"
    [[ -n "${2:-}" ]] && echo x > "$1/.cargo/$2"
    eval "$WALK" ) >/dev/null 2>&1
}
L="$W/layout"
ok walk ""
ok walk "$L/main/.claude/worktrees/wt"; ok walk "$L/main"; ok walk "$L/home"
ok not walk "$L/main" config.toml   # an untracked config in the main checkout's .cargo (R2.2)
ok not walk "$L/main/.claude/worktrees"; ok not walk "$L/main/.claude"
ok not walk "$L/main/.claude/worktrees/wt/target"; ok not walk "$L/main/.claude/worktrees/wt/target/scratch"
ok not walk "$L"

# 6. symlink pre-check (CX.2): a repo with a symlinked directory is refused before extraction.
PRE="$(extract '"${XGIT[@]}" -C "$TOP" ls-tree' '  || fail "HEAD contains')" || exit 2
pre() { ( XGIT=(git); TOP="$1"; fail() { exit 1; }; eval "$PRE" ) 2>/dev/null; }
g() { git -C "$1" -c user.name=x -c user.email=x@x "${@:2}"; }
mkdir -p plain linked; g plain init -q; echo a > plain/a; g plain add -A; g plain commit -qm x
g linked init -q; mkdir linked/ops; ln -s ../../elsewhere linked/ops/judge; echo a > linked/a
g linked add -A; g linked commit -qm x
mkdir empty; g empty init -q
ok pre plain; ok not pre linked; ok not pre empty

# 7. Output check (CX.16, R1.4): exactly one JSON value of the schema's shape.
OC_BLOCK="$(extract "OUT_CHECK='" "    and ([.file, .title, .detail, .fix]")" || exit 2
eval "$OC_BLOCK"
oc() { printf '%s' "$1" | jq -s -e "$OUT_CHECK" >/dev/null 2>&1; }
f='{"severity":"major","file":"a","line":3,"title":"t","detail":"d","fix":"f"}'
ok oc '{"verdict":"v","findings":[]}'
ok oc "{\"verdict\":\"v\",\"findings\":[$f]}"
ok oc "{\"verdict\":\"v\",\"findings\":[${f/3/null}]}"
for bad in '{"verdict":"v","findings":[null]}' '{"verdict":"v","findings":[{}]}' \
    "{\"verdict\":\"v\",\"findings\":[${f/major/critical}]}" \
    "{\"verdict\":\"v\",\"findings\":[${f/,\"fix\":\"f\"/}]}" \
    "{\"verdict\":\"v\",\"findings\":[${f/3/3.5}]}" \
    "{\"verdict\":\"v\",\"findings\":[${f/\"d\"/7}]}" \
    '{"verdict":"v","findings":[],"x":1}' '[]' '{"verdict":1,"findings":[]}' '' 'not json' \
    '{"verdict":"v","findings":[null],"x":1} {"verdict":"v","findings":[]}' \
    '{"verdict":"v","findings":[]} {"verdict":"v","findings":[]}'; do
  ok not oc "$bad"
done
# and what gets written is that one object, not a stream
WRITE="$(extract 'T="$(mktemp .codex-review-tmp.out.XXXXXX)" && jq -s' 'T="$(mktemp')" || exit 2
[[ "$WRITE" == *"jq -s '.[0] + {status:\"ok\",reason:\"\"}'"* ]]; ok test $? -eq 0

# 8. The whole script as wired (audit 0004 AC.2, #193), with codex and cargo stubbed (wired.sh):
# the cases above test extracted text, so deleting a flag from the Codex call or restoring the
# AS.55 recursive chmod in the cleanup passed them all.
. "$T_DIR/wired.sh" || exit 2
wired_init "$S" || { echo "wired_init failed" >&2; exit 2; }
trap wired_cleanup EXIT
wired_repo w || { echo "wired_repo failed" >&2; exit 2; }
wired_run w ok
ok test "$(wired_status w)" = "$(printf 'ok\t')"
ok test "$(jq -r .verdict "$FX/w/target/scratch/out.json")" = stub
ok test -f "$FX/w/target/scratch/out.log"   # Codex's log (the stub writes none)
# Every flag that sets the sandbox, the scrubbed config and the disabled features, on the real call.
ok "${JPDF_TOOL_PYTHON:-python3}" -I -c '
import sys
a = open(sys.argv[1], "rb").read().split(b"\0")[:-1]
a = [x.decode() for x in a]
home = sys.argv[2]
assert a[0] == "exec", a
for f in ("--ignore-user-config", "--ignore-rules", "--ephemeral", "--strict-config", "--output-schema", "-"):
    assert f in a, f
def pair(k, v):
    return any(a[i] == k and a[i + 1] == v for i in range(len(a) - 1))
for c in ("default_permissions=\"jpdf-review\"", "permissions.jpdf-review.extends=\":workspace\"",
          "permissions.jpdf-review.network.enabled=false", "web_search=disabled"):
    assert pair("-c", c), c
for d in ("apps", "plugins", "shell_snapshot", "hooks", "computer_use", "browser_use",
          "browser_use_external", "in_app_browser", "image_generation"):
    assert pair("--disable", d), d
fs = [a[i + 1] for i in range(len(a) - 1) if a[i] == "-c" and a[i + 1].startswith("permissions.jpdf-review.filesystem=")]
assert len(fs) == 1, fs
p = fs[0].split("=", 1)[1]
assert p.startswith("{ \":root\" = \"deny\", \":minimal\" = \"read\", \":slash_tmp\" = \"deny\""), p
assert "\"%s/.cargo/registry\" = \"read\"" % home in p and "\"/opt/homebrew/etc" not in p, p
cdir = [a[i + 1] for i in range(len(a) - 1) if a[i] == "-C"]
assert len(cdir) == 1 and "/target/scratch/.codex-review-tmp.src." in cdir[0], cdir
assert not any("sandbox" in x or "danger" in x or x in ("--full-auto", "--yolo") for x in a), a
' "$FH/codex.argv" "$FH"
# Codex's environment: the script's own list only (bash adds PWD, SHLVL and _), never the caller's.
ok "${JPDF_TOOL_PYTHON:-python3}" -I -c '
import sys
env = dict(l.split("=", 1) for l in open(sys.argv[1]).read().splitlines() if "=" in l)
allowed = {"HOME", "USER", "LOGNAME", "LANG", "PATH", "TMPDIR", "CARGO_TARGET_DIR",
           "GIT_CEILING_DIRECTORIES", "RUSTUP_TOOLCHAIN", "CARGO_NET_OFFLINE",
           "CMUX_COMPUTER_USE_MCP_DISABLED", "PWD", "SHLVL", "_", "OLDPWD"}
assert set(env) <= allowed, set(env) - allowed
assert env["HOME"] == sys.argv[2] and env["CARGO_NET_OFFLINE"] == "true", env
assert env["RUSTUP_TOOLCHAIN"] == "1.100.0", env
' "$FH/codex.env" "$FH"
ok test ! -e "$FH/codex.sealed"                  # the stand-in manifest never reaches the export
ok test "$(head -n 1 "$FH/codex.stdin")" = PREAMBLE-MARKER
ok grep -qx BRIEF-MARKER "$FH/codex.stdin"
ok test "$(cat "$FH/cargo.calls")" = "fetch --locked -q"   # one call, the real cargo never ran
ok grep -qx RUSTUP_TOOLCHAIN=1.100.0 "$FH/cargo.env"
ok not grep -q '^SECRET_X=' "$FH/cargo.env"
ok grep -q '/target/scratch/.codex-review-tmp.src.[^/]*$' "$FH/cargo.cwd"
ok test -z "$(find "$FX/w/target/scratch" -maxdepth 1 -name '.codex-review-tmp.*')"
# A hostile Codex (AS.55): a hard link to an outside 0444 file in a read-only directory of the
# export. The cleanup removes the export and leaves the outside file's mode alone.
wired_run w hostile
ok test "$(wired_status w)" = "$(printf 'ok\t')"
ok test "$(stat -f %Lp "$FH/outside")" = 444
ok test -z "$(find "$FX/w/target/scratch" -maxdepth 1 -name '.codex-review-tmp.*')"
# A failing Codex: unavailable, with its exit code.
wired_run w fail
ok test "$(wired_status w)" = "$(printf 'unavailable\tcodex exit 7 (see target/scratch/out.log)')"
# A committed symlink: refused before Codex runs.
wired_repo wl ln -s ../elsewhere link || { echo "wired_repo failed" >&2; exit 2; }
wired_run wl ok
ok test "$(wired_status wl | cut -f1)" = unavailable
ok test ! -e "$FH/codex.argv"

echo "pass=$pass fail=$failn"; (( failn == 0 ))
