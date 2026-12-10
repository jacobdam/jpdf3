use super::*;
use jpdf_traits::HashAlgorithm::{Md5, Sha1, Sha256, Sha384, Sha512};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest(algorithm: HashAlgorithm, data: &[u8]) -> String {
    hex(&OwnCrypto.digest(algorithm, data).unwrap())
}

/// `n` bytes where byte `i` is `i % 251` (the conformance suite's pattern).
fn pattern(n: usize) -> Vec<u8> {
    (0..n).map(|i| u8::try_from(i % 251).unwrap()).collect()
}

#[test]
fn passes_the_hasher_conformance_suite() {
    let report = jpdf_traits::conformance::crypto::run_hasher(&OwnCrypto);
    assert!(report.passed(), "{report}");
}

/// RFC 1321 Appendix A.5, the whole test suite.
#[test]
fn md5_matches_the_rfc_1321_test_suite() {
    let digits = "1234567890".repeat(8);
    let cases: [(&[u8], &str); 7] = [
        (b"", "d41d8cd98f00b204e9800998ecf8427e"),
        (b"a", "0cc175b9c0f1b6a831c399e269772661"),
        (b"abc", "900150983cd24fb0d6963f7d28e17f72"),
        (b"message digest", "f96b697d7cb7938d525a2f31aaf161d0"),
        (
            b"abcdefghijklmnopqrstuvwxyz",
            "c3fcd3d76192e4007dfb496cca67e13b",
        ),
        (
            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789",
            "d174ab98d277d9f5a5611c2c9f419d9f",
        ),
        (digits.as_bytes(), "57edf4a22be3c955ac49da2e2107b67a"),
    ];
    for (message, want) in cases {
        assert_eq!(digest(Md5, message), want, "{message:?}");
    }
}

/// A million `a`, fed in 997-byte updates so the buffer carries a partial block across every
/// call. The SHA digests are the published FIPS 180 examples; MD5's was computed with CPython
/// `hashlib` (LibreSSL 2.8.3), as were all five, which agreed.
#[test]
fn a_million_a_matches_for_every_algorithm() {
    let cases = [
        (Md5, "7707d6ae4e027c70eea2a935c2296f21"),
        (Sha1, "34aa973cd4c4daa4f61eeb2bdbad27316534016f"),
        (
            Sha256,
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0",
        ),
        (
            Sha384,
            "9d0e1809716474cb086e834e310a4a1ced149e9c00f248527972cec5704c2a5b\
             07b8b3dc38ecc4ebae97ddd87f3d8985",
        ),
        (
            Sha512,
            "e718483d0ce769644e2e42c7bc15b4638e1f98b13b2044285632a803afa973eb\
             de0ff244877ea60a4cb0432ce577c31beb009c5c2c49aa2e4eadb217ad8cc09b",
        ),
    ];
    let million = vec![b'a'; 1_000_000];
    for (algorithm, want) in cases {
        let mut state = OwnCrypto.start(algorithm).unwrap();
        for part in million.chunks(997) {
            state.update(part);
        }
        assert_eq!(hex(&state.finish()), want, "{algorithm:?}");
    }
}

/// Every length from 0 to 300 bytes: each padding case of both block sizes (the `1` bit and
/// the length in the same block or the next, the length field ending the block exactly) and
/// up to four blocks. The pin is the algorithm's digest of the concatenated digests of
/// `pattern(0)` to `pattern(300)`, computed with CPython `hashlib` (LibreSSL 2.8.3), an
/// independent implementation.
#[test]
fn every_length_up_to_300_matches_an_independent_implementation() {
    let cases = [
        (Md5, "eeb77f5f54b2e46b4849a40454d8e547"),
        (Sha1, "6804e4ea9a6a8d4892d67a40ced19afe1455116c"),
        (
            Sha256,
            "b90e35153500e9a471591550ee25a954527c6b4448afff95f7949a2ca93300ce",
        ),
        (
            Sha384,
            "80e3889f16595105b3522047c1e668b4e51531d98a660101516923ebdb1cf359\
             b8a3bd514465820fa194d12fa7cc37f6",
        ),
        (
            Sha512,
            "da20b3b598f77f25e2e2d1941e345bfe16543f32378fbc8447fbb64f038964ce\
             a0808c9d450e5e83ac095f5656c102b2ff15a8e0501c7553a7afe1e0256b5e09",
        ),
    ];
    for (algorithm, want) in cases {
        let mut all = Vec::new();
        for n in 0..=300 {
            all.extend(OwnCrypto.digest(algorithm, &pattern(n)).unwrap());
        }
        assert_eq!(digest(algorithm, &all), want, "{algorithm:?}");
    }
}

