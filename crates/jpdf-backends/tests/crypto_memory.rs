//! `OwnCrypto::start` charges each hash state through `jpdf-mem` (specs/core/backend-crypto.md,
//! Errors and Limits). It installs the process's global gauge, so it is its own test binary,
//! with one test, so the order holds under any runner.
#![cfg(feature = "own-crypto")]

use jpdf_backends::OwnCrypto;
use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};
use jpdf_traits::{BackendError, HashAlgorithm, Hasher};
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

/// With exactly the state's size left under the soft cap, `start` succeeds and the state
/// hashes; with one byte less it fails with `LimitExceeded("memory")`. The sizes are the
/// states' `size_of`, which `each_state_is_one_small_fixed_size_value` pins in the unit tests.
#[test]
fn start_is_refused_one_byte_below_the_state_size() {
    assert_eq!(jpdf_mem::install(&GAUGE), Ok(()));
    let cases = [
        (HashAlgorithm::Md5, 112),
        (HashAlgorithm::Sha1, 112),
        (HashAlgorithm::Sha256, 128),
        (HashAlgorithm::Sha384, 224),
        (HashAlgorithm::Sha512, 224),
    ];
    for (algorithm, size) in cases {
        GAUGE.counted.store(S - size, Ordering::SeqCst);
        let state = OwnCrypto.start(algorithm);
        assert!(state.is_ok(), "{algorithm:?} at exactly {size} bytes left");
        if let Ok(mut state) = state {
            // The value the returned box points to has the charged size (this doesn't see a
            // same-sized wrapper around a second, uncharged allocation).
            assert_eq!(std::mem::size_of_val(&*state), size, "{algorithm:?}");
            state.update(b"abc");
            assert_eq!(
                state.finish().len(),
                algorithm.output_len(),
                "{algorithm:?}"
            );
        }
        GAUGE.counted.store(S - size + 1, Ordering::SeqCst);
        assert_eq!(
            OwnCrypto.start(algorithm).map(|_| ()),
            Err(BackendError::LimitExceeded("memory")),
            "{algorithm:?} at {} bytes left",
            size - 1
        );
        assert_eq!(
            OwnCrypto.digest(algorithm, b"abc"),
            Err(BackendError::LimitExceeded("memory")),
            "{algorithm:?} digest"
        );
    }
}
