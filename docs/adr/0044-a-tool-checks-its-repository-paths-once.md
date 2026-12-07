# 0044. A tool checks its repository paths once, from a lexical root; a change to the checkout during its run is the isolation layer's

Status: proposed (design issue #1064; escalated from #940 / PR #1046). A design ADR merges 24
hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step
5). Kind: product (the development tooling under `tools/`, ops/areas.toml area `tooling`).

## The problem class
PR #1046 (#940, part 3 of 5 of #64) adds archive rows to `jpdf-corpus build regress`: it reads
a committed pins file (`tools/corpus/manifests/archive-pins.tsv`) and writes it and the regress
manifest into `tools/corpus/manifests/`, paths it resolves by name in the checkout that also
holds the sealed manifest under `ops/judge/corpus/` (CONSTITUTION 13). Its second reviewer
found, round after round, that a path could be made to name another file:
- S2.1 (round 2): the pins path followed a link, so a committed link at it reads the sealed
  manifest. Fixed by a check (`repo_path`: the canonical path must equal the path under the
  canonical root).
- S3.1 and S4.1 (rounds 3 and 4, blocker): the check and the open are two calls, so a link
  swapped in between them is followed. The fix asked for, opening each component relative to
  a directory handle without following links, has no `std` API.
- S3.2 (round 3, blocker): `--repin` wrote through a linked `tools/corpus/manifests`. Fixed by
  the same check on the output directory.
- S4.2 (round 4, blocker): the root is `CARGO_MANIFEST_DIR/../..`, and `..` resolves through a
  link, so a `tools/corpus` replaced by a link to another checkout moves the root itself; and
  the output directory can be swapped after its check.

