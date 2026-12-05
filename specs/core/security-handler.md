# Standard security handler

Area: syntax (`crates/jpdf-crypt`)
ISO 32000-2 clauses: §7.6.2 (Table 20), §7.6.4.2 (Tables 21 and 22), §7.6.4.3.2 (Algorithm 2),
§7.6.4.4 (Algorithms 3 to 7), §7.6.5 (Table 25), Annex D (PDFDocEncoding)
Journeys: J-RD-30 (reading every standard scheme), J-RD-04 (no password kept); the open with a
password is #581's
Status: implemented, revisions 2 to 4 (#579, part 1 of 3: #580 adds revisions 5 and 6, #581
decrypts strings and streams and wires the open)

Decided in ADR 0022; P12 is the principle reviewers check.

## Behavior
1. **Entry point:** `jpdf_crypt::unlock(encrypt, first_id, password, hasher, cipher)` →
   `Result<StandardHandler, CryptError>`. `encrypt` is the encryption dictionary with the
   values it reads direct (the caller resolves references, ADR 0022 point 5 and task 1; a
   reference left among them is `Unsupported("indirect value in the encryption
   dictionary")`). `first_id` is the first element of the `/ID` the caller selected (point 5),
   the empty string when the document has none: that choice and its tolerance kind are task
   1's, not this crate's. `password` is text (`None`: no password from the caller, which is
   tried as the empty password). `hasher` and `cipher` are the `jpdf-traits` backends (P2,
   P3); jpdf-crypt names no backend crate except as a dev-dependency.
2. **Order:** the password length (before any work), the dictionary (item 3), the `/ID`
   length, then the checks (items 4 to 6). The first failure is the result.
