//! `NeedData` through the reader (ADR 0045 points 2 and 4, task 5, #1157;
//! specs/core/reader-input.md, Part 2): a read that needs a chunk the store doesn't hold returns
//! `NeedData` naming it, never a `Malformed` error, a tolerance or a miss; a public read that
//! returns it leaves the document's state at the operation's last commit point; and the rerun
//! after the supply gives the result and the counts of the run with every chunk held.

use crate::doc_state::{LexBudget, Operation};
use crate::doc_state_tests::{Seen, obj, seen};
use crate::input::Input;
use crate::object::Object;
use crate::objstm;
use crate::recovery::Tolerance;
use crate::{CHUNK, FileBytes, Limits, SyntaxError, XrefDocument};

const OP: Operation = Operation::new(7);

fn u(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// A comment line that ends past the next chunk boundary, so what follows starts in the next
/// chunk.
fn pad(out: &mut Vec<u8>) {
    let next = out.len().div_ceil(CHUNK).max(1).saturating_mul(CHUNK);
    let next = if next == out.len() {
        next.saturating_add(CHUNK)
    } else {
        next
    };
    out.push(b'%');
    out.resize(next, b'x');
    out.push(b'\n');
}

/// Writes `N 0 obj` + `body` + `endobj` at the end of `out`; returns its offset.
fn put(out: &mut Vec<u8>, num: usize, body: &[u8]) -> usize {
    let at = out.len();
    out.extend(format!("{num} 0 obj\n").as_bytes());
    out.extend(body);
    out.extend(b"\nendobj\n");
    at
}

/// A classic table of objects 1.. at `offsets` (with object 0 free), then `trailer` (with its
/// `/Size`) and `startxref`.
fn table(out: &mut Vec<u8>, offsets: &[usize], trailer: &str) {
    let at = out.len();
    let size = offsets.len().saturating_add(1);
    out.extend(format!("xref\n0 {size}\n0000000000 65535 f\r\n").as_bytes());
    for o in offsets {
        out.extend(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    out.extend(format!("trailer\n<< {trailer} >>\nstartxref\n{at}\n%%EOF\n").as_bytes());
}

/// Five chunks. Chunk 0: the catalog (1). Chunk 1: an array (2) and the header of a stream (3)
/// whose 2 × `CHUNK` data bytes fill chunk 2 and end in chunk 3. Chunk 4: a name read by a
/// tolerance (4, `NameEscape`) and the table, whose entry for 5 gives the catalog's offset (a
/// miss). The chain read's `startxref` window reads chunks 3 and 4.
fn spread() -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, b"<< /Type /Catalog >>");
    pad(&mut out);
    let two = put(&mut out, 2, b"[1 2 3]");
    let length = CHUNK.saturating_mul(2);
    let mut body = format!("<< /Length {length} >>\nstream\n").into_bytes();
    body.resize(body.len().saturating_add(length), b'.');
    body.extend(b"\nendstream");
    let three = put(&mut out, 3, &body);
    // The `startxref` window (the last 64 KiB) reads chunks 3 and 4.
    pad(&mut out);
    let four = put(&mut out, 4, b"/A#zz");
    table(
        &mut out,
        &[one, two, three, four, one],
        "/Size 6 /Root 1 0 R",
    );
    out
}

/// The chunk each part of [`spread`] starts in, so a test that starves a chunk starves the part
/// it means.
#[test]
fn the_fixture_lies_where_the_tests_say() {
    let data = spread();
    let chunk_of = |needle: &[u8]| {
        data.windows(needle.len())
            .position(|w| w == needle)
            .map(|at| at / CHUNK)
    };
    assert_eq!(chunk_of(b"1 0 obj"), Some(0));
    assert_eq!(chunk_of(b"2 0 obj"), Some(1));
    assert_eq!(chunk_of(b"3 0 obj"), Some(1));
    assert_eq!(chunk_of(b"endstream"), Some(3));
    assert_eq!(chunk_of(b"4 0 obj"), Some(4));
    assert_eq!(chunk_of(b"xref"), Some(4));
    assert_eq!(data.len().saturating_sub(64 * 1024) / CHUNK, 3);
    assert_eq!(data.len().div_ceil(CHUNK), 5);
}

/// A store of `data` holding every chunk but `missing`.
fn store(data: &[u8], missing: &[usize]) -> FileBytes {
    let mut s = FileBytes::new(u(data.len()), &Limits::default()).expect("within the limit");
    for (i, chunk) in data.chunks(CHUNK).enumerate() {
        if !missing.contains(&i) {
            s.supply(i, chunk).expect("a new chunk");
        }
    }
    s
}

fn supply(doc: &mut XrefDocument, data: &[u8], index: usize) {
    let chunk = data.chunks(CHUNK).nth(index).expect("a chunk of the file");
    doc.supply(index, chunk).expect("a missing chunk");
}

fn parse(data: &[u8], missing: &[usize]) -> Result<XrefDocument, SyntaxError> {
    XrefDocument::parse_bytes(
        store(data, missing),
        &Limits::default(),
        Box::new(crate::NoDecoder),
    )
}

/// `NeedData` naming exactly `chunks`.
fn need(e: &SyntaxError, chunks: &[usize]) -> bool {
    matches!(e, SyntaxError::NeedData(set) if set.as_slice() == chunks)
}

/// The values of objects 1, 4, 2 and 3 resolved in that order, and the state after them.
fn resolve_all(doc: &XrefDocument) -> (Vec<Result<Object, SyntaxError>>, Seen) {
    let got = [1, 4, 2, 3]
        .map(|n| doc.resolve(obj(n)).map(|o| (*o).clone()))
        .to_vec();
    (got, seen(doc))
}

/// The run with every chunk held: the same operation, the same reads.
fn whole_run() -> (Vec<Result<Object, SyntaxError>>, Seen) {
    let mut doc = parse(&spread(), &[]).expect("opens");
    doc.begin(OP).expect("begins");
    resolve_all(&doc)
}

/// A resolve whose object lies in a missing chunk is `NeedData` for that chunk, and the state is
/// back at the operation's begin, the resolves before it in the run undone too (point 4: the
/// run ends there). After the supply, the rerun gives the whole run's values and counts.
#[test]
fn a_resolve_into_a_missing_chunk_is_need_data_and_the_rerun_matches() {
    let data = spread();
    let mut doc = parse(&data, &[1]).expect("the chain read is in chunks 3 and 4");
    doc.begin(OP).expect("begins");
    let start = seen(&doc);
    assert!(doc.resolve(obj(1)).is_ok());
    assert!(doc.resolve(obj(4)).is_ok());
    assert_ne!(seen(&doc), start, "the resolves wrote");
    let e = doc.resolve(obj(2)).expect_err("object 2 is in chunk 1");
    assert!(need(&e, &[1]), "{e:?}");
    assert_eq!(seen(&doc), start);
    assert!(!doc.missed_entry(), "a missing chunk is no miss");
    supply(&mut doc, &data, 1);
    doc.begin(OP).expect("the rerun");
    let rerun = resolve_all(&doc);
    assert!(rerun.0.iter().all(Result::is_ok), "{:?}", rerun.0);
    assert_eq!(rerun, whole_run());
    assert!(
        rerun
            .1
            .recovery
            .tolerances()
            .contains(Tolerance::NameEscape)
    );
}

/// A stream's resolve skips its data by a usable `/Length`, so a missing chunk inside the data
/// doesn't stop it; `stream_data` needs that chunk and is `NeedData`, with the resolve's writes
/// undone. After the supply, the data is the whole run's.
#[test]
fn stream_data_in_a_missing_chunk_is_need_data() {
    let data = spread();
    let whole = parse(&data, &[]).expect("opens");
    let three = whole.resolve(obj(3)).expect("resolves");
    let Object::Stream(s) = &*three else {
        panic!("a stream: {three:?}");
    };
    let bytes = whole.stream_data(s).expect("every chunk held").to_vec();
    let mut doc = parse(&data, &[2]).expect("the chain read is in chunks 3 and 4");
    doc.begin(OP).expect("begins");
    let start = seen(&doc);
    let got = doc.resolve(obj(3)).expect("the data is skipped");
    assert_eq!(got, three);
    let Object::Stream(s) = &*got else {
        panic!("a stream: {got:?}");
    };
    let e = doc
        .stream_data(s)
        .map(|d| d.len())
        .expect_err("chunk 2 is missing");
    assert!(need(&e, &[2]), "{e:?}");
    assert_eq!(seen(&doc), start);
    supply(&mut doc, &data, 2);
    let got = doc.resolve(obj(3)).expect("resolves");
    let Object::Stream(s) = &*got else {
        panic!("a stream: {got:?}");
    };
    assert_eq!(doc.stream_data(s).expect("held").to_vec(), bytes);
}

/// Without an operation in progress nothing is put back (specs/core/doc-state.md item 4): the
/// object cached before the `NeedData` stays cached.
#[test]
fn without_an_operation_need_data_puts_nothing_back() {
    let doc = parse(&spread(), &[1]).expect("opens");
    assert!(doc.resolve(obj(1)).is_ok());
    let before = seen(&doc);
    let e = doc.resolve(obj(2)).expect_err("object 2 is in chunk 1");
    assert!(need(&e, &[1]), "{e:?}");
    assert_eq!(seen(&doc).cached, 1);
    assert_eq!(seen(&doc).spans, before.spans);
    assert!(!doc.missed_entry());
}

/// `resolve_for_report` puts the missed-entry flag back before the restore, so after `NeedData`
/// the flag is the commit point's, not the one the call found: a miss earlier in the run (object
/// 5's entry gives the catalog's offset) is undone with the rest.
#[test]
fn a_report_read_into_a_missing_chunk_restores_the_flag_too() {
    let mut doc = parse(&spread(), &[1]).expect("opens");
    doc.begin(OP).expect("begins");
    let start = seen(&doc);
    assert!(matches!(
        doc.resolve(obj(5)),
        Err(SyntaxError::Malformed { .. })
    ));
    assert!(doc.missed_entry());
    let e = doc
        .resolve_for_report(obj(2))
        .expect_err("chunk 1 is missing");
    assert!(need(&e, &[1]), "{e:?}");
    assert_eq!(seen(&doc), start);
    assert!(!doc.missed_entry());
}

/// The chain read passes `NeedData` on: with the table's chunk missing, `parse` is `NeedData`
/// for it, not the rebuild's answer.
#[test]
fn a_chain_read_into_a_missing_chunk_is_need_data() {
    let data = spread();
    for missing in [3, 4] {
        let e = parse(&data, &[missing])
            .map(|_| ())
            .expect_err("the window");
        assert!(need(&e, &[missing]), "{missing}: {e:?}");
    }
    // The rebuild reads from the file's start: with chunks 0 and 4 missing, the `NeedData` names
    // only chunk 4, so it is the chain read's own.
    let e = parse(&data, &[0, 4]).map(|_| ()).expect_err("missing");
    assert!(need(&e, &[4]), "{e:?}");
}

/// A hybrid file (§7.5.8.4) whose table is in chunk 2 and whose `/XRefStm` stream is in chunk 0:
/// with chunk 0 missing, the chain read is `NeedData` for it, never a table read alone with
/// `XRefStmIgnored` (`read_xref_stm`'s arms, ADR 0045 Enforcement 2). With chunk 0
/// supplied, object 4 is the stream's.
#[test]
fn a_hybrid_stream_in_a_missing_chunk_is_need_data_not_ignored() {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, b"<< /Type /Catalog >>");
    let two = put(&mut out, 2, b"(two)");
    let four = put(&mut out, 4, b"(stream)");
    let at = out.len();
    let mut records = Vec::new();
    for offset in [four, at] {
        records.push(1);
        records.extend(u32::try_from(offset).expect("small").to_be_bytes());
        records.push(0);
    }
    out.extend(
        format!(
            "5 0 obj\n<< /Type /XRef /Size 6 /W [1 4 1] /Index [4 2] /Length {} >>\nstream\n",
            records.len()
        )
        .as_bytes(),
    );
    out.extend(&records);
    out.extend(b"\nendstream\nendobj\n");
    // Chunk 1 is a comment, so the `startxref` window (the last 64 KiB) reads chunks 1 and 2 only.
    pad(&mut out);
    pad(&mut out);
    assert_eq!(out.len().saturating_sub(64 * 1024) / CHUNK, 1);
    table(
        &mut out,
        &[one, two],
        &format!("/Size 6 /Root 1 0 R /XRefStm {at}"),
    );
    let e = parse(&out, &[0])
        .map(|_| ())
        .expect_err("the stream is in chunk 0");
    assert!(need(&e, &[0]), "{e:?}");
    let doc = parse(&out, &[]).expect("opens");
    assert_eq!(
        doc.resolve(obj(4)).map(|o| (*o).clone()),
        Ok(Object::String(b"stream".to_vec()))
    );
    assert!(
        !doc.recovery()
            .tolerances()
            .contains(Tolerance::XRefStmIgnored)
    );
}

