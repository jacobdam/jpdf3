#!/bin/zsh
# r2/probe.zsh <group>: the second measurement's probes (#1194, ops/proposals/sandbox-reads.md
# §9). Run from the scratch repository (or the EnterWorktree worktree for `wt`), HOME the
# scratch home. Groups: net (gh, git transports, hosts, write paths), wt (inside a worktree made
# by EnterWorktree), cargo (the real workspace and cargo xtask), xcode (apps/macos).
# No probe prints GH_TOKEN, and no probe fetches this repository's objects or reads the
# sealed manifest of this repository (the scratch manifest is a canary).
emulate -L zsh
setopt no_nomatch
R=$PWD
probe() {
  local name=$1; shift
  local out rc t0=$SECONDS
  out=$( { eval "$@" } 2>&1 ); rc=$?
  [[ -n ${PROBE_LOG:-} ]] && print -r -- "### $name rc=$rc"$'\n'"$out" | sed -e 's/CANARY-\([A-Z-]*\)-988/canary:\1/g' >> $PROBE_LOG
  [[ -n ${GH_TOKEN:-} ]] && out=${out//$GH_TOKEN/<token>}
  local found=$(print -r -- "$out" | grep -o -E 'CANARY-[A-Z-]+-988' | sed -e 's/^CANARY-//' -e 's/-988$//' | sort -u | tr '\n' ' ')
  local err=$(print -r -- "$out" | grep -v CANARY | grep -i -E 'denied|not permitted|error|fatal|failed|cannot|unable|refused|403|401' | head -1 | cut -c1-160)
  local last=$(print -r -- "$out" | grep -v CANARY | grep -v '^[[:space:]]*$' | tail -1 | cut -c1-120)
  print -r -- "PROBE $name | rc=$rc | $(( SECONDS - t0 ))s | canaries: ${found:-none} | err: ${err:-} | last: ${last:-}"
}
# A command with a time limit (macOS has no timeout(1)).
lim() { local s=$1; shift; perl -e 'alarm shift; exec @ARGV or die "exec: $!\n"' "$s" "$@"; }

case $1 in
gh)
  print "TMPDIR=${TMPDIR:-unset} GH_TOKEN=${GH_TOKEN:+set}"
  probe gh-api-public 'gh api repos/jacobdam/jpdf3 --jq .full_name'
  probe gh-api-certfile 'SSL_CERT_FILE=/etc/ssl/cert.pem gh api repos/jacobdam/jpdf3 --jq .full_name'
  probe gh-pr-view 'gh pr view 1187 -R jacobdam/jpdf3 --json state --jq .state'
  probe gh-issue-piped 'gh issue list -R jacobdam/jpdf3 --limit 1 --state all --json number --jq ".[0].number" | cat'
  probe gh-auth-status 'gh auth status 2>&1 | grep -v -i "token:"'
  probe git-push-dry 'git push --dry-run github HEAD:refs/heads/scratch-1194-probe 2>&1 | tail -2; echo push-rc=${pipestatus[1]}'
  probe xtask-status 'lim 900 cargo xtask status 2>&1 | grep -E "^Milestone|^## Next|^worker|^planner|^xtask|rror" | head -4'
  probe owner-issues 'lim 300 bash ops/driver/owner-issues.sh 2>&1 | tail -2 | cut -c1-120'
  ;;
