//! jpdf-filters' non-test build charges the process's meter, `jpdf_mem::global()` (S1.7 of
//! PR #984; specs/core/filters.md, Limits). The crate's unit tests use a meter per test thread
//! instead, so only a test outside the crate sees the production wiring. One test in this
//! binary, since a process installs its gauge once.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_backends::MinizFlate;
use jpdf_filters::{DecodeBudget, FilterError, chain, decode};
use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};
use jpdf_syntax::{Dict, Object};
use jpdf_traits::Limits;

/// Soft cap `room`, nothing counted.
struct Room(AtomicUsize);

impl Gauge for Room {
    fn counted(&self) -> usize {
        0
    }

    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN.saturating_add(self.0.load(SeqCst))
    }
}

static GAUGE: Room = Room(AtomicUsize::new(usize::MAX));

/// `4142>` gives two bytes, one buffer of exactly two: a soft cap of two bytes decodes it, one
/// byte is the memory limit, after the document budget was charged.
#[test]
fn the_process_gauge_bounds_the_public_api() {
    jpdf_mem::install(&GAUGE).expect("the only install in this process");
    let d = Dict(vec![(
        b"Filter".to_vec(),
        Object::Name(b"ASCIIHexDecode".to_vec()),
    )]);
    let c = chain(&d).expect("a valid chain");
    let l = Limits {
        max_decoded_bytes_per_document: 1000,
        ..Limits::default()
    };
    for (room, want) in [
        (2, Ok(b"AB".to_vec())),
        (1, Err(FilterError::LimitExceeded("memory"))),
    ] {
        GAUGE.0.store(room, SeqCst);
        let mut budget = DecodeBudget::new(&l);
        let got = decode(&c, b"4142>", &l, &mut budget, &MinizFlate).map(|o| o.data.into_owned());
        assert_eq!(got, want, "room {room}");
        assert_eq!(budget.remaining(), 998, "room {room}");
    }
}
