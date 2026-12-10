#!/usr/bin/env bash
# Harness for ops/proposals/hold-automerge.md (#210). Runs the `run: |` block of an
# owner-commands workflow file against a fake `gh` that keeps the PR's state (draft, auto-merge)
# in files and can be told to fail each call. Usage:
#   ops/protected-tests/hold-automerge/test.sh [workflow.yml] [scratch dir]   (or cargo xtask protected-tests)
# Defaults: the live .github/workflows/owner-commands.yml, and <repo>/target/scratch.
# Needs bash, git and jq on PATH (the fake gh runs the script's --jq expression with jq).
# Exits 0 only if every case passes. Against the workflow before bb8c0f5 (PR #290) it fails
# (cases hold-disable-fails and others), which shows the harness sees the #210 bug; against the
# workflow before ops/proposals/owner-command-word.md (#630) it fails the hold-upper-* and
# no-command-* cases, which shows it sees audit 0007 AS.1.
set -euo pipefail
command -v jq >/dev/null || { echo "test.sh needs jq on PATH" >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd)
root=$(git -C "$here" rev-parse --show-toplevel)
wf=${1:-$root/.github/workflows/owner-commands.yml}
base=${2:-$root/target/scratch}
mkdir -p "$base"
scratch=$(mktemp -d "$base/hold-automerge.XXXXXX")

# The step's script: the lines after the first `run: |` up to the block's end (the first non-blank
# line indented less than 10 spaces: a later job, such as allow-test-drop), with the indent removed.
awk 'f && $0 != "" && !/^          / { exit } f { sub(/^          /, ""); print } /^        run: \|$/ { f = 1 }' "$wf" >"$scratch/step.sh"
grep -q 'gh pr comment' "$scratch/step.sh" || { echo "no run block found in $wf" >&2; exit 2; }

mkdir -p "$scratch/bin"
cat >"$scratch/bin/gh" <<'FAKE'
#!/usr/bin/env bash
# Fake gh: state in $S/draft and $S/auto; a file $S/fail_<name> makes that call exit 1.
# `pr view` builds the PR's JSON with only the fields named by --json (autoMergeRequest is an
# object while auto-merge is on, else null, as in GitHub's API) and runs the caller's --jq
# expression over it with jq, so the script's real field list and expression are tested.
echo "$*" >>"$S/calls"
fail() { [[ -e "$S/fail_$1" ]]; }
case "$1 $2" in
  "pr view")
    fail view && exit 1
    if [[ -e "$S/fail_view_once" ]]; then rm "$S/fail_view_once"; exit 1; fi
    if [[ -e "$S/garbage_view" ]]; then echo "null"; exit 0; fi
    [[ "$4" == --json && "$6" == --jq && $# == 7 ]] || exit 9
    obj="{}"
    for f in ${5//,/ }; do
      case "$f" in
        isDraft) obj=$(jq -c --argjson v "$(cat "$S/draft")" '. + {isDraft: $v}' <<<"$obj") ;;
        autoMergeRequest)
          if [[ "$(cat "$S/auto")" == true ]]; then
            obj=$(jq -c '. + {autoMergeRequest: {mergeMethod: "SQUASH", enabledAt: "2026-11-23T00:00:00Z"}}' <<<"$obj")
          else
            obj=$(jq -c '. + {autoMergeRequest: null}' <<<"$obj")
          fi ;;
        *) exit 9 ;;
      esac
    done
    jq -r "$7" <<<"$obj" ;;
  "pr merge")
    [[ "$4" == --disable-auto ]] || exit 9
    fail disable && { echo "GraphQL: Resource not accessible by integration (disablePullRequestAutoMerge)" >&2; exit 1; }
    echo false >"$S/auto" ;;
  "pr ready")
    if [[ "${4:-}" == --undo ]]; then
      fail undo && exit 1
      echo true >"$S/draft"
    else
      fail ready && exit 1
      echo false >"$S/draft"
    fi ;;
  "pr comment")
    printf '%s\n' "$5" >>"$S/comments" ;;
  *) exit 9 ;;
esac
FAKE
chmod +x "$scratch/bin/gh"