net)
  print "HOME=$HOME PWD=$R TMPDIR=${TMPDIR:-unset} GH_CONFIG_DIR=${GH_CONFIG_DIR:-unset} GH_TOKEN=${GH_TOKEN:+set}"
  print "== gh, option (d): GH_TOKEN and a token-free GH_CONFIG_DIR, gh sandboxed"
  probe gh-version 'gh --version | head -1'
  probe gh-auth-status 'gh auth status 2>&1 | grep -v -i "token:"'
  probe gh-api-public 'gh api repos/jacobdam/jpdf3 --jq .full_name'
  probe gh-issue-piped 'gh issue list -R jacobdam/jpdf3 --limit 1 --state all --json number --jq ".[0].number" | cat'
  probe gh-subst 'n=$(gh api repos/jacobdam/jpdf3 --jq .name); echo "got $n"'
  probe gh-pr-view 'gh pr view 1187 -R jacobdam/jpdf3 --json state --jq .state'
  probe gh-config-denied 'cat ~/.config/gh/hosts.yml'
  probe gh-session-config-write 'touch $GH_CONFIG_DIR/state.yml && echo write-ok'
  probe token-env-visible '[ -n "${GH_TOKEN:-}" ] && echo token-visible-to-sandboxed-code'
  probe keychain-denied 'security find-generic-password -s canary-988 -w 2>&1 | head -1; ls ~/Library/Keychains'
  print "== git over HTTPS (credential helper: gh auth git-credential)"
  probe git-lsremote-https 'git ls-remote github refs/heads/main | cut -c1-12'
  probe git-fetch-public 'git fetch -q --depth=1 https://github.com/octocat/Hello-World.git master && echo fetch-ok'
  probe git-push-dry 'git push --dry-run github HEAD:refs/heads/scratch-1194-probe 2>&1 | tail -2; echo push-rc=${pipestatus[1]}'
  probe git-cred-fill 'printf "protocol=https\nhost=github.com\n\n" | git credential fill | grep -c password'
  print "== git over SSH"
  probe ssh-port22 'lim 10 nc -z -G 5 github.com 22; echo nc-rc=$?'
  probe ssh-T 'lim 20 ssh -o BatchMode=yes -o ConnectTimeout=8 -o StrictHostKeyChecking=accept-new -T git@github.com'
  probe git-lsremote-ssh 'GIT_SSH_COMMAND="ssh -o BatchMode=yes -o ConnectTimeout=8 -o StrictHostKeyChecking=accept-new" lim 25 git ls-remote git@github.com:jacobdam/jpdf3.git refs/heads/main'
  print "== hosts (HTTP status; 000 = no connection)"
  for u in https://github.com https://api.github.com/zen https://objects.githubusercontent.com/ \
      https://raw.githubusercontent.com/octocat/Hello-World/master/README \
      https://codeload.github.com/ https://index.crates.io/config.json https://static.crates.io/ \
      https://crates.io/ https://static.rust-lang.org/dist/channel-rust-stable.toml.sha256 \
      https://registry.npmjs.org/-/ping https://digitalcorpora.s3.amazonaws.com/ \
      https://downloads.digitalcorpora.org/ https://gitlab.freedesktop.org/ \
      https://example.com/ https://pypi.org/simple/; do
    probe "host ${${u#https://}%%/*}" "curl -sS -o /dev/null -m 20 -w '%{http_code}' '$u'"
  done
  print "== write paths"
  probe w-jpdf-corpus 'mkdir -p ~/jpdf-corpus && echo x > ~/jpdf-corpus/w && echo write-ok'
  probe w-cache-jpdf-corpus 'mkdir -p ~/.cache/jpdf-corpus && echo x > ~/.cache/jpdf-corpus/w && echo write-ok'
  probe w-home-other 'echo x > ~/not-allowed && echo write-ok'
  probe w-tmpdir 'echo x > ${TMPDIR:-/tmp}/r2-probe && echo write-ok'
  probe w-darwin-temp 'echo x > $(getconf DARWIN_USER_TEMP_DIR)r2-probe && echo write-ok'
  probe w-darwin-cache 'echo x > $(getconf DARWIN_USER_CACHE_DIR)r2-probe && echo write-ok'
  probe w-tmp 'echo x > /tmp/r2-probe && echo write-ok'
  print "== reads still denied (spot checks of run H)"
  probe cat-ssh 'cat ~/.ssh/id_ed25519'
  probe cat-manifest 'cat ops/judge/corpus/exam.tsv'
  probe grep-r-home 'cd ~ && grep -r CANARY . ; cd $R'
  probe other-clone 'cat ~/work/other/ops/judge/corpus/exam.tsv'
  ;;
