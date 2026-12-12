//! Cross-reference streams and hybrid files (#575; ISO 32000-2 §7.5.8; specs/core/xref.md,
//! Tests): one test per member of each set the reader distinguishes (`/W`, `/Index`, entry
//! types, data length, `/Filter`, limits, `/Prev` mixes, `/XRefStm` outcomes).

use crate::xref::chain_only;
use crate::xref_stream::{FILTERED, MAX_FIELD_WIDTH};
use crate::{
    Limits, ObjRef, Object, Opened, Recovery, SyntaxError, Tolerance, Tolerances, XrefDocument,
};

const CATALOG: &[u8] = b"<< /Type /Catalog /Pages 2 0 R >>";
const NONE: Tolerances = Tolerances::NONE;
const ENTRIES: SyntaxError = SyntaxError::LimitExceeded("cross-reference entries");
const SECTIONS: SyntaxError = SyntaxError::LimitExceeded("cross-reference sections");
/// A type 2 entry naming object stream 7, which these files don't have (#576 reads object
/// streams: crates/jpdf-syntax/src/objstm_tests.rs).
const NO_OBJSTM: SyntaxError = SyntaxError::Malformed {
    what: "object stream not found",
    offset: 0,
};
const WIDE: SyntaxError = SyntaxError::Unsupported("object stream index past 65535");
/// Where an entry offset past `u32` is kept (`u32::MAX`, past the end of every file here).
const MAX_OFFSET: usize = 4_294_967_295;

fn obj(num: u32) -> ObjRef {
    ObjRef { num, generation: 0 }
}

fn bad(what: &'static str, offset: usize) -> SyntaxError {
    SyntaxError::Malformed { what, offset }
}

fn u(n: usize) -> u64 {
    u64::try_from(n).unwrap()
}

/// A big-endian field of `width` bytes.
fn field(value: u64, width: usize) -> Vec<u8> {
    value.to_be_bytes()[8usize.checked_sub(width).unwrap()..].to_vec()
}

/// Records of `/W [1 4 1]`: (type, field 2, field 3).
fn recs(rows: &[(u8, usize, u8)]) -> Vec<u8> {
    let mut d = Vec::new();
    for (kind, f2, f3) in rows {
        d.push(*kind);
        d.extend(field(u(*f2), 4));
        d.push(*f3);
    }
    d
}

/// Writes `N 0 obj` + `body` + `endobj` at the end of `out`; returns its offset.
fn put(out: &mut Vec<u8>, num: usize, body: &[u8]) -> usize {
    let at = out.len();
    out.extend(format!("{num} 0 obj\n").as_bytes());
    out.extend(body);
    out.extend(b"\nendobj\n");
    at
}

/// Writes the cross-reference stream object `num` with dictionary entries `dict` (`/Type /XRef`
/// added, and `/Length` unless `dict` has one) and `data`; returns its offset.
fn put_stream(out: &mut Vec<u8>, num: usize, dict: &str, data: &[u8]) -> usize {
    let at = out.len();
    let length = if dict.contains("/Length") {
        String::new()
    } else {
        format!(" /Length {}", data.len())
    };
    out.extend(format!("{num} 0 obj\n<< /Type /XRef {dict}{length} >>\nstream\n").as_bytes());
    out.extend(data);
    out.extend(b"\nendstream\nendobj\n");
    at
}

fn tail(out: &mut Vec<u8>, at: usize) {
    out.extend(format!("startxref\n{at}\n%%EOF\n").as_bytes());
}