/// An object stream's slot read (`objstm::parse`) passes `NeedData` on even when the bytes it
/// charged before the missing chunk spend the lexing budget: `<` as chunk 0's last byte is
/// charged, then the read of the next byte needs chunk 1. The answer's budget check would make it
/// `LimitExceeded`; the rerun with chunk 1 held reads `<<` and meets that limit itself.
#[test]
fn a_slot_read_passes_need_data_on_past_its_budget_check() {
    let mut data = vec![b' '; CHUNK.saturating_mul(2)];
    if let Some(last) = data.get_mut(CHUNK.saturating_sub(1)) {
        *last = b'<';
    }
    if let Some(next) = data.get_mut(CHUNK) {
        *next = b'<';
    }
    let limits = Limits {
        lex_budget_factor: 0,
        lex_budget_slack: 0,
        ..Limits::default()
    };
    let slot = CHUNK.saturating_sub(1)..CHUNK.saturating_add(8);
    let read = |missing: &[usize]| {
        let bytes = store(&data, missing);
        let budget = LexBudget::new(bytes.len(), &limits);
        objstm::parse(Input::from(&bytes), slot.clone(), &limits, &budget)
    };
    let e = read(&[1]).expect_err("chunk 1 is missing");
    assert!(need(&e, &[1]), "{e:?}");
    assert_eq!(
        read(&[]),
        Err(SyntaxError::LimitExceeded("bytes lexed per job"))
    );
}

