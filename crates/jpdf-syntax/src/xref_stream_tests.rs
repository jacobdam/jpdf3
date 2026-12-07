//! Cross-reference streams and hybrid files (#575; ISO 32000-2 §7.5.8; specs/core/xref.md,
//! Tests): one test per member of each set the reader distinguishes (`/W`, `/Index`, entry
//! types, data length, `/Filter`, limits, `/Prev` mixes, `/XRefStm` outcomes).

use crate::xref_stream::{FILTERED, MAX_FIELD_WIDTH};
use crate::{Limits, ObjRef, Object, Opened, SyntaxError, Tolerance, Tolerances, XrefDocument};

const CATALOG: &[u8] = b"<< /Type /Catalog /Pages 2 0 R >>";
const PAGES: &[u8] = b"<< /Type /Pages /Kids [] /Count 0 >>";

fn obj(num: u32) -> ObjRef {
    ObjRef { num, generation: 0 }
}

fn bad(what: &'static str, offset: usize) -> SyntaxError {
    SyntaxError::Malformed { what, offset }
}

/// A big-endian field of `width` bytes.
fn field(value: u64, width: usize) -> Vec<u8> {
    value.to_be_bytes()[8usize.checked_sub(width).unwrap()..].to_vec()
}

/// One record of `/W [1 4 1]`.
fn rec(kind: u8, f2: u64, f3: u64) -> Vec<u8> {
    let mut r = vec![kind];
    r.extend(field(f2, 4));
    r.extend(field(f3, 1));
    r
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

/// `%PDF-1.7`, objects 1.. (`bodies`), then the cross-reference stream (the next number) with
/// `dict` and the data `data` builds from the objects' offsets and its own.
fn stream_file(bodies: &[&[u8]], dict: &str, data: impl Fn(&[usize], usize) -> Vec<u8>) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let offsets: Vec<usize> = (1..)
        .zip(bodies)
        .map(|(n, b)| put(&mut out, n, b))
        .collect();
    let at = out.len();
    put_stream(
        &mut out,
        bodies.len().saturating_add(1),
        dict,
        &data(&offsets, at),
    );
    tail(&mut out, at);
    out
}

/// The usual records: object 0 free, each object in use, then the stream itself.
fn records(offsets: &[usize], at: usize) -> Vec<u8> {
    let mut d = rec(0, 0, 255);
    for o in offsets.iter().chain([&at]) {
        d.extend(rec(1, *o as u64, 0));
    }
    d
}

/// A file of `bodies` whose one section is a stream of the usual records, `/W [1 4 1]`.
fn plain(bodies: &[&[u8]]) -> Vec<u8> {
    let size = bodies.len().saturating_add(2);
    stream_file(
        bodies,
        &format!("/Size {size} /W [1 4 1] /Root 1 0 R"),
        records,
    )
}

fn parse(data: &[u8]) -> Result<XrefDocument<'_>, SyntaxError> {
    XrefDocument::parse(data, &Limits::default())
}

fn parse_err(data: &[u8]) -> SyntaxError {
    parse(data).map(|_| ()).expect_err("must fail")
}

fn value(doc: &XrefDocument<'_>, num: u32) -> Result<Object, SyntaxError> {
    doc.resolve(obj(num)).map(|v| (*v).clone())
}

fn string(s: &str) -> Object {
    Object::String(s.as_bytes().to_vec())
}

/// Where the stream object starts in `data` (the last `N 0 obj` whose dictionary is `/XRef`).
fn stream_at(data: &[u8]) -> usize {
    data.windows(14)
        .rposition(|w| w == b"<< /Type /XRef")
        .and_then(|i| data[..i].windows(4).rposition(|w| w == b"obj\n"))
        .map(|i| {
            data[..i]
                .iter()
                .rposition(|b| *b == b'\n')
                .map_or(0, |n| n.saturating_add(1))
        })
        .expect("a stream")
}