/// A table section: objects `first`.. in use at `offsets` (with `first` 0, a free object 0
/// before them), then the subsections `more`, then `trailer`; returns its offset.
fn put_table(
    out: &mut Vec<u8>,
    first: usize,
    offsets: &[usize],
    more: &[u8],
    trailer: &str,
) -> usize {
    let at = out.len();
    let free = usize::from(first == 0);
    out.extend(format!("xref\n{first} {}\n", offsets.len().saturating_add(free)).as_bytes());
    if first == 0 {
        out.extend(b"0000000000 65535 f\r\n");
    }
    for o in offsets {
        out.extend(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    out.extend(more);
    out.extend(format!("trailer\n<< {trailer} >>\n").as_bytes());
    at
}

/// `%PDF-1.7`, objects 1.. (`bodies`), then the cross-reference stream (the next number) with
/// `dict` and the data `data` builds from the objects' offsets and its own.
fn stream_file(bodies: &[&[u8]], dict: &str, data: impl Fn(&[usize], usize) -> Vec<u8>) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let offsets: Vec<usize> = (1..)
        .zip(bodies)
        .map(|(n, b)| put(&mut out, n, b))
        .collect();
    let at = out.len();
    let data = data(&offsets, at);
    put_stream(&mut out, bodies.len().saturating_add(1), dict, &data);
    tail(&mut out, at);
    out
}

/// The usual records: object 0 free, each object in use, then the stream itself.
fn records(offsets: &[usize], at: usize) -> Vec<u8> {
    let mut d = recs(&[(0, 0, 255)]);
    for o in offsets.iter().chain([&at]) {
        d.extend(recs(&[(1, *o, 0)]));
    }
    d
}

/// A file of `bodies` whose one section is a stream of the usual records with `dict`.
fn usual(bodies: &[&[u8]], dict: &str) -> Vec<u8> {
    stream_file(bodies, dict, records)
}

fn parse(data: &[u8]) -> Result<XrefDocument, SyntaxError> {
    XrefDocument::parse(data, &Limits::default())
}

/// The chain read's error: since #1032 a `Malformed` one starts the rebuild, whose answer
/// the rebuild's own tests pin (specs/core/rebuild.md).
fn parse_err(data: &[u8]) -> SyntaxError {
    chain_only(data, &Limits::default(), false)
        .0
        .expect_err("must fail")
}

fn with_limits(data: &[u8], entries: usize, sections: usize) -> Result<(), SyntaxError> {
    let l = Limits {
        max_xref_entries: entries,
        max_xref_sections: sections,
        ..Limits::default()
    };
    XrefDocument::parse(data, &l).map(|_| ())
}

fn value(doc: &XrefDocument, num: u32) -> Result<Object, SyntaxError> {
    doc.resolve(obj(num)).map(|v| (*v).clone())
}

/// Object `num` of the file `data`, which must open.
fn value_in(data: &[u8], num: u32) -> Result<Object, SyntaxError> {
    value(&parse(data).expect("opens"), num)
}

fn string(s: &str) -> Result<Object, SyntaxError> {
    Ok(Object::String(s.as_bytes().to_vec()))
}

/// Where the stream object starts in `data` (the last `N 0 obj` whose dictionary is `/XRef`).
fn stream_at(data: &[u8]) -> usize {
    let dict = data
        .windows(14)
        .rposition(|w| w == b"<< /Type /XRef")
        .unwrap();
    data[..dict.saturating_sub(4)]
        .iter()
        .rposition(|b| *b == b'\n')
        .map_or(0, |n| n.saturating_add(1))
}

/// `data` fails with `what`, malformed at its stream's offset.
fn assert_bad(data: &[u8], what: &'static str, case: &str) {
    assert_eq!(parse_err(data), bad(what, stream_at(data)), "{case}");
}

#[test]
fn a_stream_section_reads_like_a_table() {
    let pages = b"<< /Type /Pages /Kids [] /Count 0 >>";
    let data = stream_file(
        &[CATALOG, pages, b"(three)"],
        "/Size 5 /W [1 4 1] /Root 1 0 R",
        records,
    );
    let doc = parse(&data).expect("opens");
    assert_eq!(value(&doc, 3), string("three"));
    assert_eq!(value(&doc, 0), Ok(Object::Null));
    assert_eq!(value(&doc, 9), Ok(Object::Null));
    // The stream's dictionary is the trailer.
    assert_eq!(doc.trailer().get(b"Root"), Some(&Object::Ref(obj(1))));
    assert_eq!(doc.trailer().get(b"Size"), Some(&Object::Integer(5)));
    assert!(doc.recovery().is_intact());
    // The stream object itself resolves, at its own section's offset.
    assert!(matches!(value(&doc, 4), Ok(Object::Stream(_))));
}

/// `/W`: every malformed shape, each width at the maximum and one past, and the defaults of a
/// width 0 (§7.5.8.2): type 1 for the first field, generation 0 for the third.
#[test]
fn widths_are_checked_and_defaulted() {
    let invalid = "invalid /W in cross-reference stream";
    let with_w = |w: &str| stream_file(&[CATALOG, b"(two)"], &format!("/Size 4 {w}"), records);
    let shapes = "/W [1 4];/W [1 4 1 0];/W [1 4 (1)];/W [1 -1 1];/W [1 0 1];/W [9 4 1];\
        /W [1 9 1];/W [1 4 9];/W 5;/W [1 4 1.0];/W [1 4 2 0 R];/W null;";
    for w in shapes.split(';') {
        assert_bad(&with_w(w), invalid, w);
    }
    // Each field at MAX_FIELD_WIDTH bytes reads.
    assert_eq!(MAX_FIELD_WIDTH, 8);
    let wide = stream_file(&[CATALOG, b"(two)"], "/Size 4 /W [8 8 8]", |o, at| {
        let rows = [(0, 0), (1, o[0]), (1, o[1]), (1, at)];
        rows.iter()
            .flat_map(|(k, f2)| [field(*k, 8), field(u(*f2), 8), field(0, 8)].concat())
            .collect()
    });
    assert_eq!(value_in(&wide, 2), string("two"));
    // No type field: every entry is type 1. No generation field: generation 0.
    let defaults = stream_file(
        &[CATALOG, b"(two)"],
        "/Size 3 /Index [1 2] /W [0 4 0]",
        |o, _| o.iter().flat_map(|o| field(u(*o), 4)).collect(),
    );
    assert_eq!(value_in(&defaults, 2), string("two"));
}

/// `/Index`: absent (`[0 Size]`, so `/Size` must be a non-negative integer), null (absent),
/// several subsections, and every malformed pair.
#[test]
fn index_pairs_are_checked() {
    // Objects 1 and 2, the stream object left out.
    let two = |index: &str| {
        let dict = format!("/Size 4 /W [1 4 1] {index}");
        stream_file(&[CATALOG, b"(two)"], &dict, |o, _| {
            recs(&[(1, o[0], 0), (1, o[1], 0)])
        })
    };
    assert_eq!(value_in(&two("/Index [1 1 2 1]"), 2), string("two"));
    let shapes = "[1 1 2];[1];[-1 2];[4294967296 2];[1 -2];[1 (2)];[(1) 2];5";
    for index in shapes.split(';') {
        let data = two(&format!("/Index {index}"));
        assert_bad(&data, "invalid /Index in cross-reference stream", index);
    }
    // The largest start reads; one subsection past u32::MAX objects is malformed.
    assert!(parse(&two("/Index [4294967295 1 1 1]")).is_ok());
    assert_bad(
        &two("/Index [4294967295 2]"),
        "object number out of range",
        "past",
    );
    // `/Index` absent or null: `[0 Size]`.
    let full = |dict: &str| usual(&[CATALOG], &format!("{dict} /W [1 4 1]"));
    assert!(parse(&full("/Size 3")).is_ok());
    assert!(parse(&full("/Size 3 /Index null")).is_ok());
    for size in ";/Size -1;/Size (3);/Size 3.0".split(';') {
        assert_bad(&full(size), "cross-reference stream without /Size", size);
    }
}

/// The data holds at least the records `/Index` asks for: one byte short is malformed. Bytes
/// after them are not read, with `XrefStreamDataLong` (#1025: qpdf and mutool read the same
/// entries on every input with bytes over and each subsection counted, in
/// crates/jpdf-cos/tests/engines/xref_stream_long.tsv): one byte, and
/// a whole extra record that would list object 3 at object 1's offset, which stays missing.
#[test]
fn data_length_must_cover_the_records() {
    // `extra`: the bytes after the records; `None` for a record of object 3 at object 1.
    let with = |extra: Option<&[u8]>, cut: usize| {
        stream_file(&[CATALOG], "/Size 3 /W [1 4 1]", |o, at| {
            let mut d = records(o, at);
            d.truncate(d.len().saturating_sub(cut));
            d.extend(extra.map_or_else(|| recs(&[(1, o[0], 0)]), <[u8]>::to_vec));
            d
        })
    };
    let read = |data: &[u8]| {
        let doc = parse(data).expect("opens");
        ((value(&doc, 1), value(&doc, 3)), doc.recovery())
    };
    let catalog = value_in(&with(Some(b""), 0), 1);
    assert!(matches!(catalog, Ok(Object::Dict(_))), "{catalog:?}");
    let objects = (catalog, Ok(Object::Null));
    let long = Recovery::with_tolerances(NONE.with(Tolerance::XrefStreamDataLong));
    assert_eq!(
        read(&with(Some(b""), 0)),
        (objects.clone(), Recovery::default())
    );
    assert_eq!(read(&with(Some(b"\x00"), 0)), (objects.clone(), long));
    assert_eq!(read(&with(None, 0)), (objects.clone(), long));
    assert_bad(
        &with(Some(b""), 1),
        "cross-reference stream data too short",
        "short",
    );
    // The judge's smoke run of PR #1371 (pdf.js issue18986.pdf): a `/Length` of the records
    // alone, followed by regular bytes, not `endstream`, so the data runs to `endstream`
    // (`StreamLengthRecovered`). The engine table has no such row, so it stays malformed and the
    // file is rebuilt, as before #1025. Also a `/Length` past the bytes (no `endstream` there)
    // and none (R4.1). Each near miss, the same bytes with a `/Length` over them, is read.
    let recovered = |extra: &[u8], length: Option<usize>| {
        let file = with(Some(extra), 0);
        let declared = format!("/Length {}", 3 * 6 + extra.len());
        let spans = length.map_or_else(String::new, |n| format!("/Length {n}"));
        let at = file
            .windows(declared.len())
            .position(|w| w == declared.as_bytes())
            .expect("the stream's /Length");
        let mut out = file[..at].to_vec();
        out.extend(spans.as_bytes());
        out.extend(" ".repeat(declared.len() - spans.len()).as_bytes());
        out.extend(&file[at + declared.len()..]);
        out
    };
    for extra in ["XXXX", "X", "XXXXXX"] {
        assert_eq!(
            read(&with(Some(extra.as_bytes()), 0)),
            (objects.clone(), long),
            "{extra}"
        );
        for length in [Some(3 * 6), Some(30), None] {
            let case = format!("{extra} {length:?}");
            let file = recovered(extra.as_bytes(), length);
            assert_bad(&file, "cross-reference stream data too long", &case);
            let doc = parse(&file).expect("rebuilt");
            assert!(matches!(value(&doc, 1), Ok(Object::Dict(_))), "{case}");
            assert!(doc.recovery().rebuild().is_some(), "{case}");
            assert!(
                !doc.recovery()
                    .tolerances()
                    .contains(Tolerance::XrefStreamDataLong),
                "{case}"
            );
        }
    }
    // The near miss of the shape: white space as the extra bytes is read by its `/Length`
    // (white space before `endstream`), so nothing is over.
    let spaced = recovered(b"    ", Some(3 * 6));
    assert_eq!(read(&spaced), (objects.clone(), Recovery::default()));
    // S1.1 of PR #1371: with a subsection of count 0, or none, the engines split on bytes
    // over (qpdf reconstructs), so they stay malformed; at the exact length the file reads as
    // before (#1372). A count of 0 first, last, and `/Index []` with the records as extra bytes.
    for index in ["[0 0 0 3]", "[0 3 3 0]", "[]"] {
        let dict = format!("/Size 3 /W [1 4 1] /Index {index}");
        let file = |extra: &[u8]| {
            stream_file(&[CATALOG], &dict, |o, at| {
                let mut d = if index == "[]" {
                    Vec::new()
                } else {
                    records(o, at)
                };
                d.extend(extra);
                d
            })
        };
        assert!(parse(&file(b"")).is_ok(), "{index}");
        assert_bad(
            &file(b"\x00"),
            "cross-reference stream data too long",
            index,
        );
    }
}

/// Entry types (§7.5.8.3, Table 18): 0 free, 1 in use (an offset at or past the end read as free,
/// as in a table), 2 compressed (resolving it is `Unsupported` until #576, at generation 0
/// only), any other type null; each field's range.
#[test]
fn entry_types_resolve_as_table_18_says() {
    // Object 2's entry is (kind, f2, f3), `/W [1 8 4]`.
    let with = |kind: u64, f2: u64, f3: u64| {
        stream_file(&[CATALOG, b"(two)"], "/Size 4 /W [1 8 4]", move |o, at| {
            let rows = [(0, 0, 0), (1, u(o[0]), 0), (kind, f2, f3), (1, u(at), 0)];
            rows.iter()
                .flat_map(|(k, a, b)| [field(*k, 1), field(*a, 8), field(*b, 4)].concat())
                .collect()
        })
    };
    let probe = with(1, 0, 0);
    let two_at = probe.windows(7).position(|w| w == b"2 0 obj").unwrap();
    let (at, len) = (u(two_at), u(probe.len()));
    let resolve = |kind, f2, f3, generation| {
        let data = with(kind, f2, f3);
        let doc = parse(&data).expect("opens");
        let got = doc
            .resolve(ObjRef { num: 2, generation })
            .map(|v| (*v).clone());
        (got, doc.recovery().tolerances())
    };
    let null = Ok(Object::Null);
    let header = |o: usize| Err(bad("object header does not match xref", o));
    let compressed = Err(NO_OBJSTM);
    let big = u64::from(u32::MAX);
    for (kind, f2, f3, generation, want) in [
        (1, at, 0, 0, (string("two"), NONE)),
        // The largest generation is kept: the reference reaches the header, which says 0.
        (1, at, 65535, 65535, (header(two_at), NONE)),
        (1, at, 0, 1, (null.clone(), NONE)),
        (0, at, 0, 0, (null.clone(), NONE)),
        (3, at, 0, 0, (null.clone(), NONE)),
        (255, at, 0, 0, (null.clone(), NONE)),
        // At or past the end of the file the entry stays in use, and its object isn't there
        // (#999; specs/core/rebuild.md item 1): past `u32`, kept as `u32::MAX`.
        (1, len, 0, 0, (header(probe.len()), NONE)),
        (
            1,
            len.saturating_sub(1),
            0,
            0,
            (header(probe.len().saturating_sub(1)), NONE),
        ),
        (1, big.saturating_add(1), 0, 0, (header(MAX_OFFSET), NONE)),
        (2, 7, 0, 0, (compressed.clone(), NONE)),
        (2, 7, 65535, 0, (compressed.clone(), NONE)),
        (2, 7, 65536, 0, (Err(WIDE), NONE)),
        (2, big, 3, 0, (compressed.clone(), NONE)),
        (2, 7, 0, 1, (null.clone(), NONE)),
    ] {
        let case = format!("type {kind} {f2} {f3} gen {generation}");
        assert_eq!(resolve(kind, f2, f3, generation), want, "{case}");
    }
    let invalid = "invalid cross-reference stream entry";
    for (kind, f2, f3) in [(1, at, 65536), (2, big.saturating_add(1), 0)] {
        assert_bad(
            &with(kind, f2, f3),
            invalid,
            &format!("type {kind} {f2} {f3}"),
        );
    }
    // A type 2 entry with no index field: the index has no default. `/Size 3`: object 0 at the
    // catalog, 1 compressed, 2 the stream.
    let no_index = stream_file(&[CATALOG], "/Size 3 /W [1 4 0]", |o, at| {
        [
            vec![1],
            field(u(o[0]), 4),
            vec![2],
            field(7, 4),
            vec![1],
            field(u(at), 4),
        ]
        .concat()
    });
    assert_bad(&no_index, invalid, "no index");
}

/// A compressed object counts as named for `/Size`'s check, and a stream whose indirect
/// `/Length` is compressed reads it through its object stream: an error there (object stream 7
/// is missing) is the stream's error, not a length to recover.
#[test]
fn compressed_entries_are_objects_for_size_and_lengths() {
    // Objects 0 to 3 (3 the cross-reference stream), then 9 compressed: above `/Size 4`.
    let stream = b"<< /Length 9 0 R >>\nstream\nabc\nendstream";
    let dict = "/Size 4 /W [1 4 1] /Index [0 4 9 1]";
    let data = stream_file(&[CATALOG, stream], dict, |o, at| {
        recs(&[
            (0, 0, 255),
            (1, o[0], 0),
            (1, o[1], 0),
            (1, at, 0),
            (2, 7, 0),
        ])
    });
    let doc = parse(&data).expect("opens");
    let small = NONE.with(Tolerance::SizeTooSmall);
    assert_eq!(doc.recovery().tolerances(), small);
    assert_eq!(value(&doc, 2), Err(NO_OBJSTM));
}

/// `/Filter`: absent, null or an empty array reads the data as it is; anything else is
/// `Unsupported` until #1024 runs the filter pipeline.
#[test]
fn a_filtered_stream_is_unsupported() {
    let with = |f: &str| usual(&[CATALOG], &format!("/Size 3 /W [1 4 1] {f}"));
    for filter in ";/Filter null;/Filter []".split(';') {
        assert!(parse(&with(filter)).is_ok(), "{filter:?}");
    }
    for filter in "/Filter /FlateDecode;/Filter [/FlateDecode];/Filter /Junk;/Filter 5".split(';') {
        assert_eq!(parse_err(&with(filter)), FILTERED, "{filter}");
    }
}

/// #1027 (tests/xref_stream_offsets.rs has the engines' whole neighborhood): an indirect
/// `/Length` at a `startxref` offset is not resolved but read as no `/Length`, whatever the
/// object says (the data's real length, 18, or one less), as qpdf, mutool and pdfinfo read it
/// (a direct `/Length` that isn't an integer, `/L`, reads the same); and an offset at the
/// white space before the stream's object reads the stream there, noting
/// `OffsetBeforeToken`, where a comment before it holds no section (mutool repairs, qpdf
/// reads). Both were `Unsupported` before #1027 (R1.3, R1.7 of PR #1026).
#[test]
fn measured_stream_readings() {
    let without = usual(&[CATALOG, b"18"], "/Size 4 /W [1 4 1] /Length /L");
    let recovered = NONE.with(Tolerance::StreamLengthRecovered);
    assert_eq!(
        parse(&without).expect("opens").recovery().tolerances(),
        recovered
    );
    for length in [&b"18"[..], b"17"] {
        let data = usual(&[CATALOG, length], "/Size 4 /W [1 4 1] /Length 2 0 R");
        let doc = parse(&data).expect("opens");
        assert_eq!(doc.recovery().tolerances(), recovered);
        assert_eq!(
            value(&doc, 2),
            Ok(Object::Integer(18 - i64::from(length == b"17")))
        );
    }
    // A byte past the records in data an indirect `/Length` makes the reader find: unmeasured,
    // so refused as before #1027, not rebuilt from (S1.3 of PR #1498, #1501).
    let past = stream_file(
        &[CATALOG, b"25"],
        "/Size 4 /W [1 4 1] /Length 2 0 R",
        |o, at| [records(o, at), b"Z".to_vec()].concat(),
    );
    let indirect = SyntaxError::Unsupported("indirect /Length of a cross-reference stream");
    assert_eq!(parse(&past).err(), Some(indirect.clone()));
    // So is any other `Malformed` of the entries under an indirect `/Length` (a `/W` width
    // past 8 here), where the same stream with an unusable direct one is `Malformed` (R3.1).
    let wide = |length: &str| usual(&[CATALOG, b"18"], &format!("/Size 4 /W [1 4 9] {length}"));
    assert_eq!(parse(&wide("/Length 2 0 R")).err(), Some(indirect));
    let direct = parse_err(&wide("/Length /L"));
    assert!(
        matches!(direct, SyntaxError::Malformed { .. }),
        "{direct:?}"
    );
    let data = usual(&[CATALOG, b"18"], "/Size 4 /W [1 4 1]");
    assert!(parse(&data).is_ok());
    let at = stream_at(&data);
    // Edited as bytes: the records hold 0xFF, which a text round trip would change (the old
    // test's fixture did, unseen while the offset was refused before the data was read).
    let tail = format!("startxref\n{at}\n%%EOF\n");
    assert!(data.ends_with(tail.as_bytes()));
    let mut early = data[..data.len() - tail.len()].to_vec();
    early.extend(format!("startxref\n{}\n%%EOF\n", at - 1).bytes());
    assert_eq!(early[at - 1], b'\n');
    let doc = parse(&early).expect("opens");
    let before = NONE.with(Tolerance::OffsetBeforeToken);
    assert_eq!(doc.recovery().tolerances(), before);
    assert_eq!(doc.recovery().rebuild(), None);
    // `%` and a line feed between that LF and the header: no section at the offset.
    let mut comment = early.clone();
    comment.splice(at..at, *b"%\n");
    let at_comment = bad("comment before a cross-reference stream's object", at - 1);
    assert_eq!(parse_err(&comment), at_comment);
}

/// The white space before an `/XRefStm` stream's header is charged through the whole open
/// (S3.4 of PR #1498): with the lexing budget a slack alone, the hybrid file whose `/XRefStm` is
/// one byte early opens at one unit more than the exact one and, one unit short, fails with
/// the budget's limit error, never read as an ignored stream.
#[test]
fn white_space_at_xrefstm_is_charged_through_the_open() {
    let at = stream_at(&hybrid("", "", "ok"));
    let exact = hybrid("", &format!("/XRefStm {at}"), "ok");
    let early = hybrid("", &format!("/XRefStm {}", at.saturating_sub(1)), "ok");
    assert_eq!(exact.len(), early.len());
    let open = |data: &[u8], slack: usize| {
        let l = Limits {
            lex_budget_factor: 0,
            lex_budget_slack: slack,
            ..Limits::default()
        };
        XrefDocument::parse(data, &l).map(|doc| doc.recovery())
    };
    let least = (0..5000).find(|s| open(&exact, *s).is_ok()).unwrap_or(5000);
    assert!(least < 5000);
    assert_eq!(open(&exact, least), Ok(Recovery::with_tolerances(NONE)));
    let before = NONE.with(Tolerance::OffsetBeforeToken);
    assert_eq!(
        open(&early, least + 1),
        Ok(Recovery::with_tolerances(before))
    );
    let short = open(&early, least);
    assert!(
        matches!(short, Err(SyntaxError::LimitExceeded(_))),
        "{short:?}"
    );
}

/// A comment before a stream's header holds no section (#1027), so a `/Prev 0` that reaches a
/// stream past the file header is read as no `/Prev` (`PrevZero`), as qpdf and pdfinfo read
/// it, not as a bad section to rebuild from (S1.4 of PR #1498): the table's object 2 is read,
/// not the later definition a rebuild would take.
#[test]
fn a_prev_zero_at_a_header_before_a_stream_is_no_prev() {
    let mut out = b"%PDF-1.7\n".to_vec();
    let at = out.len();
    put_stream(
        &mut out,
        9,
        "/Size 10 /W [1 4 1] /Index [9 1]",
        &recs(&[(1, at, 0)]),
    );
    let one = put(&mut out, 1, CATALOG);
    let two = put(&mut out, 2, b"(table)");
    put(&mut out, 2, b"(later)");
    let table = put_table(
        &mut out,
        0,
        &[one, two],
        b"",
        "/Size 10 /Root 1 0 R /Prev 0",
    );
    tail(&mut out, table);
    let doc = parse(&out).expect("opens");
    let kinds = Tolerances::of(&[Tolerance::PrevZero]);
    assert_eq!(doc.recovery(), Recovery::with_tolerances(kinds));
    assert_eq!(value(&doc, 2), string("table"));
}

/// A stream section read past white space starts at its header (#1027), which a `/Prev 0` is
/// compared by (R2.1 of PR #1219): a file without a header whose one section is a stream
/// after two line feeds, read at `startxref 1` (the second), and whose `/Prev 0` (the first)
/// leads back to it, ends the chain there (`PrevZero`) instead of reading the section again,
/// which overlaps it.
#[test]
fn a_prev_zero_back_to_a_stream_past_white_space_ends_the_chain() {
    let build = |catalog: usize| {
        let mut out = b"\n\n".to_vec();
        let d = recs(&[(0, 0, 255), (1, 2, 0), (1, catalog, 0)]);
        put_stream(&mut out, 1, "/Size 3 /W [1 4 1] /Root 2 0 R /Prev 0", &d);
        let at = put(&mut out, 2, CATALOG);
        tail(&mut out, 1);
        (out, at)
    };
    let (_, catalog) = build(0);
    let (data, again) = build(catalog);
    assert_eq!(again, catalog);
    let doc = parse(&data).expect("opens");
    let kinds = Tolerances::of(&[Tolerance::OffsetBeforeToken, Tolerance::PrevZero]);
    assert_eq!(doc.recovery(), Recovery::with_tolerances(kinds));
    assert!(value(&doc, 2).is_ok_and(|o| o.as_dict().is_some()));
}

/// `max_xref_entries` counts every `/Index` subsection and every section of a chain, tables
/// and streams alike: at the limit the file opens, one past it fails (a stream's subsection
/// before its records are read, a table's entry once it is read, #1141).
#[test]
fn the_entry_limit_counts_streams_and_tables() {
    // A stream section of 5 entries over a table section of 2 (`/Prev`).
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let table = put_table(&mut out, 0, &[one], b"", "/Size 2 /Root 1 0 R");
    let two = put(&mut out, 2, b"(two)");
    let at = out.len();
    let d = recs(&[(1, two, 0), (1, at, 0), (0, 0, 0), (0, 0, 0), (0, 0, 0)]);
    put_stream(
        &mut out,
        3,
        &format!("/Size 6 /W [1 4 1] /Index [2 2 4 3] /Prev {table}"),
        &d,
    );
    tail(&mut out, at);
    assert_eq!(with_limits(&out, 7, 2), Ok(()));
    assert_eq!(value_in(&out, 2), string("two"));
    assert_eq!(with_limits(&out, 6, 2), Err(ENTRIES));
    // A count past the limit with no records behind it is short data, charged nothing
    // (R3.1 of PR #1026).
    let huge = usual(&[CATALOG], "/Size 3 /W [1 4 1] /Index [0 3 3 2097150]");
    assert_bad(&huge, "cross-reference stream data too short", "huge");
}

/// `/Prev` chains mix tables and streams in both directions; the newest entry wins; a loop is
/// malformed as between tables.
#[test]
fn prev_chains_mix_tables_and_streams() {
    // Old: a table with object 2 = (old). New: a stream with object 2 = (new), `/Prev` the table.
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let old = put(&mut out, 2, b"(old)");
    let table = put_table(&mut out, 0, &[one, old], b"", "/Size 3 /Root 1 0 R");
    let new = put(&mut out, 2, b"(new)");
    let at = out.len();
    let d = recs(&[(1, new, 0), (1, at, 0)]);
    put_stream(
        &mut out,
        3,
        &format!("/Size 4 /W [1 4 1] /Index [2 2] /Prev {table}"),
        &d,
    );
    let mut stream_over_table = out.clone();
    tail(&mut stream_over_table, at);
    let doc = parse(&stream_over_table).expect("opens");
    assert_eq!(value(&doc, 2), string("new"));
    // The table is read (object 1 is only there), but not its `/Root`: since ADR 0039 point 3
    // `/Root` comes from the newest trailer only, here the stream's, which has none.
    assert!(value(&doc, 1).is_ok_and(|o| o.as_dict().is_some()));
    assert_eq!(doc.trailer().get(b"Root"), None);
    // A table over that stream: object 2 = (newest), `/Prev` the stream.
    let newest = put(&mut out, 2, b"(newest)");
    let top = put_table(&mut out, 2, &[newest], b"", &format!("/Size 4 /Prev {at}"));
    tail(&mut out, top);
    let doc = parse(&out).expect("opens");
    assert_eq!(value(&doc, 2), string("newest"));
    assert!(value(&doc, 1).is_ok_and(|o| o.as_dict().is_some()));
    // A stream whose `/Prev` is itself.
    let mut looped = b"%PDF-1.7\n".to_vec();
    let one = put(&mut looped, 1, CATALOG);
    let at = looped.len();
    let d = recs(&[(0, 0, 255), (1, one, 0), (1, at, 0)]);
    put_stream(
        &mut looped,
        2,
        &format!("/Size 3 /W [1 4 1] /Root 1 0 R /Prev {at}"),
        &d,
    );
    tail(&mut looped, at);
    let looping = bad("/Prev loop in cross-reference chain", at);
    assert_eq!(parse_err(&looped), looping);
}

/// A hybrid file: objects 1 (catalog), 2 and 4 (written twice, `(stream)` then `(table)`); the
/// table lists 1 and 2, and object 4 by `table4` (`""` not, `"free"`, `"used"` the second
/// copy); the stream (object 5, `/Index [4 2]`) lists the first copy of 4, then itself, with
/// `data` `"ok"`, `"late"` (`/W [1 4 0]`: its second record is type 2, which needs a third
/// field, so it fails after the first is read), `"long"` (one byte over, read with
/// `XrefStreamDataLong`), `"longrec"` (a whole record over, likewise), `"short"` (one byte in
/// all), `"escape"` (`late` with a name the lexer reads by a tolerance) or `"huge"` (`/Index [4
/// 2097000]`). `xrefstm` goes in the trailer, `{at}` replaced by the stream's offset. Its
/// offsets don't depend on the trailer.
pub(crate) fn hybrid(table4: &str, xrefstm: &str, data: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let two = put(&mut out, 2, b"(two)");
    let four = put(&mut out, 4, b"(stream)");
    let alt = put(&mut out, 4, b"(table)");
    let at = out.len();
    let mut d = recs(&[(1, four, 0), (1, at, 0)]);
    let mut dict = "/Size 6 /W [1 4 1] /Index [4 2]".to_string();
    // Two records of `/W [1 4 0]`: object 4 in use, then a type 2 entry with no index field.
    let late = || {
        let mut d = recs(&[(1, four, 0), (2, at, 0)]);
        d.remove(5);
        d.pop();
        (d, "/Size 6 /W [1 4 0] /Index [4 2]".to_string())
    };
    match data {
        "late" => (d, dict) = late(),
        "long" => d.push(0),
        "longrec" => d.extend(recs(&[(1, four, 0)])),
        "short" => d.truncate(1),
        "escape" => {
            (d, dict) = late();
            dict.push_str(" /N#zz 1");
        }
        "huge" => dict = "/Size 6 /W [1 4 1] /Index [4 2097000]".to_string(),
        _ => {}
    }
    put_stream(&mut out, 5, &dict, &d);
    let trailer = format!(
        "/Size 6 /Root 1 0 R {}",
        xrefstm.replace("{at}", &at.to_string())
    );
    let more = match table4 {
        "free" => b"4 1\n0000000000 00001 f\r\n".to_vec(),
        "used" => format!("4 1\n{alt:010} 00000 n\r\n").into_bytes(),
        _ => Vec::new(),
    };
    let table = put_table(&mut out, 0, &[one, two], &more, &trailer);
    tail(&mut out, table);
    out
}

/// A hybrid file (§7.5.8.4): the table, then the `/XRefStm` stream, then `/Prev`, as qpdf,
/// mutool and pdfinfo read H1 and H3, and qpdf and mutool read H2 (specs/core/xref.md, Hybrid
/// files); every `/XRefStm` that isn't a readable stream leaves the table alone.
#[test]
fn a_hybrid_files_stream_comes_after_its_table() {
    let read = |table4: &str, xrefstm: &str, data: &str| {
        let file = hybrid(table4, xrefstm, data);
        let doc = parse(&file).expect("opens");
        (value(&doc, 4), doc.recovery().tolerances())
    };
    let stm = "/XRefStm {at}";
    let ignored = NONE.with(Tolerance::XRefStmIgnored);
    let null = Ok(Object::Null);
    // H1: only in the stream. H2: free in the table. H3: in use in both, the table's object.
    assert_eq!(read("", stm, "ok"), (string("stream"), NONE));
    assert_eq!(read("free", stm, "ok"), (null.clone(), NONE));
    assert_eq!(read("used", stm, "ok"), (string("table"), NONE));
    // A stream one byte over is read, its extra byte not (#1025).
    let long = NONE.with(Tolerance::XrefStreamDataLong);
    assert_eq!(read("", stm, "long"), (string("stream"), long));
    // S1.3 of PR #1371: its records count as a read stream's, the byte over not: the table's 3
    // entries and the stream's 2 open at `max_xref_entries` 5 and 2 sections, and fail one
    // under either.
    // R2.2: a whole record over is not counted either.
    assert_eq!(read("", stm, "longrec"), (string("stream"), long));
    for data in ["long", "longrec"].map(|d| hybrid("", stm, d)) {
        assert_eq!(with_limits(&data, 5, 2), Ok(()));
        assert_eq!(with_limits(&data, 4, 2), Err(ENTRIES));
        assert_eq!(with_limits(&data, 5, 1), Err(SECTIONS));
    }
    // Each `/XRefStm` that isn't a readable stream: the table alone, the kind set. A stream that
    // fails after its first record is read (`late`) contributes nothing, that record included.
    // An offset at the white space before the stream's header reads the stream, as qpdf, mutool
    // and pdfinfo read it (#1027; tests/xref_stream_offsets.rs has the whole neighborhood).
    let at = stream_at(&hybrid("", "", "ok"));
    let before = format!("/XRefStm {}", at.saturating_sub(1));
    let early = NONE.with(Tolerance::OffsetBeforeToken);
    assert_eq!(read("", &before, "ok"), (string("stream"), early));
    let inside = format!("/XRefStm {}", at.saturating_add(1));
    for (xrefstm, data) in [
        (inside.as_str(), "ok"),
        ("/XRefStm 9", "ok"),
        ("/XRefStm 999999", "ok"),
        ("/XRefStm -1", "ok"),
        ("/XRefStm ({at})", "ok"),
        (stm, "late"),
        (stm, "short"),
        // What the failed read noted is taken back: no `NameEscape`.
        (stm, "escape"),
    ] {
        assert_eq!(
            read("", xrefstm, data),
            (null.clone(), ignored),
            "{xrefstm} {data}"
        );
    }
    // `/XRefStm null` is no entry: nothing is set.
    assert_eq!(read("", "/XRefStm null", "ok"), (null.clone(), NONE));
    // P22 (#976, S1.6 of PR #1121): a repeated `/XRefStm` is read by its last entry, so the
    // readable stream is merged when its offset is last and not when a null is; the repeat is
    // reported (#1120).
    let repeated = Tolerances::of(&[Tolerance::RepeatedKey]);
    let last = "/XRefStm null /XRefStm {at}";
    assert_eq!(read("", last, "ok"), (string("stream"), repeated));
    assert_eq!(
        read("", "/XRefStm {at} /XRefStm null", "ok"),
        (null, repeated)
    );
    assert_eq!(
        read("", "/XRefStm 9 /XRefStm {at}", "ok"),
        (string("stream"), repeated)
    );
    // The merged stream is charged as a section (S2.5 of PR #1121): the table and the stream
    // open at `max_xref_sections` 2 and fail at 1, as the single entry does.
    for xrefstm in [last, "/XRefStm {at}"] {
        let data = hybrid("", xrefstm, "ok");
        assert_eq!(with_limits(&data, 9, 2), Ok(()), "{xrefstm}");
        assert_eq!(with_limits(&data, 9, 1), Err(SECTIONS), "{xrefstm}");
    }
}

/// P22 (#976, S1.7 of PR #1121): an older section reached by `/Prev` is a cross-reference
/// stream when its dictionary's last `/Type` is `/XRef`: object 2, listed only there, resolves.
/// Otherwise it is no section, the typed error at its offset. The stream's dictionary holds
/// exactly the `/Type` entries given (S2.6: not `put_stream`, which writes `/Type /XRef` first).
#[test]
fn a_prev_stream_is_read_by_its_last_type() {
    for (types, is_stream) in [
        ("/Type /Catalog /Type /XRef", true),
        ("/Type null /Type /XRef", true),
        ("/Type /Catalog", false),
        ("/Type /XRef /Type null", false),
        ("/Type /XRef /Type /Catalog", false),
        ("/Type /XRef", true),
    ] {
        let mut out = b"%PDF-1.7\n".to_vec();
        let one = put(&mut out, 1, CATALOG);
        let two = put(&mut out, 2, b"(old)");
        let at = out.len();
        let d = records(&[one, two], at);
        out.extend(
            format!(
                "3 0 obj\n<< {types} /Size 4 /W [1 4 1] /Root 1 0 R /Length {} >>\nstream\n",
                d.len()
            )
            .as_bytes(),
        );
        out.extend(&d);
        out.extend(b"\nendstream\nendobj\n");
        let top = put_table(
            &mut out,
            1,
            &[one],
            b"",
            &format!("/Size 4 /Root 1 0 R /Prev {at}"),
        );
        tail(&mut out, top);
        if is_stream {
            let doc = parse(&out).expect("opens");
            assert_eq!(value(&doc, 2), string("old"), "{types}");
        } else {
            assert_eq!(parse_err(&out), bad("expected 'xref'", at), "{types}");
        }
    }
}

/// A failed `/XRefStm` keeps its records' count, so `max_xref_entries` bounds every record read
/// (R2.1 of PR #1026), and an ignored one counts as no section (R1.1): the table (3 entries),
/// the `late` stream (2, counted, then failed) and an older table (1) at `/Prev` open at
/// `max_xref_entries` 6 and fail at 5. An `/XRefStm` past the end or at an object that is no
/// stream opens at `max_xref_sections` 1. A failed stream two tables name is read once: with
/// the older table naming it too, 6 still opens.
#[test]
fn an_ignored_xrefstm_counts_nothing() {
    let with_prev = |prev: usize| hybrid("", &format!("/XRefStm {{at}} /Prev {prev:010}"), "late");
    let older = with_prev(0).len();
    let mut data = with_prev(older);
    assert_eq!(data.len(), older);
    let mut twice = data.clone();
    data.extend(b"xref\n7 1\n0000000009 00000 n\r\ntrailer\n<< /Size 8 >>\n");
    assert_eq!(with_limits(&data, 6, 9), Ok(()));
    assert_eq!(with_limits(&data, 5, 9), Err(ENTRIES));
    let at = stream_at(&twice);
    let older = format!("xref\n7 1\n0000000009 00000 n\r\ntrailer\n<< /Size 8 /XRefStm {at} >>\n");
    twice.extend(older.as_bytes());
    assert_eq!(with_limits(&twice, 6, 9), Ok(()));
    // A failed stream whose `/Index` claims more records than its data holds charges none: the
    // table's 3 entries open at 3 (R3.1 of PR #1026).
    assert_eq!(
        with_limits(&hybrid("", "/XRefStm {at}", "huge"), 3, 9),
        Ok(())
    );
    for xrefstm in ["/XRefStm 999999", "/XRefStm 9"] {
        let data = hybrid("", xrefstm, "ok");
        assert_eq!(with_limits(&data, 9, 1), Ok(()), "{xrefstm}");
    }
}

/// A stream two tables name (an update that copies `/XRefStm`) is read once: it counts once as
/// a section and its entries once (R1.4 of PR #1026).
#[test]
fn a_stream_named_twice_is_read_once() {
    let with_prev = |prev: usize| hybrid("", &format!("/XRefStm {{at}} /Prev {prev:010}"), "ok");
    let older = with_prev(0).len();
    let mut data = with_prev(older);
    let at = stream_at(&data);
    data.extend(
        format!("xref\n3 1\n0000000009 00000 n\r\ntrailer\n<< /Size 6 /XRefStm {at} >>\n")
            .as_bytes(),
    );
    // 3 + 2 + 1 entries; 2 tables and 1 stream.
    assert_eq!(with_limits(&data, 6, 3), Ok(()));
    assert_eq!(with_limits(&data, 6, 2), Err(SECTIONS));
    assert_eq!(value_in(&data, 4), string("stream"));
    // No tolerance but the older table's place after `%%EOF`.
    let layout = NONE.with(Tolerance::StartxrefLayout);
    assert_eq!(parse(&data).expect("opens").recovery().tolerances(), layout);
}

/// A filtered `/XRefStm` is ignored until #1024 (the table read alone, as before #575), and a
/// limit met while reading it fails the open.
#[test]
fn a_hybrid_stream_that_is_filtered_or_over_a_limit() {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let two = put(&mut out, 2, b"(two)");
    let at = out.len();
    let filtered = |filter: &str| {
        let mut out = out.clone();
        let d = recs(&[(1, two, 0), (1, at, 0)]);
        put_stream(
            &mut out,
            3,
            &format!("/Size 4 /W [1 4 1] /Index [2 2] {filter}"),
            &d,
        );
        let trailer = format!("/Size 4 /Root 1 0 R /XRefStm {at}");
        let table = put_table(&mut out, 0, &[one], b"", &trailer);
        tail(&mut out, table);
        out
    };
    let plain = filtered("");
    assert_eq!(value_in(&plain, 2), string("two"));
    let flate = filtered("/Filter /FlateDecode");
    let doc = parse(&flate).expect("opens");
    assert_eq!(value(&doc, 2), Ok(Object::Null));
    let ignored = NONE.with(Tolerance::XRefStmIgnored);
    assert_eq!(doc.recovery().tolerances(), ignored);
    // 2 table entries and 2 stream entries: 4 opens, 3 fails; the stream counts as a section.
    assert_eq!(with_limits(&plain, 4, 2), Ok(()));
    assert_eq!(with_limits(&plain, 3, 2), Err(ENTRIES));
    assert_eq!(with_limits(&plain, 4, 1), Err(SECTIONS));
}

/// ADR 0022 point 5: an encryption dictionary in an object stream, or a reference in it to an
/// object in one, is malformed; the stream's dictionary is the trailer that selects `/Encrypt`.
#[test]
fn encryption_and_object_streams() {
    let open = |encrypt: &str, extra: &str| {
        let dict = format!("<< /Filter /Standard /V 1 /R 2 /O <00> /U <00> /P -4 {extra}>>");
        let trailer = format!("/Size 5 /W [1 4 1] /Root 1 0 R {encrypt} /ID [<01> <02>]");
        // Object 4 is compressed, in object stream 3.
        let data = stream_file(&[CATALOG, dict.as_bytes()], &trailer, |o, at| {
            recs(&[
                (0, 0, 255),
                (1, o[0], 0),
                (1, o[1], 0),
                (1, at, 0),
                (2, 3, 0),
            ])
        });
        match XrefDocument::open(&data, &Limits::default()) {
            Ok(Opened::Encrypted(_)) => Ok(()),
            Ok(Opened::Plain(_)) => panic!("plain"),
            Err(SyntaxError::Malformed { what, .. }) => Err(what),
            Err(e) => panic!("{e:?}"),
        }
    };
    assert_eq!(open("/Encrypt 2 0 R", ""), Ok(()));
    let inside = Err("/Encrypt in an object stream");
    assert_eq!(open("/Encrypt 4 0 R", ""), inside);
    let referencing = Err("/Encrypt references an object in an object stream");
    assert_eq!(open("/Encrypt 2 0 R", "/X 4 0 R "), referencing);
    // A reference to a free number is not one in an object stream.
    assert_eq!(open("/Encrypt 2 0 R", "/X 9 0 R "), Ok(()));
    // A direct dictionary in the stream's dictionary: the same check over its values (R1.6).
    let direct = |extra: &str| {
        format!("/Encrypt << /Filter /Standard /V 1 /R 2 /O <00> /U <00> /P -4 {extra}>>")
    };
    assert_eq!(open(&direct(""), ""), Ok(()));
    assert_eq!(open(&direct("/X 4 0 R "), ""), referencing);
}

/// The lexing budget covers the stream read on every outcome, as the look-ahead's (ADR 0021,
/// specs/core/streams.md): each file lexes `n` bytes up to its answer, so a budget of `n - 1`
/// fails with the limit and `n` gives the answer. The data is not lexed (the `Ok` row's data
/// `ab`, an unknown type 0x61, is read as a record).
#[test]
fn the_stream_read_is_inside_the_lexing_budget() {
    let (x, end) = ("<< /Type /XRef", "/Length 2 >> stream\nab\nendstream");
    for (body, n, answer) in [
        (
            format!("{x} >> stream\nab"),
            56,
            Err(bad("stream without endstream", 34)),
        ),
        (
            format!("{x} >> stream ab"),
            36,
            Err(bad("no end-of-line marker after stream", 34)),
        ),
        (
            format!("{x} {end}"),
            56,
            Err(bad("invalid /W in cross-reference stream", 0)),
        ),
        (format!("{x} /Filter /A {end}"), 67, Err(FILTERED)),
        (format!("{x} /W [1 1 0] /Size 1 {end}"), 78, Ok(())),
    ] {
        let mut data = format!("12 0 obj {body}").into_bytes();
        data.extend(b"\nstartxref\n0\n%%EOF");
        let with_slack = |slack| {
            let l = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: slack,
                ..Limits::default()
            };
            // The chain read's own budget checks: since #1032 a `Malformed` answer starts the
            // rebuild, which charges more.
            chain_only(&data, &l, false).0
        };
        let spent = SyntaxError::LimitExceeded("bytes lexed per job");
        assert_eq!(with_slack(n - 1), Err(spent), "{body}");
        assert_eq!(with_slack(n), answer, "{body}");
    }
}

