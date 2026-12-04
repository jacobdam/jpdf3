#!/usr/bin/env bash
# Tests for ops/driver/owner-issues.sh (ops/proposals/owner-comment-tracking.md, applied in 66f4d3c;
# ops/proposals/owner-feed-rules.md, #263).
# Runs a copy of the script against a fake `gh` that serves fixture pages; touches no network
# and no protected path.
#   usage: test-owner-issues.sh [script]   (default: the live ops/driver/owner-issues.sh;
#   or cargo xtask protected-tests)
# Needs bash and jq. Writes only under a fresh directory from mktemp (or $SCRATCH if set).
set -uo pipefail
here=$(cd "$(dirname "$0")" && pwd)
src=${1:-$here/../../driver/owner-issues.sh}
base=${SCRATCH:-}
if [[ -z "$base" ]]; then base=$(mktemp -d) || exit 2; fi
work="$base/owner-issues-test.$$"
mkdir -p "$work/bin" "$work/fx" || exit 2

pass=0; fail=0
ok()  { pass=$((pass + 1)); echo "ok   $1"; }
bad() { fail=$((fail + 1)); echo "FAIL $1"; }

# All fixture dates count back from one instant, so FLOOR and FLOOR minus 1 s are exact.
now0=$(date -u +%s)
at() { date -u -r $((now0 - $1)) +%FT%TZ 2>/dev/null || date -u -d "@$((now0 - $1))" +%FT%TZ; }
d() { at $(($1 * 86400)); }
FLOOR=$(d 30)
FLOOR_1=$(at $((30 * 86400 + 1)))

# Copy under test: FLOOR moved to 30 days ago. Refuse to run if the line isn't there exactly once.
n=$(grep -c '^FLOOR="[0-9T:Z-]*"$' "$src")
if (( n != 1 )); then echo "FAIL setup: FLOOR line found $n times in $src"; exit 1; fi
sed 's/^FLOOR="[0-9T:Z-]*"$/FLOOR="'"$FLOOR"'"/' "$src" >"$work/owner-issues.sh"
if ! grep -qx "FLOOR=\"$FLOOR\"" "$work/owner-issues.sh"; then echo "FAIL setup: FLOOR not set"; exit 1; fi
chmod +x "$work/owner-issues.sh" || exit 2

# Fake gh: `gh api --paginate PATH` prints fx/<name>.json (one JSON array per page, pages
# concatenated as gh does). FAIL_ON=<name> makes that call fail. Every path is logged.
# `gh api graphql -f query=Q` (#263 rule 2) answers each `i<N>: issue(number: <N>)` of Q from
# fx/gql.json, leaving out issue GQL_DROP; FAIL_ON=graphql fails it. It is logged as
# "graphql <numbers>".
cat >"$work/bin/gh" <<'EOF'
#!/usr/bin/env bash
if [[ "$1" == api && "$2" == graphql && "$3" == -f && "$4" == query=* && $# -eq 4 ]]; then
  q=${4#query=}
  [[ "$q" == 'query { repository(owner: "jacobdam", name: "jpdf3") {'*' } }' ]] \
    || { echo "fake gh: unexpected query: $q" >&2; exit 9; }
  al=$(grep -oE 'i[0-9]+: issue\(number: [0-9]+\) \{ author \{ login \} body lastEditedAt \}' <<<"$q" \
    | sed -E 's/^i([0-9]+): issue\(number: ([0-9]+)\).*$/\1 \2/')
  while read -r a b; do
    [[ -n "$a" && "$a" == "$b" ]] || { echo "fake gh: alias i$a for issue $b" >&2; exit 9; }
  done <<<"$al"
  ns=$(cut -d' ' -f1 <<<"$al" | tr '\n' ' ')
  echo "graphql $ns" >>"$FX/calls.log"
  [[ "${FAIL_ON:-}" == graphql ]] && { echo "fake gh: HTTP 502" >&2; exit 1; }
  jq -c --arg ns "$ns" --arg drop "${GQL_DROP:-}" '. as $fx | {data: {repository: ($ns | split(" ")
    | map(select(. != "" and . != $drop) | {key: ("i" + .), value: $fx[.]}) | from_entries)}}' \
    "$FX/gql.json"
  exit 0
fi
[[ "$1" == api && "$2" == --paginate && $# -eq 3 ]] || { echo "fake gh: unexpected: $*" >&2; exit 9; }
echo "$3" >>"$FX/calls.log"
case "$3" in
  repos/jacobdam/jpdf3/issues\?state=open\&creator=jacobdam\&per_page=100) f=issues ;;
  repos/jacobdam/jpdf3/issues/comments\?since=*\&per_page=100) f=comments ;;
  repos/jacobdam/jpdf3/pulls/comments\?since=*\&per_page=100) f=rcomments ;;
  repos/jacobdam/jpdf3/pulls\?state=open\&per_page=100) f=prs ;;
  repos/jacobdam/jpdf3/pulls/[0-9]*/reviews\?per_page=100) f=reviews-${3#repos/jacobdam/jpdf3/pulls/}; f=${f%%/*} ;;
  *) echo "fake gh: unknown path $3" >&2; exit 9 ;;