#[test]
fn a_stream_section_reads_like_a_table() {
    let data = plain(&[CATALOG, PAGES, b"(three)"]);
    let doc = parse(&data).expect("opens");
    assert_eq!(value(&doc, 3), Ok(string("three")));
    assert_eq!(value(&doc, 0), Ok(Object::Null));
    assert_eq!(value(&doc, 9), Ok(Object::Null));
    assert_eq!(
        doc.trailer().get(b"Root"),
        Some(&Object::Ref(obj(1))),
        "the stream's dictionary is the trailer"
    );
    assert_eq!(doc.trailer().get(b"Size"), Some(&Object::Integer(5)));
    assert!(doc.recovery().is_intact());
    // The stream object itself resolves, as an object at its own section's offset.
    assert!(matches!(value(&doc, 4), Ok(Object::Stream(_))));
}

/// `/W`: every malformed shape, each width at the maximum and one past, and the defaults of a
/// width 0 (§7.5.8.2): type 1 for the first field, generation 0 for the third.
#[test]
fn widths_are_checked_and_defaulted() {
    let invalid = "invalid /W in cross-reference stream";
    let with_w = |w: &str| stream_file(&[CATALOG, b"(two)"], &format!("/Size 4 /W {w}"), records);
    for w in [
        "[1 4]",
        "[1 4 1 0]",
        "[1 4 (1)]",
        "[1 -1 1]",
        "[1 0 1]",
        "[9 4 1]",
        "[1 9 1]",
        "[1 4 9]",
        "5",
        "[1 4 1.0]",
        "[1 4 2 0 R]",
    ] {
        let data = with_w(w);
        assert_eq!(parse_err(&data), bad(invalid, stream_at(&data)), "{w}");
    }
    let data = stream_file(&[CATALOG], "/Size 3", records);
    assert_eq!(parse_err(&data), bad(invalid, stream_at(&data)), "no /W");
    // Each field at MAX_FIELD_WIDTH bytes reads.
    assert_eq!(MAX_FIELD_WIDTH, 8);
    let wide = stream_file(&[CATALOG, b"(two)"], "/Size 4 /W [8 8 8]", |offsets, at| {
        let mut d = Vec::new();
        for (kind, f2) in [(0, 0), (1, offsets[0]), (1, offsets[1]), (1, at)] {
            d.extend(field(kind, 8));
            d.extend(field(f2 as u64, 8));
            d.extend(field(0, 8));
        }
        d
    });
    assert_eq!(value(&parse(&wide).expect("opens"), 2), Ok(string("two")));
    // No type field: every entry is type 1. No generation field: generation 0.
    let defaults = stream_file(
        &[CATALOG, b"(two)"],
        "/Size 3 /Index [1 2] /W [0 4 0]",
        |o, _| o.iter().flat_map(|o| field(*o as u64, 4)).collect(),
    );
    assert_eq!(
        value(&parse(&defaults).expect("opens"), 2),
        Ok(string("two"))
    );
}

/// `/Index`: absent (`[0 Size]`, so `/Size` must be a non-negative integer), null (absent),
/// several subsections, and every malformed pair.
#[test]
fn index_pairs_are_checked() {
    let invalid = "invalid /Index in cross-reference stream";
    // Objects 1 and 2 as two subsections, the stream object left out.
    let two = |index: &str| {
        stream_file(
            &[CATALOG, b"(two)"],
            &format!("/Size 4 /W [1 4 1] {index}"),
            |o, _| {
                let mut d = rec(1, o[0] as u64, 0);
                d.extend(rec(1, o[1] as u64, 0));
                d
            },
        )
    };
    let doc_data = two("/Index [1 1 2 1]");
    assert_eq!(
        value(&parse(&doc_data).expect("opens"), 2),
        Ok(string("two"))
    );
    for index in [
        "/Index [1 1 2]",
        "/Index [1]",
        "/Index [-1 2]",
        "/Index [4294967296 2]",
        "/Index [1 -2]",
        "/Index [1 (2)]",
        "/Index [(1) 2]",
        "/Index 5",
    ] {
        let data = two(index);
        assert_eq!(parse_err(&data), bad(invalid, stream_at(&data)), "{index}");
    }
    // The largest start reads; one subsection past u32::MAX objects is malformed.
    let top = two("/Index [4294967295 1 1 1]");
    assert!(parse(&top).is_ok());
    let past = two("/Index [4294967295 2]");
    assert_eq!(
        parse_err(&past),
        bad("object number out of range", stream_at(&past))
    );
    // `/Index` absent or null: `[0 Size]`.
    let full = |size: &str, index: &str| {
        stream_file(&[CATALOG], &format!("{size} /W [1 4 1] {index}"), records)
    };
    assert!(parse(&full("/Size 3", "")).is_ok());
    assert!(parse(&full("/Size 3", "/Index null")).is_ok());
    for size in ["", "/Size -1", "/Size (3)", "/Size 3.0"] {
        let data = full(size, "");
        assert_eq!(
            parse_err(&data),
            bad("cross-reference stream without /Size", stream_at(&data)),
            "{size:?}"
        );
    }
}

