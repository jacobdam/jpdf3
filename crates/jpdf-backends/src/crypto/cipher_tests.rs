//! Tests of the cipher (specs/core/backend-crypto.md, Tests).

use super::aes::probe as aes;
use super::cipher::probe as cipher;
use super::*;
use jpdf_traits::{Cipher, DecodeLimits, Direction, Padding};

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    let digits: Vec<u8> = s.bytes().filter(u8::is_ascii_hexdigit).collect();
    digits
        .chunks(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect()
}

/// `n` bytes where byte `i` is `(31 i + seed) mod 256` (the generator of the OpenSSL vectors).
fn pat(n: usize, seed: u8) -> Vec<u8> {
    (0..n)
        .map(|i| {
            u8::try_from(i % 256)
                .unwrap()
                .wrapping_mul(31)
                .wrapping_add(seed)
        })
        .collect()
}

fn unlimited() -> DecodeLimits {
    DecodeLimits::default()
}

fn cap(n: usize) -> DecodeLimits {
    DecodeLimits {
        max_output_bytes: n,
        ..DecodeLimits::default()
    }
}

fn aes_cbc(
    direction: Direction,
    key: &[u8],
    iv: &[u8; 16],
    data: &[u8],
    padding: Padding,
) -> Result<Vec<u8>, BackendError> {
    OwnCrypto.aes_cbc(direction, key, iv, data, padding, &unlimited())
}

fn sha256(data: &[u8]) -> String {
    hex(&OwnCrypto.digest(HashAlgorithm::Sha256, data).unwrap())
}

#[test]
fn passes_the_cipher_conformance_suite() {
    let report = jpdf_traits::conformance::crypto::run_cipher(&OwnCrypto);
    assert!(report.passed(), "{report}");
}

/// FIPS 197 Appendix C.1 and C.3: one block, which is CBC with a zero IV.
#[test]
fn aes_matches_the_fips_197_examples() {
    let plain = unhex("00112233445566778899aabbccddeeff");
    let cases = [
        (
            "000102030405060708090a0b0c0d0e0f",
            "69c4e0d86a7b0430d8cdb78070b4c55a",
        ),
        (
            "000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f",
            "8ea2b7ca516745bfeafc49904b496089",
        ),
    ];
    for (key, expected) in cases {
        let key = unhex(key);
        let sealed = aes_cbc(Direction::Encrypt, &key, &[0; 16], &plain, Padding::None).unwrap();
        assert_eq!(hex(&sealed), expected, "{}-byte key", key.len());
        let opened = aes_cbc(Direction::Decrypt, &key, &[0; 16], &sealed, Padding::None).unwrap();
        assert_eq!(opened, plain, "{}-byte key", key.len());
    }
}

/// FIPS 197 Appendix A.1 and A.3: the first words after the key, the words where `SubWord`
/// alone applies (AES-256, `i mod 8 = 4`) and the last words of the expansion.
#[test]
fn the_key_expansion_matches_fips_197_appendix_a() {
    let w = aes::words(&unhex("2b7e151628aed2a6abf7158809cf4f3c")).unwrap();
    assert_eq!(w.len(), 44);
    assert_eq!(w[..4], [0x2b7e_1516, 0x28ae_d2a6, 0xabf7_1588, 0x09cf_4f3c]);
    assert_eq!(
        w[4..8],
        [0xa0fa_fe17, 0x8854_2cb1, 0x23a3_3939, 0x2a6c_7605]
    );
    assert_eq!(
        w[40..],
        [0xd014_f9a8, 0xc9ee_2589, 0xe13f_0cc8, 0xb663_0ca6]
    );

    let key = "603deb1015ca71be2b73aef0857d77811f352c073b6108d72d9810a30914dff4";
    let w = aes::words(&unhex(key)).unwrap();
    assert_eq!(w.len(), 60);
    assert_eq!(w[8..10], [0x9ba3_5411, 0x8e69_25af]);
    assert_eq!(w[12], 0xa8b0_9c1a);
    assert_eq!(
        w[51..55],
        [0x7401_905a, 0xcafa_aae3, 0xe4d5_9b34, 0x9adf_6ace]
    );
    assert_eq!(w[59], 0x706c_631e);

    for len in [0, 15, 17, 24, 31, 33] {
        assert!(aes::words(&vec![0; len]).is_none(), "{len}-byte key");
    }
}

