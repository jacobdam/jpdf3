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
    /// Reads of `counted`. The buffer requests in this test (at most 100 bytes, no other
    /// reservation held) reach the soft-cap check, which reads the gauge whether it grants or
    /// refuses them, so a call that makes no such request leaves this unchanged.
    reads: AtomicUsize,
}

impl Gauge for Fake {
    fn counted(&self) -> usize {
        self.reads.fetch_add(1, Ordering::SeqCst);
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
    reads: AtomicUsize::new(0),
};

/// With exactly the output's length left under the soft cap each call succeeds; with one byte
/// less it fails with `LimitExceeded("memory")`. The charge is the final length: the data for
/// RC4 and decryption (the ciphertext, before the padding is removed), the padded length for
/// encryption. With both one byte short (the output cap and the room under the soft cap), the
/// cap is checked first: `LimitExceeded("output")`. Over the cap with room to spare, the call
/// doesn't reach `jpdf-mem` at all (no gauge read), so nothing is allocated before the check.
#[test]
fn each_call_is_refused_one_byte_below_its_output() {
    assert_eq!(jpdf_mem::install(&GAUGE), Ok(()));
    let unlimited = DecodeLimits::default();
    let key = [5u8; 16];
    let iv = [6u8; 16];
    let sealed = OwnCrypto
        .aes_cbc(
            Direction::Encrypt,
            &key,
            &iv,
            &[1; 40],
            Padding::Pkcs7,
            &unlimited,
        )
        .unwrap();
    assert_eq!(sealed.len(), 48);
    let aes = |direction, data: &[u8], padding, limits: &DecodeLimits| {
        OwnCrypto.aes_cbc(direction, &key, &iv, data, padding, limits)
    };
    type Call<'a> = Box<dyn Fn(&DecodeLimits) -> Result<Vec<u8>, BackendError> + 'a>;
    let cases: [(&str, usize, usize, Call); 5] = [
        (
            "RC4",
            100,
            100,
            Box::new(|l| OwnCrypto.rc4(&key, &[1; 100], l)),
        ),
        (
            "AES encrypt, PKCS #7",
            48,
            48,
            Box::new(|l| aes(Direction::Encrypt, &[1; 40], Padding::Pkcs7, l)),
        ),
        (
            "AES encrypt, no padding",
            32,
            32,
            Box::new(|l| aes(Direction::Encrypt, &[1; 32], Padding::None, l)),
        ),
        (
            "AES decrypt, PKCS #7",
            48,
            40,
            Box::new(|l| aes(Direction::Decrypt, &sealed, Padding::Pkcs7, l)),
        ),
        (
            "AES decrypt, no padding",
            48,
            48,
            Box::new(|l| aes(Direction::Decrypt, &sealed, Padding::None, l)),
        ),
    ];
    for (name, charge, len, call) in cases {
        GAUGE.counted.store(S - charge, Ordering::SeqCst);
        assert_eq!(
            call(&unlimited).map(|v| v.len()),
            Ok(len),
            "{name} at {charge} bytes left"
        );
        GAUGE.counted.store(S - charge + 1, Ordering::SeqCst);
        assert_eq!(
            call(&unlimited),
            Err(BackendError::LimitExceeded("memory")),
            "{name} at {} bytes left",
            charge - 1
        );
        let short = DecodeLimits {
            max_output_bytes: charge - 1,
            ..DecodeLimits::default()
        };
        assert_eq!(
            call(&short),
            Err(BackendError::LimitExceeded("output")),
            "{name} with the cap and the room both one byte short"
        );
        GAUGE.counted.store(0, Ordering::SeqCst);
        let reads = GAUGE.reads.load(Ordering::SeqCst);
        assert_eq!(
            call(&short),
            Err(BackendError::LimitExceeded("output")),
            "{name} over the cap with room to spare"
        );
        assert_eq!(
            GAUGE.reads.load(Ordering::SeqCst),
            reads,
            "{name} admitted memory before its cap check"
        );
        // Control: the same call within the cap does read the gauge.
        assert!(call(&unlimited).is_ok());
        assert!(GAUGE.reads.load(Ordering::SeqCst) > reads, "{name} control");
    }
}