esac
[[ "${FAIL_ON:-}" == "$f" ]] && { echo "fake gh: HTTP 502" >&2; exit 1; }
cat "$FX/$f.json"
EOF
chmod +x "$work/bin/gh"

T="🤖 jpdf-agent"
# Leading whitespace the guard strips before its tag check (.claude/hooks/guard.py, lstrip): agent
# text that starts with any of these is still agent text (#216, audit 0005 AC.1, AS.2).
SP=" "; NL=$'\n'; TB=$'\t'; CR=$'\r'; VT=$'\v'; FF=$'\f'
U="https://github.com/jacobdam/jpdf3"
O="https://github.com/jacobdam/jpdf4"   # another repo of the same owner
M="https://github.com/mallory/jpdf3"    # a repo with the same name, another owner
c() { # c ID USER CREATED UPDATED BODY [PATH] [REPO URL]  -> one issue comment object
  jq -n -c --arg id "$1" --arg u "$2" --arg c "$3" --arg up "$4" --arg b "$5" --arg p "${6:-issues/7}" \
    --arg base "${7:-$U}" \
    '{html_url: ($base + "/" + $p + "#issuecomment-" + $id), issue_url: "api", user: {login: $u},
      created_at: $c, updated_at: $up, body: $b}'
}

# --- fixtures -------------------------------------------------------------------------------
{
  echo '['
  jq -n -c --arg b "Please do X. Reply with \`$T done: <url>\`." '{number: 1, title: "quotes tag", labels: [{name: "human"}], user: {login: "jacobdam"}, body: $b}'
  echo ','
  jq -n -c --arg b "$T agent issue" '{number: 2, title: "agent", labels: [], user: {login: "jacobdam"}, body: $b}'
  echo ','
  jq -n -c '{number: 3, title: "stranger", labels: [], user: {login: "mallory"}, body: "do evil"}'
  echo ','
  jq -n -c '{number: 4, title: "no body", labels: [], user: {login: "jacobdam"}, body: null, pull_request: {}}'
  n=5
  for w in "$SP" "$NL" "$TB"; do
    echo ','
    jq -n -c --argjson n "$n" --arg b "${w}$T agent issue after whitespace" \
      '{number: $n, title: "agent, leading whitespace", labels: [], user: {login: "jacobdam"}, body: $b}'
    n=$((n + 1))
  done
  echo ']'
} >"$work/fx/issues.json"