/// The data holds exactly the records `/Index` asks for: one byte short or one over is
/// malformed (qpdf reads the longer one with a warning; #1025 measures it).
#[test]
fn data_length_must_match_the_records() {
    let with = |extra: &[u8], cut: usize| {
        stream_file(&[CATALOG], "/Size 3 /W [1 4 1]", |o, at| {
            let mut d = records(o, at);
            d.truncate(d.len() - cut);
            d.extend(extra);
            d
        })
    };
    assert!(parse(&with(b"", 0)).is_ok());
    let short = with(b"", 1);
    assert_eq!(
        parse_err(&short),
        bad("cross-reference stream data too short", stream_at(&short))
    );
    let long = with(b"\x00", 0);
    assert_eq!(
        parse_err(&long),
        bad("cross-reference stream data too long", stream_at(&long))
    );
}

/// Entry types (§7.5.8.3, Table 18): 0 free, 1 in use (an offset at or past the end read as free,
/// as in a table), 2 compressed (resolving it is `Unsupported` until #576, at generation 0
/// only), any other type null; each field's range.
#[test]
fn entry_types_resolve_as_table_18_says() {
    let compressed = SyntaxError::Unsupported("compressed objects");
    // Object 2 is `entry` (/W [1 8 4]).
    let with = |kind: u64, f2: u64, f3: u64| {
        stream_file(&[CATALOG, b"(two)"], "/Size 4 /W [1 8 4]", move |o, at| {
            let mut d = Vec::new();
            for (k, a, b) in [
                (0, 0, 0),
                (1, o[0] as u64, 0),
                (kind, f2, f3),
                (1, at as u64, 0),
            ] {
                d.extend(field(k, 1));
                d.extend(field(a, 8));
                d.extend(field(b, 4));
            }
            d
        })
    };
    let two_at = |data: &[u8]| data.windows(7).position(|w| w == b"2 0 obj").unwrap_or(0) as u64;
    let probe = with(1, 0, 0);
    let at = two_at(&probe);
    let resolve = |kind, f2, f3, generation| {
        let data = with(kind, f2, f3);
        let doc = parse(&data).map_err(|e| (e, Tolerances::NONE))?;
        let got = doc.resolve(ObjRef { num: 2, generation });
        Ok::<_, (SyntaxError, Tolerances)>((got.map(|v| (*v).clone()), doc.recovery().tolerances()))
    };
    let none = Tolerances::NONE;
    let past = Tolerances::NONE.with(Tolerance::OffsetPastEnd);
    let null = Ok(Object::Null);
    let two = Ok(string("two"));
    let file_len = probe.len() as u64;
    for (kind, f2, f3, generation, want) in [
        (1, at, 0, 0, Ok((two.clone(), none))),
        // The largest generation is kept: the reference reaches the header, which says 0.
        (
            1,
            at,
            65535,
            65535,
            Ok((
                Err(bad(
                    "object header does not match xref",
                    usize::try_from(at).unwrap(),
                )),
                none,
            )),
        ),
        (1, at, 0, 1, Ok((null.clone(), none))),
        (0, at, 0, 0, Ok((null.clone(), none))),
        (3, at, 0, 0, Ok((null.clone(), none))),
        (255, at, 0, 0, Ok((null.clone(), none))),
        (1, file_len, 0, 0, Ok((null.clone(), past))),
        (
            1,
            file_len - 1,
            0,
            0,
            Ok((
                Err(bad(
                    "object header does not match xref",
                    usize::try_from(file_len).unwrap().saturating_sub(1),
                )),
                none,
            )),
        ),
        (1, u64::from(u32::MAX) + 1, 0, 0, Ok((null.clone(), past))),
        (2, 7, 0, 0, Ok((Err(compressed.clone()), none))),
        (2, 7, 65535, 0, Ok((Err(compressed.clone()), none))),
        (2, 7, 65536, 0, Ok((Err(compressed.clone()), none))),
        (
            2,
            u64::from(u32::MAX),
            3,
            0,
            Ok((Err(compressed.clone()), none)),
        ),
        (2, 7, 0, 1, Ok((null.clone(), none))),
    ] {
        assert_eq!(
            resolve(kind, f2, f3, generation),
            want,
            "type {kind} {f2} {f3} gen {generation}"
        );
    }
    let invalid = "invalid cross-reference stream entry";
    for (kind, f2, f3) in [(1, at, 65536), (2, u64::from(u32::MAX) + 1, 0)] {
        let data = with(kind, f2, f3);
        assert_eq!(
            parse_err(&data),
            bad(invalid, stream_at(&data)),
            "type {kind} {f2} {f3}"
        );
    }
    // A type 2 entry with no index field: the index has no default.
    let no_index = stream_file(&[CATALOG], "/Size 3 /W [1 4 0]", |o, at| {
        let mut d = vec![1];
        d.extend(field(o[0] as u64, 4));
        d.push(2);
        d.extend(field(7, 4));
        d.push(1);
        d.extend(field(at as u64, 4));
        d
    });
    // `/Size 3` asks for 3 records: 0 (type 1 at catalog), 1 (type 2), 2 (the stream).
    assert_eq!(parse_err(&no_index), bad(invalid, stream_at(&no_index)));
}

