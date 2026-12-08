# 0044. A tool opens its repository inputs with no link at any component, in one open; its writes are checked once

Status: proposed (design issue #1064; escalated from #940 / PR #1046). A design ADR merges 24
hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step
5). Kind: product (the development tooling under `tools/` and `xtask/`, ops/areas.toml area
`tooling`).

## The problem class
PR #1046 (#940, part 3 of 5 of #64, the corpus tiers) adds archive rows to `jpdf-corpus build
regress`: it reads a committed pins file (`tools/corpus/manifests/archive-pins.tsv`) and writes
it and the regress manifest into `tools/corpus/manifests/`, paths it resolves by name in the
checkout that also holds the sealed manifest under `ops/judge/corpus/` (CONSTITUTION 13). Its
second reviewer found, round after round, that a path could be made to name another file:
- S2.1 (round 2): the pins path followed a link, so a committed link at it reads the sealed
  manifest. Fixed by a check (`repo_path`: the canonical path must equal the path under the
  canonical root).
- S3.1 and S4.1 (rounds 3 and 4, blocker): the check and the open are two calls, so a link
  swapped in between them is followed.
- S3.2 (round 3, blocker): `--repin` wrote through a linked `tools/corpus/manifests`. Fixed by
  the same check on the output directory.
- S4.2 (round 4, blocker): the root is `CARGO_MANIFEST_DIR/../..`, and `..` resolves through a
  link, so a `tools/corpus` replaced by a link to another checkout moves the root itself; and
  the output directory can be swapped after its check.

The first reviewer accepted the triage's regrade of S3.1 to minor (round 4); the second
rejected it ("documenting the race does not satisfy CONSTITUTION 13"), so it stood as a
blocker at the cap and the PR was escalated with S4.1 and S4.2 open (#940's escalation
comment). The triage named the fix it could not make after the cap: opens relative to a
directory handle, through a new dependency or per-target code in `tools/fsio`.

The same shape is on main, in code the PR doesn't touch: `manifest::load`
(tools/corpus/src/manifest.rs), which `fetch` and `cargo xtask nightly` (xtask/src/nightly.rs)
call on `tools/corpus/manifests/<tier>.tsv`, opens that path with no link check at all, so a
committed link there would make `fetch` read whatever it names; the regress manifest has the
judge's format (specs/tooling/corpus.md item 2).

The class: **a development tool opens a repository input by a name that a link can move, and
checks the name in a separate call, if at all.** Each round found one more name a link could
move.

## Why point fixes don't converge
Each fix closed the name the reviewer had shown and left the next one: the pins path (S2.1),
then the output directory (S3.2), then the time between check and open (S3.1, S4.1), then the
root (S4.2). Any check made by path in one call and used in another has a window between them,
so a check-then-open design always leaves a finding for the next round. The missing decision is
the mechanism: **the open itself must refuse the link**, so there is nothing to check before it.

That is possible in safe `std`, per target, the way tools/fsio already sets its per-target
`O_NONBLOCK` value through `OpenOptionsExt::custom_flags`:
- **macOS:** `O_NOFOLLOW_ANY` (`0x20000000`, `<sys/fcntl.h>`: "no symlinks allowed in path")
  makes one `open(2)` fail with `ELOOP` when any component of the path is a symlink. Checked
  for this ADR on the macOS 26 SDK: `real/f` opens, `lnk/f` (a linked directory) and `real/l2`
  (a linked file) fail with errno 62 (PR #1065 R1.2).
- **Linux:** no single flag in `open(2)` (`openat2`'s `RESOLVE_NO_SYMLINKS` needs a raw
  syscall). The tool walks the absolute path one component at a time from `/`: each directory
  is opened with `O_NOFOLLOW | O_DIRECTORY` through `/proc/self/fd/<fd of its parent>/<name>`
  (the fd comes from the safe `AsRawFd`), and the last component with `O_NOFOLLOW`, so each
  lookup is relative to a directory already opened, never to a name. The flag values are per
  architecture, as `OPEN_FLAGS`' are.
- **Both:** the rule is the same on both targets: no symlink at any component of the absolute
  path, the directories above the root included (macOS's flag has no other reading, since safe
  `std` can't open relative to a directory there). A checkout reached through a linked
  directory (`/tmp` is a link to `/private/tmp` on macOS) is refused with an error that says so
  and names the real path to use; tests build their scratch trees under a canonicalized
  directory. The open also carries tools/fsio's `OPEN_FLAGS` (`O_NONBLOCK`), so a FIFO at the
  input doesn't block the open before the handle can be checked.
- **Other targets, or `/proc` absent:** the read fails with an error naming the reason; no
  development tool runs there today (macOS sessions, Linux CI).

A hard link is a second name for a file and no flag refuses it, but the opened handle tells it:
`MetadataExt::nlink() > 1` on the handle (an `fstat`) means the file has another name, and a git
checkout never makes one (PR #1065 R1.1).

Writes are another matter. Renaming a staged file into place goes by path (`rename(2)`), and on
macOS no flag in safe `std` keeps a rename from following a link swapped into a directory
above it (`renameatx_np`'s `RENAME_NOFOLLOW_ANY` needs a raw call). A write moved that way is
visible: inside the checkout it shows in `git status` and in the PR diff, and a protected path
changed without the owner's signature fails the judge (CONSTITUTION 12); outside the checkout,
the process that moved it could already write there. So writes are checked once, before any
work, and a change during the run is left as the residual below. On Linux the walk's
`/proc/self/fd` paths could also make the staging and the rename handle-relative; the ADR keeps
one write rule on both targets instead, since the residual it would close on Linux stays open on
macOS, where the sessions run.

## The invariant
For every development tool that reads or writes a file under `tools/corpus/manifests/` (a
repository path), today `jpdf-corpus` and `cargo xtask nightly`:
1. **Lexical root.** The tool takes the checkout root from its compile-time crate path by
   removing path components lexically (`Path::parent`), never by resolving `..` on the disk, so
   a link at the crate's own directory can't move the root.
2. **Inputs opened without links, in one open.** A repository input is read only through one
   function (in tools/fsio) that opens it with no symlink at any component of its absolute path
   (the root and the directories above it included), as one `open(2)` (macOS) or a walk from `/`
   of opens each relative to the directory opened before it (Linux), with `OPEN_FLAGS`, never by
   checking a name first; it refuses, from the opened handle, anything but a
   regular file with exactly one link (`nlink == 1`), and reads it within the caller's cap. A
   link present before the run or swapped in during it makes the read fail.
3. **Outputs checked once.** Before any work, the tool refuses an output directory or file with
   a symlink at any component below the root (an output not yet written: its directory), and
   then writes only through the path it checked (staged with `create_new`, renamed into place).
4. **No input bytes in errors.** An error about a repository input names the file, the line and
   what was wrong with it, never bytes read from it (no field value, no line text).
5. **Residual.** A link swapped into the checkout during the run, between the output check and a
   rename, can move a write. It is not defended by the tool (see above); the read isolation of
   ADR 0038 (#988) does not cover it either, being about reads.

## Enforcement
1. **Types:** the reading function returns a `RepoInput` (the bytes and the repository path they
   came from) whose only constructor is that function; `manifest::load` and the pins loader take
   a `RepoInput`, not a `Path`, so no caller can parse a repository input it opened another way.
   Outputs go through one `Outputs` value whose only constructor is the clause 3 check. Each
   command's entry function takes the root as a parameter, so a test can run the whole command on
   a scratch tree.
2. **A lint or gate:** none. A gate that no tool opens a repository path except through
   `RepoInput` would need a Rust text scan of tool code (ops/PRINCIPLES.md P15 allows one only
   where rustc can't decide the rule, and only as an over-read), which would flag every
   `std::fs` call in the tools' tests. The type does the work.
3. **A measurement:** none; there is no quantity to measure.
4. **Reviewer vigilance:** P29 (below), in the brief of every PR touching `tools/corpus/`,
   `tools/fsio/`, `xtask/src/nightly.rs` or `specs/tooling/corpus.md`.

## Verification
Task 1's tests, each with harmless stand-ins in a scratch tree (never the sealed manifest or a
protected path):
- per command (`fetch`, `cargo xtask nightly`'s manifest load, and later `build regress`), run
  through its entry function: a symlink at the manifest, at `tools/corpus/manifests` and at
  `tools/corpus`, and a hard link at the manifest, each make the command fail before any
  request, and the same tree without links works;
- the reading function itself: a symlink at each component, a hard link, a FIFO and a directory
  at the input refused (the FIFO without blocking); on Linux, for each directory the walk has
  already opened (in turn, `tools/corpus`, `tools/corpus/manifests` and every one between the
  root and the input), that directory replaced by a link to a stand-in tree holding other bytes
  right after its open, then the walk continued: the read returns the original bytes or fails, never the stand-in's; on macOS,
  `O_NOFOLLOW_ANY` refusing a link at each component; a tree under a linked directory refused,
  and the same tree under its canonical path read;
- the root derived from a crate path whose directory is a link is still the lexical parent;
- a malformed manifest line whose fields hold a marker string gives an error without it.

Hand mutants, each of which must fail a test: the flag dropped from the open (macOS), the walk
replaced by one open of the joined path (Linux), the walk opening each prefix by name with
`O_NOFOLLOW` instead of relative to the opened parent, or relative to the root's handle (Linux;
each caught by the swap at some directory), the
`nlink` check dropped, a command that loads
its manifest without `RepoInput` (only possible by changing the type, so the mutant is "the type
gains a public constructor and a command uses it"), the root resolved through `..`, a field
value put back into a parse error.

What broken code still passes: a write moved by a link swapped in during the run (clause 5,
by design); a read through `RepoInput` on a target whose flag values in tools/fsio are wrong
for its architecture, where CI doesn't run (the values are reviewed against the target's
`<fcntl.h>`, as `OPEN_FLAGS`' are).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #940 | folded into #1064; its work is tasks 2 and 3 | escalated with PR #1046; its deliverables are unchanged, the code moves to the tasks with P29 applied |
| PR #1046 | closed unmerged; its branch `t/940-regress-sample` (79a9ba9) is tasks 2 and 3's starting point | S3.1 and S4.1 are closed by clause 2; S4.2's root half by clause 1, its write half is clause 5's residual; the PR's other findings were fixed at 79a9ba9 (round 4 triage) |
| #64 | kept | the corpus-tiers umbrella; #940 was its part 3 of 5, now carried by tasks 2 and 3 |
| #653 | kept; waits for task 3 | its wide shards are built disjoint from the regress sample (audit 0009 AO.5), which task 3 commits; its `Depends on:` line names #1064 until task 3 is filed, then task 3 |
| #988 | kept | it measures read isolation for sessions; with clause 2 a tool's own reads no longer rely on it, and clause 5 (writes) is outside it |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | Repository inputs under P29, on main's code: the reading function and `RepoInput` in tools/fsio (per-target flags, the Linux walk, the `nlink` check; specs/tooling/fsio.md); `repo_root` lexical; `manifest::load` taking `RepoInput`, used by `fetch` and `cargo xtask nightly`, each entry function taking the root; manifest parse errors without field values; specs/tooling/corpus.md items 8 and Security; the tests and hand mutants of Verification. About 700 lines. | #1064 |
| 2 | Regress sample 1/2: the archive reader and pins of PR #1046 (branch `t/940-regress-sample` at 79a9ba9: `archive.rs` and its tests, `fetch.rs`'s ranged reads, `sources.rs`'s archive list, the pins file, specs/tooling/corpus.md item 10), merged onto task 1, the pins read as a `RepoInput` (its `repo_path` and `load_repo_pins` replaced); #940's deliverables 1 and 2. Review starts at round 1 with PR #1046's ledger in the brief. About 1 470 lines before the rework: if the count passes 1 500, the member reads (local header, decode, CRC-32, hash) and their tests move to task 3. | #1064, task 1 |
| 3 | Regress sample 2/2: `build regress` publishing archive rows (`build.rs`, `main.rs`'s outputs through the clause 3 `Outputs`, `cargo xtask nightly`'s git-row filter, the committed-manifest tests, ADR 0023's amendment) and the regenerated `regress.tsv` (generated data); #940's deliverable 3. Added to #653's `Depends on:` line when filed. About 800 lines plus the generated manifest. | task 2 |

Each task issue carries `Designed in: #940` and `Depends on:` lines (ops/tick/design-technical.md
step 5); tasks 2 and 3 copy #940's origin (`origin:discovery`) and stay on its exit path.

