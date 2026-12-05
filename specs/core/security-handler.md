# Standard security handler

Area: syntax (`crates/jpdf-crypt`)
ISO 32000-2 clauses: §7.6.2 (Table 20), §7.6.4.2 (Tables 21 and 22), §7.6.4.3.2 (Algorithm 2),
§7.6.4.3.3 (Algorithm 2.A), §7.6.4.3.4 (Algorithm 2.B), §7.6.4.4 (Algorithms 3 to 7, 11 to 13),
§7.6.5 (Table 25), Annex D (PDFDocEncoding)
Journeys: J-RD-30 (reading every standard scheme), J-RD-04 (no password kept); the open with a
password is #581's
Status: implemented, revisions 2 to 4 (#579, part 1 of 3) and 5 and 6 (#580, part 2); #581
decrypts strings and streams and wires the open

Decided in ADR 0022; P12 is the principle reviewers check.

## Behavior
1. **Entry point:** `jpdf_crypt::unlock(encrypt, first_id, password, hasher, cipher)` →
   `Result<StandardHandler, CryptError>`. `encrypt` is the encryption dictionary with the
   values it reads direct (the caller resolves references, ADR 0022 point 5 and task 1; a
   reference left among them is `Unsupported("indirect value in the encryption
   dictionary")`). `first_id` is the first element of the `/ID` the caller selected (point 5),
   the empty string when the document has none: that choice and its tolerance kind are task
   1's, not this crate's. Revisions 5 and 6 don't read it. `password` is text (`None`: no password
   from the caller, which is tried as the empty password). `hasher` and `cipher` are the
   `jpdf-traits` backends (P2,
   P3); jpdf-crypt names no backend crate except as a dev-dependency.
2. **Order:** the password length, the dictionary (item 3), the `/ID` length (revisions 2 to
   4 only), then the checks (items 4 to 6, 8). The first failure in this order is the result,
   and no hash or cipher call runs before these pass (`the_first_failure_in_order_is_the_result`
   and `aes_id_and_order` pin both). The
   dictionary's entry counts are checked before any lookup in it (item 3), so everything
   before the checks is bounded work.
