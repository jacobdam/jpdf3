//! The job's tally (ADR 0046 task 1, #1105; specs/core/job-tally.md, Tests): `begin` of another
//! job sets the per-job counters and tolerance kinds to zero and keeps everything else; the
//! read that opens a document can be a job's first work; each per-job limit, at its value and
//! one below, in a job run after another job that used most of it.

use crate::doc_state::Operation;
use crate::doc_state_tests::{file, four, obj, seen};
use crate::recovery::{Tolerance, Tolerances};
use crate::{Limits, SyntaxError, XrefDocument};

const OPEN: Operation = Operation::new(1);
const PAGE: Operation = Operation::new(2);
const NEXT: Operation = Operation::new(3);

/// Limits whose lexing budget is exactly `bytes` (no file-size share) and whose object count
/// per job is `objects`.
fn limits(bytes: usize, objects: usize) -> Limits {
    Limits {
        lex_budget_factor: 0,
        lex_budget_slack: bytes,
        max_objects_per_job: objects,
        ..Limits::default()
    }
}

/// `begin` of another job sets bytes lexed, objects built and the tolerance kinds noted to zero,
/// and keeps the spans, the cache, `retained` and the view's own tolerances.
#[test]
fn begin_sets_the_tally_to_zero_and_keeps_the_rest() {
    let data = four();
    let mut doc = XrefDocument::parse(&data, &Limits::default()).expect("opens");
    doc.resolve(obj(4)).expect("resolves");
    let before = seen(&doc);
    assert!(before.used > 0 && before.objects > 0);
    assert!(before.recovery.tolerances().contains(Tolerance::NameEscape));
    doc.begin(PAGE).unwrap();
    let after = seen(&doc);
    assert_eq!((after.used, after.objects), (0, 0));
    assert_eq!(after.recovery.tolerances(), Tolerances::NONE);
    assert_eq!(after.spans, before.spans);
    assert_eq!(
        (after.cached, after.retained, after.missed),
        (before.cached, before.retained, before.missed)
    );
}

/// What does not reset the tally: `begin` of the job in progress (its rerun), a commit point,
/// `end`, and reads with no job in progress, which count on from where the last job left it.
#[test]
fn only_another_job_resets_the_tally() {
    let data = four();
    let mut doc = XrefDocument::parse(&data, &Limits::default()).expect("opens");
    doc.begin(PAGE).unwrap();
    doc.resolve(obj(3)).unwrap();
    let one = seen(&doc);
    assert!(one.used > 0);
    doc.begin(PAGE).unwrap();
    assert_eq!(seen(&doc), one, "the rerun keeps the tally");
    doc.commit();
    assert_eq!(seen(&doc).used, one.used, "a commit point keeps it");
    doc.end();
    assert_eq!(seen(&doc).used, one.used, "end keeps it");
    doc.resolve(obj(4)).unwrap();
    let outside = seen(&doc);
    assert!(outside.used > one.used && outside.objects > one.objects);
    assert!(
        outside
            .recovery
            .tolerances()
            .contains(Tolerance::NameEscape)
    );
    doc.begin(NEXT).unwrap();
    assert_eq!(seen(&doc).used, 0);
}

/// A cancelled job's charges are gone, and the next job starts at zero either way.
#[test]
fn a_cancel_and_the_next_job_start_from_zero() {
    let data = four();
    let mut doc = XrefDocument::parse(&data, &Limits::default()).expect("opens");
    doc.begin(PAGE).unwrap();
    doc.resolve(obj(4)).unwrap();
    doc.cancel().unwrap();
    assert_eq!((seen(&doc).used, seen(&doc).objects), (0, 0));
    assert_eq!(doc.recovery().tolerances(), Tolerances::NONE);
}

/// `parse_as_job` charges the read to the job, which stays in progress: its rerun `begin` keeps
/// the read's charges, a restore goes back to the read's end, and another job starts at zero.
/// The read charges what `parse` charges.
#[test]
fn the_opening_read_is_the_jobs_first_work() {
    let data = four();
    let plain = XrefDocument::parse(&data, &Limits::default()).expect("opens");
    let mut doc = XrefDocument::parse_as_job(&data, &Limits::default(), OPEN).expect("opens");
    let read = seen(&doc);
    assert_eq!(read, seen(&plain));
    assert!(read.used > 0 && read.objects > 0);
    doc.begin(OPEN).unwrap();
    assert_eq!(seen(&doc), read, "OPEN is in progress: its rerun");
    doc.resolve(obj(4)).unwrap();
    doc.restore().unwrap();
    assert_eq!(seen(&doc), read, "the commit point is the read's end");
    doc.begin(PAGE).unwrap();
    assert_eq!(seen(&doc).used, 0);
}