/// #869 (R1.4 and S1.1 of PR #1043): the newest section decides whether it is a table or a
/// stream. A stream over a table whose trailer has `/Encrypt 9 0 R`: with the stream's own
/// `/Root 1 0 R` and no `/Encrypt`, the document is plain with `EncryptAbsentOverOlder`, as
/// qpdf 12.4.2, mutool 1.28.6 and pdfinfo 26.11.0 read it (2026-12-07: not encrypted, 1
/// page); without that `/Root` it decides nothing and the older value is refused (there qpdf
/// finds no `/Root`, mutool no page tree, and pdfinfo opens it: the engines split).
#[test]
fn a_newest_stream_without_encrypt_decides_as_a_table_does() {
    let build = |root: &str| {
        let mut out = b"%PDF-1.7\n".to_vec();
        let one = put(&mut out, 1, CATALOG);
        let two = put(&mut out, 2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
        let three = put(
            &mut out,
            3,
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] >>",
        );
        let table = put_table(
            &mut out,
            0,
            &[one, two, three],
            b"",
            "/Size 4 /Root 1 0 R /Encrypt 9 0 R",
        );
        let at = out.len();
        let d = recs(&[(1, at, 0)]);
        put_stream(
            &mut out,
            4,
            &format!("/Size 5 /W [1 4 1] /Index [4 1] {root} /Prev {table}"),
            &d,
        );
        tail(&mut out, at);
        out
    };
    let data = build("/Root 1 0 R");
    let doc = parse(&data).expect("opens");
    assert_eq!(
        doc.recovery().tolerances(),
        NONE.with(Tolerance::EncryptAbsentOverOlder)
    );
    assert!(matches!(
        XrefDocument::open(&data, &Limits::default()),
        Ok(Opened::Plain(_))
    ));
    assert_eq!(
        parse_err(&build("")),
        SyntaxError::Unsupported("encrypted documents")
    );
}