3. **The dictionary** (Tables 20, 21, 25). Each key, in the order read:

   | Key | Accepted | Otherwise |
   |---|---|---|
   | `/Filter` | the name `/Standard` | missing or not a name: `Malformed`; another name: `Unsupported` |
   | `/V`, `/R` | integers (`/V` defaults to 0) forming one of the pairs (1, 2), (1, 3), (2, 3), (4, 4) | `/R` above 6: `Unsupported`; `/V 3`: `Unsupported`; (5, 5) and (5, 6): `Unsupported` until #580; `/R` missing: `Malformed`; any other pair, `/V 0` included: `Malformed` |
   | `/Length` (`/V 2` only) | an integer, a multiple of 8 from 40 to 128; default 40 | `Malformed` |
   | `/P` | an integer that fits in 32 bits signed or unsigned: §7.6.4.2 reads `/P` as an unsigned 32-bit quantity, so -4 and 4294967292 are two spellings of the same flags (qpdf and mutool open both) | missing or outside both ranges: `Malformed` |
   | `/O`, `/U` | strings of exactly 32 bytes | `Malformed` |
   | `/EncryptMetadata` (`/V 4` only) | a boolean; default `true` | `Malformed` |
   | `/StmF`, `/StrF`, `/EFF` (`/V 4` only) | `/Identity` (the default; `/EFF` defaults to `/StmF`'s filter), or a key of `/CF` whose value is a dictionary with `/CFM` `/None` (or no `/CFM`), `/V2` or `/AESV2` | not a name, not in `/CF`, `/CF` not a dictionary, an entry not a dictionary, another `/CFM`: `Malformed` |
   | `/CF` entry `/Length` (`/CFM` `/V2` or `/AESV2` only) | absent or 16 (bytes, the standard handler's unit) | another integer: `Unsupported`; not an integer: `Malformed` |

   The file key is 5 bytes for `/V 1`, `/Length`/8 for `/V 2` and 16 for `/V 4`, whose
   dictionary `/Length` is not read (Table 20 defines it for `/V` 2 and 3; qpdf 12.4.2 and
   mutool 1.28.6 both open a `/V 4` file with `/Length 40` or none to the 16-byte key). Other
   keys (`/SubFilter`, `/OE`, `/UE`, `/Perms`, `/AuthEvent`) are not read for revisions 2 to 4.
   Revisions 2 and 3 use RC4 with the file key for strings, streams and embedded files.
4. **Candidates** (ADR 0022 point 1): the password text, at most `MAX_PASSWORD_INPUT_BYTES`
   (1024) bytes of UTF-8, gives (a) its PDFDocEncoding when every character has a code there,
   then (b) its UTF-8 bytes when they differ from (a). Each is cut to 32 bytes and the two are
   compared after the cut, so the same bytes are never checked twice; whether (a) exists is
   decided by every character, those after the cut too. The encoding is qpdf 12.4.2's, checked
   for U+0001 to U+007F except U+000A (after an `é`, since qpdf passes an all-ASCII password
   through unchanged), U+0080 to U+00FF and the 40 characters of `pdfdoc_specials` (after an
   `a`), by encrypting a file with each as the password and reading the bytes qpdf wrote;
   U+0000 and U+000A were not probed. U+0000 to U+0017 and U+0020 to U+007E are themselves,
   U+00A1 to U+00FF themselves except U+00AD, the 40 characters have the codes 0x18 to 0x1F
   and 0x80 to 0xA0, and nothing else has a code (U+0018 to U+001F, U+007F, U+0080 to U+00A0
   and U+00AD included).
5. **Checks** (point 2): each candidate as user password, in order, then each as owner
   password; the first that unlocks ends the search, so one call runs at most four checks.
   - *User* (Algorithm 6): the candidate padded to 32 bytes (Algorithm 2 step a) gives the
     file key (Algorithm 2: MD5 of the padded password, `/O`, `/P` as 4 bytes low-order first,
     `first_id`, and `FF FF FF FF` when `/R` is 4 and `/EncryptMetadata` is false; for `/R` 3
     and 4, 50 more MD5 runs over the first n bytes; the key is the first n bytes). Algorithm 4
     (`/R 2`: RC4 of the padding) or 5 (`/R` 3 and 4: MD5 of the padding and `first_id`, then
     RC4 with the key and 19 more passes with the key XOR 1 to 19) computes `/U`, compared with
     the file's on all 32 bytes (`/R 2`) or the first 16 (`/R` 3 and 4). A plain comparison
     (ADR 0022 point 4).
   - *Owner* (Algorithm 7): the RC4 key of Algorithm 3 steps a to d (MD5 of the padded
     candidate; for `/R` 3 and 4, 50 more MD5 runs over the whole digest; the first n bytes)
     decrypts `/O` (`/R 2`: once; `/R` 3 and 4: 20 passes with the key XOR 19 down to 0); the
     result is checked as a padded user password. For a key shorter than 16 bytes (revision 3
     with `/V 1`, or `/V 2` with `/Length` under 128), when that fails, the check runs once more
     with step c's 50 MD5 runs over the first n bytes of each digest, the reading of qpdf 12.4.2
     and mutool 1.28.6 (item 7). So an owner check is at most two derivations, as ADR 0022 point
     11 allows.
6. **Result:** a `StandardHandler` with `scheme()` (a `Scheme`: `/V`, `/R`, the key length,
   `/P` as `u32`, `/EncryptMetadata`, and the `CryptFilter` for strings, streams and embedded
   files: `Identity`, `Rc4` or `AesV2`), `unlocked_by()` (`User` or `Owner`) and the file key,
   which nothing outside jpdf-crypt can read. The password is not kept. `EncryptionInfo` and
   the typed permission set are task 3's; the object keys (Algorithm 1) and decryption #581's.
7. **Where this differs from ADR 0022's text, and why:**
   - Point 11 reads an `/O` or `/U` longer than 32 bytes by its leading bytes, as a tolerance
     kind. qpdf 12.4.2 and mutool 1.28.6 both refuse a revision 4 file whose `/O` or `/U` has 33
     or 48 bytes (qpdf: "incorrect length for /O and/or /U"; mutool: "encryption dictionary
     missing owner password", or "user password" for `/U`), so P14 (a tolerance accepts only
     what the engines agree on) rules that tolerance out: both are `Malformed`, and jpdf-crypt
     has no tolerance kind yet. ADR 0022 carries the correction. A `/U` of 31 bytes, which both
     engines open for revision 4 (they compare 16 bytes), is `Malformed` here too: no newly
     accepted malformed input without a P14 measurement (#881).
   - A crypt filter `/Length` other than 16 is `Unsupported`, not read: the engines disagree
     (on a `/V2` filter of a qpdf-made file, mutool refuses `/Length 5` and opens `/Length
     128`, qpdf opens both), so no reading is chosen here (#881).
   - Two readings of one step, not a tolerance: for a key shorter than 16 bytes, Algorithm 3
     step c runs its 50 MD5 runs over the whole previous digest, as ISO 32000-2 writes it,
     while qpdf 12.4.2 and mutool 1.28.6 run them over its first n bytes (the readings agree
     for 16-byte keys). An owner password computed either way opens here (vectors `r3l40` and
     `r3l40t`, `r3l48t`); the engines open the ISO-computed one with its user password only.
     Which producers write which, and what other readers do, is measured in #881.

## Persistence
Nothing is written. Unlocking changes no file; the handler lives as long as its caller keeps
it (the open `Document` from #581, ADR 0022 point 3).

## Undo
Not applicable.

## Errors
| Error | When | Exit (CLI, #581) |
|---|---|---|
| `PasswordInputTooLong` | the text has more than 1024 bytes of UTF-8 | 2 |
| `Malformed(what)` | item 3's rejections; a first `/ID` element longer than 1024 bytes | 2 |
| `Unsupported(what)` | item 3's unsupported schemes and forms; a reference in the dictionary | 3 |
| `IncorrectPassword` | a password was given and no check unlocks | 2 |
| `PasswordRequired` | no password was given and the empty password doesn't unlock | 2 |
| `Backend(e)` | a backend failed, or returned a digest other than 16 bytes or an RC4 output of another length than its input | 2 |

`IncorrectPassword` and `PasswordRequired` don't say which check came closest, and their text
is the same for every revision (point 10). No variant carries a password, a candidate, a key
or a decrypted byte: the payloads are static texts.

## Limits
No `Limits` field applies: the work doesn't depend on the document's size. The bounds (ADR
0022 point 11), each with its exact-boundary test:
- The password: 1024 bytes pass to the checks, 1025 fail with no hash run
  (`password_input_boundary`; multi-byte text counts bytes).
- The first `/ID` element: 1024 bytes are hashed, 1025 are `Malformed` with no hash run
  (`id_boundary`).
- `/O` and `/U`: 32 bytes pass, 31 and 33 are `Malformed`; `/Length`: 40 and 128 pass, 32,
  41, 127 and 136 fail (`dictionary_edits`).
- Work per call: at most two candidates; a user check is 52 MD5 runs (51 for Algorithm 2, one
  for Algorithm 5) and 20 RC4 passes for revisions 3 and 4 (MD5 over at most 32 + 32 + 4 + 1024
  + 4 bytes), 1 and 1 for revision 2; an owner check is 51 MD5 runs and 20 RC4 passes (1 and 1)
  followed by a user check, twice for a key shorter than 16 bytes (item 5). So a failed revision
  3 or 4 unlock with two candidates is 310 MD5 runs and 120 RC4 passes with a 16-byte key and
  516 and 200 with a shorter one, pinned by
  `a_wrong_or_missing_password_fails_after_the_bounded_work`; each RC4 call is given a fixed
  `DecodeLimits` with an output cap of 32 bytes (its inputs are at most 32 bytes), not one
  derived from `Limits::decode_limits`: the decryption of document data (#581) takes the
  derived, charged one (P2, P8).
- Memory: fixed-size secrets (`Secret<N>`, at most 32 bytes) and two candidate slots held
  inline, so jpdf-crypt makes no heap allocation of its own; the backends' returned `Vec`s
  (at most 32 bytes each) are theirs to allocate (P8).
- Dictionary lookups: about 15 `Dict::get` calls, each a scan of the entries the parser
  already accepted and charged when it built the dictionary (P11's per-parse limits), with no
  allocation: work linear in input that was already read, not a new bound.

## Security
- **Secrets** (point 3, P12): the candidates, padded passwords, file key, RC4 keys and MD5
  outputs are `Secret<N>` values: a fixed array and a length, no derived trait, a `Debug` that
  prints `Secret`, bytes reachable only inside the crate, zeroed and passed through `black_box`
  on drop (best effort, not claimed). Each `Vec` a backend returns is copied into a `Secret` and
  overwritten in place at once, whatever its length (`secret_storage` reads the zeroed buffer
  back). The PDFDocEncoding candidate is built in a `Secret` byte by byte, so a character with
  no code, which ends the conversion, drops a `Secret` too. Not claimed: the backends' internal
  state, copies the compiler makes when it moves a value, the spare capacity of a `Vec`, and the
  caller's `&str`.
- **Leak test** (Enforcement 3): `nothing_formatted_holds_a_secret` formats, with `Display`
  and `Debug`, a wrong-password, a missing-password, a too-long-password, a `Malformed`, an
  `Unsupported` and a `Backend` error (each produced by `unlock`), the handler, both
  candidates of a marker password and a `Secret` holding the file key,
  and finds neither the marker, its candidates (as hex in both cases, as a byte list and as
  text) nor the file key; it also pins each `Display` and `Debug` text, so a formatter that
  prints nothing fails.
- **Self-check:**
  - Arithmetic on input-derived values: `/Length` / 8 and `% 8` (constant divisors, after the
    range check), the conversions of `/V`, `/R` and `/P` (`try_from`, failures typed), the
    candidate position (`saturating_add`, bounded by 32) and the padding index
    (`saturating_sub`, below 32). Nothing else.
  - What broken implementation still passes? The qpdf vectors cover each revision, RC4 40 bits
    (revision 2) and 128 bits, `/V 4` RC4 and AESV2, `/EncryptMetadata false`, the empty user
    password, a PDFDocEncoding password, a UTF-8 one, and one that opens only with the UTF-8
    bytes of text PDFDocEncoding can encode (`r3bytes`), each with its user and owner password;
    the work counts pin which candidate and which check unlocked, so a wrong order or a skipped
    candidate fails. Revision 3 vectors with a 5- and a 6-byte key, computed by an independent
    Python implementation (qpdf writes 40-bit keys with revision 2 only), tell Algorithm 2's
    loop (over the first n bytes) from Algorithm 3's two readings: a loop cut or not cut in the
    wrong place fails one of them. A vector with a 1024-byte `/ID` element opens, and fails with
    its last byte changed, so the whole element is hashed. Every RC4 call is refused by the
    tests' backend unless its cap is 32. Every row of item 3 has a rejected value and its
    accepted neighbour in `dictionary_edits` or `version_4_crypt_filters`. Not seen: an RC4 key
    of 7 to 15 bytes other than through `/Length` 120 (a valid dictionary that doesn't open that
    file: no vector), and a revision 4 file written by another producer than qpdf.
  - Filters, gates, parsers: item 3's table is the parser; each term has a should-reject case
    and a should-accept neighbour with every other entry as the vector has it. A dictionary
    with nothing to check (no `/Filter`) is `Malformed`, not unlocked.
- **What the tests can't see:** timing (none claimed, point 4), whether the zeroing on drop runs
  at all or survives optimisation (not claimed; `cargo mutants` reports the `Drop` body as the
  one mutant no test catches, since safe Rust can't read dropped memory), and a leak through a
  variant added later (reviewer vigilance, P12).

## Accessibility
Not applicable.

## Platforms
The same on every target.

## Performance
A revision 3 or 4 unlock is at most 516 MD5 runs over short input and 200 RC4 passes over 16
or 32 bytes (310 and 120 with a 16-byte key); no budget is set, and nothing measures it.

## Tests
`crates/jpdf-crypt/src/tests.rs`, unit tests with `jpdf_backends::OwnCrypto` behind a counting
wrapper:
- `qpdf_vectors_unlock_with_the_user_and_the_owner_password`: 9 qpdf-made files (CONSTITUTION
  18: only their dictionary values, `/ID` and qpdf's `--show-encryption-key` output are
  committed) and 4 dictionaries the Python implementation computed, 26 password cases and the
  empty password given as text, each with the key and the work.
- `a_wrong_or_missing_password_fails_after_the_bounded_work`, `password_input_boundary`,
  `id_boundary`, `the_first_failure_in_order_is_the_result`: the errors, bounds and order above.
- `dictionary_edits` (67 rows) and `version_4_crypt_filters`: item 3's table.
- `a_backend_returning_the_wrong_length_is_an_error`, `password_candidates`,
  `pdfdoc_specials`, `nothing_formatted_holds_a_secret`, `secret_storage`.

The ISO 32000-2 text has no worked examples for Algorithms 2 to 7, so the vectors are qpdf's
and the Python implementation's.