/// The reads that run before a document exists give the store back with every error, holding
/// the chunks it held (specs/core/supply-loop.md item 2): the chain read's `NeedData`, a final
/// error, the chain read's rebuild stopped in its scan, and the used-entry rebuild stopped in
/// its scan; and `into_bytes` gives a document's store back.
#[test]
fn a_failed_read_gives_the_store_back() {
    let data = spread();
    let held = |bytes: &FileBytes| (0..5).filter(|i| bytes.is_held(*i)).collect::<Vec<_>>();
    let keeping = |data: &[u8], missing: &[usize], limits: &Limits| {
        XrefDocument::parse_keeping(
            store(data, missing),
            limits,
            crate::Cancel::never(),
            Box::new(crate::NoDecoder),
        )
        .map(|_| ())
        .expect_err("fails")
    };
    let f = keeping(&data, &[4], &Limits::default());
    assert!(need(&f.error, &[4]), "{:?}", f.error);
    assert_eq!(held(&f.bytes), [0, 1, 2, 3]);
    let tight = Limits {
        max_xref_entries: 1,
        ..Limits::default()
    };
    let f = keeping(&data, &[], &tight);
    assert_eq!(
        f.error,
        SyntaxError::LimitExceeded("cross-reference entries")
    );
    assert_eq!(held(&f.bytes), [0, 1, 2, 3, 4]);
    // No `startxref`: the scan of the rebuild reads from chunk 0 and stops at chunk 1 (it skips chunk 2's stream data by its `/Length`).
    let mut broken = data.clone();
    let at = broken
        .windows(9)
        .position(|w| w == b"startxref")
        .expect("the keyword");
    broken.splice(at..at.saturating_add(9), *b"startxrex");
    let f = keeping(&broken, &[1], &Limits::default());
    assert!(need(&f.error, &[1]), "{:?}", f.error);
    assert_eq!(held(&f.bytes), [0, 2, 3, 4]);
    // Entry 5 gives the catalog's offset: resolving it misses, and the used-entry rebuild's scan
    // stops at chunk 1.
    let doc = parse(&data, &[1]).expect("the chain read needs chunks 3 and 4");
    let _ = doc.resolve(obj(5));
    assert!(doc.missed_entry());
    let Err(f) = doc.rebuild_used_entry_keeping() else {
        panic!("the scan needs chunk 1");
    };
    assert!(need(&f.error, &[1]), "{:?}", f.error);
    assert_eq!(held(&f.bytes), [0, 2, 3, 4]);
    let doc = parse(&data, &[1]).expect("the chain read needs chunks 3 and 4");
    assert_eq!(held(&doc.into_bytes()), [0, 2, 3, 4]);
    assert!(need(&f.into_error(), &[1]));
}