/// #869 (S2.1 of PR #1043): the other section order and a long chain. A newest table with
/// `/Root 1 0 R` and no `/Encrypt` over a stream whose dictionary has `/Encrypt 9 0 R`, and a
/// table chain whose oldest trailer has `/Encrypt 9 0 R` under eight updates without it, are
/// plain with `EncryptAbsentOverOlder`, as qpdf 12.4.2, mutool 1.28.6 and pdfinfo 26.11.0 read
/// them (2026-12-07: not encrypted, 1 page each, the newest page's `/MediaBox`).
#[test]
fn a_newest_table_without_encrypt_decides_over_a_stream_and_a_long_chain() {
    let mut files = Vec::new();
    // A table over a stream.
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let two = put(&mut out, 2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    let three = put(
        &mut out,
        3,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] >>",
    );
    let at = out.len();
    let d = recs(&[
        (0, 0, 255),
        (1, one, 0),
        (1, two, 0),
        (1, three, 0),
        (1, at, 0),
    ]);
    put_stream(
        &mut out,
        4,
        "/Size 5 /W [1 4 1] /Root 1 0 R /Encrypt 9 0 R",
        &d,
    );
    let page = put(
        &mut out,
        3,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 20 20] >>",
    );
    let top = put_table(
        &mut out,
        3,
        &[page],
        b"",
        &format!("/Size 5 /Root 1 0 R /Prev {at}"),
    );
    tail(&mut out, top);
    files.push(out);
    // Nine table sections, the oldest with /Encrypt.
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let two = put(&mut out, 2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    let three = put(
        &mut out,
        3,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] >>",
    );
    let mut prev = put_table(
        &mut out,
        0,
        &[one, two, three],
        b"",
        "/Size 4 /Root 1 0 R /Encrypt 9 0 R",
    );
    tail(&mut out, prev);
    for width in 11..19 {
        let page = put(
            &mut out,
            3,
            format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} 10] >>").as_bytes(),
        );
        prev = put_table(
            &mut out,
            3,
            &[page],
            b"",
            &format!("/Size 4 /Root 1 0 R /Prev {prev}"),
        );
        tail(&mut out, prev);
    }
    files.push(out);
    for (i, (data, width)) in files.iter().zip([20, 18]).enumerate() {
        let doc = parse(data).expect("opens");
        // The newest page, as the three engines show it.
        let page = value(&doc, 3).ok();
        let got = page
            .as_ref()
            .and_then(|p| p.as_dict())
            .and_then(|d| d.get(b"MediaBox"));
        let want = Object::Array(
            [0, 0, width, if i == 0 { 20 } else { 10 }]
                .into_iter()
                .map(Object::Integer)
                .collect(),
        );
        assert_eq!(got, Some(&want), "{i}");
        assert_eq!(
            doc.recovery().tolerances(),
            NONE.with(Tolerance::EncryptAbsentOverOlder),
            "{i}"
        );
        // And the document `open` returns (S3.3 of PR #1043).
        let Ok(Opened::Plain(opened)) = XrefDocument::open(data, &Limits::default()) else {
            panic!("{i}: not plain");
        };
        assert_eq!(value(&opened, 3).ok(), page, "{i}");
        assert_eq!(
            opened.recovery().tolerances(),
            NONE.with(Tolerance::EncryptAbsentOverOlder),
            "{i}"
        );
    }
}

