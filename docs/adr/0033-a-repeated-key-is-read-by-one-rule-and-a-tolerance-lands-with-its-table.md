# 0033. A repeated dictionary key is read by one rule in jpdf-syntax, and a security handler tolerance lands only with its engine table

Status: proposed (design issue #898; escalated from #580 / PR #888). Kind: product (the
standard security handler in `crates/jpdf-crypt` and the dictionary reading of
`crates/jpdf-syntax`, area `syntax`; docs/PRINCIPLES.md P22). A design ADR merges 24 hours
after the latest of: its PR marked ready, its last `ai-review` success, the owner's last
`/release`, unless the owner comments `/hold` (ADR 0011 §7; ops/tick/design-technical.md step
5). The owner's `/approve` ends the window early.

## The problem class
PR #888 (#580: revisions 5 and 6 of the standard security handler) reached ADR 0010's cap of
four review rounds with three blockers and seven majors open. Its key derivation (Algorithms
2.A, 2.B, 11, 12 and 13) drew no open finding after round 1. Every finding open after round 4
is about one of two questions the PR answered itself, inside jpdf-crypt:

1. **A key that appears twice** in the encryption dictionary, its `/CF` or a `/CF` entry.
   ISO 32000-2 §7.3.7 says keys are unique. qpdf 12.4.2 and mutool 1.28.6 read the last value
   (the PR's probe, `crates/jpdf-crypt/probe/r56.txt` on its branch: `udupwrong`,
   `odupwrong` and `u49dupwrong` refused by both, `udupright`, `u49dupright`, `udupsame`,
   `pdupsame`, `lengthdup`, `foodup`, `emnulldup` and `cfreorder` opened by both, and
   `pdupwrong` split: qpdf refuses, mutool opens). jpdf-syntax's `Dict::get` reads the first,
   for every dictionary the reader reads. #739 (M1, open) owns that rule: it asks whether
   `Dict::get` should keep the last value, with a near miss for each caller.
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
  followed by `/U /Wrong` opens in jpdf and in neither engine.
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
(reading one value, which disagrees with the engines on some differing repeat). The parser
has no such choice to make: it sees each entry once, in order, while it builds the dictionary,
and its work is already charged. And whatever jpdf-crypt chooses, every other dictionary
still reads by `Dict::get`, so the encryption dictionary would read duplicates unlike the
trailer or a page.

The `/Length` fixes followed ADR 0025's history for stream starts: R1.3 found 256 refused and
both engines opening it, so 256 was read; S2.3 found 16, regraded and rejected, so 16 was
read; S4.3 then found 15 and 17. Each value was a sample, and the neighborhood (P14) was
never swept, so the next neighbor was always open.

**The missing decisions:** who owns the reading of a repeated key (one rule, or one per
crate), and what the security handler reads while a tolerance's engine table doesn't exist
yet.

