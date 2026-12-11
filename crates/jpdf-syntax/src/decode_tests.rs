//! The decoder seam (ADR 0049 task 1, Verification; specs/core/xref.md, Filtered
//! cross-reference streams): a fake [`StreamDecoder`] that records its arguments and decodes a
//! `/Filter /Fake` stream by taking a prefix off its raw bytes, or fails with a chosen error,
//! through the chain read at a section offset and at an `/XRefStm`; the document's one decode
//! budget; `NoDecoder`.

use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use super::{NoDecoder, StreamDecoder, StreamKind};
use crate::doc_state::{DecodeBudget, DocState, LexBudget};
use crate::xref::chain_with_decoder;
use crate::xref_stream_tests::{
    CATALOG, obj, put, put_stream, put_table, records, recs, stream_at, stream_file, tail,
};
use crate::{
    CHUNK, Cancel, Dict, FileBytes, Limits, Object, Operation, SyntaxError, Tolerance, Tolerances,
    XrefDocument, objstm, xref_stream,
};

/// What the fake was called with.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Call {
    kind: StreamKind,
    /// The dictionary's `/Filter`.
    filter: Option<Object>,
    raw: Vec<u8>,
    offset: usize,
    limits: Limits,
    /// What the budget it was handed had left.
    remaining: u64,
}

/// Decodes by taking [`PREFIX`] off the raw bytes (`Malformed` without it), charging the
/// decoded length to the budget it is handed and refusing (charging what is left) a stream past
/// it; or fails with `fail`, charging `charge` first. A reader that read the raw bytes as the
/// records would misread every file here.
#[derive(Debug, Clone)]
pub(crate) struct Fake {
    fail: Option<SyntaxError>,
    charge: usize,
    calls: Arc<Mutex<Vec<Call>>>,
}

impl Fake {
    pub(crate) fn identity() -> Self {
        Self {
            fail: None,
            charge: 0,
            calls: Arc::default(),
        }
    }

    fn failing(e: SyntaxError, charge: usize) -> Self {
        Self {
            fail: Some(e),
            ..Self::identity()
        }
        .charging(charge)
    }

    fn charging(self, charge: usize) -> Self {
        Self { charge, ..self }
    }

    pub(crate) fn calls(&self) -> Vec<Call> {
        self.calls.lock().unwrap().clone()
    }

    pub(crate) fn boxed(&self) -> Box<dyn StreamDecoder> {
        Box::new(self.clone())
    }
}

impl StreamDecoder for Fake {
    fn decode(
        &self,
        kind: StreamKind,
        dict: &Dict,
        raw: &[u8],
        offset: usize,
        limits: &Limits,
        budget: &DecodeBudget,
    ) -> Result<Vec<u8>, SyntaxError> {
        self.calls.lock().unwrap().push(Call {
            kind,
            filter: dict.get(b"Filter").cloned(),
            raw: raw.to_vec(),
            offset,
            limits: limits.clone(),
            remaining: budget.remaining(),
        });
        if let Some(e) = &self.fail {
            budget.charge(self.charge);
            return Err(e.clone());
        }
        let Some(decoded) = raw.strip_prefix(PREFIX) else {
            return Err(SyntaxError::Malformed {
                what: "fake: no prefix",
                offset,
            });
        };
        let left = budget.remaining();
        if u(decoded.len()) > left {
            budget.charge(usize::try_from(left).unwrap_or(usize::MAX));
            return Err(PER_JOB);
        }
        budget.charge(decoded.len());
        Ok(decoded.to_vec())
    }
}

const PER_JOB: SyntaxError = SyntaxError::LimitExceeded("decoded bytes per job");
pub(crate) const FAKE: &str = "/Filter /Fake";
/// What the fake takes off the raw bytes.
const PREFIX: &[u8] = b"fake:";

/// `data` as the fake's raw bytes when `dict` names it, else as it is.
pub(crate) fn encode(dict: &str, data: Vec<u8>) -> Vec<u8> {
    if dict.contains("/Fake") {
        [PREFIX, &data].concat()
    } else {
        data
    }
}