/// #1120: the entries read notes a repeated `/W`, `/Index` and, without `/Index`, `/Size` in
/// the document's budget; a repeat of a key it doesn't read there (`/Size` beside `/Index`,
/// `/Prev`) notes nothing. In a file `/Size` is a trailer entry too, which the chain read notes
/// first, so this calls the entries read alone.
#[test]
fn the_entries_read_notes_the_keys_it_reads_repeated() {
    use crate::lexer::LexBudget;
    use crate::xref_stream::read_entries;
    let raw = [1u8, 0, 0, 0, 9, 0, 0];
    let limits = Limits::default();
    for (dict, repeated) in [
        ("/W [1 4 2] /Size 1", false),
        ("/W [1 4 2] /W [1 4 2] /Size 1", true),
        ("/W [1 4 2] /Size 1 /Size 1", true),
        ("/W [1 4 2] /Index [0 1] /Index [0 1]", true),
        ("/W [1 4 2] /Index [0 1] /Size 1 /Size 1", false),
        ("/W [1 4 2] /Size 1 /Prev 0 /Prev 0", false),
    ] {
        let src = format!("<< {dict} >>");
        let budget = LexBudget::new(src.len(), &limits);
        let parsed = crate::lexer::Parser::new(src.as_bytes(), 0, &limits, &budget).parse_object();
        let Ok(Object::Dict(d)) = parsed else {
            panic!("{dict}: {parsed:?}");
        };
        let (mut entries, mut total) = (Vec::new(), 0);
        let data = crate::input::Input::from(&raw);
        read_entries(
            (data, 0..raw.len()),
            &d,
            0,
            &limits,
            &budget,
            &mut entries,
            &mut total,
        )
        .unwrap_or_else(|e| panic!("{dict}: {e}"));
        assert_eq!(entries.len(), 1, "{dict}");
        let want = if repeated {
            Tolerances::of(&[Tolerance::RepeatedKey])
        } else {
            NONE
        };
        assert_eq!(budget.noted(), want, "{dict}");
    }
}