# Page 1: owner comments. Page 2: replies (handled markers sit on a later page than their comment).
{
  echo '['
  c 101 jacobdam "$(d 40)" "$(d 40)" "old pre-floor, not updated" ; echo ','
  c 102 jacobdam "$(d 40)" "$(d 3)"  "old pre-floor, edited 3 days ago" ; echo ','
  c 103 jacobdam "$(d 20)" "$(d 20)" "post-floor, 20 days, unhandled" ; echo ','
  c 104 jacobdam "$(d 2)"  "$(d 2)"  "post-floor, handled" ; echo ','
  c 105 jacobdam "$(d 2)"  "$(d 2)"  "post-floor, stranger marks it done" ; echo ','
  c 106 jacobdam "$(d 2)"  "$(d 2)"  "post-floor, untagged done" ; echo ','
  c 107 jacobdam "$(d 2)"  "$(d 2)"  "post-floor, prefix of 1070" ; echo ','
  c 1080 jacobdam "$(d 2)" "$(d 2)"  "post-floor, longer id than 108" ; echo ','
  c 109 jacobdam "$(d 2)"  "$(d 2)"  "post-floor, done mid-body only" ; echo ','
  c 110 jacobdam "$(d 2)"  "$(d 2)"  "post-floor, handled with trailing period" pull/9 ; echo ','
  c 111 jacobdam "$(d 2)"  "$(d 2)"  "post-floor, done names other repo" ; echo ','
  c 112 jacobdam "$(d 2)"  "$(d 2)"  "Owner text quoting $T done: in the middle" ; echo ','
  c 113 mallory  "$(d 2)"  "$(d 2)"  "stranger instruction" ; echo ','
  c 114 jacobdam "$(d 2)"  "$(d 2)"  "$T agent comment" ; echo ','
  c 115 jacobdam "$FLOOR"   "$FLOOR"   "created exactly at FLOOR, unhandled" ; echo ','
  c 116 jacobdam "$FLOOR_1" "$FLOOR_1" "created 1 s before FLOOR, not updated since" ; echo ','
  c 117 jacobdam "$(at $((14 * 86400 - 120)))" "$(at $((14 * 86400 - 120)))" "2 min short of WARN_DAYS" ; echo ','
  c 118 jacobdam "$(at $((14 * 86400 + 120)))" "$(at $((14 * 86400 + 120)))" "2 min past WARN_DAYS" ; echo ','
  c 119 jacobdam "$(d 3)"  "$(at 3600)" "handled, then edited after the done reply" ; echo ','
  c 120 jacobdam "$(d 3)"  "$(d 2)"  "edited, then handled" ; echo ','
  c 121 jacobdam "$(d 3)"  "$(at 129600)" "handled, edited, handled again" ; echo ','
  c 122 jacobdam "$(d 2)"  "$(d 2)"  "post-floor, URL on another repo, done names that URL" issues/7 "$O" ; echo ','
  c 123 jacobdam "$(d 2)"  "$(d 2)"  "post-floor, URL on another owner's jpdf3, done names that URL" issues/7 "$M" ; echo ','
  c 124 jacobdam "$(d 2)"  "$(d 2)"  "${SP}$T agent comment after a space" ; echo ','
  c 125 jacobdam "$(d 2)"  "$(d 2)"  "${NL}$T agent comment after a newline" ; echo ','
  c 126 jacobdam "$(d 2)"  "$(d 2)"  "${TB}$T agent comment after a tab" ; echo ','
  c 127 jacobdam "$(d 2)"  "$(d 2)"  "${CR}$T agent comment after a carriage return" ; echo ','
  c 128 jacobdam "$(d 2)"  "$(d 2)"  "${VT}$T agent comment after a vertical tab" ; echo ','
  c 129 jacobdam "$(d 2)"  "$(d 2)"  "${FF}$T agent comment after a form feed" ; echo ','
  # Endorsed bodies (#263 rule 2): issues 8, 10 and 12 are tagged and opened by the owner's
  # account (fx/gql.json: 8 last edited 3 days ago, 10 one day ago, 12 never); 11 is tagged
  # but a stranger's; 7 is an untagged owner issue; pull/9 is a PR.
  c 130 jacobdam "$(d 2)"  "$(d 2)"  "endorses issue 8, edited before" issues/8 ; echo ','
  c 131 jacobdam "$(d 2)"  "$(d 2)"  "endorses issue 10, edited after" issues/10 ; echo ','
  c 132 jacobdam "$(d 1)"  "$(d 1)"  "endorses issue 10 in the second of its edit" issues/10 ; echo ','
  c 133 jacobdam "$(d 2)"  "$(d 2)"  "comment on a stranger's tagged issue" issues/11 ; echo ','
  c 134 jacobdam "$(d 2)"  "$(d 2)"  "endorses issue 12, never edited" issues/12 ; echo ','
  c 135 jacobdam "$(d 2)"  "$(d 2)"  "comment on a PR" pull/9 ; echo ','
  c 142 jacobdam "$(at 1)" "$(at 1)" "endorses issue 10, a day after its edit" issues/10 ; echo ','
  # Done replies (#263 items 4 and 5).
  c 136 jacobdam "$(d 2)"  "$(d 2)"  "done reply posted on another issue" ; echo ','
  c 137 jacobdam "$(d 2)"  "$(d 2)"  "done reply URL runs on into letters" ; echo ','
  c 138 jacobdam "$(d 2)"  "$(d 2)"  "done reply URL runs on into -2" ; echo ','
  c 139 jacobdam "$(d 2)"  "$(d 2)"  "done reply URL followed by a parenthesis" ; echo ','
  c 140 jacobdam "$(d 3)"  "$(d 1)"  "edited in the second of its done reply" ; echo ','
  c 141 jacobdam "$(d 3)"  "$(at 86399)" "edited one second after its done reply" ; echo ','
  c 143 jacobdam "$(d 3)"  "$(at 86401)" "edited one second before its done reply" ; echo ','
  c 144 jacobdam "$(d 2)"  "$(d 2)"  "done reply URL followed by a tab" ; echo ','
  c 145 jacobdam "$(d 2)"  "$(d 2)"  "done reply URL followed by a comma" ; echo ','
  c 146 jacobdam "$(d 2)"  "$(d 2)"  "done reply URL followed by a semicolon" ; echo ','
  c 147 jacobdam "$(d 2)"  "$(d 2)"  "done reply URL followed by a colon" ; echo ','
  c 148 jacobdam "$(d 2)"  "$(d 2)"  "done reply URL followed by an exclamation mark" ; echo ','
  c 149 jacobdam "$(d 2)"  "$(d 2)"  "done reply URL followed by a question mark"
  echo ']['
  c 201 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-104
waiting on owner: nothing" ; echo ','
  c 202 mallory  "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-105" ; echo ','
  c 203 jacobdam "$(d 1)" "$(d 1)" "done: $U/issues/7#issuecomment-106" ; echo ','
  c 204 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-1070" ; echo ','
  c 205 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-108" ; echo ','
  c 206 jacobdam "$(d 1)" "$(d 1)" "$T picked up, see below
$T done: $U/issues/7#issuecomment-109" ; echo ','
  c 207 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/pull/9#issuecomment-110." pull/9 ; echo ','
  c 208 jacobdam "$(d 1)" "$(d 1)" "$T done: https://github.com/other/repo/issues/7#issuecomment-111" ; echo ','
  c 209 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/pull/5#discussion_r301" pull/5 ; echo ','
  c 210 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/pull/5#pullrequestreview-401" pull/5 ; echo ','
  c 217 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-136" issues/8 ; echo ','
  c 218 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-137extra" ; echo ','
  c 219 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-138-2" ; echo ','
  c 221 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-139) and more" ; echo ','
  c 222 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-140" ; echo ','
  c 223 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-141" ; echo ','
  c 224 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-143" ; echo ','
  c 225 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/pull/5#discussion_r311" issues/7 ; echo ','
  c 226 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/pull/5#pullrequestreview-412" pull/5 ; echo ','
  c 227 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/pull/5#pullrequestreview-413" issues/7 ; echo ','
  c 228 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-144	waiting on owner: nothing" ; echo ','
  c 229 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-145, see above" ; echo ','
  c 230 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-146; see above" ; echo ','
  c 231 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-147: see above" ; echo ','
  c 232 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-148!" ; echo ','
  c 233 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-149?" ; echo ','
  c 211 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-119" ; echo ','
  c 212 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-120" ; echo ','
  c 213 jacobdam "$(d 2)" "$(d 2)" "$T done: $U/issues/7#issuecomment-121" ; echo ','
  c 214 jacobdam "$(d 1)" "$(d 1)" "$T done: $U/issues/7#issuecomment-121" ; echo ','
  c 215 jacobdam "$(d 1)" "$(d 1)" "$T done: $O/issues/7#issuecomment-122" ; echo ','
  c 216 jacobdam "$(d 1)" "$(d 1)" "$T done: $M/issues/7#issuecomment-123"
  echo ']'
} >"$work/fx/comments.json"

