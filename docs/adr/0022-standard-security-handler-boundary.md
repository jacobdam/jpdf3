# 0022. The standard security handler has no decided trust boundary, so each of its five issues would improvise one

Status: proposed (design issue #568; queued by the Planner on 2026-11-29, ops/TICK.md §9 step
3, design ahead for M1). A design ADR merges 24 hours after the latest of: its PR marked ready,
its last `ai-review` success, the owner's last `/release`, unless the owner comments `/hold`
(ADR 0011 §7; ops/TICK.md §8 step 5). The owner's `/approve` ends the window early.
Corrected 2026-12-05 (#846): signature verification is M9, as PLAN §8 says; the text said M8.
Amended 2026-12-05 (#861, the owner's ruling on #842, option 1): point 5, an update trailer's
`/Encrypt null` makes the document unencrypted from that revision.
Corrected 2026-12-05 (#579): point 11 no longer reads an `/O` or `/U` longer than 32 bytes
of revisions 2 to 4 by its leading bytes: qpdf 12.4.2 and mutool 1.28.6 both refuse 33 and 48
bytes, so P14 rules that tolerance out, and any other length is `Malformed`
(specs/core/security-handler.md item 7; #881 measures the short `/U` both engines open).
Amended 2026-12-07 (#1042, the owner's ruling on #869, option 1): point 5, only the newest
trailer decides; an update trailer without `/Encrypt`, with exactly one `/Root` reference,
makes the document unencrypted, as one with `/Encrypt null` does, and an older trailer's
`/Encrypt` is never the encryption dictionary, so that tolerance kind is gone.
Amended 2026-12-08 (#976, P22, ADR 0033): point 5 reads the newest trailer's `/Root` and
`/Encrypt` as `Dict::get` reads them, a repeated key's last entry (none when that is null),
as qpdf, mutool and pdfinfo read them: a duplicate `/Root` whose last entry is a reference
now lets the newest trailer decide, and a duplicate `/Encrypt` is read by its last entry,
no longer refused.
Amended 2026-12-06 (ADR 0037, the owner's ruling on #953): no wasm-bindgen. Point 1's JS
`string` reaches the engine as UTF-8 bytes made by `TextEncoder`, which also turns a lone
surrogate into U+FFFD; the rest of point 1 is unchanged.

## The problem class
PLAN.md §8 puts the standard security handler, revisions 2 to 6, in M1, on our own `Hasher` and
`Cipher` backends (ADR 0016). Today a trailer with `/Encrypt` is refused
(`SyntaxError::Unsupported("encrypted documents")`, crates/jpdf-syntax/src/xref.rs, exit 3), and
`crates/jpdf-crypt` is an empty crate. The group, all open:

- **#569** and **#570** (parts of **#455**): our own MD5, SHA-1, SHA-2, RC4 and AES-CBC behind
  the traits in crates/jpdf-traits/src/crypto.rs. #570 asks whether AES must be constant-time
  ("unless the design in #568 says so").
- **#579**: revisions 2 to 4: parse and validate `/Encrypt`, the file key, the user and owner
  password checks. "Follow the design in #568 for passwords, key material and the weak-cipher
  read policy."
- **#580**: revisions 5 and 6: "SASLprep for R6 as #568 decides", the Algorithm 2.B loop bound,
  and "a `/Perms` mismatch handled as #568 says".
- **#581**: decrypting strings and streams: "the objects #568 lists left alone", and "AES
  padding errors and short ciphertexts are typed errors or lenient as #568 decides";
  `jpdf-cli --password`.
- **#558** item 1: `/Encrypt null` is refused today; ADR 0021 (merged in PR #584) reads it as
  absent and, in item 6 of its "Requirements on future callers", leaves "which `/Encrypt` a
  rebuilt document uses" to this design.
- **#566**: the M1 gate's decrypt probe needs a renderer; it proposes how to score decryption
  in M1. It decides what is measured, not how the handler behaves.

Each of the five handler issues points at a decision nobody has made: how a password crosses
from Swift, JS and the CLI, where secrets live and how long, which objects are decrypted, what
happens with weak schemes and malformed ciphertexts, and which error a wrong password gives.
The class: **a trust boundary (secrets in, plaintext out) whose rules are spread over five
Worker PRs, each of which would decide part of it in its own spec.**

## Why point fixes don't converge
No PR has run yet, so there is no ledger. The risk is the one ADR 0017 and ADR 0021 record for
memory and repair: when each PR decides its part, the reviewer of the next PR finds the case the
earlier one didn't decide (an object the decryption rule doesn't name, a second password
encoding, a key copy in an error message, a lenient read nobody listed), and each finding is
fixed in that PR alone. Concretely here:
- the decision "which objects are decrypted" has callers in three crates (jpdf-syntax for
  object streams, #576; jpdf-filters for stream data, #572; jpdf-crypt for strings, #581), so a
  rule written in #581's spec alone leaves #576 to repeat or contradict it;
- the password's encoding is needed by #579 (PDFDocEncoding for revisions 2 to 4), #580
  (SASLprep for 5 and 6) and the bindings (M4), and the journeys already fix part of it
  (specs/journeys/forms-security.md, Passwords);
- "never logged" has no test today: an error variant that carries bytes, or a derived `Debug`
  on a key type, would pass every functional test.

The missing decision is **one boundary**: what enters (a password as text), what is kept (the
file key, in one type, inside the engine), what leaves (plaintext objects and a report of the
scheme), and the one place where the decryption rule is applied.

## Decision
1. **A password is text, prepared in Rust.** Every front end passes the password as Unicode
   text: `&str` (UTF-8) at `jpdf-engine`'s API; Swift `String` and JS `string` through the
   bindings (wasm-bindgen's conversion turns a lone surrogate into U+FFFD, which then simply
   doesn't match); `jpdf-cli --password PW` from its argument, where an argument that isn't
   valid UTF-8 is a typed error, exit 2. No native layer encodes, prepares, truncates or hashes
   it (CONSTITUTION 6). Input longer than 1024 bytes of UTF-8 is a typed error before any work
   (a fixed constant, `MAX_PASSWORD_INPUT_BYTES`, not a `Limits` field: it bounds caller input,
   not the document). This refusal departs from specs/journeys/forms-security.md "Passwords"
   ("a longer password is truncated to 127 bytes") only for input over 1024 bytes, which no
   typed password reaches; the bound keeps SASLprep's work fixed. The engine derives at most
   two candidate byte strings from the text,
   tried in this order, and stops at the first that unlocks:
   - **revisions 2 to 4** (ISO 32000-2 §7.6.4.3.2): (a) the text in PDFDocEncoding when every
     character has a code there; (b) its UTF-8 bytes, when they differ from (a). Each is cut
     to 32 bytes and padded as the algorithm says;
   - **revisions 5 and 6** (§7.6.4.3.3): (a) the text prepared with SASLprep (RFC 4013, the
     stringprep profile of RFC 3454) when preparation succeeds; (b) the UTF-8 bytes of the text
     unprepared, when they differ from (a), for files whose producer skipped the preparation.
     Each is cut to 127 bytes. Until the SASLprep task (task 2) merges, (a) is used only when
     every character is printable ASCII (where SASLprep changes nothing), so #580 doesn't wait
     for it.

   Writing is strict (CONSTITUTION 17; the journeys' Passwords rule): a password being set is
   prepared with SASLprep, and text it prohibits, or longer than 127 bytes once prepared, is a
   typed error, never truncated. With no password from the caller, the open tries the empty
   password.
2. **The password is tried as user password, then as owner password**, each with its
   candidates (point 1), so one open runs at most four candidate checks. The document records
   which one unlocked it (`User` or `Owner`), never the password. An owner unlock later (the
   journeys' "Unlock with password", J-RD-29) runs the owner check alone on the open document
   and changes only that record. The password lives only for the call that takes it: no type
   the engine returns holds it, and the `Document` doesn't store it. So a later operation that
   needs a password in plaintext (M6's full-rewrite upgrade to `/R 6` "with the same passwords",
   specs/journeys/forms-security.md "Encryption writing", which must compute new `/U` and `/O`
   values) takes the passwords as arguments of that call, and the app asks for them again in
   that save flow; neither the engine nor the app keeps them between calls. How the save dialog
   asks is the M6 save flow's product question (Requirements on future callers).
3. **Key material is one type, inside the engine.** The copies of the file key, the
   per-object key, the prepared password and the intermediate hashes of Algorithms 2 and 2.B
   that jpdf-crypt keeps are held in types of `jpdf-crypt` with fixed-size storage (`[u8; N]`
   plus a length, so no reallocation of them leaves a copy behind). The `Hasher` and `Cipher`
   traits return `Vec<u8>` (crates/jpdf-traits/src/crypto.rs), and a backend's hash state
   absorbs the password: jpdf-crypt copies each secret output into its own type at once and
   overwrites the returned `Vec` before dropping it, and the backends' internal state is not
   wiped (not claimed; changing the traits would be its own task, which this ADR doesn't ask
   for). These types have no derived `Debug`, `Display`, `Clone`, `Serialize` or `PartialEq` (a hand
   `Debug` prints the type name only), and no public accessor of the bytes outside
   `jpdf-crypt`. The file key lives in the open `Document` (stream and string data are
   decrypted lazily, and an incremental save in M6 re-encrypts with it) and is dropped with it;
   per-object keys and intermediates live on the stack of one call. No engine, binding or CLI
   API returns key material, and no error variant carries a password, a candidate, a key or a
   decrypted byte (the `/O`, `/U`, `/OE`, `/UE` and `/Perms` values are public file data and
   may be named by length only). On drop these types overwrite their bytes with zeros and pass
   them through `std::hint::black_box`; that is best effort, not a guarantee (safe Rust has no
   volatile write, CONSTITUTION 3, and `zeroize` is a third-party crate that hasn't been
   through admission), and the specs say so. The protection that is claimed is the process
   boundary: the engine runs in the XPC helper on macOS and in a worker on the web (PLAN.md §2),
   and nothing writes secrets to storage or logs.
4. **No constant-time requirement.** Neither the comparison of a computed `/U` or `/O` value
   with the file's, nor AES (#570), needs to be constant-time. Whoever holds the file can test
   passwords offline at any speed, so a timing difference in our comparison tells them nothing
   the file doesn't; cache-timing attacks on table-based AES need code running next to ours on
   the user's machine, which ADR 0016 already puts outside what we claim. The comparison of a
   computed value with a stored one is a plain equality of two fixed-length arrays. This
   doesn't extend to signing: private keys never reach this code (PLAN §6.4).
5. **Which `/Encrypt` and `/ID`.** A document's encryption is read from its view's trailers
   (ADR 0021's chain or scan view), and the newest trailer of the view decides (the owner's
   ruling on #869, option 1). A non-null `/Encrypt` value there is the encryption dictionary;
   each entry is read as `Dict::get` reads it (P22: a repeated key's last entry, none when
   that is null; #976, which removed the refusal of a duplicate key here).
   No `/Encrypt` value there (no key, or a null), when that trailer's `/Root` is a reference,
   makes the document unencrypted, and no older
   trailer's `/Encrypt` is read (#861, the owner's ruling on #842, option 1, for the null;
   #869 for no key). Both are lenient reads: by §7.5.6 an update trailer repeats the previous
   trailer's entries, and by §7.3.7 a null is no entry. The gate is jpdf's; the measured case
   behind it is the newest trailer's `/Root 1 0 R`, where qpdf, mutool and pdfinfo all open
   the file unencrypted whenever that trailer has no `/Encrypt` value, whatever the older
   trailers hold, and CONSTITUTION 17 follows them. Their readings for every shape measured are the
   table crates/jpdf-syntax/tests/engines/encrypt_trailers.tsv (ADR 0025 point 4), which the test
   beside it checks row by row; the table, not this point, is the account of how each engine
   reads the other shapes. Reading the encryption dictionary is not opening the document: with
   `/Root 2 0 R` too, all three engines read the newest trailer's `/Encrypt 9 0 R`, a real
   encryption dictionary, as encryption (`e e e`, also when it follows a null), though none
   opens a file of that table whose `/Root` is that page tree node.
   When its `/Root` is not a reference (as `Dict::get` reads it: a repeated key's last entry,
   P22; since #976 a duplicate `/Root` whose last entry is a reference decides like one
   reference, as the engines read it) the newest trailer decides nothing, and an older
   trailer's `/Encrypt` value is refused (`Unsupported`): there the engines mostly split, and
   where all three open the file the gate refuses it (a direct catalog dictionary as `/Root`,
   because it is not a reference; `/Root null /Root 1 0 R` was the other case until #976); an older trailer's
   value is never read as the encryption dictionary. In a rebuilt
   view (ADR 0021 point 4) the newest trailer is the last in file order, since the scan
   already keeps the newest `/Root` by file order.
   The objects of older revisions are then read as they are written, undecrypted, as those
   engines read them: one that its producer did encrypt reads as ciphertext, never as
   plaintext under a guessed key. The first element of `/ID` comes
   from the trailer `/Encrypt` was taken from if it has one, else from the newest trailer
   with an `/ID`; a missing `/ID` is read as an empty
   string, so a file whose producer used another value fails the password check rather than
   decrypting wrongly. That is a tolerance kind of jpdf-crypt (a missing `/ID`), listed with
   point 9's; an `/Encrypt` taken from an older trailer, once its other kind, is gone (#869). A
   first `/ID` element longer than 1024 bytes is `Malformed` for revisions 2 to 4, which hash it
   (file identifiers are usually 16-byte digests, §14.4; the bound keeps point 11's work fixed); 5
   and 6 don't read it. This answers item 6 of ADR 0021's "Requirements on future callers": a
   rebuilt document uses the same rule over the scan's trailers. The encryption dictionary is a
   direct dictionary in that trailer or an indirect object at a type 1 (uncompressed) entry;
   one in an object stream is `Malformed`, since its stream would need the key it holds
   (§7.5.7 forbids it). Its own values are read undecrypted; a reference among them to an
   object in an object stream is `Malformed`. The encrypted typestate (task 1) resolves only
   these objects, undecrypted, before a handler is attached; the handler records their object
   numbers, a set fixed when it is built, and the point 7 rule exempts them by number when they
   are resolved again.
6. **The scheme is reported, never refused for being weak.** Reading accepts every standard
   handler scheme ISO 32000-2 defines and the journeys list (J-RD-30): `/V` 1, 2 and 4 with `/R`
   2 to 4 (RC4 40 to 128 bits, AESV2), `/V 5` with `/R 5` (deprecated) and `/R 6` (AESV3).
   `/V 3` (unpublished), another `/Filter` than `/Standard` (the public-key handler is M9) and a
   `/R` above 6 are `Unsupported` (exit 3); a value the standard doesn't define for its key, or
   one out of range (`/Length` not a multiple of 8 in 40 to 128 for `/V` 2, a `/V`–`/R` pair
   the standard doesn't pair), is `Malformed` (exit 2). The engine reports the scheme through
   one value, `EncryptionInfo`: revision, cipher and key length, the permissions (point 8),
   `/EncryptMetadata`, which password unlocked it (point 2), and whether the scheme is one we
   never newly create (anything but `/R 6` with AESV3; a file that has one keeps it through an
   incremental save, the journeys' "Encryption writing" rule). The
   apps show it; `jpdf-cli`'s output doesn't change (ops/judge/CONTRACT.md).
7. **One rule decides what is decrypted, applied in one crate.** In an encrypted document:
   - every string inside an indirect object is decrypted with that object's key (§7.6.3,
     Algorithm 1; AESV3 uses the file key) when the object is resolved, and every stream's data
     is decrypted when jpdf-syntax hands it out, before any filter: #572's pipeline starts on
     decrypted bytes. A stream whose own `/Filter` starts with `/Crypt` (§7.4.10) is decrypted
     with the crypt filter its `/Name` chooses instead of `/StmF`, and the pipeline skips that
     leading entry;
   - not decrypted: the trailer and its `/ID`; the encryption dictionary and everything in it;
     the objects inside an object stream (the object stream itself is decrypted as a stream);
     a cross-reference stream, its dictionary and data (§7.5.8.1); a stream with `/Type
     /Metadata` and `/Subtype /XML` when `/EncryptMetadata` is false (every such stream, not
     only the catalog's, so the rule needs no reverse lookup); the `/Contents` string of a
     dictionary whose `/Type` is `/Sig` or `/DocTimeStamp` (§7.6.2 lists the signature
     dictionary's `/Contents` among the unencrypted strings), or of a dictionary its caller
     passes as a signature dictionary: `/Type` is optional for `/Sig`, so the caller that
     reaches one through a signature field's `/V` (none in M1; signature verification is M9)
     passes that origin, as for embedded files below; strings when `/StrF` is
     `/Identity`, streams when `/StmF` is (or the stream's own `/Crypt` entry names
     `/Identity`).
   - Embedded file streams are decrypted with the crypt filter `/EFF` names (§7.6.6), not
     exempted. `/Type /EmbeddedFile` is optional (§7.11.4), so the rule can't recognize such a
     stream by itself: the caller that reads one (none in M1; nothing opens embedded files,
     CONSTITUTION 7) passes "embedded file" as the stream's origin, having reached it through a
     file specification's `/EF`, and with no `/EFF` the stream's `/StmF` applies.
   - The rule is one function of `jpdf-crypt` over (the object's number and generation, where
     it came from, its stream dictionary if any, and for a string the dictionary and key that
     hold it) that returns the crypt filter to use or none.
     jpdf-crypt depends on jpdf-syntax (for `Dict` and `Object`), so jpdf-syntax defines the
     seam, a `Decryptor` trait that jpdf-crypt's handler implements and the engine attaches at
     open (task 1). jpdf-syntax calls it when it resolves an object, when it hands out a
     stream's data and when it reads an object stream's data (#576). No other code decrypts,
     and no other code chooses an exemption.
8. **Permissions** are the 32-bit `/P` value as a typed set (Table 22). For revision 6, the
   `/Perms` check (Algorithm 13): when it decrypts with the `adb` marker and its permissions
   differ from `/P`, the document gets the intersection of the two (the more restrictive grant
   for each bit) and the report says so; when the marker is missing, `/P` alone applies and
   the report says so. An owner unlock grants every permission. The engine applies permissions
   to its own commands; front ends only show them (CONSTITUTION 6). M1 has no command that a
   permission restricts; the requirement is below.
9. **Malformed ciphertext is read leniently, within the input's size.** For AES (§7.6.3): data
   shorter than 16 bytes (no IV) decrypts to an empty string or stream; a length that isn't a
   multiple of 16 after the IV decrypts the whole blocks and drops the tail; invalid PKCS #7
   padding keeps the decrypted bytes unstripped. Each is a tolerance kind of jpdf-crypt in the
   `Recovery` report (ADR 0021's Decision point 6; the kinds are also listed in
   specs/core/security-handler.md), so "decrypted something" is never silent. Decryption
   never makes data longer than its input; its output is charged as a filter stage's output
   is (`Limits::decode_limits`, and `jpdf-mem` once ADR 0017's tasks land, P8).
   RC4 has no malformed form.
10. **Errors.** A password check that fails is `IncorrectPassword` when the caller gave a
    password and `PasswordRequired` when it didn't (the empty password failed); both exit 2
    (ops/judge/CONTRACT.md §1), neither says whether the user or the owner check got closest,
    and their message is the same text for every revision. A malformed `/Encrypt` is
    `Malformed`; an unsupported scheme is `Unsupported` (point 6).
11. **Work bounds.** Every key derivation has a fixed upper bound of work that hostile `/O`,
    `/U`, `/OE`, `/UE`, `/Perms` and `/ID` values can't raise: revisions 2 to 4 run 1 or 50
    MD5 rounds and 1 or 20 RC4 passes (Algorithms 2, 4, 5, 7) over at most 32-byte keys, and
    hash the first `/ID` element (at most 1024 bytes, point 5). Algorithm 2.B's round number is
    the count of rounds done: the loop runs at least 64 rounds and stops once the last byte of
    E is no greater than that count minus 32, so with that byte at most 255 it stops after at
    most 287 rounds. #580's spec checks this reading against the clause and its fixtures (a
    reading off by one derives a different key whenever the stop test lands on it). Each round
    hashes at most 64 × (127 + 64 + 48) = 15 296 bytes, allocated once. The round count follows
    from AES output nobody can steer, so no file reaches the bound: the code has an explicit
    loop cap of 287 as well as the stop test, and unit tests drive the stop predicate on its
    own, without the cap, with an injected last byte of E: 32 stops after 64 rounds and 33
    doesn't; 100 stops after 132 rounds and not 131; 255 stops after 287 and not 286. One open
    runs at
    most four candidate checks (point 2), each at most two derivations. Field lengths are
    checked before any work: `/O` and `/U` of 32 bytes for revisions 2 to 4 and 48 for 5 and 6
    (for 2 to 4 any other length is `Malformed`; for 5 and 6 longer values read by their
    leading bytes, a tolerance kind, and shorter ones `Malformed`),
    `/OE` and `/UE` 32, `/Perms` 16. Each length bound of this ADR has an exact-boundary test in
    its task (at the bound passes, one past fails): the 1024-byte password input, the 127-byte
    prepared password on write, the 1024-byte `/ID` element, and each field length (and one
    byte shorter).

## The invariant
For every input and every password: the engine either returns a typed error or a document
whose every string and stream was decrypted by exactly the point 7 rule with the file key of
the trailer point 5 selects; no password, prepared password, key or intermediate hash appears
in any value the engine returns (errors, `EncryptionInfo`, `Debug` output) or outlives the call
or the `Document` that holds it; and the work of unlocking is bounded by point 11's constants,
whatever the file holds.

## Enforcement
1. **Types.** jpdf-syntax's open returns either a plain document or an encrypted one that
   resolves nothing but the encryption dictionary and the objects its values reference
   (undecrypted, point 5) until a handler from jpdf-crypt is attached (task 1), so no caller
   reads an encrypted document's other strings or streams before the rule applies; the secret
   types of point 3 have no derive or accessor that could leak them; an encrypted document's
   undecrypted strings and stream bytes are reachable only through `pub(crate)` items of
   jpdf-syntax. That the rule function is called only from jpdf-syntax's `Decryptor` seam is
   not something the types enforce (any crate may call a public function): it is reviewer
   vigilance, level 4.
2. **A lint or gate:** none new. A text scan for derived traits on secret types would be
   bypassable (ops/LESSONS.md), and the CI gates are protected. #566 proposes how the M1 gate
   measures decryption.
3. **Measurement.** A leak test, in two steps. In jpdf-crypt (#579, extended by #580): one
   case per error variant of the handler (each malformed field, a bad `/UE` or `/Perms`, an
   AES padding failure, an unsupported scheme, a wrong password) and per secret type, each
   formatted with `Display` and `Debug` and searched for the marker password, each candidate
   and the file key's bytes (computed by the test from the fixture's known key). In
   jpdf-engine (#581, the first PR where the engine opens an encrypted file; task 3 adds
   `EncryptionInfo`): the same search over every `EngineError` the open can return for one
   fixture per variant, right, wrong and owner passwords included. A work test: the 2.B stop
   predicate driven with an injected E (point 11), and the explicit loop cap; no hostile file
   can steer the round count, so no fixture test is claimed for it. The journeys' storage
   search (J-RD-04) checks the apps in M4.
4. **Reviewer vigilance:** P12's "Reviewers check" line for what the types can't express: a new
   exemption written outside the rule function, a call of the rule function from outside the
   seam, a new error variant with bytes in it, a key copied into a `Vec` it doesn't wipe.

## Verification
- Fixtures we create (CONSTITUTION 18) for each revision and crypt filter, checked once against
  `qpdf --decrypt` output (ops/LESSONS.md, test vectors); each exemption of point 7 has a
  fixture where decrypting the exempt object would change it (an object-stream member string,
  an XML metadata stream with `/EncryptMetadata false`, a cross-reference stream), and a near
  miss that is decrypted (a non-XML metadata stream, the same string outside the object stream).
- **What broken implementation still passes:** a decryption done twice where a fixture's
  exempt object is never resolved (each exemption's fixture resolves it); a key that leaks
  through a channel the leak test doesn't format (a panic message: there are none on input,
  CONSTITUTION 5; a log line: the engine has no logger), or through an error variant added
  later without its leak case (reviewer vigilance, P12); a backend's internal hash or cipher
  state, which no test inspects (not claimed, point 3); zeroing that the optimizer removes (not
  claimed, point 3); a candidate order that unlocks with the wrong candidate first (both
  candidates give the same file key when they unlock, so only the work differs).

## Issues in the group
| Issue | Outcome | Why |
|---|---|---|
| #455 | kept | umbrella of #569 and #570; closes after them |
| #569 | kept | the hashes; nothing here changes them |
| #570 | kept | no constant-time AES (point 4); its spec states it |
| #579 | kept | follows points 1 to 6, 8, 10 and 11 for revisions 2 to 4; its spec adds the secret types of point 3 and jpdf-crypt's leak test (Enforcement 3) |
| #580 | kept | follows points 1, 8 and 11; the SASLprep candidate is task 2, after it |
| #581 | kept | applies point 7 and point 9; `--password` per point 1; adds jpdf-engine's leak test (Enforcement 3); depends on task 1 for the typestate |
| #558 | kept | item 1 (`/Encrypt null` read as absent) is ADR 0021's; point 5 agrees with it |
| #566 | kept | decides what the M1 gate measures, not the handler's behavior |

## Tasks
| # | Task (one issue, one PR, ≤ 1500 added lines, at most one new trait family, tool or crate) | Depends on |
|---|---|---|
| 1 | jpdf-syntax: the encrypted-document typestate (an open that finds `/Encrypt` returns a document that resolves nothing but the encryption dictionary and the objects its values reference, undecrypted, until a handler is attached (Enforcement 1); the engine keeps exit 3 until #581) and point 5's `/Encrypt` and `/ID` selection with its location checks, in M1 | #568 |
| 2 | jpdf-crypt: SASLprep (RFC 4013 over RFC 3454, with Unicode 3.2 normalization tables generated from the Unicode data files under Unicode-3.0) and the point 1 candidate for revisions 5 and 6, in M4 (J-RD-30's non-ASCII password) | #568, #580 |
| 3 | jpdf-engine: `EncryptionInfo`, the permission set and the owner unlock (points 2, 6, 8) on `Document`, with the leak test extended to them, in M4 (J-RD-04, J-RD-29) | #568, #581 |

Each task issue carries `Designed in: #568` and `Depends on:` lines (ops/TICK.md §8 step 5).
#579's and #581's own bodies already depend on this design ("Follow the design in #568"), and
task 1 is the typestate #581 attaches its handler to; #581's PR adds `Depends on:` task 1 if
task 1 hasn't merged by then.

## What reviewers check against
P12 in docs/PRINCIPLES.md, added by this ADR:

> **P12. Secrets enter as text, stay in jpdf-crypt's types, and one rule decides what is
> decrypted.** Paths: `crates/jpdf-crypt/`, `crates/jpdf-syntax/`, `crates/jpdf-filters/`,
> `crates/jpdf-engine/`, `tools/jpdf-cli/`, `bindings/`, `specs/core/security-handler.md`.

The full entry is in docs/PRINCIPLES.md.

## Requirements on future callers
- **Every command the engine adds that a permission restricts** (copy and text extraction for
  copying, printing, modifying, annotating, filling, assembling, high-quality print; Table 22)
  checks the document's permission set in jpdf-engine before it runs and returns a typed
  permission error; a binding call returns that error too (the journeys' "disabled control"
  rule). Text extraction for accessibility is always allowed (bit 10, as the journeys write it).
- **The writer (M6)** encrypts an incremental update with the file key it already holds, writes
  new encryption only as `/V 5 /R 6` AESV3 with fresh random salts and file key from the
  engine's random trait, and applies point 7's exemptions when it writes (the journeys'
  "Encryption writing" rule). A full rewrite that upgrades a file to `/R 6` "with the same
  passwords" takes them as arguments of the save call (point 2); the M6 save flow asks the user
  for them again, and that dialog's wording is its product question.
- **The bindings (M4)** take the password as their platform's string type and pass it straight
  to the engine call; they never store it, put it in a crash report, a log, recent files or the
  pasteboard, and keep it no longer than the call (J-RD-04's storage search tests this). They
  show `EncryptionInfo`; they compute nothing from `/P`.
- **The public-key handler (M9)** reuses point 7's rule function and point 3's secret types;
  only the key derivation differs.
- **Any new object source** (a new kind of stream container, a repaired object found by a scan)
  is classified by point 7's function, never by an exemption of its own.

## Consequences
- Easier: #579, #580 and #581 have their passwords, secrets, exemptions, lenient reads, errors
  and bounds decided; #570 knows it needn't be constant-time; item 6 of ADR 0021's
  "Requirements on future callers" is answered; a reviewer can say "this object is decrypted
  against point 7" for a concrete fixture.
- Harder: two candidate encodings double the worst-case unlock work (point 11 bounds it), and a
  password that only the second candidate opens takes twice as long. Zeroing isn't guaranteed,
  so a memory dump of the helper process during or after an open can still hold the key; the
  claim is the process boundary, not the zeroing.
- Not covered: the public-key handler (M9), how the apps prompt (the journeys, M4), and
  whether an XML metadata stream outside the catalog that a producer did encrypt despite
  `/EncryptMetadata false` reads as ciphertext (point 7 reads it undecrypted; a `wide` run,
  #583, shows whether that happens).
