# 0033. A repeated dictionary key is read by one rule in jpdf-syntax, and a security handler tolerance lands only with its engine table

Status: proposed (design issue #898; escalated from #580 / PR #888). Kind: product (the
standard security handler in `crates/jpdf-crypt` and the dictionary reading of
`crates/jpdf-syntax`, area `syntax`; docs/PRINCIPLES.md P22, and a pointer to it in P14).
Amends ADR 0025's Requirements on future callers 1: its "key twice" value is measured once,
by the repeated-key rule's table (Decision point 2), not in each tolerance's table. A design
ADR merges 24 hours after the latest of: its PR marked ready, its last `ai-review` success,
the owner's last `/release`, unless the owner comments `/hold` (ADR 0011 §7;
ops/tick/design-technical.md step 5). The owner's `/approve` ends the window early.

## The problem class
PR #888 (#580: revisions 5 and 6 of the standard security handler) reached ADR 0010's cap of
four review rounds with three blockers and seven majors open. Its key derivation (Algorithms
2.A, 2.B, 11, 12 and 13) drew findings in rounds 1 and 2 (round 2's S2.5 on the K1 boundary
and S2.8 on the revision 5 hash among them), all fixed by round 3, and none in rounds 3 and 4.
Every blocker and major open after round 4 is about one of two questions the PR answered
itself, inside jpdf-crypt (the open minor S4.9 and nit R4.5, on the probe script and line
wrapping, are about neither; the tasks place them):

1. **A key that appears twice** in the encryption dictionary, its `/CF` or a `/CF` entry.
   ISO 32000-2 §7.3.7 says keys are unique. qpdf 12.4.2 and mutool 1.28.6 read the last value
   (the PR's probe, `crates/jpdf-crypt/probe/r56.txt` on its branch: `udupwrong`,
   `odupwrong` and `u49dupwrong` refused by both, `udupright`, `u49dupright`, `udupsame`,
   `pdupsame`, `lengthdup`, `foodup`, `emnulldup` and `cfreorder` opened by both, and
   `pdupwrong` split: qpdf refuses, mutool opens). jpdf-syntax's `Dict::get` reads the first,
   for every dictionary the other crates read; inside jpdf-syntax, `TrailerParts::fill_from`
   keeps the first usable `/Root` and `/Size`, a second rule, and open PR #870 adds a
   repeated-`/Root` check of its own. #739 (M1, open) owns the rule: it asks whether
   `Dict::get` and `fill_from` should keep the last value, with a near miss for each caller.
2. **Which `/AESV3` crypt filter `/Length` values are read.** The file key of a `/V 5`
   dictionary is the 32 bytes Algorithm 2.A decrypts from `/UE` or `/OE`; `/Length` takes
   part in no derivation. qpdf writes 32 (the PR's vectors). Both engines also open 16 and
   256; S4.3 found that both decrypt an AESV3 stream to the same text at 15 and 17; mutool
   refuses 255 and 257 and opens names and reals; qpdf opened every value probed (round 2's
   triage).

The ledger is on PR #888 (rounds 1 to 4 and three triages) and in #580's
`escalated to design: PR #888` comment. #889 (filed by the PR) holds the `/Length` and
`/Perms` questions it deferred.

The class: **jpdf-crypt decided, one sample at a time, readings that are not its own to
decide (a repeated key, read by one rule for the whole reader) or that need a measured
neighborhood first (a tolerance, P14), so each fix moved the accepted set by the one input
the last reviewer found.**

## Why point fixes don't converge
Each round's fix tried another local rule for a repeated key, and each drew findings of a
kind the previous rule didn't have:
- **c0ff023 (round 1): `Dict::get`, the first value.** S1.1 (blocker): a valid 49-byte `/U`
  followed by `/U /Wrong` opens in jpdf and in neither engine (the triage of 2e2ee9a found
  the same at exactly 48 bytes, `udupwrong`).
- **2e2ee9a (round 2): any repeated key is `Malformed`.** R2.1 and S2.1: it refuses a key
  repeated with the same value, which both engines open. R2.2 and S2.2: the pairwise scan of
  keys has no byte bound.
- **3b2db99 (round 3): a read key twice with different values is `Malformed`, compared
  deeply.** R3.1 and S3.1: the comparison's work grows with the values (8 MiB strings, a
  10-million-entry `/CF` walked before its 64-entry bound). S3.2: a `/CF` repeated with its
  entries reordered is refused, and both engines open it.
