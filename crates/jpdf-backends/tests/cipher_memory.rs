//! `OwnCrypto`'s cipher charges its one output buffer through `jpdf-mem`
//! (specs/core/backend-crypto.md, Errors and Limits). It installs the process's global gauge,
//! so it is its own test binary, with one test, so the order holds under any runner.
#![cfg(feature = "own-crypto")]

use jpdf_backends::OwnCrypto;
use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};
use jpdf_traits::{BackendError, Cipher, DecodeLimits, Direction, Padding};
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fake {
    counted: AtomicUsize,
}

impl Gauge for Fake {
    fn counted(&self) -> usize {
        self.counted.load(Ordering::SeqCst)
    }
    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN + S
    }
}

/// The soft cap `S` the gauge sets (its hard cap minus `SOFT_CAP_MARGIN`).
const S: usize = 1 << 20;

static GAUGE: Fake = Fake {
    counted: AtomicUsize::new(0),
};

/// With exactly the output's length left under the soft cap each call succeeds; with one byte
/// less it fails with `LimitExceeded("memory")`. The charge is the final length: the data for
/// RC4 and decryption (the ciphertext, before the padding is removed), the padded length for
/// encryption.
#[test]
fn each_call_is_refused_one_byte_below_its_output() {
    assert_eq!(jpdf_mem::install(&GAUGE), Ok(()));
    let limits = DecodeLimits::default();
    let key = [5u8; 16];
    let iv = [6u8; 16];
    let sealed = OwnCrypto
        .aes_cbc(
            Direction::Encrypt,
            &key,
            &iv,
            &[1; 40],
            Padding::Pkcs7,
            &limits,
        )
        .unwrap();
    assert_eq!(sealed.len(), 48);
    type Call<'a> = Box<dyn Fn() -> Result<Vec<u8>, BackendError> + 'a>;
    let cases: [(&str, usize, usize, Call); 4] = [
        (
            "RC4",
            100,
            100,
            Box::new(|| OwnCrypto.rc4(&key, &[1; 100], &limits)),
        ),
        (
            "AES encrypt, PKCS #7",
            48,
            48,
            Box::new(|| {
                OwnCrypto.aes_cbc(
                    Direction::Encrypt,
                    &key,
                    &iv,
                    &[1; 40],
                    Padding::Pkcs7,
                    &limits,
                )
            }),
        ),
        (
            "AES decrypt, PKCS #7",
            48,
            40,
            Box::new(|| {
                OwnCrypto.aes_cbc(
                    Direction::Decrypt,
                    &key,
                    &iv,
                    &sealed,
                    Padding::Pkcs7,
                    &limits,
                )
            }),
        ),
        (
            "AES decrypt, no padding",
            48,
            48,
            Box::new(|| {
                OwnCrypto.aes_cbc(
                    Direction::Decrypt,
                    &key,
                    &iv,
                    &sealed,
                    Padding::None,
                    &limits,
                )
            }),
        ),
    ];
    for (name, charge, len, call) in cases {
        GAUGE.counted.store(S - charge, Ordering::SeqCst);
        assert_eq!(
            call().map(|v| v.len()),
            Ok(len),
            "{name} at {charge} bytes left"
        );
        GAUGE.counted.store(S - charge + 1, Ordering::SeqCst);
        assert_eq!(
            call(),
            Err(BackendError::LimitExceeded("memory")),
            "{name} at {} bytes left",
            charge - 1
        );
    }
}
