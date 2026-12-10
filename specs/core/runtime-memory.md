# jpdf-traits, jpdf-cos and jpdf-cli allocate through `jpdf-mem`

Area: engine
ISO 32000-2 clauses: none (process memory; the page walk it charges is §7.7.3.2)
Journeys: none (no UI; protects every journey that opens an untrusted file)
Status: implemented

## Behavior
Issue #514, ADR 0017 task 5 (docs/adr/0017-memory-architecture.md §2 and §3; principle P8).
The same migration as jpdf-syntax's (specs/core/syntax-memory.md) for the runtime modules of
jpdf-traits, for jpdf-cos and jpdf-engine, and for jpdf-cli's file read and argument list.
With no gauge installed (every binary until ADR 0017 task 7) every check passes and only std's
`try_reserve` can refuse, so a file that opened before opens the same way.

1. **One module per crate** holds its charging path: `crates/jpdf-traits/src/mem.rs`,
   `crates/jpdf-cos/src/mem.rs` and `tools/jpdf-cli/src/mem.rs`, thin wrappers over the
   meter's helpers. The meter is `jpdf_mem::global()`. Each crate's own unit tests use one
   `Meter` per test thread instead (as specs/core/syntax-memory.md item 7 describes), and a
   test-only counter (`mem::charges`, in jpdf-traits and jpdf-cos) counts the calls of the
   charging wrappers. Every charging wrapper is the same in both builds.
   **jpdf-engine** has no runtime-sized allocation (`Document::open` copies `Limits`, whose
   fields are all numbers), so it gets no module; it passes a `LimitExceeded` from jpdf-syntax
   or jpdf-cos through unchanged (`EngineError::LimitExceeded("memory")`).
2. **jpdf-cos** (`flat_page_count`). Each refused charge is `CosError::LimitExceeded("memory")`.

   | Site | Charge |
   |---|---|
   | the kid list (`kid_refs`): exact capacity of the `/Kids` length, after the `max_pages` check | `with_capacity`, then one `push` per kid, each within that capacity |
   | the seen set: a `HashMap<ObjRef, ()>` (in place of the `HashSet`) reserved for the kid count | `hash_reserve`, then one `hash_insert` per kid, each within that reservation |

   Both loops over the kids (building the list, and the walk that resolves each kid) call
   `checkpoint` once per kid, before the kid's own work. The walk's resolves charge
   jpdf-syntax's path (specs/core/syntax-memory.md); a resolve answered from the cache charges
   nothing.
3. **jpdf-traits**. The `conformance` module and its toy backends are test support and are
   compiled only for jpdf-traits' own tests and with the new `conformance` feature (no default
   features), which `jpdf-backends` enables through a dev-dependency (ADR 0017 §3). The
   runtime modules' own code allocates at two sites:

   | Site | Charge | A refused charge |
   |---|---|---|
   | `ImageInputBudget::charge_output`'s copy of a stage output into an exact-length buffer | `with_capacity(len)`, then `extend_from_slice` within that capacity | handled as a failed allocation: the buffer stays as it is with its whole capacity charged to the allowance, and the call returns `Ok` (the copy only gives memory back) |
   | `check_scene`'s clip and layer stack | one `push` per `PushClip` and `PushLayer` | `BackendError::LimitExceeded("memory")` |

   `check_scene` calls `checkpoint` once per command, before checking it. Its stack is also
   bounded by `max_clip_depth` and `max_layer_depth`, which are checked before the push. No
   other runtime module allocates a runtime-sized buffer: `codec.rs`, `crypto.rs`, `font.rs` and
   `image.rs` declare trait signatures that return owned buffers (the backends allocate them,
   behind their own admission, P8), and `StrokeStyle::default`'s empty `Vec` allocates nothing.
   A derived `Clone` allocates when a field, or the active enum variant, copies owned storage
   that is not empty (a `Vec` or a `String`): for example `DecodedImage`, `Bitmap`, `Outline`,
   `StrokeStyle`, `Pixmap`, `ImageColor::Icc`'s profile and `BuiltinEncoding::Custom`'s table
   and names (the list is not exhaustive). For a generic type such as `Decoded<T>` it depends
   on `T`'s `Clone` (an `Arc` clone shares its buffer). No code in jpdf-traits clones one.
   That is a copy through a trait method ADR 0017 §3 can't list, so a caller that clones one
   is a P8 reviewer check, not a site of this module.
