# Proposal: the guard's Read rules compare folded spellings (#1100)

Status: **applied** by the owner for #1100 (#1256), 2026-12-10, in one signed commit: `guard.diff`
as is (on main after #1168's apply, with offsets; self-test 367/367), and the test moved to the
manifest entry `guard-read-case`. Proposed for #1100, 2026-12-09. The diff
[`guard-read-case/guard.diff`](guard-read-case/guard.diff) is against main 17e734b
(`.claude/hooks/guard.py` last changed in ec7992d, the guard-dequote apply). The test is
[`test-read-case.py`](../protected-tests/guard-read-case/test-read-case.py), with its hand mutants
in [`guard-read-case/mutants.py`](guard-read-case/mutants.py).

## Problem
On main the guard's Read branch (`check` in `.claude/hooks/guard.py`) compares spellings:

```python
fp = ti.get("file_path", "")
if fp.endswith("exam.tsv") and "ops/judge/corpus" in fp:          # CONSTITUTION 13
    raise Block(...)
full = os.path.normpath(os.path.expanduser(fp))
if any(s in full + "/" for s in SECRET_READ):                     # CONSTITUTION 2
    raise Block(...)
```

The Mac's volumes are case-insensitive (APFS), so `~/.SSH/id_x` names `~/.ssh/id_x`, and a case
alias of the sealed exam manifest names the manifest. Run on main's guard with a Read event,
`~/.ssh/id_x` exits 2 and `~/.SSH/id_x` exits 0; the same holds for `~/.Config/gh/`,
`~/.CODEX/` and every case alias of the manifest's directories and name. The test below finds
58 such paths that main allows.

The manifest test also reads only the raw spelling, so `ops/judge//corpus/<manifest>` (a doubled
slash) and `ops/x/../judge/corpus/<manifest>` pass on main too, whatever their case: neither raw
string contains `ops/judge/corpus`. And a `file_path` that isn't a string (a list, a number,
null) crashes the branch at `.endswith`, which fails open (exit 1).

The Grep and Glob rules (`check_search`, applied with guard-dequote) already compare
lower-cased real paths (`_canon`); PR #1099 (re-proposed as #1168, ADR 0047 task 1) folds the
case of the protected-path write rules. Neither touches the Read branch.

## The change
```python
fp = str(ti.get("file_path") or "")
full = os.path.normpath(os.path.expanduser(fp))
for p in (fp.casefold(), full.casefold()):
    if p.endswith("exam.tsv") and "ops/judge/corpus" in p:
        raise Block("the exam corpus is sealed (CONSTITUTION 13)")
    if any(s in p + "/" for s in SECRET_READ):
        raise Block("reading credentials is not allowed")
```

- Both rules run on both spellings: the raw one, which main's manifest test reads, and the
  normalized one, which main's credential test reads, each folded with `str.casefold`. Every
  check main makes is still made on the same string, folded (`SECRET_READ` and the two literals
  are already lower case, which casefold leaves unchanged), so the change blocks a superset of
  what main blocks. Like main's, the branch never reads the event's `cwd`.
- `casefold` rather than `lower`: it also maps the long s (U+017F) to `s`, so `~/.ſsh/` is
  blocked. Whether APFS treats U+017F as `s` is not measured; on a volume that doesn't, the rule
  only blocks a path that names nothing secret.
- Checking the normalized spelling for the manifest closes the doubled-slash and `..` forms.
- `str(... or "")` makes a missing or non-string `file_path` a string, so the branch no longer
  crashes on it (Claude Code's Read tool sends a string; this only removes the fail-open): a
  list holding a credential spelling blocks, since its `str()` holds the spelling; a number or
  null names nothing and passes.
- The guard's `--selftest` gains nine Read cases: three case aliases (one per `SECRET_READ`
  entry), the long s, a case alias and a doubled-slash form of the manifest, two near misses
  that stay allowed (a sibling corpus file, `~/.sshx/`) and a list `file_path`. 312 cases on
  main, 321 with the diff.