/// The S-box values FIPS 197 Figure 7 gives (corners and the §5.1.1 example `S(0x53) = 0xed`),
/// and the inverse box undoing it for every byte.
#[test]
fn the_sboxes_are_fips_197s() {
    for (x, s) in [
        (0x00, 0x63),
        (0x01, 0x7c),
        (0x0f, 0x76),
        (0x53, 0xed),
        (0xf0, 0x8c),
        (0xff, 0x16),
    ] {
        assert_eq!(aes::s(x), s, "S({x:#04x})");
    }
    for x in 0..=u8::MAX {
        assert_eq!(aes::inv(aes::s(x)), x, "InvS(S({x:#04x}))");
    }
    // FIPS 197 §4.2: {57} • {83} = {c1} and {57} • {13} = {fe}.
    assert_eq!(aes::gf_mul(0x57, 0x83), 0xc1);
    assert_eq!(aes::gf_mul(0x57, 0x13), 0xfe);
}

/// PKCS #7 encryption of 0 to 64 bytes with AES-128 and AES-256, and RC4 of 0 to 300 bytes with
/// a 5- and a 16-byte key: the SHA-256 of the concatenated outputs, computed once with
/// LibreSSL 3.3.6's `openssl enc` (`-aes-128-cbc`, `-aes-256-cbc`, `-rc4-40`, `-rc4`, each
/// with `-K`, `-iv` and `-nosalt`) on the same `pat` inputs. Each decryption gives the input
/// back.
#[test]
fn every_length_matches_an_independent_implementation() {
    let iv: [u8; 16] = pat(16, 1).try_into().unwrap();
    let aes_cases = [
        (
            16,
            "ddf0abd2ddd6cd1149e833fd0658c00e1c7fcc4afb31c896d40410a70a75e7f3",
        ),
        (
            32,
            "8b971776dd792ccfc392f704488cbbcdcd5a03c2820723431b9cf49ff8f24b4c",
        ),
    ];
    for (key_len, expected) in aes_cases {
        let key = pat(key_len, 2);
        let mut all = Vec::new();
        for n in 0..=64 {
            let plain = pat(n, 3);
            let sealed = aes_cbc(Direction::Encrypt, &key, &iv, &plain, Padding::Pkcs7).unwrap();
            let opened = aes_cbc(Direction::Decrypt, &key, &iv, &sealed, Padding::Pkcs7).unwrap();
            assert_eq!(opened, plain, "AES {key_len}-byte key, {n} bytes");
            all.extend(sealed);
        }
        assert_eq!(all.len(), 2640);
        assert_eq!(sha256(&all), expected, "AES {key_len}-byte key");
    }

    let rc4_cases = [
        (
            5,
            "1a867062e21542d2a9dad9149937af3bdde9fe3e7289b8c0d6200e670faa62a6",
        ),
        (
            16,
            "ddd4742837e67a850d012b15a0e2806c2e9d3943b150252032303634833a630e",
        ),
    ];
    for (key_len, expected) in rc4_cases {
        let key = pat(key_len, 4);
        let mut all = Vec::new();
        for n in 0..=300 {
            let plain = pat(n, 5);
            let sealed = OwnCrypto.rc4(&key, &plain, &unlimited()).unwrap();
            assert_eq!(sealed.len(), n);
            assert_eq!(OwnCrypto.rc4(&key, &sealed, &unlimited()).unwrap(), plain);
            all.extend(sealed);
        }
        assert_eq!(all.len(), 45150);
        assert_eq!(sha256(&all), expected, "RC4 {key_len}-byte key");
    }
}

/// RC4 with every key length from 1 to 32 bytes (PDF's 40 to 128 bits and more) and with 255
/// and 256 bytes, each key `pat(k, 6)` on the 64 bytes `pat(64, 7)`: the SHA-256 of the
/// concatenated outputs, computed once with Ruby's OpenSSL binding on LibreSSL 3.3.6
/// (`OpenSSL::Cipher.new("rc4")` with `key_len = k`; `openssl enc -rc4` pads keys to 16 bytes),
/// so a key schedule that goes wrong at one key length fails here.
#[test]
fn every_rc4_key_length_matches_an_independent_implementation() {
    let mut all = Vec::new();
    for k in (1..=32).chain([255, 256]) {
        all.extend(
            OwnCrypto
                .rc4(&pat(k, 6), &pat(64, 7), &unlimited())
                .unwrap(),
        );
    }
    assert_eq!(all.len(), 2176);
    assert_eq!(
        sha256(&all),
        "8b813918c84e1db02f86470c808646b943848e96b422796d8071f22700e4c413"
    );
}