/// A compressed object counts as named for `/Size`'s check, and a stream whose indirect
/// `/Length` is compressed is `Unsupported`, not a length to recover.
#[test]
fn compressed_entries_are_objects_for_size_and_lengths() {
    // Objects 0 to 3 (3 the cross-reference stream), then 9 compressed: above `/Size 4`.
    let data = stream_file(
        &[CATALOG, b"<< /Length 9 0 R >>\nstream\nabc\nendstream"],
        "/Size 4 /W [1 4 1] /Index [0 4 9 1]",
        |o, at| {
            let mut d = rec(0, 0, 255);
            d.extend(rec(1, o[0] as u64, 0));
            d.extend(rec(1, o[1] as u64, 0));
            d.extend(rec(1, at as u64, 0));
            d.extend(rec(2, 7, 0));
            d
        },
    );
    let doc = parse(&data).expect("opens");
    assert_eq!(
        doc.recovery().tolerances(),
        Tolerances::NONE.with(Tolerance::SizeTooSmall)
    );
    assert_eq!(
        value(&doc, 2),
        Err(SyntaxError::Unsupported("compressed objects"))
    );
}

/// `/Filter`: absent, null or an empty array reads the data as it is; anything else is
/// `Unsupported` until #1024 runs the filter pipeline.
#[test]
fn a_filtered_stream_is_unsupported() {
    let with = |filter: &str| {
        stream_file(
            &[CATALOG],
            &format!("/Size 3 /W [1 4 1] /Root 1 0 R {filter}"),
            records,
        )
    };
    for filter in ["", "/Filter null", "/Filter []"] {
        assert!(parse(&with(filter)).is_ok(), "{filter:?}");
    }
    for filter in [
        "/Filter /FlateDecode",
        "/Filter [/FlateDecode]",
        "/Filter /Junk",
        "/Filter 5",
    ] {
        assert_eq!(parse_err(&with(filter)), FILTERED, "{filter}");
    }
}