fn u(n: usize) -> u64 {
    u64::try_from(n).unwrap()
}

fn limits_per_job(max: usize) -> Limits {
    Limits {
        max_decoded_bytes_per_job: u(max),
        ..Limits::default()
    }
}

fn parse_with(data: &[u8], limits: &Limits, fake: &Fake) -> Result<XrefDocument, SyntaxError> {
    XrefDocument::parse(data, limits, fake.boxed())
}

fn value(doc: &XrefDocument, num: u32) -> Option<Object> {
    doc.resolve(obj(num)).ok().map(|v| (*v).clone())
}

/// The one-section file of `usual` with `dict`: objects 1 (the catalog) and 2 (`(two)`), its
/// stream 3, whose records are followed by `extra` bytes; and the stream's decoded data.
fn single_with(dict: &str, extra: usize) -> (Vec<u8>, Vec<u8>) {
    let data = |offsets: &[usize], at: usize| {
        let mut d = records(offsets, at);
        d.resize(d.len().saturating_add(extra), 0);
        d
    };
    let dict = format!("/Size 4 /W [1 4 1] {dict}");
    let file = stream_file(&[CATALOG, b"(two)"], &dict, |o, at| {
        encode(&dict, data(o, at))
    });
    let at = stream_at(&file);
    let two = file.windows(7).position(|w| w == b"2 0 obj").unwrap();
    let one = file.windows(7).position(|w| w == b"1 0 obj").unwrap();
    (file, data(&[one, two], at))
}

fn single(dict: &str) -> (Vec<u8>, Vec<u8>) {
    single_with(dict, 0)
}

/// A hybrid file: the table lists the catalog (1); its `/XRefStm` stream (3, `stream_dict`
/// added) lists object 2 and itself.
fn hybrid(stream_dict: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let two = put(&mut out, 2, b"(two)");
    let at = out.len();
    let d = encode(stream_dict, recs(&[(1, two, 0), (1, at, 0)]));
    put_stream(
        &mut out,
        3,
        &format!("/Size 4 /W [1 4 1] /Index [2 2] {stream_dict}"),
        &d,
    );
    let trailer = format!("/Size 4 /Root 1 0 R /XRefStm {at}");
    let table = put_table(&mut out, 0, &[one], b"", &trailer);
    tail(&mut out, table);
    out
}

/// Two stream sections, both `/Filter /Fake`: the older (3) lists objects 0 to 3 (24 bytes of
/// records), the newest (4, `/Prev` the older) lists itself (6 bytes).
fn two_streams() -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let two = put(&mut out, 2, b"(two)");
    let older = out.len();
    let d = encode(
        FAKE,
        recs(&[(0, 0, 255), (1, one, 0), (1, two, 0), (1, older, 0)]),
    );
    put_stream(&mut out, 3, &format!("/Size 4 /W [1 4 1] {FAKE}"), &d);
    let newest = out.len();
    let d = encode(FAKE, recs(&[(1, newest, 0)]));
    let dict = format!("/Size 5 /W [1 4 1] /Index [4 1] /Prev {older} /Root 1 0 R {FAKE}");
    put_stream(&mut out, 4, &dict, &d);
    tail(&mut out, newest);
    out
}

/// The error kinds a decoder returns, each with a decode's charge before it.
fn errors() -> [SyntaxError; 6] {
    [
        SyntaxError::Malformed {
            what: "fake",
            offset: 5,
        },
        SyntaxError::Unsupported("fake"),
        SyntaxError::LimitExceeded("decoded bytes per stream"),
        PER_JOB,
        SyntaxError::LimitExceeded("memory"),
        SyntaxError::Cancelled,
    ]
}