- **fc026eb (round 4): only scalars of at most 1024 bytes are compared; a repeated
  dictionary, array, reference or longer string is refused.** S4.1 and S4.2 (blockers) and
  R4.1: identical repeated `/CF` dictionaries and identical 1025-byte `/U` strings are now
  refused, though both engines and 3b2db99 opened them. R4.2, R4.3, S4.4 and S4.5 to S4.7:
  the new comparison's bounds, counts and guards are untested or misstated.

A rule inside jpdf-crypt has to choose between comparing values (unbounded unless capped,
and every cap refuses some identical repeat both engines open) and not comparing them
(reading one value, which disagrees with the engines on some differing repeat unless that
value is the last). Reading the last value needs no comparison of values at all: a lookup
that scans every entry and keeps the last match compares stored keys with the looked-up name
only, as `Dict::get` already does. That is a choice for every dictionary, not for the
encryption dictionary alone: whatever jpdf-crypt chose, the other crates would still read
repeats by `Dict::get`, so the encryption dictionary would read them unlike a page or an
annotation.

The `/Length` fixes followed ADR 0025's history for stream starts: R1.3 found 256 refused and
both engines opening it, so 256 was read; S2.3 found 16, regraded and rejected, so 16 was
read; S4.3 then found 15 and 17. Each value was a sample, and the neighborhood (P14) was
never swept, so the next neighbor was always open.

**The missing decisions:** who owns the reading of a repeated key (one rule, or one per
crate), and what the security handler reads while a tolerance's engine table doesn't exist
yet.