/// §7.5.8.2 makes the dictionary's values direct: an indirect `/Length` is unusable, so the
/// data runs to `endstream` (specs/core/streams.md item 3).
#[test]
fn an_indirect_length_is_unusable() {
    // Object 2 is the integer 18, the data's real length.
    let data = stream_file(
        &[CATALOG, b"18"],
        "/Size 4 /W [1 4 1] /Length 2 0 R",
        records,
    );
    let doc = parse(&data).expect("opens");
    assert_eq!(value(&doc, 2), Ok(Object::Integer(18)));
    // Object 2 says 17: unusable all the same, so the data still runs to `endstream`.
    let data = stream_file(
        &[CATALOG, b"17"],
        "/Size 4 /W [1 4 1] /Length 2 0 R",
        records,
    );
    assert!(parse(&data).is_ok());
}

/// `max_xref_entries` counts every `/Index` subsection and every section of a chain, tables
/// and streams alike: at the limit the file opens, one past it fails before the records are
/// read.
#[test]
fn the_entry_limit_counts_streams_and_tables() {
    // A stream section of 5 entries over a table section of 2 (`/Prev`).
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let table = out.len();
    out.extend(format!("xref\n0 2\n0000000000 65535 f\r\n{one:010} 00000 n\r\n").as_bytes());
    out.extend(b"trailer\n<< /Size 2 /Root 1 0 R >>\n");
    let two = put(&mut out, 2, b"(two)");
    let at = out.len();
    let mut d = rec(1, two as u64, 0);
    d.extend(rec(1, at as u64, 0));
    d.extend(rec(0, 0, 0));
    d.extend(rec(0, 0, 0));
    d.extend(rec(0, 0, 0));
    put_stream(
        &mut out,
        3,
        &format!("/Size 6 /W [1 4 1] /Index [2 2 4 3] /Prev {table}"),
        &d,
    );
    tail(&mut out, at);
    let with = |n| {
        XrefDocument::parse(
            &out,
            &Limits {
                max_xref_entries: n,
                ..Limits::default()
            },
        )
        .map(|d| value(&d, 2))
    };
    assert_eq!(with(7), Ok(Ok(string("two"))));
    assert_eq!(
        with(6).map(|_| ()),
        Err(SyntaxError::LimitExceeded("cross-reference entries"))
    );
    // A count past the limit fails on the count, with no data behind it.
    let huge = stream_file(
        &[CATALOG],
        "/Size 3 /W [1 4 1] /Index [0 3 3 2097150]",
        records,
    );
    assert_eq!(
        parse_err(&huge),
        SyntaxError::LimitExceeded("cross-reference entries")
    );
}

