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

/// The length field of a message of 2^61 + 3 bytes, 2^64 + 24 bits: MD5, SHA-1 and SHA-256
/// keep the low 64 bits (24), in their own byte order; SHA-384/512 keep all 128.
#[test]
fn the_length_field_keeps_the_bits_each_encoding_has_room_for() {
    let bytes = (1u128 << 61) + 3;
    let mut le = [0u8; 16];
    le[0] = 24;
    assert_eq!(Length::Le64.field(bytes), le);
    let mut be = [0u8; 16];
    be[7] = 24;
    assert_eq!(Length::Be64.field(bytes), be);
    let mut be128 = [0u8; 16];
    be128[7] = 1;
    be128[15] = 24;
    assert_eq!(Length::Be128.field(bytes), be128);
    assert_eq!(Length::Be128.field(u128::MAX), {
        let mut x = [0xffu8; 16];
        x[15] = 0xf8;
        x
    });
    assert_eq!(
        (Length::Le64.len(), Length::Be64.len(), Length::Be128.len()),
        (8, 8, 16)
    );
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