/// Every split of 300 bytes into two updates, and into three around a run of whole blocks
/// (the copy-free path starts on an empty buffer), gives the one-shot digest.
#[test]
fn every_split_gives_the_one_shot_digest() {
    let data = pattern(300);
    for algorithm in HashAlgorithm::ALL {
        let one_shot = OwnCrypto.digest(algorithm, &data).unwrap();
        for i in 0..=data.len() {
            let (head, tail) = data.split_at(i);
            let mut state = OwnCrypto.start(algorithm).unwrap();
            state.update(head);
            state.update(&[]);
            state.update(tail);
            assert_eq!(state.finish(), one_shot, "{algorithm:?} split at {i}");
        }
        for (i, j) in [(0, 256), (64, 192), (128, 256), (1, 257), (63, 299)] {
            let mut state = OwnCrypto.start(algorithm).unwrap();
            for part in [&data[..i], &data[i..j], &data[j..]] {
                state.update(part);
            }
            assert_eq!(state.finish(), one_shot, "{algorithm:?} split at {i}, {j}");
        }
    }
}

/// Two live states of the same algorithm, fed different messages in interleaved updates,
/// each give their own message's digest (pinned by the known answers above), whether the
/// first had input before the second started or both started empty.
#[test]
fn two_states_of_one_algorithm_are_independent() {
    let first = pattern(200);
    let second: Vec<u8> = first.iter().map(|b| b ^ 0x5a).collect();
    for (algorithm, primed) in HashAlgorithm::ALL
        .into_iter()
        .flat_map(|a| [(a, true), (a, false)])
    {
        let prefix: &[u8] = if primed { b"abc" } else { b"" };
        // Primed: the first state has input before the second starts; else both start empty.
        let mut one = OwnCrypto.start(algorithm).unwrap();
        if primed {
            one.update(prefix);
        }
        let mut two = OwnCrypto.start(algorithm).unwrap();
        let mut one_all = prefix.to_vec();
        let mut two_all = Vec::new();
        for (a, b) in first.chunks(37).zip(second.chunks(41)) {
            one.update(a);
            one_all.extend(a);
            two.update(b);
            two_all.extend(b);
        }
        let (one, two) = (one.finish(), two.finish());
        assert_ne!(one, two, "{algorithm:?}");
        assert_eq!(
            one,
            OwnCrypto.digest(algorithm, &one_all).unwrap(),
            "{algorithm:?}"
        );
        assert_eq!(
            two,
            OwnCrypto.digest(algorithm, &two_all).unwrap(),
            "{algorithm:?}"
        );
    }
}

/// States are independent: interleaved updates of five states give each its own digest.
#[test]
fn interleaved_states_do_not_share_anything() {
    let data = pattern(200);
    let mut states: Vec<_> = HashAlgorithm::ALL
        .iter()
        .map(|&a| OwnCrypto.start(a).unwrap())
        .collect();
    for part in data.chunks(37) {
        for state in &mut states {
            state.update(part);
        }
    }
    for (state, algorithm) in states.into_iter().zip(HashAlgorithm::ALL) {
        let got = state.finish();
        assert_eq!(got.len(), algorithm.output_len(), "{algorithm:?}");
        assert_eq!(
            got,
            OwnCrypto.digest(algorithm, &data).unwrap(),
            "{algorithm:?}"
        );
    }
}

/// The big-endian bytes of `x` as the 16-byte field [`Length::field`] returns.
fn be(x: u128) -> [u8; 16] {
    x.to_be_bytes()
}