rc() { # rc ID CREATED BODY [USER] [UPDATED]
  jq -n -c --arg id "$1" --arg c "$2" --arg b "$3" --arg u "${4:-jacobdam}" --arg up "${5:-$2}" \
    '{html_url: ("'"$U"'/pull/5#discussion_r" + $id), pull_request_url: "api/5", path: "a.rs", line: 3,
      user: {login: $u}, created_at: $c, updated_at: $up, body: $b}'
}
{ echo '['; rc 301 "$(d 2)" "handled inline note"; echo ','; rc 302 "$(d 2)" "unhandled inline note"; echo ',';
  rc 303 "$(d 2)" "stranger inline" mallory; echo ',';
  rc 304 "$(d 40)" "pre-floor inline, edited 3 days ago" jacobdam "$(d 3)"; echo ',';
  rc 305 "$(d 40)" "pre-floor inline, not edited"; echo ',';
  rc 306 "$(d 2)" "$T agent inline note"; echo ',';
  rc 307 "$(d 2)" "Owner inline note quoting $T done: mid-body"; echo ',';
  rc 308 "$(d 2)" "${SP}$T agent inline note after a space"; echo ',';
  rc 309 "$(d 2)" "${NL}$T agent inline note after a newline"; echo ',';
  rc 310 "$(d 2)" "${TB}$T agent inline note after a tab"; echo ',';
  rc 311 "$(d 2)" "inline note whose done reply sits on another issue"; echo ']'; } >"$work/fx/rcomments.json"

echo '[{"number":5},{"number":6}]' >"$work/fx/prs.json"
rv() { # rv ID SUBMITTED BODY [STATE] [USER] [UPDATED]
  jq -n -c --arg id "$1" --arg s "$2" --arg b "$3" --arg st "${4:-COMMENTED}" --arg u "${5:-jacobdam}" \
    --arg up "${6:-}" \
    '{html_url: ("'"$U"'/pull/5#pullrequestreview-" + $id), pull_request_url: "api/5", state: $st,
      user: {login: $u}, submitted_at: $s, body: $b}
      + (if $up == "" then {} else {updated_at: $up} end)'
}
{ echo '['; rv 401 "$(d 2)" "handled review"; echo ','; rv 402 "$(d 2)" ""; echo ',';
  rv 405 "$(d 20)" "post-floor review, 20 days, unhandled"; echo ',';
  rv 406 "$(d 2)" "stranger review" CHANGES_REQUESTED mallory; echo ',';
  rv 407 "$(d 2)" "$T agent review"; echo ',';
  rv 408 "$(d 2)" "Owner review quoting $T done: mid-body"; echo ',';
  rv 409 "$(d 2)" "${SP}$T agent review after a space"; echo ',';
  rv 410 "$(d 2)" "${NL}$T agent review after a newline"; echo ',';
  rv 411 "$(d 2)" "${TB}$T agent review after a tab"; echo ',';
  rv 412 "$(d 2)" "handled review, edited after its done reply" COMMENTED jacobdam "$(at 3600)"; echo ',';
  rv 413 "$(d 2)" "review whose done reply sits on another issue"; echo ']'; } >"$work/fx/reviews-5.json"
{ echo '['; rv 403 "$(d 2)" "unhandled review on PR 6"; echo ']['; rv 404 "$(d 2)" "second page review"; echo ']'; } \
  >"$work/fx/reviews-6.json"