/// `/Prev` chains mix tables and streams in both directions; the newest entry wins; loops and
/// overlaps are malformed as between tables.
#[test]
fn prev_chains_mix_tables_and_streams() {
    // Old: a table with object 2 = (old). New: a stream with object 2 = (new), `/Prev` the table.
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let old = put(&mut out, 2, b"(old)");
    let table = out.len();
    out.extend(
        format!("xref\n0 3\n0000000000 65535 f\r\n{one:010} 00000 n\r\n{old:010} 00000 n\r\n")
            .as_bytes(),
    );
    out.extend(b"trailer\n<< /Size 3 /Root 1 0 R >>\n");
    let new = put(&mut out, 2, b"(new)");
    let at = out.len();
    let mut d = rec(1, new as u64, 0);
    d.extend(rec(1, at as u64, 0));
    put_stream(
        &mut out,
        3,
        &format!("/Size 4 /W [1 4 1] /Index [2 2] /Prev {table}"),
        &d,
    );
    let mut stream_over_table = out.clone();
    tail(&mut stream_over_table, at);
    let doc = parse(&stream_over_table).expect("opens");
    assert_eq!(value(&doc, 2), Ok(string("new")));
    assert_eq!(doc.trailer().get(b"Root"), Some(&Object::Ref(obj(1))));
    // A table over that stream: object 2 = (newest), `/Prev` the stream.
    let newest = put(&mut out, 2, b"(newest)");
    let top = out.len();
    out.extend(format!("xref\n2 1\n{newest:010} 00000 n\r\n").as_bytes());
    out.extend(format!("trailer\n<< /Size 4 /Prev {at} >>\n").as_bytes());
    tail(&mut out, top);
    let doc = parse(&out).expect("opens");
    assert_eq!(value(&doc, 2), Ok(string("newest")));
    assert_eq!(value(&doc, 1).map(|o| o.as_dict().is_some()), Ok(true));
    // A stream whose `/Prev` is itself.
    let mut looped = b"%PDF-1.7\n".to_vec();
    let one = put(&mut looped, 1, CATALOG);
    let at = looped.len();
    let mut d = rec(0, 0, 255);
    d.extend(rec(1, one as u64, 0));
    d.extend(rec(1, at as u64, 0));
    put_stream(
        &mut looped,
        2,
        &format!("/Size 3 /W [1 4 1] /Root 1 0 R /Prev {at}"),
        &d,
    );
    tail(&mut looped, at);
    assert_eq!(
        parse_err(&looped),
        bad("/Prev loop in cross-reference chain", at)
    );
}

/// What a hybrid file's trailer gets for `/XRefStm`, from the stream's offset.
type XrefStm<'a> = dyn Fn(usize) -> String + 'a;
/// The hybrid stream's data, from object 4's offset and the stream's.
type Records<'a> = dyn Fn(usize, usize) -> Vec<u8> + 'a;

/// A hybrid file (§7.5.8.4): the table, then the `/XRefStm` stream, then `/Prev`, as qpdf,
/// mutool and pdfinfo read H1 and H3, and qpdf and mutool read H2 (specs/core/xref.md, Hybrid
/// files).
#[test]
fn a_hybrid_files_stream_comes_after_its_table() {
    // Objects 1 (catalog), 2 and 4; the table lists 1 and 2, and `table4` for 4; the stream
    // (object 5) lists 4 at its own offset, then itself.
    let hybrid = |table4: Option<&str>,
                  xrefstm: &dyn Fn(usize) -> String,
                  data: &dyn Fn(usize, usize) -> Vec<u8>| {
        let mut out = b"%PDF-1.7\n".to_vec();
        let one = put(&mut out, 1, CATALOG);
        let two = put(&mut out, 2, b"(two)");
        let four = put(&mut out, 4, b"(stream)");
        let alt = put(&mut out, 4, b"(table)");
        let at = out.len();
        put_stream(
            &mut out,
            5,
            "/Size 6 /W [1 4 1] /Index [4 2]",
            &data(four, at),
        );
        let table = out.len();
        out.extend(
            format!("xref\n0 3\n0000000000 65535 f\r\n{one:010} 00000 n\r\n{two:010} 00000 n\r\n")
                .as_bytes(),
        );
        match table4 {
            Some("free") => out.extend(b"4 1\n0000000000 00001 f\r\n"),
            Some(_) => out.extend(format!("4 1\n{alt:010} 00000 n\r\n").as_bytes()),
            None => {}
        }
        out.extend(format!("trailer\n<< /Size 6 /Root 1 0 R {} >>\n", xrefstm(at)).as_bytes());
        tail(&mut out, table);
        out
    };
    let records = |four: usize, at: usize| {
        let mut d = rec(1, four as u64, 0);
        d.extend(rec(1, at as u64, 0));
        d
    };
    let at = |at: usize| format!("/XRefStm {at}");
    let read = |data: &[u8]| {
        let doc = parse(data).expect("opens");
        (value(&doc, 4), doc.recovery().tolerances())
    };
    let none = Tolerances::NONE;
    let ignored = Tolerances::NONE.with(Tolerance::XRefStmIgnored);
    // H1: only in the stream. H2: free in the table. H3: in use in both, the table's object.
    assert_eq!(
        read(&hybrid(None, &at, &records)),
        (Ok(string("stream")), none)
    );
    assert_eq!(
        read(&hybrid(Some("free"), &at, &records)),
        (Ok(Object::Null), none)
    );
    assert_eq!(
        read(&hybrid(Some("used"), &at, &records)),
        (Ok(string("table")), none)
    );
    // An offset at the white space before the stream's header (qpdf, mutool and pdfinfo read
    // the stream).
    let before = |at: usize| format!("/XRefStm {}", at - 1);
    assert_eq!(
        read(&hybrid(None, &before, &records)),
        (
            Ok(string("stream")),
            none.with(Tolerance::OffsetBeforeToken)
        )
    );
    // Each `/XRefStm` that isn't a readable stream: the table alone, the kind set. A stream
    // that fails after its records are read contributes nothing, its records included.
    let too_long = |four: usize, at: usize| {
        let mut d = records(four, at);
        d.push(0);
        d
    };
    let cases: [(&XrefStm<'_>, &Records<'_>, &str); 7] = [
        (
            &|at| format!("/XRefStm {}", at + 1),
            &records,
            "inside the stream",
        ),
        (
            &|_| "/XRefStm 9".to_string(),
            &records,
            "at an object that is not a stream",
        ),
        (&|_| "/XRefStm 999999".to_string(), &records, "past the end"),
        (&|_| "/XRefStm -1".to_string(), &records, "negative"),
        (&|at| format!("/XRefStm ({at})"), &records, "not an integer"),
        (&at, &too_long, "data too long"),
        (&at, &|_, _| b"\x01".to_vec(), "data too short"),
    ];
    for (xrefstm, data, name) in cases {
        assert_eq!(
            read(&hybrid(None, xrefstm, data)),
            (Ok(Object::Null), ignored),
            "{name}"
        );
    }
    // `/XRefStm null` is no entry: nothing is set.
    let null = |_| "/XRefStm null".to_string();
    assert_eq!(
        read(&hybrid(None, &null, &records)),
        (Ok(Object::Null), none)
    );
}

