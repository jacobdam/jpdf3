# Proposal: driver and launcher hardening 4 (audit 0004 AS.1, AS.3; #193)

Status: proposed for #193, 2026-12-07. It changes `ops/driver/driver.sh` (a comment) and
`ops/driver/codex-review.sh` (a check before the networked `cargo fetch`), both protected
(CONSTITUTION 12), so the owner applies it with a signed commit. The diffs are
`ops/proposals/launcher-hardening-4/driver.diff` and `.../codex-review.diff`, made against main at
37af83e (the newest change to either file is eaaa553). Its test is
`ops/proposals/launcher-hardening-4/test-fetch-sources.sh`.

#193's third finding, AC.2 (the Codex launcher's test checked extracted text, not the wired
script), needs no proposal: `ops/protected-tests/` is not protected, so the PR that adds this
proposal also adds case 8 to `ops/protected-tests/codex-review-isolation/test-codex.sh`, which
runs the whole script with only `codex` and `cargo` stubbed (helper `wired.sh`, listed in the
manifest). It passes on today's `codex-review.sh`; deleting the
`-c permissions.jpdf-review.filesystem=...` line, putting `chmod -R u+w` back in `rmtree`, or
replacing the cleanup's `rmtree "$SRC"` with `chmod -R u+w "$SRC" && rm -rf "$SRC"` each fails it
(the last one passed every earlier case).

## Problem

**AS.1 (driver.sh:178-186, the leftover tracking).** `track_tree` records a process only if a
10-second poll sees it as a descendant of the CLI. A helper that calls `setsid` and forks again,
its parent exiting at once, is reparented to launchd within milliseconds, at any point of the
session, and is then never recorded or stopped. The comment says the gap is only a helper that
detaches "within one poll interval before the CLI exits". Reproduced on main 37af83e: with the
driver's `ps_snap`, `tree_keys` and `track_tree` sourced into a scratch script, a perl helper
that did `setsid` and a second fork had parent pid 1 at the next poll and was not in
`SESSION_PIDS` after three polls. macOS gives nothing a same-user process can't leave: no cgroup,
and `ps -E` printed no environment for a child the test itself started (checked on this session's
machine, macOS 26), so an inherited marker variable can't be read either. A real fix
needs a separate user or a sandbox around the session, which is beyond #193. **Proposed:** the
comment states the whole residual risk, as AS.1's own first option says.

**AS.3 (codex-review.sh:219, the pre-sandbox fetch).** `cargo fetch --locked` runs with the
network and the driver's permissions, before Codex's sandbox, over the branch's manifests and
lockfile. `--locked` doesn't stop cargo from contacting a source first: on cargo 1.100.1, a
crate whose `Cargo.toml` gained `foo = { git = "https://example.invalid/foo.git" }` (lockfile
unchanged) made `cargo fetch --locked` try to resolve `example.invalid` ("failed to resolve
address for example.invalid") before any lockfile error, and
`foo = { version = "1", registry-index = "sparse+https://example.invalid/" }` did the same over
HTTP ("download of config.json failed ... Could not resolve host"). So a branch, or a manifest a
session writes under `target/scratch/` that a path dependency reaches, makes the driver contact
any host before the review. No secret goes with it (`env -i`; Codex can't read the cargo git
cache), so the audit graded it low; #193 is `ops-sev:high` for AS.1's reproduction.

**Proposed:** before the fetch, one Python check (the script's `/usr/bin/python3 -I`, 3.9, so
text rules rather than a TOML parser) refuses the run ("a Cargo source other than crates.io (or
no Cargo.lock)", status `unavailable`) unless:

1. every `source` line of `Cargo.lock` is exactly
   `source = "registry+https://github.com/rust-lang/crates.io-index"` and no other line holds
   `://`; the lockfile has no backslash and no `{` (an escape or an inline table could spell a
   source the line rule misses);
2. the root `Cargo.toml` has a `[workspace]` line, so cargo never looks above the export for a
   workspace root;
3. no manifest in the export (any `Cargo.toml`, any case: the volume is case-insensitive) has a
   `git`, `registry` or `registry-index` key in any form a line can hold it (bare, quoted,
   dotted, in an inline table), a backslash, or a multi-line string;
4. every string in a manifest that could be a path out of the export (starting with `/` or `~`,
   or holding `..`) resolves inside it, so no path dependency, member or workspace root reaches a
   manifest outside.

And the fetch itself runs with `CARGO_NET_GIT_FETCH_WITH_CLI=true GIT_ALLOW_PROTOCOL=jpdf-none`:
git's CLI then refuses every transport ("fatal: transport 'https' not allowed", checked on the
same git dependency), a backstop for any git source the text rules miss. crates.io itself is
fetched over HTTP (the sparse protocol, cargo's default; `~/.cargo` has no config that changes
it), so the backstop doesn't touch it.