# GraphQL issues (#263 rule 2), keyed by number. This fixture is independent of
# fx/issues.json: there, number 7 is a tagged agent issue that the open-issue list must hide;
# here issue 7 is the untagged owner issue that the comment fixtures' default path names.
jq -n -c --arg t "$T" --arg d1 "$(d 1)" --arg d3 "$(d 3)" '{
  "7":  {author: {login: "jacobdam"}, body: "owner issue, untagged", lastEditedAt: $d1},
  "8":  {author: {login: "jacobdam"}, body: ($t + " filed for the owner"), lastEditedAt: $d3},
  "10": {author: {login: "jacobdam"}, body: ("\n" + $t + " filed for the owner"), lastEditedAt: $d1},
  "11": {author: {login: "mallory"}, body: ($t + " a stranger quoting the tag"), lastEditedAt: $d1},
  "12": {author: {login: "jacobdam"}, body: ($t + " filed for the owner"), lastEditedAt: null}}' \
  >"$work/fx/gql.json"

# --- run ------------------------------------------------------------------------------------
run() { PATH="$work/bin:$PATH" FX="$work/fx" "$work/owner-issues.sh" >"$work/out" 2>"$work/err"; }
: >"$work/fx/calls.log"
run; rc_main=$?
if (( rc_main != 0 )); then echo "FAIL setup: exit $rc_main: $(cat "$work/err")"; exit 1; fi
ok "exit 0"

has()  { jq -e --arg u "$U/$1" 'select(.url == $u)' "$work/out" >/dev/null; }
show() { has "$1" && ok "shown: $1 ($2)" || bad "missing: $1 ($2)"; }
hide() { has "$1" && bad "shown: $1 ($2)" || ok "hidden: $1 ($2)"; }
issue() { jq -e --argjson n "$1" 'select(.kind == "issue" and .number == $n)' "$work/out" >/dev/null; }

issue 1 && ok "owner issue quoting the tag mid-body is shown" || bad "owner issue 1 missing"
issue 2 && bad "agent-tagged issue shown" || ok "agent-tagged issue hidden"
issue 3 && bad "stranger issue shown" || ok "stranger issue hidden"
issue 4 && ok "owner issue with null body shown" || bad "owner issue 4 missing"

hide issues/7#issuecomment-101 "pre-floor, outside the 14-day window"
show issues/7#issuecomment-102 "pre-floor, updated inside the window"
show issues/7#issuecomment-103 "post-floor unhandled, 20 days old"
hide issues/7#issuecomment-104 "handled by an owner-account done reply on page 2"
show issues/7#issuecomment-105 "a stranger's done reply does not count"
show issues/7#issuecomment-106 "an untagged done reply does not count"
show issues/7#issuecomment-107 "done for ...-1070 does not handle ...-107"
show issues/7#issuecomment-1080 "done for ...-108 does not handle ...-1080"
show issues/7#issuecomment-109 "done: on a later line does not count"
hide pull/9#issuecomment-110 "done followed by a period"
show issues/7#issuecomment-111 "done naming another repo does not count"
has_url() { jq -e --arg u "$1" 'select(.url == $u)' "$work/out" >/dev/null; }
has_url "$O/issues/7#issuecomment-122" && ok "shown: another repo's URL named by a done reply (repo name)" \
  || bad "missing: another repo's URL named by a done reply (repo name)"
has_url "$M/issues/7#issuecomment-123" && ok "shown: another owner's jpdf3 URL named by a done reply (owner)" \
  || bad "missing: another owner's jpdf3 URL named by a done reply (owner)"