/// A filtered `/XRefStm` is ignored until #1024 (the table read alone, as before #575), and a
/// limit met while reading it fails the open.
#[test]
fn a_hybrid_stream_that_is_filtered_or_over_a_limit() {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, CATALOG);
    let two = put(&mut out, 2, b"(two)");
    let at = out.len();
    let mut d = rec(1, two as u64, 0);
    d.extend(rec(1, at as u64, 0));
    let filtered = |filter: &str| {
        let mut out = out.clone();
        put_stream(
            &mut out,
            3,
            &format!("/Size 4 /W [1 4 1] /Index [2 2] {filter}"),
            &d,
        );
        let table = out.len();
        out.extend(format!("xref\n0 2\n0000000000 65535 f\r\n{one:010} 00000 n\r\n").as_bytes());
        out.extend(format!("trailer\n<< /Size 4 /Root 1 0 R /XRefStm {at} >>\n").as_bytes());
        tail(&mut out, table);
        out
    };
    let plain = filtered("");
    let doc = parse(&plain).expect("opens");
    assert_eq!(value(&doc, 2), Ok(string("two")));
    let flate = filtered("/Filter /FlateDecode");
    let doc = parse(&flate).expect("opens");
    assert_eq!(value(&doc, 2), Ok(Object::Null));
    assert_eq!(
        doc.recovery().tolerances(),
        Tolerances::NONE.with(Tolerance::XRefStmIgnored)
    );
    // 2 table entries and 2 stream entries: 4 opens, 3 fails; the stream counts as a section.
    let limits = |entries, sections| Limits {
        max_xref_entries: entries,
        max_xref_sections: sections,
        ..Limits::default()
    };
    assert!(XrefDocument::parse(&plain, &limits(4, 2)).is_ok());
    assert_eq!(
        XrefDocument::parse(&plain, &limits(3, 2)).map(|_| ()),
        Err(SyntaxError::LimitExceeded("cross-reference entries"))
    );
    assert_eq!(
        XrefDocument::parse(&plain, &limits(4, 1)).map(|_| ()),
        Err(SyntaxError::LimitExceeded("cross-reference sections"))
    );
}