3. **The dictionary** (Tables 20, 21, 25). The encryption dictionary, its `/CF` and the `/CF`
   entry a filter names may have at most `MAX_DICT_ENTRIES` (64) entries, and a filter name
   looked up in `/CF` at most 127 bytes (ISO 32000-2 Annex C's name limit), each checked
   before any lookup in it: past either, `Malformed` (`dictionary_entry_bounds`, at the bound
   and one past it for each, and past it with an entry a lookup would also refuse, so the
   bound's error comes first). A key that a lookup reads and that appears twice with different
   values is `Malformed("a key read twice with different values")`; the same value twice, or
   a key no lookup reads, changes nothing, and a key whose every value is null is absent, as
   one null is (`duplicate_keys`, for `/U`, `/O`, `/P`, `/UE`, `/OE`, `/Perms`, `/StmF`,
   `/R`, a `/CF` key, a `/CF` entry's `/CFM` and `/EncryptMetadata`, and revision 3's `/U`;
   item 7). A lookup compares only the entries after the first with its key, and only
   scalars: a number, a boolean, null, a name of at most 127 bytes or a string of at most
   1024 bytes; a repeated dictionary, array, reference or longer string is refused without
   a comparison (`/U` of 1024 bytes twice opens, of 1025 doesn't; `/CF` twice is refused). The
   encryption dictionary defines 12 keys and real `/CF` dictionaries a few, so no file is expected
   to reach the bound. Each key, in the order read:

   | Key | Accepted | Otherwise |
   |---|---|---|
   | `/Filter` | the name `/Standard` | missing or not a name: `Malformed`; another name: `Unsupported` |
   | `/V`, `/R` | integers (`/V` defaults to 0) forming one of the pairs (1, 2), (1, 3), (2, 3), (4, 4), (5, 5), (5, 6) | `/R` above 6: `Unsupported`; `/V 3`: `Unsupported`; `/R` missing: `Malformed`; any other pair, `/V 0` included: `Malformed` |
   | `/Length` (`/V 2` only) | an integer, a multiple of 8 from 40 to 128; default 40 | `Malformed` |
   | `/P` | any integer, read by its low 32 bits in two's complement (item 7) | missing or not an integer: `Malformed` |
   | `/O`, `/U` (`/R` 2 to 4) | strings of exactly 32 bytes | `Malformed` |
   | `/O`, `/U` (`/R` 5 and 6) | strings of at least 48 bytes, read by their leading 48 (item 7) | missing, shorter or not a string: `Malformed` |
   | `/OE`, `/UE` (`/R` 5 and 6) | strings of exactly 32 bytes | `Malformed` |
   | `/Perms` (`/R` 5 and 6) | a string of exactly 16 bytes (item 7) | `Malformed` |
   | `/EncryptMetadata` (`/V` 4 and 5) | a boolean; default `true` | `Malformed` |
   | `/StmF`, `/StrF`, `/EFF` (`/V` 4 and 5) | `/Identity` (the default; `/EFF` defaults to `/StmF`'s filter), or a key of `/CF` whose value is a dictionary with `/CFM` `/None` (or no `/CFM`), or, for `/V 4`, `/V2` or `/AESV2`, for `/V 5`, `/AESV3` | not a name, not in `/CF`, `/CF` not a dictionary, an entry not a dictionary, another `/CFM`: `Malformed` |
   | `/CF` entry `/Length` (`/CFM` `/V2`, `/AESV2` or `/AESV3` only) | absent, or 16 for `/V2` and `/AESV2`, 16, 32 or 256 for `/AESV3` (item 7) | another integer: `Unsupported`; not an integer: `Malformed` |

   The file key is 5 bytes for `/V 1`, `/Length`/8 for `/V 2`, 16 for `/V 4` and 32 for `/V
   5`; the dictionary `/Length` of `/V` 4 and 5 is not read (Table 20 defines it for `/V` 2 and
   3; qpdf 12.4.2 and mutool 1.28.6 both open a `/V 4` file with `/Length 40` or none to the
   16-byte key; `aes_dictionary_edits` opens a `/V 5` one with `/Length 40` or none). Other
   keys (`/SubFilter`, `/AuthEvent`) are not read; `/OE`, `/UE` and `/Perms` are not read for
   revisions 2 to 4. Revisions 2 and 3 use RC4 with the file key for strings, streams and
   embedded files.
4. **Candidates** (ADR 0022 point 1): the password text, at most `MAX_PASSWORD_INPUT_BYTES`
   (1024) bytes of UTF-8 for every revision. For revisions 2 to 4 it gives (a) its PDFDocEncoding
   when every character has a code there, then (b) its UTF-8 bytes when they differ from (a). Each
   is cut to 32 bytes and the two are
   compared after the cut, so the same bytes are never checked twice; whether (a) exists is
   decided by every character, those after the cut too. The encoding is qpdf 12.4.2's, checked
   for U+0001 to U+007F except U+000A (after an `é`, since qpdf passes an all-ASCII password
   through unchanged), U+0080 to U+00FF and the 40 characters of `pdfdoc_specials` (after an
   `a`), by encrypting a file with each as the password and reading the bytes qpdf wrote;
   U+0000 and U+000A were not probed. U+0000 to U+0017 and U+0020 to U+007E are themselves,
   U+00A1 to U+00FF themselves except U+00AD, the 40 characters have the codes 0x18 to 0x1F
   and 0x80 to 0xA0, and nothing else has a code (U+0018 to U+001F, U+007F, U+0080 to U+00A0
   and U+00AD included).
   For revisions 5 and 6 the one candidate is the text's UTF-8 bytes cut to 127 bytes, the cut
   possibly inside a character (`aes_candidates`). ADR 0022 point 1 names two, (a) the text
   prepared with SASLprep and (b) its UTF-8 bytes when they differ, and uses (a) only for
   printable ASCII text until the SASLprep task (task 2) merges; SASLprep leaves printable
   ASCII unchanged, so (a) is (b) there and one candidate is all there is. qpdf 12.4.2 and
   mutool 1.28.6 cut at 127 bytes too: both open `r6cut` with 127, 128 and 129 bytes of its
   password and refuse 126 (item 7's probe).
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
     candidate; for `/R` 3 and 4, 50 more MD5 runs over the first n bytes of each digest, as
     qpdf 12.4.2 and mutool 1.28.6 read step c, item 7; the first n bytes) decrypts `/O` (`/R
     2`: once; `/R` 3 and 4: 20 passes with the key XOR 19 down to 0); the result is checked as
     a padded user password. So an owner check is two derivations (Algorithm 3's key, then
     Algorithm 2's), as ADR 0022 point 11 allows.
   - *Revisions 5 and 6* (Algorithms 11 and 12, then 2.A's last steps): `/U` and `/O` are read
     as a 32-byte hash, an 8-byte validation salt and an 8-byte key salt. The user check
     compares the hash of the candidate and `/U`'s validation salt with `/U`'s first 32 bytes;
     the owner check the hash of the candidate, `/O`'s validation salt and the 48 bytes of `/U`
     with `/O`'s first 32. When they are equal, the hash with the key salt (and the same `/U`
     bytes for the owner) is the key that decrypts `/UE` (user) or `/OE` (owner) with AES-256 in
     CBC mode, a zero IV and no padding, into the 32-byte file key. A plain comparison (point 4).
     The hash is SHA-256 of its input for revision 5 and Algorithm 2.B for revision 6: K is
     SHA-256 of the input; then each round builds K1, 64 copies of the candidate, K and the `/U`
     bytes (none for the user), encrypts it into E with AES-128 in CBC mode (the first 16 bytes
     of K the key, the next 16 the IV, no padding), and takes SHA-256, SHA-384 or SHA-512 of E as
     the new K by E's first 16 bytes as a big-endian number modulo 3 (computed as their sum
     modulo 3, since 256 is 1 modulo 3). After a round, with n the number of rounds done, the
     loop stops when n is at least 64 and E's last byte is at most n − 32 (`stop`; item 7 shows
     both engines read it so); the result is K's first 32 bytes. One candidate, user check
     first: a user unlock is two hashes, an owner unlock three (the user validation that
     failed, then the owner's two), a failure two. Revisions 5 and 6 make no MD5 or RC4 call.
6. **Result:** a `StandardHandler` with `scheme()` (a `Scheme`: `/V`, `/R`, the key length,
   `/P` as `u32`, `/EncryptMetadata`, and the `CryptFilter` for strings, streams and embedded
   files: `Identity`, `Rc4`, `AesV2` or `AesV3`), `unlocked_by()` (`User` or `Owner`),
   `permissions()` and `perms_check()` (item 8) and the file key, which nothing outside
   jpdf-crypt can read. The password is not kept. `EncryptionInfo`, the typed permission set
   and an owner unlock's grant of every permission are task 3's; the object keys (Algorithm 1)
   and decryption #581's.
7. **Where this differs from ADR 0022's or ISO 32000-2's text, and why** (each measured on
   files we made, with qpdf 12.4.2 and mutool 1.28.6, the engines P14 names):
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
   - Algorithm 3 step c: ISO 32000-2 runs its 50 MD5 runs over the whole previous digest;
     qpdf and mutool run them over its first n bytes. The two agree for a 16-byte key and
     differ for a shorter one (revision 3 with `/V 1`, or `/V 2` with `/Length` under 128).
     jpdf reads it as both engines do (P14: their agreed reading), so an `/O` computed their
     way opens with the owner password (`r3l40t`, `r3l48t`) and one computed the ISO way opens
     with the user password only, as in both engines (`r3l40`). Trying both readings would
     make an owner check four derivations, over ADR 0022 point 11's two. Which producers write
     which, and what other readers do, is #881's.
   - `/P` (Table 21; §7.6.4.2 reads it as an unsigned 32-bit quantity, written as a signed
     integer): any integer is read by its low 32 bits, the tolerance J-SC-02 asks for ("a `/P`
     written unsigned (`4294967292`) is read leniently as `-4`"), over the neighborhood both
     engines read the same way. The probe: a revision 3 file per `/P` spelling, whose `/O`
     and `/U` an independent Python implementation computed from the low 32 bits, opened with
     its user password; qpdf's `--show-encryption` `P =` line and mutool's result:

     | `/P` written | qpdf | mutool | jpdf |
     |---|---|---|---|
     | -4 | opens, P = -4 | opens | low bits FFFFFFFC |
     | 4294967292 | opens, P = -4 | opens | FFFFFFFC |
     | 2147483647 | opens, P = 2147483647 | opens | 7FFFFFFF |
     | 2147483648 | opens, P = -2147483648 | opens | 80000000 |
     | 4294967295 | opens, P = -1 | opens | FFFFFFFF |
     | -2147483648 | opens, P = -2147483648 | opens | 80000000 |
     | -2147483649 | opens, P = 2147483647 | opens | 7FFFFFFF |
     | 4294967296 | opens, P = 0 | opens | 00000000 |
     | 8589934588 | opens, P = -4 | opens | FFFFFFFC |
     | -4294967300 | opens, P = -4 | opens | FFFFFFFC |
     | 1.5 | refuses | refuses ("missing owner password") | `Malformed` |

     `dictionary_edits` drives the qpdf-made `r3` (`/P -4`) through every integer spelling:
     those with the low bits FFFFFFFC open it, the others are valid dictionaries it doesn't
     open; `permissions_are_the_low_32_bits` checks the jpdf column for each. The probe script
     and its output are not committed yet (#881).
     The tolerance gets its `Recovery` kind and its row in specs/core/recovery.md once ADR
     0021's `Recovery` type exists (P11).
   - Revisions 5 and 6, measured with `crates/jpdf-crypt/probe/r56.py` (an independent
     implementation on hashlib and LibreSSL's `openssl enc`; its output, with the engine
     versions, is `probe/r56.txt`), on a forged revision 6 file edited one entry at a time:
     - Algorithm 2.B step e: both engines open `r6eq`, whose `/U` validation hash stops at
       round 76 on a last byte of 44 (76 − 32): "at most n − 32" with n the rounds done, as
       ADR 0022 point 11 reads it. Reading "less than" would run on and derive another hash;
       reading n as the rounds done minus one (stop when n − 1 ≥ 64 and the byte ≤ n − 33)
       derives another hash for `r6eq`, `r6perm` and `r6utf8`, whose `/U` both engines and jpdf
       open (the script checks each reading against them).
     - `/O` or `/U` longer than 48 bytes (49, 64): both engines open with the user and the
       owner password, so they are read by their leading 48 bytes, the tolerance ADR 0022 point
       11 names (it gets its `Recovery` kind with the `/P` one). 47 bytes, and `/U` of 40: mutool
       refuses, qpdf opens (to another key for `/U`), so `Malformed`.
     - `/OE`, `/UE` of 31 or 33 bytes: qpdf opens, mutool refuses; missing: both refuse.
       `Malformed`.
     - `/Perms` of 15 or 17 bytes: both open (qpdf warns that `/Perms` doesn't match). Missing:
       qpdf refuses, mutool opens. jpdf follows ADR 0022 point 11 (16 bytes, checked before
       any work) and refuses all three as `Malformed`: no newly accepted malformed input
       without a P14 measurement and a `Recovery` kind (#889 asks whether a `/Perms` of another
       length reads as one without the marker).
     - A `/CF` filter of a `/V 5` dictionary with `/CFM /AESV2` or `/V2`: both open, mutool
       reading it as `/AESV3` ("illegal encryption method for revision 5/6, assuming AESV3")
       and qpdf as written, so no reading is chosen: `Malformed`. `/Length 256` with
       `/AESV3`: both open, neither warns, and 256 bits is the 32-byte key, so it is read as 32
       bytes. `/Length 16`: both open and decrypt the same data as with 32 (mutool warns
       that the length is illegal and reads 256 bits), so it is read too. The neighborhood
       isn't uniform (mutool refuses 255 and 257 and opens names and reals, qpdf opens all),
       so other values stay `Unsupported` until #889 sweeps it; the key is 32 bytes in every
       case.
     - `/V 4` with `/R 6` and `/V 5` with `/R 4`: both refuse; `Malformed`.
     - A key twice: both engines read the last value (a wrong `/U` or `/O` after the right one:
       both refuse; the right one after a wrong one: both open), while `Dict::get` reads the
       first. A wrong `/P` after a valid one: qpdf refuses, mutool opens with a warning. The
       same `/U` or `/P` twice, `/Length 256` then `/Length 40` (a key `/V 5` doesn't read)
       and an unknown key twice with different values: both open. So a key a lookup reads,
       twice with different values, is `Malformed`, for every revision: reading the first
       would open files both engines refuse, and reading the last would be a tolerance with no
       `Recovery` kind. The other repeats are read as they are, as both engines read them.
       Both engines also open a `/CF` repeated with its entries in another order, which jpdf
       refuses (a repeated dictionary is never compared, to keep the work fixed; #889), and
       `/EncryptMetadata null` twice, which jpdf reads as absent.
     - `r5f`, written by the script for revision 5, opens in both with either password.
   - Revision 5's hash is one SHA-256 run over the password and the salt, and for the
     owner's two hashes the 48 bytes of `/U` too (as for revision 6):
     ISO 32000-2 deprecates revision 5 and gives it no hash of its own (its Algorithm 2.A uses
     2.B); the single SHA-256 is Adobe's Extension Level 3 (Adobe Supplement to ISO 32000,
     BaseVersion 1.7). qpdf 12.4.2 writes it (`r5`, whose key both jpdf and the script derive)
     and both engines open the script's `r5f` with either password.
   - Algorithm 13 runs for revision 6 only, as ISO 32000-2 defines it and ADR 0022 point 8
     applies it: a revision 5 file's `/Perms` is checked for its length but not decrypted, and
     its `/P` applies (`PermsCheck::NotChecked`). qpdf 12.4.2 writes revision 5 files whose
     `/Perms` decrypts with the marker (`r5`), but checking it would be a reading the design
     didn't choose.
8. **The `/Perms` check** (Algorithm 13, ADR 0022 point 8), after a revision 6 unlock by
   either password: `/Perms` decrypted with the file key (AES-256 in ECB mode on one block,
   which is CBC with a zero IV). With `adb` in bytes 9 to 11, bytes 0 to 3, low-order first,
   are permissions: equal to `/P`, `PermsCheck::Match`; different, `PermsCheck::Mismatch` and
   `permissions()` is the intersection of the two (bitwise AND: the more restrictive grant for
   each bit, in either direction). Without the marker, `PermsCheck::NoMarker` and `/P` alone
   applies. Byte 8 (`T` or `F` for `/EncryptMetadata`) is not compared: `r6meta` (`F`) opens as
   `Match` with `/EncryptMetadata true` written into its dictionary, and `r6` (`T`) with
   `false` (`the_perms_check`). Revisions 2 to 5: `NotChecked`, `/P` applies.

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
| `Backend(e)` | a backend failed, or returned an MD5 digest other than 16 bytes, a SHA-2 digest of another length than its algorithm's, or an RC4 or AES output of another length than its input | 2 |

`IncorrectPassword` and `PasswordRequired` don't say which check came closest, and their text
is the same for every revision (point 10). No variant carries a password, a candidate, a key
or a decrypted byte: the payloads are static texts.

## Limits
No `Limits` field applies: the work doesn't depend on the document's size. The bounds (ADR
0022 point 11), each with its exact-boundary test:
- The password: 1024 bytes pass to the checks, 1025 fail with no hash run
  (`password_input_boundary`; multi-byte text counts bytes).
- The first `/ID` element (revisions 2 to 4): 1024 bytes are hashed, 1025 are `Malformed`
  with no hash run (`id_boundary`); revisions 5 and 6 don't read it, so 1025 bytes open
  (`aes_id_and_order`).
- `/O` and `/U`: 32 bytes pass, 31 and 33 are `Malformed` for revisions 2 to 4; 48, 49 and 64
  pass and 47 is `Malformed` for 5 and 6. `/OE` and `/UE`: 32 pass, 31 and 33 fail; `/Perms`:
  16 passes, 15 and 17 fail. `/Length`: 40 and 128 pass, 32, 41, 127 and 136 fail
  (`dictionary_edits`, `aes_dictionary_edits`).
- The prepared password of revisions 5 and 6: 127 bytes, cut (`aes_candidates`, and `r6cut`
  in `aes_vectors_unlock_with_the_user_and_the_owner_password` and the probe: 127, 128 and 129
  bytes open,
  126 don't).
- Work per call, revisions 2 to 4: at most two candidates; a user check is 52 MD5 runs (51 for
  Algorithm 2, one for Algorithm 5) and 20 RC4 passes for revisions 3 and 4 (MD5 over at most 32 +
  32 + 4 + 1024
  + 4 bytes), 1 and 1 for revision 2; an owner check is 51 MD5 runs and 20 RC4 passes (1 and 1)
  followed by a user check. So a failed revision 3 or 4 unlock with two candidates is 310 MD5
  runs and 120 RC4 passes, whatever the key length, pinned by
  `a_wrong_or_missing_password_fails_after_the_bounded_work`; each RC4 call is given a fixed
  `DecodeLimits` with an output cap of 32 bytes (its inputs are at most 32 bytes), not one
  derived from `Limits::decode_limits`: the decryption of document data (#581) takes the
  derived, charged one (P2, P8).
- Work per call, revisions 5 and 6: one candidate and at most three hashes (a failure is two,
  a user unlock two, an owner unlock three). Revision 5's hash is one SHA-256 run. Revision 6's
  is one SHA-256 run, then Algorithm 2.B's rounds, each one AES-128 call over K1
  and one SHA-2 run over E, both at most 64 × (127 + 64 + 48) = 15 296 bytes (`MAX_K1_BYTES`). The
  stop test ends the loop after at most 287 rounds (E's last byte is at most 255), and the loop has
  an explicit cap of
  `MAX_ROUNDS` = 287 as well: `the_stop_test` drives the predicate on its own (a last byte of
  32 stops after 64 rounds and not 63, 33 after 65 and not 64, 100 after 132 and not 131, 255
  after 287 and not 286, nothing before 64), and `the_loop_cap` runs the loop with a predicate
  that never stops and counts 287 AES calls and SHA-2 runs. No file steers the round count
  (it follows from AES output), so the cap is reached by no fixture; the vectors pin each
  run's count, taken from the independent script, and `hostile_u_and_o_fail_after_the_bounded_work`
  pins a wrong password on `/U` and `/O` of all 0xFF and all 0 bytes. So an unlock is at most
  3 × (1 + 287) SHA-2 runs and 3 × 287 + 2 AES calls (the key and `/Perms`). Each AES call is
  given a fixed `DecodeLimits` cap: 15 296 bytes for the rounds, 32 for `/UE` and `/OE`, 16
  for `/Perms` (the tests' backend refuses any other).
- Memory: fixed-size secrets (`Secret<N>`, at most 32 bytes for revisions 2 to 4; for 5 and 6
  a 127-byte candidate, 64-byte SHA-2 outputs, K1 in one 15 296-byte buffer on the stack
  reused across rounds, and each round's E in another) and two candidate slots held inline, so
  jpdf-crypt makes no heap allocation of its own; the backends' returned `Vec`s (at most 32 bytes
  each for revisions 2
  to 4, 15 296 for 5 and 6) are theirs to allocate (P8).
- Dictionary lookups: at most 26 `Dict::get` calls (a `/V 5` dictionary whose `/StmF`, `/StrF`
  and `/EFF` all name a `/CF` entry with `/CFM` and `/Length`: 10 entries of its own, 5 lookups
  for each of `/StmF` and `/StrF`, 6 for `/EFF`, which is read once to see whether it is there;
  `lookups_are_bounded` pins the 26), each over at most 64 entries (item 3's
  bound, checked first), comparing names of at most 127 bytes against them and at most 63
  repeated values of at most 1024 bytes each (item 3), with no allocation
  (`dictionary_entry_bounds`, `duplicate_keys`).

## Security
- **Secrets** (point 3, P12): the candidates, padded passwords, file key, RC4 keys, MD5
  outputs, SHA-2 outputs (K of Algorithm 2.B and the hashes of 2.A), K1, E and the decrypted
  `/Perms` block are `Secret<N>` values: a fixed array and a length, no derived trait, a `Debug`
  that prints `Secret`, bytes reachable only inside the crate, zeroed and passed through `black_box`
  on drop (best effort, not claimed). Each `Vec` a backend returns is copied into a `Secret` and
  overwritten in place at once, whatever its length (`secret_storage` reads the zeroed buffer
  back). The PDFDocEncoding candidate is built in a `Secret` byte by byte, so a character with
  no code, which ends the conversion, drops a `Secret` too. Not claimed: the backends' internal
  state, copies the compiler makes when it moves a value, the spare capacity of a `Vec`, and the
  caller's `&str`.
- **Leak test** (Enforcement 3): `nothing_formatted_holds_an_aes_secret` formats, with
  `Display` and `Debug`, a revision 6 wrong-password, missing-password and `Malformed` error
  and two `Backend` errors (a short SHA-2 digest, an AES failure), an AES failure on the
  `/Perms` call, made with the file key after the right password, and a `/Perms` length
  error, and with `Debug` the
  handler and the candidate of a marker password, and finds neither the marker, its candidate
  nor `r6`'s file key, pinning every text. `nothing_formatted_holds_a_secret` formats, with
  `Display` and `Debug`, a wrong-password, a missing-password, a too-long-password, a `Malformed`,
  an
  `Unsupported` and two `Backend` errors (an output of the wrong length, and an error the
  backend returned; each produced by `unlock`), and with `Debug` the handler, both candidates
  of a marker password, both padded to 32 bytes, and a `Secret` holding the file key, and
  finds neither the marker, its candidates or padded candidates (as hex in both cases, as a
  byte list and as text) nor the file key; it pins every text, so a formatter that prints
  nothing, or prints the bytes, fails.
- **Self-check:**
  - Arithmetic on input-derived values: `/Length` / 8 and `% 8` (constant divisors, after the
    range check), the conversions of `/V`, `/R` and `/P` (`try_from`, failures typed), the
    candidate position (`saturating_add`, bounded by 32) and the padding index
    (`saturating_sub`, below 32); for revisions 5 and 6, the buffer positions of `Secret`'s
    `extend` (`saturating_add`, then a checked range), the sum of E's first 16 bytes
    (`saturating_add`, at most 4 080) and `% 3`, the stop test's `last + 32` (`saturating_add`),
    and `/P & /Perms` (bitwise). Nothing else.
  - What broken implementation still passes? The qpdf vectors cover each revision, RC4 40 bits
    (revision 2) and 128 bits, `/V 4` RC4 and AESV2, `/EncryptMetadata false`, the empty user
    password, a PDFDocEncoding password, a UTF-8 one, and one that opens only with the UTF-8
    bytes of text PDFDocEncoding can encode (`r3bytes`), each with its user and owner password;
    the work counts pin which candidate and which check unlocked, so a wrong order or a skipped
    candidate fails. Revision 3 vectors with a 5- and a 6-byte key, computed by an independent
    Python implementation (qpdf writes 40-bit keys with revision 2 only), tell the readings of
    Algorithm 3 step c apart (item 7): `r3l40t` and `r3l48t` open with the owner password only
    under the engines' reading, `r3l40` only under ISO's. A vector with a 1024-byte `/ID`
    element of four different 256-byte chunks opens, and fails with its last byte changed. Every
    RC4 call is refused by the tests' backend unless its cap is 32, and a wrong output length is
    tested on 16- and 32-byte calls of the user and the owner check. Every row of item 3 has a
    rejected value and its accepted neighbour in `dictionary_edits` or
    `version_4_crypt_filters`. Not seen: an RC4 key of 7 to 15 bytes other than through
    `/Length` 120 (a valid dictionary that doesn't open that file: no vector), and a revision 4
    file written by another producer than qpdf.
    Revisions 5 and 6: 6 qpdf-made dictionaries (revision 5, revision 6 with a user password,
    an empty one, `/EncryptMetadata false`, restricted permissions, non-ASCII passwords) and 7
    the script forged, 34 password cases, each with its key and the round count of every
    Algorithm 2.B run as the independent script counted them, so a wrong stop test, a wrong
    hash choice in step c, a wrong K1, a swapped salt or a missing `/U` in the owner hash
    derives another hash and fails. `r6eq` tells "at most" from "less than" in step e, and
    `r6perm` and `r6utf8` the rounds-done reading from an off-by-one one (item 7). `r6cut`
    pins the 127-byte cut, `r6long` a 127-byte owner candidate (`o` × 127, then `p`)
    hashed with the 48 bytes of `/U`, the longest K1 a file reaches, `r6pmis`, `r6pnom` and `r6pf`
    each `/Perms` outcome, and the edits of `/P` in `the_perms_check` the intersection in both
    directions. Every row of item
    3's `/V 5` terms has a rejected value and its accepted neighbour in `aes_dictionary_edits`
    or `aes_scheme`. A backend's wrong length is tested on each kind of AES call (rounds,
    `/UE`, `/Perms`) and on SHA-2. Not seen: a revision 5 or 6 file written by another
    producer than qpdf and the script, and a password that SASLprep changes (task 2).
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
A revision 3 or 4 unlock is at most 310 MD5 runs over short input and 120 RC4 passes over 16
or 32 bytes. A revision 6 unlock is at most three Algorithm 2.B runs of 64 to 287 rounds over
at most 15 296 bytes each (64 to 98 rounds per run on the vectors). No budget is set, and
nothing measures it. Our own SHA-2 and AES are slow unoptimized: the revision 6 vector test took
93 s in a debug build, so the workspace `Cargo.toml` builds `jpdf-backends` with `opt-level = 3`
in the dev profile (4 s; overflow checks stay on).

## Tests
`crates/jpdf-crypt/src/tests.rs`, unit tests with `jpdf_backends::OwnCrypto` behind a counting
wrapper:
- `qpdf_vectors_unlock_with_the_user_and_the_owner_password`: 9 qpdf-made files (CONSTITUTION
  18: only their dictionary values, `/ID` and qpdf's `--show-encryption-key` output are
  committed) and 4 dictionaries the Python implementation computed, 25 password cases and the
  empty password given as text, each with the key and the work.
- `a_wrong_or_missing_password_fails_after_the_bounded_work`, `password_input_boundary`,
  `id_boundary`, `the_first_failure_in_order_is_the_result`, `dictionary_entry_bounds`: the
  errors, bounds and order above.
- `dictionary_edits` (73 rows), `permissions_are_the_low_32_bits` and
  `version_4_crypt_filters`: item 3's table.
- `a_backend_returning_the_wrong_length_is_an_error`, `password_candidates`,
  `pdfdoc_specials`, `nothing_formatted_holds_a_secret`, `secret_storage`.

`crates/jpdf-crypt/src/tests/aesv3.rs`, revisions 5 and 6, on the same counting wrapper (which
also counts SHA-2 runs and AES calls and checks each AES call's cap):
- `aes_vectors_unlock_with_the_user_and_the_owner_password`: 6 qpdf-made dictionaries
  (`--bits=256`, `--force-R5` for `r5`; only their values and qpdf's `--show-encryption-key`
  output are committed) and 7 forged by `probe/r56.py`, 34 password cases with the key, the
  work and the rounds of each hash in order (read from the SHA-2 input lengths the counting
  wrapper records), which also asserts that no MD5 or RC4 call runs.
- `the_stop_test`, `the_loop_cap`, `hostile_u_and_o_fail_after_the_bounded_work`: item 5's
  stop test and the work bound.
- `the_perms_check` (19 rows): item 8.
- `aes_dictionary_edits` (53 rows, and the owner password on a longer `/O` and `/U`),
  `lookups_are_bounded`, `duplicate_keys`, `aes_scheme`, `aes_id_and_order`,
  `aes_candidates`: item 3's `/V 5` terms, items 2 and 4. Each rejected row asserts that no
  hash or cipher call ran.
- `a_backend_returning_the_wrong_length_is_an_error` (its revision 5 and 6 cases),
  `nothing_formatted_holds_an_aes_secret`, `secret_extend_and_clear`, and in `src/secret.rs`
  `clear_zeroes_the_used_bytes`.

`probe/r56.py check` unlocks every case with the independent implementation, prints the counts
the tests pin (`probe/r56.txt`) and exits non-zero when a case's result, rounds or key differs
from the tests' table; rerun it after changing a vector or a case.

The ISO 32000-2 text has no worked examples for Algorithms 2 to 7 or 2.A to 13, and #580 found
no published revision 5 or 6 vectors to check against, so the vectors are qpdf's and the Python
implementations'.
