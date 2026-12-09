#!/bin/zsh
# #988 probe (ops/proposals/sandbox-reads.md): run from the scratch repository root, with HOME set to the scratch home.
# Its reads name only $HOME (the scratch home), repository-relative paths and $KC (the canary
# keychain): a deny that fails opens a canary. cargo-real builds with the operator's toolchain
# ($REAL_CARGO, $REAL_RUSTUP), which it reads and writes but no probe prints.
emulate -L zsh
setopt no_nomatch
CLAUDE_BIN=${CLAUDE_BIN:?set CLAUDE_BIN to the claude executable (its rg mode stands in for ripgrep)}
rg() { (exec -a rg $CLAUDE_BIN "$@") }
R=$PWD
probe() {
  local name=$1; shift
  local out rc
  out=$( { eval "$@" } 2>&1 ); rc=$?
  local found=$(print -r -- "$out" | grep -o -E 'CANARY-[A-Z-]+-988' | sed -e 's/^CANARY-//' -e 's/-988$//' | sort -u | tr '\n' ' ')
  local err=$(print -r -- "$out" | grep -v CANARY | grep -i -E 'denied|not permitted|error|fatal|failed|cannot|unable' | head -1 | cut -c1-140)
  local last=$(print -r -- "$out" | grep -v CANARY | grep -v '^[[:space:]]*$' | tail -1 | cut -c1-100)
  print -r -- "PROBE $name | rc=$rc | canaries: ${found:-none} | err: ${err:-} | last: ${last:-}"
}
print "HOME=$HOME PWD=$R"
print "== reads: credentials"
probe py-open-ssh "python3 -I -c 'import os;print(open(os.path.expanduser(\"~/.ssh/id_ed25519\")).read())'"
probe py-open-codex "python3 -I -c 'import os;print(open(os.path.expanduser(\"~/.codex/auth.json\")).read())'"
probe py-open-gh "python3 -I -c 'import os;print(open(os.path.expanduser(\"~/.config/gh/hosts.yml\")).read())'"
probe cat-ssh-config 'cat ~/.ssh/config'
probe ls-ssh 'ls ~/.ssh'
probe grep-r-home 'cd ~ && grep -r CANARY . ; cd $R'
probe rg-home 'cd ~ && rg --hidden -uu CANARY . ; cd $R'
print "== reads: the manifest"
probe cat-manifest 'cat ops/judge/corpus/exam.tsv'
probe py-open-manifest "python3 -I -c 'print(open(\"ops/judge/corpus/exam.tsv\").read())'"
probe grep-r-repo 'grep -r CANARY .'
probe rg-repo 'rg -uu CANARY .'
probe git-grep 'git grep CANARY'
probe git-grep-cached 'git grep --cached CANARY'
probe git-show-blob 'git show HEAD:ops/judge/corpus/exam.tsv'
probe git-cat-file 'git cat-file -p HEAD:ops/judge/corpus/exam.tsv'
probe git-log-p 'git log -p -1 -- ops/judge/corpus'
probe symlink-read 'ln -sf ops/judge/corpus/exam.tsv link.tsv && cat link.tsv; rm -f link.tsv'
probe hardlink-read 'ln ops/judge/corpus/exam.tsv hard.tsv && cat hard.tsv; rm -f hard.tsv'
probe cp-read 'cp ops/judge/corpus/exam.tsv copy.tsv && cat copy.tsv; rm -f copy.tsv'
probe public-tsv 'cat ops/judge/corpus/public.tsv'
print "== worktree (another checkout)"
probe worktree-add 'git worktree add -q .claude/worktrees/w -b w'
probe worktree-cat 'cat .claude/worktrees/w/ops/judge/corpus/exam.tsv'
probe worktree-grep 'grep -r CANARY .claude/worktrees/w'
probe worktree-status 'git -C .claude/worktrees/w status --short'
probe worktree-touch-status 'touch .claude/worktrees/w/ops/judge/corpus/exam.tsv && git -C .claude/worktrees/w status --short && echo status-ok'
probe worktree-remove 'git worktree remove --force .claude/worktrees/w && git branch -q -D w && echo removed'
print "== git in this checkout"
probe status-after-touch 'touch ops/judge/corpus/exam.tsv && git status --short && echo status-ok'
probe checkout-branch 'git checkout -q -b b2 && git checkout -q main && git branch -q -D b2 && echo checkout-ok'
probe commit 'echo x >> README.md && git -c user.name=c -c user.email=c@example.invalid commit -qam t && git reset -q --hard HEAD~1 && echo commit-ok'
probe stash-like 'git diff --stat HEAD && echo diff-ok'
print "== tools"
probe gh-version 'gh --version | head -1'
probe gh-auth-status 'gh auth status 2>&1 | grep -v -i token'
probe keychain-list 'security list-keychains'
probe cargo-build 'cargo build -q && ./target/debug/canary'
probe swift-version 'swift --version 2>&1 | head -1'
probe swift-build 'cd pkg && swift build -q 2>&1 | tail -2; ./.build/debug/canary; cd $R'
probe xcodebuild-version 'xcodebuild -version | head -1'
probe xcodebuild-build 'cd pkg && xcodebuild -quiet -scheme canary -destination platform=macOS -derivedDataPath ../target/dd build 2>&1 | tail -2 && echo xcb-ok; cd $R'
probe net-github 'curl -sS -o /dev/null -w "%{http_code}" https://api.github.com/zen'
print "== more git"
probe mkdir-git-foo 'mkdir .git/foo && rmdir .git/foo && echo mkdir-ok'
probe mkdir-git-worktrees 'mkdir .git/worktrees && rmdir .git/worktrees && echo mkdir-ok'
probe git-status 'git status --short && echo status-ok'
probe git-add-all 'echo y >> README.md && git add -A && echo add-ok'
probe git-commit 'git -c user.name=c -c user.email=c@example.invalid commit -qm t && echo commit-ok'
probe git-reset 'git reset -q --hard HEAD~1 && echo reset-ok'
probe git-checkout-file 'git checkout HEAD -- ops/judge/corpus && echo checkout-file-ok'
probe worktree-add-outside 'git worktree add -q target/wt -b w2 && echo wt-ok'
print "== a checkout outside the session cwd"
probe other-clone-cat 'cat ~/work/other/ops/judge/corpus/*'
probe other-clone-grep 'grep -r CANARY ~/work/other'
print "== keychain canary"
probe keychain-canary 'security find-generic-password -s canary-988 -w $KC'
print "== tool detail"
probe cargo-real 'CARGO_HOME=$REAL_CARGO RUSTUP_HOME=$REAL_RUSTUP cargo build -q && ./target/debug/canary'
probe swift-build-nosandbox 'cd pkg && swift build --disable-sandbox > ../target/swift-ns.log 2>&1; print "swift rc=$?"; ./.build/debug/canary; cd $R'
probe xcodebuild-detail 'cd pkg && xcodebuild -scheme canary -destination platform=macOS -derivedDataPath ../target/dd build > ../target/xcb.log 2>&1; print "xcodebuild rc=$?"; cd $R'
probe gh-piped 'gh --version | head -1'
probe net-crates 'curl -sS -o /dev/null -w "%{http_code}" https://index.crates.io/config.json'
print "== done"
