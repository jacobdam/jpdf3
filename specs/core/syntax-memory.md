# jpdf-syntax allocates through `jpdf-mem`

Area: syntax
ISO 32000-2 clauses: none (process memory; the parsing it charges is §7.2, §7.3, §7.5.4–§7.5.6)
Journeys: none (no UI; protects every journey that opens an untrusted file)
Status: implemented

## Behavior
Issue #513, ADR 0017 task 4 (docs/adr/0017-memory-architecture.md §2; principle P8). Every
allocation whose size is a runtime value in jpdf-syntax's non-test code goes through
`jpdf-mem` (specs/core/memory-charging.md), and a refused charge is a typed error. Nothing else
about parsing changes: with no gauge installed (every binary until ADR 0017 task 7) every check
passes and only std's `try_reserve` can refuse, so a file that opened before opens the same way.

1. **One module, `crates/jpdf-syntax/src/mem.rs`,** holds the crate's charging path: thin
   wrappers over the meter's helpers (`push`, `with_capacity`, `extend_from_slice`, `arc`,
   `btree_insert`, `hash_insert`, `admit`, `checkpoint`). The meter is `jpdf_mem::global()`.
   The crate's own unit tests use one `Meter` per test thread instead (item 7); every charging
   wrapper is the same in both builds.
2. **The error.** Every `MemError` (`SoftCap`, `Alloc`, `Overflow`) becomes
   `SyntaxError::LimitExceeded("memory")`, whose text is `limit exceeded: memory`. jpdf-cos and
   jpdf-engine pass a `LimitExceeded` through unchanged, so `jpdf-cli` prints
   `jpdf-cli: limit exceeded: memory` and exits 2 (ADR 0017 §2) once a gauge can refuse.