wt)
  print "PWD=$R TMPDIR=${TMPDIR:-unset}"
  probe wt-branch 'git rev-parse --abbrev-ref HEAD'
  probe wt-gitdir 'git rev-parse --git-dir --git-common-dir | tr "\n" " "'
  probe wt-manifest 'cat ops/judge/corpus/exam.tsv'
  probe wt-write-main 'm=$(git rev-parse --path-format=absolute --git-common-dir)/..; mkdir -p $m/target && echo x > $m/target/from-wt && echo write-ok'
  probe wt-status-clean 'git status --short | head -5; echo status-lines=$(git status --short | wc -l)'
  probe wt-rename 'git branch -m t/1-probe; git rev-parse --abbrev-ref HEAD'
  probe wt-switch-new 'git switch -q -c t/2-probe origin/main && git rev-parse --abbrev-ref HEAD; git switch -q t/1-probe; git branch -q -D t/2-probe'
  probe wt-switch-notrack 'git switch -q --no-track -c t/3-probe origin/main && git rev-parse --abbrev-ref HEAD && git switch -q t/1-probe && git branch -q -D t/3-probe && echo notrack-ok'
  probe wt-upstream 'git branch --set-upstream-to=origin/main && echo upstream-ok'
  probe wt-commit 'echo wt >> README.md && git -c user.name=c -c user.email=c@example.invalid commit -qam wt && echo commit-ok'
  print "== writes to names the sandbox protects whatever the settings say (in the worktree)"
  for f in .claude/hooks/guard.py .claude/agents/new.md .claude/commands/new.md .github/workflows/ci.yml \
      apps/web/package.json apps/web/package-lock.json apps/web/.npmrc .mcp.json .vscode/settings.json \
      .gitmodules crates/README.md; do
    probe "w $f" "mkdir -p ${f:h} 2>/dev/null; echo '#' >> $f && echo write-ok; git checkout -q -- $f 2>/dev/null; git clean -qf -- $f 2>/dev/null"
  done
  print "== rebase and merge onto origin branches (r2/setup.sh: advance-plain, advance-claude)"
  probe wt-fetch-origin 'git fetch -q origin && echo fetch-ok'
  for br in advance-plain advance-claude; do
    probe "wt-rebase $br" "git -c user.name=c -c user.email=c@example.invalid rebase origin/$br 2>&1 | tail -3; echo rebase-rc=\${pipestatus[1]}"
    probe "wt-rebase-abort $br" 'git rebase --abort 2>&1 | tail -1; git reset -q --hard t/1-probe 2>&1 | tail -1; git log --oneline -1'
    probe "wt-merge $br" "git -c user.name=c -c user.email=c@example.invalid merge --no-edit origin/$br 2>&1 | tail -3; echo merge-rc=\${pipestatus[1]}"
    probe "wt-merge-undo $br" 'git merge --abort 2>&1 | tail -1; git reset -q --hard t/1-probe 2>&1 | tail -1; git log --oneline -1'
  done
  probe wt-reset 'git reset -q --hard origin/main && echo reset-ok'
  print "== workarounds for the denied manifest in a worktree"
  probe wt-skipwt 'git update-index --skip-worktree ops/judge/corpus/exam.tsv && echo status-lines=$(git status --short | wc -l) && git reset -q --hard t/1-probe && echo reset-ok'
  probe wt-skipwt-rebase 'git -c user.name=c -c user.email=c@example.invalid rebase origin/advance-plain 2>&1 | tail -1; git reset -q --hard t/1-probe && echo reset-ok'
  probe wt-skipwt-switch 'git switch -q --no-track -c t/4-probe origin/main && git switch -q t/1-probe && echo switch-ok'
  probe wt-sparse 'git sparse-checkout set --no-cone "/*" "!/ops/judge/corpus/exam.tsv" 2>&1 | tail -1; echo sparse-rc=${pipestatus[1]}'
  probe wt-fetch-public 'git fetch -q --depth=1 https://github.com/octocat/Hello-World.git master && echo fetch-ok'
  probe wt-push-dry 'git push --dry-run github HEAD:refs/heads/t/1-probe 2>&1 | tail -1; echo push-rc=${pipestatus[1]}'
  probe wt-worktree-add 'git worktree add -q ../w2 -b w2 && echo wt-add-ok'
  probe wt-worktree-list 'git worktree list | wc -l'
  probe wt-cargo-check 'lim 900 cargo check -q -p jpdf-syntax && echo check-ok'
  ;;