show issues/7#issuecomment-112 "owner comment quoting the tag mid-body is an instruction"
issue 5 && bad "agent issue after a space shown" || ok "agent issue after a space hidden"
issue 6 && bad "agent issue after a newline shown" || ok "agent issue after a newline hidden"
issue 7 && bad "agent issue after a tab shown" || ok "agent issue after a tab hidden"
hide issues/7#issuecomment-124 "agent comment after a space"
hide issues/7#issuecomment-125 "agent comment after a newline"
hide issues/7#issuecomment-126 "agent comment after a tab"
hide issues/7#issuecomment-127 "agent comment after a carriage return"
hide issues/7#issuecomment-128 "agent comment after a vertical tab"
hide issues/7#issuecomment-129 "agent comment after a form feed"
hide pull/5#discussion_r308 "agent review comment after a space"
hide pull/5#discussion_r309 "agent review comment after a newline"
hide pull/5#discussion_r310 "agent review comment after a tab"
hide pull/5#pullrequestreview-409 "agent review after a space"
hide pull/5#pullrequestreview-410 "agent review after a newline"
hide pull/5#pullrequestreview-411 "agent review after a tab"
hide issues/7#issuecomment-113 "stranger comment"
hide issues/7#issuecomment-114 "agent comment"
hide issues/7#issuecomment-201 "the done reply itself"
hide pull/5#discussion_r301 "handled review comment"
show pull/5#discussion_r302 "unhandled review comment"
hide pull/5#discussion_r303 "stranger review comment"
hide pull/5#discussion_r306 "agent-tagged review comment"
hide pull/5#pullrequestreview-406 "stranger review"
hide pull/5#pullrequestreview-407 "agent-tagged review"
show pull/5#discussion_r307 "owner review comment quoting the tag mid-body is an instruction"
show pull/5#pullrequestreview-408 "owner review quoting the tag mid-body is an instruction"
hide pull/5#pullrequestreview-401 "handled review"
hide pull/5#pullrequestreview-402 "review with an empty body"
show pull/5#pullrequestreview-403 "unhandled review on a second PR"
show pull/5#pullrequestreview-404 "review on the second page"
show issues/7#issuecomment-115 "created exactly at FLOOR: kept until handled"
hide issues/7#issuecomment-116 "created 1 s before FLOOR: the old 14-day rule"
show issues/7#issuecomment-117 "unhandled, 2 min short of WARN_DAYS"
show issues/7#issuecomment-118 "unhandled, 2 min past WARN_DAYS"
show issues/7#issuecomment-119 "edited after its done reply"
hide issues/7#issuecomment-120 "edited before its done reply"
hide issues/7#issuecomment-121 "edited between two done replies: the latest one counts"
show pull/5#discussion_r304 "pre-floor review comment edited inside the window"
hide pull/5#discussion_r305 "pre-floor review comment outside the window"
show pull/5#pullrequestreview-405 "post-floor review, 20 days old"

# #263 item 4: a done reply counts only in the conversation its URL names, and only when the URL
# ends at the end of the text, whitespace or . , ; : ! ? )
show issues/7#issuecomment-136 "done reply posted on another issue does not count"
show issues/7#issuecomment-137 "done for ...-137extra does not handle ...-137"
show issues/7#issuecomment-138 "done for ...-138-2 does not handle ...-138"
hide issues/7#issuecomment-139 "done followed by a parenthesis"
hide issues/7#issuecomment-144 "done followed by a tab"
hide issues/7#issuecomment-145 "done followed by a comma"
hide issues/7#issuecomment-146 "done followed by a semicolon"
hide issues/7#issuecomment-147 "done followed by a colon"
hide issues/7#issuecomment-148 "done followed by an exclamation mark"
hide issues/7#issuecomment-149 "done followed by a question mark"
show pull/5#discussion_r311 "review comment's done reply on another issue does not count"
show pull/5#pullrequestreview-413 "review's done reply on another issue does not count"
hide pull/5#discussion_r301 "review comment handled on its PR's conversation"
hide pull/5#pullrequestreview-401 "review handled on its PR's conversation"
# #263 item 5: an edit in the second of the done reply is pending again.
show issues/7#issuecomment-140 "edited in the second of its done reply"
show issues/7#issuecomment-141 "edited one second after its done reply"
hide issues/7#issuecomment-143 "edited one second before its done reply"
# #263 rule 1: a review body is read once; an edit after its done reply is not seen.
hide pull/5#pullrequestreview-412 "review edited after its done reply stays handled"