4. **jpdf-cli**. A refused charge is the failure `limit exceeded: memory`, exit 2, printed as
   `jpdf-cli: limit exceeded: memory` (ADR 0017 §2). It replaces the earlier text `cannot
   allocate memory for the file` of a failed reservation.
   - The argument list: `start` (which `main` runs) collects `args_os` through `try_collect`
     (its exact size hint is reserved up front, then one `try_push` per argument).
   - `parse_args` copies nothing argv-sized: the file path borrows its argument
     (`Invocation::file` is a `&Path`, no longer a `PathBuf`), and the flags given are a `u32`
     bit set, one bit per flag of the command (at most 32, a test checks every command),
     instead of a growing list.
   - `read_capped`: the buffer is reserved at `min(expected, max) + 1` bytes (`expected` the
     metadata size) through `with_capacity`; the reader (capped at `max + 1` bytes, as before)
     is read in 64 KiB chunks into a stack buffer, and each chunk is appended through
     `extend_from_slice`, so a file that keeps its size never grows the buffer. Each `read`
     call is preceded by a `checkpoint`. `read_to_end` is no longer used (it is on ADR 0017
     §3's list).
   - The metadata checks (not a regular file, larger than `max_file_size`) still run before
     the file is opened, so their errors keep their precedence over the file buffer's charges.
     The argument list is charged before any of them (`start`, which `main` runs), so a
     refused argument list is the memory limit whatever the file.
   - The size limit comes before a growth: a chunk that would take the buffer past `max` is
     `limit exceeded: file size` before its growth is charged, so a source one byte over the
     limit is the size error even when the meter would refuse that growth.
   - **The failure messages** (#802, part 2 of #514). `Failure`'s text is a `Cow<'static, str>`:
     a fixed text (the usage line, `limit exceeded: file size`, the memory failure itself) is
     borrowed, so the memory failure needs no allocation. Every text built from values (an
     argument, a path, a flag name, an OS error or engine error text, a variable name; the 23
     `format!` and `to_string` calls of `main.rs` and `mem.rs` outside their tests) goes through
     `mem::text`: a first pass counts its bytes with a `fmt::Write` that keeps nothing (a
     `Display` that allocates on its own, an OS error text, still does, below), one
     `with_capacity` charges exactly that many bytes, and a second pass appends each piece
     through `extend_from_slice`, so a second pass that came out longer grows the buffer through
     the meter too. A refused charge, and any other formatting error (none of the `Display`
     impls used fails), is the memory failure, exit 2, whatever the exit code of the failure
     being built (so `not implemented: <command>`, exit 3, becomes the memory failure, exit 2).
   - A flag name (`--name=…`, P12) is written by `FlagShown`'s `Display` straight into the
     message: `{:?}` of the name before the first `=`, with its closing quote held back
     (`OpenQuote`) and `=…"` written in its place, so no copy of the name is made. On Windows
     the UTF-16 units before the `=` are decoded one by one (`write_wide`, tested on Unix
     against `{:?}` of the text and std's `\u{d800}` form). Elsewhere (neither Unix nor
     Windows) the bytes are written as `{:?}` of their lossy UTF-8 reading would show them,
     character by character, with no lossy copy (`write_lossy`, tested on Unix against
     `{:?}` of `String::from_utf8_lossy`).
   - `validate_flag`'s `rect` and `color` lists are checked part by part as they are split
     (`exactly`: `n` parts, each passing, and no part after them), so nothing is collected;
     they accept exactly what the collecting check accepted (a test keeps it as the oracle).
   - `start` takes the command's output as an argument (`main` passes the locked stdout), so a
     test sees what a run writes there.
5. **The per-call limits stay** (ADR 0017 §2): `max_pages`, the clip and layer depths, the
   working-bytes limit, the image input allowance and every other `Limits` field are checked
   as before; the memory charge is an extra check. No limit is raised or removed
   (CONSTITUTION 4).

## Persistence
None: in-process accounting only.

## Undo
None.

## Errors
- `CosError::LimitExceeded("memory")` from `flat_page_count`, and so
  `EngineError::LimitExceeded("memory")` from `Document::open`.
- `BackendError::LimitExceeded("memory")` from `check_scene`.
- jpdf-cli: `jpdf-cli: limit exceeded: memory`, exit 2, from the argument list, the file
  read or a failure message's text (and from the engine's errors above).
- No new error variant anywhere, so every conversion between the crates' errors is unchanged.

## Limits
The soft cap `S` of the installed gauge (ADR 0017 §2) now bounds these sites: a charge passes
when `counted + reserved + request ≤ S`. Exact-boundary tests, each with a fake gauge that
gives one read exactly the bytes named (and every other read unlimited room), at that room and
one byte less:
- jpdf-cos, 3 kids, direct and indirect `/Kids`: the kid list needs 24 bytes (3 × 8) and the
  seen set 72 (8 buckets × 9 bytes, `jpdf-mem`'s estimate); on the process meter with every
  object cached, the indirect walk needs a soft cap of exactly 72 and fails at 71 (audit 0008
  CX.4). These gauges count nothing, so each boundary is one request's own size: with a real
  counter (ADR 0017 task 7) the kid list's 24 bytes are counted when the seen set asks for
  its 72, and the room needed is their sum plus whatever else is live, which task 8's
  measurement covers.
- jpdf-traits: 9 nested clips, and 9 nested layers, grow the stack (16-byte entries) by 64,
  64 and 128 bytes;
  `charge_output`'s copy of 10 bytes needs 10 (9: the buffer is kept, capacity 100).
- jpdf-cli: a 100-byte file whose metadata says 100 needs 101 bytes; a file that grew from
  metadata 0 to 100 bytes needs 99 for the growth; 2 arguments need 48 bytes (2 × 24),
  through `start`. With metadata 50 and `max` 100, 100 bytes need the growth and 101 bytes
  are the size error even with the growth refused. Each failure message built from values
  needs exactly its length in bytes, in one charge (26 messages on Unix, 24 elsewhere,
  `every_message_needs_its_length_exactly`; `info`'s output-write failure, the run's last
  read, `the_write_failure_needs_its_length_exactly`); a text whose second pass is longer
  ("ab" counted, "abcd" written) grows the 2-byte buffer to 8 and needs those 6 bytes.

The literals assume 64-bit layouts, which each test asserts first (`ObjRef` 8 bytes,
`(ObjRef, ())` 8, `(bool, u64)` 16, `OsString` 24).

## Security
- **Panics:** every refusal propagates as an error through `?`, except `charge_output`'s, which
  is handled as a failed allocation (item 3); the refusal sweeps (Tests) refuse each gauge read
  in turn and find no panic and no other answer. `read_capped` slices its chunk with `get`, not an
  index. Its readers are std's `File` and, in tests, in-memory slices. A reader that reported
  more bytes than the 64 KiB chunk, while more than that is left under the `max + 1` cap, gets
  the I/O error `read returned more bytes than asked for`; one that reported more than is left
  under the cap would meet `Read::take`'s own assertion first, which is std's and unchanged by
  this PR.
- **Arithmetic:** `min(expected, max) + 1` saturates; the helpers compute their requests with
  checked arithmetic (specs/core/memory-charging.md item 5).
- **Bypassed limits:** the memory check is in addition to every per-call limit (item 5); the
  `max_pages` check and jpdf-cli's metadata checks run before the first charge, so their
  errors are unchanged for a file under `S`.
- **What broken implementation still passes?**
  - A new uncharged allocation next to the charged ones: the charge counts pin the sites, so a
    site moved off the path fails `every_allocation_site_is_a_charge` (jpdf-traits, jpdf-cos),
    and in jpdf-cli the boundary tests fail; an extra allocation beside them does not. ADR 0017
    task 6's lint (#515) makes the std methods it lists fail; until then this is a P8 reviewer
    check.
  - A copy through `Clone`, `ToOwned`, `From`/`Into` or `Extend` (ADR 0017 §3): none in these
    sites; new ones are a P8 reviewer check.
  - A new jpdf-cli message built with `format!` (or a listed one moved back to it): the
    boundary table covers the messages listed in it only, so a new site is caught by #515's
    lint, which denies `format!` and `to_string` in jpdf-cli's binary, and until then by the
    P8 reviewer check.
  - A checkpoint or admission that ignores its answer on a path no sweep reaches: the sweeps
    cover each read of a 3-kid walk (direct and indirect), of a scene with a fill, a clip, two
    layers and their pops, and of a file read that keeps its size and one that grows.
  - A checkpoint left out of a loop: `the_walk_checkpoints_each_kid_twice`,
    `check_scene_checkpoints_every_command` and `reading_checkpoints_every_call` count reads per
    iteration.
  - `charge_output`'s handling of a refused fill: the fill asks for no room beyond the
    capacity just reserved, so it can't be refused, and no test reaches that branch.
- **Bound on the growing-file path:** a source longer than its metadata grows the buffer by
  `jpdf-mem`'s `try_reserve` rule: the new capacity is the largest of the length needed, twice
  the old capacity and 8 bytes (so one growth can more than double it: metadata 0, 100 bytes
  in one read, capacity 1 to 100). A growth happens only for a length within `max` (the size
  check comes first), so the old capacity is below `max` and the buffer never passes
  `max(2 × max, 8)` bytes, whatever `expected` is (a 2-byte source, metadata 0, `max` 2,
  ends at capacity 8). While std reallocates, the old buffer is alive too, so the two together
  hold at most `max + max(2 × max, 8)` bytes: 3 × `max` for any `max` of 4 or more, such as
  `max_file_size` (specs/core/memory-budget.md's known gap). The growth passes the meter.
- **What these tests can't see:** the bytes really handed out (no allocator counts them until
  task 7) and std's own copies (each argument `args_os` copies, the text an OS error's `Display`
  builds in each pass of `mem::text`, the hash table's real size against `jpdf-mem`'s
  estimate, stdout's line buffer).
  ADR 0017 task 8's measurement covers them.

## Accessibility
None (no UI).

## Platforms
The same on every platform; the boundary literals assume 64-bit layouts (above).

## Performance
One checkpoint per kid (twice), per scene command and per 64 KiB read: a gauge read and an
atomic load when a gauge is installed, a `OnceLock` read otherwise. `read_capped` copies each
chunk once more (from its stack buffer into the file buffer).

## Tests
- `crates/jpdf-cos/src/mem_tests.rs`: `the_walk_needs_its_two_charges_exactly`,
  `a_refusal_at_any_read_of_the_walk_is_the_memory_limit`,
  `the_walk_checkpoints_each_kid_twice` (100 more kids give 200 more reads),
  `every_allocation_site_is_a_charge` (8 for 3 kids); `mem::tests::every_mem_error_is_the_memory_limit`.
- `crates/jpdf-cos/tests/global_meter.rs`:
  `the_process_gauge_bounds_the_page_walk_over_cached_objects` (the production meter; 72 and 71
  bytes, every object cached).
- `crates/jpdf-traits/src/mem_tests.rs`: `the_clip_stack_needs_each_growth_exactly`,
  `the_layer_stack_needs_each_growth_exactly`,
  `a_refusal_at_any_read_of_a_scene_is_the_memory_limit`,
  `check_scene_checkpoints_every_command` (2000 more fills give 2000 more reads),
  `the_output_copy_needs_its_length_exactly`, `every_allocation_site_is_a_charge`;
  `mem::tests::every_mem_error_is_the_memory_limit`.
- `tools/jpdf-cli/src/mem_tests.rs`: `the_file_buffer_needs_its_size_exactly`,
  `a_growing_file_needs_its_growth_exactly`,
  `a_refusal_at_any_read_of_the_file_is_the_memory_limit`, `reading_checkpoints_every_call`
  (2000 more one-byte reads give 2000 more checkpoints),
  `the_argument_list_needs_its_size_exactly`, `the_size_limit_comes_before_the_growth`,
  `the_memory_limit_is_exit_2`,
  `every_command_fits_the_flag_bit_set` (the flag bit set that replaced `parse_args`' list);
  `mem::tests::every_mem_error_is_the_memory_failure`. For the messages (#802):
  `every_message_needs_its_length_exactly`, `a_longer_second_pass_grows_through_the_meter`,
  `the_write_failure_needs_its_length_exactly`, `a_refusal_writes_nothing_to_stdout` (a
  one-page `info` run through `finish(start(..))`: with no limit it writes `{"pages": 1}` and
  nothing to stderr in 4 gauge reads; a refusal at each of them, or at a missing file's
  message, writes nothing to stdout, exactly `jpdf-cli: limit exceeded: memory` to stderr, and
  is exit 2), `the_lists_accept_what_the_collecting_check_did` (34 texts); in `main.rs`,
  `tests::write_lossy_is_debug_of_the_lossy_text`, `tests::write_wide_is_debug_of_the_text`.
- The conformance move: `cargo nextest list --workspace` on main (f81f164) lists 1002 tests;
  with #801 it lists 1024, the same 1002 plus #801's 22 tests above (none removed). Run alone
  (`cargo nextest list -p jpdf-traits`, so no other package's dev-dependency enables the
  feature), jpdf-traits lists 166 tests on main and 173 here: the same 166, its 127
  conformance tests among them, plus its 7 new ones.
- Every earlier test of these crates runs unchanged with no gauge installed.
