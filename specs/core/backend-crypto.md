# Crypto backend (our own): hashes and ciphers

Area: core (`crates/jpdf-backends`)
ISO 32000-2 clauses: §7.6.4.3 (MD5 in key derivation, revisions 2–4), §7.6.4.3.4
(Algorithm 2.B, SHA-256/384/512, revision 6), §12.8 (SHA-1 and SHA-2 in signatures), §7.6.3
(RC4 and AES-CBC with PKCS #7 padding, Algorithm 1 and 1.A);
RFC 1321 (MD5); FIPS 180-4 (SHA-1, SHA-256, SHA-384, SHA-512); FIPS 197 (AES); NIST SP 800-38A
§6.2 (CBC)
Journeys: none directly (every journey that opens an encrypted file or verifies a signature
goes through it once the security handler and signatures use it)
Status: implemented, hashes (#569) and ciphers (#570)

## Behavior
1. **`jpdf_backends::OwnCrypto`** implements `jpdf_traits::Hasher`
   (crates/jpdf-traits/src/crypto.rs; specs/core/backend-traits.md) for every
   `HashAlgorithm`: MD5, SHA-1, SHA-256, SHA-384 and SHA-512. It is our own code, written
   from RFC 1321 and FIPS 180-4 with no third-party crate, because no RustCrypto version passes
   admission (ADR 0016 decision 2, #455). It is behind the Cargo feature `own-crypto` (PLAN §3:
   one feature per adapter), which is in `jpdf-backends`' default features so the workspace test
   run builds and tests it. It also implements `jpdf_traits::Cipher` (#570): RC4 and AES-128/256 in
   CBC mode, written from ISO 32000-2 §7.6.3, FIPS 197 and SP 800-38A (items 4 to 6). The struct holds no state; each `start` returns a new state, and each cipher call
   builds its own key schedule. Outside its tests and the fuzz target, only the tests of the
   security handler call it (specs/core/security-handler.md): jpdf-crypt takes the traits, and
   no engine code passes it a backend before #581.
2. **One framing for all five** (`Framed` in crates/jpdf-backends/src/crypto.rs): input is
   buffered into blocks (64 bytes for MD5, SHA-1 and SHA-256; 128 for SHA-384/512); whole
   blocks are compressed straight from the input when the buffer is empty. `update` adds the
   input's length to a byte count kept modulo 2^128. `finish` appends the byte `0x80`, zeros
   until the length field's bytes are left in the block (into a further block when fewer are
   left), then the length in bits (RFC 1321 §3.1–3.2, FIPS 180-4 §5.1):

   | Algorithm | Block | Length field | Digest |
   |---|---|---|---|
   | MD5 | 64 | 64 bits, little-endian, the bit count modulo 2^64 | `A B C D`, little-endian words, 16 bytes |
   | SHA-1 | 64 | 64 bits, big-endian, modulo 2^64 | `H0`–`H4`, big-endian words, 20 bytes |
   | SHA-256 | 64 | 64 bits, big-endian, modulo 2^64 | `H0`–`H7`, big-endian 32-bit words, 32 bytes |
   | SHA-384 | 128 | 128 bits, big-endian | SHA-512's computation from its own `H(0)`, the first 48 bytes |
   | SHA-512 | 128 | 128 bits, big-endian | `H0`–`H7`, big-endian 64-bit words, 64 bytes |

   FIPS 180-4 defines SHA-1 and SHA-256 for messages shorter than 2^64 bits only; a longer
   stream keeps the low 64 bits of its length, as MD5 does. No caller can feed that much
   (2 EiB); the encoding is tested directly (Tests).
3. **Compression functions:** MD5 as RFC 1321 §3.4 (64 steps, four rounds with F, G, H, I);
   SHA-1 as FIPS 180-4 §6.1.2 (80 steps); SHA-256 as §6.2.2 (64 steps); SHA-512 and SHA-384 as
   §6.4.2 and §6.5 (80 steps). The message schedule is a window of the next 16 words, which
   each step shifts by one. The constants are the documents' tables: MD5's `T[i]` checked
   against `floor(2^32 × |sin(i)|)` and the SHA-2 initial values and `K` against their
   definitions (fractional parts of square and cube roots of the first primes) with CPython
   when written. A wrong constant changes every digest, so the known answers below pin each
   one.
4. **RC4** (`rc4`, crates/jpdf-backends/src/crypto/rc4.rs): a key of 1 to 256 bytes (the
   trait's range; PDF uses 5 to 16), else `InvalidArgument("RC4 key length")`. The key
   schedule starts `S` as the identity and, for `i` = 0 to 255, adds `S[i]` and
   `key[i mod keylength]` to `j` and swaps `S[i]` and `S[j]`; each output byte is the input
   byte XOR `S[S[i] + S[j]]` after `i` steps by one, `j` adds `S[i]` and the two swap (all
   indices modulo 256). The output is as long as the input; encryption and decryption are the
   same call.
5. **AES** (crates/jpdf-backends/src/crypto/aes.rs): a 16-byte key is AES-128 (`Nk` = 4, 10
   rounds), a 32-byte key AES-256 (`Nk` = 8, 14 rounds); any other length, 24 bytes (AES-192,
   which PDF doesn't use) included, is `InvalidArgument("AES key length")`. The key expansion
   is FIPS 197 §5.2 (`RotWord`, `SubWord`, `Rcon` doubling in GF(2^8), and the extra `SubWord`
   at `i mod 8 = 4` for 32-byte keys), the cipher §5.1 (`SubBytes`, `ShiftRows`,
   `MixColumns`, `AddRoundKey`, no `MixColumns` in the last round) and the inverse cipher §5.3
   (`InvShiftRows`, `InvSubBytes`, `AddRoundKey`, `InvMixColumns`). The S-box and its inverse
   are computed once per process (a `LazyLock`) from §5.1.1's definition (the inverse in
   GF(2^8) as `x^254`, then the affine map with `0x63`), not typed in; multiplication in
   GF(2^8) is shift-and-add with `xtime` (§4.2.1).
6. **CBC and padding** (`aes_cbc`, crates/jpdf-backends/src/crypto/cipher.rs): SP 800-38A §6.2,
   in place on the output buffer, the IV as `C_0`. The checks, in this order:
   1. the key length (item 5);
   2. the data length: encryption with `Padding::None` of data that isn't whole blocks is
      `InvalidArgument("AES data length is not a multiple of 16")`; decryption of data that
      isn't whole blocks is `Malformed("AES ciphertext length is not a multiple of 16")`, and
      of empty data with `Padding::Pkcs7` `Malformed("AES ciphertext is empty")` (empty data
      without padding decrypts or encrypts to empty output);
   3. the output cap (Limits).

   Encryption with `Padding::Pkcs7` appends `n` bytes of value `n`, `n = 16 - len mod 16`
   (1 to 16: whole-block data gets a whole block, ISO 32000-2 §7.6.3's PKCS #5 padding).
   Decryption with `Padding::Pkcs7` reads the last byte `n` and accepts only `1 ≤ n ≤ 16` with
   each of the last `n` bytes equal to `n`, else `Malformed("AES padding")`; the result is the
   plaintext without those bytes. ISO 32000-2 §7.6.3 also has a 16-byte IV at the start of each
   encrypted string or stream; splitting it off is the caller's (the security handler's decryption, #581),
   not this trait's: `aes_cbc` takes the IV as its own argument. Being lenient with broken
   padding is also the caller's (the trait's `Padding::None`).

## Persistence
Not applicable (no state across calls).

## Undo
Not applicable.

## Errors
`start` (and so `digest`) fails only with `Err(LimitExceeded("memory"))`, when `jpdf-mem`
refuses the digest's buffer or the state's box (ADR 0017 §2). `update` and `finish` can't fail (the trait's
signatures). The cipher's errors are items 4 to 6's: `InvalidArgument` for a key length (and
unpadded encryption of a partial block), `Malformed` for a ciphertext's length or padding,
`LimitExceeded("output")` over the cap and `LimitExceeded("memory")` when `jpdf-mem` refuses
the output buffer. No error carries key or data bytes (ADR 0022 point 3). Callers map
`BackendError` into their own errors (P2).

## Limits
- **Cipher output cap** (`DecodeLimits::max_output_bytes`, the only field the cipher reads):
  checked before anything is allocated, against the output's final length: RC4's data length,
  encryption's data length plus the padding (or the data length unpadded), decryption's
  ciphertext length (an upper bound of the plaintext, as the trait says). Over the cap is
  `LimitExceeded("output")`. Exact-boundary tests, at the cap and one below, for each of the
  five shapes (RC4, encryption with and without padding, decryption with and without padding),
  with the returned buffer's capacity within the cap (`the_output_limit_is_exact`), and the
  conformance suite's own boundary probes. The cap comes before the memory charge (with both
  one byte short the error is `output`, and over the cap with room to spare the call never
  reads the memory gauge, so nothing was admitted: crates/jpdf-backends/tests/cipher_memory.rs) and
  before the padding check (whole blocks with invalid padding over the cap are `output`, at
  the cap `Malformed`, `errors_come_in_the_specified_order`).
- **Cipher memory:** each call allocates one buffer, its output at its final length, through
  `jpdf_mem::try_filled`, which charges exactly that many bytes; the decrypted buffer is
  truncated in place (its capacity stays the ciphertext's length). The RC4 state (258 bytes) and
  the AES key schedule (240 bytes of round keys) are on the stack; the S-boxes are two
  256-byte statics. Exact-boundary test: with the output's length left under the soft cap the
  call succeeds, with one byte less it is `LimitExceeded("memory")`, for all five shapes
  (crates/jpdf-backends/tests/cipher_memory.rs).
- **Cipher loops:** RC4's key schedule is 256 steps and its stream one step per byte; AES's key
  expansion at most 60 words, each block 10 or 14 rounds, one pass over the blocks; the padding
  check reads at most 16 bytes. No loop depends on anything but the data's length.
- **Hashes: no `DecodeLimits` field applies:** the trait takes none, since the digest is fixed-size
  and the work is linear in the input the caller already holds. Bounding how much a caller
  hashes is the caller's job (Algorithm 2.B's rounds, a signature's byte range).
- **Memory:** `start` makes two allocations, both through `jpdf-mem`: the digest's buffer,
  exactly the digest length (16 to 64 bytes, `jpdf_mem::try_filled`), then the state, one
  fixed-size value (a block buffer of 64 or 128 bytes, the chaining value, two counters and
  the digest buffer's `Vec`: 128 bytes for MD5, 144 for SHA-1 and SHA-256, 240 for SHA-384 and
  SHA-512 on 64-bit macOS, aarch64 and x86_64), boxed through `jpdf_mem::try_box`, which charges
  exactly that. Exact-boundary tests (crates/jpdf-backends/tests/crypto_memory.rs, whose fake
  gauge sets the room left for each charge): with the state's size left `start` succeeds, with
  one byte less it is `LimitExceeded("memory")`; and with exactly the digest length left for the
  first charge (the state's size for the second) it succeeds, with one byte less it fails, so the
  buffer is charged first and at its length. Hashing allocates
  nothing else: `finish` fills the digest buffer and returns it (#515: it was a `to_vec` of the
  chaining value, which the gate denies).
- **Loops:** `update` compresses each whole block of its input once, in one pass;
  `finish` compresses at most 2 more blocks: the padding is the `0x80` byte, a run of zeros
  computed from the buffer position (shorter than one block) and the length field, so the
  padding has no loop of its own. No loop depends on anything but the input's length.
- **Counters:** the byte count wraps modulo 2^128 (`wrapping_add`); the bit count is that times
  8 modulo 2^128 (`wrapping_shl(3)`), of which each encoding keeps its bits. Exact-boundary
  tests, one byte below, at and above each: 2^32 bytes, the 2^64-bit wrap of the 64-bit fields
  and the 2^128-bit wrap of the 128-bit one, through `update` and the padding
  (`the_byte_count_reaches_the_length_field_at_every_boundary`, in all three encodings) and
  through the encoding alone
  (`the_length_field_keeps_the_bits_each_encoding_has_room_for`).

## Security
- **Panics:** no indexing, `unwrap` or unchecked arithmetic in the non-test code (the
  workspace lints deny them): blocks and words are read with `as_chunks`, arrays are
  destructured, every table lookup uses `get` (MD5's message word, the AES S-box and its
  inverse, the key expansion's words, the row shifts, and the RC4 permutation), and every modular sum
  is a `wrapping_*` operation, as the algorithms define it. The conformance suite catches and
  reports a panic.
- **Side channels: none claimed.** The hashes and RC4 index tables with secret-derived
  values, and AES is table-based (S-box lookups indexed by key and data bytes) and so not
  constant-time; the padding check returns as soon as a byte differs. This is accepted, not
  overlooked (ADR 0016, Consequences; ADR 0022 point 4): the cipher works on a key derived from
  the document password on the user's own machine, whoever holds the file can test passwords
  offline at any speed, and a cache-timing attack needs code running next to ours, which ADR
  0016 puts outside what we claim. Private-key operations never reach this code (PLAN §6.4).
- **Key material:** the RC4 state and the AES key schedule have no `Debug` or `Clone`, and
  neither have the hash states (the `Framed` buffer and the chaining values), which absorb the
  password and the file key during key derivation (#776, AC.7). The cipher states live on the
  stack of one call, a hash state in its box until `finish`, and none is wiped afterwards
  (not claimed, ADR 0022 point 3); the
  output `Vec` is the caller's to overwrite.
- **Self-check:**
  - Arithmetic on input- or caller-derived values: the byte count (`wrapping_add`, modulo
    2^128 by design), the buffer position (`saturating_add`, bounded by the block size), and
    the algorithms' own modular additions (`wrapping_add`). No product of input values.
  - What broken implementation still passes? The suite's and these tests' known answers cover
    each algorithm's empty input, one block, the padding boundaries (55/56, 63/64, 111/112,
    127/128 bytes and every length from 0 to 300), multi-block input, uneven and empty updates,
    and a million bytes, so a wrong constant, rotation, word order, byte order, schedule or
    padding position fails. Not seen by any test: a hash that is slow (no timing test). The 11
    `cargo mutants` survivors in the round functions are equivalent mutants (checked for
    #776): in MD5's F and G, and in SHA-1's and SHA-2's Ch, the two terms of the select share
    no set bit, so `|` and `^` agree; in Maj, `x ^ y ^ z` (x = b & c, y = b & d, z = c & d,
    and the same for SHA-2's a, b and c) with either `^` replaced by `|` reads, by Rust's
    precedence (`^` binds tighter than `|`), as `x | (y ^ z)` or `(x ^ y) | z`, which equal
    the majority bit for every b, c and d.
  - Arithmetic in the cipher: the padded length (`checked_add`, an overflow is
    `LimitExceeded("output")`), `len mod 16` (a constant divisor), RC4's and the key
    schedule's indices (`wrapping_add` on `u8`, modulo 256 by definition) and the key
    expansion's word index (`saturating_*`, bounded by 60). No product of input values.
  - What broken cipher still passes? The suite's RC4 vectors (RFC 6229 up to offset 4080) and
    SP 800-38A's CBC vectors, FIPS 197 Appendix C and the key-expansion words of Appendix A,
    and every length 0 to 64 (AES) and 0 to 300 (RC4) against LibreSSL, so a wrong round
    count, S-box entry, row shift, column mix, key-expansion step or chaining fails; RC4's key
    schedule is checked against LibreSSL at every key length from 1 to 32 bytes and at 255 and
    256, so a schedule that goes wrong at one PDF key length (5 to 16 bytes) fails; the
    padding is pinned by the suite's explicit-padding answers and its bad-padding probes (also
    after a full first block), and by `the_padding_check_accepts_exactly_pkcs7` (every tail
    value 0 to 17, a wrong byte at each padding position). Not seen: timing (none claimed), an
    AES key schedule that differs only for key lengths no test uses (none: the trait allows 16
    and 32 only, both tested), and an RC4 schedule wrong only for a key length of 33 to 254
    bytes (outside PDF's range; no deterministic test runs such a key: the round trips use 1, 5,
    16 and 256 bytes, and only the fuzz target, whose header can select any length from 1 to
    256, round-trips them).
  - Filters, gates, parsers: the padding check (above: each byte of it has a should-reject
    case and the valid paddings 1 to 16 a should-accept case) and the fuzz template's header
    reader (tools/jpdf-testgen/src/crypto.rs, tested field by field, short input, exact
    header and one byte past it).
- **Supply chain:** nothing added; the feature has no dependency.

## Accessibility
Not applicable.

## Platforms
The same on every target (no platform code, no SIMD, no AES instructions).

## Performance
No budget of its own yet. The security handler's Algorithm 2.B (at least 64 rounds of
SHA-256/384/512 over short inputs) and signature digests will be measured by the bench
(specs/tooling/bench.md) once they use it. A million bytes through all five algorithms take
under 0.4 s in the unoptimized test build. The cipher is byte-wise (no T-tables) and not timed
yet; the bench measures it once the security handler decrypts streams with it.

## Tests
- `crates/jpdf-backends/src/crypto/tests.rs`:
  - `passes_the_hasher_conformance_suite`: `jpdf_traits::conformance::crypto::run_hasher`
    (published and CPython-computed vectors for each algorithm at the padding boundaries,
    1000 bytes in several update sizes, SHA-256 of a million `a`);
  - `md5_matches_the_rfc_1321_test_suite`: RFC 1321 Appendix A.5, all seven;
  - `a_million_a_matches_for_every_algorithm`: in 997-byte updates; the SHA digests are FIPS
    180's examples, MD5's was computed with CPython `hashlib`;
  - `every_length_up_to_300_matches_an_independent_implementation`: per algorithm, the digest
    of the concatenated digests of 0 to 300 pattern bytes, pinned from CPython `hashlib`
    (LibreSSL 2.8.3), so every padding position of both block sizes is checked against an
    independent implementation;
  - `every_split_gives_the_one_shot_digest`: every two-part split of 300 bytes (with an empty
    update between), and three-part splits around whole blocks;
  - `interleaved_states_do_not_share_anything` (one state per algorithm) and
    `two_states_of_one_algorithm_are_independent` (two live states per algorithm, different
    messages, interleaved updates, the first state primed before the second starts or both
    started empty);
  - `the_length_field_keeps_the_bits_each_encoding_has_room_for`: one byte below, at and above
    2^32 bytes and 2^61 bytes (the 2^64-bit wrap) in all three encodings and 2^125 bytes (the
    2^128-bit wrap), and the count `u128::MAX`;
  - `the_byte_count_reaches_the_length_field_at_every_boundary`: `Framed` with a recording
    compression function in each encoding (`Le64`, `Be64`, `Be128`), its buffer holding the
    `count mod B` bytes a real stream leaves and its count seeded two bytes below 2^32, 2^61
    and (128-bit field) 2^125 bytes, then fed 1 to 3 more bytes one `update` at a time; the
    count it then holds and the length field it writes are both checked, also across the
    count's own wrap past `u128::MAX` (`Le64` and `Be128`), and for one and two whole blocks
    given in one update from an empty buffer (the copy-free path) ending exactly at 2^32,
    2^61 and 2^125 bytes;
  - `each_state_is_one_small_fixed_size_value`: the five states' sizes;
  - `a_refused_charge_is_a_memory_limit`.
- `crates/jpdf-backends/tests/crypto_memory.rs`, `start_is_refused_one_byte_below_the_state_size`:
  a fake global gauge leaves exactly each state's size under the soft cap (`start` succeeds,
  the value the returned box points to has that size, and it hashes), then one byte less (`start`
  and `digest` fail with `LimitExceeded("memory")`).
- Mutation (`cargo mutants -p jpdf-backends` on `crates/jpdf-backends/src/crypto*`, #569):
  every viable mutant is caught except 11 equivalent ones, each swapping `|` and `^`: in MD5's
  F and G and in SHA-1's and SHA-2's Ch the two terms are never both set, and in Maj either
  `^` turned into `|` still computes the majority (with Rust's precedence, `x | (y ^ z)` and
  `(x ^ y) | z`).
- `crates/jpdf-backends/src/crypto/cipher_tests.rs`:
  - `passes_the_cipher_conformance_suite`: `jpdf_traits::conformance::crypto::run_cipher`
    (RFC 6229, SP 800-38A F.2.1/F.2.2/F.2.5/F.2.6, PKCS #7 round trips 0 to 33 bytes and
    explicit-padding answers, bad paddings, IV use, lengths, key lengths, output caps);
  - `aes_matches_the_fips_197_examples`: Appendix C.1 and C.3, both directions;
  - `the_key_expansion_matches_fips_197_appendix_a`: A.1's words 0–7 and 40–43, A.3's words
    8–9, 12, 51–54 and 59, and no schedule for 0, 15, 17, 24, 31 or 33 bytes;
  - `the_sboxes_are_fips_197s`: six S-box entries of FIPS 197 Figure 7, the inverse box for
    all 256 bytes, and §4.2's two products;
  - `every_length_matches_an_independent_implementation`: PKCS #7 encryption of 0 to 64 bytes
    with AES-128 and AES-256 and RC4 of 0 to 300 bytes with a 5- and a 16-byte key, the SHA-256
    of the concatenated outputs computed once with LibreSSL 3.3.6's `openssl enc` (`-rc4-40`
    and `-rc4`, since `openssl enc -rc4` pads shorter keys to 16 bytes), and each decryption
    back;
  - `every_rc4_key_length_matches_an_independent_implementation`: RC4 with keys of 1 to 32,
    255 and 256 bytes on 64 bytes, the SHA-256 of the outputs computed once with Ruby's
    OpenSSL binding on LibreSSL 3.3.6 (`key_len` set per key);
  - `rc4_key_length_boundaries` (1 and 256 bytes pass, 0 and 257 fail, the 256th key byte
    counts), `the_output_limit_is_exact`, `errors_come_in_the_specified_order` (item 6's
    order, with a zero cap so a check run late would show), `the_padding_check_accepts_exactly_pkcs7`,
    `cbc_chains_each_block_to_the_previous` (a flipped ciphertext bit garbles its own block and
    flips the same bit in the next).
- `crates/jpdf-backends/tests/cipher_memory.rs`, `each_call_is_refused_one_byte_below_its_output`
  (Limits, Cipher memory).
- Fuzz: `backend_crypto` (specs/tooling/fuzz.md) covers the hasher and the cipher through the
  `jpdf_testgen::crypto_from_fuzz_bytes` template; 60 s locally reached 811 edges in 74 085
  runs with no crash.