3. **Checkpoints.** The lexing budget's check (`LexBudget::check`) is also the memory
   checkpoint: after the lexing budget passes, it calls `jpdf_mem::checkpoint()`. That check
   runs in every iteration of the lexer's loops over input bytes (whitespace, comments,
   regular runs, names, literal and hexadecimal strings) and before every token
   (`next_token`), so it is the checkpoint of every loop that tokenizes or consumes tokens: an
   array's or dictionary's items, an xref section's rows, the `/Prev` chain (each section
   starts with a token), and the reference look-ahead. An iteration steps over one byte,
   except a name's `#xx` escape (3 bytes), a literal string's escape (up to 4 bytes: `\` and
   three octal digits; `\` CR LF is 3) and its CR LF fold (2 bytes), and a literal string's run
   of plain bytes (none of `(`, `)`, `\` and CR), which one iteration copies as a span (#1456:
   the per-byte bookkeeping took nearly all of a 16 MiB string's time). A span is at most
   64 KiB (`PLAIN_SPAN`), lies within the run the lexer holds (the next chunk's bytes are read,
   or `NeedData` returned, by the next iteration's `peek`, as before,
   specs/core/reader-input.md), and fills only the room the string's buffer already has, so it
   allocates nothing; a plain byte that finds the buffer full is one iteration of one byte,
   charged and then pushed as before, so the buffer grows only there, by the push's doubling,
   with the same bytes charged when a growth is refused. So while the lexer steps over input,
   checks are at most 4 bytes apart, and 64 KiB inside a literal string's plain run. A span
   also stops where the per-byte loop's next check would first fail: with `L` bytes of the
   string decoded, it is at most `room + 1 − L` (`room`: what is left of
   `max_string_bytes_per_parse` in this parse) and the lexing budget's `remaining + 1` bytes
   long, so the string room and the lexing budget fail at the same counts, with the same
   errors, as one byte per iteration did. Each iteration still peeks its first byte before its
   check, as the byte loop did, so a missing chunk at that byte is `NeedData` before either
   limit is checked there, as before. The memory checkpoint and the cancel signal run once per
   iteration, so once per span. Two kinds of pass over input allocate nothing and have no
   checkpoint: the `startxref` search before any lexing
   (`find_startxref`: a backward scan of at most the file's last 64 KiB, `STARTXREF_WINDOW`),
   and passes over a token the lexer already stepped over (`classify_regular` counting a
   regular run's digits and reading its number), and `Dict::get`'s scan of a dictionary's
   entries, which reads a parsed dictionary and allocates nothing (`fill_from`, which keeps a
   trailer's `/Root` and `/Size`, reads them so since #976; before it, its own loop over the
   entries checkpointed once per entry). With both spent
   at one check, the lexing budget's error (`bytes lexed per job`) is returned and the
   gauge is not read.
4. **Charging sites** (all of the crate's non-test allocations):

   | Site | Charge |
   |---|---|
   | name, literal string (escapes, parentheses, the CR LF fold and a plain byte that finds the buffer full included), hexadecimal string (the implied final 0 included): each decoded byte | `push` |
   | a literal string's other plain bytes (item 3): each span, into the room the buffer has, so it never grows | `extend_from_slice` |
   | array item, dictionary entry | `push` |
   | xref entry | `push` |
   | section offsets seen (`/Prev` loop detection, a `HashMap<usize, ()>` in place of the `HashSet`) | `hash_insert` |
   | section token starts read (the `/Prev 0` check, #1141; a `HashMap<usize, ()>`, one per `startxref` or `/Prev` section read) | `hash_insert` |
   | section span, object span | `btree_insert` |
   | resolve cache entry | `btree_insert` |
   | the `Arc` of a resolved object, also the null of a free, missing or other-generation object | `arc` |
   | a kept trailer key (`/Root`, `/Size`): an exact copy instead of `shrink_to_fit` | `with_capacity` + `extend_from_slice` |
   | the kept trailer dictionary | `with_capacity` + `push` |
   | the stable sort of the xref entries | `admit` of `len × 12` bytes, held for the sort |
   | the encrypted open's direct encryption dictionary (#720) | `arc` |
   | the encrypted open's exempt set, one entry per reference (#720) | `btree_insert`, after a `checkpoint` |

   The sort allocates its own scratch buffer, of at most `len` entries (std's stable sort),
   so it runs inside
   an admission of that bound (ADR 0017 §2, `admit`), which can only refuse it early.
   `Limits` is copied with `clone`, which allocates nothing (every field is a number).
5. **A refused charge mid-operation** leaves the document as it was, apart from the per-document
   work it already spent: a refused resolve records no span, caches nothing for its own key
   and admits nothing (`retained_bytes` is unchanged but for a dependency it read: an object
   stream's table is a value of its own, read through `read(key)`, and stays cached when its
   entry was made before the refusal; specs/core/resolve-cache.md item 1). The spans a
   dependency read adds follow this item: a table records none, and a compressed object's
   resolve records its object stream's span as its own (taken back with it) until #1240 moves
   spans into the tally. The `Arc` is charged before the object's span is recorded,
   and a span the resolve recorded is taken back when its cache entry is refused, so a failed
   resolve makes no other object overlap. The bytes it lexed and the objects it produced stay
   charged to the lexing budget and `max_objects_per_job`, as for any re-parse. Resolving
   the object again is a new resolve, on the same path as a first one against what the
   document holds by then. A free or missing object (or one of another generation) is null
   again, without parsing, and its null is never cached. An in-use object that isn't cached
   takes the same checks as a first resolve. If its offset now falls inside a span another
   resolve recorded since (past that span's start, before its end), it fails as an overlap
   before any parsing. Otherwise it is re-parsed, so the retry can fail with a per-document
   limit the refused attempt helped spend, or after parsing as an overlap when its bytes run
   past the start of a later span recorded by then (since the refused attempt, or before it
   when that attempt was refused before its own post-parse overlap check), and it is cached
   only when it fits what is left of the retained budget
   (specs/core/resolve-cache.md). A refused open returns no document.
6. **The per-call limits stay** (ADR 0017 §2): `max_string_bytes_per_parse`,
   `max_objects_per_parse`, the lexing budget, the retained budget charged by `alloc_bytes`,
   and every other `Limits` field are checked as before; the memory charge is an extra check.
7. **The test meter.** `#[cfg(test)]` builds of the crate give each test thread its own leaked
   `Meter`, so a test installs its fake gauge (once per meter, memory-charging item 1) and sees
   no other test's reservations, under `cargo nextest` (one process per test) and under
   `cargo test` (one thread per test) alike. A test-only counter (`mem::charges`) counts the
   calls of the charging wrappers; it is not compiled outside tests.

## Persistence
None: in-process accounting only.

## Undo
None.

## Errors
`SyntaxError::LimitExceeded("memory")` from `XrefDocument::parse`, `XrefDocument::resolve` and
the parser, whenever the meter refuses a charge or a checkpoint. No new variant, so the
`SyntaxError` → `CosError` → `EngineError` conversions are unchanged.

## Limits
- The soft cap `S` of the installed gauge (ADR 0017 §2) now bounds jpdf-syntax: a charge
  passes when `counted + reserved + request ≤ S`. Exact-boundary tests, each with a fake gauge
  whose `S` is the room and that counts nothing, so a run passes exactly when its largest single
  admission fits:
  - a 5000-byte decoded token (literal string, escaped literal string, hexadecimal string,
    name) needs exactly 4096 bytes of room (its growth from 4096 to 8192), and 4095 fails;
  - an array of 200 items needs 4096 (128 × 32-byte objects), a dictionary of 100 entries 3584
    (64 × 56-byte entries); one byte less fails;
  - 1000 xref entries need 12 000 bytes (the sort's admission), and 11 999 fail.
- A checkpoint fails once the counted and reserved bytes alone pass `S` (item 3); the refusal
  sweep (Tests) reaches it at every read.
- No limit is raised or removed (CONSTITUTION 4).

## Security
- **Panics:** every refusal propagates as an error through `?`; the sweep test refuses at each
  gauge read of a file that reaches every site and finds no panic and no other answer. No
  caller of a charging wrapper discards its error: `parse_section`'s first-token and
  `is_xref_stream`'s look-ahead turn only `Malformed` into "not a section", so the memory error
  passes through them unchanged.
- **Arithmetic:** the sort's bound is `len.checked_mul(12)` (an overflow is the memory error);
  the helpers compute their own requests with checked arithmetic (memory-charging item 5).
- **Bypassed limits:** the memory check is in addition to every per-call limit (item 6), and the
  lexing budget keeps its precedence (item 3), so no existing error changes for a file that
  stays under `S`.
- **What broken implementation still passes?**
  - A site that allocates outside `jpdf-mem` while the charge count is unchanged (a second,
    uncounted allocation next to a counted one). `every_allocation_site_is_a_charge` pins the
    count of each operation, so a site moved off the path fails it; a new uncharged allocation
    next to the existing ones does not. ADR 0017 task 6's lint (`cargo xtask mem-lint`,
    specs/tooling/mem-lint.md) makes the std methods it lists fail; an allocation through a
    method it doesn't list is a P8 reviewer check.
  - A copy of input-sized data through `Clone`, `ToOwned`, `From`/`Into` or `Extend`, which
    neither the counter nor the lint sees (ADR 0017 §3). The crate's non-test code has none
    (the `Arc::clone` of a cached object copies a pointer); new ones are a P8 reviewer check.
  - A checkpoint, or a helper's admission, that reads the gauge but ignores its answer, on a
    path the two sweeps reach: they refuse one read at a time and the run must end at that
    read. `a_refusal_at_any_check_is_the_memory_limit` reaches every site of item 4 and a
    comment; `every_push_path_propagates_a_refusal_at_its_growth` puts each decoded-byte path
    (plain byte, nested `(` and `)`, CR LF fold, each named escape, octal and unknown escapes,
    hex pair, implied final 0, name byte, `#xx`) and the array and dictionary pushes at the push
    that grows its buffer; `the_xref_stream_probe_propagates_a_refusal` refuses each read of the
    cross-reference stream probe. A path none of these fixtures reaches at a refused read passes
    (a new one, or an existing one not listed here).
  - A checkpoint left out of a loop whose other checks still run: the tests count reads per
    loop for the lexer's loops (`every_input_loop_checkpoints`); the trailer has no loop of its
    own since #976 (`fill_from` reads its two keys as `Dict::get` does, and
    `the_trailer_parts_charge_only_the_kept_keys` pins that ignored entries read no gauge); a
    new loop is a P8 reviewer check.
  - A sort whose admission is dropped before the sort runs (spec item 4, "held for the sort"):
    the fake gauge counts nothing during the sort, so no test sees when the reservation ends
    until task 7's allocator counts the scratch. This is a P8 reviewer check.