**Not covered: links.** A symlink to `~/.ssh` (main's guard allows `ln -s ~/.ssh k`) is read
through a path with no `.ssh` in it. The guard compares spellings and can't see links; the
OS sandbox is the fix (ops/proposals/sandbox-reads.md, which names links among what only the
sandbox stops; #1194). This proposal keeps the guard's spelling rules consistent until then.

**Not covered: a relative `file_path`.** As on main, it is not joined to the event's `cwd`, so
`judge/corpus/<manifest>` read with `cwd` `ops/` passes (Claude Code's Read tool asks for an
absolute path). Joining it reads `cwd`, which
crashes on a non-string `cwd` today (review round 2 of PR #1251), so it goes with #1252, which
makes the guard validate the event first.

**Overlap with #1168** (the guard.diff of PR #1099, re-proposed): it changes the write rules
(`is_protected_rel`, `is_home_claude`, `check_write_path`) and adds Write cases to the self-test
after the `~/.claude/projects` cases; this diff changes only the Read branch and adds Read cases
after `~/.ssh/id_ed25519`. They share no line, so either applies first and the other still
applies with `git apply` (line offsets only); the steps below check that.

### Security self-check (ops/tick/worker.md step 2, for a PR with no spec)
- **Bypass, both rules (CONSTITUTION 2, 13).** The test runs every `SECRET_READ` entry in its
  exact spelling and up to four aliases (all upper, the second character of each segment upper,
  the last letter upper, the long s where the entry has an s), each as `~/…`, as an absolute
  path under `$HOME` and behind an `x/..` segment, plus each directory itself; the manifest in
  13 spellings (each segment upper case alone, mixed cases, a doubled slash, `./`, `..`),
  absolute and relative, and under another checkout's root; the raw-only form main blocks
  (`ops/judge/corpus/../x/<manifest name>`) and a case alias of it; five events with a
  non-string `cwd` (four blocked, one allowed: the branch doesn't read it); and four non-string
  `file_path` values.
- **Over-blocking.** Near misses stay allowed: `~/.sshx/`, `~/.SSH-notes/`, the parent of each
  credential directory, `ops/judge/exam.tsv`, a sibling corpus file, the corpus README, a
  `.md` file named after the manifest, `docs/EXAM.tsv`, `crates/x/EXAMPLE.rs`, `verdict.py`.
- **Crash.** A guard crash fails open (exit 1); the test counts any exit other than the
  expected 0 or 2 as a failure, and the change removes the crash of a non-string `file_path`.
  A `tool_input` that isn't an object crashes `check` for every tool, and a non-string `cwd`
  the branches that join it (Write and Grep, for two), on main and with the diff; the Read
  branch doesn't read `cwd`. That is outside the Read branch and filed separately (#1252).
- **What a broken guard still passes:** a link (above). The guard never opens the path a Read
  event names, so no case reads a credential or the corpus.
- **Limits:** none added; casefold is linear in the path's length.

## Tests (ADR 0014)
`ops/proposals/guard-read-case/test-read-case.py PATH` copies the guard at `PATH` into a fresh
tree (a `.git` directory and `.claude/hooks/guard.py`, under `$SCRATCH` or the system temp
directory), runs it exactly as the PreToolUse hook does (`python3 -I guard.py`, a Read event as
JSON on stdin, `JPDF_OWNER` removed from the environment) and checks the exit code of each case,
then runs the copy's `--selftest` in that tree: 72 block cases, 16 allow cases, 5 events with
a non-string `cwd`, 4 non-string `file_path` values, the self-test.

Results on 2026-12-09 (macOS, `/usr/bin/python3` 3.9.6):

| Guard | Result |
|---|---|
| main's `.claude/hooks/guard.py` (17e734b) | 33 passed, 65 failed: every block case that changes a letter's case, uses the long s, doubles a slash or uses `..` before `judge` fails, and so do the two case-alias `cwd` cases and all four non-string `file_path` cases (exit 1, a crash); the exact spellings, the raw-only form, every allow case, the other three `cwd` cases and the self-test pass |
| the copy with `guard.diff` applied | 98 passed, 0 failed; its `--selftest` 321/321 |

`cargo xtask protected-tests --copy .claude/hooks/guard.py=<the copy>` on the same Mac: every
entry passes (`rust-lexer-strip-guard` 112 table checks, `guard-reactions` 165 passed).

Hand mutants of the copy (`mutants.py`, 10 replacements): no fold, folding only the raw
spelling, folding only the normalized spelling, checking only the raw spelling, checking only
the normalized spelling, `lower` for `casefold` (killed by the long s), the manifest test on the
raw unfolded path, the credential test on the normalized unfolded path, main's
`ti.get("file_path", "")` for the `str()` line, and joining `cwd` (round 2's R2.1). All 10 are
killed. The raw
spelling's check is kept only so the change never allows what main blocks: the paths it alone
catches (`ops/judge/corpus/../x/<manifest name>`, which main blocks, and its case alias) name,
lexically, `ops/judge/x/…`, no manifest; the test pins both.

## Apply steps (the owner, one signed commit on main)
1. Check that the guard's Read branch didn't change since 17e734b:
   `git log --oneline 17e734b..origin/main -- .claude/hooks/guard.py` prints nothing, or only
   #1168's apply (then step 2 applies with offsets; anything else, ask for a rebased diff).
2. `git apply ops/proposals/guard-read-case/guard.diff`.
3. `python3 -I .claude/hooks/guard.py --selftest` passes (321 cases on 17e734b's guard, more
   after #1168).
4. `git mv ops/proposals/guard-read-case/test-read-case.py ops/protected-tests/guard-read-case/test-read-case.py`
   (committed as 100755, which `git mv` keeps) and append to `ops/protected-tests/manifest.toml`:

   ```toml
   [[entry]]
   name = "guard-read-case"
   script = "guard-read-case/test-read-case.py"
   targets = [".claude/hooks/guard.py"]
   platforms = ["macos"]
   tools = ["python=python3"]
   ```

5. In `xtask/src/protected_tests/tests.rs`, `the_committed_manifest_passes_its_checks`: its
   assertion `3 + 17` becomes `3 + 18`, and its doc comment's "seventeen entries" becomes
   eighteen (one more each if #1168 adds an entry first). In `specs/tooling/protected-tests.md`,
   "The entries on main are seventeen" becomes eighteen, and a paragraph names this entry as
   the others are named: `guard-read-case` (`guard-read-case/test-read-case.py`, on
   `.claude/hooks/guard.py`) is the test written with its proposal,
   `ops/proposals/guard-read-case.md`, applied for #1100; it was not moved from an applied one.
6. ADR 0014 invariant 5: replace this file's `Status:` line with one naming the applying commit
   and the manifest entry `guard-read-case`, and point the test link at its new path;
   `guard.diff` and `mutants.py` stay as records.
7. `cargo nextest run -p xtask --locked` passes, then `cargo xtask protected-tests` on the Mac
   mini.

## Risk if it isn't applied
A session's Read of `~/.SSH/<key>`, `~/.Config/gh/hosts.yml`, `~/.CODEX/auth.json` or a case
alias of the sealed manifest passes the guard (CONSTITUTION 2, 13). Only agent-made text
triggers it (ops-sev:high, ADR 0027 clause 7). Once the sandbox reads of #1194 are applied, the
OS denies those reads whatever their spelling, and this becomes defence in depth.