/// A filtered section decodes through the decoder it was given, once, with the stream's kind,
/// dictionary, raw bytes, offset, the document's limits and its budget; the entries are read
/// from the decoded bytes, and the decode's charge stays in the document's budget.
#[test]
fn a_filtered_section_decodes_through_the_seam() {
    let (file, data) = single(FAKE);
    let l = Limits {
        max_decoded_bytes_per_stream: 1234,
        ..limits_per_job(1000)
    };
    let fake = Fake::identity();
    let doc = parse_with(&file, &l, &fake).expect("opens");
    assert_eq!(value(&doc, 2), Some(Object::String(b"two".to_vec())));
    assert_eq!(doc.recovery().tolerances(), Tolerances::NONE);
    assert_eq!(
        fake.calls(),
        [Call {
            kind: StreamKind::XrefStream,
            filter: Some(Object::Name(b"Fake".to_vec())),
            raw: encode(FAKE, data.clone()),
            offset: stream_at(&file),
            limits: l.clone(),
            remaining: 1000,
        }]
    );
    assert_eq!(doc.decode_remaining(), u(1000 - data.len()));
    // `open` hands the decoder and the limits on as `parse` does.
    let fake = Fake::identity();
    let Ok(crate::Opened::Plain(doc)) = XrefDocument::open(&file, &l, fake.boxed()) else {
        panic!("opens plain");
    };
    assert_eq!(value(&doc, 2), Some(Object::String(b"two".to_vec())));
    assert_eq!(doc.decode_remaining(), u(1000 - data.len()));
    let calls = fake.calls();
    assert_eq!(calls.len(), 1);
    assert_eq!(
        calls.first().map(|c| (&c.raw, &c.limits)),
        Some((&encode(FAKE, data.clone()), &l))
    );
    let fake = Fake::identity();
    // A `/Filter` array with a stage is filtered too; null and an empty array are not, and
    // are read as before, with no call.
    let (file, _) = single("/Filter [/Fake]");
    assert!(parse_with(&file, &Limits::default(), &fake).is_ok());
    assert_eq!(fake.calls().len(), 1);
    for unfiltered in ["", "/Filter null", "/Filter []"] {
        let (file, _) = single(unfiltered);
        let doc = parse_with(&file, &l, &fake).expect("opens");
        assert_eq!(doc.decode_remaining(), 1000, "{unfiltered:?}");
    }
    assert_eq!(fake.calls().len(), 1);
}

/// Bytes after the records of decoded data are malformed (no engine table measured them), as
/// they are for unfiltered data that the `/Length` doesn't span, while unfiltered data with a
/// `/Length` that spans them is read as `XrefStreamDataLong` (#1025).
#[test]
fn decoded_data_longer_than_its_records_is_malformed() {
    let l = Limits::default();
    let (file, _) = single_with(FAKE, 1);
    let too_long = SyntaxError::Malformed {
        what: "cross-reference stream data too long",
        offset: stream_at(&file),
    };
    assert_eq!(
        chain_with_decoder(&file, &l, &Fake::identity()),
        Err(too_long)
    );
    let (file, _) = single_with("", 1);
    let doc = parse_with(&file, &l, &Fake::identity()).expect("opens");
    let long = Tolerances::NONE.with(Tolerance::XrefStreamDataLong);
    assert_eq!(doc.recovery().tolerances(), long);
}

/// At a section offset every decode error is the section's, as it is (ADR 0049 point 6): the
/// chain read returns it; a `Malformed` one starts the rebuild, every other is final.
#[test]
fn a_decode_error_at_a_section_offset_is_the_sections() {
    let (file, _) = single(FAKE);
    let l = Limits::default();
    for e in errors() {
        let fake = Fake::failing(e.clone(), 3);
        assert_eq!(chain_with_decoder(&file, &l, &fake), Err(e.clone()));
        let opened = parse_with(&file, &l, &fake);
        if matches!(e, SyntaxError::Malformed { .. }) {
            let doc = opened.expect("rebuilt");
            assert_eq!(
                doc.recovery().rebuild(),
                Some(crate::RebuildCause::BadSection)
            );
            // The failed decode's charge stays: the rebuilt view keeps the budget.
            assert_eq!(doc.decode_remaining(), l.max_decoded_bytes_per_job - 3);
        } else {
            assert_eq!(opened.map(|_| ()), Err(e.clone()));
        }
        // A second open decodes again and fails the same way: nothing of the first was kept.
        assert_eq!(chain_with_decoder(&file, &l, &fake), Err(e.clone()));
        assert_eq!(fake.calls().len(), 3, "{e}");
    }
}

