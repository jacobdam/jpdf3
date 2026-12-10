//! `OwnCrypto::start` charges each hash state and its digest buffer through `jpdf-mem`
//! (specs/core/backend-crypto.md, Errors and Limits). It installs the process's global gauge, so it is its own test binary,
//! with one test, so the order holds under any runner.
#![cfg(feature = "own-crypto")]

use jpdf_backends::OwnCrypto;
use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};
use jpdf_traits::{BackendError, HashAlgorithm, Hasher};
use std::sync::atomic::{AtomicUsize, Ordering};

/// A gauge that reads `counted`, except that its first read after `reads` is set to 0 gives
/// `first` when that is not `usize::MAX`: so a test can leave one amount of room for the first
/// charge of a call and another for the rest.
struct Fake {
    counted: AtomicUsize,
    first: AtomicUsize,
    reads: AtomicUsize,
}

impl Gauge for Fake {
    fn counted(&self) -> usize {
        let first = self.first.load(Ordering::SeqCst);
        if self.reads.fetch_add(1, Ordering::SeqCst) == 0 && first != usize::MAX {
            first
        } else {
            self.counted.load(Ordering::SeqCst)
        }
    }
    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN + S
    }
}

/// The soft cap `S` the gauge sets (its hard cap minus `SOFT_CAP_MARGIN`).
const S: usize = 1 << 20;

static GAUGE: Fake = Fake {
    counted: AtomicUsize::new(0),
    first: AtomicUsize::new(usize::MAX),
    reads: AtomicUsize::new(0),
};

/// With exactly the state's size left under the soft cap for each charge, `start` succeeds and
/// the state hashes; with one byte less it fails with `LimitExceeded("memory")`. The sizes are
/// the states' `size_of`, which `each_state_is_one_small_fixed_size_value` pins in the unit
/// tests. This fake leaves the same room for each charge; a gauge that counts sees both
/// allocations, so `start` then needs the digest length plus the state size. Then the first
/// charge alone: exactly the digest length left for it (and the state size for the second)
/// passes, one byte less fails, so the digest buffer is charged first and at its length.
#[test]
fn start_is_refused_one_byte_below_the_state_size() {
    assert_eq!(jpdf_mem::install(&GAUGE), Ok(()));
    let cases = [
        (HashAlgorithm::Md5, 128),
        (HashAlgorithm::Sha1, 144),
        (HashAlgorithm::Sha256, 144),
        (HashAlgorithm::Sha384, 240),
        (HashAlgorithm::Sha512, 240),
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
    for (algorithm, size) in cases {
        let out = algorithm.output_len();
        GAUGE.counted.store(S - size, Ordering::SeqCst);
        for (left, ok) in [(out, true), (out - 1, false)] {
            GAUGE.first.store(S - left, Ordering::SeqCst);
            GAUGE.reads.store(0, Ordering::SeqCst);
            assert_eq!(
                OwnCrypto.start(algorithm).is_ok(),
                ok,
                "{algorithm:?} with {left} bytes left for the first charge"
            );
        }
    }
    GAUGE.first.store(usize::MAX, Ordering::SeqCst);
}
