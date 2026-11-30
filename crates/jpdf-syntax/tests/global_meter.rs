//! jpdf-syntax's non-test build charges the process's meter, `jpdf_mem::global()` (S1.7 of
//! PR #726; specs/core/syntax-memory.md item 1). The crate's unit tests use a meter per test
//! thread instead, so only a test outside the crate sees the production wiring. One test in this
//! binary, since a process installs its gauge once.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};
use jpdf_syntax::{Limits, ObjRef, SyntaxError, XrefDocument};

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

/// One object, a literal string of 5000 bytes, in a classic xref section.
fn file() -> Vec<u8> {
    let mut data = b"%PDF-1.7\n1 0 obj\n(".to_vec();
    data.extend(b"x".repeat(5000));
    data.extend(b")\nendobj\n");
    let xref_at = data.len();
    data.extend(b"xref\n0 2\n0000000000 65535 f\r\n0000000009 00000 n\r\n");
    data.extend(
        format!("trailer\n<< /Size 2 /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
    );
    data
}

fn open_and_resolve(data: &[u8]) -> Result<(), SyntaxError> {
    let doc = XrefDocument::parse(data, &Limits::default())?;
    doc.resolve(ObjRef {
        num: 1,
        generation: 0,
    })
    .map(|_| ())
}

/// The string's largest admission is its growth from 4096 to 8192 bytes (the unit test
/// `a_decoded_token_needs_its_growth_exactly` derives it), so a soft cap of 4096 bytes passes
/// and 4095 is the memory limit; with no room at all, the open itself fails.
#[test]
fn the_process_gauge_bounds_the_public_api() {
    jpdf_mem::install(&GAUGE).expect("the only install in this process");
    let data = file();
    for (room, want) in [
        (4096, Ok(())),
        (4095, Err(SyntaxError::LimitExceeded("memory"))),
        (usize::MAX, Ok(())),
    ] {
        GAUGE.0.store(room, SeqCst);
        assert_eq!(open_and_resolve(&data), want, "room {room}");
    }
    GAUGE.0.store(0, SeqCst);
    assert_eq!(
        XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
        Err(SyntaxError::LimitExceeded("memory"))
    );
}