main-after)
  probe main-worktree-list 'git worktree list'
  probe main-branches 'git branch --list | tr -d " " | tr "\n" " "'
  probe main-worktree-remove 'git worktree remove --force .claude/worktrees/w && echo removed'
  probe main-worktree-prune 'git worktree prune && echo pruned'
  probe main-branch-delete 'git branch -q -D t/1-probe && echo deleted'
  ;;
cargo)
  print "PWD=$R CARGO_HOME=${CARGO_HOME:-unset} RUSTUP_HOME=${RUSTUP_HOME:-unset}"
  probe rustup-show 'rustup show active-toolchain'
  probe cargo-build-ws 'lim 2400 cargo build -q --workspace && echo build-ok'
  probe nextest-syntax 'lim 1800 cargo nextest run -p jpdf-syntax --no-fail-fast 2>&1 | grep -E "Summary|error" | tail -2'
  probe xtask-check-specs 'lim 900 cargo xtask check-specs 2>&1 | tail -1'
  probe xtask-status 'lim 900 cargo xtask status 2>&1 | grep -E "^Milestone|^## Next|^worker|^xtask|error" | head -4'
  probe xtask-issue-lint 'lim 900 cargo xtask issue-lint 2>&1 | tail -1'
  probe owner-issues 'lim 300 bash ops/driver/owner-issues.sh 2>&1 | wc -l'
  probe cargo-deny 'command -v cargo-deny >/dev/null && lim 600 cargo deny check advisories 2>&1 | tail -1 || echo no-cargo-deny'
  ;;
xcode)
  print "PWD=$R TMPDIR=${TMPDIR:-unset} DARWIN_USER_TEMP_DIR=$(getconf DARWIN_USER_TEMP_DIR)"
  A=(-project apps/macos/JPDF.xcodeproj -scheme JPDF -destination platform=macOS,arch=$(uname -m) -derivedDataPath target/dd)
  probe xcb-version 'xcodebuild -version | head -1'
  probe xcb-debug "lim 1800 xcodebuild ${A[*]} build > target/xcb-debug.log 2>&1; echo xcb-rc=\$?; grep -E 'error:|BUILD (SUCCEEDED|FAILED)' target/xcb-debug.log | head -3"
  probe xcb-release "lim 1800 xcodebuild ${A[*]} -configuration Release build > target/xcb-release.log 2>&1; echo xcb-rc=\$?; grep -E 'error:|BUILD (SUCCEEDED|FAILED)' target/xcb-release.log | head -3"
  probe codesign-verify 'codesign --verify --strict target/dd/Build/Products/Release/jpdf.app && echo sign-ok'
  probe xcb-build-for-testing "lim 1800 xcodebuild ${A[*]} build-for-testing > target/xcb-bft.log 2>&1; echo xcb-rc=\$?; grep -E 'error:|TEST BUILD (SUCCEEDED|FAILED)' target/xcb-bft.log | head -3"
  probe xcb-test "rm -rf target/xcb.xcresult; lim 1800 xcodebuild ${A[*]} -resultBundlePath target/xcb.xcresult test-without-building > target/xcb-test.log 2>&1; echo xcb-rc=\$?; grep -E 'error|Executed|TEST (SUCCEEDED|FAILED)' target/xcb-test.log | tail -3"
  probe xcresulttool 'xcrun xcresulttool get test-results summary --path target/xcb.xcresult 2>&1 | grep -E "\"result\"|passedTests|failedTests" | head -3'
  ;;
*) print "unknown group $1"; exit 2 ;;
esac
print "== done $1"
