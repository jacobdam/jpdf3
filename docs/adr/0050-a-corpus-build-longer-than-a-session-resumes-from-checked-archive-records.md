# 50. A corpus build longer than a session resumes from checked per-archive records, and keeps what it read

Status: proposed (design issue #1192; queued by the Planner of 2026-12-09 from #1182). Kind:
product (the `tooling` area: `tools/corpus` and the `wide` run of #583). A design ADR merges 24
hours after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step 5).
Amends ADR 0023 items 5, 7 and 8 as point 9 below says.

## The problem class
The M1 exit (PLAN.md §8) needs the `wide` corpus: 0 panics or timeouts, and the open rate of
what qpdf opens. Three issues wait on it:
- **#1182** (Wide shards 2/2) must commit `tools/corpus/manifests/wide/0001.tsv` and its pins,
  written by `jpdf-corpus build wide-0001 --repin` (#1181, PR #1183). The build reads every
  member it plans: 62 162 members for shard `0001`, about 60 GB (specs/tooling/corpus.md item
  11). The archive host gave about 2.1 MB/s in total on the Mac mini on 2026-12-08 with 16
  parallel ranged reads, the rate the regress build of #1072 also saw, so the build takes about
  8 hours.
- **#583** (the M1 exit run) fetches a shard and runs `jpdf-cli info` and `qpdf --check` on
  each file. `fetch wide-0001` downloads the same members again: about 60 GB, another 8 hours
  at that rate (ADR 0023 item 8: "to download at each run").
- **#798** (the object budget) waits for #583's numbers.

A session is capped at 3 hours (`SESSION_MAX`, 10 800 s, in ops/driver/driver.sh) and may leave
nothing running when it exits (ops/TICK.md §0, Leave nothing running). And the build is all or
nothing: any failure (a request after its 3 attempts, a member that fails its CRC-32) fails the
whole build, and a stopped build keeps nothing (specs/tooling/corpus.md item 10), so a run that
did fit would still lose every archive it had read to one bad request in its last hour.

The class: **a corpus tool run whose network work is longer than a session, with no state
between runs and no proof that a run split across sessions gives what one run gives.**

## Why point fixes don't converge
#1182 lists three ways; each fixes one run, not the class:
1. **The owner runs the build once** on the mini. It builds shard `0001` only: #583's fetch of the
   same shard is another 8 hours, and every later shard (PLAN.md §6.1 rotates one a week) needs
   the owner again. It also turns a technical limit into a standing owner task, which ADR 0011 §7
   keeps for scope, taste or money.
2. **Smaller shards** (an ADR 0023 item 7 change). A shard of about 8 archives (about 7 800
   files, 7.5 GB) would build in about an hour, but PLAN.md §6.1 asks for 50 to 100k files per
   shard, and the M1 exit run needs that many files anyway: the bytes to read stay the same, in
   about eight times as many manifests, builds and PRs.
3. **A resumable build** is the class's answer, but #1182 leaves open what a partial build keeps,
   where, and what a later session checks before it trusts it. Without that, "resume" means
   trusting a file in the cache that nothing ties to the pins, to the code's plan or to the
   bytes.

A longer session (raising `SESSION_MAX`, a protected driver change) or a detached process that
outlives its session (against ops/TICK.md §0) moves the limit without removing it: an 8-hour run
still loses everything to one failure. The missing decision is **what a tool run keeps between
runs and what proves that the output equals one uninterrupted run**.

## Decision
1. **One path.** `build regress` and `build wide-NNNN` read their archive sample (item 10 of
   specs/tooling/corpus.md, `archive::sample_at`) through per-archive records, always. An
   uninterrupted run on an empty cache is the case in which the run itself wrote every record
   it uses; there is no
   separate resume mode and no flag that turns records off.
2. **A record per archive**, in the cache outside the repository (the cache rules of
   specs/tooling/corpus.md item 7 apply), under a `build/<tier>/` directory, one file per sampled
   archive. It holds the archive's URL and pin (length and end blob, ADR 0023 item 5) and, for
   each planned member in directory order, its name, its local header offset (the central
   directory's, which the plan has), the data offset its local header gave when its bytes were
   read, and the git blob id of those decoded bytes. It is written only
   after every planned member of that archive has been read, decoded, CRC-checked and kept
   (point 3), staged under a new name (`create_new`, a name with the run's process id that no run
   reads) and renamed into place, never written through a link.
   **A record is hostile input.** It is opened with no symbolic link followed at its name
   (tools/fsio's `NO_LINK_FLAGS`, specs/tooling/fsio.md) and non-blocking (`OPEN_FLAGS`), and
   the handle must be a regular file (not `fetch`'s cached-file open, which follows links);
   it is read with a cap of 32 MiB (65 535 entries, the zip reader's limit, of at most 339
   bytes each: a 255-byte name, two 20-digit offsets, a 40-digit blob id and four separators,
   fit under it with the header line), and parsed strictly; a blob id must be 40 lowercase hex
   digits before it names a path. A record refused by any of these is not used (point 6).
   **One run per tier at a time.** A run holds an exclusive lock on a file in `build/<tier>/`
   (`File::try_lock`, which the OS drops when the process dies) and refuses to start when
   another run holds it (a usage error), and any other failure of the lock is an error too,
   before any request; the lock file is opened (and created when missing) with the same flags
   as a record and its handle must be a regular file, and anything else at its name is a usage
   error, before any request. Holding it, the run removes the staged names a killed run left
   there.
3. **The build keeps what it read.** Each archive member's decoded bytes are written to
   `<cache>/<tier>/<blob>.pdf` exactly as `fetch` writes a file (a `.part` file created new,
   checked for size and blob id, then renamed; specs/tooling/corpus.md item 6). So the files a
   build read are the tier's fetch cache: `fetch <tier>` on the same cache then finds every
   archive row and downloads none of them. (`regress`'s git rows are read from the bare
   repositories in `<cache>/git/` and are not kept; `fetch regress` downloads them as today.)
   The directory also holds members the merge then drops (a blob id already in `regress.tsv`,
   an earlier shard, or earlier in the shard), so it is a superset of the manifest's rows.
4. **A deadline.** `build` gains a flag that gives a run a number of minutes. Once they have
   passed, no worker starts a member of an archive none of whose members has started; members of
   started archives are finished and their records written. With members claimed in plan order
   (`par_map`), the archives started at the deadline are at most `--jobs` (in practice one or
   two of about 1 000 members each), so a run overruns its deadline by at most the time to
   finish them. A run that ends with an archive still lacking a record exits with a status of
   its own, distinct from 0, 1, 2 and 75, prints how many of the planned archives are done, and
   writes nothing in the checkout: no manifest, no pins and no directory. That is a change for
   `wide`: today the build makes `tools/corpus/manifests/wide` before its first request
   (`Outputs::make_dirs`, specs/tooling/corpus.md item 11); task 1 moves it to the publish step.
   Without the flag a run has no deadline, as today.
5. **A failure keeps the finished archives.** A failure still stops the run (exit 1, the first
   error in archive order, and, with point 4's move, nothing written in the checkout), but the
   records already written stay, so the next run reads only the archives without one.
6. **What a run takes from an earlier one, and what it checks.** Every run plans from scratch
   (the archive tails and central directories, ADR 0023 item 5, against the committed pins or,
   with `--repin`, the host's), so the plan, the header counts, the dedupe and the rendering are
   always the publishing run's own. The one thing taken from an earlier run is each member's
   blob id.
   - **To skip an archive** (not read it in this run), a record must pass point 2's read, its URL
     and pin must equal this run's plan for that archive, and its members (names and local header
     offsets, in order) must equal this run's planned members for it (the data offsets are
     checked at publish). A run that doesn't publish
     checks no more than that.
   - **To publish**, a run checks every record again, those it wrote itself included: each
     member's kept file `<cache>/<tier>/<blob>.pdf` must pass `fetch`'s verification (a regular
     file of the member's size with that blob id) and its CRC-32 must equal the pinned central
     directory's for that member; and the run reads every planned member's local header again
     (one ranged read each, about 62 000 for a shard, through ADR 0023 item 5's checks) and
     computes each member's data offset from it, which must equal the record's: the record's
     offset is where the bytes its blob id and CRC-32 were checked on came from, so a local
     header the host changed between runs fails the record. Each row's data offset is then the
     publishing run's own computation, and also the offset the kept bytes were read at.
   A record that fails any of these is deleted and its archive read again, under the same
   deadline; it is never an error and never trusted. A run prints each record it doesn't use,
   naming the archive and the reason, and the archives it reads.
7. **The pins.** Records are bound to pins: with the committed pins file a record must match
   it; with `--repin` each run takes the host's pins and uses only the records that match them,
   so an archive the host changed between runs is read again and the pins a run writes are the
   ones every record it used matches.
8. **Equality.** By points 1, 6 and 7, the manifest and pins a run publishes are byte for byte
   what one uninterrupted run with the same code, pins and host bytes writes: everything but the
   blob ids is the publishing run's own computation (the data offsets included, from the local
   headers it reads again, each equal to the offset its kept bytes were read at), and each blob
   id is checked against kept bytes whose CRC-32 the pinned directory fixes, the same check a
   one-pass build makes on the bytes it reads at that offset. A local header the host changed
   between runs sends its archive back to be read, so the result is a one-pass build's on the
   host's current bytes (rows, or the CRC-32 failure such a build would report).
9. **ADR 0023 is amended:** item 5's build still hashes each member once, now possibly across
   several runs of point 4, and reads each local header once more when it publishes; item 7's
   shard is built by as many runs as its deadline needs; item 8's "to download at each run"
   holds only on a machine without the build's kept files (point 3): on the machine that built
   a shard, its first fetch reads nothing from the host.

## The invariant
A `build` run writes a manifest and pins in the checkout only when every planned archive has a
record that point 6 checked in that run, and then they are byte for byte the files one
uninterrupted run with the same code, pins and host bytes writes; a run that stops for its
deadline or a failure leaves the checkout as it was and keeps every finished archive's record
and files for the next run. Checkable from outside: stop a build at any archive boundary or
mid-archive, run it again until it publishes, and compare the output with a one-pass build's.

## Enforcement
1. **Types:** the publish step takes only checked archives, as a type whose only constructor is
   point 6's check (task 1 names it), so an unchecked record can't reach the merge. A record
   written by the same run goes through the same constructor.
2. **A lint or gate:** none. No gate runs `build`: it needs the network and hours, and nothing
   about the corpus runs on a PR (ADR 0023 item 8).
3. **A measurement:** task 2 replays the regress build on the real host, stopped and resumed,
   and requires `git diff` against the committed `regress.tsv` and `archive-pins.tsv` to be
   empty (both were written by PR #1046's one-pass build, and #1072's one-pass build of
   2026-12-08 wrote the same manifest again, specs/tooling/corpus.md Performance).
4. **Reviewer vigilance:** P35 (docs/PRINCIPLES.md, added by this ADR) for what the types and
   the tests can't see: a second path for the unstopped run, a write in the checkout before the
   last archive is done, a record used to publish without point 6's check.

## Verification
Task 1's tests, all on the in-memory host the archive tests already use, with the clock
injected:
- (a) a three-archive fixture stopped at each archive boundary and then rerun to the end
  publishes files byte for byte equal to one run's, for a `wide` shard through its build entry
  (with excluded earlier manifests), and for `regress` at the archive sample (`sample_at` and
  the merge, without the git sources, which need the network and which this ADR doesn't
  change; task 2 covers the whole `regress` build on the real host);
- (b) a deadline that passes mid-archive: the started archives finish, only finished archives
  have records, the exit status is the partial one, and the checkout (the manifest, the pins and
  the `wide` directory) is unchanged; an archive's first member starts one second before the
  deadline and not at it;
- (c) each way a record is not used makes its archive be read again (counted in requests on the
  in-memory host) and leaves the output unchanged: it doesn't parse, it is one byte over the
  32 MiB cap (and one at the cap is read), it is a symbolic link, a FIFO or a directory, a blob
  id is not 40 lowercase hex digits, its pin or URL differs, its member list differs (one
  member more, one less, one header offset changed), a kept file is missing, has another size
  or another blob id, or holds other bytes of the same size whose blob id the record carries
  (so only the CRC-32 check catches it); and a local header whose extra field changed on the
  host between runs (same central directory, so the same pin) makes the publishing run read
  that archive again rather than publish the new offset with the old bytes;
- (d) a member that fails after its attempts in the third archive: exit 1, the first two
  archives' records stay, and the rerun reads only the third;
- (e) `--repin` with the host changing one archive between runs reads only that archive again,
  and the written pins are the second run's;
- (f) a second run on the same tier while the first holds the lock is refused; a symbolic
  link, a FIFO or a directory at the lock file's name is a usage error without a hang; and a
  staged record name left by a killed run is removed and never read.
Task 2 measures it on the real host (Enforcement 3).

What still passes: a record and a kept file both replaced by someone who can write the cache,
consistently (the right size, blob id and CRC-32 for other bytes): the cache is the user's own
directory, and that writer can edit the checkout too. A change to the code's plan between runs
is caught (point 6 compares members); a change to how members are decoded is not compared, since
only the decoded bytes are checked, which is what a one-pass build's output depends on. Task 2
replays `regress`'s 200 archives, not a `wide` shard: #1182's own publish is the first real
`wide` run of the mechanism, checked by point 6, and #583's fetch checks each row's blob id once
more against the kept files (specs/tooling/corpus.md item 6).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #1182 | kept; depends on tasks 1 and 2 | It becomes the runs of `build wide-0001` over several sessions (Requirements below); its PR still commits the manifest and pins and closes #653. When the tasks are filed, the filing session adds them to its `Depends on:` line, since this PR closes #1192. |
| #583 | kept | It has the same limit (a cold fetch of a shard is the same 60 GB) and gets the same answer: on the mini, `build wide-0001` leaves the shard in `<cache>/wide-0001/`, so its fetch downloads nothing; its own run keeps the requirements below. It runs on shard `0001`, the only one committed (ADR 0023 item 7). |
| #798 | kept | Unchanged: it waits for #583's numbers. |
| #1181 | closed already (PR #1183) | It added `build wide-NNNN`, which task 1 changes; nothing in it is reopened. |
| #1072 | closed already | Its one-pass regress build of 2026-12-08 measured the host's rate and is the reference task 2 replays. |
| #1192 | closed by this PR | The design issue. |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | **Resumable archive build** in `tools/corpus` (points 1 to 7): the records, the kept files, the deadline flag and its exit status, the record read (point 2's hostile-input rules) and the lock, the publish check with its local header pass, the checked-archive type, and `make_dirs` moved to the publish step; tests (a) to (f); specs/tooling/corpus.md items 5, 7, 10 and 11 (with the lines a run prints: each record not used and why, the archives it reads, the archives done), Errors, Limits (disk: about 60 GB kept per shard) and Tests. Estimate: about 450 lines of code, so about 900 with tests, plus about 120 of spec. | #1192 |
| 2 | **Replay the regress build** on the Mac mini, against the committed pins (no `--repin`, so a host change fails the plan instead of showing as a diff): `build regress` stopped by its deadline at least twice and run until it publishes; `git diff` of `regress.tsv` against main must be empty (else a `bug` issue with the diff, and #1182 waits for its fix), and the archives each run read (printed by the run) must add up to the 200 sampled archives, each read once except an archive read again after its run printed it among the records not used (point 6), so a build that ignores its records fails the replay; record the runs, their times, the publishing run's header pass and kept-file check times in specs/tooling/corpus.md Performance. About 90 minutes of network, under 50 added lines. | task 1 |

## What reviewers check against
P35, added to docs/PRINCIPLES.md by this ADR, in particular its Reviewers check line: "no write
in the checkout (a manifest, pins, a directory) before every unit has a record checked in that
run; no record used to publish unchecked, including one the same run wrote; no field of an
output taken from a record but what the record exists for (the blob ids); a deadline test with
a unit started one second before it and none at it; a test that stops at each unit boundary
and compares the resumed output with one run's." Paths: `tools/corpus/`,
`specs/tooling/corpus.md`, and the module of #583's run when it exists.

## Requirements on future callers
- **#1182's runs.** Each session working #1182 runs, on the Mac mini, with the cache every run
  uses (the default `$HOME/.cache/jpdf-corpus`, or one `JPDF_CORPUS_CACHE` given on every run),
  `build wide-0001 --repin --jobs 16` as a background task with a timeout above its deadline,
  and waits for it before its last turn (ops/TICK.md §0). The deadline must keep the whole run
  (the plan, the deadline, point 4's overrun of up to about two archives, and on the last run
  the header pass and kept-file check, which task 2 measures) under the driver's `BG_QUIET_MAX`
  (5 400 s in ops/driver/driver.sh: a session whose turn ended with a background task listed
  and no log output is stopped after it, killing the build), not only under `SESSION_MAX`:
  about 50 minutes, less on a run that may publish if task 2's numbers say so. The first run
  opens a draft PR for #1182 holding its journal entry; while a run ends partial, its session pushes
  its record commit there and says how many archives are done in the PR body, and no
  `ai-review` is posted, so the next session picks the draft PR under rule c (ops/TICK.md §2).
  The run that publishes commits the manifest and pins to that PR, which is then reviewed as any
  work PR. No run deletes records or kept files by hand. At 63 archives in about 8 hours, that
  is about ten sessions.
- **Sandboxed sessions.** ops/proposals/sandbox-reads.md (#1194), as written, lets a session
  write neither `$HOME/.cache/jpdf-corpus` nor reach `digitalcorpora.s3.amazonaws.com`. If it is
  applied before #1182's runs end, they need a cache under a path it allows to be written (and
  every run the same one) and the archive host allowed, which is the owner's change.
- **#583's run.** Every step of it that may take longer than a session is resumable the same
  way (P35): `fetch` already is per file (verified files are kept; `.part` files are never
  read); the run over the files keeps each file's result outside the checkout, bound to the
  file's blob id and to the binaries it ran (`jpdf-cli`, `qpdf`), and its report equals one
  uninterrupted run's; or the PR measures that the run fits in one session and says so. The
  run goes over the manifest's rows (by blob id), never over the files in `<cache>/wide-NNNN/`,
  which also holds the members the merge dropped (point 3). Before
  a later shard is built on the same machine, the previous shard's `<cache>/wide-NNNN/` and
  `<cache>/build/wide-NNNN/` are removed (about 60 GB each; the mini had 192 GiB free on
  2026-12-09).
- **Later shards** (the weekly rotation of PLAN.md §6.1, after M1): each one is the same
  sequence of runs, about ten sessions of network per shard. Who schedules them is not decided
  here.

## Consequences
- Easier: a request that fails in hour 7 costs one archive, not the build; the shard's fetch
  on the building machine is free; any slice of a long build fits a session.
- Harder: the cache holds about 60 GB per built shard (and about 11 GB of `regress`'s archive
  rows once it is built again), and the records are one more file format to parse as hostile
  input; the publishing run re-reads every kept file locally and every local header from the
  host (task 2 measures how long); a run's deadline is bounded by the driver's `BG_QUIET_MAX`,
  so a shard takes about ten sessions.
- The records exist on one machine: a session on another machine starts from nothing.
- Not covered: a writer of the user's cache (Verification); the time a run over files takes in
  #583, which its own PR measures.