/// At an `/XRefStm`, a decode `Malformed` or `Unsupported` is a stream that can't be read: the
/// table is read alone (`XRefStmIgnored`) and the decode's charge stays. A limit, the memory
/// refusal included, and a cancel fail the open (ADR 0049 point 6).
#[test]
fn a_decode_error_at_an_xrefstm_is_ignored_only_when_it_cant_be_read() {
    let file = hybrid(FAKE);
    let l = Limits::default();
    let fake = Fake::identity();
    let doc = parse_with(&file, &l, &fake).expect("opens");
    assert_eq!(value(&doc, 2), Some(Object::String(b"two".to_vec())));
    assert_eq!(doc.recovery().tolerances(), Tolerances::NONE);
    assert_eq!(fake.calls().len(), 1);
    for e in errors() {
        let fake = Fake::failing(e.clone(), 3);
        let open = || {
            parse_with(&file, &l, &fake)
                .map(|doc| (value(&doc, 2), doc.recovery(), doc.decode_remaining()))
        };
        let opened = open();
        match e {
            SyntaxError::Malformed { .. } | SyntaxError::Unsupported(_) => {
                let ignored = Tolerances::NONE.with(Tolerance::XRefStmIgnored);
                let want = (
                    Some(Object::Null),
                    crate::Recovery::with_tolerances(ignored),
                    l.max_decoded_bytes_per_job - 3,
                );
                assert_eq!(opened, Ok(want), "{e}");
            }
            _ => assert_eq!(opened, Err(e.clone())),
        }
        // A second open decodes again and answers the same: nothing of the first was kept.
        assert_eq!(open(), opened, "{e}");
        assert_eq!(fake.calls().len(), 2, "{e}");
    }
}

/// The two decodes of one open charge one counter: the open passes with the budget at the sum
/// of both charges and fails one byte below it, at the second (older) stream, with what the
/// first left. A decoder handed a fresh budget per call passes both.
#[test]
fn two_decodes_in_one_open_share_the_documents_budget() {
    let file = two_streams();
    let fake = Fake::identity();
    let doc = parse_with(&file, &limits_per_job(30), &fake).expect("opens");
    assert_eq!(value(&doc, 2), Some(Object::String(b"two".to_vec())));
    assert_eq!(doc.decode_remaining(), 0);
    let remaining: Vec<u64> = fake.calls().iter().map(|c| c.remaining).collect();
    assert_eq!(remaining, [30, 24]);
    let fake = Fake::identity();
    assert_eq!(
        parse_with(&file, &limits_per_job(29), &fake).map(|_| ()),
        Err(PER_JOB)
    );
    let remaining: Vec<u64> = fake.calls().iter().map(|c| c.remaining).collect();
    assert_eq!(remaining, [29, 23]);
}