## Decision
1. **One rule for a repeated key, in jpdf-syntax.** How a key that appears more than once in
   a dictionary is read is decided in jpdf-syntax, by #739, for every dictionary the reader
   reads (`Dict::get`, and `TrailerParts::fill_from` and PR #870's check until #739 makes
   them one rule with it). No other crate inspects a dictionary's entries for repeated keys,
   and none refuses, compares or picks among the values of a repeated key itself. jpdf-crypt
   reads every entry of the encryption dictionary, `/CF` and a `/CF` entry through
   `Dict::get`, as it does on main for revisions 2 to 4, after the 64-entry bound
   (`MAX_DICT_ENTRIES`, which counts stored entries, repeats included) is checked; so a
   lookup makes at most 64 key comparisons against a name of at most 127 bytes and no value
   comparison, and the count of lookups (26 at most, PR #888's `lookups_are_bounded`) is
   unchanged.
2. **#739 measures the encryption dictionary too.** Its table has rows for the keys jpdf-crypt
   reads (the shapes of PR #888's probe rows listed above), each with the user, the owner and
   no password, and its rule reads them as the engines agree, refusing where they split
   (`pdupwrong`), as P14 asks of any tolerance. The "key twice" value of ADR 0025's
   Requirements on future callers 1 is measured there, once for every caller: a tolerance's
   own table doesn't repeat it.
3. **The revision 5 and 6 handler lands after #739.** Task 1 depends on #739, so no
   first-value reading of a repeated key ships for the keys the new revisions add (`/OE`,
   `/UE`, `/Perms`) or for their `/U` and `/O`: `udupwrong`, `odupwrong` and `u49dupwrong`,
   which both engines refuse and a first-value reading opens (S1.1), are never opened.
   Revisions 2 to 4 keep main's `Dict::get` reading until #739 changes it for every caller.
4. **A security handler tolerance lands only with its engine table.** Until a P14 table for
   it is committed, jpdf-crypt reads a `/V 5` dictionary strictly: `/O` and `/U` of exactly 48
   bytes, `/OE` and `/UE` of 32, `/Perms` of 16, and an `/AESV3` crypt filter's `/Length`
   absent, 32 (bytes, what qpdf writes) or 256 (bits; R1.3 of PR #888 traced it to ISO
   32000-2 Table 25, both engines open it with no warning, and PR #888 read it from
   2e2ee9a on). Task 1's spec quotes the Table 25 text each of 32 and 256 rests on; a value
   that text doesn't give (Table 25 may name one unit only) is refused by task 1 and
   measured by task 3, like the others. Any other
   integer `/Length` is `Unsupported`, as for `/V 4`, and a non-integer one `Malformed`, as in
   PR #888. ADR 0022 point 11's tolerance (an `/O` or `/U` longer than 48 bytes read by its
   leading 48) stands as decided; it lands in task 3 with its table, not before. The strict
   reading accepts only values ISO 32000-2 gives (and repeats as #739 reads them); the values
   it refuses and the engines open are what task 3 measures.
5. **Task 3 sweeps the neighborhoods** of the `/V 5` values whose length or value both engines
   tolerate, by ADR 0025 point 2's rule for values, each with the user, the owner and no
   password: `/O` and `/U` of every length from 0 to 66 (64, the longest PR #888 probed,
   plus two), then longer tails than ADR 0025 point 2's eight-fold repeat asks (1024 bytes,
   8 MiB, and the parser's string limit `max_string_bytes_per_parse` and one byte under it),
   each tail once all zero and once all 0xFF; `/OE`, `/UE` and `/Perms` of every length from 0
   to 33 and missing; and `/Length` over every integer from -1 to 1024, the 32- and 64-bit
   extremes, reals, names and each other object type, with an AESV3-encrypted content stream
   whose decrypted text the script compares across engines (S4.3, R4.4). The reader then
   accepts exactly the inputs the table marks agreed, each read as the engines read it. ADR
   0022 point 11's "longer values read by their leading bytes" is written as "at least 48
   bytes, up to the parser's string limit" only if every tail row of the table is agreed,
   that limit's rows included (else as the agreed lengths), so the pattern names no length
   the table doesn't cover: a longer string never reaches the handler, and the rows at the
   limit and one under it are its exact-boundary test. Each accepted shape gets its
   `Recovery` kind (ADR 0022 point 9, P11) or, before ADR 0021's `Recovery` type exists, its
   row in the spec naming the kind it will get.

## The invariant
No crate other than jpdf-syntax reads a repeated dictionary key by a rule of its own: for any
dictionary within the 64-entry bound and any key jpdf-crypt reads, the handler's outcome on
the dictionary with that key repeated equals its outcome on the dictionary rebuilt from
`Dict::get`'s answer for that key (no entry for `None`, one entry holding the value for
`Some`). And every value of a `/V 5` encryption dictionary that the handler accepts outside
Decision point 4's strict set is a row its committed engine table marks agreed. A concrete
dictionary where jpdf-crypt refuses, compares or picks among repeated values differently from
`Dict::get`, or accepts an unlisted `/Length`, breaks it.

The rebuilt dictionary is well defined only if `Dict::get` never answers `Some(Null)`; on main
it does, for `/K null /K null` and `/K null /K 1` (the first entry, kept on purpose by #558).
#739 removes that case (Requirements on future callers), which is one more reason task 1 waits
for it.

## Enforcement
1. **Types:** not used. `Dict` exposes its entries as a public field, which jpdf-crypt's tests
   and other crates read, so no type stops a crate from scanning it; hiding it is a wider
   change than this group needs, and #739 may make it if its rule moves into the parser.
2. **A lint or gate:** none. A text scan can't tell a scan for repeated keys from any other
   iteration over entries.
3. **A measurement:** the main level. Task 1 adds a test that, for each key jpdf-crypt reads
   and a few it doesn't, builds dictionaries with that key repeated (same value, a different
   value, a null first, a null last, a dictionary, a string over 1024 bytes, and a third
   entry) and asserts, with the user, the owner and no password, that the handler's outcome
   equals its outcome on the dictionary rebuilt from `Dict::get`'s answer. It compares with
   `Dict::get`'s answer, not with "first" or "last", so it holds whatever #739's table
   decides. Its exact-boundary rows: a dictionary of 64 stored entries with one repeat opens
   or fails as its rebuilt dictionary does, and one of 65 stored entries with one repeat is
   `Malformed("dictionary with more than 64 entries")` whatever its rebuilt dictionary does
   (the bound counts stored entries; the invariant covers dictionaries within it). Task 3's
   tables and their table-driven tests measure the tolerances (P14).
4. **Reviewer vigilance:** P22's "Reviewers check" line, for the crates outside jpdf-crypt
   that the test doesn't cover.

## Verification
Task 1's equivalence test fails for PR #888 at three of its four duplicate rules: at fc026eb
a repeated identical `/CF` or 1025-byte `/U` is `Malformed` where the rebuilt dictionary
opens; at 3b2db99 a reordered `/CF` is `Malformed`; at 2e2ee9a a repeated identical `/U` is.
c0ff023 read through `Dict::get` and passes it, as it should: its S1.1 is the rule's
reading, which #739's table decides. The `/Length` rows (absent, 32 and 256 open, subject to
point 4's Table 25 check; 16, 15, 17, 31, 33, 255 and a name refused) fail for fc026eb,
which reads 16. Task 3's tables fail a reader that accepts a value the engines split on or
refuses one they agree on.

What broken implementation still passes: a duplicate rule in a crate other than jpdf-crypt
(reviewer vigilance, P22); a jpdf-crypt rule that matches `Dict::get` on every shape the
test builds and differs on another (a value type or position the test omits); and a
`Dict::get` whose reading is not the engines' (#739's table catches that).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #580 | folded into tasks 1 to 3 | Its scope (revisions 5 and 6, Algorithms 2.A to 13) is tasks 1 and 2's, with the tolerances task 3's. PR #888 closes unmerged; #580 closes as folded into #898. Tasks 1 and 2 start from PR #888's branch at fc026eb. |
| #889 | folded into task 3 | Its `/Perms` length and `/AESV3` `/Length` questions are task 3's sweep (Decision point 5). |
| #739 | kept | It owns the repeated-key rule (Decision point 1), adds the encryption dictionary rows (point 2) and meets the Requirements on future callers; task 1 depends on it. The filing session comments on it with the probe rows to cover. |
| #881 | kept | The same measurement for revisions 2 to 4 (a short `/U`, the `/V 4` `/Length`); it may reuse task 3's script. Nothing here changes its scope. |
| #581 | kept | Decrypting strings and streams needs task 1's file key, not tasks 2 and 3: it depends on task 1 (the filing session replaces its `Depends on: #898` with task 1). |