/// RC4 accepts keys of 1 and 256 bytes and refuses 0 and 257 (the trait's range); the key
/// schedule uses every key byte (a 256-byte key differing only in its last byte gives another
/// keystream: the last swap of the schedule differs, which the first 4096 bytes reach).
#[test]
fn rc4_key_length_boundaries() {
    let data = [0u8; 32];
    let long = [0u8; 4096];
    for len in [1, 256] {
        assert_eq!(
            OwnCrypto
                .rc4(&vec![7; len], &data, &unlimited())
                .map(|v| v.len()),
            Ok(32)
        );
    }
    for len in [0, 257] {
        assert_eq!(
            OwnCrypto.rc4(&vec![7; len], &data, &unlimited()),
            Err(BackendError::InvalidArgument("RC4 key length")),
            "{len}-byte key"
        );
    }
    let a = vec![7u8; 256];
    let mut b = a.clone();
    b[255] = 8;
    assert_ne!(
        OwnCrypto.rc4(&a, &long, &unlimited()),
        OwnCrypto.rc4(&b, &long, &unlimited())
    );
    assert_eq!(OwnCrypto.rc4(&a, &[], &unlimited()), Ok(Vec::new()));
}

/// The output cap, at its exact boundary and one below, for each call shape; the capacity of
/// what is returned stays within the cap.
#[test]
fn the_output_limit_is_exact() {
    let key = [1u8; 16];
    let iv = [2u8; 16];
    let over = Err(BackendError::LimitExceeded("output"));

    let rc4 = |n| OwnCrypto.rc4(&key, &[3; 40], &cap(n));
    let at = rc4(40).unwrap();
    assert!(at.len() == 40 && at.capacity() <= 40);
    assert_eq!(rc4(39), over);

    // Encryption: 40 bytes padded to 48; without padding, 32 stay 32.
    let enc = |n, data: &[u8], padding| {
        OwnCrypto.aes_cbc(Direction::Encrypt, &key, &iv, data, padding, &cap(n))
    };
    let at = enc(48, &[3; 40], Padding::Pkcs7).unwrap();
    assert!(at.len() == 48 && at.capacity() <= 48);
    assert_eq!(enc(47, &[3; 40], Padding::Pkcs7), over);
    // A whole block of data gets a whole block of padding.
    let at = enc(48, &[3; 32], Padding::Pkcs7).unwrap();
    assert!(at.len() == 48 && at.capacity() <= 48);
    assert_eq!(enc(47, &[3; 32], Padding::Pkcs7), over);
    let at = enc(32, &[3; 32], Padding::None).unwrap();
    assert!(at.len() == 32 && at.capacity() <= 32);
    assert_eq!(enc(31, &[3; 32], Padding::None), over);

    // Decryption: the cap is on the ciphertext's length.
    let sealed = aes_cbc(Direction::Encrypt, &key, &iv, &[3; 40], Padding::Pkcs7).unwrap();
    let dec =
        |n, padding| OwnCrypto.aes_cbc(Direction::Decrypt, &key, &iv, &sealed, padding, &cap(n));
    let at = dec(48, Padding::Pkcs7).unwrap();
    assert!(at == [3; 40] && at.capacity() <= 48);
    assert_eq!(dec(47, Padding::Pkcs7), over);
    let at = dec(48, Padding::None).unwrap();
    assert!(at.len() == 48 && at.capacity() <= 48);
    assert_eq!(dec(47, Padding::None), over);
}

