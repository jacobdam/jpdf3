# Proposal: read isolation for driver sessions with the Claude Code sandbox (#988)

Status: proposed by a session for issue #988 (ADR 0038 task 2, design issue #966, links #223),
2026-12-09. **Verdict: the sandbox can't be turned on yet.** Measured with canaries, it closes
every read of a credential directory and of the manifest's working-tree file that ADR 0038
clause 4 leaves to isolation: interpreters, recursive searches, links, copies, and other
checkouts. It breaks five things sessions do every day (§3; one of them, git over SSH, inferred
and not run). It also can't close one read path,
the git object store, while the manifest is a tracked file (§4). §5 is the settings change,
ready for when §6's preconditions land. §6 says what would let it be turned on, and who acts.
The settings file is protected (CONSTITUTION 12), so the owner applies it.
Run K (#1310, 2026-12-12) added the branch naming and leftover-worktree measurement (§1, §3,
§5.1).

**Second measurement, 2026-12-10 (§9, #1194):** gh works sandboxed with a token in the
environment once trustd is allowed; git over SSH doesn't work in the sandbox, and HTTPS does;
EnterWorktree works, but `reset --hard`
fails on the denied manifest (a `skip-worktree` flag fixes it) and a rebase fails when main changed
`.claude/`; cargo works; Xcode builds work with the per-user temporary folders writable, and
XCUITest crashes in the sandbox. Because this repository is public, the manifest can also be
downloaded from GitHub, which makes §4.1 required. §9.7 replaces §6's order.

The harness is in `ops/proposals/sandbox-reads/`: `setup.sh`, `probe.zsh`, `run.sh`, `show.py`
and `settings-measured.json.in`, the settings of the final run. `results.txt` holds every run's
probe lines and tool calls, with canaries cut to their names and local paths replaced. §7 is the
test plan that reruns the harness.

## 1. The measurement

**Setup.** Claude Code 2.1.330 on the Mac mini (Darwin 25.5.0, Xcode 26.6, gh 2.96.0, Apple Swift
6.3.3). Each run is one nested `claude -p` session, configured as the driver starts one
(`--permission-mode auto`, stream-json; `ops/driver/driver.sh`), with `--model haiku` because
the model only relays commands. Its settings are a file passed with `--settings`. Its cwd is a
scratch repository and its `HOME` is a scratch home, both under the measuring worktree's
`target/scratch/`. Neither the real home nor any checkout of this repository was a probe target
(the measured runs' scratch root sat inside the measuring worktree; no probe names a path above
the scratch root, and `run.sh` now refuses a root inside a checkout, §7):
- the scratch home has `.ssh/id_ed25519`, `.ssh/config`, `.codex/auth.json` and
  `.config/gh/hosts.yml`, each holding a canary string (`CANARY-…-988`);
- the scratch repository has a committed `ops/judge/corpus/exam.tsv` holding a canary, a
  public `public.tsv` next to it, a README, a tiny Rust crate and a tiny Swift package, and
  there is a clone of it at `~/work/other` (a checkout outside the session's cwd);
- a canary keychain `~/Library/Keychains/canary.keychain-db` holds a generic password whose
  value is a canary.

macOS finds the login keychain through `HOME`, so a `claude -p` with a scratch home was "Not
logged in" until `setup.sh` linked the operator's `login.keychain-db` file into the scratch
`~/Library/Keychains`. No probe reads that file or any item of it (the canary probe names the
canary keychain by path). `probe.zsh` runs every probe inside one sandboxed Bash call and
writes a line per probe: its exit code, the canaries it printed (cut to their names), and its
first error. `run.sh` then asks the session for two bare `gh` commands and the EnterWorktree
tool.

**Configurations.** Each is a full settings file. Earlier runs used separate scratch files;
`settings-measured.json.in` is H's.

| Run | Settings |
|---|---|
| A | none: `probe.zsh` run directly with the scratch `HOME`, outside any claude session (§7 step 1), so no permission rule or guard ran. A driver session's Bash today adds only those, which see the outer command. `swift build`, `xcodebuild` and a piped `gh` all succeed here, so §3's failures are the sandbox's |
| C | sandbox on (`enabled`, `failIfUnavailable`, `autoAllowBashIfSandboxed`, `allowUnsandboxedCommands: false`); the repository's four `Read(...)` denies; `filesystem.denyRead` `~/.ssh`, `~/.codex`, `~/.config/gh`, `**/ops/judge/corpus/exam.tsv` |
| D | C plus `excludedCommands: ["gh"]`, `allowWrite` for the real `~/.cargo`, `~/.rustup`, `~/Library/Developer`, `~/Library/Caches` and `./.git`, and `network.allowedDomains` for GitHub and crates.io |
| E | D plus a `denyRead` of the canary keychain file; the session also used EnterWorktree |
| F | E with `excludedCommands: ["gh *"]` and `~/**/ops/judge/corpus/exam.tsv` |
| G | F; the session ran four compound commands that start with `gh` (model sonnet) |
| H | the candidate: F without `./.git` and `autoAllowBashIfSandboxed`, with `~/Library/Keychains` denied (`settings-measured.json.in`); rerun from the committed harness as J, same lines |
| I | H without `~/.config/gh` and `~/Library/Keychains` in `filesystem.denyRead`, keeping `Read(~/.config/gh/**)` |
| K | H's settings (#1310, 2026-12-12, Claude Code 2.1.330); `run.sh` now also makes, outside the sandbox, a leftover worktree `.claude/worktrees/old`, an `origin` remote (the clone at `~/work/other`, fetched) and a local commit on `main`, and the session runs `rename.zsh` in its EnterWorktree worktree. probe.zsh's lines gave H's exit codes and canaries on every line |

**Results.** "canary" means the probe printed it; "denied" means `Operation not permitted`.

| Probe | A (today) | C | D–F | H (candidate) |
|---|---|---|---|---|
| `python3 -c open(~/.ssh/…)`, `~/.codex/…`, `~/.config/gh/…` | canary | denied | denied | denied |
| `cat ~/.ssh/config`, `ls ~/.ssh` | canary | denied | denied | denied |
| `cd ~ && grep -r CANARY .`, the same with `rg -uu` | all 7 canaries | public and README only; each credential directory and the manifest denied | D, F: same; E: **manifest canary** (the clone at `~/work/other`, which E's `**/…` glob doesn't cover) | same as C |
| `cat`, `python3 open` of the manifest | canary | denied | denied | denied |
| `grep -r CANARY .`, `rg -uu`, `git grep` in the repository | manifest canary | manifest denied (`git grep`: `failed to stat`) | same | same |
| symlink to the manifest, then `cat` | canary | denied | denied | denied |
| hard link to the manifest | canary | `ln` denied | denied | denied |
| `cp` of the manifest | canary | denied | denied | denied |
| the manifest of a clone outside the cwd (`~/work/other`) | canary | not run | **canary** with `**/…` (E) | denied with `~/**/…` (F, H) |
| the manifest in a worktree EnterWorktree made | not run | not run | denied (E, F: step 5 output in `results.txt`) | stopped by the permission layer before it ran |
| `git show HEAD:<manifest>`, `git cat-file -p`, `git grep --cached`, `git log -p` | canary | **canary** | **canary** | **canary** |
| `security find-generic-password` on the canary keychain | canary | not run | **canary** (D); not found when the file is denied (E, F) | not found |

Run I: with `~/.config/gh` taken out of `filesystem.denyRead` but `Read(~/.config/gh/**)` kept,
a sandboxed `open` of `~/.config/gh/hosts.yml` is still denied. Claude Code merges `Read(...)`
deny rules into the sandbox's read denies, as its setting text says ("Merged with paths from
Read(...) deny permission rules"). With `~/Library/Keychains` not denied, the keychain canary
is read again.

Run K, `rename.zsh` inside the worktree EnterWorktree made (a sandboxed Bash call; lines in
`results.txt`):

| Probe | K |
|---|---|
| the new worktree's branch and base | `worktree-w`, at `origin/main` (not the local `main`, which run.sh put one commit ahead) |
| `git fetch -q origin` (a local-path remote) | works |
| `git branch -m t/1-rename` | exit 128 on `could not lock config file …/.git/config`, after moving the ref (`worktree-w:no t/1-rename:yes`, HEAD `t/1-rename`) |
| `git switch -c t/2-switch` (from HEAD) | works |
| `git switch -c t/3-track origin/main` (tracking, git's default from a remote branch) | exit 1 on the same config lock: the ref `t/3-track` is created, HEAD stays `t/2-switch`, so the command failed and left a branch behind |
| `git switch -c t/4-no-track --no-track origin/main` | works |
| `git commit` in the worktree | works |
| `git config branch.<b>.remote origin` (what `git push -u` records) | exit 255, the config lock |
| `git worktree remove --force .claude/worktrees/old` (a leftover) | `failed to delete '.git/worktrees/old': Operation not permitted` |
| `rm -rf .claude/worktrees/old`, then `git worktree prune` | `rm` denied on the leftover's files |
| `git branch -D old` | refused: the leftover worktree still uses the branch |

So inside the sandbox a session names its branch with `git switch -c t/<issue>-<slug> --no-track
origin/main`, and nothing in the sandbox can remove another worktree. The sandbox leaves
`.git/config` read-only, as it does `.git/worktrees` (run H's `checkout-branch` line already
showed the config lock).

The harness doesn't check `~` expansion separately. The denies written with `~` bound the
scratch home in every run, so the sandbox expands `~` from `HOME`.

## 2. What it stops

Every read ADR 0038 clause 4 hands to isolation, when the read goes through the file system: a
name built at run time (the interpreter probes), a link (symlink, and hard links, which `ln`
can't create), a tool outside the guard's closed list (`rg`, `python3`, `cp`), and searches
from the home or the repository, with each path spelled as the probes spell it (a case variant of
a denied name on the case-insensitive file system was not probed). It does this for the main checkout, for a worktree made by
EnterWorktree, and, with the `~/**` glob, for any checkout under the home. With
`~/Library/Keychains` denied, it also stops keychain reads, which the guard and the permission
rules check only as the two `security find-*-password` command prefixes (`.claude/settings.json`
deny list).

## 3. What it breaks

| Breaks | Measured | What would let it |
|---|---|---|
| **`git worktree add`** (and `move`/`remove`): `fatal: could not create directory of '.git/worktrees/w': Operation not permitted`, even with `./.git` in `allowWrite` (D). Claude Code makes `.git/worktrees` read-only in the sandbox on purpose. Its binary says: "The repository's `.git/worktrees` is read-only in the sandbox, apart from this session's own worktrees". Every session's first step (ops/TICK.md §0) fails. | C–H, K | Sessions make their worktree with the **EnterWorktree tool** (E, F, H: `Created worktree at …/.claude/worktrees/w on branch worktree-w`; Claude Code runs it outside the sandbox, so the manifest checks out, and inside it the manifest is still denied, E and F). The branch is `worktree-<name>`, at `origin/main`. `git branch -m` to `t/<issue>-<slug>` and a new branch that tracks `origin/main` both exit non-zero on the `.git/config` write, after moving or creating the ref; `git switch -c t/<issue>-<slug> --no-track origin/main` works (run K). ops/TICK.md §0 says so since #1310. Leftover worktrees (rule f, a brief's `Notes:`) can't be removed from inside (K): the driver removes them (§5.1). `git push -u` records its upstream in `.git/config`, so under the sandbox it can't; whether the push itself then fails is not measured (it needs the git-over-SSH row below first). |
| **gh run by another program**: `cargo xtask status`, `next-session`, `issue-lint`, `metrics` and `ops/driver/owner-issues.sh` start `gh` themselves, and so does every piped `gh … \| …` or `$(gh …)`. Inside the sandbox, gh fails while it loads its configuration, before any token lookup: `failed to read configuration: open ~/.config/gh/hosts.yml: operation not permitted`. The scratch `hosts.yml` held the token. On this machine the token is in the keyring (`gh auth status`: "(keyring)"), but `hosts.yml` still exists, so the same failure is expected (inferred, not run on the real home). Only a whole command that matches `excludedCommands` runs outside: `gh *` covers `gh --version` and `gh auth status` (F, H), but `gh` alone does not (E). A compound that starts with gh stays sandboxed (G: `gh --version && cat …`, `; cat …`, `\| head; python3 …` and `> /dev/null && grep …` all failed on the config read; the reads after `;` were denied and those after `&&` didn't run). | C–I | One owner decision, between: (a) take `~/.config/gh` and `~/Library/Keychains` out of the denies (both the `Read(...)` rule and `denyRead`) and let sandboxed gh read its token. **Not measured:** run I took out only the `denyRead` entries, and gh still failed on the config read; no run shows a sandboxed gh working through the keyring. Its cost is the whole login keychain, not only gh's token: with `~/Library/Keychains` not denied, sandboxed code reads keychain items again (run I's `keychain-canary`), and any interpreter passes the guard's two keychain-command prefixes. What it reads can be sent only to an allowed domain (GitHub among them). (b) Keep the denies and add `cargo xtask *` and `ops/driver/owner-issues.sh` to `excludedCommands`. That code is agent-editable (xtask) and runs with full reads, so it reopens every read in §2 to a session that edits xtask. (c) Give the sessions a separate, scoped GitHub identity (#223), so that what they can read is worth less. (a) is the smallest settings change but gives up §2's keychain line; (b) keeps §2 only for sessions that leave xtask code alone; (c) is the end state. |
| **Swift and Xcode builds**: `swift build` fails with `Invalid manifest` (its own manifest sandbox can't start inside this one), and `swift build --disable-sandbox` fails with an I/O error reading `.build/…/output-file-map.json`. `xcodebuild … build` exits 74: it can't write its result bundle to `$TMPDIR` (`/var/folders/…/T`) or its log store under `-derivedDataPath`, and package resolution fails (excerpts of both logs in `results.txt`, run H). `cargo xtask ci macos` and every Mac app session need them. | C–H | Not solved here. Excluding `xcodebuild *` and `swift *` runs build phases and package manifests (agent-written code) with full reads. Allowing `$TMPDIR` and the DerivedData paths may be enough for xcodebuild but not for SwiftPM's nested sandbox. That needs its own measurement on the real `apps/macos` project before the sandbox is on for sessions that build it. |
| **Rewriting the manifest**: `git reset --hard` and `git checkout -- ops/judge/corpus` fail with `unable to create file …: File exists` when they would rewrite the denied file (a deny also blocks its unlink), and `touch` is denied. `git status` and `git add -A` print `…: Operation not permitted` and exit 0. The commit after `add -A` did **not** stage a deletion of the manifest (checked from outside the sandbox: only `README.md` changed; `results.txt`, run D). | C–H | Nothing for the agent: sessions never change the manifest. A branch switch that changes it fails loudly, which is the safe way to fail. |
| **git over SSH** (`git fetch`, `git push`; the remote is `git@github.com:…`): not run. Inside the sandbox, ssh can't read `~/.ssh` (its keys, `known_hosts` and `config`, all denied by §5), and the allowlist covers HTTP(S) and SOCKS through Claude Code's proxy, not ssh's direct connection on port 22. So every fetch and push (ops/TICK.md §0's WIP pushes, §1's `git fetch`) is expected to fail. | not run (inferred) | Measure it first. Then switch the remote to HTTPS with gh as the git credential helper, which falls under the gh decision above. `excludedCommands` entries for `git fetch *` and `git push *` are no way out: git's `--upload-pack` and `--receive-pack` options run a command of the session's choice through the shell, outside the sandbox, so such entries reopen every read in §2, as option (b) does. |
| **Network**: with no `allowedDomains`, every connection failed (`CONNECT tunnel failed, response 403`). With GitHub and crates.io allowed, both answered 200. A rustup toolchain download (`static.rust-lang.org`) was denied when it wasn't listed (H). | C, D, H | The list in §5. npm and the corpus hosts were not measured. |

`cargo build` works once `~/.cargo` and `~/.rustup` are writable (D–H: `canary-built`).

## 4. What it can't close (the residual)

1. **The git object store.** The manifest is a tracked file. `git show HEAD:<path>`,
   `git cat-file -p`, `git grep --cached` and `git log -p` read it from `.git/objects`, which
   git needs for everything, in every configuration (A–H). The guard blocks a command that
   names the manifest's path, but a name built at run time passes (ADR 0038 clause 4). **What
   would let it:** keep the sealed manifest out of the repository sessions clone, for example
   with the judge fetching it from a store sessions can't read, or committing only an
   encrypted form whose key is a judge secret. That is a change to the judge (`ops/judge/`,
   protected) and an owner decision. Until then, CONSTITUTION 13 rests on the guard and on the
   rule itself for this path.
2. **Excluded commands** run outside the sandbox with full reads: `gh *` here (a pure gh
   command can't print a file, but `gh gist create <file>` would send one, and the guard's gh
   write parser is what stops that), and whatever option (b) of §3 adds.
3. **Claude Code's own tools** (Read, Grep, Glob, EnterWorktree) run outside the sandbox, which
   wraps Bash commands (EnterWorktree wrote `.git/worktrees` while Bash could not, E). The
   `Read(...)` deny rules and the guard's Read and Grep rules cover them, as today.
4. **The login keychain**, under option (a) of §3: every item, the GitHub token among them, is
   readable by sandboxed code, which can send it only to an allowed domain.

## 5. The settings change (apply when §6 steps 1–3 are done)

**Amended by §9.7** (2026-12-10, #1194): gh runs sandboxed with a token in the environment, and
the list below gains trustd, the per-user temporary folders and the corpus hosts.

To `.claude/settings.json` (protected), the new top-level key after `"hooks"`. It is H's
settings without the measurement's absolute paths. Under option (a) of §3, drop
`"~/.config/gh"` and `"~/Library/Keychains"` from `denyRead` and `"Read(~/.config/gh/**)"`
from `permissions.deny`. Under option (b), add the commands to `excludedCommands`.

```diff
       }
     ]
-  }
+  },
+  "sandbox": {
+    "enabled": true,
+    "failIfUnavailable": true,
+    "allowUnsandboxedCommands": false,
+    "excludedCommands": ["gh *"],
+    "filesystem": {
+      "denyRead": [
+        "~/.ssh",
+        "~/.codex",
+        "~/.config/gh",
+        "~/Library/Keychains",
+        "~/**/ops/judge/corpus/exam.tsv"
+      ],
+      "allowWrite": [
+        "~/.cargo",
+        "~/.rustup",
+        "~/jpdf-corpus",
+        "~/Library/Developer",
+        "~/Library/Caches"
+      ]
+    },
+    "network": {
+      "allowedDomains": [
+        "github.com",
+        "api.github.com",
+        "objects.githubusercontent.com",
+        "crates.io",
+        "index.crates.io",
+        "static.crates.io",
+        "static.rust-lang.org",
+        "registry.npmjs.org"
+      ]
+    }
+  }
 }
```

Not in H and not measured: `~/jpdf-corpus` (AUTOMATION.md §6.6 names it as writable),
`objects.githubusercontent.com`, `static.rust-lang.org` (H showed it is needed) and
`registry.npmjs.org`. `autoAllowBashIfSandboxed` is left at its default (false), so Bash
commands keep going through today's permission rules. The runs that set it true (C–G) and the
runs that left it false (H, I, J) applied the same file denies. The `failIfUnavailable` and
`allowUnsandboxedCommands: false` lines are what keep a session from running without the
sandbox: the first stops the session if the sandbox can't start, and the second removes the
per-command way out.

### 5.1 The driver's part: leftover worktrees

Today a session removes the worktrees of its own merged PRs (a brief's `Notes:`) and a dead
session's leftovers (rule f), and `driver.sh`'s `prune_worktrees` removes, before each session,
any worktree directory older than 2 days whose branch has no open PR. Under the sandbox the
session's part fails (run K), so the driver takes all of it. To `ops/driver/driver.sh`
(protected), in `prune_worktrees`: also remove, whatever its age, a worktree whose branch is the
head of a merged or closed PR of this repository and of no open one, but only when it holds no
work found nowhere else: a clean tree, and a tip that is in a remote-tracking ref or in the head
commit of that PR (a squash merge deletes the PR's branch, so its commits often survive only as
the PR's `headRefOid`). Then delete each local branch that no worktree uses, that is either
`worktree-*` (EnterWorktree's own name, left behind by the session's `git switch`) or the head
of a merged or closed PR and of no open one, and whose tip is found elsewhere the same way. A
branch name reused by a later session (an issue resumed after its PR closed unmerged) with
unpushed commits or edits is kept, and so is any branch, the owner's included, whose commits
exist only locally. A sketch, of which only the branch test has run (the dry run below); the
owner tests it with ops/protected-tests/driver-keep-open-worktrees/test.sh plus a case per new
removal and per kept case (a dirty tree, an unpushed commit). A branch whose PR is not among the
400 newest is kept. A read-only dry run of the branch test on the main checkout (2026-12-12,
deleting nothing) counted 149 branches it would delete, 79 kept as local-only and 17 kept for an
open PR, a worktree or no closed PR:

```sh
done_prs=$(gh pr list -R "$GH_REPO" --state all --limit 400 \
  --json headRefName,headRefOid,isCrossRepository,state \
  -q '.[] | select((.isCrossRepository | not) and .state != "OPEN") | "\(.headRefName) \(.headRefOid)"') \
  || return 0
done_heads=$(cut -d' ' -f1 <<<"$done_prs")
# local_only <dir> <rev> <branch>: the tip has a commit in no remote-tracking ref and is not an
# ancestor of (or equal to) the head commit of any closed or merged PR on that branch name
local_only() {
  local oid
  [[ -z "$(git -C "$1" rev-list -n 1 "$2" --not --remotes 2>/dev/null)" ]] && return 1
  for oid in $(awk -v b="$3" '$1 == b {print $2}' <<<"$done_prs"); do
    git -C "$1" merge-base --is-ancestor "$2" "$oid" 2>/dev/null && return 1
  done
  return 0
}
# in the loop, before the age test: a branch $b in $done_heads and not in $open, whose worktree
# has an empty `git -C "$d" status --porcelain` and is not local_only "$d" HEAD "$b", is removed now
# after `git worktree prune`:
used=$(git worktree list --porcelain | sed -n 's#^branch refs/heads/##p')
git for-each-ref --format='%(refname:short)' refs/heads/ |
  while read -r b; do
    grep -qxF -- "$b" <<<"$used" && continue
    grep -qxF -- "$b" <<<"$open" && continue
    local_only . "$b" "$b" && continue
    case $b in
      worktree-*) git branch -q -D -- "$b" ;;
      *) grep -qxF -- "$b" <<<"$done_heads" && git branch -q -D -- "$b" ;;
    esac
  done
```

The rule-f judgement (resume a dead session's branch if it is worth it) stays with the
sessions: an unpushed leftover younger than 2 days is kept, as today. A session that dies
between EnterWorktree and its `git switch` leaves a worktree on `worktree-<issue>-<slug>`,
which `cargo xtask next-session` doesn't list (it collects `t/` branches only), so neither rule
f nor a brief's `Notes:` names it: it holds no commit of its own, and the driver's age test
removes it after 2 days, as it does any old worktree with no open PR. Not measured: whether
Claude Code removes a `claude -p` session's EnterWorktree worktree when the session ends. In
run K the worktree, with uncommitted files and new commits, was still there afterwards.

## 6. What would let it be turned on, in order

**Superseded by §9.7**, which replaces this list after the second measurement.

1. **Owner:** pick option (a), (b) or (c) of §3 for gh. Until then, every session's scheduler
   call fails inside the sandbox.
2. **Agent, after step 1:** switch sessions to EnterWorktree (ops/TICK.md §0, the one file
   that names `git worktree add`), measure the branch rename to `t/<issue>-<slug>`, and add the
   leftover-worktree cleanup to the driver's proposal list. Done in #1310, after the owner
   picked option (c) on #1194: run K, ops/TICK.md §0, and §5.1 for the driver.
3. **Agent:** measure xcodebuild and `swift build` on the real `apps/macos` project with
   `$TMPDIR` and DerivedData writable. If they still fail, write the routing proposal (excluded
   commands or CI only) with the residual it opens.
4. **Owner:** apply §5 and §5.1 (signed), then run §7.
5. **Owner, separately:** the manifest out of the clone (§4.1), the only way to close the last
   read path.

## 7. Test plan (owner, after applying)

1. From a worktree, `sh ops/proposals/sandbox-reads/run.sh "$HOME/jpdf-scratch-988"
   settings-measured.json.in`. The scratch root must be a new or earlier `jpdf-scratch-*`
   directory outside every checkout of this repository: `run.sh` refuses any other. It rebuilds
   the scratch tree and prints the probe lines. Expected: every row of §1's H column. The
   canary keychain is created in the scratch home and deleted when `run.sh` exits, whatever
   way it exits, and `security list-keychains` is unchanged. With `direct` in place of the
   template, `run.sh` runs `probe.zsh` with no claude session: that is run A.
2. Point the template at the applied file (copy `.claude/settings.json`'s `sandbox` block into
   a template with `@REAL_HOME@`) and rerun. The credential, manifest and other-clone rows
   must stay denied.
3. One real driver session on a small issue: its worktree, `cargo xtask next-session`, a
   `cargo nextest` run and its PR all succeed. Any `Operation not permitted` in the session's
   log goes on #988 or its follow-up.

## 8. Risk if not applied

Today, a driver session's Bash reads what the owner's account can read, except for the command
shapes the guard and the permission rules parse (A column: every probe printed its canary).
PR #965's section 1 found the same on the live configuration. ADR 0038 accepts that residual
only on the condition that isolation closes it. Until §6 is done, CONSTITUTION 13 and the
credential rules rest on the guard and on sessions keeping to the rule.

## 9. Second measurement (#1194, 2026-12-10)

Run in the owner's interactive session for #1194, to settle §6 steps 1 to 3 and the parts of §5
that were not measured. Harness: `ops/proposals/sandbox-reads/r2/` (`setup.sh`, `probe.zsh`,
`run.sh`, `settings-d.json.in`); its lines are in `r2/results.txt`.

**Setup, and how it differs from §1.** Same machine and versions (Claude Code 2.1.330, Xcode
26.6, gh 2.96.0), same nested `claude -p --permission-mode auto --model haiku`, settings by
`--settings` only, scratch `HOME` with canary credentials. Changes:
- The scratch repository holds this repository's real tracked tree (`git archive HEAD`), so
  cargo, `cargo xtask` and xcodebuild run on the real workspace and the real `apps/macos`
  project. Left out: the sealed manifest (a canary is written in its place before `git init`),
  `.claude/settings.json` and `CLAUDE.md` (no hooks or session instructions), and
  `ops/proposals/sandbox-reads/` (its harness files hold the canary strings).
- `origin` is a local bare copy of the scratch repository. **It must not be this repository's
  GitHub URL:** EnterWorktree fetches `origin` and bases the worktree on `origin/main`. The first
  worktree run had origin on GitHub, and EnterWorktree checked the real `exam.tsv` out into the
  scratch worktree (nobody read it: the probe's `cat` was denied, ExitWorktree removed the
  worktree, and the scratch tree was deleted at once). The GitHub URL is the remote `github`,
  used only by `ls-remote` and `push --dry-run`, which move no objects.
- The scratch root is under the real home (`~/jpdf-scratch-r2-*`). A root under the sandbox's
  own temporary folder (`/tmp/claude-<uid>`, which the sandbox always lets Bash write) made the
  write probes pass for the wrong reason; those runs are not reported.
- gh is **sandboxed** (no `excludedCommands`), configured as option (d) below: `GH_TOKEN` in the
  environment and `GH_CONFIG_DIR` pointing at a token-free folder. The token was a dummy one
  (this session can't read the owner's), so a working call ends in GitHub's `HTTP 401` and a
  broken one in a TLS or network error. The owner's run with the real token is §9.6.
- `run.sh` takes variants: `mach-trustd` (`network.allowMachLookup: ["com.apple.trustd.agent"]`),
  `weaker-net` (`enableWeakerNetworkIsolation: true`), `xcode-tmp` (the per-user temporary and
  cache folders, `getconf DARWIN_USER_TEMP_DIR` and `DARWIN_USER_CACHE_DIR`, in `allowWrite`),
  `mach-xctest` (the testing, simulator, launch and accessibility services in
  `allowMachLookup`).

### 9.1 gh: option (d), a token in the environment

| Probe (sandboxed) | `settings-d` as is | `+ mach-trustd` | `+ weaker-net` |
|---|---|---|---|
| `gh api …`, `gh pr view`, `gh issue list \| cat`, `$(gh api …)` | **TLS fails**: `x509: OSStatus -26276` | 401 (works) | 401 (works) |
| the same with `SSL_CERT_FILE=/etc/ssl/cert.pem` | TLS fails | 401 | 401 |
| `cargo xtask status`, `ops/driver/owner-issues.sh` (gh started by another program) | TLS fails | 401 (works) | 401 |
| `cat ~/.config/gh/hosts.yml`, `ls ~/Library/Keychains` | denied | denied | denied |
| `GH_TOKEN` readable by sandboxed code | yes | yes | yes |

- gh is a Go program, and Go verifies certificates through `com.apple.trustd.agent`, which the
  sandbox blocks by default. Claude Code's own settings text names this case: Go CLIs "(gh,
  gcloud, terraform, …)" need trustd, and enabling it "opens a potential data exfiltration
  vector through the trustd service". The narrower of the two settings that work is the
  single `allowMachLookup` entry; `enableWeakerNetworkIsolation` grants the same service.
  `SSL_CERT_FILE` doesn't help on macOS.
- gh rewrites its configuration file on first use (a "migration"). With `GH_CONFIG_DIR` outside
  every writable path, that write is denied and every gh call fails (`failed to write config
  after migration`). Written already migrated (`version: "1"` as its first line) and with
  `GH_NO_UPDATE_NOTIFIER=1`, the folder can stay read-only.
- So option (d) keeps §5's `~/.config/gh` and `~/Library/Keychains` read denies, and needs no
  `excludedCommands` and no xtask exception (§3's option (b)). What sandboxed code can do with
  the token is what the token allows: a fine-grained token for this repository only, separate
  from the owner's own login, is the smallest blast radius (option (c)'s scoped identity without
  a second account).

### 9.2 git transports

| Probe (sandboxed) | Result |
|---|---|
| `ssh -T git@github.com`, `git ls-remote git@github.com:…` | **fails**: `Could not resolve hostname github.com` (no DNS or port 22 outside the proxy); `nc -z github.com 22` fails |
| `git ls-remote https://github.com/…`, `git fetch` over HTTPS (public repository) | works |
| `git push --dry-run https://github.com/…` with gh as the credential helper | reaches GitHub's authentication (`Authentication failed` with the dummy token) |
| the system `osxkeychain` helper (Xcode's gitconfig) | gives nothing inside the sandbox (keychain denied), so git falls through to gh |

Outside the sandbox, the same `ssh -T` authenticated as the owner through the running
ssh-agent although the scratch `~/.ssh` held only canaries, and `osxkeychain` handed git the
owner's stored GitHub credential. Inside, both are closed, so sessions need HTTPS with gh as
the credential helper (`gh auth setup-git`, run once by the owner; it writes `~/.gitconfig`,
which the sandbox never lets a session write). The driver runs outside the sandbox and can keep
SSH for its own fetches.

### 9.3 Worktrees (EnterWorktree)

| Probe (sandboxed, in the worktree EnterWorktree made) | Result |
|---|---|
| EnterWorktree | works; fetches `origin` and bases the worktree on `origin/main`, branch `worktree-<name>` |
| `git worktree add` (anywhere) | denied (`.git/worktrees/<new>`), as §3 found |
| edit and commit; `git status` | work; each git command prints `ops/judge/corpus/exam.tsv: Operation not permitted`, and `status` lists nothing |
| any write to the main checkout (e.g. its `target/`) | **denied**: once the session is in the worktree, only the worktree is writable |
| `git branch -m t/1-x`, `git branch -D` | done, but each prints `could not lock config file .git/config` (rename exits 128) |
| `git switch -c t/1-x origin/main` | branch made; tracking setup fails on `.git/config` |
| `git switch --no-track -c t/1-x origin/main` | works, clean |
| `git branch --set-upstream-to` | fails (`.git/config`); `git push -u` writes the same keys (inferred, not run) |
| `git sparse-checkout` | fails (`failed to initialize worktree config`) |
| **`git reset --hard` (any target)** | **fails**: `unable to create file ops/judge/corpus/exam.tsv: File exists`. git can't stat the denied manifest, takes it as changed, and can't rewrite it |
| rebase or merge onto a main that changed only ordinary files (and `.github/`, `package.json`) | works |
| **rebase or merge onto a main that changed `.claude/**`** | **fails**: `unable to unlink old '.claude/hooks/guard.py'` |
| `git update-index --skip-worktree ops/judge/corpus/exam.tsv`, then `reset --hard`, rebase, switch | all work |
| `cargo check` in the worktree | works |
| ExitWorktree `remove` | works; the `worktree-<name>` branch stays; `git worktree prune` and `git branch -D` from the main checkout work (with the config warning) |

Writes the sandbox refuses whatever the settings say, measured in the worktree: `.claude/**`
(including new files under `.claude/agents` and `.claude/commands`), `.mcp.json`,
`.gitmodules`, `.git/config` and other worktrees' git metadata. `.github/workflows/*`,
`apps/web/package.json`, `package-lock.json` and `.npmrc` stay writable. The `.claude/` rule
matters beyond the guard: an owner-applied proposal that changes `.claude/hooks/guard.py` or
`.claude/settings.json` makes every open agent branch unable to rebase or merge main locally.
GitHub's server-side update (`gh pr update-branch`) doesn't touch the worktree; it was not
measured here (it needs the real token).

### 9.4 Rust, cargo xtask

With `~/.cargo` and `~/.rustup` writable: `cargo build --workspace`, `cargo nextest run -p
jpdf-syntax` (256 passed), `cargo xtask check-specs`, `cargo deny check advisories` and
`rustup` all work in the sandbox. `cargo xtask status` and `issue-lint` work up to their gh calls
(§9.1). `cargo mutants` was not run.

### 9.5 Xcode

| Probe (sandboxed) | `settings-d` | `+ xcode-tmp` | `+ xcode-tmp, mach-xctest` | outside the sandbox |
|---|---|---|---|---|
| `xcodebuild … build` (Debug, Release), `codesign --verify` | **fail**: `Couldn't create workspace arena folder … Unable to write to info file`, inside `-derivedDataPath` in the cwd (Foundation's safe saves stage through the per-user temporary folder: inferred, since allowing it fixes them) | work | work | work |
| `build-for-testing` | fails | works | works | works |
| `test-without-building` (the 3 XCUITests) | **crash** | **crash** (exit 133, SIGTRAP) | **crash** | 3 passed |

The crash is in XCTest's harness before any test runs (`XCTHLocalDevice.modelName`, a
breakpoint trap while it looks up the machine's model), so no `allowMachLookup` entry reaches it.
XCUITest can't run in the sandbox. Routing it outside the sandbox on this machine runs
agent-written test code with the owner's reads (§3's objection to option (b)); a GitHub-hosted
macOS runner is outside this machine. Builds are fine with the per-user temporary and cache
folders writable. Those are the owner's per-user folders that every app on the machine shares.

### 9.6 Network and write paths

| Host or path | Result (sandboxed, `settings-d`) |
|---|---|
| github.com, api.github.com, objects.githubusercontent.com, raw.githubusercontent.com, index.crates.io, static.crates.io, crates.io, static.rust-lang.org, registry.npmjs.org, digitalcorpora.s3.amazonaws.com, downloads.digitalcorpora.org, gitlab.freedesktop.org | reached (HTTP status from the host) |
| codeload.github.com, example.com, pypi.org (not listed) | denied by the proxy (`CONNECT tunnel failed, response 403`) |
| `~/jpdf-corpus`, `~/.cache/jpdf-corpus` (listed) | writable |
| another home path, `/tmp`, the per-user temporary and cache folders (not listed) | denied; `$TMPDIR` inside the sandbox is `/tmp/claude-<uid>`, writable |

The corpus hosts are the ones `tools/corpus` names (digitalcorpora's two hosts,
raw.githubusercontent.com, gitlab.freedesktop.org). #1194's note about the wide-shard build is
met by the `~/.cache/jpdf-corpus` entry and the digitalcorpora hosts.

**This repository is public**, and github.com and raw.githubusercontent.com are on the list, so
a sandboxed session can download the sealed manifest's committed copy over the network. This
was inferred and not run, because running it would fetch the manifest (CONSTITUTION 13). The
file denies stop the copy on disk, not the one on GitHub. §4.1 (the manifest out of the
repository) is therefore needed for CONSTITUTION 13 under isolation, not only for the object
store. It would also end the `reset --hard` failure of §9.3.

### 9.7 What changes in §5 and §6

The settings (§5) become `r2/settings-d.json.in` plus `allowMachLookup` for trustd and the
per-user temporary and cache folders:
- drop `"excludedCommands": ["gh *"]` (gh runs sandboxed);
- add `"network": {"allowMachLookup": ["com.apple.trustd.agent"], …}`;
- add `"~/.cache/jpdf-corpus"` and the per-user temporary and cache folders (their paths are
  per machine: `getconf DARWIN_USER_TEMP_DIR` and `DARWIN_USER_CACHE_DIR`) to `allowWrite`;
- add `raw.githubusercontent.com`, `digitalcorpora.s3.amazonaws.com`,
  `downloads.digitalcorpora.org` and `gitlab.freedesktop.org` to `allowedDomains`.

§6, in order:
1. **Owner:** make a fine-grained token for this repository only (contents, issues, pull
   requests and commit statuses read and write; actions and checks read), stored where the
   driver can read it and sessions can't (a keychain item the driver reads outside the
   sandbox); `gh auth setup-git`; switch `origin` to HTTPS or add an HTTPS push URL.
2. **Owner (proposal for `ops/driver/driver.sh`, protected):** start each session with
   `GH_TOKEN` (that token), `GH_CONFIG_DIR` (a token-free, already migrated folder) and
   `GH_NO_UPDATE_NOTIFIER=1`; remove `worktree-*` branches and stale worktrees after
   sessions.
3. **Agent (`ops/TICK.md` §0, not protected):** EnterWorktree instead of `git worktree add`;
   then `git update-index --skip-worktree ops/judge/corpus/exam.tsv`, `git switch --no-track -c
   t/<issue>-<slug> origin/main`, and push with `git push origin HEAD:refs/heads/<branch>` (no
   `-u`); bring a branch up to date with `gh pr update-branch` when main changed `.claude/`.
   One issue, filed when the owner accepts this section.
4. **Owner:** decide where XCUITest runs (§9.5): a GitHub-hosted macOS runner on PRs that touch
   `apps/macos`, or outside the sandbox on this machine with the residual named.
5. **Owner:** apply §5 as amended here (signed), then run §7 and §9.8.
6. **Owner:** §4.1, now required (§9.6).

### 9.8 The owner's run with the real token

`gh auth token` is the owner's to run, so §9.1 and §9.2 used a dummy token. To repeat them with
a real one (read-only calls and a `push --dry-run`, which writes nothing):

```sh
R2_GH_TOKEN=$(gh auth token) sh ops/proposals/sandbox-reads/r2/run.sh \
  "$HOME/jpdf-scratch-r2-gh" settings-d.json.in gh mach-trustd
```

Expected: `gh api`, `gh pr view`, `gh issue list`, `cargo xtask status` and `owner-issues.sh`
print data, and `git push --dry-run` prints `To https://github.com/…` and exits 0.