/// #980 (PR #1320 R1.1, S1.3): what the chain read noted while it read a cross-reference
/// stream (the start of its data, a repeated key of its dictionary) goes with the view, so a new
/// job keeps it, as it keeps the chain read's own kinds. The control notes nothing.
#[test]
fn the_chain_reads_stream_kinds_stay_with_the_view() {
    use crate::Recovery;
    use crate::doc_state::Operation;
    let plain = usual(&[CATALOG], "/Size 3 /W [1 4 1]");
    let at = plain
        .windows(9)
        .position(|w| w == b">>\nstream")
        .expect("the stream");
    let mut cr = plain.clone();
    // `>>\nstream\n` → `>>\nstream\r`: a lone CR, and no offset moves.
    if let Some(b) = cr.get_mut(at.saturating_add(9)) {
        *b = b'\r';
    }
    let repeated = usual(&[CATALOG], "/Size 3 /Size 3 /W [1 4 1]");
    for (name, data, want) in [
        ("plain", plain, NONE),
        ("cr", cr, Tolerances::of(&[Tolerance::StreamDataStart])),
        (
            "repeated",
            repeated,
            Tolerances::of(&[Tolerance::RepeatedKey]),
        ),
    ] {
        let mut doc = parse(&data).expect(name);
        assert_eq!(doc.recovery(), Recovery::with_tolerances(want), "{name}");
        doc.begin(Operation::new(1)).expect(name);
        assert_eq!(doc.recovery(), Recovery::with_tolerances(want), "{name}");
    }
}

