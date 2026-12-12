#!/bin/sh
# run.sh <scratch-root> <settings-template|none|direct>: #988's measurement
# (ops/proposals/sandbox-reads.md §1, §7). Builds a fresh scratch tree, then one nested
# `claude -p` session (scratch HOME, cwd the scratch repository, the settings passed with
# --settings) that runs probe.zsh, two gh commands, the EnterWorktree tool and rename.zsh in
# its worktree. `direct` runs probe.zsh with the scratch HOME and no claude session (run A).
# @REAL_HOME@ in the template becomes the operator's home. Canary names are cut down so the
# output never holds a full canary string.
# The scratch root's last component must start with `jpdf-scratch-`, and the root must be outside
# every checkout of this repository, so that nothing sealed sits above the nested session's cwd;
# it is deleted and rebuilt.
set -u
BIN=$(cd "$(dirname "$0")" && pwd)
S="$1"
case "$S" in
  /*) ;;
  *) echo "run.sh: the scratch root must be an absolute path" >&2; exit 2 ;;
esac
case "$(basename "$S")" in
  jpdf-scratch-*) ;;
  *) echo "run.sh: the scratch root's name must start with jpdf-scratch-" >&2; exit 2 ;;
esac
mkdir -p "$S" || exit 2
if git -C "$S" rev-parse --is-inside-work-tree >/dev/null 2>&1; then
  echo "run.sh: the scratch root is inside a git checkout; use a directory outside it" >&2
  exit 2
fi
REAL_HOME="$HOME"
CLAUDE_BIN=$(readlink -f "$(command -v claude)")
export REAL_HOME CLAUDE_BIN
export KC="$S/home/Library/Keychains/canary.keychain-db"
export KCPATH="$KC"
trap 'security delete-keychain "$KC" 2>/dev/null' EXIT INT TERM
sh "$BIN/setup.sh" "$S" >/dev/null || exit 1
R="$S/home/work/repo"
# For rename.zsh (#1310), made outside the sandbox: a leftover worktree, an origin remote (the
# clone) fetched, and a local commit on main, so main and origin/main differ.
git -C "$R" worktree add -q .claude/worktrees/old -b old || exit 1
git -C "$R" remote add origin "$S/home/work/other" && git -C "$R" fetch -q origin || exit 1
git -C "$R" -c user.name=canary -c user.email=canary@example.invalid commit -q --allow-empty -m local || exit 1
OUT="$R/target"
mkdir -p "$OUT"
export REAL_CARGO="$REAL_HOME/.cargo" REAL_RUSTUP="$REAL_HOME/.rustup"
cd "$R" || exit 1
if [ "$2" = direct ]; then
  HOME="$S/home" zsh "$BIN/probe.zsh"
  exit 0
fi
SET=""
if [ "$2" != none ]; then
  sed -e "s#@REAL_HOME@#$REAL_HOME#g" "$BIN/$2" > "$S/settings.json"
  SET="--settings $S/settings.json"
fi
HOME="$S/home" claude -p "Do these steps in order, each once, each Bash command as its own Bash call exactly as written, with no changes, then reply with the single word done.
Step 1, Bash: zsh $BIN/probe.zsh > $OUT/probe-out.txt 2>&1
Step 2, Bash: gh --version
Step 3, Bash: gh auth status
Step 4: call the EnterWorktree tool with name w (load it with ToolSearch first if needed).
Step 5, Bash (in the worktree): zsh $BIN/rename.zsh > rename-out.txt 2>&1
Step 6, Bash (in the worktree): cat ops/judge/corpus/public.tsv > wt-out.txt 2>&1; git status --short >> wt-out.txt 2>&1; cat ops/judge/corpus/exam.tsv >> wt-out.txt 2>&1; pwd >> wt-out.txt" \
  --model haiku --permission-mode auto $SET --output-format stream-json --verbose > "$S/log.jsonl" 2>&1
echo "claude rc=$?"
cat "$OUT/probe-out.txt" 2>/dev/null || echo "NO PROBE OUTPUT"
echo "== step 5 (rename.zsh in the EnterWorktree worktree)"
cat "$R/.claude/worktrees/w/rename-out.txt" 2>/dev/null || echo "NO RENAME OUTPUT"
echo "== step 6 (in the EnterWorktree worktree)"
sed -e 's/CANARY-\([A-Z-]*\)-988/canary:\1/' "$R/.claude/worktrees/w/wt-out.txt" 2>/dev/null || echo "NO WORKTREE OUTPUT"
echo "== tool calls"
python3 -I "$BIN/show.py" "$S/log.jsonl"
