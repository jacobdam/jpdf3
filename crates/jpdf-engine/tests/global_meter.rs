//! jpdf-engine's non-test build charges the process's meter, `jpdf_mem::global()`
//! (specs/core/runtime-memory.md item 1; P8). Only a test outside the crate sees that wiring,
//! and a process installs its gauge once, so this binary holds one test.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_engine::{EngineError, FileBytes, Limits, Opening, Step};
use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};
use jpdf_testgen::minimal_pdf;

/// The soft cap is `SOFT`; the counted bytes are what the test sets, and each read is counted.
struct Fake {
    counted: AtomicUsize,
    reads: AtomicUsize,
}

/// Far above what the test allocates, and with the margin within `usize` on 32-bit targets.
const SOFT: usize = usize::MAX / 4;

impl Gauge for Fake {
    fn counted(&self) -> usize {
        self.reads.fetch_add(1, SeqCst);
        self.counted.load(SeqCst)
    }

    fn hard_cap(&self) -> usize {
        SOFT + SOFT_CAP_MARGIN
    }
}

static GAUGE: Fake = Fake {
    counted: AtomicUsize::new(0),
    reads: AtomicUsize::new(0),
};

/// PR #1383 S6.1 (#1391): `open_store` boxes the stream decoder through `jpdf_mem::try_box`
/// before any other charge of the run. The box is 0 bytes, so it is refused only when the gauge
/// is already over the soft cap, and that refusal is `LimitExceeded("memory")` (a mapping to
/// any other error fails here). With the store built first, a run one byte over the cap stops at
/// its first admission, the box's. Every later charge maps a refusal to the same error, so this
/// test can't tell a run that skipped the box's charge: `cargo xtask mem-lint` refuses a bare
/// `Box::new` there (specs/tooling/mem-lint.md), but not every allocating spelling (a
/// `Box::from` passes both).
#[test]
fn the_decoder_box_refusal_is_a_memory_limit() {
    jpdf_mem::install(&GAUGE).expect("the only install in this process");
    let opening = || {
        let limits = Limits::default();
        let bytes = FileBytes::from_vec(minimal_pdf(1), &limits).expect("the store");
        Opening::new(bytes, &limits).expect("the opening")
    };

    let under = opening();
    match under.run() {
        Ok(Step::Opened(doc)) => assert_eq!(doc.page_count(), 1),
        other => panic!("under the cap: {other:?}"),
    }

    let over = opening();
    GAUGE.counted.store(SOFT + 1, SeqCst);
    GAUGE.reads.store(0, SeqCst);
    assert_eq!(
        over.run().map(|_| ()),
        Err(EngineError::LimitExceeded("memory"))
    );
    assert_eq!(
        GAUGE.reads.load(SeqCst),
        1,
        "the run stops at its first admission"
    );
}
