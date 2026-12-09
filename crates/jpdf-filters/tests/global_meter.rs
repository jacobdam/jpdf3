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
use jpdf_traits::{CompressionLevel, Deflate, FlateFormat, Limits};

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
/// byte is the memory limit, after the document budget was charged. FlateDecode's buffer, the
/// backend's, is held to the same meter.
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
    // FlateDecode: the miniz adapter's buffer is charged to the same meter. At a per-stream cap
    // of 2 its buffer is exactly 2 bytes, so a soft cap of 2 decodes `AB`; at 1 the adapter's
    // refusal is the memory limit, and the failed stage is charged its bound (#1009): the cap, 2,
    // below the input's length times 1032.
    GAUGE.0.store(usize::MAX, SeqCst);
    let zlib = MinizFlate
        .deflate(
            b"AB",
            FlateFormat::Zlib,
            CompressionLevel::Default,
            &Limits::default().decode_limits(u64::MAX),
        )
        .expect("deflate with no soft cap");
    let d = Dict(vec![(
        b"Filter".to_vec(),
        Object::Name(b"FlateDecode".to_vec()),
    )]);
    let c = chain(&d).expect("a valid chain");
    let l = Limits {
        max_decoded_bytes_per_stream: 2,
        ..l
    };
    for (room, want, left) in [
        (2, Ok(b"AB".to_vec()), 998),
        (1, Err(FilterError::LimitExceeded("memory")), 998),
    ] {
        GAUGE.0.store(room, SeqCst);
        let mut budget = DecodeBudget::new(&l);
        let got = decode(&c, &zlib, &l, &mut budget, &MinizFlate).map(|o| o.data.into_owned());
        assert_eq!(got, want, "flate, room {room}");
        assert_eq!(budget.remaining(), left, "flate, room {room}");
    }
}