/// The length field one byte below, at and above 2^32 bytes (where a 32-bit count would wrap)
/// and at the exact wrap of each encoding: 2^61 bytes is 2^64 bits, which the
/// 64-bit fields keep as 0 (one byte less: 2^64 − 8; one more: 8), in their own byte order;
/// 2^125 bytes is 2^128 bits, which the 128-bit field keeps as 0.
#[test]
fn the_length_field_keeps_the_bits_each_encoding_has_room_for() {
    let wrap64 = 1u128 << 61;
    let low64 = |bits: u128| {
        let mut out = [0u8; 16];
        out[..8].copy_from_slice(&be(bits)[8..]);
        out
    };
    let low64_le = |bits: u128| {
        let mut out = [0u8; 16];
        out[..8].copy_from_slice(&bits.to_le_bytes()[..8]);
        out
    };
    let cases = [
        ((1 << 32) - 1, (1u128 << 35) - 8),
        (1 << 32, 1 << 35),
        ((1 << 32) + 1, (1 << 35) + 8),
        (wrap64 - 1, (1u128 << 64) - 8),
        (wrap64, 0),
        (wrap64 + 1, 8),
        (wrap64 + 3, 24),
    ];
    for (bytes, kept) in cases {
        assert_eq!(Length::Be64.field(bytes), low64(kept), "Be64 {bytes}");
        assert_eq!(Length::Le64.field(bytes), low64_le(kept), "Le64 {bytes}");
        assert_eq!(Length::Be128.field(bytes), be(bytes * 8), "Be128 {bytes}");
    }
    let wrap128 = 1u128 << 125;
    assert_eq!(Length::Be128.field(wrap128 - 1), be(u128::MAX - 7));
    assert_eq!(Length::Be128.field(wrap128), be(0));
    assert_eq!(Length::Be128.field(wrap128 + 1), be(8));
    assert_eq!(Length::Be128.field(u128::MAX), be(u128::MAX - 7));
    assert_eq!(
        (Length::Le64.len(), Length::Be64.len(), Length::Be128.len()),
        (8, 8, 16)
    );
}

/// A compression function that keeps the last 16 bytes of the last block it was given and
/// returns them as its digest, so `Framed::digest` yields the length field it wrote (the last
/// 8 or 16 bytes of the final block). `E` picks the encoding: 0 is `Le64` (MD5), 1 `Be64`
/// (SHA-1, SHA-256), 2 `Be128` (SHA-384/512, 128-byte blocks).
#[derive(Debug, Clone, Default)]
struct Last<const B: usize, const E: u8>([u8; 16]);

impl<const B: usize, const E: u8> Last<B, E> {
    fn keep(&mut self, block: &[u8]) {
        if let Some(tail) = block.get(B.saturating_sub(16)..) {
            self.0.copy_from_slice(tail);
        }
    }
    fn bytes(&self) -> [u8; 64] {
        let mut out = [0; 64];
        out[..16].copy_from_slice(&self.0);
        out
    }
}

impl<const E: u8> Compress<64> for Last<64, E> {
    const LENGTH: Length = if E == 0 { Length::Le64 } else { Length::Be64 };
    const OUTPUT: usize = 16;
    fn compress(&mut self, block: &[u8; 64]) {
        self.keep(block);
    }
    fn chaining_bytes(&self) -> [u8; 64] {
        self.bytes()
    }
}

impl Compress<128> for Last<128, 2> {
    const LENGTH: Length = Length::Be128;
    const OUTPUT: usize = 16;
    fn compress(&mut self, block: &[u8; 128]) {
        self.keep(block);
    }
    fn chaining_bytes(&self) -> [u8; 64] {
        self.bytes()
    }
}

/// Runs `Framed` from a reachable state at a count of `seed` bytes (its buffer holding
/// `seed % B` bytes, as a real stream of that length leaves it), feeds `fed` more bytes one
/// `update` at a time (so a count not carried across calls shows), and returns the byte count
/// it then holds and the length field its padding writes (the last 8 or 16 bytes of the final
/// block).
fn tail<const B: usize, const E: u8>(seed: u128, fed: usize) -> (u128, Vec<u8>)
where
    Last<B, E>: Compress<B>,
{
    tail_in::<B, E>(seed, fed, 1)
}

/// [`tail`], with the `fed` bytes given in updates of `chunk` bytes.
fn tail_in<const B: usize, const E: u8>(seed: u128, fed: usize, chunk: usize) -> (u128, Vec<u8>)
where
    Last<B, E>: Compress<B>,
{
    let mut framed = Framed::new(Last::<B, E>::default(), vec![0; 16]);
    let buffered = usize::try_from(seed.checked_rem(B as u128).unwrap()).unwrap();
    framed.absorb(&vec![0x61; buffered]);
    assert_eq!(framed.filled, buffered);
    framed.total = seed;
    for part in vec![0x61; fed].chunks(chunk) {
        HashState::update(&mut framed, part);
    }
    let total = framed.total;
    let last16 = framed.digest();
    let length = <Last<B, E> as Compress<B>>::LENGTH.len();
    (
        total,
        last16[16usize.checked_sub(length).unwrap()..].to_vec(),
    )
}

