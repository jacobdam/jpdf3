//! The overlap check on outer reads (ADR 0046 point 6, task 2 part 4, #1240;
//! specs/core/resolve-cache.md item 5): the spans are the job's, no production checks one, and
//! a read that fails the check puts the tally's spans, kinds and admissions back and keeps its
//! charges. A child of `xref`, so it can read the tally.

use std::sync::Arc;

use super::XrefDocument;
use crate::doc_state::Operation;
use crate::doc_state_tests::{Seen, obj, seen};
use crate::recovery::Tolerance;
use crate::{Limits, Object, SyntaxError};

const WARM: Operation = Operation::new(2);
const JOB: Operation = Operation::new(3);

/// The R1.1 and R2.2 cases of PR #1069. Object 1 is the catalog; 2 is a stream `S` whose
/// `/Length` is `7 0 R` (12) and whose data holds an early `endstream`, so only the length
/// read gives its 12 bytes (a recovered length gives 3); 9 is an array holding a name with an
/// invalid escape (a kind noted) and a string, and 7's entry points inside that string, at
/// `7 0 obj 12 endobj`. Objects 3 to 6 and 8 are free. The offsets of 7 and 9.
fn fixture() -> (Vec<u8>, usize, usize) {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = out.len();
    out.extend(b"1 0 obj\n<< /Type /Catalog >>\nendobj\n");
    let two = out.len();
    out.extend(b"2 0 obj\n<< /Length 7 0 R >>\nstream\nab endstream\nendstream\nendobj\n");
    let nine = out.len();
    out.extend(b"9 0 obj\n[/A#zz (x ");
    let seven = out.len();
    out.extend(b"7 0 obj 12 endobj y)]\nendobj\n");
    let xref_at = out.len();
    out.extend(b"xref\n0 10\n0000000000 65535 f\r\n");
    for n in 1..10 {
        let entry = match n {
            1 => format!("{one:010} 00000 n\r\n"),
            2 => format!("{two:010} 00000 n\r\n"),
            7 => format!("{seven:010} 00000 n\r\n"),
            9 => format!("{nine:010} 00000 n\r\n"),
            _ => "0000000000 00001 f\r\n".to_string(),
        };
        out.extend(entry.as_bytes());
    }
    out.extend(
        format!("trailer\n<< /Size 10 /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
    );
    (out, seven, nine)
}

fn overlap(at: usize) -> SyntaxError {
    SyntaxError::Malformed {
        what: "indirect objects overlap",
        offset: at,
    }
}

type Got = Result<Arc<Object>, SyntaxError>;

/// What the job `JOB` gets from each of `reads`, in order, on a replica where the job `WARM`
/// first resolved each of `warm` (none: a fresh one), with its tally after them.
fn run(data: &[u8], warm: &[u32], reads: &[u32]) -> (Vec<Got>, Seen) {
    let mut doc = XrefDocument::parse(data, &Limits::default(), crate::nd()).expect("opens");
    if !warm.is_empty() {
        doc.begin(WARM).unwrap();
        for n in warm {
            doc.resolve(obj(*n)).expect("the warm job reads it");
        }
        doc.end();
    }
    doc.begin(JOB).unwrap();
    let got = reads.iter().map(|n| doc.resolve(obj(*n))).collect();
    (got, seen(&doc))
}

/// S alone, and 9 then S, read S with its length 12 and keep no missed entry: the length's read
/// appends no span event and no production checks one, so 7 lying inside 9 changes nothing for S. 9, then S, then 7 is
/// the overlap at 7's offset. Each gives the same results and tally on a fresh replica and on
/// warm ones (an earlier job read S and 9, or 7 and S, so S, 9 and 7's values are cached).
#[test]
fn a_length_inside_a_string_reads_the_same_in_every_order_and_on_every_replica() {
    let (data, seven, _) = fixture();
    let stream_len = |got: &Got| match got.as_deref() {
        Ok(Object::Stream(st)) => Some(st.data.len()),
        _ => None,
    };
    for reads in [&[2][..], &[9, 2], &[9, 2, 7]] {
        let (fresh, tally) = run(&data, &[], reads);
        let i = reads.iter().position(|n| *n == 2).expect("S is read");
        assert_eq!(stream_len(&fresh[i]), Some(12), "{reads:?}");
        let kinds = tally.recovery.tolerances();
        assert!(
            !kinds.contains(Tolerance::StreamLengthRecovered),
            "{reads:?}"
        );
        if reads.len() == 3 {
            assert_eq!(fresh[2], Err(overlap(seven)));
            assert!(tally.missed, "7 starts inside 9: a missed entry");
        } else {
            assert!(fresh.iter().all(Result::is_ok), "{reads:?}");
            assert!(!tally.missed, "{reads:?}: a /Length read checks no span");
        }
        for warm in [&[2, 9][..], &[7, 2]] {
            let (got, warm_tally) = run(&data, warm, reads);
            assert_eq!(got, fresh, "{reads:?} after {warm:?}");
            assert_eq!(
                (
                    warm_tally.used,
                    warm_tally.objects,
                    warm_tally.spans.clone()
                ),
                (tally.used, tally.objects, tally.spans.clone()),
                "{reads:?} after {warm:?}"
            );
            assert_eq!(
                warm_tally.recovery.tolerances(),
                tally.recovery.tolerances()
            );
        }
    }
}

/// Spans are the job's: 9 read in one job and 7 in the next is no overlap, while the two in one
/// job are, in either order (7 after 9 starts inside it, 9 after 7 covers its start). A read
/// with no job in progress counts on in the last job's tally, as every tally count does.
#[test]
fn objects_only_different_jobs_read_are_not_checked_against_each_other() {
    let (data, seven, nine) = fixture();
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.begin(WARM).unwrap();
    doc.resolve(obj(9)).unwrap();
    doc.end();
    doc.begin(JOB).unwrap();
    assert_eq!(doc.resolve(obj(7)).as_deref(), Ok(&Object::Integer(12)));
    assert!(!doc.missed_entry());
    let (got, tally) = run(&data, &[], &[9, 7]);
    assert_eq!(got[1], Err(overlap(seven)));
    assert!(tally.missed);
    let (got, tally) = run(&data, &[], &[7, 9]);
    assert_eq!(got[1], Err(overlap(nine)));
    assert!(!tally.missed, "9's start is in no span: it covers 7's");
    doc.end();
    assert_eq!(doc.resolve(obj(9)).map(|_| ()), Err(overlap(nine)));
}

/// A read that fails the check after its production (9 after 7: it covers 7's start) puts the
/// tally's spans, kinds and admissions back to the read's start and keeps its charges (ADR 0046
/// point 6). Its value stays cached, unadmitted, so the next read of 9 replays its record:
/// it charges the same again, notes the kind again and fails the same way.
#[test]
fn a_failed_outer_read_restores_the_tally_and_keeps_its_charges() {
    let (data, _, nine) = fixture();
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.begin(JOB).unwrap();
    doc.resolve(obj(7)).unwrap();
    let mut before = seen(&doc);
    assert!(!before.recovery.tolerances().contains(Tolerance::NameEscape));
    let mut charged = Vec::new();
    for _ in 0..2 {
        assert_eq!(doc.resolve(obj(9)).map(|_| ()), Err(overlap(nine)));
        let after = seen(&doc);
        assert_eq!(after.spans, before.spans);
        assert_eq!(after.admitted, before.admitted);
        assert_eq!(after.recovery.tolerances(), before.recovery.tolerances());
        assert!(after.objects > before.objects);
        charged.extend([after.used - before.used, after.objects - before.objects]);
        assert!(doc.state.is_cached(obj(9)) && !doc.state.is_admitted(obj(9)));
        before = after;
    }
    assert!(charged[0] > 0);
    assert_eq!(
        charged[..2],
        charged[2..],
        "the replay charges what the parse did"
    );
    // The kind was noted on the way: a job that reads 9 alone keeps it.
    let (got, tally) = run(&data, &[], &[9]);
    assert!(got[0].is_ok());
    assert!(tally.recovery.tolerances().contains(Tolerance::NameEscape));
}

/// An in-use object whose offset lies inside a span the job checked (7 after 9) is refused
/// before its production: the read lexes nothing and builds nothing, and keeps the missed entry
/// (specs/core/rebuild.md item 1). On a warm replica, where 7 is cached, the same.
#[test]
fn an_offset_inside_a_checked_span_is_refused_before_its_parse() {
    let (data, seven, _) = fixture();
    for warm in [&[][..], &[7]] {
        let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
        if !warm.is_empty() {
            doc.begin(WARM).unwrap();
            doc.resolve(obj(7)).unwrap();
            doc.end();
        }
        doc.begin(JOB).unwrap();
        doc.resolve(obj(9)).unwrap();
        let before = seen(&doc);
        assert!(!before.missed);
        assert_eq!(doc.resolve(obj(7)).map(|_| ()), Err(overlap(seven)));
        let after = seen(&doc);
        assert_eq!((after.used, after.objects), (before.used, before.objects));
        assert_eq!(after.spans, before.spans);
        assert!(after.missed && doc.missed_entry(), "{warm:?}");
    }
}

/// The rebuild decision drops the tally's spans with the cache (ADR 0046 point 5): the
/// rebuilt view reads 9 again with no span of the view it replaced, and has no sections.
#[test]
fn the_rebuild_decision_empties_the_tallys_spans() {
    let (data, seven, _) = fixture();
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.begin(JOB).unwrap();
    doc.resolve(obj(9)).unwrap();
    assert_eq!(doc.resolve(obj(7)).map(|_| ()), Err(overlap(seven)));
    assert!(!seen(&doc).spans.is_empty());
    let rebuilt = doc.rebuild_used_entry().expect("rebuilds").expect("a root");
    assert_eq!(rebuilt.read_state().1, 0);
    assert!(seen(&rebuilt).spans.is_empty());
}

/// The check itself, on span events put in by hand (no read appends two today: an in-use
/// object's production appends its own, a compressed one's its object stream's): each is
/// checked in order against the sections, the tally's spans and those the same check added; a
/// span at the start of one there passes and adds nothing; at the first overlap every span the
/// check added is taken back, and the list is left empty either way.
#[test]
fn the_check_takes_back_what_it_added_at_the_first_overlap() {
    let (data, _, _) = fixture();
    let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    let (at, end) = doc
        .state
        .sections()
        .iter()
        .next()
        .map(|(a, e)| (*a, *e))
        .expect("the section's span");
    let budget = doc.state.budget();
    for (a, b) in [(10, 20), (10, 25), (30, 40)] {
        budget.span(a, b).unwrap();
    }
    assert_eq!(doc.check_spans(), Ok(()));
    let spans = |d: &XrefDocument| d.state.spans().clone();
    assert_eq!(
        spans(&doc),
        [(10, 20), (30, 40)].into(),
        "the same start adds nothing"
    );
    // Touching spans pass: one ending where another starts, one starting where another ends;
    // a section's own start adds nothing. One byte more either way overlaps.
    for (a, b) in [(20, 30), (5, 10), (40, 41), (at, end)] {
        budget.span(a, b).unwrap();
    }
    assert_eq!(doc.check_spans(), Ok(()));
    assert_eq!(
        spans(&doc),
        [(5, 10), (10, 20), (20, 30), (30, 40), (40, 41)].into()
    );
    // Around 60..70: ending one byte past its start, or starting one byte before its end,
    // overlaps; ending at its start, or starting at its end, doesn't.
    budget.span(60, 70).unwrap();
    assert_eq!(doc.check_spans(), Ok(()));
    for (a, b, ok) in [
        (50, 61, false),
        (69, 75, false),
        (50, 60, true),
        (70, 75, true),
    ] {
        budget.span(a, b).unwrap();
        let want = if ok { Ok(()) } else { Err(overlap(a)) };
        assert_eq!(doc.check_spans(), want, "{a}..{b}");
    }
    doc.state.set_missed(false);
    let before = spans(&doc);
    assert_eq!(before.len(), 8);
    for (a, b) in [(80, 90), (10, 15), (35, 45)] {
        budget.span(a, b).unwrap();
    }
    assert_eq!(doc.check_spans(), Err(overlap(35)));
    assert_eq!(spans(&doc), before, "80 taken back");
    assert_eq!(budget.unchecked(), 0);
    assert!(doc.state.missed(), "35 starts inside 30..40");
    doc.state.set_missed(false);
    budget.span(70, at.saturating_add(1)).unwrap();
    assert_eq!(doc.check_spans(), Err(overlap(70)), "covers {at}..{end}");
    assert!(!doc.state.missed(), "70 starts in no span");
    budget.span(at.saturating_add(1), end).unwrap();
    assert_eq!(
        doc.check_spans(),
        Err(overlap(at.saturating_add(1))),
        "inside a section"
    );
    assert!(doc.state.missed(), "starts inside a section");
    assert_eq!(spans(&doc), before);
}

/// A read made inside a production is no outer read: it checks nothing and adds no span, and
/// its span event waits for the outer read's check (ADR 0046 point 6). Object 7 read inside a
/// production after 9 is not refused; the check of the outer read finds it.
#[test]
fn a_read_inside_a_production_checks_no_span() {
    let (data, seven, _) = fixture();
    let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.resolve(obj(9)).unwrap();
    let before = doc.state.spans().clone();
    let budget = doc.state.budget();
    budget.begin_frame(true).unwrap();
    let inner = doc.read_key(crate::doc_state::Key::Object(obj(7)));
    assert!(inner.is_ok());
    assert_eq!(budget.unchecked(), 1);
    assert_eq!(*doc.state.spans(), before);
    budget.drop_frame();
    assert_eq!(doc.check_spans(), Err(overlap(seven)));
}

/// An entry pointing inside the trailer `open` read (a string there holding `2 0 obj 3
/// endobj`) is refused before its parse, as one inside an object the job read is: the
/// sections' spans are checked first too, in every job.
#[test]
fn an_offset_inside_a_section_is_refused_before_its_parse() {
    let mut data = b"%PDF-1.7\n".to_vec();
    let one = data.len();
    data.extend(b"1 0 obj\n<< /Type /Catalog >>\nendobj\n");
    let xref_at = data.len();
    let head = "xref\n0 3\n0000000000 65535 f\r\n";
    let trailer = "trailer\n<< /Size 3 /Root 1 0 R /Foo (";
    let two = xref_at + head.len() + 2 * 20 + trailer.len();
    data.extend(head.as_bytes());
    data.extend(format!("{one:010} 00000 n\r\n{two:010} 00000 n\r\n").as_bytes());
    data.extend(trailer.as_bytes());
    data.extend(format!("2 0 obj 3 endobj) >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    assert!(data[two..].starts_with(b"2 0 obj"));
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    for job in [WARM, JOB] {
        doc.begin(job).unwrap();
        let before = seen(&doc);
        assert_eq!(doc.resolve(obj(2)).map(|_| ()), Err(overlap(two)));
        let after = seen(&doc);
        assert_eq!((after.used, after.objects), (before.used, before.objects));
        assert!(after.missed);
        doc.end();
    }
}
