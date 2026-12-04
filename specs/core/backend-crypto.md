# Crypto backend (our own): hashes

Area: core (`crates/jpdf-backends`)
ISO 32000-2 clauses: §7.6.4.3 (MD5 in key derivation, revisions 2–4), §7.6.4.3.4
(Algorithm 2.B, SHA-256/384/512, revision 6), §12.8 (SHA-1 and SHA-2 in signatures);
RFC 1321 (MD5); FIPS 180-4 (SHA-1, SHA-256, SHA-384, SHA-512)
Journeys: none directly (every journey that opens an encrypted file or verifies a signature
goes through it once the security handler and signatures use it)
Status: implemented, hashes (#569); the cipher is #570, which extends this spec

## Behavior
1. **`jpdf_backends::OwnCrypto`** implements `jpdf_traits::Hasher`
   (crates/jpdf-traits/src/crypto.rs; specs/core/backend-traits.md) for every
   `HashAlgorithm`: MD5, SHA-1, SHA-256, SHA-384 and SHA-512. It is our own code, written
   from RFC 1321 and FIPS 180-4 with no third-party crate, because no RustCrypto version passes
   admission (ADR 0016 decision 2, #455). It is behind the Cargo feature `own-crypto` (PLAN §3:
   one feature per adapter), which is in `jpdf-backends`' default features so the workspace test
   run builds and tests it. Part 2 (#570) adds `jpdf_traits::Cipher` to the same struct and
   feature. The struct holds no state; each `start` returns a new state. Nothing calls it yet
   outside its tests: the security handler is later work.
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

## Persistence
Not applicable (no state across calls).

## Undo
Not applicable.

## Errors
`start` (and so `digest`) fails only with `Err(LimitExceeded("memory"))`, when `jpdf-mem`
refuses the state's box (ADR 0017 §2). `update` and `finish` can't fail (the trait's
signatures). Callers map `BackendError` into their own errors (P2).

## Limits
- **No `DecodeLimits` field applies:** the trait takes none, since the digest is fixed-size
  and the work is linear in the input the caller already holds. Bounding how much a caller
  hashes is the caller's job (Algorithm 2.B's rounds, a signature's byte range).
- **Memory:** each state is one fixed-size value (a block buffer of 64 or 128 bytes, the
  chaining value and two counters: 112 bytes for MD5 and SHA-1, 128 for SHA-256, 224 for
  SHA-384 and SHA-512 on 64-bit macOS, aarch64 and x86_64), boxed through `jpdf_mem::try_box`,
  which charges exactly that. Exact-boundary test: with the state's size left under the soft
  cap `start` succeeds, with one byte less it is `LimitExceeded("memory")`
  (crates/jpdf-backends/tests/crypto_memory.rs). Hashing allocates nothing else until
  `finish`, whose result is a `Vec` of exactly the digest length (16 to 64 bytes, a constant
  per algorithm, not a runtime value: P8's `jpdf-mem` rule covers runtime-sized allocations).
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
  destructured, the one table lookup (MD5's message word) uses `get`, and every modular sum
  is a `wrapping_*` operation, as the algorithms define it. The conformance suite catches and
  reports a panic.
- **Side channels:** none claimed for the hashes. The cipher's statement (no side-channel
  resistance, and ADR 0016's reason) is #570's.
- **Self-check:**
  - Arithmetic on input- or caller-derived values: the byte count (`wrapping_add`, modulo
    2^128 by design), the buffer position (`saturating_add`, bounded by the block size), and
    the algorithms' own modular additions (`wrapping_add`). No product of input values.
  - What broken implementation still passes? The suite's and these tests' known answers cover
    each algorithm's empty input, one block, the padding boundaries (55/56, 63/64, 111/112,
    127/128 bytes and every length from 0 to 300), multi-block input, uneven and empty updates,
    and a million bytes, so a wrong constant, rotation, word order, byte order, schedule or
    padding position fails. Not seen by any test: a hash that is slow (no timing test).
  - Filters, gates, parsers: none added.
- **Supply chain:** nothing added; the feature has no dependency.

## Accessibility
Not applicable.

## Platforms
The same on every target (no platform code, no SIMD).

## Performance
No budget of its own yet. The security handler's Algorithm 2.B (at least 64 rounds of
SHA-256/384/512 over short inputs) and signature digests will be measured by the bench
(specs/tooling/bench.md) once they use it. A million bytes through all five algorithms take
under 0.4 s in the unoptimized test build.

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
- Fuzz: the target covering the hasher and the cipher is #570's.