/// ADR 0022 point 5: an encryption dictionary in an object stream, or a reference in it to an
/// object in one, is malformed; the stream's dictionary is the trailer that selects `/Encrypt`.
#[test]
fn encryption_and_object_streams() {
    let open = |encrypt: &str, dict: &[u8]| {
        let data = stream_file(
            &[CATALOG, dict],
            &format!("/Size 5 /W [1 4 1] /Root 1 0 R {encrypt} /ID [<01> <02>]"),
            // Object 4 is compressed, in object stream 3.
            |o, at| {
                let mut d = rec(0, 0, 255);
                d.extend(rec(1, o[0] as u64, 0));
                d.extend(rec(1, o[1] as u64, 0));
                d.extend(rec(1, at as u64, 0));
                d.extend(rec(2, 3, 0));
                d
            },
        );
        match XrefDocument::open(&data, &Limits::default()) {
            Ok(Opened::Encrypted(_)) => Ok("encrypted"),
            Ok(Opened::Plain(_)) => Ok("plain"),
            Err(SyntaxError::Malformed { what, .. }) => Err(what),
            Err(e) => panic!("{e:?}"),
        }
    };
    let dict = b"<< /Filter /Standard /V 1 /R 2 /O <00> /U <00> /P -4 >>";
    assert_eq!(open("/Encrypt 2 0 R", dict), Ok("encrypted"));
    assert_eq!(
        open("/Encrypt 4 0 R", dict),
        Err("/Encrypt in an object stream")
    );
    let referencing = b"<< /Filter /Standard /V 1 /R 2 /O <00> /U <00> /P -4 /X 4 0 R >>";
    assert_eq!(
        open("/Encrypt 2 0 R", referencing),
        Err("/Encrypt references an object in an object stream")
    );
    // A reference to a free number is not one in an object stream.
    let free = b"<< /Filter /Standard /V 1 /R 2 /O <00> /U <00> /P -4 /X 9 0 R >>";
    assert_eq!(open("/Encrypt 2 0 R", free), Ok("encrypted"));
}

/// The lexing budget covers the stream read on every outcome, as the look-ahead's (ADR 0021,
/// specs/core/streams.md): each file lexes `n` bytes up to its answer, so a budget of `n - 1`
/// fails with the limit and `n` gives the answer. The data is not lexed (the `Ok` row's data
/// `ab`, an unknown type 0x61, is read as a record).
#[test]
fn the_stream_read_is_inside_the_lexing_budget() {
    let w = "/W [1 1 0] /Size 1";
    for (body, n, answer) in [
        (
            "<< /Type /XRef >> stream\nab",
            56,
            Err(bad("stream without endstream", 34)),
        ),
        (
            "<< /Type /XRef >> stream ab",
            36,
            Err(bad("no end-of-line marker after stream", 34)),
        ),
        (
            "<< /Type /XRef /Length 2 >> stream\nab\nendstream",
            56,
            Err(bad("invalid /W in cross-reference stream", 0)),
        ),
        (
            "<< /Type /XRef /Filter /A /Length 2 >> stream\nab\nendstream",
            67,
            Err(FILTERED),
        ),
        (
            &format!("<< /Type /XRef {w} /Length 2 >> stream\nab\nendstream"),
            78,
            Ok(()),
        ),
    ] {
        let mut data = format!("12 0 obj {body}").into_bytes();
        data.extend(b"\nstartxref\n0\n%%EOF");
        let with_slack = |slack| {
            let l = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: slack,
                ..Limits::default()
            };
            XrefDocument::parse(&data, &l).map(|_| ())
        };
        assert_eq!(
            with_slack(n - 1),
            Err(SyntaxError::LimitExceeded("bytes lexed per document")),
            "{body}"
        );
        assert_eq!(with_slack(n), answer, "{body}");
    }
}
