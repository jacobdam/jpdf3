//! `read(key)` for objects (ADR 0046 task 2 part 1, #1237; specs/core/resolve-cache.md, Tests):
//! a hit charges what its miss charges, a job admits what it reads, records merge only where no
//! outcome changes, and every read ends the productions it began. A child of `xref`, so it can
//! replay a record by hand.

use std::sync::Arc;

use super::XrefDocument;
use crate::doc_state::{Event, Key, LexBudget, Operation, Record};
use crate::doc_state_tests::{Seen, file, obj, seen};
use crate::recovery::{Tolerance, Tolerances};
use crate::{Limits, ObjRef, SyntaxError};

const WARM: Operation = Operation::new(2);
const JOB: Operation = Operation::new(3);

/// A classic file whose object `n` (from 1) is `bodies[n - 1]` at the offset the xref gives,
/// moved `before[n - 1]` bytes back into the white space before its header.
fn file_before(bodies: &[&[u8]], before: &[usize]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in bodies.iter().enumerate() {
        out.extend(b"  \n");
        offsets.push(
            out.len()
                .saturating_sub(before.get(i).copied().unwrap_or(0)),
        );
        out.extend(format!("{} 0 obj\n", i.saturating_add(1)).as_bytes());
        out.extend(*body);
        out.extend(b"\nendobj\n");
    }
    let xref_at = out.len();
    let size = offsets.len().saturating_add(1);
    out.extend(format!("xref\n0 {size}\n0000000000 65535 f\r\n").as_bytes());
    for o in &offsets {
        out.extend(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    out.extend(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

/// What the job `JOB` sees after resolving each of `reads` in it, on a fresh replica, and on one
/// where the job `WARM` first resolved each of `warm`: the values, and the tally (bytes, objects,
/// kinds noted).
fn run(data: &[u8], l: &Limits, warm: &[u32], reads: &[u32]) -> (Vec<Arc<crate::Object>>, Seen) {
    let mut doc = XrefDocument::parse(data, l, crate::nd()).expect("opens");
    if !warm.is_empty() {
        doc.begin(WARM).unwrap();
        for n in warm {
            doc.resolve(obj(*n)).expect("the warm job fits");
        }
        doc.end();
    }
    for n in warm {
        assert!(doc.state.is_cached(obj(*n)), "{n} is warm");
    }
    doc.begin(JOB).unwrap();
    let values = reads
        .iter()
        .map(|n| doc.resolve(obj(*n)).unwrap())
        .collect();
    assert_eq!(doc.state.budget().frames(), 0);
    (values, seen(&doc))
}

fn tally(s: &Seen) -> (usize, usize, Tolerances) {
    (s.used, s.objects, s.recovery.tolerances())
}

/// Objects: 1 the catalog, 2 an array (long enough that one job reading it lexes more than the
/// open), 3 a stream with an indirect `/Length` (4) and as long a dictionary, 5 a name with an
/// invalid escape (a kind noted), 6 a stream with a repeated `/Length` (a kind noted).
fn mixed() -> Vec<u8> {
    let two = [&b"[(three) /four 5.0 "[..], &b"1 ".repeat(300), b"]"].concat();
    let three = [
        &b"<< /Length 4 0 R /Pad ["[..],
        &b"2 ".repeat(300),
        b"] >>\nstream\nabc\nendstream",
    ]
    .concat();
    file(
        &[
            b"<< /Type /Catalog >>",
            &two,
            &three,
            b"3",
            b"/A#zz",
            b"<< /Length 3 /Length 3 >>\nstream\nabc\nendstream",
        ],
        None,
    )
}

/// A hit charges what its miss charges: each object read in a job after another job cached it
/// gives the value the other job cached (the same `Arc`) and the tally a fresh replica's job
/// gives, the indirect `/Length`'s and the kinds' events included.
#[test]
fn a_hit_charges_what_its_miss_charges() {
    let data = mixed();
    let l = Limits::default();
    for n in [2, 3, 5, 6] {
        let (fresh, cold) = run(&data, &l, &[], &[n]);
        let (warm, hit) = run(&data, &l, &[n], &[n]);
        assert_eq!(fresh, warm, "{n}");
        assert_eq!(tally(&hit), tally(&cold), "{n}");
        assert!(cold.used > 0 && cold.objects > 0, "{n}");
    }
    let (_, five) = run(&data, &l, &[5], &[5]);
    assert!(five.recovery.tolerances().contains(Tolerance::NameEscape));
    let (_, six) = run(&data, &l, &[6], &[6]);
    assert!(six.recovery.tolerances().contains(Tolerance::RepeatedKey));
    // The hit returns the cached value itself.
    let mut doc = XrefDocument::parse(&data, &l, crate::nd()).expect("opens");
    doc.begin(WARM).unwrap();
    let first = doc.resolve(obj(2)).unwrap();
    doc.end();
    doc.begin(JOB).unwrap();
    assert!(Arc::ptr_eq(&first, &doc.resolve(obj(2)).unwrap()));
}

/// A compressed object cached by an earlier job: its hit replays its production's events, the
/// object stream's table read included, so the tally is the fresh replica's.
#[test]
fn a_compressed_hit_charges_what_its_miss_charges() {
    let (dict, body) = crate::objstm_tests::objstm(&crate::objstm_tests::USUAL);
    let data = crate::objstm_tests::file(&dict, &body, "null", &[(4, 1, 0), (5, 1, 1)]);
    let l = Limits::default();
    let (fresh, cold) = run(&data, &l, &[], &[5]);
    let (warm, hit) = run(&data, &l, &[5], &[5]);
    assert_eq!(fresh, warm);
    assert_eq!(tally(&hit), tally(&cold));
}

/// An object read twice in one job charges once, on a fresh replica and on a warm one: the
/// first read admits it, and the second is free.
#[test]
fn an_object_read_twice_in_a_job_charges_once() {
    let data = mixed();
    let l = Limits::default();
    let (_, once) = run(&data, &l, &[], &[3]);
    let (_, twice) = run(&data, &l, &[], &[3, 3]);
    let (_, warm_twice) = run(&data, &l, &[3], &[3, 3]);
    assert_eq!(tally(&twice), tally(&once));
    assert_eq!(tally(&warm_twice), tally(&once));
}

/// Limits whose lexing budget is exactly `bytes` and whose object count per job is `objects`.
fn limits(bytes: usize, objects: usize) -> Limits {
    Limits {
        lex_budget_factor: 0,
        lex_budget_slack: bytes,
        max_objects_per_job: objects,
        ..Limits::default()
    }
}

/// Each per-job limit set to the fresh charge, with a warm cache: a job that reads object 2
/// (a miss) and then object 3 (cached by an earlier job) passes at the charge of both read
/// fresh, and one below fails in the replay of 3's record with the limit's own error, as the
/// fresh replica fails.
#[test]
fn each_per_job_limit_holds_at_the_fresh_charge_with_a_warm_cache() {
    let data = mixed();
    let (_, s) = run(&data, &Limits::default(), &[], &[2, 3]);
    let (bytes, objects) = (s.used, s.objects);
    let lexed = Err(SyntaxError::LimitExceeded("bytes lexed per job"));
    let built = Err(SyntaxError::LimitExceeded("objects per job"));
    for (l, want) in [
        (limits(bytes, objects), Ok(())),
        (limits(bytes - 1, objects), lexed),
        (limits(bytes, objects - 1), built),
    ] {
        for warm in [&[][..], &[3]] {
            let mut doc = XrefDocument::parse(&data, &l, crate::nd()).expect("opens");
            doc.begin(WARM).unwrap();
            for n in warm {
                doc.resolve(obj(*n)).expect("the warm job fits");
            }
            doc.end();
            doc.begin(JOB).unwrap();
            doc.resolve(obj(2)).expect("fits");
            let got = doc.resolve(obj(3)).map(|_| ());
            assert_eq!(got, want.clone(), "{warm:?}");
            assert_eq!(doc.state.budget().frames(), 0);
        }
    }
}

/// R2.1 of PR #1069: a stream whose `/Length 3 0 R` is an object at an offset before its token
/// (`OffsetBeforeToken`) valued `/Foo`, or one cut after its header: the length is unusable, and
/// the kinds its read noted are taken back (a mark and a take-back in the stream's record), so
/// the job reports the same kinds, without that one, on a fresh replica and on a warm one.
#[test]
fn a_taken_back_length_kind_stays_taken_back_on_a_warm_replica() {
    let stream: &[u8] = b"<< /Length 3 0 R >>\nstream\nabc\nendstream";
    let cases: [&[u8]; 2] = [b"/Foo", b"(unterminated"];
    for body in cases {
        let data = file_before(&[b"<< /Type /Catalog >>", stream, body], &[0, 0, 2]);
        let l = Limits::default();
        let (_, cold) = run(&data, &l, &[], &[2]);
        let (_, hit) = run(&data, &l, &[2], &[2]);
        assert_eq!(tally(&hit), tally(&cold));
        let kinds = hit.recovery.tolerances();
        assert!(!kinds.contains(Tolerance::OffsetBeforeToken), "{kinds:?}");
        // The control: the length object read on its own notes the kind (the cut one fails).
        let doc = XrefDocument::parse(&data, &l, crate::nd()).expect("opens");
        let alone = doc.resolve(obj(3)).map(|_| doc.recovery().tolerances());
        match &alone {
            Ok(kinds) => assert!(kinds.contains(Tolerance::OffsetBeforeToken)),
            Err(e) => assert!(matches!(e, SyntaxError::Malformed { .. }), "{e:?}"),
        }
        assert_eq!(alone.is_ok(), body == b"/Foo");
    }
}

/// A replay reads a value-read event's value through `read(key)`: a cached one replays its own
/// record and is admitted; a `Malformed` one (the production caught it) lets the replay go on;
/// a limit ends it.
#[test]
fn a_replay_reads_a_value_read_event_through_read_key() {
    let data = file(
        &[b"<< /Type /Catalog >>", b"[1 2 3]", b"/A", b"null"],
        Some(3),
    );
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.begin(WARM).unwrap();
    doc.resolve(obj(2)).unwrap();
    doc.end();
    doc.begin(JOB).unwrap();
    let (_, fresh) = run(&data, &Limits::default(), &[], &[2]);
    doc.replay(&Record::of(&[Event::Read(obj(2).into())]))
        .unwrap();
    assert_eq!(tally(&seen(&doc)), tally(&fresh));
    assert!(doc.state.is_admitted(obj(2)));
    // Object 3's entry misses its object: `Malformed`, and the replay goes on to its next event.
    let before = seen(&doc).used;
    doc.replay(&Record::of(&[
        Event::Read(obj(3).into()),
        Event::Checked(5),
    ]))
    .unwrap();
    assert!(seen(&doc).used >= before + 5);
    assert!(!doc.state.is_admitted(obj(3)));
    // A limit is final: the replay stops there, and the read after it is not made.
    let four = ObjRef {
        num: 4,
        generation: 0,
    };
    assert_eq!(
        doc.replay(&Record::of(&[
            Event::Checked(usize::MAX / 2),
            Event::Read(four.into())
        ])),
        Err(SyntaxError::LimitExceeded("bytes lexed per job"))
    );
    assert!(!doc.state.is_admitted(four) && !doc.state.is_cached(four));
    assert_eq!(doc.state.budget().frames(), 0);
}

/// Events merge only where no outcome changes: bytes add up until a check, which takes them
/// and joins the check just before them; a check with no bytes since the last check adds
/// nothing; objects add up and kinds join when nothing lies between; any other event comes
/// after the bytes lexed before it; and bytes left at the end are the last event.
#[test]
fn a_record_merges_only_what_no_check_tells_apart() {
    let budget = LexBudget::new(0, &limits(usize::MAX / 2, usize::MAX / 2));
    budget.begin_frame(true).unwrap();
    budget.charge(3);
    budget.check().unwrap();
    budget.charge(2);
    budget.check().unwrap();
    budget.check().unwrap();
    budget.charge_object().unwrap();
    budget.charge_object().unwrap();
    budget.check().unwrap();
    budget.note(Tolerance::NameEscape);
    budget.note(Tolerance::RepeatedKey);
    budget.charge(4);
    budget.charge_object().unwrap();
    let mark = budget.mark().unwrap();
    budget.take_back(mark, |_| {});
    budget.charge(1);
    let record = budget.end_frame().unwrap();
    let kinds = Tolerances::NONE
        .with(Tolerance::NameEscape)
        .with(Tolerance::RepeatedKey);
    assert_eq!(
        record.events(),
        [
            Event::Checked(5),
            Event::Objects(2),
            Event::Checked(0),
            Event::Noted(kinds),
            Event::Lexed(4),
            Event::Objects(1),
            Event::Mark,
            Event::TakeBack(0),
            Event::Lexed(1),
        ]
    );
    assert_eq!(budget.frames(), 0);
    // A replay's frame keeps nothing.
    budget.begin_frame(false).unwrap();
    budget.charge(7);
    budget.check().unwrap();
    assert_eq!(budget.end_frame().unwrap(), Record::default());
}

/// Every read ends the productions it began: a hit, a miss, a null reference, a read whose
/// entry misses its object and a read stopped by a limit.
#[test]
fn every_read_ends_its_productions() {
    let data = file(
        &[b"<< /Type /Catalog >>", b"[1 2 3]", b"/A", b"null"],
        Some(3),
    );
    let doc = XrefDocument::parse(&data, &limits(200, 1000), crate::nd()).expect("opens");
    for n in [2, 2, 9, 3] {
        let _ = doc.resolve(obj(n));
        assert_eq!(doc.state.budget().frames(), 0, "{n}");
    }
    let big = file(
        &[
            b"<< /Type /Catalog >>",
            &[&b"["[..], &b"7 ".repeat(200), b"]"].concat(),
        ],
        None,
    );
    let doc = XrefDocument::parse(&big, &limits(300, 1000), crate::nd()).expect("opens");
    assert_eq!(
        doc.resolve(obj(2)).map(|_| ()),
        Err(SyntaxError::LimitExceeded("bytes lexed per job"))
    );
    assert_eq!(doc.state.budget().frames(), 0);
}

/// R1.1 of PR #1388: a kind noted per byte (each invalid escape of a name) is recorded once
/// per frame, so a name's record stays a few events and an array's about two per value (a
/// check and an object), and the hit still charges and reports what the miss does.
#[test]
fn a_kind_noted_again_is_recorded_once() {
    let name = [&b"/a"[..], &b"#g".repeat(1000)].concat();
    let array = [&b"["[..], &b"/#g ".repeat(1000), b"]"].concat();
    for (body, most) in [(name, 6), (array, 2007)] {
        let data = file(&[b"<< /Type /Catalog >>", &body], None);
        let (_, cold) = run(&data, &Limits::default(), &[], &[2]);
        let (_, hit) = run(&data, &Limits::default(), &[2], &[2]);
        assert_eq!(tally(&hit), tally(&cold));
        assert!(cold.recovery.tolerances().contains(Tolerance::NameEscape));
        let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
        doc.resolve(obj(2)).unwrap();
        let entry = doc.state.cached(obj(2)).expect("cached");
        let events = entry.record().events();
        assert!(events.len() <= most, "{}", events.len());
        let noted = events
            .iter()
            .filter(|e| matches!(e, Event::Noted(_)))
            .count();
        assert_eq!(noted, 1);
    }
}

/// R1.3 of PR #1388: a restore (the one after `NeedData`) puts the admitted set and its total
/// back, so the rerun replays a hit again and charges what the first run did.
#[test]
fn a_restore_takes_back_the_jobs_admissions() {
    let data = mixed();
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.begin(WARM).unwrap();
    doc.resolve(obj(2)).unwrap();
    doc.end();
    doc.begin(JOB).unwrap();
    doc.resolve(obj(2)).unwrap();
    let first = tally(&seen(&doc));
    assert!(doc.state.is_admitted(obj(2)) && doc.state.admitted_total() > 0);
    assert_eq!(doc.state.budget().admissions(), 1);
    doc.restore().unwrap();
    assert!(!doc.state.is_admitted(obj(2)));
    assert_eq!(doc.state.admitted_total(), 0);
    // R1.5 of PR #1450: the admission order goes back with the set.
    assert_eq!(doc.state.budget().admissions(), 0);
    doc.resolve(obj(2)).unwrap();
    assert_eq!(tally(&seen(&doc)), first, "the rerun replays the hit again");
    assert_eq!(doc.state.budget().admissions(), 1);
    assert!(first.0 > 0);
}

/// R1.4 of PR #1388: a stream whose indirect `/Length` entry misses its object sets the rebuild
/// trigger when produced, and its hit sets it again by replaying the missed-entry event.
#[test]
fn a_hit_sets_the_missed_entry_its_production_set() {
    let stream: &[u8] = b"<< /Length 3 0 R >>\nstream\nabc\nendstream";
    let data = file_before(&[b"<< /Type /Catalog >>", stream, b"3"], &[0, 0, 9]);
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.begin(WARM).unwrap();
    doc.resolve(obj(2)).unwrap();
    doc.end();
    assert!(doc.state.missed(), "the production missed object 3");
    doc.state.set_missed(false);
    doc.begin(JOB).unwrap();
    doc.resolve(obj(2)).unwrap();
    assert!(doc.state.missed(), "the hit replays the miss");
}

/// R2.1 and S2.1 of PR #1388: a kind noted, taken back and noted again is recorded again after
/// the take-back, so a replay ends with the kind its production ended with.
#[test]
fn a_kind_noted_after_a_take_back_is_recorded_again() {
    let budget = LexBudget::new(0, &limits(usize::MAX / 2, usize::MAX / 2));
    budget.begin_frame(true).unwrap();
    let mark = budget.mark().unwrap();
    budget.note(Tolerance::NameEscape);
    budget.note(Tolerance::NameEscape);
    budget.take_back(mark, |_| {});
    budget.note(Tolerance::NameEscape);
    let record = budget.end_frame().unwrap();
    let kind = Tolerances::NONE.with(Tolerance::NameEscape);
    assert_eq!(
        record.events(),
        [
            Event::Mark,
            Event::Noted(kind),
            Event::TakeBack(0),
            Event::Noted(kind)
        ]
    );
    // Its replay ends with the kind noted, as the production did.
    let data = mixed();
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.begin(JOB).unwrap();
    doc.replay(&record).unwrap();
    assert!(doc.recovery().tolerances().contains(Tolerance::NameEscape));
}

/// S2.2 of PR #1388: a restore goes back to the last commit point, keeping what the job
/// admitted before it and taking back what it admitted after.
#[test]
fn a_restore_keeps_the_admissions_before_its_commit_point() {
    let data = mixed();
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.begin(WARM).unwrap();
    doc.resolve(obj(2)).unwrap();
    doc.resolve(obj(5)).unwrap();
    doc.end();
    doc.begin(JOB).unwrap();
    doc.resolve(obj(2)).unwrap();
    let committed = doc.state.admitted_total();
    assert!(committed > 0);
    doc.commit();
    let at_commit = tally(&seen(&doc));
    doc.resolve(obj(5)).unwrap();
    assert!(doc.state.admitted_total() > committed);
    doc.restore().unwrap();
    assert!(doc.state.is_admitted(obj(2)) && !doc.state.is_admitted(obj(5)));
    assert_eq!(doc.state.admitted_total(), committed);
    assert_eq!(tally(&seen(&doc)), at_commit);
    // The rerun: 2 stays free, 5 is replayed again.
    doc.resolve(obj(2)).unwrap();
    assert_eq!(tally(&seen(&doc)), at_commit);
    doc.resolve(obj(5)).unwrap();
    assert!(seen(&doc).used > at_commit.0);
}

/// The object stream of `objects` with `extra` added to its dictionary, as object 1, object 2
/// `two`, and a type 2 entry for each object (#1238's cases).
pub(super) fn compressed_file(objects: &[(u32, &str)], extra: &str, two: &str) -> Vec<u8> {
    let (dict, body) = crate::objstm_tests::objstm(objects);
    let rows: Vec<(u32, u32, u32)> = (0u32..)
        .zip(objects)
        .map(|(i, (num, _))| (*num, 1, i))
        .collect();
    crate::objstm_tests::file(&format!("{dict}{extra}"), &body, two, &rows)
}

/// #1238: a compressed object produced in a job where its object stream's table was already
/// admitted (another compressed object read it first) names the table by a value-read event, so
/// its hit in a later job that never read the table replays the table's record and gives the
/// fresh replica's tally (part 1 recorded no table event there and charged less).
#[test]
fn a_compressed_hit_replays_the_table_another_object_read() {
    let data = compressed_file(&crate::objstm_tests::USUAL, "", "null");
    let l = Limits::default();
    let (fresh, cold) = run(&data, &l, &[], &[5]);
    let (warm, hit) = run(&data, &l, &[4, 5], &[5]);
    assert_eq!(fresh, warm);
    assert_eq!(tally(&hit), tally(&cold));
}

/// #1238 (the R4.5 row of ADR 0046's table, without eviction): a compressed object cached by an
/// earlier job whose table wasn't cached (the table didn't fit, the object's entry did) is read
/// on a warm replica: its hit produces the table again, so the job gives the fresh replica's
/// value and tally.
#[test]
fn a_compressed_hit_whose_table_is_not_cached_produces_it_again() {
    let data = compressed_file(&crate::objstm_tests::USUAL, "", "null");
    let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.resolve(obj(4)).unwrap();
    let table = doc.objstm_cost(1).expect("cached");
    let four = doc.state.cached(obj(4)).expect("cached").cost();
    assert!(four < table);
    let l = Limits {
        max_retained_bytes_per_document: four,
        ..Limits::default()
    };
    let mut doc = XrefDocument::parse(&data, &l, crate::nd()).expect("opens");
    doc.begin(WARM).unwrap();
    doc.resolve(obj(4)).unwrap();
    doc.end();
    assert!(doc.state.is_cached(obj(4)) && !doc.state.is_cached(Key::Table(1)));
    let (fresh, cold) = run(&data, &l, &[], &[4]);
    let (warm, hit) = run(&data, &l, &[4], &[4]);
    assert_eq!(fresh, warm);
    assert_eq!(tally(&hit), tally(&cold));
    // A hit that read no table would lex only the object's slot: what 4 adds after 5 read the
    // table in the same job.
    let d = Limits::default();
    let slot = run(&data, &d, &[], &[5, 4]).1.used - run(&data, &d, &[], &[5]).1.used;
    assert!(hit.used - run(&data, &l, &[], &[]).1.used > slot);
}

/// #1238: a stream whose compressed `/Length` (object 4, `/Foo`) is not an integer takes back
/// what the length's read noted (R2.1 of PR #1069) and the admission of the object stream's
/// table that read made, so a later compressed resolve in the job (object 5) replays the
/// table's record and notes its kind (`NameEscape`, from its dictionary) again, on a fresh
/// replica and on a warm one. Without the admission's take-back, 5 would find the table admitted
/// and note nothing.
#[test]
fn a_taken_back_length_read_takes_back_its_tables_admission() {
    let data = compressed_file(
        &[(4, "/Foo"), (5, "(x)")],
        " /Pad#zz 1",
        "<< /Length 4 0 R >>\nstream\nabc\nendstream",
    );
    let l = Limits::default();
    let (_, two) = run(&data, &l, &[], &[2]);
    assert!(!two.recovery.tolerances().contains(Tolerance::NameEscape));
    let (fresh, cold) = run(&data, &l, &[], &[2, 5]);
    assert!(cold.recovery.tolerances().contains(Tolerance::NameEscape));
    let (warm, hit) = run(&data, &l, &[2, 5], &[2, 5]);
    assert_eq!(fresh, warm);
    assert_eq!(tally(&hit), tally(&cold));
}