/// A rerun after `NeedData` charges no decode twice (ADR 0049 point 2; ADR 0045, Requirements
/// on future callers 2): the stream's raw bytes are read whole before the decode, so a missing
/// chunk in them is `NeedData` with no call and nothing charged, and the rerun after the supply
/// decodes once.
#[test]
fn a_starved_stream_is_need_data_before_its_decode() {
    // Chunk 0: the header and the catalog (1). The stream (2) starts in chunk 1 and its data,
    // over 2 × `CHUNK` bytes of records (all but the first two free), fills chunk 2. A comment
    // puts `startxref` past the chain read's 64 KiB window of chunk 2.
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    pad(&mut out);
    let at = out.len();
    let n = CHUNK.saturating_mul(2) / 6 + 1;
    let mut d = recs(&[(0, 0, 255), (1, one, 0), (1, at, 0)]);
    d.resize(n.saturating_mul(6), 0);
    let raw = encode(FAKE, d.clone());
    put_stream(
        &mut out,
        2,
        &format!("/Size {n} /W [1 4 1] /Root 1 0 R {FAKE}"),
        &raw,
    );
    pad(&mut out);
    pad(&mut out);
    tail(&mut out, at);
    assert_eq!(at / CHUNK, 1);
    assert!(out.len() - 64 * 1024 > 3 * CHUNK);
    let mut store = FileBytes::new(u(out.len()), &Limits::default()).unwrap();
    for (i, chunk) in out.chunks(CHUNK).enumerate() {
        if i != 2 {
            store.supply(i, chunk).unwrap();
        }
    }
    let fake = Fake::identity();
    let l = Limits::default();
    let failure = XrefDocument::parse_keeping(store, &l, Cancel::never(), fake.boxed())
        .expect_err("chunk 2 is missing");
    assert!(
        matches!(&failure.error, SyntaxError::NeedData(set) if set.as_slice() == [2]),
        "{failure:?}"
    );
    assert!(fake.calls().is_empty());
    let mut store = failure.bytes;
    store.supply(2, out.chunks(CHUNK).nth(2).unwrap()).unwrap();
    let doc = XrefDocument::parse_keeping(store, &l, Cancel::never(), fake.boxed()).unwrap();
    assert_eq!(fake.calls().len(), 1);
    assert_eq!(
        doc.decode_remaining(),
        l.max_decoded_bytes_per_job - u(d.len())
    );
}

/// A comment line that ends past the next chunk boundary.
fn pad(out: &mut Vec<u8>) {
    let next = out.len().div_ceil(CHUNK).max(1).saturating_mul(CHUNK);
    out.push(b'%');
    out.resize(next.saturating_add(1), b'x');
    out.push(b'\n');
}

/// `NoDecoder` answers by kind what the reader answered before the seam, and charges nothing.
#[test]
fn no_decoder_answers_each_kind_unsupported() {
    let l = Limits::default();
    let budget = DecodeBudget::new(&l);
    let dict = Dict::default();
    for (kind, want) in [
        (StreamKind::XrefStream, xref_stream::FILTERED),
        (StreamKind::ObjectStream, objstm::FILTERED),
    ] {
        assert_eq!(
            NoDecoder.decode(kind, &dict, b"x", 0, &l, &budget),
            Err(want)
        );
    }
    assert_eq!(budget.remaining(), l.max_decoded_bytes_per_job);
    assert_eq!(
        xref_stream::FILTERED,
        SyntaxError::Unsupported("filtered cross-reference streams")
    );
    assert_eq!(
        objstm::FILTERED,
        SyntaxError::Unsupported("filtered object streams")
    );
}

/// The budget: full at the per-job limit, charged down to 0 and never below, and cancelled by
/// its signal.
#[test]
fn the_budget_charges_down_to_zero() {
    let l = limits_per_job(10);
    let budget = DecodeBudget::new(&l);
    assert_eq!(budget.remaining(), 10);
    assert!(!budget.is_cancelled());
    budget.charge(4);
    assert_eq!(budget.remaining(), 6);
    budget.charge(6);
    assert_eq!(budget.remaining(), 0);
    budget.charge(1);
    assert_eq!(budget.remaining(), 0);
    let budget = DecodeBudget::new(&l);
    budget.charge(usize::MAX);
    assert_eq!(budget.remaining(), 0);
    let set = DecodeBudget::with_cancel(&l, Cancel::new(Arc::new(AtomicBool::new(true))));
    assert!(set.is_cancelled());
    assert_eq!(set.remaining(), 10);
}

