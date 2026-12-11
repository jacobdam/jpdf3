# jpdf-fsio: non-blocking opens for local files, and repository inputs without links

Area: tooling
ISO 32000-2 clauses: none (process hygiene)
Journeys: none
Status: implemented

## Behavior
`tools/fsio` (crate `jpdf-fsio`, `std` only, no dependencies) holds the one copy of the
per-target open flags that `jpdf-cli` and the development tools use when they read a local
file whose type they have just checked (#115 items 2 and 5, audit 0002).

- `OPEN_FLAGS: Option<i32>`: macOS `O_NONBLOCK` (`0x0004`; an open never acquires a
  controlling terminal there, so no `O_NOCTTY`); Linux on x86, x86_64, arm, aarch64, riscv64,
  powerpc64 and s390x `O_NONBLOCK | O_NOCTTY` (`0o4000 | 0o400`, the generic `<fcntl.h>`
  values); `None` everywhere else (mips, sparc, alpha and parisc use other values). One
  `cfg!` chain over a private `LINUX_GENERIC` list selects it.
- `OPEN_FLAGS_KNOWN: bool`: `true` on macOS and the listed Linux architectures, the targets
  whose values the crate knows. It has its own copy of the target list, not `LINUX_GENERIC`, so
  that it stays `true` when `OPEN_FLAGS` regresses to `None` on one of them, whether through an
  arm of `OPEN_FLAGS` or an architecture dropped from `LINUX_GENERIC`. A FIFO test that needs
  the non-blocking open returns early where `OPEN_FLAGS` is `None`, but fails there when
  `OPEN_FLAGS_KNOWN` is `true`, so a filtered or per-package run can't skip on such a target
  (#661). A target dropped from both lists at once is caught only by jpdf-fsio's own tests
  (`flags_are_known_on_ci_targets` and `open_never_blocks_on_a_fifo`, which read the test
  file's third copy of the list), in a run that includes jpdf-fsio.
- `open_nonblocking(path) -> io::Result<File>`: a read-only open with `OPEN_FLAGS` added (plain
  flags when `None`, and on non-unix targets). A FIFO with no writer then opens at once instead
  of blocking, and a terminal never becomes the controlling terminal. Regular-file reads are
  unchanged. The open follows symlinks and accepts any file type: every caller checks the
  opened handle (`File::metadata`, an `fstat`) and refuses anything but a regular file.

Callers (each keeps its own type checks, caps and errors). Every "doesn't block" for them, here
and in their specs, means only that a FIFO open doesn't wait for a writer, and holds only where
`OPEN_FLAGS` is set; elsewhere their opens are plain. `O_NONBLOCK` doesn't make other slow
opens return (a stalled network or FUSE filesystem still blocks):
- `jpdf-cli` `open_file` (specs/cli/jpdf-cli.md, "Reading FILE" step 2; `read_limited`
  until #1260);
- `jpdf-arlington` `vendor.rs` `read_capped` (specs/tooling/arlington.md item 9 step 4);
- `jpdf-arlington` `read_dir` (the `--tsv` source; the opened handle must still be a regular
  file, `not a regular file` otherwise);
- `jpdf-corpus` `fetch.rs` `verify` (specs/tooling/corpus.md, the cached-file check);
- `jpdf-corpus` `Tier::load`, through `read_repo_input` below (ADR 0044; before it,
  `manifest::load` opened the path with `open_nonblocking` and checked the handle the same way);
- `xtask` `specs.rs` `read_text` (specs/tooling/check-specs.md);
- `xtask` `web.rs` `read_results`, which also gains the opened-handle check: a FIFO or a
  directory at the results path is `<path>: not a regular file` (before: a FIFO blocked the
  open, a directory failed the read with the OS error). A missing file still means no results.

### Repository inputs (ADR 0044, P29)
`read_repo_input(root, rel, cap) -> Result<RepoInput, ReadError>` is the one reader of a file
of the checkout that a development tool parses (today the corpus manifests of `jpdf-corpus
fetch` and `cargo xtask nightly`; docs/adr/0044-a-tool-opens-its-repository-inputs-without-following-links.md).
1. **Paths.** `root` must be absolute with only `/` and plain names (no `.` or `..`, which a
   link could move; callers take it lexically from their crate path), and `rel` relative with
   only plain names, at least one. Anything else is `BadPath`, before any open: the check
   reads both `Path::components` and the path's own bytes split at `/`, since `components`
   drops a `.` after the first component (`a/./b`, a trailing `/.`).
2. **The open refuses every link on the path,** the root and the directories above it
   included, in one step, with nothing checked by name first:
   - macOS: one `open(2)` of `root/rel` with `O_NOFOLLOW_ANY | O_NONBLOCK`; `ELOOP` (a link
     at any component) or `ENOTDIR` (a component that is not a directory) is `Link`.
   - Linux: a walk from `/`. `/` is opened with `O_PATH | O_DIRECTORY`; each directory component
     is opened with `O_PATH | O_DIRECTORY | O_NOFOLLOW` (search permission is enough, as for a
     plain open) through `/proc/self/fd/<fd of the directory opened
     before it>/<name>`, and the last component with `O_NOFOLLOW | OPEN_FLAGS` the same way,
     so every lookup is relative to a directory already open, never to a name. `ENOTDIR` (how
     Linux reports a link opened with `O_DIRECTORY | O_NOFOLLOW`, or a file where a directory
     is needed) on a directory and `ELOOP` on the last component are `Link`. A directory
     swapped for a link after the walk opened it is not followed: the next lookup goes
     through the opened directory.
   - The values, `NO_LINK_FLAGS`: macOS `O_NOFOLLOW_ANY` 0x20000000, `ELOOP` 62, `ENOTDIR`
     20; Linux x86, x86_64, riscv64 and s390x `O_DIRECTORY` 0o200000 and `O_NOFOLLOW`
     0o400000; arm, aarch64 and powerpc64 0o40000 and 0o100000; `O_PATH` 0o10000000, `ELOOP` 40 and
     `ENOTDIR` 20 on all of them. Elsewhere (no values, or a non-unix target, both checked before
     the path rules of item 1; or `/proc/self/fd` absent) the read is `Unsupported`.
3. **The handle is checked:** not a regular file (a directory, a FIFO, a device) is
   `NotRegular`; a link count other than 1 (a hard link, a second name no git checkout makes)
   is `HardLinked(n)`.
4. **The binding is checked before any byte is read:** the path is opened again the same way
   (no link on it), and the first handle is read only if that open reaches the same file
   (device and inode) and it still has one link; otherwise `Changed`, or the second open's own
   error (`Link`, `NotFound`). A hard link whose other name stays while the input's own name is
   removed after the first open (the handle then shows one link) fails here, unread: the name
   leads nowhere or to another file.
5. **The read is capped:** at most `cap + 1` bytes are read from the first handle (`take`),
   and more than `cap` is `TooLarge(cap)`.
6. **The result:** `RepoInput` holds the bytes and `rel`. Its fields are private and
   `read_repo_input` is its only constructor (no `Default`, `From` or `Clone`), so a function
   that takes a `RepoInput` (`jpdf_corpus::manifest::load`) parses only bytes read this way.

A `Link` error on a checkout reached through a linked directory (on macOS `/tmp` and
`/var/folders` are links into `/private`) names the root's canonical path to use instead.

## Persistence
None.

## Undo
None.

## Errors
`open_nonblocking` returns the OS error unchanged (`NotFound`, `PermissionDenied`, …). Callers
map it to their own messages, as before.

`read_repo_input`'s `ReadError` is `<absolute path>: <reason>`, the reason one of: the
`BadPath` rule broken; `a component of the path is a symbolic link or not a directory
(repository inputs are read with no link on their path, ADR 0044)`, followed by `; the
checkout is reached through a link: use its real path <canonical root>` when the root's
canonical path differs from it; `not a regular file`; `has <n> hard links (a repository input
has one)`; `file is larger than <cap> bytes`; `the file changed after it was opened (opened
again before the read, the name led to another file or the file had another name)`; the `Unsupported` reason; or the OS error
unchanged (`NotFound`, …). No reason holds bytes of the file.

## Limits
None of its own. Callers keep their caps (`take(cap + 1)` reads, size checks); this crate only
changes whether the open can block. `read_repo_input` reads at most the caller's `cap + 1`
bytes into one buffer; the walk holds at most two directory handles at a time, and the second open (item 4) runs while the first file handle is still open.

## Security
- Threat: a path swapped for a FIFO between a caller's type check and its open blocks a plain
  open forever (a hung judge run for `jpdf-cli`, which already opened this way; a hung local
  run for the tools, which didn't). Now every caller's open returns and its handle check
  refuses the FIFO.
- Arithmetic: none.
- What broken implementation still passes? A wrong `O_NONBLOCK` value on macOS or Linux
  x86_64/aarch64 hangs `open_never_blocks_on_a_fifo` (10 s timeout) and fails
  `flags_are_known_on_ci_targets` on macOS and Linux x86_64. A wrong `O_NOCTTY` value on Linux
  fails the flags test only, and an `open_nonblocking` that masks `O_NOCTTY` out of the flags
  it passes still passes (no test opens a terminal). A caller that drops its handle check
  is caught only in `read_results` and `read_repo_input`, which have no pre-open type check, so
  their FIFO and directory tests reach the handle check. The other callers check the type before opening,
  so their FIFO tests stop there; dropping their handle check still passes (the swap between
  the two checks is a race no test stages deterministically; specs/cli/jpdf-cli.md lists the
  same for `open_file`).
- What the tests can't see: the other Linux architectures in the list (CI runs x86_64 only);
  their values are the generic ones. On targets where `OPEN_FLAGS` is `None` the open of a
  FIFO still blocks: the FIFO tests are skipped there, and a FIFO swap between a caller's type
  check and its open still hangs it (`read_results`, which has no pre-open check, blocks on
  any FIFO there; `read_repo_input` is `Unsupported` there). The handle checks of
  `read_results` and `read_repo_input` are tested only with a FIFO or directory already in
  place; an
  implementation that checks the path before opening instead would pass those tests too (the
  swap that tells them apart can't be staged deterministically).
- Threat (repository inputs, ADR 0044): a link committed or swapped into the checkout makes a
  tool read another file by the input's name (the sealed manifest beside it, CONSTITUTION 13).
  The open refuses a link at any component, present before the run or swapped in during the
  walk, and the handle check refuses a hard link. Arithmetic: `cap + 1` is `saturating_add`
  and the length compare goes through `u64::try_from`, never `as`.
- What broken implementation still passes (repository inputs)? Hand mutants on 2026-12-08,
  each failing a test: the flag dropped from the macOS open
  (`a_link_at_any_component_is_refused`, `a_tree_under_a_linked_directory_is_refused`); on
  Linux (run in a `rust:1.100.0` aarch64 container), the walk replaced by one open of the
  joined path (those two and the swap test), each prefix opened by name with `O_NOFOLLOW`
  (the swap test), every lookup made relative to the handle of `/` (the swap test); a
  public constructor of `RepoInput` that `Tier::load` uses with a plain read (ADR 0044's
  mutant: `fetch_refuses_a_linked_manifest` in tools/corpus/src/main.rs and
  `corpus_step_refuses_a_linked_manifest` in xtask/src/nightly/tests.rs); `O_PATH` dropped from the
  directory opens (`a_search_only_directory_is_passed`, run as uid 1000 in the container); the
  `take` dropped from the capped read (`the_read_stops_one_byte_past_the_cap`). Dropping the `nlink`
  check fails `a_hard_link_is_refused` by its expected kind. The second open dropped, its
  comparison dropped, or it made a plain open that follows links, each fails
  `a_name_changed_before_the_second_open_is_refused_unread`; a plain open (by name, after the
  walk) as the first open fails the swap test (run as uid 1000 in the container). Still passing: wrong flag values
  for a listed architecture CI doesn't run (only macOS aarch64, Linux x86_64 and aarch64 are
  pinned by `no_link_flags_are_known_on_ci_targets`), and a write moved by a link (ADR 0044
  clause 5: this crate reads only).
- Hard links during the run (PR #1127 S1.1): a process writing the checkout can make the
  input a hard link to another file and remove the input's own name after the open, so the
  handle shows one link; Behavior item 4's second open then finds no file or another one, and
  nothing is read. Not
  defended: a writer that lands three steps each in its own window of the read (the input's
  name removed before the handle check, made again from the other file before the second open,
  and removed again between the second open and its handle check), since a name and a link
  count are never read in one call. Such a writer could as well copy or move the other file's
  bytes to the input's name, which no check can tell from a real input; git commits no hard
  link, so no committed input reaches either path.
- What the tests can't see (repository inputs): a link swapped in between the macOS open's
  own component lookups is the kernel's to refuse (one `open(2)`); the swap test stages the
  Linux race at each directory deterministically through a test-only hook in the walk.

## Accessibility
None.

## Platforms
macOS and Linux as above; other unix targets and Windows open with plain flags.
`read_repo_input` works on macOS and on the listed Linux architectures with `/proc` mounted;
elsewhere it is `Unsupported` (no development tool runs there today). A directory on the path
that grants search but not read permission (a `0711` home directory of another user) is passed,
as by a plain open: the Linux walk opens directories with `O_PATH`.

## Performance
One flag on an open; nothing measurable.

## Tests
- `tools/fsio/tests/open.rs`: `flags_are_known_on_ci_targets` (the exact values on macOS and every
  listed Linux architecture, so the FIFO tests can't skip there); `regular_files_read_normally`
  (200 000 bytes read back whole; a write through the handle fails and leaves the file
  unchanged, so the open is read-only; a missing path is `NotFound`);
  `open_never_blocks_on_a_fifo` (a FIFO with no writer opens within 10 s, its handle is that
  FIFO (the device and inode the path had before the open, so an opener that replaced the path
  fails) and a one-byte write through it fails; skipped where `OPEN_FLAGS` is `None`, except
  that on macOS or a listed Linux architecture a `None` fails the test, so a filtered run of it
  alone can't skip; on a timeout the blocked reader thread is left to end with the test
  process: no join waits for it, so the timeout is reported once the scratch cleanup that
  follows returns). `flags_are_known_on_ci_targets` also checks that `OPEN_FLAGS_KNOWN` is
  `true` on exactly macOS and the listed Linux architectures (the test's own copy of the list).
  The integration-test root forbids `unsafe_code` like the library.
- `tools/fsio/tests/repo_input.rs` (scratch trees under the canonical temporary directory,
  harmless stand-ins only): `no_link_flags_are_known_on_ci_targets` (macOS, Linux x86_64 and
  aarch64 values); `a_tree_without_links_reads` (bytes and path back; a 10-byte file read at
  cap 10 and `TooLarge(9)` at cap 9; a missing file `NotFound`); `a_link_at_any_component_is_refused` (a link at
  `tools`, `tools/corpus`, `tools/corpus/manifests` and the file, each to a same-shaped tree,
  and a file link to a sibling: `Link`, the message naming the path and holding none of the
  stand-in's bytes); `a_tree_under_a_linked_directory_is_refused` (refused with the real path
  named; read under that path); `a_hard_link_is_refused` (`HardLinked(2)`, then read once the
  second name is gone); `a_directory_or_a_fifo_is_refused` (`NotRegular`, the FIFO within 30 s);
  `a_search_only_directory_is_passed` (a mode 0311 directory on the path: read, and a link below
  it still refused; as root the mode is ignored, so CI's unprivileged runner and a non-root
  container run are what show it); `paths_with_dots_are_refused` (a relative root, `..` in the root or the path, a `.` first, inner or
  last in the root or the path, an absolute or empty path; a name starting with dots,
  `tools/.hidden/..x.tsv`, and a root under `.checkout/..root` read, in
  `a_tree_without_links_reads`). The file is unix only, and
  its tests that read or check paths return at once where `NO_LINK_FLAGS` or `OPEN_FLAGS` is
  `None`, except on macOS and Linux x86_64 and aarch64 (the targets of
  `no_link_flags_are_known_on_ci_targets`), where a `None` fails them. That `read_repo_input` is the only constructor of `RepoInput` is
  left to the type and to review (ADR 0044 Enforcement 1, P29); no test reads the source.
- `tools/fsio/src/repo.rs` `the_read_stops_one_byte_past_the_cap`: from a counting reader of
  `cap + 4096` bytes, exactly `cap + 1` are taken (caps 0, 1, 10 and 100 000) and the read is
  refused; exactly `cap` bytes are kept; a 1-byte input at cap `u64::MAX` is read (the `+ 1`
  saturates).
- `tools/fsio/src/repo.rs` `unsupported_targets_refuse` (every target): where there is no
  no-link open (not unix, or `NO_LINK_FLAGS` or `OPEN_FLAGS` is `None`), a read of a file
  under the canonical temporary directory is `Unsupported`, and so is each read with a path the
  path rules refuse (a relative root, a root ending in `..`, a path starting with `..`, an empty
  path): checked before them, so a Windows prefix doesn't make it `BadPath`. Elsewhere it
  returns at once.
- `tools/fsio/src/repo.rs` `binding_tests`
  `a_name_changed_before_the_second_open_is_refused_unread` (unix, a test-only hook at the
  steps `Opened`, `Checked` and `Bound`; `other.tsv` holds 200 bytes against the cap of 100,
  and so does the input in the two `Changed` cases, so in every refusal a read of the first
  handle before the binding check would end in `TooLarge`; each refusal gets its own kind
  instead, and the hook never reached `Bound`): the input a hard link to `other.tsv`, its own name removed right after the
  open: `NotFound`; removed and made again from `other.tsv`: `HardLinked(2)`; removed after the
  open and a symlink to `other.tsv` put at the name before the second open: `Link`; after the
  checks, `other.tsv` renamed over the name, or a second name added: `Changed`; with nothing
  changed, the bytes, after `Bound`.
- `tools/fsio/src/repo.rs` `a_directory_swapped_after_its_open_is_not_followed` (Linux only):
  for the root, `tools`, `tools/corpus` and `tools/corpus/manifests` in turn, the directory is
  renamed away and replaced by a link to a stand-in tree with other bytes right after the walk
  opened it; the first handle is the original file (its device and inode at `Checked`), the
  read returns the original bytes or fails with `Link` (Behavior item 4's second open meets the
  swapped-in link), never the stand-in's bytes, and the hook saw the directory.
- `xtask/src/web.rs` `reads_results_files`: a directory and a FIFO at the results path give
  `<path>: not a regular file` without blocking (the FIFO half only where `OPEN_FLAGS` is
  set; a `None` where `OPEN_FLAGS_KNOWN` is `true` fails the test).
- `tools/corpus/tests/corpus.rs` `manifest_load_refuses_non_regular_files`: the same for the
  regress manifest of a scratch checkout read through `Tier::load` (30 s timeout).
- `tools/jpdf-cli/src/main.rs` `open_never_blocks_on_a_fifo` (now through the crate, skipped
  where `OPEN_FLAGS` is `None` unless `OPEN_FLAGS_KNOWN` is `true`, which fails it, and leaving
  a blocked reader to end with the process).