/// The checks run in the order the spec gives: key length, then the data's length, then the
/// output cap, so each error names the first thing wrong.
#[test]
fn errors_come_in_the_specified_order() {
    let zero = cap(0);
    let bad_key = Err(BackendError::InvalidArgument("AES key length"));
    for direction in [Direction::Encrypt, Direction::Decrypt] {
        let r = OwnCrypto.aes_cbc(
            direction,
            &[0; 24],
            &[0; 16],
            &[0; 15],
            Padding::None,
            &zero,
        );
        assert_eq!(r, bad_key, "{direction:?}");
    }
    let r = OwnCrypto.aes_cbc(
        Direction::Encrypt,
        &[0; 16],
        &[0; 16],
        &[0; 15],
        Padding::None,
        &zero,
    );
    assert_eq!(
        r,
        Err(BackendError::InvalidArgument(
            "AES data length is not a multiple of 16"
        ))
    );
    for padding in [Padding::None, Padding::Pkcs7] {
        let r = OwnCrypto.aes_cbc(
            Direction::Decrypt,
            &[0; 16],
            &[0; 16],
            &[0; 17],
            padding,
            &zero,
        );
        assert_eq!(
            r,
            Err(BackendError::Malformed(
                "AES ciphertext length is not a multiple of 16"
            )),
            "{padding:?}"
        );
    }
    // Whole blocks whose padding is invalid, over the cap: the cap is checked before the
    // padding (which needs the decrypted buffer).
    let bad = aes_cbc(
        Direction::Encrypt,
        &[0; 16],
        &[0; 16],
        &[0; 32],
        Padding::None,
    )
    .unwrap();
    let r = OwnCrypto.aes_cbc(
        Direction::Decrypt,
        &[0; 16],
        &[0; 16],
        &bad,
        Padding::Pkcs7,
        &cap(31),
    );
    assert_eq!(r, Err(BackendError::LimitExceeded("output")));
    let r = OwnCrypto.aes_cbc(
        Direction::Decrypt,
        &[0; 16],
        &[0; 16],
        &bad,
        Padding::Pkcs7,
        &cap(32),
    );
    assert_eq!(r, Err(BackendError::Malformed("AES padding")));
    let r = OwnCrypto.aes_cbc(
        Direction::Decrypt,
        &[0; 16],
        &[0; 16],
        &[],
        Padding::Pkcs7,
        &zero,
    );
    assert_eq!(r, Err(BackendError::Malformed("AES ciphertext is empty")));
    // Empty input fits a zero cap.
    let r = OwnCrypto.aes_cbc(
        Direction::Decrypt,
        &[0; 16],
        &[0; 16],
        &[],
        Padding::None,
        &zero,
    );
    assert_eq!(r, Ok(Vec::new()));
    let r = OwnCrypto.aes_cbc(
        Direction::Encrypt,
        &[0; 16],
        &[0; 16],
        &[],
        Padding::None,
        &zero,
    );
    assert_eq!(r, Ok(Vec::new()));
    assert_eq!(
        OwnCrypto.rc4(&[], &[0; 4], &zero),
        Err(BackendError::InvalidArgument("RC4 key length"))
    );
    assert_eq!(OwnCrypto.rc4(&[1], &[], &zero), Ok(Vec::new()));
}

/// The padding check, directly: every tail value from 0 to 17 under every fill, at the
/// smallest and a longer plaintext.
#[test]
fn the_padding_check_accepts_exactly_pkcs7() {
    for lead in [0usize, 16] {
        for n in 0u8..=17 {
            let mut plain = vec![0xaa; lead];
            plain.extend(std::iter::repeat_n(n, 16));
            let expected = (1..=16).contains(&n).then(|| lead + 16 - usize::from(n));
            assert_eq!(cipher::unpadded_len(&plain), expected, "{n} after {lead}");
            // One wrong byte anywhere inside the padding makes it invalid.
            for wrong in 1..usize::from(n).min(16) {
                let mut bad = plain.clone();
                let at = bad.len() - 1 - wrong;
                bad[at] ^= 1;
                assert_eq!(
                    cipher::unpadded_len(&bad),
                    None,
                    "{n} after {lead}, byte {wrong} from the end"
                );
            }
        }
    }
    assert_eq!(cipher::unpadded_len(&[]), None);
    // A padding byte longer than the data (only reachable here: the trait's data is whole
    // blocks of at least 16).
    assert_eq!(cipher::unpadded_len(&[3, 3]), None);
    assert_eq!(cipher::unpadded_len(&[2, 2]), Some(0));
}

/// CBC chains: changing one ciphertext block changes its own plaintext block entirely and
/// flips exactly the same bits in the next one (SP 800-38A §6.2), and leaves the others.
#[test]
fn cbc_chains_each_block_to_the_previous() {
    let key = pat(32, 9);
    let iv = [4u8; 16];
    let plain = pat(64, 10);
    let mut sealed = aes_cbc(Direction::Encrypt, &key, &iv, &plain, Padding::None).unwrap();
    sealed[16] ^= 0x80;
    let opened = aes_cbc(Direction::Decrypt, &key, &iv, &sealed, Padding::None).unwrap();
    assert_eq!(opened[..16], plain[..16]);
    assert_ne!(opened[16..32], plain[16..32]);
    let mut expected = plain[32..48].to_vec();
    expected[0] ^= 0x80;
    assert_eq!(opened[32..48], expected[..]);
    assert_eq!(opened[48..], plain[48..]);
}
