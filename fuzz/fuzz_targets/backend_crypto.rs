//! Our own crypto (`jpdf_backends::OwnCrypto`, specs/core/backend-crypto.md). Each input is
//! read through the `jpdf_testgen::crypto_from_fuzz_bytes` template (keys, IV, split point,
//! payload), so every input is a valid call. The payload is hashed with every algorithm in
//! one update and in two; RC4'd twice with the output cap at its exact length and one below;
//! AES-CBC encrypted with PKCS #7 and decrypted back, under exact caps; and decrypted as
//! hostile ciphertext with and without padding, which must give a typed error or a plaintext
//! of the right length, never a panic.
//! Spec: specs/tooling/fuzz.md.
#![no_main]
#![forbid(unsafe_code)]

use jpdf_backends::OwnCrypto;
use jpdf_traits::{BackendError, Cipher, DecodeLimits, Direction, HashAlgorithm, Hasher, Padding};
use libfuzzer_sys::fuzz_target;

fn cap(n: usize) -> DecodeLimits {
    DecodeLimits {
        max_output_bytes: n,
        ..DecodeLimits::default()
    }
}

const OVER: Result<Vec<u8>, BackendError> = Err(BackendError::LimitExceeded("output"));

fuzz_target!(|data: &[u8]| {
    let case = jpdf_testgen::crypto_from_fuzz_bytes(data);
    let payload = case.payload.as_slice();
    let (head, tail) = payload.split_at(case.split.min(payload.len()));

    for algorithm in HashAlgorithm::ALL {
        let Ok(once) = OwnCrypto.digest(algorithm, payload) else {
            panic!("digest failed");
        };
        assert_eq!(once.len(), algorithm.output_len(), "{algorithm:?} length");
        let Ok(mut state) = OwnCrypto.start(algorithm) else {
            panic!("start failed");
        };
        state.update(head);
        state.update(tail);
        assert_eq!(state.finish(), once, "{algorithm:?} split");
    }

    // RC4: the same length, its own inverse, and the cap exact.
    let n = payload.len();
    let sealed = OwnCrypto.rc4(&case.rc4_key, payload, &cap(n));
    let Ok(sealed) = sealed else {
        panic!("rc4 at its exact cap: {sealed:?}");
    };
    assert!(sealed.len() == n && sealed.capacity() <= n, "rc4 length");
    let back = OwnCrypto.rc4(&case.rc4_key, &sealed, &cap(n));
    assert!(matches!(&back, Ok(b) if b == payload), "rc4 round trip");
    if let Some(below) = n.checked_sub(1) {
        assert_eq!(OwnCrypto.rc4(&case.rc4_key, payload, &cap(below)), OVER);
    }

    // AES-CBC with PKCS #7: the next multiple of 16 above the payload, and back.
    let aes = |direction, data: &[u8], padding, limit| {
        OwnCrypto.aes_cbc(
            direction,
            &case.aes_key,
            &case.iv,
            data,
            padding,
            &cap(limit),
        )
    };
    let padded = (n / 16 + 1) * 16;
    let sealed = aes(Direction::Encrypt, payload, Padding::Pkcs7, padded);
    let Ok(sealed) = sealed else {
        panic!("aes encrypt at its exact cap: {sealed:?}");
    };
    assert!(
        sealed.len() == padded && sealed.capacity() <= padded,
        "aes length"
    );
    assert_eq!(
        aes(Direction::Encrypt, payload, Padding::Pkcs7, padded - 1),
        OVER
    );
    let opened = aes(Direction::Decrypt, &sealed, Padding::Pkcs7, padded);
    assert!(matches!(&opened, Ok(p) if p == payload), "aes round trip");
    assert_eq!(
        aes(Direction::Decrypt, &sealed, Padding::Pkcs7, padded - 1),
        OVER
    );

    // The payload as hostile ciphertext.
    let whole = n % 16 == 0;
    match aes(Direction::Decrypt, payload, Padding::Pkcs7, n) {
        Ok(p) => assert!(
            whole && n > 0 && p.len() < n && p.len() + 16 >= n,
            "unpadded length"
        ),
        Err(BackendError::Malformed(_)) => {}
        other => panic!("pkcs7 decrypt: {other:?}"),
    }
    match aes(Direction::Decrypt, payload, Padding::None, n) {
        // CBC without padding is a permutation of whole blocks: encrypting gives it back.
        Ok(p) => {
            assert!(whole && p.len() == n, "raw length");
            let again = aes(Direction::Encrypt, &p, Padding::None, n);
            assert!(matches!(&again, Ok(c) if c == payload), "raw round trip");
        }
        Err(BackendError::Malformed(_)) => assert!(!whole, "raw decrypt refused whole blocks"),
        other => panic!("raw decrypt: {other:?}"),
    }
});