## What reviewers check against
docs/PRINCIPLES.md P29, added by this ADR:

> **P29. A tool opens its repository inputs with no link at any component, in one open; its writes are checked once**
> - **Invariant:** a development tool that reads or writes a file under `tools/corpus/manifests/`
>   takes the checkout root from its crate path lexically; reads each such input only through
>   tools/fsio's reading function, which opens it with no symlink at any component of its absolute
>   path as one open (macOS `O_NOFOLLOW_ANY`) or a walk from `/` of opens each relative to the
>   directory before it (Linux),
>   and refuses from the handle anything but a regular file with one link; checks each output path
>   for links once before any work and writes only through the checked path; and names no input
>   bytes in an error about a repository input. A write moved by a link swapped in during the run
>   is the one residual.
> - **Decided in:** ADR 0044.
> - **Enforced by:** types (`RepoInput`, whose only constructor is the reading function, and the
>   checked `Outputs`; ADR 0044 task 1); the rest is reviewer vigilance.
> - **Reviewers check:** no repository input is opened by path, checked by name first, or parsed
>   from anything but a `RepoInput`; the per-target flag values match the target's `<fcntl.h>`; the
>   root is not resolved through `..` on the disk; an error about a repository input holds no field
>   value or line text; each command has a test, through its entry function, that a symlink and a
>   hard link at its input make it fail, with harmless stand-ins (never the sealed manifest or a
>   protected path). A finding that reads through a link, present before the run or swapped in
>   during it, is a defect of the tool; one that moves a write by a swap during the run is at most
>   a minor (clause 5).
> - **Paths:** `tools/corpus/`, `tools/fsio/`, `xtask/src/nightly.rs`, `specs/tooling/corpus.md`,
>   `specs/tooling/fsio.md`.

