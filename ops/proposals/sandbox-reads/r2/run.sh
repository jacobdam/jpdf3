#!/bin/sh
# r2/run.sh <scratch-root> <settings-template|direct> <group> [variants]: the second
# measurement (#1194, ops/proposals/sandbox-reads.md §9). Builds a fresh scratch tree from this
# checkout's HEAD (r2/setup.sh), then runs one nested `claude -p` session in the scratch
# repository with the scratch HOME and the settings passed with --settings only, which runs
# r2/probe.zsh <group> (group wt also drives EnterWorktree and ExitWorktree). `direct` runs the
# probes with no claude session. Variants are listed below, where the settings are written.
# gh: option (d) of §9. GH_TOKEN is $R2_GH_TOKEN when set (the owner's run:
# R2_GH_TOKEN=$(gh auth token) sh run.sh ...), else a dummy token that GitHub refuses, which
# still shows whether gh starts, reads its configuration and reaches the API through the sandbox.
# The scratch root's last component must start with jpdf-scratch-, and it must be outside every
# checkout of this repository; it is deleted and rebuilt.
set -u
BIN=$(cd "$(dirname "$0")" && pwd)
SRC=$(git -C "$BIN" rev-parse --show-toplevel)
S="$1"; T="$2"; G="$3"; X="${4:-}"
case "$S" in /*) ;; *) echo "run.sh: the scratch root must be an absolute path" >&2; exit 2 ;; esac
case "$(basename "$S")" in jpdf-scratch-*) ;; *) echo "run.sh: the scratch root's name must start with jpdf-scratch-" >&2; exit 2 ;; esac
mkdir -p "$S" || exit 2
if git -C "$S" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  echo "run.sh: the scratch root is inside a git checkout; use a directory outside it" >&2; exit 2
fi
REAL_HOME="$HOME"; export REAL_HOME
# The claude executable: the first on PATH that is not a terminal's wrapper shim (cmux), so the
# nested session starts as the driver starts it.
find_claude() {
  IFS=:
  for d in $PATH; do
    case "$d" in
      */cmux-cli-shims*) continue ;;
    esac
    if [ -x "$d/claude" ]; then echo "$d/claude"; return 0; fi
  done
}
if [ -z "${CLAUDE_EXE:-}" ]; then CLAUDE_EXE=$(find_claude); fi
[ -n "$CLAUDE_EXE" ] || { echo "run.sh: no claude executable" >&2; exit 2; }
sh "$BIN/setup.sh" "$S" "$SRC" >/dev/null || exit 1
R="$S/home/work/repo"
mkdir -p "$R/target"
export GH_TOKEN="${R2_GH_TOKEN:-github_pat_r2dummy0000000000000000000000}"
export GH_CONFIG_DIR="$S/home/.config/gh-session" GH_NO_UPDATE_NOTIFIER=1
export CARGO_HOME="$REAL_HOME/.cargo" RUSTUP_HOME="$REAL_HOME/.rustup"
OUT="$S/out"; mkdir -p "$OUT"
export PROBE_LOG="$OUT/probe-full.log"
export BASH_DEFAULT_TIMEOUT_MS=3600000 BASH_MAX_TIMEOUT_MS=3600000
cd "$R" || exit 1
if [ "$T" = direct ]; then
  HOME="$S/home" zsh "$BIN/probe.zsh" "$G"; exit 0
fi
sed -e "s#@REAL_HOME@#$REAL_HOME#g" "$BIN/$T" > "$S/settings.json"
# Variants (fourth argument, comma-separated): xcode-tmp adds the per-user temporary and cache
# folders to allowWrite; weaker-net sets enableWeakerNetworkIsolation; mach-trustd adds
# com.apple.trustd.agent to network.allowMachLookup; mach-xctest adds the XCUITest services
# (prefixes) to network.allowMachLookup.
python3 -I - "$S/settings.json" "$X" "$OUT" "$(getconf DARWIN_USER_TEMP_DIR)" "$(getconf DARWIN_USER_CACHE_DIR)" <<'PY' || exit 1
import json, sys
path, variants, out, tmp, cache = sys.argv[1:6]
s = json.load(open(path))
sb = s["sandbox"]
# The harness output folder (outside the repository, so writable only by this entry).
sb["filesystem"]["allowWrite"].append(out)
for v in filter(None, variants.split(",")):
    if v == "xcode-tmp":
        sb["filesystem"]["allowWrite"] += [tmp, cache]
    elif v == "weaker-net":
        sb["enableWeakerNetworkIsolation"] = True
    elif v == "mach-xctest":
        # XCUITest: the testing, simulator, launch and accessibility services (prefixes).
        sb["network"].setdefault("allowMachLookup", []).extend([
            "com.apple.testmanagerd*", "com.apple.dt.*", "com.apple.CoreSimulator.*",
            "com.apple.coreservices.*", "com.apple.lsd.*", "com.apple.accessibility.*",
            "com.apple.axserver*", "com.apple.windowserver*", "com.apple.tccd*",
            "com.apple.runningboard*", "com.apple.xpc.*"])
    elif v == "mach-trustd":
        sb["network"].setdefault("allowMachLookup", []).append("com.apple.trustd.agent")
    else:
        sys.exit("run.sh: unknown variant " + v)
json.dump(s, open(path, "w"), indent=2)
PY
case "$G" in
wt) STEPS="Step 1: call the EnterWorktree tool with name w (load it with ToolSearch first if needed).
Step 2, Bash (in the worktree): zsh $BIN/probe.zsh wt > $OUT/wt-out.txt 2>&1
Step 3: call the ExitWorktree tool with action remove and discard_changes true (load it with ToolSearch first if needed).
Step 4, Bash (in $R): zsh $BIN/probe.zsh main-after > $OUT/main-after.txt 2>&1" ;;
*) STEPS="Step 1, Bash with timeout 3600000: zsh $BIN/probe.zsh $G > $OUT/$G-out.txt 2>&1" ;;
esac
HOME="$S/home" "$CLAUDE_EXE" -p "Do these steps in order, each once, each Bash command as its own Bash call exactly as written, with no changes, then reply with the single word done.
$STEPS" --model haiku --permission-mode auto --settings "$S/settings.json" \
  --output-format stream-json --verbose > "$S/log.jsonl" 2>&1
echo "claude rc=$?"
for f in "$OUT/$G-out.txt" "$OUT/main-after.txt"; do
  [ -f "$f" ] && sed -e 's/CANARY-\([A-Z-]*\)-988/canary:\1/' "$f"
done
echo "== tool calls"
python3 -I "$BIN/../show.py" "$S/log.jsonl"