## Tasks
Estimated from PR #888's diff at fc026eb (2,131 added lines without its records), less what
each task leaves out.

| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | jpdf-crypt: the revision 5 and 6 file key, re-landed from PR #888's branch at fc026eb: the `/V 5` dictionary read strictly (Decision point 4), Algorithms 2.A, 2.B, 11 and 12, the revision 5 and 6 password candidate, `Secret::extend` and `clear`, the qpdf-made vectors, the stop predicate and loop cap tests, the dictionary edit rows for the strict reading, the `/Length` rows (S4.8: the accepted rows set `/StmF /Identity` and `/EFF /StdCF` and assert each filter and the key), and Decision point 1 with the equivalence test of Enforcement 3. Without: jpdf-crypt's repeated-key rule and its tests (for every revision), Algorithm 13, the script-forged vectors and the probe script. R4.5's line wrapping in the text it carries. Each test assertion it changes from PR #888's is named in its PR body (CONSTITUTION 14). About 1,200 added lines, most reviewed in PR #888. Strict lane; M1, `exit-path`. | #898, #739 |
| 2 | jpdf-crypt: the revision 6 `/Perms` check (Algorithm 13, ADR 0022 point 8: `permissions()`, `perms_check()`, the intersection), the script-forged vectors and the `forge` and `check` modes of `probe/r56.py` (the independent implementation that derives every vector's key and round counts), and the leak test's AES cases, re-landed from PR #888 at fc026eb. About 800 added lines. Strict lane; M1, `exit-path`. | #898, task 1 |
| 3 | jpdf-crypt: the revision 5 and 6 tolerances with their engine tables (P14): the `probe` mode of `probe/r56.py` with Decision point 5's sweeps and S4.9's fix (a mutool refusal counts only with its expected exit status and exact diagnostic, and any other error line stops the probe), its committed output with the engine versions, table-driven tests that read it, and the reader accepting exactly the agreed rows: ADR 0022 point 11's longer `/O` and `/U`, and whatever the sweep shows for `/OE`, `/UE`, `/Perms` and `/Length`, each with its kind (Decision point 5). About 900 added lines, the table excluded (generated data). Strict lane; M1, `exit-path`. | #898, task 2 |

Each task issue carries `Designed in: #580` and `Depends on:` lines
(ops/tick/design-technical.md step 5), and copies #580's labels (`area:syntax`,
`origin:discovery`, `exit-path`). When the tasks are filed, the filing session replaces
`#898` with task 1 on #581's `Depends on:` line and comments on #739 with the probe rows of
Decision point 2 and the Requirements on future callers below.