- **What these tests can't see:** the bytes really handed out (no allocator counts them until
  task 7), the scratch the sort really takes (only its bound is admitted), and the B-tree and
  hash-table estimates (memory-charging item 5): the measurement of ADR 0017 task 8 covers them.

## Accessibility
None (no UI).

## Platforms
The same on every platform. The literals in the boundary tests assume 64-bit layouts (a
32-byte `Object`, a 56-byte dictionary entry, a 12-byte xref entry), which the tests assert
first; they pass on aarch64 and x86_64.

## Performance
One checkpoint per iteration of item 3 (one byte, the few bytes of an escape or the CR LF
fold, or a literal string's plain span): the meter's reservation load and a `OnceLock` read,
and a gauge read when a gauge is installed. With the lexing budget's check (its trace event,
cancel signal and refusal) it took about 10 ns a byte, so `re-resolve`
(specs/tooling/limits.md, about 1164 MiB of strings lexed) ran 12.8 s on the Mac mini; in
spans of up to 64 KiB, 0.9 s, with every limits case's counted peak within 4 bytes of main's,
the length main's longer `--out` path added (#1456).
No allocation is added except the trailer keys' exact copies (at most 2 of 4 bytes) in place
of `shrink_to_fit`.

## Tests
`crates/jpdf-syntax/src/mem_tests.rs` (a fake gauge per test thread) and `mem.rs`:
- `a_decoded_token_needs_its_growth_exactly`, `a_container_needs_its_growth_exactly`,
  `the_entry_sort_admits_its_scratch_bound_exactly`: the boundaries under Limits, each found by
  bisection and then checked at the room and one byte under it.