The first reviewer accepted the triage's regrade of S3.1 to minor (round 4); the second
rejected it ("documenting the race does not satisfy CONSTITUTION 13"), so it stood as a
blocker at the cap and the PR was escalated with S4.1 and S4.2 open (#940's escalation comment).

The same check-then-use shape is on main, in code the PR doesn't touch: `resolve_cache` and
`sub_dir` (tools/corpus/src/lib.rs) canonicalize a path and then create or use it by path, and
`manifest::load` (tools/corpus/src/manifest.rs), which `fetch` and `cargo xtask nightly` call on
`tools/corpus/manifests/<tier>.tsv`, opens that path with no link check at all, so a committed
link there would make `fetch` read whatever it names, and the regress manifest has the judge's
format (specs/tooling/corpus.md item 2).

The class: **a development tool resolves a path in the checkout by name more than once (the
root, a check, then the open), and nothing decides which changes to the checkout it must
withstand.** Each round found one more name a link could move.

## Why point fixes don't converge
Each fix closed the name the reviewer had shown and left the next one: the pins path (S2.1),
then the output directory (S3.2), then the time between check and open (S3.1, S4.1), then the
root (S4.2). Without a decided threat model, a reviewer can always add one more process that
changes the checkout at a worse moment, and no check made by path closes that: any two path
lookups have a window between them. Closing it needs either opens relative to directory
handles (a new tooling dependency, such as `cap-std`, under CONSTITUTION 9's admission, or code
this project can't write under `#![forbid(unsafe_code)]`), or a decision that such a process is
outside what the tool defends.

The missing decision: **what a tool trusts about the checkout.** A link that is in the checkout
when the tool runs (committed, or left by a session) is an input the tool must refuse. A process
that changes the checkout while the tool runs already has the access the change would give it:
it can read the sealed manifest itself or write any file the tool could, and CONSTITUTION 13
binds a session's own reads directly. What stops such a read, whatever path or link a session's
process uses, is the isolation layer that ADR 0038 assigns reads to (its clause 4 lists
symlinks among the isolation layer's residual kinds, and its task 2, #988, measures a read deny
on the sealed manifest in every checkout for the processes a session starts). A tool's own
check adds nothing against that process that the deny doesn't give.

## The invariant
For `jpdf-corpus` (tools/corpus) and every development tool that later reads or writes a corpus
manifest, a pins file or another file under `tools/corpus/manifests/` (a repository path):
1. **Lexical root.** The tool takes the checkout root from its compile-time crate path by
   removing path components lexically (`Path::parent`), never by resolving `..` on the disk, so
   a link at the crate's own directory can't move the root.
2. **One check, at the start, of every component.** Before its first read or write of a
   repository path, the tool refuses it unless every component from the root down to it is a
   real directory (the last one: the file type it expects, or absent for an output not yet
   written): a symlink at any component is an error that names the path. The check runs once
   per path per run, and the tool then uses the path it checked; nothing re-resolves it through
   another name (no second root, no `canonicalize` of the result used as the path).
3. **No input bytes in errors.** An error about a repository input names the file, the line
   and what was wrong with it, never bytes read from it (no field value, no line text), so a
   file read in its place is not shown on the terminal or in a log.
4. **Residual: a change during the run.** A change made to the checkout by another process
   while the tool runs (between the check and the use, or to a directory above the root) is not
   defended by the tool. It belongs to the isolation layer (ADR 0038 clause 4; #988).

## Enforcement
1. **Types:** one function holds clauses 1 and 2 (`repo_root` and `repo_path` in tools/corpus,
   or a shared place once a second tool needs them), returning the checked path; the tool's
   commands take the checked path as their argument, so a command can't reach a repository path
   it didn't check. A type can't force clause 3 or rule out a second lookup by name; those stay
   below.
2. **A lint or gate:** none. A gate that a tool never opens a repository path except through
   the checked function would need a Rust text scan of tool code (ops/PRINCIPLES.md P15 allows
   one only where rustc can't decide the rule, and only as an over-read), which would flag every
   `std::fs` call in the tool's tests. Not worth it for one tool.
3. **A measurement:** none; there is no quantity to measure.
4. **Reviewer vigilance:** P29 (below), in the brief of every PR touching `tools/corpus/`.

## Verification
Task 1's tests, each with harmless stand-ins (never the sealed manifest or a protected path):
a link at the manifest path, at `tools/corpus/manifests`, and at `tools/corpus` in a scratch
copy of the tree, each refused before any read or write, and the same tree without links
accepted; the root derived from a crate path whose directory is a link is still the lexical
parent; a malformed manifest line whose fields hold a marker string gives an error without the
marker. Hand mutants: `repo_path`'s component check dropped, the root resolved through `..`, a
field value put back into a parse error; each must fail a test.

What broken code still passes: a tool that checks a path and then opens a different name of it
(for example the unchecked `root.join(rel)` next to the checked path), when the test tree has
no link at the moment of the open; only review catches that (P29). And by clause 4, a process
that swaps a link in after the check: the tests don't race, by design.

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #940 | folded into #1064; its work is tasks 2 and 3 | escalated with PR #1046; its deliverables are unchanged, the code moves to the tasks with P29 applied |
| PR #1046 | closed unmerged; its branch `t/940-regress-sample` (79a9ba9) is tasks 2 and 3's starting point | its open findings are decided here: S3.1 and S4.1 are clause 4's residual; S4.2's root half is clause 1, its swap half clause 4; the PR's other findings were fixed at 79a9ba9 (round 4 triage) |
| #653 | kept; waits for task 3 | its wide shards are built disjoint from the regress sample (audit 0009 AO.5), which task 3 commits; its `Depends on:` line names #1064 until task 3 is filed, then task 3 |
| #988 | kept; its measurement includes a tool's read through a link | the read deny it measures is what clause 4 relies on; a comment on it asks the measurement to open the canary through a link from a program `cargo run` starts |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | jpdf-corpus repository paths under P29, on main's code: `repo_root` lexical (clause 1); a `repo_path` check of every component (clause 2) for the tier manifests `fetch` and `cargo xtask nightly` read; manifest parse errors without field values (clause 3); specs/tooling/corpus.md items 8 and Security updated; the tests and hand mutants of Verification. About 400 lines. | #1064 |
| 2 | Regress sample 1/2: the archive reader and pins of PR #1046 (branch `t/940-regress-sample` at 79a9ba9: `archive.rs` and its tests, `fetch.rs`'s ranged reads, `sources.rs`'s archive list, the pins file, specs/tooling/corpus.md item 10), merged onto task 1 and reading the pins through task 1's check; #940's deliverables 1 and 2. Review starts at round 1 with PR #1046's ledger in the brief. About 1 500 lines. | #1064, task 1 |
| 3 | Regress sample 2/2: `build regress` publishing archive rows (`build.rs`, `main.rs`'s outputs through task 1's check, `cargo xtask nightly`'s git-row filter, the committed-manifest tests, ADR 0023's amendment) and the regenerated `regress.tsv` (generated data); #940's deliverable 3. Added to #653's `Depends on:` line when filed. About 800 lines plus the generated manifest. | task 2 |

Each task issue carries `Designed in: #940` and `Depends on:` lines (ops/tick/design-technical.md
step 5); tasks 2 and 3 copy #940's origin (`origin:discovery`) and stay on its exit path.

## What reviewers check against
docs/PRINCIPLES.md P29, added by this ADR:

> **P29. A tool checks its repository paths once, from a lexical root; a change to the checkout during its run is the isolation layer's**
> - **Invariant:** a development tool that reads or writes a file under `tools/corpus/manifests/`
>   takes the checkout root from its crate path lexically, refuses before its first read or write a
>   path with a symlink at any component below the root, uses the path it checked without
>   resolving it again by another name, and names no input bytes in an error about a repository
>   input. It doesn't defend against another process changing the checkout during its run; reads
>   that such a process makes are the isolation layer's (ADR 0038 clause 4, #988).
> - **Decided in:** ADR 0044.
> - **Enforced by:** types (the checked path is what a command takes; ADR 0044 task 1); the rest
>   is reviewer vigilance.
> - **Reviewers check:** every read or write of a repository path goes through the check, once, and
>   uses its result; the root is not resolved through `..` on the disk; an error about a repository
>   input holds no field value or line text; each refusal has a test with a harmless stand-in link
>   (never the sealed manifest or a protected path). A finding that needs a link present before
>   the run is a defect of the tool; one that needs another process to change the checkout during
>   the run is at most a minor and goes to the isolation work (#988).
> - **Paths:** `tools/corpus/`, `specs/tooling/corpus.md`.

## Requirements on future callers
- A tool that starts reading or writing a corpus manifest or pins file (the `wide` shards of
  #653, ADR 0023 item 7) goes through the same check and keeps clauses 1 to 3.
- A tool that needs its own defence against a change during its run (one that runs outside a
  session's isolation, for example on a shared machine) adds opens relative to directory handles
  through an admitted tooling dependency (CONSTITUTION 9), with a new ADR; it doesn't add more
  path lookups.
- If #988 ends without a read deny on the sealed manifest for a session's processes, clause 4's
  residual has no owner: the session that closes #988 that way files a `design` issue to revisit
  this ADR.

## Consequences
- Easier: a reviewer can grade a link finding by one question (present before the run, or made
  during it), so the S3.1 dispute doesn't repeat on #653 or later corpus tools; #940's work
  lands in two reviewable parts instead of one PR past the cap.
- Harder: PR #1046's 4 rounds are spent; tasks 2 and 3 are reviewed again from round 1 (the
  ledger in their brief keeps the fixed findings fixed).
- Not covered: a change to the checkout during a run (clause 4); reads by other tools of
  repository files outside `tools/corpus/manifests/` (no finding has named one; a future one
  that matters joins P29's scope by a new ADR); writes to protected paths, which the judge
  refuses without the owner's signature whatever wrote them (CONSTITUTION 12).