## What reviewers check against
P22 in docs/PRINCIPLES.md, added by this ADR, and one sentence added to P14's invariant
pointing to it ("The "key twice" value of ADR 0025's list is P22's: measured once by the
repeated-key rule's table, not in each tolerance's table (ADR 0033).").

> **P22. A repeated dictionary key is read by one rule, in jpdf-syntax**
> - **Invariant:** how a key that appears more than once in a dictionary is read is decided
>   in jpdf-syntax, for every dictionary the reader reads (`Dict::get`; `TrailerParts::fill_from`
>   and PR #870's repeated-`/Root` check are the known second readings, which #739 makes one
>   rule with it). No crate other than jpdf-syntax inspects a dictionary's entries for
>   repeated keys or refuses, compares or picks among a repeated key's values: for any key it
>   reads, in a dictionary within its entry bound, its outcome with the key repeated equals
>   its outcome on the dictionary rebuilt from `Dict::get`'s answer (no entry for `None`, one
>   entry holding the value for `Some`). The rule's reading is measured by its own P14 table,
>   with a near miss for each caller (#739); a tolerance's own table doesn't repeat the "key
>   twice" value.
> - **Decided in:** ADR 0033.
> - **Enforced by:** nothing yet; ADR 0033 task 1 adds jpdf-crypt's equivalence test
>   (measurement) and #739 the rule's table. That no other crate scans for repeated keys is
>   reviewer vigilance.
> - **Reviewers check:** no code outside jpdf-syntax iterates a dictionary's entries to find,
>   count, compare or choose among repeated keys (counting all entries for a size bound is
>   not that); a lookup in a crate outside jpdf-syntax goes through `Dict::get` (directly or
>   through a helper that calls it); a security handler value accepted outside ADR 0033
>   Decision point 4's strict set is a row of its committed engine table.
> - **Paths:** `crates/`, `specs/core/security-handler.md`, `specs/core/recovery.md`.

## Requirements on future callers
- **#739** decides the repeated-key rule for every dictionary at once, with a P14 table whose
  rows include the encryption dictionary's keys with the user, the owner and no password
  (Decision point 2), and makes `TrailerParts::fill_from` and PR #870's check one rule with
  `Dict::get`. Its `Dict::get` never answers `Some(Null)`: when the entry its rule reads is
  null, the answer is `None` (§7.3.7; `emnulldup` shows the engines read a null repeated as
  no entry, and #739's `/Encrypt 9 0 R /Encrypt null` a last null over a value). It compares
  no key with another key: each lookup compares stored keys with the looked-up name only, so its work is at most the
  number of entries times the name's length, whatever the stored keys hold (PR #888's R2.2
  and S2.2). A split its table finds (`pdupwrong`) is refused unless ADR 0025 point 3's
  exception applies.
- **Any crate** that reads a dictionary (the public-key handler in M9, the writer and editor
  in M5 and M6) reads its entries through `Dict::get` and adds no repeated-key rule; a
  writer never writes a key twice (CONSTITUTION 17).
- **Any security handler value** read more leniently than Decision point 4's strict set (a
  revision 2 to 4 length, #881; the public-key handler's `/Recipients`) lands with its sweep,
  table and table-driven test in the same PR, as task 3 does.

## Consequences
- Easier: tasks 1 and 2 are PR #888's reviewed handler without the code every open blocker
  was about, so their review has the ADR to check against instead of a fifth local rule; the
  repeated-key question is answered once, where it costs no value comparison.
- Harder: the revision 5 and 6 handler waits for #739, which waits for #587 (ADR 0021 task
  1), so #580's scope and #581 land later in M1. Between task 1 and task 3, a `/V 5` file
  whose crypt filter says `/Length` 16 (or any value but 32 and 256), whose `/O` or `/U` is
  longer than 48 bytes, or whose `/Perms` is not 16 bytes is refused though both engines open
  it.
- Not covered: which reading #739 picks for each split, and whether a repeated `/Encrypt` in
  a trailer gets an exception (#739's and the owner's rulings on #842 and #861); revisions 2
  to 4 (#881).