- `every_input_loop_checkpoints`: 2000 more bytes or tokens in a loop (literal string escapes
  `\n`, hexadecimal string, name, whitespace, a regular run of zeros, comment, array items,
  dictionary entries, xref rows) give at least 2000 more gauge reads, though the buffers grow
  only about 11 more times; 20 × 64 KiB more plain bytes in a literal string give at least 20
  more (#1456; through `FileBytes` a span also ends at each 64 KiB chunk and the doublings read
  the gauge, so this doesn't pin `PLAIN_SPAN`); 60 more zeros in the generation of
  `1 <generation> R` (the reference look-ahead) give at least 60 more.
- `cancel_tests::a_plain_runs_spans_are_each_checked_and_at_most_64_kib` (#1456): on a slice
  input (one run, no chunk boundary), 300 000 plain bytes parsed with the cancel signal set at
  each check in turn: the bytes lexed at consecutive checks differ, in order, by exactly the
  steps of a model of item 3 (a byte at full capacity pushed, doubling it to at least 8; else
  a span filling the room left, at most 64 KiB), among them a 65 536-byte and a 65 535-byte
  span; `PLAIN_SPAN` at 65 535, 65 537 or `usize::MAX` fails it. It pins the spans of this
  input only: a bound that differs from 64 KiB only on other inputs (one that grows with a
  longer run, say) is not seen.
- `mem_tests::each_span_reads_the_gauge` (#1456): on a slice, 196 609 and 196 610 plain bytes
  grow the buffer alike and the second takes one more span: exactly one gauge read more. It
  pins that span's read; that every span's check reads the gauge rests on the checkpoint being
  part of `LexBudget::check`, whose cancel signal the test above sees at every span.
- `mem_tests::a_refused_string_growth_leaves_its_bytes_charged` (#1456): 5000 plain bytes on a
  slice with room for every growth but the one from 4096 to 8192 bytes: the memory error with
  the `(` and 4097 string bytes lexed, as the byte loop left them; the room lifted, the retry
  in the same job parses at a lexing budget of 9100 bytes and is `bytes lexed per job` at 9099
  (a span that grew the buffer before it was charged left 1 byte lexed). It pins the parser's
  tally. No test retries a resolve after a refused string growth:
  `a_retry_needs_the_refused_bytes_in_the_lexing_budget` retries one refused at its cache entry,
  after the parse.
- `mem_tests::a_long_strings_spans_are_in_its_record` (#1456): the resolve record of a
  300 000-byte string, one of whose spans is a full 64 KiB chunk, has as many events as a
  1-byte string's and 299 999 more bytes lexed in them, so a cached replay charges a later job
  for the spans. It pins the bytes, not their event kinds, which are `Frame::append`'s merge.
- In `boundary_tests.rs` (#1456), each passing on the per-byte loop before the spans too:
  `lexing_budget_stops_a_long_string_at_the_byte_loops_count` (a 140 000-byte string at
  budgets around 65 536 and 131 072 and at its end: `bytes lexed per job` after `max + 1`
  lexed bytes; its whole length parses), `string_room_stops_a_long_string_at_the_byte_loops_count`
  (rooms around the same boundaries: `string bytes in one object` after the `(` and `room + 1`
  string bytes; a room of its length passes),
  `a_long_string_with_specials_after_its_spans_decodes_as_before` (CR LF, a lone CR, nested
  parentheses, escapes and a line continuation after runs of 65 535 and 65 537 bytes), and
  `a_long_strings_buffer_doubles_as_the_byte_loops_did` (4 bytes, then 200 000 plain ones: a
  capacity of 2^18; a span not held to the room the buffer has fails it).
- `a_refusal_at_any_check_is_the_memory_limit`: a file with two sections, free, missing and
  other-generation objects, strings with escapes, hexadecimal strings, names, arrays,
  dictionaries, references and a comment (an unknown escape at the byte that grows its
  buffer); each gauge read refused in turn, alone, the open or the resolve making it fails with
  the memory error and reads the gauge no more; refused at every read, the same resolve fails
  the same way; lifted, every object resolves to the unrestricted run's value and the cache
  holds the same bytes.
- `every_push_path_propagates_a_refusal_at_its_growth`: the paths listed under Security, each
  parsed with each gauge read refused in turn, alone: the memory error, ending at that read.
- `the_trailer_parts_charge_only_the_kept_keys` (`the_trailer_loop_checkpoints_each_entry`
  before #976): 3 ignored entries read no gauge; a kept key's buffer reads it, each read
  refused alone is the memory error ending there, and two kept keys read twice as many.
- `a_retry_pays_the_per_document_budgets_again`: a resolve refused at its cache entry, then
  lifted, at `max_objects_per_job` 3 (the open's 2 objects, the refused resolve's 1: the
  retry is that limit's error) and 4 (the value, cached); the refused resolve leaves the lexing
  budget used exactly as a successful one does, and only the section's span.
- `a_retry_needs_the_refused_bytes_in_the_lexing_budget`: the same refusal with a lexing budget
  of exactly the open's 73 bytes plus 12 for each of the two resolves: at 97 the retry returns
  the value, at 96 it is `bytes lexed per job`.
- `the_xref_stream_read_propagates_a_refusal`: a file whose one section is a cross-reference
  stream, and a hybrid file whose `/XRefStm` is that stream, each gauge read refused in turn,
  alone: the memory error, ending at that read (not "expected 'xref'", nor the `/XRefStm`
  ignored); unrefused, both open with the stream read (#575).
- `a_refused_resolve_records_no_span`: object 2's entry points inside object 1's string (so
  object 2 overlaps object 1 once object 1 is read, the control); refused at each read of
  object 1's resolve, alone, and lifted, object 2 still resolves to `true`.
- `a_retry_overlaps_a_span_recorded_before_its_refused_attempt` (item 5, #765): the same
  file; object 2 is resolved first, then object 1 is refused at its first gauge read (the
  memory error, after that one read); lifted, the retry of object 1 is the overlap at object
  1's offset, as the control with nothing refused is on its first try.
- `every_allocation_site_is_a_charge`: the charge count of an open (22, listed term by term),
  a resolve (6), a cached resolve (0), a free, a missing and an other-generation object (1
  each), and of one parse per decoded-byte path (literal, escapes, CR LF, nested parentheses,
  hexadecimal, odd hexadecimal, a `#xx` name escape, array, dictionary; since #1456 the `b`
  of `(ab)` is a span's `extend_from_slice`, still one charge), and the named escapes
  `\n \r \t \b \f`, one push each and decoded to their bytes.
- `tests/global_meter.rs` (`the_process_gauge_bounds_the_public_api`): outside the crate's unit
  tests, a gauge installed with `jpdf_mem::install` bounds `XrefDocument`: a 5000-byte string
  opens and resolves at 4096 bytes of room and fails with the memory error at 4095; with no
  room, the open fails; and `startxref -1`, lexed without allocating, is the bad offset with the
  counted bytes exactly at `S` and the memory error one byte past it.
- `the_lexing_budget_is_checked_before_memory`: both spent at one check → the lexing error and
  one gauge read; one byte more of lexing budget → the memory error from that check.
- `mem::tests::every_mem_error_is_the_memory_limit`: each `MemError` variant maps to
  `LimitExceeded("memory")`.
- Every earlier jpdf-syntax test runs unchanged with no gauge installed.
- `tools/jpdf-cli/tests/dependency_gate.rs`: `jpdf-mem` joins the allowed set
  (specs/tooling/cli-dependency-gate.md).
