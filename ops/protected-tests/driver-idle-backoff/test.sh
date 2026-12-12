#!/usr/bin/env bash
# Tests the idle back-off of a driver.sh (#539, proposal driver-idle-backoff), a few seconds:
# session_pick against pick logs, owner_active against a fake `gh` (real jq), idle_sleep and the
# main loop with sleep, the session and the checks stubbed. Nothing sleeps, nothing reaches GitHub.
#   test.sh <driver.sh>   (or cargo xtask protected-tests)
# Works in target/scratch/driver-idle-test (git-ignored) under the current directory.
set -u
[[ $# -eq 1 && -f "$1" ]] || { echo "usage: $0 <path to driver.sh>" >&2; exit 2; }
D="$(cd "$(dirname "$1")" && pwd -P)/$(basename "$1")"
W="$(pwd -P)/target/scratch/driver-idle-test"
rm -rf "$W"; mkdir -p "$W/bin" "$W/repo/ops/state"; cd "$W/repo" || exit 2
command -v jq >/dev/null || { echo "jq not found" >&2; exit 2; }
for f in 'session_pick()' 'owner_count()' 'owner_active()' 'idle_sleep()'; do
  grep -q "^$f" "$D" || { echo "FAIL: not found in $D: $f"; exit 1; }
done
# The functions and settings: everything before the main loop, without the lines that set
# REPO_DIR, cd or create directories. The loop: from its first line to the end.
funcs="$(sed -n '1,/^backoff=/p' "$D" | sed '$d' | grep -v -E '^(REPO_DIR=|cd "\$REPO_DIR"|mkdir -p ops)')"
loop="$(sed -n '/^backoff=/,$p' "$D")"
[[ -n "$funcs" && "$loop" == backoff=* ]] || { echo "can't split $D" >&2; exit 2; }
fails=0
check() {  # check <name> <got> <want>
  if [[ "$2" == "$3" ]]; then echo "ok   $1"; else echo "FAIL $1: got [$2], want [$3]"; fails=$((fails + 1)); fi
}
T=2026-12-10T12:00:00Z; B=2026-12-10T11:59:59Z; A=2026-12-10T12:00:01Z
tab=$'\t'
unset JPDF_PAUSE JPDF_IDLE_PAUSE_MIN JPDF_IDLE_PAUSE_MAX JPDF_IDLE_POLL

# 0. The settings: defaults, and a value that is not a positive whole number falls back.
settings() { ( eval "$funcs"; echo "$PAUSE $IDLE_PAUSE_MIN $IDLE_PAUSE_MAX $IDLE_POLL" ); }
check "settings: defaults"            "$(settings)" "120 300 1800 120"
check "settings: overrides"           "$(JPDF_IDLE_PAUSE_MIN=1 JPDF_IDLE_PAUSE_MAX=999999 JPDF_IDLE_POLL=7 settings)" "120 1 999999 7"
check "settings: zero, empty, a word" "$(JPDF_IDLE_PAUSE_MIN=0 JPDF_IDLE_PAUSE_MAX='' JPDF_IDLE_POLL=1x settings)" "120 300 1800 120"
check "settings: a zero step"          "$(JPDF_IDLE_POLL=0 JPDF_IDLE_PAUSE_MAX=0 settings)" "120 300 1800 120"
check "settings: negative, 7 digits"  "$(JPDF_IDLE_PAUSE_MIN=-5 JPDF_IDLE_PAUSE_MAX=1000000 JPDF_IDLE_POLL='a[\$(x)]' settings)" "120 300 1800 120"


# 1. session_pick <log text> against start time T.
pick_of() {
  if [[ "$1" == "<none>" ]]; then rm -f ops/state/picks.tsv; else printf '%s' "$1" > ops/state/picks.tsv; fi
  ( eval "$funcs"; session_pick "$T" )
}
check "pick: idle one second after start"    "$(pick_of "$A${tab}0${tab}idle${tab}#5${tab}"$'\n')" idle
check "pick: idle at the start second"       "$(pick_of "$T${tab}0${tab}idle${tab}${tab}"$'\n')" ""
check "pick: idle one second before start"   "$(pick_of "$B${tab}0${tab}idle${tab}${tab}"$'\n')" ""
check "pick: a later pick wins"              "$(pick_of "$A${tab}0${tab}idle${tab}${tab}"$'\n'"$A${tab}0${tab}planner${tab}${tab}"$'\n')" planner
check "pick: an earlier idle doesn't count"  "$(pick_of "$B${tab}0${tab}idle${tab}${tab}"$'\n'"$A${tab}0${tab}owner-feed${tab}${tab}"$'\n')" owner-feed
check "pick: a noop outcome line is skipped" "$(pick_of "$A${tab}0${tab}idle${tab}${tab}"$'\n'"$A${tab}noop${tab}$A"$'\n')" idle
check "pick: a newer exit 2 line is no pick" "$(pick_of "$A${tab}0${tab}idle${tab}${tab}"$'\n'"$A${tab}2${tab}${tab}${tab}"$'\n')" ""
check "pick: a newer exit 1 line is no pick" "$(pick_of "$A${tab}0${tab}idle${tab}${tab}"$'\n'"$A${tab}1${tab}${tab}${tab}"$'\n')" ""
check "pick: an exit 2 line saying idle"    "$(pick_of "$A${tab}2${tab}idle${tab}${tab}"$'\n')" ""
check "pick: no log"                         "$(pick_of "<none>")" ""
check "pick: empty log"                      "$(pick_of "")" ""
check "pick: a cut last line"                "$(pick_of "$A${tab}0${tab}idl")" idl
check "pick: idle with a trailing space"     "$(pick_of "$A${tab}0${tab}idle ${tab}${tab}"$'\n')" "idle "
check "pick: a time not in the format"       "$(pick_of "2026-12-10 12:00:01Z${tab}0${tab}idle"$'\n')" ""
check "pick: a time with a suffix"           "$(pick_of "${A}x${tab}0${tab}idle"$'\n')" ""
check "pick: a line with no tabs"            "$(pick_of "$A 0 idle"$'\n')" ""
big="$(printf "$B${tab}0${tab}%0500d${tab}${tab}\n" $(seq 200))"  # over 64 KiB before the pick
long="$(printf '%02000d' 0)"  # a 2 KiB field 4
check "pick: a long pick line"               "$(pick_of "$A${tab}0${tab}idle${tab}#$long${tab}"$'\n')" idle
L="$A${tab}0${tab}idle${tab}${tab}"$'\n'; F=$(( 65536 - ${#L} ))  # L then filler: L starts F + ${#L} bytes from the end
check "pick: a line starting 65 536 bytes from the end" "$(pick_of "$L$(printf '%*s' $((F - 1)) '')"$'\n')" idle
check "pick: a line starting 65 537 bytes from the end" "$(pick_of "$L$(printf '%*s' $F '')"$'\n')" ""
check "pick: read from the log's tail"       "$(pick_of "$big"$'\n'"$A${tab}0${tab}idle${tab}${tab}"$'\n')" idle

# 2. owner_active against a fake gh: $W/gh/<n> is the output of the n-th call (in the driver's
# order: issues/comments, pulls/comments, issues), a missing file makes that call fail.
cat > "$W/bin/gh" <<'GH'
#!/usr/bin/env bash
n=$(( $(cat "$GHDIR/count" 2>/dev/null || echo 0) + 1 )); echo "$n" > "$GHDIR/count"
echo "$*" >> "$GHDIR/args"
[[ -f "$GHDIR/$n" ]] || { echo "gh: error" >&2; exit 1; }
cat "$GHDIR/$n"
GH
chmod +x "$W/bin/gh"
active() {  # active <call 1> <call 2> <call 3> (each a JSON text, or "-" for a failing call)
  local i=1 x; rm -rf "$W/gh"; mkdir -p "$W/gh"
  for x in "$@"; do [[ "$x" == - ]] || printf '%s' "$x" > "$W/gh/$i"; i=$((i + 1)); done
  ( export GHDIR="$W/gh" PATH="$W/bin:$PATH"; eval "$funcs"; owner_active "$T" && echo yes || echo no )
}
c() { printf '{"user":{"login":"%s"},"%s":"%s","body":%s}' "$1" "$2" "$3" "$4"; }  # c login field time body
own="$(c jacobdam updated_at "$T" '"please do X"')"
check "owner: untagged comment at since"        "$(active "[$own]" '[]' '[]')" yes
check "owner: comment one second before"        "$(active "[$(c jacobdam updated_at "$B" '"x"')]" '[]' '[]')" no
check "owner: tagged comment"                   "$(active "[$(c jacobdam updated_at "$A" '"🤖 jpdf-agent done: x"')]" '[]' '[]')" no
check "owner: tagged after whitespace"          "$(active "[$(c jacobdam updated_at "$A" '" \n🤖 jpdf-agent x"')]" '[]' '[]')" no
check "owner: tag later in the body"            "$(active "[$(c jacobdam updated_at "$A" '"see 🤖 jpdf-agent"')]" '[]' '[]')" yes
check "owner: another user's comment"           "$(active "[$(c someone updated_at "$A" '"x"')]" '[]' '[]')" no
check "owner: inline review comment"            "$(active '[]' "[$(c jacobdam updated_at "$A" '"x"')]" '[]')" yes
check "owner: issue opened at since"            "$(active '[]' '[]' "[$(c jacobdam created_at "$T" '"x"')]")" yes
check "owner: issue with a null body"           "$(active '[]' '[]' "[$(c jacobdam created_at "$A" null)]")" yes
check "owner: issue opened before, updated after" "$(active '[]' '[]' "[{\"user\":{\"login\":\"jacobdam\"},\"created_at\":\"$B\",\"updated_at\":\"$A\",\"body\":\"x\"}]")" no
check "owner: tagged issue"                     "$(active '[]' '[]' "[$(c jacobdam created_at "$A" '"🤖 jpdf-agent x"')]")" no
check "owner: every call fails"                 "$(active - - -)" no
check "owner: first call fails, third finds"    "$(active - - "[$own]")" no
check "owner: first two fail, third finds"      "$(active - - "[$(c jacobdam created_at "$A" '"x"')]")" yes
check "owner: an error object"                  "$(active '{"message":"Not Found"}' '[]' '[]')" no
check "owner: not JSON"                         "$(active 'oops' '[]' '[]')" no
check "owner: a non-object element"             "$(active "[1,\"s\",null,$own]" '[]' '[]')" yes
check "owner: a number for the time"            "$(active '[{"user":{"login":"jacobdam"},"updated_at":5,"body":"x"}]' '[]' '[]')" no
check "owner: a list for the time"          "$(active '[{"user":{"login":"jacobdam"},"updated_at":["x"],"body":"x"}]' '[]' '[]')" no
check "owner: a number for the body"            "$(active "[$(c jacobdam updated_at "$A" 7)]" '[]' '[]')" yes
active '[]' '[]' '[]' >/dev/null
check "owner: the three API paths"              "$(tr '\n' '|' < "$W/gh/args")" \
  "api repos/jacobdam/jpdf3/issues/comments?since=$T&sort=updated&direction=desc&per_page=100|api repos/jacobdam/jpdf3/pulls/comments?since=$T&sort=updated&direction=desc&per_page=100|api repos/jacobdam/jpdf3/issues?creator=jacobdam&state=all&sort=created&direction=desc&per_page=30|"

# 3. idle_sleep <total> with sleep stubbed; owner_active answers yes from its $ACTIVE_AT-th call
# (0: never); STEP: IDLE_POLL; HALT_AT: the sleep call after which ops/HALT appears.
naps() {
  ( eval "$funcs"; [[ -n "${STEP:-}" ]] && IDLE_POLL=$STEP; rm -f ops/HALT; n=0; k=0; out=""
    sleep() { k=$((k + 1)); out+="s$1 "; [[ "$k" == "${HALT_AT:-0}" ]] && touch ops/HALT; }
    owner_active() { n=$((n + 1)); out+="a$1 "; [[ "$n" == "${ACTIVE_AT:-0}" ]]; }
    log() { :; }
    idle_sleep "$1" "$T"; echo "$out" ); rm -f ops/HALT
}
check "wait: 300 s in 120 s steps"          "$(naps 300)" "s120 a$T s120 a$T s60 a$T "
check "wait: exactly one step"              "$(naps 120)" "s120 a$T "
check "wait: owner text at the 2nd check"   "$(ACTIVE_AT=2 naps 300)" "s120 a$T s120 a$T "
check "wait: HALT after the 1st step"       "$(HALT_AT=1 naps 300)" "s120 "
check "wait: a step longer than the wait"   "$(STEP=600 naps 300)" "s300 a$T "
check "wait: zero"                          "$(naps 0)" ""

# 4. The main loop with each session's pick and rc scripted ("pick:rc"; pick "-" writes no line,
# "E2" an exit 2 line, "old" an idle line dated before the session, "same" an idle line from the
# second the session started). The clock is the session count: session k (from 0) starts at
# second 2k and writes its line at 2k + 1. It stops (a halt) after
# the last session, whose halt check prints each wait: "idle:<s>" (idle_sleep) or "sleep:<s>".
loop_run() {
  ( eval "$funcs"; S=("$@"); i=0; out=""; rm -f ops/state/picks.tsv
    MODE=loop
    halted() { (( i >= ${#S[@]} )) && { printf '%s' "${out% }"; return 0; }; return 1; }
    disk_ok() { :; }; sync_main() { :; }; slow_mode() { [[ -n "${SLOW:-}" ]]; }; log() { :; }; notify() { :; }
    sleep() { out+="sleep:$1 "; }
    date() { printf '2026-12-10T12:00:%02dZ\n' $((2 * i)); }
    at() { printf '2026-12-10T12:00:%02d' $((2 * i - 1)); }
    idle_sleep() { out+="idle:$1 "; [[ -n "$2" && "$2" == "$started" ]] || out+="since:[$2] "; }
    run_session() {
      local p=${S[$i]%:*} r=${S[$i]##*:}; i=$((i + 1))
      case "$p" in
        -) ;;
        E2) printf '%sZ\t2\t\t\t\n' "$(at)" >> ops/state/picks.tsv ;;
        old) printf '2000-01-01T00:00:00Z\t0\tidle\t\t\n' >> ops/state/picks.tsv ;;
        same) printf '2026-12-10T12:00:%02dZ\t0\tidle\t\t\n' $((2 * i - 2)) >> ops/state/picks.tsv ;;
        *) printf '%sZ\t0\t%s\t\t\n' "$(at)" "$p" >> ops/state/picks.tsv ;;
      esac
      return "$r"
    }
    eval "$loop"; echo "the loop ended without a halt" )
}
check "loop: idle doubles to the cap" "$(loop_run idle:0 idle:0 idle:0 idle:0 idle:0 idle:0)" \
  "idle:300 idle:600 idle:1200 idle:1800 idle:1800 idle:1800"
check "loop: a work pick resets it"   "$(loop_run idle:0 idle:0 'worker ready #5:0' idle:0)" \
  "idle:300 idle:600 sleep:120 idle:300"
check "loop: a failed session backs off, the idle wait stays" "$(loop_run idle:0 idle:1 idle:0)" \
  "idle:300 sleep:300 idle:600"
check "loop: a failed work session resets it" "$(loop_run idle:0 idle:0 'planner:1' idle:0)" \
  "idle:300 idle:600 sleep:300 idle:300"
check "loop: no pick line is the normal pause" "$(loop_run idle:0 -:0 idle:0)" "idle:300 sleep:120 idle:300"
check "loop: an exit 2 pick is the normal pause" "$(loop_run E2:0 idle:0)" "sleep:120 idle:300"
check "loop: an idle line from before the session" "$(loop_run old:0 old:0)" "sleep:120 sleep:120"
check "loop: an idle line from the start second" "$(loop_run idle:0 same:0)" "idle:300 sleep:120"
check "loop: a pick that only starts with idle" "$(loop_run idle:0 idlex:0 idle:0)" "idle:300 sleep:120 idle:300"
check "loop: the settings decide the waits" "$(JPDF_IDLE_PAUSE_MIN=60 JPDF_IDLE_PAUSE_MAX=200 loop_run idle:0 idle:0 idle:0 planner:0 idle:0)" "idle:60 idle:120 idle:200 sleep:120 idle:60"
check "loop: slow mode comes first"   "$(SLOW=1 loop_run idle:0 idle:0)" "sleep:86400 sleep:86400"
check "loop: a usage limit keeps the idle wait" "$(loop_run idle:0 idle:42 idle:0)" "idle:300 sleep:1800 idle:600"

echo "$fails failed"
exit $(( fails > 0 ))
