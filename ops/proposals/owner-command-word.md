# Proposal: an owner command is the comment's first word, in any case, exactly (#630)

Status: **applied** by the owner for #630 (#1098), 2026-12-08, in one signed commit:
`owner-commands.diff` as is, and `test.sh` moved to `ops/protected-tests/hold-automerge/test.sh`
(manifest entry `hold-automerge`, unchanged), which tests it. Proposed for #630 (audit 0007 AS.1
and Codex CX.2, PR #627).
`.github/workflows/owner-commands.yml` is protected (CONSTITUTION 12), so the owner applies
[`owner-command-word/owner-commands.diff`](owner-command-word/owner-commands.diff) with a signed
commit. It is made against main at b9cfb10a (the newest change to the workflow is bb8c0f57).
Its test replaces `ops/protected-tests/hold-automerge/test.sh` (ADR 0014) with
[`owner-command-word/test.sh`](owner-command-word/test.sh), the old harness plus cases; the
manifest entry `hold-automerge` is unchanged. The scheduler's half (`owner_command` in
`xtask/src/next_session.rs`, specs/tooling/next-session.md step 3) is in the same PR and needs no
owner action.

## Problem

The owner's `/hold` is read two ways, and an owner `/Hold` does the opposite of what it says.

- The job's `if:` uses Actions' `startsWith`, which ignores case and matches a prefix, so
  `/Hold`, `/HOLD`, `/holdx` and `/release-notes look wrong` all start the job.
- The script then holds when `[[ "$BODY" == /hold* ]]` (case-sensitive) and releases
  otherwise. So `/Hold` (a phone capitalizing the first letter) marks the PR ready and comments
  `/release applied`, and any owner text starting `/release` releases.
- Until this PR, `newest_commands` in `xtask/src/next_session.rs` copied that reading on
  purpose (since PR #299), so the scheduler too counted `/Hold` as a release and the next
  session re-enabled auto-merge.

Reproduced against main's workflow by the harness below: cases `hold-upper-ready`,
`hold-upper-held` and `hold-upper-text` end in `/release applied` (a held PR becomes ready, a
ready one keeps auto-merge), `no-command-notes` and `no-command-releases` release a held PR, and
`no-command-holdx`, `no-command-comma`, `no-command-vtab` and `no-command-nbsp` hold.

## Proposed change

One reading in both places: a command is the comment's first word, compared to `/hold` and
`/release` in any ASCII case, exactly. The word runs from the body's first character to the
first ASCII whitespace (space, tab, LF, FF, CR: Rust's `is_ascii_whitespace`, which leaves out
U+000B) or the end. Anything else is no command: the workflow comments `no command applied`
and leaves the PR as it is, and the scheduler ignores it. Never a release.

The diff adds, before `err=""`:

```bash
ws=$' \t\n\f\r'
word=$(LC_ALL=C tr '[:upper:]' '[:lower:]' <<<"${BODY%%[$ws]*}")
case "$word" in
  /hold | /release) ;;
  *)
    gh pr comment "$PR" --body "🤖 jpdf-agent no command applied: ..."
    exit 0
    ;;
esac
```

and tests `"$word" == /hold` in place of `"$BODY" == /hold*`. The `if:` filter is unchanged (a
comment above it says why the prefix match is kept: the script decides). `LC_ALL=C` keeps the
lowercasing to ASCII, as the Rust side's `to_ascii_lowercase`. The body is still only
pattern-matched, never run. The `no command applied` comment starts with the tag, so it
starts no job.

## Until it is applied

The scheduler already reads the owner's meaning, while the workflow still acts the old way:

| Owner comment | Workflow today | Scheduler after this PR | Net |
|---|---|---|---|
| `/Hold` on a ready PR with auto-merge on | marks ready (already), comments `/release applied`; auto-merge stays on | held: rule c doesn't pick it, the brief notes it | GitHub can still merge it on green; the owner should use lowercase `/hold` until applied |
| `/HOLD` on a held PR | marks it ready | held | the PR is ready but no session re-enables auto-merge |
| `/release-notes ...` on a held PR | marks it ready | still held (no command) | as the row above |
| a first word that starts with `/hold` but is longer (`/holdx`, `/hold,`, `/hold` followed by NBSP or U+000B) | holds, comments `/hold applied` | no command | the PR is a draft with auto-merge off that the scheduler treats as not held: rule c may pick it (no `ai-review` success, a conflict, a failing check) and the session that works it may mark it ready and turn auto-merge on again, undoing a hold the owner saw confirmed; a later `/hold` or `/release` sets both straight |

## Risk if not applied

The owner's `/Hold` (or `/HOLD`) on a PR about to merge keeps it mergeable and says
`/release applied`; owner text that starts with `/release` releases a held PR. The workflow and
the scheduler also disagree on the rows above.

## Self-check (worker.md step 2, a PR with no spec)

- Input: the comment body is owner text (the `if:` keeps author `jacobdam` and no tag); it is
  read only by a parameter expansion and `tr` from a here-string, never run or interpolated
  into a command line. `gh pr comment`'s body is a fixed string.
- Fails closed once applied: anything but the two words leaves the PR unchanged; the hold and
  release branches, their read-back and failure comments are unchanged. Until it is applied,
  the last row of the table above is the one class of comment where the scheduler can undo a hold the
  workflow made; the owner avoids it by writing `/hold` alone or followed by a space or a line
  break, which both read as a hold.
- Platforms: the job runs on `ubuntu-24.04` (bash 5); the harness also passes on macOS's
  `/bin/bash` 3.2 (the entry lists `linux` and `macos`).

## Tests (ADR 0014)

The new `test.sh` is the old one plus 14 cases and 7 more names in the no-mutation check; no
assertion is removed or weakened.

| Run | Result |
|---|---|
| new test, the proposed workflow, macOS `/bin/bash` 3.2 | 27 ok, 0 failures |
| new test, the proposed workflow, Linux (debian:trixie, bash 5.2.37) | 0 failures |
| new test, main's workflow (macOS and Linux) | 16 failures: the 9 cases above and their 7 mutation-check lines; the 5 other new cases (`hold-crlf`, `hold-tab`, `hold-formfeed`, `release-upper`, `release-upper-lf`) pass on main too, as they should |
| `cargo xtask protected-tests --copy .github/workflows/owner-commands.yml=<the patched copy> --test hold-automerge=ops/proposals/owner-command-word/test.sh` (macOS) | every entry ok |

Hand mutants of the proposed workflow, each killed: lowercasing removed (5 failures); U+000B
added to the word's end set (2); the `case` matching `/hold*` and `/release*` (8); the hold
branch testing `"$BODY" == /hold*` again (4); `exit 0` after `no command applied` removed (8).

## Apply

1. Check nothing changed since: `git log --oneline b9cfb10a..origin/main --
   .github/workflows/owner-commands.yml ops/protected-tests/hold-automerge/` is empty.
2. `git apply ops/proposals/owner-command-word/owner-commands.diff`.
3. `git mv -f ops/proposals/owner-command-word/test.sh ops/protected-tests/hold-automerge/test.sh`,
   so the directory holds no test (ADR 0014 invariant 5: this `.md` and the `.diff` stay as
   the record), and set this file's Status line to the applying commit and the manifest entry
   `hold-automerge` that tests it.
4. `cargo xtask protected-tests` passes (`hold-automerge: ok`, 27 cases) on macOS; CI's
   `ci linux` runs the Linux entry.
5. After merge: an owner `/Hold` on any open agent PR comments `/hold applied`, and a second
   comment `/release-notes x` comments `no command applied` and leaves it a draft; `/release`
   ends the test.
