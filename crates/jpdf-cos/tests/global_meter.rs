//! jpdf-cos' non-test build charges the process's meter, `jpdf_mem::global()`
//! (specs/core/runtime-memory.md item 1). The crate's unit tests use a meter per test thread
//! instead, so only a test outside the crate sees the production wiring. One test in this
//! binary, since a process installs its gauge once.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_cos::{CosError, flat_page_count};
use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};
use jpdf_syntax::{Limits, ObjRef, XrefDocument};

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

/// A catalog, a page tree root whose `/Kids` is a reference to object 6, three page leaves
/// (objects 3 to 5) and the kids array.
fn file() -> Vec<u8> {
    let bodies: [&[u8]; 6] = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids 6 0 R >>",
        b"<< /Type /Page >>",
        b"<< /Type /Page >>",
        b"<< /Type /Page >>",
        b"[3 0 R 4 0 R 5 0 R]",
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (num, body) in (1..).zip(bodies) {
        offsets.push(out.len());
        out.extend(format!("{num} 0 obj\n").as_bytes());
        out.extend(body);
        out.extend(b"\nendobj\n");
    }
    let xref_at = out.len();
    out.extend(b"xref\n0 7\n0000000000 65535 f\r\n");
    for o in &offsets {
        out.extend(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    out.extend(
        format!("trailer\n<< /Size 7 /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
    );
    out
}

/// Audit 0008 CX.4 (#514): the walk over an indirect `/Kids` array, with every object already
/// cached, so jpdf-syntax allocates nothing during it. Its largest charge is the seen set, 8
/// buckets of 9 bytes: a soft cap of exactly 72 bytes counts the pages, 71 is the memory limit.
#[test]
fn the_process_gauge_bounds_the_page_walk_over_cached_objects() {
    jpdf_mem::install(&GAUGE).expect("the only install in this process");
    let data = file();
    let limits = Limits::default();
    let doc = XrefDocument::parse(&data, &limits, Box::new(jpdf_syntax::NoDecoder)).expect("opens");
    for num in 1..=6 {
        doc.resolve(ObjRef { num, generation: 0 })
            .expect("resolves");
    }
    assert_eq!(flat_page_count(&doc, &limits), Ok(3));
    for (room, want) in [
        (72, Ok(3)),
        (71, Err(CosError::LimitExceeded("memory"))),
        (usize::MAX, Ok(3)),
    ] {
        GAUGE.0.store(room, SeqCst);
        assert_eq!(flat_page_count(&doc, &limits), want, "room {room}");
    }
}