## Requirements on future callers
- A tool that starts reading or writing a corpus manifest or pins file (the `wide` shards of
  #653, ADR 0023 item 7) reads through `RepoInput` and writes through the checked `Outputs`.
- A tool that must also defend its writes against a swap during the run adds handle-relative
  renames (an admitted tooling dependency under CONSTITUTION 9, or per-target code like the
  reading function's), with a new ADR; it doesn't add more checks by name.
- A tool that reads another repository file a link could move to the sealed manifest joins
  P29's scope by an amendment of this ADR.

## Consequences
- Easier: the S3.1 dispute ends with a mechanism, not a ruling: no reviewer has to weigh a race
  against CONSTITUTION 13, because the open refuses the link; #940's work lands in two parts
  instead of one PR past the cap.
- Harder: tools/fsio gains per-target open code for Linux (the walk) and its tests; PR #1046's
  4 rounds are spent, and tasks 2 and 3 are reviewed again from round 1 (the ledger in their
  brief keeps the fixed findings fixed).
- Not covered: clause 5's write residual; the cache directory (specs/tooling/corpus.md item 7),
  which is outside the checkout and chosen by the user: its checks compare canonical paths
  because "is it inside the repository" is a question about where the path really is, and they
  stay as item 7 says; reads by other tools of repository files outside
  `tools/corpus/manifests/` (no finding has named one).