/// The document's budget is a `DocState` counter (ADR 0049 point 2): a restore puts it back to
/// the operation's last commit point, `begin` of another operation leaves it (it is per
/// document until #1242), and the lexing budget's cancel signal is its signal too.
#[test]
fn the_documents_budget_is_restored_with_the_other_counters() {
    let l = limits_per_job(100);
    let mut lex = LexBudget::new(0, &l);
    assert!(!lex.decode().is_cancelled());
    lex.set_cancel(Cancel::new(Arc::new(AtomicBool::new(true))));
    assert!(lex.decode().is_cancelled());
    lex.set_cancel(Cancel::never());
    let mut state = DocState::new(lex, BTreeMap::new(), None);
    let decode = |s: &DocState| s.budget().decode().remaining();
    // Outside an operation a restore does nothing.
    state.budget().decode().charge(1);
    state.restore().unwrap();
    assert_eq!(decode(&state), 99);
    state.begin(Operation::new(1)).unwrap();
    state.budget().decode().charge(5);
    state.restore().unwrap();
    assert_eq!(decode(&state), 99);
    state.budget().decode().charge(5);
    state.commit();
    state.budget().decode().charge(3);
    state.restore().unwrap();
    assert_eq!(decode(&state), 94);
    state.budget().decode().charge(3);
    // `begin` of another operation cancels this one (back to 94), then leaves the counter.
    state.begin(Operation::new(2)).unwrap();
    assert_eq!(decode(&state), 94);
    state.end();
    state.budget().decode().charge(4);
    state.begin(Operation::new(3)).unwrap();
    assert_eq!(decode(&state), 90);
}

/// A starved older stream after a newer one decoded (ADR 0049 point 2; S1.2 of PR #1383): the
/// first run decodes the newest section, then is `NeedData` at the older one's data, before its
/// decode. The rerun after the supply starts the budget full again: its two decodes see what an
/// open with every chunk sees, and it opens at the exact sum of their charges and fails one
/// byte under it, as that open does.
#[test]
fn a_rerun_after_a_starved_second_stream_charges_each_decode_once() {
    // Chunk 0: the header and the catalog (1). The older stream (2) starts in chunk 1, and its
    // data, over 2 × `CHUNK` bytes of records, fills chunk 2. Two comments put the newest
    // stream (3, `/Prev` the older) and `startxref` past the 64 KiB window of chunk 2.
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    pad(&mut out);
    let older = out.len();
    let n = CHUNK.saturating_mul(2) / 6 + 1;
    let mut d = recs(&[(0, 0, 255), (1, one, 0), (1, older, 0)]);
    d.resize(n.saturating_mul(6), 0);
    put_stream(
        &mut out,
        2,
        &format!("/Size {n} /W [1 4 1] {FAKE}"),
        &encode(FAKE, d.clone()),
    );
    pad(&mut out);
    pad(&mut out);
    let newest = out.len();
    let size = n.saturating_add(1);
    let dict = format!("/Size {size} /W [1 4 1] /Index [{n} 1] /Prev {older} /Root 1 0 R {FAKE}");
    // Object `n`, listed only by the newest section, is that section's stream.
    put_stream(&mut out, n, &dict, &encode(FAKE, recs(&[(1, newest, 0)])));
    tail(&mut out, newest);
    assert_eq!(older / CHUNK, 1);
    assert!(newest.saturating_sub(64 * 1024) > 3 * CHUNK);
    let sum = d.len().saturating_add(6);
    for (budget, opens) in [(sum, true), (sum.saturating_sub(1), false)] {
        let l = limits_per_job(budget);
        let whole = Fake::identity();
        let want = parse_with(&out, &l, &whole).map(|doc| {
            (
                value(&doc, 2),
                newest_listed(&doc, n),
                doc.decode_remaining(),
            )
        });
        assert_eq!(want.is_ok(), opens, "{budget}");
        if let Ok((_, listed, _)) = &want {
            assert!(listed, "object {n} resolves through the newest section");
        }
        let mut store = FileBytes::new(u(out.len()), &l).unwrap();
        for (i, chunk) in out.chunks(CHUNK).enumerate() {
            if i != 2 {
                store.supply(i, chunk).unwrap();
            }
        }
        let fake = Fake::identity();
        let failure = XrefDocument::parse_keeping(store, &l, Cancel::never(), fake.boxed())
            .expect_err("chunk 2 is missing");
        assert!(
            matches!(&failure.error, SyntaxError::NeedData(set) if set.as_slice() == [2]),
            "{failure:?}"
        );
        let first: Vec<u64> = fake.calls().iter().map(|c| c.remaining).collect();
        assert_eq!(first, [u(budget)], "the newest section decoded first");
        let mut store = failure.bytes;
        store.supply(2, out.chunks(CHUNK).nth(2).unwrap()).unwrap();
        let rerun = Fake::identity();
        let got = XrefDocument::parse_keeping(store, &l, Cancel::never(), rerun.boxed())
            .map(|doc| {
                (
                    value(&doc, 2),
                    newest_listed(&doc, n),
                    doc.decode_remaining(),
                )
            })
            .map_err(|f| f.error);
        assert_eq!(got, want, "{budget}");
        let starts = |f: &Fake| f.calls().iter().map(|c| c.remaining).collect::<Vec<u64>>();
        assert_eq!(starts(&rerun), starts(&whole), "{budget}");
        assert_eq!(starts(&rerun), [u(budget), u(budget) - 6], "{budget}");
    }
}