/// The byte count `update` keeps is carried across calls modulo 2^128 and reaches the length
/// field at each boundary, in each encoding: 2^32 bytes (a 32-bit count would wrap there), the
/// 2^64-bit wrap of the 64-bit fields and the 2^128-bit wrap of the 128-bit one, each one byte
/// below, at and above, from a buffer state a real stream reaches (so the last update completes
/// a block at the boundary), the count itself wrapping past `u128::MAX`, and whole blocks given
/// in one update from an empty buffer ending exactly at each boundary.
#[test]
fn the_byte_count_reaches_the_length_field_at_every_boundary() {
    let at = |boundary: u128| [(boundary - 2, 1), (boundary - 2, 2), (boundary - 2, 3)];
    let le = |bits: u128| bits.to_le_bytes()[..8].to_vec();
    let be64 = |bits: u128| be(bits)[8..].to_vec();
    for boundary in [1u128 << 32, 1 << 61] {
        for (seed, fed) in at(boundary) {
            let count = seed + fed as u128;
            let bits = (count * 8) % (1 << 64);
            let case = format!("{seed} + {fed}");
            assert_eq!(tail::<64, 0>(seed, fed), (count, le(bits)), "Le64 {case}");
            assert_eq!(tail::<64, 1>(seed, fed), (count, be64(bits)), "Be64 {case}");
            assert_eq!(
                tail::<128, 2>(seed, fed),
                (count, be(count * 8).to_vec()),
                "Be128 {case}"
            );
        }
    }
    for (seed, fed) in at(1 << 125) {
        let count = seed + fed as u128;
        let bits = count.wrapping_mul(8);
        assert_eq!(
            tail::<128, 2>(seed, fed),
            (count, be(bits).to_vec()),
            "{seed} + {fed}"
        );
    }
    // The count itself wraps: from u128::MAX − 1, one byte below, at and above the wrap.
    for (fed, count) in [(1, u128::MAX), (2, 0), (3, 1)] {
        let bits = count.wrapping_mul(8);
        assert_eq!(
            tail::<128, 2>(u128::MAX - 1, fed),
            (count, be(bits).to_vec()),
            "u128::MAX - 1 + {fed}"
        );
        assert_eq!(
            tail::<64, 0>(u128::MAX - 1, fed),
            (count, le(bits % (1 << 64))),
            "Le64 u128::MAX - 1 + {fed}"
        );
    }

    // Whole blocks in one update from an empty buffer (the copy-free path), ending exactly at
    // each boundary: one block, and two blocks in one call.
    for boundary in [1u128 << 32, 1 << 61] {
        for blocks in [1u128, 2] {
            let count = boundary;
            let bits = (count * 8) % (1 << 64);
            let (s64, s128) = (boundary - 64 * blocks, boundary - 128 * blocks);
            let (f64, f128) = (64 * blocks as usize, 128 * blocks as usize);
            let case = format!("{boundary}, {blocks} block(s)");
            assert_eq!(
                tail_in::<64, 0>(s64, f64, f64),
                (count, le(bits)),
                "Le64 {case}"
            );
            assert_eq!(
                tail_in::<64, 1>(s64, f64, f64),
                (count, be64(bits)),
                "Be64 {case}"
            );
            assert_eq!(
                tail_in::<128, 2>(s128, f128, f128),
                (count, be(count * 8).to_vec()),
                "Be128 {case}"
            );
        }
    }
    for blocks in [1usize, 2] {
        let fed = 128 * blocks;
        assert_eq!(
            tail_in::<128, 2>((1 << 125) - fed as u128, fed, fed),
            (1 << 125, be(0).to_vec()),
            "Be128 2^125, {blocks} block(s)"
        );
    }
}

/// Each state is one fixed-size box (`jpdf_mem::try_box` charges exactly this; the
/// integration test tests/crypto_memory.rs pins the same numbers at the soft cap), as the
/// spec's Limits list them. Measured on aarch64 and x86_64 macOS.
#[test]
fn each_state_is_one_small_fixed_size_value() {
    use std::mem::size_of;
    assert_eq!(size_of::<Framed<md5::Md5, 64>>(), 128);
    assert_eq!(size_of::<Framed<sha1::Sha1, 64>>(), 144);
    assert_eq!(size_of::<Framed<sha2::Sha256, 64>>(), 144);
    assert_eq!(size_of::<Framed<sha2::Sha384Out, 128>>(), 240);
    assert_eq!(size_of::<Framed<sha2::Sha512Out, 128>>(), 240);
}

#[test]
fn a_refused_charge_is_a_memory_limit() {
    for e in [
        jpdf_mem::MemError::Alloc,
        jpdf_mem::MemError::Overflow,
        jpdf_mem::MemError::SoftCap { requested: 1 },
    ] {
        assert_eq!(
            mem::<()>(Err(e)),
            Err(BackendError::LimitExceeded("memory"))
        );
    }
    assert_eq!(mem(Ok(3)), Ok(3));
}