## Decision
1. **One rule for a repeated key, in jpdf-syntax.** How a key that appears more than once in
   a dictionary is read is decided once, for every dictionary the reader reads, by `Dict::get`
   or by the parser that builds a `Dict` (#739 decides which, and the reading, by P14 with
   its engine table). No other crate inspects a dictionary's entries for repeated keys, and
   none refuses, compares or picks among the values of a repeated key itself. jpdf-crypt
   reads every entry of the encryption dictionary, `/CF` and a `/CF` entry through
   `Dict::get`, as it does on main for revisions 2 to 4, after the 64-entry bound
   (`MAX_DICT_ENTRIES`) is checked; so a lookup makes at most 64 key comparisons and no value
   comparison, and the count of lookups (26 at most, PR #888's `lookups_are_bounded`) is
   unchanged.
2. **#739 measures the encryption dictionary too.** Its table has rows for the keys jpdf-crypt
   reads (the shapes of PR #888's probe rows listed above, with the user and the owner
   password), and its rule's reading of them is the engines' agreed reading, or a refusal
   where they split (`pdupwrong`), as P14 asks of any tolerance. The "key twice" value of ADR
   0025's Requirements on future callers 1 is measured there, once for every caller: a
   tolerance's own table doesn't repeat it.
3. **Until #739 lands, a repeated key reads as `Dict::get` reads it on main** (the first
   value): the same as every other dictionary, a reading on main when ADR 0025 merged and so
   exempt by its Requirements on future callers 1 until #739 changes it. A file whose
   repeated keys open in jpdf with the first values and in neither engine (S1.1's shape) is
   #739's case, not the security handler's: the values jpdf reads are self-consistent and the
   password still has to verify against them.
4. **A security handler tolerance lands only with its engine table.** Until a P14 table for
   it is committed, jpdf-crypt reads a `/V 5` dictionary strictly: `/O` and `/U` of exactly 48
   bytes, `/OE` and `/UE` of 32, `/Perms` of 16, and an `/AESV3` crypt filter's `/Length`
   absent or 32 (what qpdf writes); any other integer `/Length` is `Unsupported`, as for `/V 4`,
   and a non-integer one `Malformed`, as in PR #888. ADR
   0022 point 11's tolerance (an `/O` or `/U` longer than 48 bytes read by its leading 48)
   stands as decided; it lands in task 2 with its table, not in task 1. Reading strictly
   accepts nothing the engines refuse; the values it refuses and the engines open are what
   task 2 measures.
5. **Task 2 sweeps the neighborhoods** of the `/V 5` values whose length or value both engines
   tolerate, by ADR 0025 point 2's rule for values: `/O` and `/U` of every length from 0 to
   one past the longest tried (with a zero and a nonzero tail), `/OE`, `/UE` and `/Perms` of
   every length from 0 to 33 and missing, and `/Length` over every integer from -1 to 1024,
   the 32- and 64-bit extremes, reals, names and each other object type, each with the user
   and the owner password and, for `/Length`, an AESV3-encrypted content stream whose
   decrypted text the script compares across engines (S4.3, R4.4). The reader then accepts
   exactly the inputs the table marks agreed, each read as the engines read it, and each
   accepted shape gets its `Recovery` kind (ADR 0022 point 9, P11) or, before ADR 0021's
   `Recovery` type exists, its row in the spec naming the kind it will get.

## The invariant
No crate other than jpdf-syntax reads a repeated dictionary key by a rule of its own: for any
dictionary and any key jpdf-crypt reads, the handler's outcome on a dictionary with that key
repeated equals its outcome on the same dictionary with the key's entries replaced by the one
value `Dict::get` returns for it. And every value of a `/V 5` encryption dictionary that the
handler accepts outside Decision point 4's strict set is a row its committed engine table
marks agreed. A concrete dictionary where jpdf-crypt refuses, compares or picks among
repeated values differently from `Dict::get`, or accepts an unlisted `/Length`, breaks it.

## Enforcement
1. **Types:** not used. `Dict` exposes its entries as a public field, which jpdf-crypt's tests
   and other crates read, so no type stops a crate from scanning it; hiding it is a wider
   change than this group needs, and #739 may make it if its rule moves into the parser.
2. **A lint or gate:** none. A text scan can't tell a scan for repeated keys from any other
   iteration over entries.
3. **A measurement:** the main level. Task 1 adds a test that, for each key jpdf-crypt reads
   and a few it doesn't, builds dictionaries with that key repeated (same value, a different
   value, a null, a dictionary, a string over 1024 bytes) and asserts the handler's outcome
   equals its outcome on the dictionary rebuilt from `Dict::get`'s value alone. It compares
   with `Dict::get`'s answer, not with "first", so it keeps passing when #739 changes the rule.
   Task 2's tables and their table-driven tests measure the tolerances (P14).
4. **Reviewer vigilance:** P22's "Reviewers check" line, for the crates outside jpdf-crypt
   that the test doesn't cover.

## Verification
Task 1's equivalence test fails for PR #888 at each of its four duplicate rules: at fc026eb a
repeated identical `/CF` or 1025-byte `/U` is `Malformed` where `Dict::get`'s value opens; at
3b2db99 a reordered `/CF` is `Malformed`; at 2e2ee9a a repeated identical `/U` is; c0ff023
used `Dict::get` and passes, as it should. Its `/Length` rows (absent and 32 open; 16, 15, 17,
31, 33, 255, 256 and a name refused) fail for fc026eb, which reads 16 and 256. Task 2's
tables fail a reader that accepts a value the engines split on or refuses one they agree on.