/// `NoDecoder` answers a filtered section before its data is read (R1.1, S1.1 of PR #1383): a
/// section whose data lies in a missing chunk is `Unsupported`, not `NeedData`, and an
/// `/XRefStm` there is ignored with no chunk asked for, as before the seam.
#[test]
fn no_decoder_answers_before_the_data_is_read() {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    pad(&mut out);
    let at = out.len();
    let n = CHUNK.saturating_mul(2) / 6 + 1;
    let mut d = recs(&[(0, 0, 255), (1, one, 0), (1, at, 0)]);
    d.resize(n.saturating_mul(6), 0);
    put_stream(
        &mut out,
        2,
        &format!("/Size {n} /W [1 4 1] /Root 1 0 R {FAKE}"),
        &d,
    );
    pad(&mut out);
    pad(&mut out);
    let mut section = out.clone();
    tail(&mut section, at);
    let mut hybrid = out;
    let table = put_table(
        &mut hybrid,
        0,
        &[one],
        b"",
        &format!("/Size 2 /Root 1 0 R /XRefStm {at}"),
    );
    tail(&mut hybrid, table);
    let l = Limits::default();
    let starved = |data: &[u8]| {
        let mut store = FileBytes::new(u(data.len()), &l).unwrap();
        for (i, chunk) in data.chunks(CHUNK).enumerate() {
            if i != 2 {
                store.supply(i, chunk).unwrap();
            }
        }
        XrefDocument::parse_keeping(store, &l, Cancel::never(), Box::new(NoDecoder))
    };
    assert_eq!(
        starved(&section).map(|_| ()).map_err(|f| f.error),
        Err(xref_stream::FILTERED)
    );
    let doc = starved(&hybrid).expect("the table is read alone");
    let ignored = Tolerances::NONE.with(Tolerance::XRefStmIgnored);
    assert_eq!(doc.recovery().tolerances(), ignored);
    assert_eq!(doc.decode_remaining(), l.max_decoded_bytes_per_job);
    // The same files with the fake, which decodes: the data's chunk is asked for.
    for data in [&section, &hybrid] {
        let fake = Fake::identity();
        let mut store = FileBytes::new(u(data.len()), &l).unwrap();
        for (i, chunk) in data.chunks(CHUNK).enumerate() {
            if i != 2 {
                store.supply(i, chunk).unwrap();
            }
        }
        let got = XrefDocument::parse_keeping(store, &l, Cancel::never(), fake.boxed());
        assert!(matches!(got, Err(f) if matches!(&f.error, SyntaxError::NeedData(_))));
    }
}

/// Whether object `num` resolves to a stream: the newest section's own record in
/// `a_rerun_after_a_starved_second_stream_charges_each_decode_once`.
fn newest_listed(doc: &XrefDocument, num: usize) -> bool {
    let num = u32::try_from(num).unwrap();
    matches!(value(doc, num), Some(Object::Stream(_)))
}