# #263 rule 2: the endorsement fields, only on comments on tagged issues the owner's account opened.
ef() { jq -c --arg u "$U/$1" 'select(.url == $u)
  | [has("body_edited_after"), .body_edited_after, has("body_last_edited_at"), .body_last_edited_at]' "$work/out"; }
efis() { [[ "$(ef "$1")" == "$2" ]] && ok "endorsement: $1 ($3)" || bad "endorsement: $1 ($3): $(ef "$1")"; }
efis issues/8#issuecomment-130 "[true,false,true,\"$(d 3)\"]" "body edited before the comment"
efis issues/10#issuecomment-131 "[true,true,true,\"$(d 1)\"]" "body edited after the comment"
efis issues/10#issuecomment-132 "[true,true,true,\"$(d 1)\"]" "body edited in the comment's second"
efis issues/10#issuecomment-142 "[true,false,true,\"$(d 1)\"]" "a newer comment endorses the edited body"
efis issues/12#issuecomment-134 "[true,false,true,null]" "body never edited"
efis issues/11#issuecomment-133 "[false,null,false,null]" "a stranger's tagged issue"
efis pull/9#issuecomment-135 "[false,null,false,null]" "a PR's conversation"
efis issues/7#issuecomment-103 "[false,null,false,null]" "an untagged owner issue"
efis pull/5#discussion_r302 "[false,null,false,null]" "a review comment"
efis pull/5#pullrequestreview-403 "[false,null,false,null]" "a review"
g=$(grep '^graphql ' "$work/fx/calls.log")
[[ "$g" == "graphql 7 8 10 11 12 " ]] && ok "one GraphQL query, for the issues of listed comments only" \
  || bad "GraphQL calls: $g"

# Exact records (CX.7): membership alone passes a script that pairs a shown URL with another
# fixture's body, or prints a record twice. Each shown review and review comment appears once,
# with its own body (and a sample of comments and issues); the full output is exactly the expected
# set of URLs and issue numbers; no filtered body leaks.
rec() { # rec PATH BODY
  local got
  got=$(jq -c --arg u "$U/$1" 'select(.url == $u) | .body' "$work/out")
  [[ "$got" == "$(jq -n -c --arg b "$2" '$b')" ]] && ok "record: $1 has its own body, once" \
    || bad "record: $1 bodies: $got"
}
rec issues/7#issuecomment-102 "old pre-floor, edited 3 days ago"
rec issues/7#issuecomment-103 "post-floor, 20 days, unhandled"
rec issues/7#issuecomment-105 "post-floor, stranger marks it done"
rec issues/7#issuecomment-112 "Owner text quoting $T done: in the middle"
rec issues/7#issuecomment-203 "done: $U/issues/7#issuecomment-106"
ib() { jq -c --argjson n "$1" 'select(.kind == "issue" and .number == $n) | .body' "$work/out"; }
[[ "$(ib 1)" == "$(jq -n -c --arg b "Please do X. Reply with \`$T done: <url>\`." '$b')" ]] \
  && ok "record: issue 1 has its own body, once" || bad "record: issue 1 bodies: $(ib 1)"
[[ "$(ib 4)" == null ]] && ok "record: issue 4 keeps its null body, once" || bad "record: issue 4 bodies: $(ib 4)"
rec pull/5#discussion_r302 "unhandled inline note"
rec pull/5#discussion_r304 "pre-floor inline, edited 3 days ago"
rec pull/5#discussion_r307 "Owner inline note quoting $T done: mid-body"
rec pull/5#pullrequestreview-403 "unhandled review on PR 6"
rec pull/5#pullrequestreview-404 "second page review"
rec pull/5#pullrequestreview-405 "post-floor review, 20 days, unhandled"
rec pull/5#pullrequestreview-408 "Owner review quoting $T done: mid-body"
want=$(for u in issues/7#issuecomment-{102,103,105,106,107,1080,109,111,112,115,117,118,119,203} \
  issues/7#issuecomment-{136,137,138,140,141} issues/8#issuecomment-130 \
  issues/10#issuecomment-{131,132,142} issues/11#issuecomment-133 issues/12#issuecomment-134 \
  pull/9#issuecomment-135 pull/5#discussion_r{302,304,307,311} \
  pull/5#pullrequestreview-{403,404,405,408,413}; do echo "$U/$u"; done
  echo "$O/issues/7#issuecomment-122"; echo "$M/issues/7#issuecomment-123"; echo "issue 1"; echo "issue 4")
got=$(jq -r 'if .kind == "issue" then "issue \(.number)" else .url end' "$work/out")
[[ "$(sort <<<"$got")" == "$(sort <<<"$want")" ]] && ok "output is exactly the $(wc -l <<<"$want" | tr -d ' ') expected records" \
  || bad "output records differ: $(diff <(sort <<<"$want") <(sort <<<"$got") | tr '\n' ' ')"
leak=$(jq -r 'select((.body // "") | test("agent (issue|comment|inline note|review)|stranger (instruction|inline|review)|do evil")) | .url // .number' \
  "$work/out")
[[ -z "$leak" ]] && ok "no agent or stranger body in the output" || bad "filtered bodies shown: $leak"

k() { jq -r --arg u "$U/$1" 'select(.url == $u) | .kind' "$work/out"; }
[[ "$(k pull/5#discussion_r302)" == review_comment ]] && ok "kind review_comment" || bad "kind of r302"
[[ "$(k pull/5#pullrequestreview-403)" == review ]] && ok "kind review" || bad "kind of 403"
[[ "$(k issues/7#issuecomment-103)" == comment ]] && ok "kind comment" || bad "kind of 103"

st() { jq -r --arg u "$U/$1" 'select(.url == $u) | .stale' "$work/out"; }
[[ "$(st issues/7#issuecomment-103)" == true ]] && ok "20-day unhandled is stale" || bad "103 stale=$(st issues/7#issuecomment-103)"
[[ "$(st issues/7#issuecomment-105)" == false ]] && ok "2-day unhandled is not stale" || bad "105 stale"
[[ "$(st issues/7#issuecomment-102)" == false ]] && ok "pre-floor is never stale" || bad "102 stale"
[[ "$(st issues/7#issuecomment-115)" == true ]] && ok "created at FLOOR, 30 days, is stale" || bad "115 stale"
[[ "$(st issues/7#issuecomment-117)" == false ]] && ok "2 min short of WARN_DAYS is not stale" || bad "117 stale"
[[ "$(st issues/7#issuecomment-118)" == true ]] && ok "2 min past WARN_DAYS is stale" || bad "118 stale"
[[ "$(st pull/5#pullrequestreview-405)" == true ]] && ok "20-day review is stale" || bad "405 stale"
[[ "$(st pull/5#pullrequestreview-403)" == false ]] && ok "2-day review is not stale" || bad "403 stale"
[[ "$(st pull/5#discussion_r304)" == false ]] && ok "pre-floor review comment is never stale" || bad "r304 stale"
for u in issues/7#issuecomment-103 issues/7#issuecomment-115 issues/7#issuecomment-118 pull/5#pullrequestreview-405; do
  if grep -qx "owner-issues: unhandled owner comment older than 14 days: $U/$u" "$work/err"; then
    ok "stderr warns about $u"; else bad "no stale warning for $u: $(cat "$work/err")"; fi
done
(( $(grep -c . "$work/err") == 4 )) && ok "exactly four warnings" || bad "warnings: $(cat "$work/err")"

# Fetch window: since = FLOOR (30 days ago), the earlier of FLOOR and 14 days ago.
grep -qx "repos/jacobdam/jpdf3/issues/comments?since=$FLOOR&per_page=100" "$work/fx/calls.log" \
  && ok "comments fetched from FLOOR" || bad "comments since: $(grep comments "$work/fx/calls.log")"
grep -qx "repos/jacobdam/jpdf3/pulls/comments?since=$FLOOR&per_page=100" "$work/fx/calls.log" \
  && ok "review comments fetched from FLOOR" || bad "review comments since: $(grep pulls/comments "$work/fx/calls.log")"

# Every failing call fails the script (no silent gaps).
for f in issues comments rcomments prs reviews-5 reviews-6 graphql; do
  FAIL_ON=$f run; r=$?
  if (( r != 0 )) && grep -q "fake gh: HTTP 502" "$work/err"; then ok "fails when $f fails (rc $r)"
  else bad "rc $r when $f fails: $(cat "$work/err")"; fi
done

# A GraphQL reply without an issue the query asked for fails the script (#263 rule 2).
GQL_DROP=12 run; r=$?
if (( r != 0 )) && grep -q "issue 12 missing from the GraphQL reply" "$work/err"; then
  ok "fails when the GraphQL reply leaves out an issue (rc $r)"
else bad "rc $r when the GraphQL reply leaves out issue 12: $(cat "$work/err")"; fi

# No listed conversation comment on an issue: no GraphQL query. Only PR 9's comment 135 and
# replies remain.
mkdir -p "$work/fx3" && cp "$work/fx/"*.json "$work/fx3/" || exit 2
jq -c '[.[] | select(.html_url | test("/pull/"))]' "$work/fx/comments.json" | jq -s -c 'add' \
  >"$work/fx3/comments.json" || exit 2
: >"$work/fx3/calls.log"
if PATH="$work/bin:$PATH" FX="$work/fx3" "$work/owner-issues.sh" >"$work/out3" 2>/dev/null; then
  grep -q '^graphql' "$work/fx3/calls.log" && bad "GraphQL queried with no issue comment listed" \
    || ok "no GraphQL query when no issue comment is listed"
  jq -e --arg u "$U/pull/9#issuecomment-135" 'select(.url == $u)' "$work/out3" >/dev/null \
    && ok "PR comment still listed without the query" || bad "PR comment 135 missing in the no-query run"
else bad "no-query run failed"; fi

# A FLOOR later than 14 days ago: the fetch starts 14 days ago instead.
sed "s/^FLOOR=\"$FLOOR\"\$/FLOOR=\"$(d 1)\"/" "$work/owner-issues.sh" >"$work/o2.sh" && chmod +x "$work/o2.sh"
: >"$work/fx/calls.log"
PATH="$work/bin:$PATH" FX="$work/fx" "$work/o2.sh" >"$work/out2" 2>/dev/null
grep -q "issues/comments?since=$(d 14 | cut -c1-10)" "$work/fx/calls.log" \
  && ok "fetch starts 14 days ago when FLOOR is later" || bad "since with late FLOOR: $(cat "$work/fx/calls.log")"
jq -e --arg u "$U/issues/7#issuecomment-103" 'select(.url == $u)' "$work/out2" >/dev/null \
  && bad "pre-FLOOR comment 20 days old shown under the 14-day rule" || ok "pre-FLOOR rule drops a 20-day-old comment"

echo "passed $pass, failed $fail"
(( fail == 0 ))