This repository passes all four (the test copies every tracked `Cargo.toml` and `Cargo.lock`
into its fixture). A false refusal only makes the second reviewer `unavailable` for that run,
which the review records (ops/tick/review.md); it never lets anything through.

## The test

`test-fetch-sources.sh` runs the whole patched script through
`ops/protected-tests/codex-review-isolation/wired.sh` (fixture repositories in a `mktemp -d`
directory, `codex` and `cargo` stubbed) on 33 cases: 6 accepted (the plain fixture, this
repository's manifests, a URL in a non-source value, a version with build metadata, a `..` path
that stays inside, `..` in a word) and 27 refused, each before `cargo` or `codex` runs (10
lockfile cases, 11 manifest cases, 6 path and workspace-root cases). An accepted case also checks
that `cargo` got `GIT_ALLOW_PROTOCOL=jpdf-none` and `CARGO_NET_GIT_FETCH_WITH_CLI=true` and Codex
didn't. On today's script it fails 33 of 33; on the patched copy it passes 33 of 33. Each rule
was removed from a copy in turn and the cases naming it failed (the source-key rule: 1; the
`{` in the key pattern: 1; the escape and inline-table rule: 2; the escape and multi-line
rule: 2; the case-insensitive name: 1; the path rule: 5; the workspace-root rule: 1; the git
environment: all 6 accepted cases).

Before this PR's review, `cargo xtask protected-tests --copy ops/driver/codex-review.sh=<patched>
--copy ops/driver/driver.sh=<patched>` passed all 15 entries on this session's machine (macOS), as
did the run on the live files.

## Apply

1. Apply `driver.diff` and `codex-review.diff` (`git apply`), in a signed commit.
2. In the same commit, move the test: `git mv ops/proposals/launcher-hardening-4/test-fetch-sources.sh
   ops/protected-tests/codex-fetch-sources/test.sh`, fix its usage line, and add to
   `ops/protected-tests/manifest.toml`:

   ```toml
   [[entry]]
   name = "codex-fetch-sources"
   script = "codex-fetch-sources/test.sh"
   targets = ["ops/driver/codex-review.sh"]
   platforms = ["macos"]
   tools = ["bash", "git", "jq"]
   helpers = ["codex-review-isolation/wired.sh"]
   ```

   (The script sources `wired.sh` by its path from the repository root, so the move needs no
   other change.)
3. Run `cargo xtask protected-tests` on the Mac mini: every entry `ok`.
4. Set this file's Status line to the applying commit and the entries that test it
   (`codex-review-isolation-codex`, `codex-fetch-sources`, `codex-review-isolation-driver` for the
   comment's file).

## Risk if not applied

AS.1: the comment keeps understating what the leftover tracking misses, so a later change or
review relies on a guarantee the driver doesn't give. AS.3: a branch or a session-written
manifest can make the driver contact a host of its choice, with the driver's network access,
before every Codex review.