/// PR #1320 R1.3: an `/XRefStm` stream read and then ignored (`late`: it fails after its body
/// is read) takes back the stream kinds its body noted, as it takes back `NameEscape`: with a
/// lone CR after `stream`, the table is read alone with `XRefStmIgnored` only. The control: the
/// same start on a readable stream (`ok`) reports `StreamDataStart`.
#[test]
fn an_ignored_xrefstm_takes_back_its_stream_kinds() {
    let cr = |data: &str| {
        let mut file = hybrid("", "/XRefStm {at}", data);
        let at = file
            .windows(9)
            .position(|w| w == b">>\nstream")
            .expect("the stream");
        if let Some(b) = file.get_mut(at.saturating_add(9)) {
            *b = b'\r';
        }
        let doc = parse(&file).expect("opens");
        (value(&doc, 4), doc.recovery().tolerances())
    };
    assert_eq!(
        cr("late"),
        (Ok(Object::Null), NONE.with(Tolerance::XRefStmIgnored))
    );
    assert_eq!(
        cr("ok"),
        (string("stream"), NONE.with(Tolerance::StreamDataStart))
    );
}

/// R1.1 of PR #1371: an `/XRefStm` stream whose records are read with bytes left over (noting
/// `XrefStreamDataLong`) and that is then ignored takes the kind back. Its extra bytes hold the
/// table section itself, so the stream overlaps the table, a section already read, once its
/// records are read: the table is read alone, with `XRefStmIgnored` only.
#[test]
fn an_ignored_long_xrefstm_takes_back_its_kind() {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let two = put(&mut out, 2, b"(two)");
    let four = put(&mut out, 4, b"(stream)");
    let at = out.len();
    let mut data = recs(&[(1, four, 0), (1, at, 0)]);
    let trailer = format!("/Size 6 /Root 1 0 R /XRefStm {at}");
    put_table(&mut data, 0, &[one, two], b"", &trailer);
    put_stream(&mut out, 5, "/Size 6 /W [1 4 1] /Index [4 2]", &data);
    let table = out
        .windows(7)
        .position(|w| w == b"xref\n0 ")
        .expect("the table");
    tail(&mut out, table);
    let doc = parse(&out).expect("opens");
    let ignored = NONE.with(Tolerance::XRefStmIgnored);
    assert_eq!(
        (value(&doc, 4), value(&doc, 2), doc.recovery().tolerances()),
        (Ok(Object::Null), string("two"), ignored)
    );
}
