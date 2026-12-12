//! jpdf-syntax's non-test build charges the process's meter, `jpdf_mem::global()` (S1.7 of
//! PR #726; specs/core/syntax-memory.md item 1). The crate's unit tests use a meter per test
//! thread instead, so only a test outside the crate sees the production wiring. One test in this
//! binary, since a process installs its gauge once.

#![forbid(unsafe_code)]

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};
use jpdf_syntax::{FileBytes, Limits, ObjRef, SyntaxError, XrefDocument};

/// Soft cap `room`, `counted` bytes counted.
struct Room {
    room: AtomicUsize,
    counted: AtomicUsize,
}

impl Gauge for Room {
    fn counted(&self) -> usize {
        self.counted.load(SeqCst)
    }

    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN.saturating_add(self.room.load(SeqCst))
    }
}

static GAUGE: Room = Room {
    room: AtomicUsize::new(usize::MAX),
    counted: AtomicUsize::new(0),
};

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

/// The file's store, made with no limit on the gauge (the bytes the store copies are the host's
/// supply, ADR 0045 point 11), then the room and the count set: what follows measures the
/// reader's own charges.
fn store(data: &[u8], room: usize, counted: usize) -> Result<FileBytes, SyntaxError> {
    GAUGE.room.store(usize::MAX, SeqCst);
    GAUGE.counted.store(0, SeqCst);
    let bytes = FileBytes::whole(data, &Limits::default());
    GAUGE.room.store(room, SeqCst);
    GAUGE.counted.store(counted, SeqCst);
    bytes
}

fn open_and_resolve(data: &[u8], room: usize) -> Result<(), SyntaxError> {
    let doc = XrefDocument::parse_bytes(
        store(data, room, 0)?,
        &Limits::default(),
        Box::new(jpdf_syntax::NoDecoder),
    )?;
    doc.resolve(ObjRef {
        num: 1,
        generation: 0,
    })
    .map(|_| ())
}

/// The string's largest admission is its growth from 4096 to 8192 bytes (the unit test
/// `a_decoded_token_needs_its_growth_exactly` derives it), so a soft cap of 4096 bytes passes
/// and 4095 is the memory limit; with no room at all, the open itself fails. The checkpoints
/// reach the process gauge too (S2.5): `startxref -1` is lexed without allocating, so with
/// the counted bytes exactly at `S` it is the bad offset, and one byte past `S` the memory limit.
#[test]
fn the_process_gauge_bounds_the_public_api() {
    jpdf_mem::install(&GAUGE).expect("the only install in this process");
    let data = file();
    for (room, want) in [
        (4096, Ok(())),
        (4095, Err(SyntaxError::LimitExceeded("memory"))),
        (usize::MAX, Ok(())),
    ] {
        assert_eq!(open_and_resolve(&data, room), want, "room {room}");
    }
    let bytes = store(&data, 0, 0).expect("stored");
    assert_eq!(
        XrefDocument::parse_bytes(bytes, &Limits::default(), Box::new(jpdf_syntax::NoDecoder))
            .map(|_| ()),
        Err(SyntaxError::LimitExceeded("memory"))
    );
    let bad_offset = b"startxref\n-1\n%%EOF\n";
    for (counted, want) in [
        (
            1000,
            SyntaxError::Malformed {
                what: "invalid startxref offset",
                offset: 0,
            },
        ),
        (1001, SyntaxError::LimitExceeded("memory")),
    ] {
        let bytes = store(bad_offset, 1000, counted).expect("stored");
        assert_eq!(
            XrefDocument::parse_bytes(bytes, &Limits::default(), Box::new(jpdf_syntax::NoDecoder))
                .map(|_| ()),
            Err(want),
            "counted {counted}"
        );
    }
}