What broken implementation still passes: a duplicate rule in a crate other than jpdf-crypt
(reviewer vigilance, P22); a jpdf-crypt rule that matches `Dict::get` on every shape the
test builds and differs on another (a value type or position the test omits); and, until
#739, a `Dict::get` whose reading is not the engines' (#739's table catches that).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #580 | folded into tasks 1 and 2 | Its scope (revisions 5 and 6, Algorithms 2.A to 13) is task 1's, with the tolerances task 2's. PR #888 closes unmerged; #580 closes as folded into #898. Task 1 starts from PR #888's branch at fc026eb. |
| #889 | folded into task 2 | Its `/Perms` length and `/AESV3` `/Length` questions are task 2's sweep (Decision point 5). |
| #739 | kept | It owns the repeated-key rule (Decision point 1) and adds the encryption dictionary rows (point 2). The filing session comments on it with the probe rows to cover. |
| #881 | kept | The same measurement for revisions 2 to 4 (a short `/U`, the `/V 4` `/Length`); it may reuse task 2's script. Nothing here changes its scope. |
| #581 | kept | Decrypting strings and streams needs task 1's handler, not task 2's tolerances: it depends on task 1 (the filing session adds the line). |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | jpdf-crypt: revisions 5 and 6 of the standard security handler, re-landed from PR #888's branch at fc026eb (`/V 5` dictionary, Algorithms 2.A, 2.B, 11, 12, 13, the revision 5 and 6 password candidate, `Secret::extend` and `clear`, the qpdf and script-forged vectors, the `check` mode of `probe/r56.py`), with Decision point 1 (jpdf-crypt's own repeated-key rule and its tests removed for every revision; lookups through `Dict::get`; the equivalence test of Enforcement 3) and point 4 (the strict `/V 5` reading: `/O` and `/U` of exactly 48 bytes, `/Length` absent or 32). Also round 4's R4.5 (line wrapping) and S4.8 (the accepted-length rows set `/StmF /Identity` and `/EFF /StdCF` and assert each filter and the key). The engine `probe` mode and its rows move to task 2. Each test assertion it changes from PR #888's is named in its PR body (CONSTITUTION 14). About 1,400 added lines, nearly all reviewed in PR #888. Strict lane; M1, `exit-path`. | #898 |
| 2 | jpdf-crypt: the revision 5 and 6 tolerances with their engine tables (P14): the `probe` mode of `probe/r56.py` with Decision point 5's sweeps and S4.9's fix (a mutool refusal counts only with its expected exit status and exact diagnostic, and any other error line stops the probe), its committed output with the engine versions, table-driven tests that read it, and the reader accepting exactly the agreed rows: ADR 0022 point 11's longer `/O` and `/U`, and whatever the sweep shows for `/OE`, `/UE`, `/Perms` and `/Length`, each with its kind (Decision point 5). About 900 added lines, the table excluded (generated data). Strict lane; M1, `exit-path`. | #898, task 1 |

Each task issue carries `Designed in: #580` and `Depends on:` lines
(ops/tick/design-technical.md step 5), and both copy #580's labels (`area:syntax`,
`origin:discovery`, `exit-path`). When the tasks are filed, the filing session adds
`Depends on: <task 1>` to #581 and comments on #739 with the probe rows of Decision point 2.

## What reviewers check against
P22 in docs/PRINCIPLES.md, added by this ADR:

> **P22. A repeated dictionary key is read by one rule, in jpdf-syntax**
> - **Invariant:** how a key that appears more than once in a dictionary is read is decided
>   once, in jpdf-syntax (`Dict::get` or the parser that builds a `Dict`), for every
>   dictionary the reader reads. No other crate inspects a dictionary's entries for repeated
>   keys or refuses, compares or picks among a repeated key's values: for any key it reads,
>   its outcome on a dictionary with the key repeated equals its outcome on the dictionary
>   holding only the value `Dict::get` returns. The rule's reading is measured by its own
>   P14 table, with a near miss for each caller (#739); a tolerance's own table doesn't
>   repeat the "key twice" value.
> - **Decided in:** ADR 0033.
> - **Enforced by:** nothing yet; ADR 0033 task 1 adds jpdf-crypt's equivalence test
>   (measurement) and #739 the rule's table. That no other crate scans for repeated keys is
>   reviewer vigilance.
> - **Reviewers check:** no code outside jpdf-syntax iterates a dictionary's entries to find,
>   count, compare or choose among repeated keys; a lookup in a crate outside jpdf-syntax goes
>   through `Dict::get` (directly or through a helper that calls it); a security handler value
>   accepted outside ADR 0033 Decision point 4's strict set is a row of its committed engine
>   table.
> - **Paths:** `crates/`, `specs/core/security-handler.md`, `specs/core/recovery.md`.

## Requirements on future callers
- **#739** decides the repeated-key rule for every dictionary at once, with a P14 table whose
  rows include the encryption dictionary's keys (Decision point 2); its rule's work is linear
  in the dictionary's entries and compares no values unless its table needs a refusal that
  only a comparison can find, and then within the parser's existing charges.
- **Any crate** that reads a dictionary (the public-key handler in M9, the writer and editor
  in M5 and M6) reads its entries through `Dict::get` and adds no repeated-key rule; a
  writer never writes a key twice (CONSTITUTION 17).
- **Any security handler value** read more leniently than Decision point 4's strict set (a
  revision 2 to 4 length, #881; the public-key handler's `/Recipients`) lands with its sweep,
  table and table-driven test in the same PR, as task 2 does.

## Consequences
- Easier: task 1 is PR #888's reviewed handler without the code every open finding was about,
  so its review has the ADR to check against instead of a fifth local rule; the repeated-key
  question is answered once, where it costs no extra work.
- Harder: between task 1 and task 2, a `/V 5` file whose crypt filter says `/Length 256` or
  16, or whose `/O` or `/U` is longer than 48 bytes, is refused though both engines open it;
  until #739, a file with conflicting repeated keys reads by the first value, as every other
  dictionary does today.
- Not covered: which reading #739 picks, and whether a repeated `/Encrypt` in a trailer gets an
  exception (#739's and the owner's rulings on #842 and #861); revisions 2 to 4 (#881).
