# Standard security handler

Area: syntax (`crates/jpdf-crypt`; the encrypted open, items 8 and 9, in `crates/jpdf-syntax`)
ISO 32000-2 clauses: §7.5.5 (Table 15), §7.5.6, §7.6.2 (Table 20), §7.6.4.2 (Tables 21 and
22), §7.6.4.3.2 (Algorithm 2), §7.6.4.3.3 (Algorithm 2.A), §7.6.4.3.4 (Algorithm 2.B),
§7.6.4.4 (Algorithms 3 to 7 and 11 to 13), §7.6.5 (Table 25), §14.4, Annex D (PDFDocEncoding)
Journeys: J-RD-30 (reading every standard scheme), J-RD-04 (no password kept); the open with a
password is #581's
Status: implemented, revisions 2 to 4 (#579) and the revision 5 and 6 file key (#910, ADR 0033
task 1: Algorithms 2.A, 2.B, 11 and 12), the revision 6 `/Perms` check (#911, ADR 0033 task 2:
Algorithm 13), the revision 5 and 6 tolerances with their engine table (#912, ADR 0033 task 3);
the encrypted open (ADR 0022 task 1, #720). Still to come: #581, which decrypts strings and
streams and wires the open

Decided in ADR 0022 and, for revisions 5 and 6, ADR 0033; P12 and P22 are the principles
reviewers check.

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
   4 only), then the checks (items 4 and 5). The first failure in this order is the result,
   and no hash or cipher call runs before these pass (`the_first_failure_in_order_is_the_result`
   and `aes_id_and_order` pin both). The
   dictionary's entry counts are checked before any lookup in it (item 3), so everything
   before the checks is bounded work.
3. **The dictionary** (Tables 20, 21, 25). The encryption dictionary, its `/CF` and the `/CF`
   entry a filter names may have at most `MAX_DICT_ENTRIES` (64) entries, and a filter name
   looked up in `/CF` at most 127 bytes (ISO 32000-2 Annex C's name limit), each checked
   before any lookup in it: past either, `Malformed` (`dictionary_entry_bounds`, at the bound
   and one past it for each, and past it with an entry a lookup would also refuse, so the
   bound's error comes first). The bound counts stored entries, a repeated key's included.
   Every entry is read through `Dict::get` (ADR 0033 Decision point 1, P22): a key that appears
   more than once is read by jpdf-syntax's one rule (its last entry, none when that is null;
   specs/core/repeated-keys.md), and jpdf-crypt inspects no entries for repeats and compares no
   values. So for any dictionary within the bound and any key, the outcome with the key
   repeated is the outcome on the dictionary rebuilt from `Dict::get`'s answer (no entry for
   `None`, one entry holding the value for `Some`): `repeats_read_as_the_rebuilt_dictionary`
   checks it, with the work counts, for every key the handler reads and four it doesn't (`Foo`,
   `/CF`'s `Other`, a `/CF` entry's `/AuthEvent`, and the dictionary `/Length` of `/V` 4 and
   5), in the encryption dictionary, `/CF` and the `/CF` entry a filter names, of a revision 4
   and a revision 5 dictionary, for `/Length` a `/V 2` one (`r3`) and, for `/O`, `/U` and `/R`,
   a revision 6 one, with the user, the owner and no password (item 7, the shapes). At the
   bound, a dictionary of 64 stored entries with one repeat reads as its rebuilt dictionary,
   and one of 65 with one repeat is `Malformed("dictionary with more than 64 entries")`
   whatever its rebuilt dictionary does, in each of the three. The encryption dictionary
   defines 12 keys and real `/CF` dictionaries a few, so no file is expected to reach the
   bound. Each key, in the order read:

   | Key | Accepted | Otherwise |
   |---|---|---|
   | `/Filter` | the name `/Standard` | missing or not a name: `Malformed`; another name: `Unsupported` |
   | `/V`, `/R` | integers (`/V` defaults to 0) forming one of the pairs (1, 2), (1, 3), (2, 3), (4, 4), (5, 5), (5, 6) | `/R` above 6: `Unsupported`; `/V 3`: `Unsupported`; `/R` missing: `Malformed`; any other pair, `/V 0` included: `Malformed` |
   | `/Length` (`/V 2` only) | an integer, a multiple of 8 from 40 to 128; default 40 | `Malformed` |
   | `/P` | any integer, read by its low 32 bits in two's complement (item 7) | missing or not an integer: `Malformed` |
   | `/O`, `/U` (`/R` 2 to 4) | strings of exactly 32 bytes, or for `/R` 3 and 4 a `/U` of 16 to 31 bytes, read by its leading 16 (item 7) | `Malformed` |
   | `/O`, `/U` (`/R` 5 and 6) | `/U`: a string of 48 bytes up to `MAX_AES_FIELD_BYTES` (32 MiB), read by its leading 48; `/O`: the same, or of exactly 32 bytes, which no owner password unlocks (item 7) | `Malformed` |
   | `/OE`, `/UE` (`/R` 5 and 6) | strings of exactly 32 bytes | `Malformed` |
   | `/Perms` (`/R` 5 and 6) | a string of 0 to 33 bytes: from 16 bytes, read by its leading 16; shorter, not checked (item 7) | missing, longer or not a string: `Malformed` |
   | `/EncryptMetadata` (`/V` 4 and 5) | a boolean; default `true` | `Malformed` |
   | `/StmF`, `/StrF`, `/EFF` (`/V` 4 and 5) | `/Identity` (the default; `/EFF` defaults to `/StmF`'s filter), or a key of `/CF` whose value is a dictionary with `/CFM` `/None` (or no `/CFM`), or, for `/V 4`, `/V2` or `/AESV2`, for `/V 5`, `/AESV3` | not a name, not in `/CF`, `/CF` not a dictionary, an entry not a dictionary, another `/CFM`: `Malformed` |
   | `/CF` entry `/Length` (`/CFM` `/V2`, `/AESV2` or `/AESV3` only) | absent, or 16 for `/V2` and `/AESV2`, or the values their engine table marks agreed: 128, the reals 16.0 and 128.0, or a name, string, array, dictionary, boolean or stream (item 7); for `/AESV3`, 32 or 256, or the values its engine table marks agreed: an integer from -1 to 40, a multiple of 8 from 48 to 1024, -2^63, -2^31, 2^31, 2^32 − 1, 2^32 or 2^63 − 1, one of the reals -2.0, -1.5, 0.0, 0.5, 16.0, 32.0, 32.5, 47.9, 256.0 and 4294967296.0, or a name, string, array, dictionary or boolean (item 7) | another integer or real: `Unsupported`; a reference: `Unsupported` |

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
   password and refuse 126 (PR #888's probe, item 7; `r6cut`'s vector pins the cut on a file).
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
6. **Result:** a `StandardHandler` with `scheme()` (a `Scheme`: `/V`, `/R`, the key length, `/P`
   as `u32`, `/EncryptMetadata`, and the `CryptFilter` for strings, streams and embedded files:
   `Identity`, `Rc4`, `AesV2` or `AesV3`), `unlocked_by()` (`User` or `Owner`), `permissions()`
   and `perms_check()`, and the file key, which nothing outside jpdf-crypt can read. The
   password is not kept. `permissions()` is the 32 bits that apply: `/P` for revisions 2 to 5
   and for a revision 6 `/Perms` shorter than 16 bytes (`perms_check()` is `NotChecked`), and
   for revision 6 the result of the `/Perms` check
   (Algorithm 13, ADR 0022 point 8), run after every unlock with the file key: `/Perms`
   decrypted (AES-256, ECB on its one block, here CBC with a zero IV and no padding); with the
   `adb` marker in bytes 9 to 11, its bytes 0 to 3 read low-order first are compared with `/P`:
   equal, `/P` applies (`Match`); different, their intersection, the more restrictive grant for
   each bit (`Mismatch`); without the marker, `/P` alone applies (`NoMarker`). Byte 8 (`T` or
   `F` for `/EncryptMetadata`) is not compared, and nothing in the check refuses a file (a
   backend failure is still an error): ADR 0022 point 8 keeps the file open and reports.
   `scheme()`'s `/P` stays the dictionary's value. `EncryptionInfo`, the typed permission set
   and an owner unlock's grant of every permission are ADR 0022 task 3's; the object keys
   (Algorithm 1) and decryption #581's.
7. **Where this differs from ADR 0022's or ISO 32000-2's text, and why** (each measured on
   files we made, with qpdf 12.4.2 and mutool 1.28.6, the engines P14 names):
   - Revisions 2 to 4 are read by their engine table (P14, ADR 0025; #881):
     `crates/jpdf-crypt/tests/engines/r234.tsv`, the output of the `probe` mode of
     `crates/jpdf-crypt/probe/r234.py` with qpdf 12.4.2 and mutool 1.28.6. Each row is one
     file, a vector of the tests' table (`r2`, `r3`, `r4rc4`, `r4aes`; `r3l40`, `r3l40t` and
     `r3l48t` unchanged, the `=` rows) with one entry of its encryption dictionary changed,
     whose content stream is encrypted with the vector's key (Algorithm 1), read with the
     vector's user, owner and no password: each engine's cell is the password kind and file
     key qpdf shows, whether the stream decrypts to its plain text, or a refusal (an exact
     diagnostic with its exit status; any other output stops the probe). The test
     `r234_table` builds the same files (a SHA-256 column ties them) and checks every row
     through `XrefDocument::open` and `unlock`: where both engines open it and decrypt the
     stream, jpdf opens it with qpdf's password kind and key and the row's tolerance kinds; a
     refused row of a file both open with another password is jpdf's wrong password; every
     other file is a dictionary jpdf refuses (`Malformed` or `Unsupported`).
     - `/O` and `/U`, every length from 0 to 66 (the vector's leading bytes, then 0 bytes; 33
       to 66 also with 0xFF bytes): both engines refuse every `/O` but 32 bytes, every `/U`
       longer than 32 bytes, every revision 2 `/U` but 32 bytes and every revision 3 or 4 `/U`
       under 16, and both open a revision 3 or 4 `/U` of 16 to 31 bytes with the user and the
       owner password to the vector's key (mutool warns; Algorithm 6 compares 16 bytes). So
       point 11's reading of a longer value by its leading bytes is ruled out (ADR 0022
       carries the correction), and jpdf reads a revision 3 or 4 `/U` of 16 to 31 bytes by its
       leading 16 (`UserFieldShort`); any other length is `Malformed`.
     - A `/V2` or `/AESV2` crypt filter's `/Length` (Table 25: bytes for the standard handler,
       16 for `/V 4`'s 16-byte key), every integer from -1 to 1024, the integer extremes, reals
       around 5, 16 and 128, each other type holding 16 or 128, `null`, `6 0 R` (a reference to
       16) and `5 0 R` (a reference to the content stream), on `r4rc4` and `r4aes`: with the
       user and the owner password, qpdf opens every row (it ignores the entry), and mutool
       reads an integer as bytes below 40 and as bits from 40: it opens 16 and 128, refuses 5 to
       15 and the multiples of 8 from 40 to 120 as a wrong password, and refuses every other
       integer (-1 to 4, 17 to 39, the rest from 41, the extremes) as an invalid key length. Of
       the reals it opens 16.0 and 128.0 and refuses 5.0, 16.5, 128.5, .5, 0.0 and -1.0, and it
       opens every name, string, array, dictionary and boolean (`/16`, `/128`, `/Foo`, `(16)`,
       `(128)`, `<10>`, `[16]`, `[128]`, `[]`, `<<>>`, `<< /Length 128 >>`, `true`, `false`),
       `null` and `5 0 R` (a reference to the content stream). jpdf reads exactly the agreed
       values: 16, none and `null` (no entry, P22) as they are, and 128, 16.0, 128.0 (compared
       bit for bit) and any name, string, array, dictionary, boolean or stream as no `/Length`
       (`CryptFilterLength`, the kind of the `/AESV3` reading below); every other integer or
       real is `Unsupported`, and a reference stays `Unsupported` (the caller resolves the
       dictionary's references, item 1; the test resolves `6 0 R` and `5 0 R` as the open's
       caller will).
   - Algorithm 3 step c: ISO 32000-2 runs its 50 MD5 runs over the whole previous digest;
     qpdf and mutool run them over its first n bytes. The two agree for a 16-byte key and
     differ for a shorter one (revision 3 with `/V 1`, or `/V 2` with `/Length` under 128).
     jpdf reads it as both engines do (P14: their agreed reading), so an `/O` computed their
     way opens with the owner password (`r3l40t`, `r3l48t`) and one computed the ISO way opens
     with the user password only, as in both engines (`r3l40`): the engine table's `=` rows
     of `r3l40`, `r3l40t` and `r3l48t`. Trying both readings would make an owner check four
     derivations, over ADR 0022 point 11's two. Which producers write which, and what pdf.js
     and Acrobat read, is not measured (neither is installed with the engines, and qpdf
     writes a 40-bit key with revision 2 only); a file of the ISO reading still opens with its
     user password.
   - `/P` (Table 21; §7.6.4.2 reads it as an unsigned 32-bit quantity, written as a signed
     integer): any integer is read by its low 32 bits, the tolerance J-SC-02 asks for ("a `/P`
     written unsigned (`4294967292`) is read leniently as `-4`"), over the neighborhood both
     engines read the same way. The probe is the engine table's `/P` rows: `r3` with each
     spelling, its `/U` and the key of its content stream computed by the script from the
     low 32 bits (Algorithms 2 and 5; `/O` doesn't depend on `/P`), so an engine that read
     other bits would derive another key and fail the user password and the stream:

     | `/P` written | qpdf | mutool | jpdf |
     |---|---|---|---|
     | -4, 4294967292, 8589934588, -4294967300 | opens | opens | low bits FFFFFFFC |
     | 2147483647, -2147483649 | opens | opens | 7FFFFFFF |
     | 2147483648, -2147483648 | opens | opens | 80000000 |
     | 4294967295, 9223372036854775807 | opens | opens | FFFFFFFF |
     | 4294967296, -9223372036854775808 | opens | opens | 00000000 |
     | 1 | opens | opens | 00000001 |
     | 1.5 | refuses | opens, warns | `Malformed` |

     "Opens" is with the user and the owner password, to the same key in both engines, the
     stream decrypted. `r234_table` checks each opened row's key, password kind and
     `scheme().permissions` (an odd `/P`, 2147483647, included), and `1.5`, which splits them,
     refused; `dictionary_edits` drives the qpdf-made `r3` (`/P -4`) through the integer
     spellings: those with the low bits FFFFFFFC open it, the others are valid dictionaries it
     doesn't open; `permissions_are_the_low_32_bits` checks the jpdf column for each.
     A `/P` outside the signed 32-bit range is the tolerance kind `PermissionsOutOfRange`, in
     `Scheme::tolerances` (P11; its row is in specs/core/recovery.md).
   - Revisions 5 and 6 read the values ISO 32000-2 gives (ADR 0033 Decision point 4) and the
     neighbors their engine table marks agreed (Decision point 5, P14), each with its
     tolerance kind in `Scheme::tolerances` (rows in specs/core/recovery.md). The table is
     `crates/jpdf-crypt/tests/engines/r56_tolerances.tsv`, the output of the `probe` mode of
     `crates/jpdf-crypt/probe/r56.py` with qpdf 12.4.2 and mutool 1.28.6: one file per row, a
     base vector (`r5` and `r6` with their user, owner and no password; `r6empty`, whose user
     password is the empty one, with none and its owner password) with one entry changed, and
     each engine's reading: opened (qpdf: the password kind and the file key), a refused
     password or a refused dictionary. The probe stops at any other exit status or error
     line, each refusal being an exact diagnostic with its exit status (PR #888's S4.9). The
     test `r56_table` builds the same files (a SHA-256 column ties them) and checks every row
     through `XrefDocument::open` and `unlock`: where both engines open it, jpdf opens it with
     qpdf's password kind and key and the row's kinds; anywhere else (both refuse, or they
     split), jpdf doesn't unlock it. Its forge and check modes and their output are in
     `probe/r56.txt`.
     - Algorithm 2.B step e: both engines open `r6eq`, whose `/U` validation hash stops at
       round 76 on a last byte of 44 (76 − 32): "at most n − 32" with n the rounds done, as
       ADR 0022 point 11 reads it. Reading "less than" would run on and derive another hash;
       reading n as the rounds done minus one (stop when n − 1 ≥ 64 and the byte ≤ n − 33)
       derives another hash for `r6perm` and `r6utf8`, whose `/U` both engines and jpdf
       open, so their vectors fail it; "less than" fails `the_stop_test` (a last byte of 32
       stops after round 64), and `r6eq`'s vector shows it on a file.
     - `/O` and `/U`, every length from 0 to 66 (the base's leading bytes, then 0 bytes; 49 to
       66 also with 0xFF bytes) and tails of 1024 bytes, 8 MiB, the parser's string limit
       (`max_string_bytes_per_parse`, 32 MiB) and one byte under it, each all 0 and all 0xFF:
       both engines open every length from 48 up, with each password, to the base's key (ADR
       0022 point 11: read by the leading 48 bytes, `PasswordFieldLong`). Below 48 they split or
       both refuse (with the user password qpdf opens a `/U` of 40 to 47 and an `/O` of any
       other length under 48, and mutool refuses them; both refuse a `/U` under 40), except a
       32-byte `/O`: both open it with the user password and refuse the owner password, so jpdf
       reads it with no owner check (`OwnerFieldShort`). The pattern is "48 bytes up to the
       string limit" (`MAX_AES_FIELD_BYTES`, equal to the default limit, which the test
       asserts), as every tail row is agreed; the parser's limit counts every string and name of
       the dictionary's object, so the rows at the limit and one byte under it stop in the
       parser (`LimitExceeded("string bytes in one object")`, a limit before a tolerance) and
       the 8 MiB ones open.
     - `/OE` and `/UE`, 0 to 33 bytes and missing: only 32 is agreed (31 and 33 split: qpdf
       opens, mutool refuses), so they stay exactly 32 bytes.
     - `/Perms`, 0 to 33 bytes (17 to 33 also with 0xFF bytes past the 16) and missing: both
       engines open every length (qpdf warns that it doesn't match below 16, and not from 16 up,
       where the leading 16 bytes are the base's), and split on a missing one (qpdf refuses,
       mutool opens), which stays `Malformed`. jpdf checks the leading 16 bytes of a `/Perms` of
       16 to 33 and doesn't check a shorter one (`PermsLength`; `perms_check()` is
       `NotChecked`); longer than 33 is not in the table and is `Malformed`.
     - An `/AESV3` crypt filter's `/Length`, with a content stream the engines decrypt and
       compare with its plain text: 32 and 256 are the values ISO 32000-2 Table 25 gives
       (2020 edition): "The standard security handler expresses the Length entry in bytes
       (e.g., 32 means a length of 256 bits)", and "When CFM is AESV3, the Length key shall
       have a value of 256"; the PDF Association's resolved errata issue 184 (2022) adds "for
       public-key security handlers, and 32 for the standard security handler", and 256 stays
       read, as ADR 0033 Decision point 4 decided. Over every integer from -1 to 1024 both
       engines open -1 to 40 and every multiple of 8 from 48 to 1024 and split on the others
       (mutool: "invalid key length"); of the extremes, they open -2^63, -2^31, 2^31, 2^32 −
       1, 2^32 and 2^63 − 1 and split on 2^31 − 1. Reals follow no rule jpdf could read: mutool
       turns one into an integer its own way, so the engines split on 40.9, 41.0, 48.5,
       1023.0, 1024.9, 2147483647.0 and 2147483648.0 and agree on -2.0, -1.5, 0.0, .5, 16.0,
       32.0, 32.5, 47.9, 256.0 and 4294967296.0. Every name, string, array, dictionary and
       boolean probed opens in both, those holding 41 or 255 included (`/41`, `/255`, `(41)`,
       `<ff>`, `[41]`, `<< /Length 41 >>`), and the empty array and `false` too, as do `null`
       and `6 0 R` (a reference to 32), and every opened row decrypts to the plain text. jpdf
       reads exactly those: the agreed integers, the ten agreed reals compared bit for bit, and any name,
       string, array, dictionary or boolean (`CryptFilterLength`, but for 32, 256 and `null`,
       which `Dict::get` reads as no entry, P22); the file key is 32 bytes whatever `/Length`
       says. An integer or real the table doesn't hold or splits on (41, 1025, 2^31 − 1, -2,
       41.0, 1.0) is `Unsupported`, and a reference stays `Unsupported` (the caller resolves the
       dictionary's references, item 1; the test resolves `6 0 R` as the open's caller will).
     - A `/CF` filter of a `/V 5` dictionary with `/CFM /AESV2` or `/V2`: both open, mutool
       reading it as `/AESV3` ("illegal encryption method for revision 5/6, assuming AESV3")
       and qpdf as written, so no reading is chosen: `Malformed`.
     - `/V 4` with `/R 6` and `/V 5` with `/R 4`: both refuse; `Malformed`.
     - A key twice: read by jpdf-syntax's rule (item 3, P22), whose engine table (#975,
       specs/core/repeated-keys.md) holds PR #888's rows
       (`crates/jpdf-crypt/tests/engines/r56_repeats.txt`): both engines read the last value,
       as `Dict::get` does, but for `pdupwrong` (a wrong `/P` after a valid one: qpdf refuses,
       mutool opens), whose last value `/Wrong` jpdf refuses as not an integer. So no
       first-value reading of a repeat ships (ADR 0033 Decision point 3).
   - Revision 5's hash is one SHA-256 run over the password and the salt, and for the
     owner's two hashes the 48 bytes of `/U` too (as for revision 6):
     ISO 32000-2 deprecates revision 5 and gives it no hash of its own (its Algorithm 2.A uses
     2.B); the single SHA-256 is Adobe's Extension Level 3 (Adobe Supplement to ISO 32000,
     BaseVersion 1.7). qpdf 12.4.2 writes it (`r5`, whose key jpdf derives to qpdf's
     `--show-encryption-key`), and both engines open PR #888's forged `r5f` with either
     password (its vector is one of the tests').
8. **The encrypted open** (jpdf-syntax; ADR 0022 point 5 and Enforcement 1, task 1, #720).
   `XrefDocument::open(data, limits)` reads the cross-reference chain as `XrefDocument::parse`
   does and returns `Opened::Plain(doc)`, the same document `parse` returns, or
   `Opened::Encrypted(doc)`. `parse` is unchanged: it still refuses an encrypted file with
   `Unsupported("encrypted documents")` as soon as the trailer that selects its `/Encrypt` has
   been read, so `jpdf-engine` keeps exit 3 for every encrypted file until #581 calls `open`.
   - *Which `/Encrypt`* (point 5): the newest trailer of the chain decides (#869, the owner's
     ruling, option 1). Each entry is read as `Dict::get` reads it (P22: a repeated key's last
     entry, none when that is null, as qpdf, mutool and pdfinfo read every repeat of
     specs/core/repeated-keys.md's tables; #976). A non-null `/Encrypt` value there selects it
     (before #976 a duplicate key there was `Unsupported("duplicate /Encrypt key")`). No value
     there (no key, or a null last entry), with that trailer's `/Root` a reference, makes the
     document plain, as `parse` reads it: `EncryptAbsentOverOlder` (no key) or
     `EncryptNullOverOlder` (#861) when an older trailer has a value; without that `/Root`, it
     decides nothing. Once a value is selected, the older
     trailers' `/Encrypt` are not looked at, but their sections are still read and checked, as
     for any document (a malformed older `/Prev` fails the open, where `parse` has already
     refused).
   - *Only the newest trailer's.* When the newest trailer decides nothing (no value, and its
     `/Root`, as `Dict::get` reads it, is not a reference to an object numbered above 0), an
     older trailer's value is
     `Unsupported("/Encrypt only in an older trailer")` at the newest older trailer with an
     `/Encrypt` value; a null (last) entry there is no entry. For most such `/Root` shapes the
     engines split (qpdf and mutool find no `/Root`, pdfinfo reads the older `/Encrypt`), and a
     refusal needs no engine table (P14). One shape all three open unencrypted is refused by
     the gate itself: a direct catalog dictionary as `/Root` (not a reference), in those of the
     table's rows whose `root` is `dict` that read `u u u` with an older value and none in the
     newest trailer (`/Root null /Root 1 0 R` was the other until #976, which
     reads it as its last entry, a reference, as the engines do). An older trailer's `/Encrypt`
     is never the encryption dictionary (#869). In the committed `/Encrypt` engine table, 550
     of 3568 rows are this refusal (`trailer_encrypt_reading_matches_the_engine_table` pins
     the count). When #976 merged the table had 2899 rows and 500 of them were this refusal
     (308 before #976; of the 612 rows refused then as a duplicate key, 192 became this
     refusal, 182 select object 9 and 238 are plain).
   - *Where the dictionary is* (point 5's location checks): a direct dictionary in that trailer
     (`encryption_ref()` is `None`), or a reference whose object resolves, undecrypted, to a
     dictionary that is not a stream's (`encryption_ref()` is the reference). Any other value (a
     boolean, number, string, name or array), a reference to a free or missing object or to
     another generation (null, §7.3.10), to an object that is not a dictionary, or to a stream
     (the token after the dictionary is `stream`, §7.3.8.1; one token read under the lexing
     budget, bytes that don't lex there read as no stream, a limit passed through), is
     `Malformed("/Encrypt is not a dictionary")` at the trailer's section; an error of that
     resolve (a header that doesn't match, a limit) is the open's. Point 5's object-stream
     checks: an indirect dictionary at a type 2 entry of a cross-reference stream is
     `Malformed("/Encrypt in an object stream")`, and a reference among its values to an
     object at one is `Malformed("/Encrypt references an object in an object stream")`, both
     before any of its values is resolved (#575; test `encryption_and_object_streams`). A reference to a
     free or missing number is not one.
   - *Which `/ID`* (point 5): `first_id()` is the first element of the `/ID` of the trailer the
     `/Encrypt` came from, the newest: a trailer "has" one when `Dict::get(ID)` (P22) reads an
     array whose first element is a direct string. Any other value (none, a string, an empty
     array, a first element that is a number, a reference or an array, a `null` alone or as the
     last of a repeated `/ID`) is no `/ID`. A repeated `/ID` is read by its last entry, as
     `Dict::get` reads it (P22, #976; before it, by its first). ADR 0022 point 5 reads that as the newest other trailer's `/ID`, else the
     empty string, a tolerance kind with no engine table yet (P14), so `open` refuses it with
     `Unsupported("encrypted document without a first /ID string")` until #948 measures it;
     Table 15 requires `/ID` with `/Encrypt`. Its length is jpdf-crypt's check (item 2: at most
     1024 bytes for revisions 2 to 4). The open sets no tolerance kind.
   - *What it resolves* (Enforcement 1): `exempt()` lists the encryption dictionary's reference
     (when indirect) and every reference in the dictionary's value, at any depth of its direct
     arrays and dictionaries (`/CF << /StdCF 5 0 R >>`, `/O [6 0 R]`), in object order, each
     once. It walks every stored entry, so an entry a later repeat of its key overrides (which
     `Dict::get` doesn't read, P22) still adds its references: the one place the open reads a
     repeated key otherwise, until #1122. `resolve(r)` returns those objects as parsed, undecrypted; every other reference (a
     reference inside a resolved object that the dictionary doesn't name, another generation
     of an exempt number, a free or missing number) is `LOCKED`, `Unsupported("an encrypted
     document's object before its handler is attached")`, with nothing read (no byte lexed,
     nothing cached). Resolving never adds to the set. `encryption()` is the dictionary as
     written, references left in it. No other method reads the document: the type has no
     `trailer()` and no other resolve, and its `Debug` prints the dictionary's reference and
     two counts, none of the file (`XrefDocument`'s own `Debug` prints the file's bytes, so it
     is not used); `recovery()` is the chain read's report.
   - *Retained bytes* (ADR 0017 requirement 5): until `attach`, the document keeps the
     dictionary, the `/ID` string and the exempt set. They are charged to
     `Limits::max_retained_bytes_per_document` with the cache, by the cache's measure (the
     dictionary's retained cost unless the cache already holds it, the string's allocation, 64
     bytes per exempt entry); past it the open fails with `LimitExceeded("retained bytes")`.
     `retained_bytes()` reports the total; `attach` drops all three and resets the count with
     the cache.
9. **The seam** (point 7). `EncryptedDocument::attach(decryptor)` returns the `XrefDocument`,
   which from then on passes every indirect object it parses, with its reference, to
   `Decryptor::decrypt_object` before caching it, the encryption dictionary and the objects
   referenced in it included (the handler exempts them by number, from the `exempt()` set it
   was built with). `attach` empties the object cache, so an object resolved undecrypted before
   it is parsed again and handed over too; the byte spans stay. A handler error fails that
   resolve and nothing is cached, so the next resolve calls it again; a free or missing object
   is null without a parse and reaches no handler. The trait is jpdf-syntax's
   (`fmt::Debug + Send`); jpdf-crypt's handler implements it in #581, which also adds stream
   data, and #576 object streams. Nothing in this PR implements it outside the tests.
   The types don't make the handler jpdf-crypt's: the trait and `attach` are public (jpdf-crypt
   depends on jpdf-syntax, not the reverse), so a crate that attaches a `Decryptor` that
   decrypts nothing reads every object undecrypted through the returned document's `resolve`.
   That only jpdf-crypt's handler is attached, by the engine's open (#581), is reviewer
   vigilance, as ADR 0022 Enforcement 1 says of calls to the rule function.

## Persistence
Nothing is written. Unlocking changes no file; the handler lives as long as its caller keeps
it (the open `Document` from #581, ADR 0022 point 3).

## Undo
Not applicable.

## Errors
| Error | When | Exit (CLI, #581) |
|---|---|---|
| `SyntaxError::Unsupported("/Encrypt only in an older trailer")` | item 8: the newest trailer decides nothing (no `/Encrypt` value, its `/Root` not a reference to an object numbered above 0 as `Dict::get` reads it) and an older trailer has a value (#869) | 3 |
| `SyntaxError::Unsupported("encrypted document without a first /ID string")` | item 8: the `/Encrypt` trailer has no first `/ID` string (#948) | 3 |
| `SyntaxError::Malformed("/Encrypt is not a dictionary")` | item 8: the selected value is not a dictionary, a stream, or a reference to neither | 2 |
| `SyntaxError::LimitExceeded("retained bytes")` | item 8: the dictionary, `/ID` and exempt set pass `max_retained_bytes_per_document` | 2 |
| `SyntaxError::Unsupported` (`LOCKED`) | item 8: a resolve of a non-exempt object before `attach` (a caller's error, not the file's) | 3 |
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
The encrypted open (item 8) reads the chain under the limits `parse` reads it under. For an
indirect dictionary it adds one resolve and one token (a direct one was parsed with the
trailer, so it adds neither): the dictionary's object counts against `max_objects_per_job`
(`the_dictionarys_resolve_counts_against_the_documents_objects`, at the least that opens and
one less), and the stream check's token against the lexing budget, whose limit it passes
through (`the_stream_check_passes_the_lexing_limit_through`: the least slack that reads the
`stream` keyword is the bytes the same reads lex without the check plus the 7 of `\nstream`,
and one byte less is the budget's error). It also walks the dictionary's value, whose depth the
parser already bounded (`Limits::max_nesting_depth`), putting its references into a charged
map with a memory checkpoint per reference (P8; `the_encrypted_open_propagates_a_refusal`),
and charges item 8's retained bytes (`the_locked_documents_data_is_retained_bytes`, each term
pinned, at the exact cost and one byte less). The `/ID` string and the `/Encrypt` value are
moved out of their trailer, not copied. No new `Limits` field.

For unlocking, no `Limits` field applies: the work doesn't depend on the document's size. The
bounds (ADR 0022 point 11), each with its exact-boundary test:
- The password: 1024 bytes pass to the checks, 1025 fail with no hash run
  (`password_input_boundary`; multi-byte text counts bytes).
- The first `/ID` element (revisions 2 to 4): 1024 bytes are hashed, 1025 are `Malformed`
  with no hash run (`id_boundary`); revisions 5 and 6 don't read it, so 1025 bytes open
  (`aes_id_and_order`).
- `/O` and `/U`: 32 bytes pass and 33 are `Malformed` for revisions 2 to 4; 31 are
  `Malformed` for `/O` and for a revision 2 `/U`, while a revision 3 or 4 `/U` of 31 and of 16
  bytes passes and one of 15 is `Malformed` (item 7; `r3` and `r4rc4`). For 5 and 6
  (item 7), `/U` of 48 and 64 bytes passes and 47 and 32 fail; `/O` of 32, 48 and 64 passes
  and 31, 33 and 47 fail; at `MAX_AES_FIELD_BYTES` (32 MiB, the parser's default string
  limit) the parser stops the file first (`r56_table`'s tails); a longer one never reaches
  the handler through `Document::open`, which clamps every limit to its default (P1), and is
  `Malformed` for a caller below it with raised limits. `/OE` and `/UE`:
  32 pass, 31 and 33 fail; `/Perms`: 0, 15, 16, 17 and 33 bytes pass, 34 fails. `/Length`: 40
  and 128 pass, 32, 41, 127 and 136 fail; an `/AESV3` filter's: -1, 0, 40, 48, 1016 and 1024
  pass, -2, 41, 47, 255, 257, 1023, 1025 and 1032 fail, and the extremes and their neighbors
  as item 7 lists (`dictionary_edits`, `aes_dictionary_edits`, `r56_table`).
- The prepared password of revisions 5 and 6: 127 bytes, cut (`aes_candidates`: 127 bytes
  are kept, 129 cut to them, and a cut inside a character).
- Work per call, revisions 2 to 4: at most two candidates; a user check is 52 MD5 runs (51 for
  Algorithm 2, one for Algorithm 5) and 20 RC4 passes for revisions 3 and 4 (MD5 over at most
  32 + 32 + 4 + 1024 + 4 bytes), 1 and 1 for revision 2; an owner check is 51 MD5 runs and 20
  RC4 passes (1 and 1) followed by a user check. So a failed revision 3 or 4 unlock with two
  candidates is 310 MD5 runs and 120 RC4 passes, whatever the key length, pinned by
  `a_wrong_or_missing_password_fails_after_the_bounded_work`; each RC4 call is given a fixed
  `DecodeLimits` with an output cap of 32 bytes (its inputs are at most 32 bytes), not one
  derived from `Limits::decode_limits`: the decryption of document data (#581) takes the
  derived, charged one (P2, P8).
- Work per call, revisions 5 and 6: one candidate and at most three hashes (a failure is two, a
  user unlock two, an owner unlock three). Revision 5's hash is one SHA-256 run. Revision 6's
  is one SHA-256 run, then Algorithm 2.B's rounds, each one AES-128 call over K1 and one SHA-2
  run over E, both at most 64 × (127 + 64 + 48) = 15 296 bytes (`MAX_K1_BYTES`). The stop test
  ends the loop after at most 287 rounds (E's last byte is at most 255), and the loop has an
  explicit cap of `MAX_ROUNDS` = 287 as well: `the_stop_test` drives the predicate on its own
  (a last byte of 32 stops after 64 rounds and not 63, 33 after 65 and not 64, 100 after 132
  and not 131, 255 after 287 and not 286, nothing before 64), and `the_loop_cap` runs the loop
  with a predicate that never stops and counts 287 AES calls and SHA-2 runs. No file steers the
  round count (it follows from AES output), so the cap is reached by no fixture; the vectors
  pin each run's count, taken from the independent script (`probe/r56.py check` recomputes
  them), and
  `hostile_u_and_o_fail_after_the_bounded_work` pins a wrong password on `/U` and `/O` of all
  0xFF and all 0 bytes. So an unlock is at most 3 × (1 + 287) SHA-2 runs and 3 × 287 + 2 AES
  calls (the key and, for revision 6, `/Perms`). Each AES call is given a fixed `DecodeLimits`
  cap: 15 296 bytes for the rounds, 32 for `/UE` and `/OE`, 16 for `/Perms` (the tests'
  backend refuses any other).
- Memory: fixed-size secrets (`Secret<N>`, at most 32 bytes for revisions 2 to 4; for 5 and 6 a
  127-byte candidate, 64-byte SHA-2 outputs, K1 in one 15 296-byte buffer on the stack reused
  across rounds, and each round's E in another) and two candidate slots held inline, so
  jpdf-crypt makes no heap allocation of its own; the backends' returned `Vec`s (at most 32
  bytes each for revisions 2 to 4, 15 296 for 5 and 6) are theirs to allocate (P8).
- Dictionary lookups: at most 26 `Dict::get` calls (a `/V 5` dictionary whose `/StmF`, `/StrF`
  and `/EFF` all name a `/CF` entry with `/CFM` and `/Length`: 10 entries of its own, 5 lookups
  for each of `/StmF` and `/StrF`, 6 for `/EFF`, which is read once to see whether it is there;
  `lookups_are_bounded` pins the 26), each over at most 64 entries (item 3's
  bound, checked first), comparing names of at most 127 bytes against them and no values
  (`Dict::get`, P22), with no allocation (`dictionary_entry_bounds`,
  `the_entry_bound_counts_a_repeat`).

## Security
- **The encrypted open** (item 8): what it hands out is file data the handler doesn't decrypt
  (point 7: the encryption dictionary and everything in it) and the trailer's `/ID`; no secret
  passes through jpdf-syntax before #581, and `Decryptor` gets objects, never a key. The
  self-check:
  - Arithmetic on input-derived values: the retained cost, by `saturating_add` and
    `saturating_mul` as the cache's (an overflow can only refuse); nothing else new.
  - What broken implementation still passes? A typestate that resolved every object would
    fail `an_encrypted_open_resolves_only_the_dictionary_and_its_references` (seven refused
    references, one per way of not being exempt, each with the lexed bytes and retained bytes
    unchanged), and a `Debug` that printed the file fails it on the pinned text; a walk that
    stopped at the top level fails on `/CF << /StdCF 5 0 R >>` and `/O [6 0 R]`; a selection
    that kept reading older `/Encrypt` values fails on `/Encrypt (x)` and a duplicate key whose
    last entry is a value in an older trailer; a selection from an older trailer, and an older value read when the newest
    trailer has no `/Encrypt` and its `/Root` is a reference (#869), fail
    `encrypt_comes_from_the_newest_trailer`'s chains; an `attach` that kept
    the cache fails on objects 4 and 6 (resolved before, handed over after) and on
    `retained_bytes`; `open` answering any row of the `/Encrypt` engine table otherwise than
    the newest trailer's shape gives fails `trailer_encrypt_reading_matches_the_engine_table`
    row by row, with the count of each answer pinned. Not seen: object-stream entries (none
    exist yet, item 8).
  - Filters, gates, parsers: each refused `/Encrypt` value, stream ending and `/ID` shape has
    an accepted neighbour (`the_encryption_dictionary_is_direct_or_an_indirect_dictionary`,
    `the_id_is_the_encrypt_trailers_first_string`), and the newest-trailer rule has its
    nearest misses (`encrypt_comes_from_the_newest_trailer`).
- **Secrets** (point 3, P12): the candidates, padded passwords, file key, RC4 keys, MD5
  outputs, SHA-2 outputs (K of Algorithm 2.B and the hashes of 2.A), K1 and E are
  `Secret<N>` values: a fixed array and a length, no derived trait, a `Debug` that prints
  `Secret`, bytes reachable only inside the crate, zeroed and passed through `black_box`
  on drop (best effort, not claimed). Each `Vec` a backend returns is copied into a `Secret` and
  overwritten in place at once, whatever its length (`secret_storage` reads the zeroed buffer
  back). The PDFDocEncoding candidate is built in a `Secret` byte by byte, so a character with
  no code, which ends the conversion, drops a `Secret` too. Not claimed: the backends' internal
  state, copies the compiler makes when it moves a value, the spare capacity of a `Vec`, and the
  caller's `&str`.
- **Leak test** (Enforcement 3): `nothing_formatted_holds_an_aes_secret` formats, with
  `Display` and `Debug`, a revision 6 wrong-password, missing-password and `Malformed` error
  and two `Backend` errors (a short SHA-2 digest, an AES failure), an AES failure on the
  `/UE` call, made with the key hash after the right password, one on the `/Perms` call,
  made with the file key (the test checks the call's key and data), and a `/Perms` and a
  `/UE` length error, and with `Debug` the handler and the candidate of a marker password, and
  finds neither the marker, its candidate, that key hash nor `r6`'s file key, pinning every
  text. `nothing_formatted_holds_a_secret` formats, with `Display` and `Debug`, a wrong-password, a
  missing-password, a too-long-password, a `Malformed`, an `Unsupported` and two `Backend`
  errors (an output of the wrong length, and an error the backend returned; each produced by
  `unlock`), and with `Debug` the handler, both candidates of a marker password, both padded to
  32 bytes, and a `Secret` holding the file key, and finds neither the marker, its candidates
  or padded candidates (as hex in both cases, as a byte list and as text) nor the file key; it
  pins every text, so a formatter that prints nothing, or prints the bytes, fails.
- **Self-check:**
  - Arithmetic on input-derived values: `/Length` / 8 and `% 8` (constant divisors, after the
    range check), the conversions of `/V`, `/R` and `/P` (`try_from`, failures typed), the
    candidate position (`saturating_add`, bounded by 32) and the padding index
    (`saturating_sub`, below 32); for revisions 5 and 6, the buffer positions of `Secret`'s
    `extend` (`saturating_add`, then a checked range), the sum of E's first 16 bytes
    (`saturating_add`, at most 4 080) and `% 3`, and the stop test's `last + 32`
    (`saturating_add`). Nothing else.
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
    Revisions 5 and 6: 6 qpdf-made dictionaries (revision 5, revision 6 with a user password, an
    empty one, `/EncryptMetadata false`, restricted permissions, non-ASCII passwords) and 7 forged
    by the independent script, 34 password cases, each with its key and the round count of every
    Algorithm 2.B run as that script counts them (its `check` mode), so a wrong stop test, a wrong
    hash choice in step c, a wrong K1, a swapped salt or a missing `/U` in the owner hash derives
    another hash and fails; `r6perm` and `r6utf8` tell the rounds-done reading from an off-by-one
    one (item 7). The longest K1 (a 127-byte candidate, a 64-byte K, 48 bytes of `/U`) is reached by
    `the_loop_cap`, not by a vector; forged vectors reach it from a file (`r6long`), tell "at most"
    from "less than" in step e (`r6eq`) and pin the 127-byte cut in a file (`r6cut`). The `/Perms`
    check: `the_perms_check` has a `Match` (`r6`, `r6perm`, `r6pf`), a `Mismatch` where `/Perms`
    grants less than `/P` (`r6pmis`), where `/P` grants less (`r6` with `/P` -3392 or 0) and where
    each grants a bit the other doesn't (`r6pmis` with `/P` -3900), a `NoMarker` (`r6pnom`, its
    marker `xdb`, with a `/P` that grants more than its block), and revision 5's `NotChecked` with
    `/P` 0; `the_perms_block` encrypts chosen blocks with `r6`'s file key: a marker that differs
    from `adb` in each of its three bytes, in case, or by a shift of one byte either way is
    `NoMarker` with `/P` whole, though the block grants less. So a check that ignored the marker or
    read part of it, intersected without it, took `/Perms` or `/P` alone on a mismatch, or ran for
    revision 5 fails; the equivalence test compares the permissions and the check too, with revision
    6 rows for `/P` and `/Perms`. Every row of item 3's `/V 5` terms has a rejected value and its
    accepted neighbour in `aes_dictionary_edits` or `aes_scheme`. A backend's wrong length is tested
    on each kind of AES call (rounds, `/UE`, `/Perms`) and on SHA-2. The repeated-key reading has
    `repeats_read_as_the_rebuilt_dictionary` (item 3): a rule of jpdf-crypt's own that differs from
    `Dict::get`'s answer on a shape it builds fails it. Not seen: a revision 5 or 6 file written by
    another producer than qpdf, a password that SASLprep changes (ADR 0022 task 2), a repeat shape
    the test doesn't build (a value type or position it omits; ADR 0033 Verification), and a
    repeated-key rule in another crate (reviewer vigilance, P22). The tolerances (item 7):
    `r56_table` checks every row of the engine table, so a reader that accepted a length the
    engines split on (a 47-byte `/U`, a 33-byte `/OE`, a missing `/Perms`, a `/Length` of 41 or
    2^31 − 1), refused one they agree on, read a long `/O` or `/U` by other bytes than its
    leading 48 (another key, or the wrong password kind with the owner password), checked the
    owner password on a 32-byte `/O`, or set a kind on a row without that shape (or none on one
    with it) fails on that row; `aes_dictionary_edits` has each range's ends and the values one
    past them. Accepting a long field copies its leading 48 bytes only: the string is the
    parser's, charged there, and the handler allocates nothing for it; a non-integer
    `/Length` is not walked. Not seen: an `/O` or `/U` longer than the default string limit
    under raised limits but for `aes_field_length_boundary`'s one byte more, and a `/Length`
    integer outside the table other than the near misses `aes_dictionary_edits` lists (each is
    `Unsupported`).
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
The encrypted open (items 8 and 9): `crates/jpdf-syntax/src/encrypted_tests.rs`
(`an_encrypted_open_resolves_only_the_dictionary_and_its_references`,
`a_file_without_encrypt_opens_as_parse_reads_it`,
`the_encryption_dictionary_is_direct_or_an_indirect_dictionary`,
`the_id_is_the_encrypt_trailers_first_string`, `encrypt_comes_from_the_newest_trailer`,
`the_locked_documents_data_is_retained_bytes`,
`the_stream_check_passes_the_lexing_limit_through`,
`the_dictionarys_resolve_counts_against_the_documents_objects`,
`an_attached_handler_sees_every_parsed_object`), `the_encrypted_open_propagates_a_refusal` in
`crates/jpdf-syntax/src/mem_tests.rs`, and `open` against every row of
`crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv` in
`crates/jpdf-syntax/tests/encrypt_trailers.rs`.

Unlocking: `crates/jpdf-crypt/src/tests.rs`, unit tests with `jpdf_backends::OwnCrypto` behind
a counting wrapper:
- `qpdf_vectors_unlock_with_the_user_and_the_owner_password`: 9 qpdf-made files (CONSTITUTION
  18: only their dictionary values, `/ID` and qpdf's `--show-encryption-key` output are
  committed) and 4 dictionaries the Python implementation computed, 25 password cases and the
  empty password given as text, each with the key and the work.
- `a_wrong_or_missing_password_fails_after_the_bounded_work`, `password_input_boundary`,
  `id_boundary`, `the_first_failure_in_order_is_the_result`, `dictionary_entry_bounds`: the
  errors, bounds and order above.
- `dictionary_edits` (81 rows), `permissions_are_the_low_32_bits` and
  `version_4_crypt_filters`: item 3's table.
- `r234_table` (`src/tests/r234_table.rs`): item 7's revision 2 to 4 engine table,
  `crates/jpdf-crypt/tests/engines/r234.tsv`, written by `python3 -I
  crates/jpdf-crypt/probe/r234.py probe <empty scratch dir>` (8,835 rows, about 3 minutes; it
  needs qpdf, mutool and `openssl`; the script is an independent implementation of Algorithms
  1, 2 and 5 on hashlib, its own RC4 and `openssl enc`, written from ISO 32000-2, not from
  jpdf): `table_has_the_scripts_rows` and `rows_read_as_the_engines_agree` (235 rows both
  engines open, opened by jpdf with qpdf's password kind and the whole key the row's content
  stream is encrypted with, the row's kinds and, for a
  `/P` row, its low 32 bits; a refused row of a file both open with another password a wrong
  password; every other file a dictionary jpdf refuses).
- `a_backend_returning_the_wrong_length_is_an_error`, `password_candidates`,
  `pdfdoc_specials`, `nothing_formatted_holds_a_secret`, `secret_storage`.

`crates/jpdf-crypt/src/tests/aesv3.rs`, revisions 5 and 6, on the same counting wrapper (which
also counts SHA-2 runs and AES calls and checks each AES call's cap):
- `aes_vectors_unlock_with_the_user_and_the_owner_password`: 6 qpdf-made dictionaries
  (`--bits=256`, `--force-R5` for `r5`; only their values and qpdf's `--show-encryption-key`
  output are committed) and 7 forged by `probe/r56.py forge`, 34 password cases with the
  key, the work and the rounds of each hash in order (read from the SHA-2 input lengths the
  counting wrapper records), which also asserts that no MD5 or RC4 call runs.
- `the_stop_test`, `the_loop_cap`, `hostile_u_and_o_fail_after_the_bounded_work`: item 5's
  stop test and the work bound.
- `the_perms_check`: item 6's `/Perms` check, 27 rows (file, edits, password, the permissions
  and the check; a `/Perms` of 15, 0, 17 and 33 bytes among them); `the_perms_block`: 12
  `/Perms` blocks encrypted with `r6`'s file key, the marker's near misses.
- `aes_dictionary_edits` (103 rows, and the owner password refused on a 47-byte `/O` and `/U`),
  `aes_field_length_boundary` (`MAX_AES_FIELD_BYTES` and one byte more),
  `lookups_are_bounded`, `aes_scheme`, `aes_id_and_order`, `aes_candidates`: item 3's `/V 5`
  terms, items 2 and 4. Each rejected row asserts that no hash or cipher call ran.
- `repeats_read_as_the_rebuilt_dictionary` and `the_entry_bound_counts_a_repeat`: item 3's
  repeated keys and entry bound (ADR 0033 Enforcement 3).
- `a_backend_returning_the_wrong_length_is_an_error` (its revision 5 and 6 cases),
  `nothing_formatted_holds_an_aes_secret`, `secret_extend_and_clear`, and in `src/secret.rs`
  `clear_zeroes_the_used_bytes`.

The ISO 32000-2 text has no worked examples for Algorithms 2 to 7 or 2.A to 13, and #580 found
no published revision 5 or 6 vectors to check against, so the vectors are qpdf's and the Python
implementations'.

`crates/jpdf-crypt/probe/r56.py` is that independent implementation for revisions 5 and 6
(Algorithms 2.A, 2.B and 11 to 13, on hashlib and the `openssl enc` command; written from ISO
32000-2, not from jpdf). It runs by hand, not in CI (it needs `openssl`): `python3 -I r56.py
forge` prints the forged rows of `VECTORS`, and `python3 -I r56.py check` compares the test
file's forged rows with them, then unlocks each case of
`aes_vectors_unlock_with_the_user_and_the_owner_password` read from the test file and exits
non-zero, after every case, when a forged row or a case's who, key or rounds differ from the
test file; for revision 6 it prints the decrypted `/Perms` block, the source of
`the_perms_check`'s `Match`, `Mismatch` and `NoMarker` rows. `probe/r56.txt` holds both
outputs with the tool versions. `python3 -I r56.py probe <empty scratch dir>` writes item 7's
engine table (3,984 rows, a few minutes; it needs qpdf and mutool) to standard output, the
committed `crates/jpdf-crypt/tests/engines/r56_tolerances.tsv`, which
`crates/jpdf-crypt/src/tests/r56_table.rs` reads: `table_has_the_scripts_rows` (the rows, in
the script's order, each cell in its vocabulary), `rows_read_as_the_engines_agree` (every row
but the long tails: 924 rows both engines open, opened by jpdf with qpdf's password kind,
qpdf's key and the row's kinds; the others not unlocked) and four
`*_tails_read_as_the_engines_agree` tests, one per base and key (8 MiB opens; the string
limit and one byte under it stop in the parser).