/// The opening read's rebuild (the chain read `Malformed`) keeps the job in progress too, with
/// the chain read's and the scan's charges on its tally.
#[test]
fn the_opening_rebuild_stays_in_the_job() {
    let mut data = four();
    // Break `startxref`'s offset, so the chain read is `Malformed` and the scan rebuilds.
    let at = data
        .windows(9)
        .rposition(|w| w == b"startxref")
        .expect("has startxref");
    data.truncate(at);
    data.extend(b"startxref\n9999\n%%EOF\n");
    let mut doc = XrefDocument::parse_as_job(&data, &Limits::default(), OPEN).expect("opens");
    assert!(doc.recovery().rebuild().is_some());
    let read = seen(&doc);
    assert!(read.used > 0);
    doc.begin(OPEN).unwrap();
    assert_eq!(seen(&doc), read, "OPEN is in progress after the rebuild");
}

/// Objects 2 and 3: arrays of `small` and `small + 1` integers after the catalog, so object 3
/// lexes more bytes and builds one more object than 2.
fn two_arrays(small: usize) -> Vec<u8> {
    let array = |n: usize| {
        let mut a = b"[".to_vec();
        for _ in 0..n {
            a.extend(b"7 ");
        }
        a.push(b']');
        a
    };
    let (two, three) = (array(small), array(small.saturating_add(1)));
    file(&[b"<< /Type /Catalog >>", &two, &three], None)
}

/// What resolving `n` charges in a job of its own: (bytes lexed, objects built).
fn charge_of(data: &[u8], n: u32) -> (usize, usize) {
    let mut doc = XrefDocument::parse(data, &Limits::default()).expect("opens");
    doc.begin(PAGE).unwrap();
    doc.resolve(obj(n)).expect("resolves");
    let s = seen(&doc);
    (s.used, s.objects)
}

/// Resolves object 2 in one job and object 3 in the next, under `l`; the second job's result.
fn two_jobs(data: &[u8], l: &Limits) -> Result<(), SyntaxError> {
    let mut doc = XrefDocument::parse(data, l).expect("the read fits");
    doc.begin(PAGE).unwrap();
    doc.resolve(obj(2)).expect("the first job fits");
    doc.begin(NEXT).unwrap();
    doc.resolve(obj(3)).map(|_| ())
}

/// The lexing budget per job: at the second job's own charge it passes, one byte below it is
/// `LimitExceeded("bytes lexed per job")`, though the first job used most of it; in one job, the
/// two resolves together pass the same budget (the control: without the reset it would fail).
#[test]
fn the_lexing_budget_is_per_job_at_its_boundary() {
    let data = two_arrays(200);
    let (bytes2, _) = charge_of(&data, 2);
    let (bytes3, _) = charge_of(&data, 3);
    let read = seen(&XrefDocument::parse(&data, &Limits::default()).expect("opens")).used;
    assert!(read < bytes2 && bytes2 < bytes3, "{read} {bytes2} {bytes3}");
    assert!(
        bytes2.saturating_mul(2) > bytes3,
        "the first job used most of it"
    );
    let objects = Limits::default().max_objects_per_job;
    assert_eq!(two_jobs(&data, &limits(bytes3, objects)), Ok(()));
    assert_eq!(
        two_jobs(&data, &limits(bytes3 - 1, objects)),
        Err(SyntaxError::LimitExceeded("bytes lexed per job"))
    );
    let mut one = XrefDocument::parse(&data, &limits(bytes3, objects)).expect("the read fits");
    one.begin(PAGE).unwrap();
    one.resolve(obj(2)).expect("fits");
    assert_eq!(
        one.resolve(obj(3)).map(|_| ()),
        Err(SyntaxError::LimitExceeded("bytes lexed per job"))
    );
}

/// The object count per job, the same way: at the second job's own count it passes, one below
/// is `LimitExceeded("objects per job")`; both resolves in one job fail at that count.
#[test]
fn the_object_count_is_per_job_at_its_boundary() {
    let data = two_arrays(200);
    let (_, objects2) = charge_of(&data, 2);
    let (_, objects3) = charge_of(&data, 3);
    let read = seen(&XrefDocument::parse(&data, &Limits::default()).expect("opens")).objects;
    assert!(
        read < objects2 && objects2 < objects3,
        "{read} {objects2} {objects3}"
    );
    assert_eq!(objects3, objects2 + 1);
    let bytes = usize::MAX / 2;
    assert_eq!(two_jobs(&data, &limits(bytes, objects3)), Ok(()));
    assert_eq!(
        two_jobs(&data, &limits(bytes, objects3 - 1)),
        Err(SyntaxError::LimitExceeded("objects per job"))
    );
    let mut one = XrefDocument::parse(&data, &limits(bytes, objects3)).expect("the read fits");
    one.begin(PAGE).unwrap();
    one.resolve(obj(2)).expect("fits");
    assert_eq!(
        one.resolve(obj(3)).map(|_| ()),
        Err(SyntaxError::LimitExceeded("objects per job"))
    );
}
