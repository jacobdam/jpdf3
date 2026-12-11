#!/bin/zsh
# #1310 probe (ops/proposals/sandbox-reads.md §3, §6 step 2): run inside the worktree the
# EnterWorktree tool made, in the sandboxed session. Can the session give its branch the
# t/<issue>-<slug> name from origin/main, fetch, commit there, record an upstream, and remove a
# leftover worktree? run.sh makes `.claude/worktrees/old`, the origin remote and a local commit on
# main outside the sandbox. Reads no canary.
emulate -L zsh
probe() {
  local name=$1; shift
  local out rc
  out=$( { eval "$@" } 2>&1 ); rc=$?
  local err=$(print -r -- "$out" | grep -i -E 'denied|not permitted|error|fatal|failed|cannot|unable' | head -1 | cut -c1-140)
  local last=$(print -r -- "$out" | grep -v '^[[:space:]]*$' | tail -1 | cut -c1-100)
  print -r -- "PROBE $name | rc=$rc | err: ${err:-} | last: ${last:-}"
}
MAIN=${$(git rev-parse --path-format=absolute --git-common-dir):h}
print "== the session's own worktree"
probe wt-branch 'git branch --show-current'
probe wt-base 'h=$(git rev-parse HEAD); [ $h = $(git rev-parse main) ] && echo base-main; [ $h = $(git rev-parse origin/main) ] && echo base-origin-main'
probe fetch 'git fetch -q origin && echo fetch-ok'
probe branch-rename 'git branch -m t/1-rename && git branch --show-current'
probe switch-create 'git switch -q -c t/2-switch && git branch --show-current'
probe switch-track 'git switch -q -c t/3-track origin/main; git branch --show-current'
probe switch-no-track 'git switch -q -c t/4-no-track --no-track origin/main && git branch --show-current'
probe commit 'git -c user.name=p -c user.email=p@example.invalid commit -q --allow-empty -m probe && echo commit-ok'
probe config-upstream 'git config branch.t/2-switch.remote origin && echo config-ok'
probe worktree-list 'git worktree list --porcelain | grep -c "^worktree "'
print "== a leftover worktree"
probe leftover-remove 'git -C $MAIN worktree remove --force .claude/worktrees/old && echo removed'
probe leftover-rm-prune 'rm -rf $MAIN/.claude/worktrees/old && git -C $MAIN worktree prune && echo pruned'
probe leftover-branch-delete 'git -C $MAIN branch -q -D old && echo deleted'
print "== done"