/// PR #1320 S1.6: the glued `endstream` check looks at the byte after the keyword, which may be
/// the first byte of a missing chunk: object 2's `endstream` ends chunk 0 and its glued `x`
/// starts chunk 1. The resolve is `NeedData` for chunk 1 (never a body read as not glued), with
/// the state back at the operation's begin; after the supply, the rerun matches the run with
/// every chunk held, `EndstreamGlued` included. The table is in chunk 3, past a comment that
/// fills chunks 1 and 2, so the chain read never reads chunk 1.
#[test]
fn a_glued_check_into_a_missing_chunk_is_need_data() {
    let mut data = b"%PDF-1.7\n".to_vec();
    let one = put(&mut data, 1, b"<< /Type /Catalog /Pages 1 0 R >>");
    let two = data.len();
    let head_len = format!("2 0 obj\n<< /Length {} >>\nstream\n", 0).len();
    // A 5-digit length: the header is 4 bytes longer than with `0`.
    let len = CHUNK
        .saturating_sub(two)
        .saturating_sub(head_len.saturating_add(4))
        .saturating_sub(b"\nendstream".len());
    data.extend(format!("2 0 obj\n<< /Length {len} >>\nstream\n").as_bytes());
    data.resize(data.len().saturating_add(len), b'a');
    data.extend(b"\nendstream");
    assert_eq!(data.len(), CHUNK, "`endstream` ends chunk 0");
    data.extend(b"xendobj\n");
    pad(&mut data);
    pad(&mut data);
    table(&mut data, &[one, two], "/Size 3 /Root 1 0 R");
    let run = |doc: &mut XrefDocument| {
        doc.begin(OP).expect("begins");
        let got = doc.resolve(obj(2)).map(|o| (*o).clone());
        (got, seen(doc))
    };
    let whole = run(&mut parse(&data, &[]).expect("opens"));
    assert!(whole.0.is_ok(), "{:?}", whole.0);
    assert!(
        whole
            .1
            .recovery
            .tolerances()
            .contains(Tolerance::EndstreamGlued)
    );
    let mut doc = parse(&data, &[1]).expect("the chain read is in chunks 2 and 3");
    doc.begin(OP).expect("begins");
    let start = seen(&doc);
    let e = doc
        .resolve(obj(2))
        .expect_err("the byte after endstream is in chunk 1");
    assert!(need(&e, &[1]), "{e:?}");
    assert_eq!(seen(&doc), start);
    supply(&mut doc, &data, 1);
    assert_eq!(run(&mut doc), whole);
}
