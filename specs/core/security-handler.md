# Standard security handler

Area: syntax (`crates/jpdf-crypt`; the encrypted open, items 8 and 9, in `crates/jpdf-syntax`)
ISO 32000-2 clauses: §7.5.5 (Table 15), §7.5.6, §7.6.2 (Table 20), §7.6.4.2 (Tables 21 and
22), §7.6.4.3.2 (Algorithm 2), §7.6.4.4 (Algorithms 3 to 7), §7.6.5 (Table 25), §14.4, Annex D
(PDFDocEncoding)
Journeys: J-RD-30 (reading every standard scheme), J-RD-04 (no password kept); the open with a
password is #581's
Status: implemented, revisions 2 to 4 (#579, part 1 of 3: #580 adds revisions 5 and 6, #581
decrypts strings and streams and wires the open); the encrypted open (ADR 0022 task 1, #720)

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
2. **Order:** the password length, the dictionary (item 3), the `/ID` length, then the checks
   (items 4 to 6). The first failure in this order is the result, and no hash or cipher call
   runs before all three pass (`the_first_failure_in_order_is_the_result` pins both). The
   dictionary's entry counts are checked before any lookup in it (item 3), so everything
   before the checks is bounded work.
3. **The dictionary** (Tables 20, 21, 25). The encryption dictionary, its `/CF` and the `/CF`
   entry a filter names may have at most `MAX_DICT_ENTRIES` (64) entries, and a filter name
   looked up in `/CF` at most 127 bytes (ISO 32000-2 Annex C's name limit), each checked
   before any lookup in it: past either, `Malformed` (`dictionary_entry_bounds`, at the bound
   and one past it for each, and past it with an entry a lookup would also refuse, so the
   bound's error comes first). The encryption dictionary defines 12 keys and real `/CF`
   dictionaries a few, so no file is expected to reach the bound. Each key, in the order read:

   | Key | Accepted | Otherwise |
   |---|---|---|
   | `/Filter` | the name `/Standard` | missing or not a name: `Malformed`; another name: `Unsupported` |
   | `/V`, `/R` | integers (`/V` defaults to 0) forming one of the pairs (1, 2), (1, 3), (2, 3), (4, 4) | `/R` above 6: `Unsupported`; `/V 3`: `Unsupported`; (5, 5) and (5, 6): `Unsupported` until #580; `/R` missing: `Malformed`; any other pair, `/V 0` included: `Malformed` |
   | `/Length` (`/V 2` only) | an integer, a multiple of 8 from 40 to 128; default 40 | `Malformed` |
   | `/P` | any integer, read by its low 32 bits in two's complement (item 7) | missing or not an integer: `Malformed` |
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
     candidate; for `/R` 3 and 4, 50 more MD5 runs over the first n bytes of each digest, as
     qpdf 12.4.2 and mutool 1.28.6 read step c, item 7; the first n bytes) decrypts `/O` (`/R
     2`: once; `/R` 3 and 4: 20 passes with the key XOR 19 down to 0); the result is checked as
     a padded user password. So an owner check is two derivations (Algorithm 3's key, then
     Algorithm 2's), as ADR 0022 point 11 allows.
6. **Result:** a `StandardHandler` with `scheme()` (a `Scheme`: `/V`, `/R`, the key length,
   `/P` as `u32`, `/EncryptMetadata`, and the `CryptFilter` for strings, streams and embedded
   files: `Identity`, `Rc4` or `AesV2`), `unlocked_by()` (`User` or `Owner`) and the file key,
   which nothing outside jpdf-crypt can read. The password is not kept. `EncryptionInfo` and
   the typed permission set are task 3's; the object keys (Algorithm 1) and decryption #581's.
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
     A `/P` outside the signed 32-bit range is the tolerance kind `PermissionsOutOfRange`, in
     `Scheme::tolerances` (P11; its row is in specs/core/recovery.md).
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
     `/Root`, as `Dict::get` reads it, is not a reference), an older trailer's value is
     `Unsupported("/Encrypt only in an older trailer")` at the newest older trailer with an
     `/Encrypt` value; a null (last) entry there is no entry. For most such `/Root` shapes the
     engines split (qpdf and mutool find no `/Root`, pdfinfo reads the older `/Encrypt`), and a
     refusal needs no engine table (P14). One shape all three open unencrypted is refused by
     the gate itself: a direct catalog dictionary as `/Root` (not a reference), in the table's
     `dict` rows that read `u u u` (`/Root null /Root 1 0 R` was the other until #976, which
     reads it as its last entry, a reference, as the engines do). An older trailer's `/Encrypt`
     is never the encryption dictionary (#869). In the committed `/Encrypt` engine table, 500
     of 2899 rows are this refusal (308 before #976; of the 612 rows refused then as a
     duplicate key, 192 are now this refusal, 182 select object 9 and 238 are plain).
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
| `SyntaxError::Unsupported("/Encrypt only in an older trailer")` | item 8: the newest trailer decides nothing (no `/Encrypt` value, its `/Root` not a reference as `Dict::get` reads it) and an older trailer has a value (#869) | 3 |
| `SyntaxError::Unsupported("encrypted document without a first /ID string")` | item 8: the `/Encrypt` trailer has no first `/ID` string (#948) | 3 |
| `SyntaxError::Malformed("/Encrypt is not a dictionary")` | item 8: the selected value is not a dictionary, a stream, or a reference to neither | 2 |
| `SyntaxError::LimitExceeded("retained bytes")` | item 8: the dictionary, `/ID` and exempt set pass `max_retained_bytes_per_document` | 2 |
| `SyntaxError::Unsupported` (`LOCKED`) | item 8: a resolve of a non-exempt object before `attach` (a caller's error, not the file's) | 3 |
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
The encrypted open (item 8) reads the chain under the limits `parse` reads it under. For an
indirect dictionary it adds one resolve and one token (a direct one was parsed with the
trailer, so it adds neither): the dictionary's object counts against `max_objects_per_document`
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
- The first `/ID` element: 1024 bytes are hashed, 1025 are `Malformed` with no hash run
  (`id_boundary`).
- `/O` and `/U`: 32 bytes pass, 31 and 33 are `Malformed`; `/Length`: 40 and 128 pass, 32,
  41, 127 and 136 fail (`dictionary_edits`).
- Work per call: at most two candidates; a user check is 52 MD5 runs (51 for Algorithm 2, one
  for Algorithm 5) and 20 RC4 passes for revisions 3 and 4 (MD5 over at most 32 + 32 + 4 + 1024
  + 4 bytes), 1 and 1 for revision 2; an owner check is 51 MD5 runs and 20 RC4 passes (1 and 1)
  followed by a user check. So a failed revision 3 or 4 unlock with two candidates is 310 MD5
  runs and 120 RC4 passes, whatever the key length, pinned by
  `a_wrong_or_missing_password_fails_after_the_bounded_work`; each RC4 call is given a fixed
  `DecodeLimits` with an output cap of 32 bytes (its inputs are at most 32 bytes), not one
  derived from `Limits::decode_limits`: the decryption of document data (#581) takes the
  derived, charged one (P2, P8).
- Memory: fixed-size secrets (`Secret<N>`, at most 32 bytes) and two candidate slots held
  inline, so jpdf-crypt makes no heap allocation of its own; the backends' returned `Vec`s
  (at most 32 bytes each) are theirs to allocate (P8).
- Dictionary lookups: at most 24 `Dict::get` calls, each over at most 64 entries (item 3's
  bound, checked first), comparing names of at most 127 bytes against them, with no
  allocation (`dictionary_entry_bounds`).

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
    (`saturating_sub`, below 32). Nothing else.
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
or 32 bytes; no budget is set, and nothing measures it.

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
- `dictionary_edits` (73 rows), `permissions_are_the_low_32_bits` and
  `version_4_crypt_filters`: item 3's table.
- `a_backend_returning_the_wrong_length_is_an_error`, `password_candidates`,
  `pdfdoc_specials`, `nothing_formatted_holds_a_secret`, `secret_storage`.

The ISO 32000-2 text has no worked examples for Algorithms 2 to 7, so the vectors are qpdf's
and the Python implementation's.