failures=0
# case NAME BODY DRAFT AUTO "FLAGS" WANT_RC WANT_COMMENT_PREFIX WANT_DRAFT WANT_AUTO
case_() {
  local name=$1 body=$2 draft=$3 auto=$4 flags=$5 want_rc=$6 want=$7 want_draft=$8 want_auto=$9
  local S=$scratch/$name rc=0
  mkdir -p "$S"
  echo "$draft" >"$S/draft"
  echo "$auto" >"$S/auto"
  : >"$S/comments"
  for f in $flags; do : >"$S/$f"; done
  S=$S PR=7 BODY=$body RUN_URL=https://example.invalid/run PATH="$scratch/bin:$PATH" \
    bash --noprofile --norc -eo pipefail "$scratch/step.sh" >"$S/out" 2>&1 || rc=$?
  local got
  got=$(head -n 1 "$S/comments")
  local ok=1
  [[ "$rc" == "$want_rc" ]] || ok=0
  [[ "$(wc -l <"$S/comments" | tr -d ' ')" == 1 ]] || ok=0
  [[ "$got" == "🤖 jpdf-agent $want"* ]] || ok=0
  [[ "$(cat "$S/draft")" == "$want_draft" && "$(cat "$S/auto")" == "$want_auto" ]] || ok=0
  if ((ok)); then
    echo "ok   $name"
  else
    echo "FAIL $name: rc=$rc (want $want_rc), comment='$got' (want '$want'), draft=$(cat "$S/draft") auto=$(cat "$S/auto")"
    failures=$((failures + 1))
  fi
}

#     name                  body       draft auto  flags            rc  comment             draft auto
case_ hold-ready-auto       /hold      false true  ""               0   "/hold applied"     true  false
case_ hold-disable-fails    /hold      false true  fail_disable     1   "/hold FAILED"      true  true
case_ hold-undo-fails       /hold      false true  fail_undo        1   "/hold FAILED"      false false
case_ hold-already-held     /hold      true  false ""               0   "/hold applied"     true  false
case_ hold-draft-auto-on    /hold      true  true  ""               0   "/hold applied"     true  false
case_ hold-first-view-fails /hold   false true  fail_view_once   0   "/hold applied"     true  false
case_ hold-view-fails       /hold      false false fail_view        1   "/hold FAILED"      true  false
case_ hold-view-garbage     /hold      true  false garbage_view     1   "/hold FAILED"      true  false
case_ hold-with-text        "/hold pls" false true ""               0   "/hold applied"     true  false
case_ release-draft         /release   true  false ""               0   "/release applied"  false false
case_ release-ready-fails   /release   true  false fail_ready       1   "/release FAILED"   true  false
case_ release-view-fails    /release   true  false fail_view        1   "/release FAILED"   false false
case_ release-already-ready /release   false false ""               0   "/release applied"  false false
# #630: the first word, in any ASCII case, exactly; it ends at space, tab, LF, FF or CR.
case_ hold-upper-ready      /Hold      false true  ""               0   "/hold applied"     true  false
case_ hold-upper-held       /HOLD      true  false ""               0   "/hold applied"     true  false
case_ hold-upper-text       "/HoLd now" false true ""               0   "/hold applied"     true  false
case_ hold-crlf             $'/hold\r\nplease' false true ""        0   "/hold applied"     true  false
case_ hold-tab              $'/hold\tx' false true ""               0   "/hold applied"     true  false
case_ hold-formfeed         $'/hold\f' false true  ""               0   "/hold applied"     true  false
case_ release-upper         /RELEASE   true  false ""               0   "/release applied"  false false
case_ release-upper-lf      $'/Release\nthanks' true false ""       0   "/release applied"  false false
# Another word that starts with a command is no command: the PR is left as it is (a held PR
# stays held, a ready one keeps auto-merge), never released.
case_ no-command-notes      "/release-notes look wrong" true false "" 0 "no command applied" true false
case_ no-command-releases   /Releases  true  false ""               0   "no command applied" true  false
case_ no-command-holdx      /holdx     false true  ""               0   "no command applied" false true
case_ no-command-comma      /hold,     false true  ""               0   "no command applied" false true
case_ no-command-vtab       $'/hold\vx' false true ""               0   "no command applied" false true
case_ no-command-nbsp       $'/hold\xc2\xa0x' false true ""        0   "no command applied" false true

# An unreadable state is reported as unknown, not as an empty or guessed value.
if ! grep -qF 'draft=unknown, auto-merge on=unknown' "$scratch/hold-view-fails/comments"; then
  echo "FAIL hold-view-fails: comment lacks the unknown state: $(cat "$scratch/hold-view-fails/comments")"
  failures=$((failures + 1))
fi

# A command on a PR already in the wanted state must not call the mutations (they fail or warn
# on a no-op).
for name in hold-already-held release-already-ready hold-upper-held no-command-notes \
  no-command-releases no-command-holdx no-command-comma no-command-vtab no-command-nbsp; do
  if grep -qE '^pr (merge|ready)' "$scratch/$name/calls"; then
    echo "FAIL $name: called $(grep -E '^pr (merge|ready)' "$scratch/$name/calls" | tr '\n' ';')"
    failures=$((failures + 1))
  fi
done

echo "$failures failure(s); scratch: $scratch"
((failures == 0))
