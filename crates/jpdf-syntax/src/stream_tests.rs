//! Stream objects through `XrefDocument::resolve` (#571, specs/core/streams.md).

use crate::{Limits, ObjRef, Object, Stream, SyntaxError, XrefDocument};

const DATA: &[u8] = b"BT /F1 12 Tf (Hi) Tj ET";

/// A file with `objects` as objects 1, 2, …, generation 0, each followed by `\nendobj\n`, then
/// its xref table and trailer.
fn file(objects: &[&[u8]]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objects.iter().enumerate() {
        offsets.push(out.len());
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
    out.extend(format!("trailer\n<< /Size {size} >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    out
}

fn obj(num: u32) -> ObjRef {
    ObjRef { num, generation: 0 }
}

/// `<< dict >>\nstream<eol>DATA<before>endstream`.
fn stream_body(dict: &str, eol: &str, before: &str) -> Vec<u8> {
    let mut s = format!("<< {dict} >>\nstream{eol}").into_bytes();
    s.extend(DATA);
    s.extend(before.as_bytes());
    s.extend(b"endstream");
    s
}

/// Resolves object 1 of `data` and returns its stream's dictionary and data bytes.
fn read(data: &[u8], num: u32) -> Result<(Stream, Vec<u8>), SyntaxError> {
    let doc =
        XrefDocument::parse(data, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    let value = doc.resolve(obj(num))?;
    let Some(stream) = value.as_stream() else {
        panic!("not a stream: {value:?}");
    };
    Ok((stream.clone(), doc.stream_data(stream)?.to_vec()))
}

fn len() -> usize {
    DATA.len()
}

/// ISO 32000-2 §7.3.8.1: the data starts after the end-of-line marker that follows `stream`.
/// Each marker (and the lenient forms) with a correct `/Length`.
#[test]
fn data_starts_after_each_end_of_line_marker() {
    for eol in [
        "\n", "\r\n", "\r", "  \n", "  \r\n", " \r", "\t", "\x0c", " \t", " \x0b",
    ] {
        let f = file(&[&stream_body(&format!("/Length {}", len()), eol, "\n")]);
        let (stream, bytes) = read(&f, 1).expect("resolves");
        assert_eq!(bytes, DATA, "eol {eol:?}");
        assert_eq!(stream.data.len(), len());
        let start = f.windows(2).position(|w| w == b"BT").expect("data");
        assert_eq!(stream.data.start, start, "eol {eol:?}");
    }
    // No marker, after spaces or none, or another white-space byte before the marker:
    // reference engines read these two ways, so they are refused (specs/core/streams.md).
    // The offset is where the marker was expected.
    for (after, skipped) in [
        ("(ab)", 0),
        ("  (ab)", 2),
        ("\t\n(ab)", 0),
        (" \x0c\n(ab)", 1),
        // ADR 0025 point 5: PR #756's R5.1 (a tab or form feed, then white space) and a tab
        // then VT, split rows of the engine table.
        ("\t\t(ab)", 0),
        ("\t (ab)", 0),
        ("\x0c\x0c(ab)", 0),
        (" \x0c (ab)", 1),
        ("\t\x0b(ab)", 0),
        (" \x0b\n(ab)", 1),
    ] {
        let mut body = b"<< /Length 4 >>\nstream".to_vec();
        body.extend(after.as_bytes());
        body.extend(b"\nendstream");
        let f = file(&[&body]);
        let at = f.windows(6).position(|w| w == b"stream").expect("keyword");
        assert_eq!(
            read(&f, 1).map(|_| ()),
            Err(SyntaxError::Malformed {
                what: "no end-of-line marker after stream",
                offset: [at, 6, skipped].iter().sum::<usize>(),
            }),
            "{after:?}"
        );
    }
}

/// ADR 0025 point 5: a tab then NUL is an agreed row (the data starts at the NUL).
#[test]
fn a_tab_then_nul_starts_the_data_at_the_nul() {
    let f = file(&[b"<< /Length 5 >>\nstream\t\x00(ab)\nendstream"]);
    let (_, bytes) = read(&f, 1).expect("resolves");
    assert_eq!(bytes, b"\x00(ab)");
}

/// A `/Length` is trusted when `endstream` follows the data it spans, after any white space,
/// even when the data holds `endstream` itself (so it was not found by searching).
#[test]
fn a_length_followed_by_endstream_is_trusted() {
    let mut data = b"q endstream Q".to_vec();
    data.extend(DATA);
    for before in ["", "\n", "\r\n", " \r\n \t\x0c\x00"] {
        let mut body = format!("<< /Length {} >>\nstream\n", data.len()).into_bytes();
        body.extend(&data);
        body.extend(before.as_bytes());
        body.extend(b"endstream");
        let (_, bytes) = read(&file(&[&body]), 1).expect("resolves");
        assert_eq!(bytes, data, "before {before:?}");
    }
    // Whatever follows `endstream` (an `endobj` glued to it): the length is trusted, so data
    // holding the bytes `endstream` is kept whole.
    let mut data = b"endstreamx ".to_vec();
    data.extend(DATA);
    for after in ["endstreamendobj", "endstream% c"] {
        let mut body = format!("<< /Length {} >>\nstream\n", data.len()).into_bytes();
        body.extend(&data);
        body.extend(b"\n");
        body.extend(after.as_bytes());
        let (_, bytes) = read(&file(&[&body]), 1).expect("resolves");
        assert_eq!(bytes, data, "{after}");
    }
    for after in ["endstreamendobj", "endstream% c"] {
        let mut body = format!("<< /Length {} >>\nstream\n", len()).into_bytes();
        body.extend(DATA);
        body.extend(b"\n");
        body.extend(after.as_bytes());
        let (_, bytes) = read(&file(&[&body]), 1).expect("resolves");
        assert_eq!(bytes, DATA, "{after}");
    }
    // Empty data.
    let f = file(&[b"<< /Length 0 >>\nstream\nendstream"]);
    let (stream, bytes) = read(&f, 1).expect("resolves");
    assert_eq!((bytes.len(), stream.data.is_empty()), (0, true));
}

/// Every unusable `/Length` is recovered by searching for `endstream`, minus the end-of-line
/// marker before it; the dictionary is kept as written.
#[test]
fn an_unusable_length_is_recovered_by_searching_for_endstream() {
    let n = len();
    let too_long = n.saturating_add(5);
    let too_short = n.saturating_sub(5);
    let past_eof = 100_000;
    let cases = [
        String::new(),
        "/Length 23.0".into(),
        "/Length /23".into(),
        "/Length (23)".into(),
        "/Length null".into(),
        "/Length -3".into(),
        format!("/Length {}", i64::MIN),
        format!("/Length {}", i64::MAX),
        format!("/Length {past_eof}"),
        format!("/Length {too_long}"),
        format!("/Length {too_short}"),
        // Itself, a free number, a missing number, a wrong generation.
        "/Length 1 0 R".into(),
        "/Length 0 0 R".into(),
        "/Length 9 0 R".into(),
        "/Length 2 1 R".into(),
    ];
    for dict in &cases {
        for (eol, before) in [("\n", "\n"), ("\r\n", "\r\n"), ("\r", "\r"), ("\n", "")] {
            let f = file(&[&stream_body(dict, eol, before), b"23"]);
            let (stream, bytes) = read(&f, 1).unwrap_or_else(|e| panic!("{dict}: {e}"));
            assert_eq!(bytes, DATA, "{dict} {eol:?} {before:?}");
            // As written: `/Length null` stays an entry, though `get` reads it as none (§7.3.7).
            let written = stream.dict.0.iter().any(|(k, _)| k == b"Length");
            assert_eq!(written, !dict.is_empty(), "{dict}");
        }
    }
    // Only one end-of-line marker is data's: a second one is kept.
    let f = file(&[&stream_body("", "\n", "\n\n")]);
    let (_, bytes) = read(&f, 1).expect("resolves");
    assert_eq!(bytes, [DATA, b"\n"].concat());
}

/// An indirect `/Length` (§7.3.8.2) that is an integer is used; its object is not cached by
/// the stream's resolve (#796 R1.1), so resolving it later parses it. One that isn't an
/// integer (a dictionary, a string, a stream, a reference, a malformed object) is unusable, so
/// the length is recovered.
#[test]
fn an_indirect_length_is_used_when_it_is_an_integer() {
    let mut data = b"endstream ".to_vec();
    data.extend(DATA);
    let mut body = b"<< /Length 2 0 R >>\nstream\n".to_vec();
    body.extend(&data);
    body.extend(b"\nendstream");
    let f = file(&[&body, data.len().to_string().as_bytes()]);
    let doc =
        XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    let value = doc.resolve(obj(1)).expect("resolves");
    let stream = value.as_stream().expect("stream");
    // The search would have stopped at the `endstream` inside the data.
    assert_eq!((&*doc.stream_data(stream).expect("data")), data);
    let before = doc.read_state();
    let length = doc.resolve(obj(2)).expect("resolves");
    assert_eq!(*length, Object::Integer(i64::try_from(data.len()).unwrap()));
    assert!(
        doc.read_state().0 > before.0,
        "the length object was parsed again"
    );

    // A cached length is used too: resolve the length first, then the stream.
    let doc =
        XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    doc.resolve(obj(2)).expect("resolves");
    let value = doc.resolve(obj(1)).expect("resolves");
    assert_eq!(
        (&*doc
            .stream_data(value.as_stream().expect("stream"))
            .expect("data")),
        data
    );

    let unusable: [&[u8]; 6] = [
        b"<< /N 23 >>",
        b"(23)",
        b"23.0",
        b"3 0 R",
        b"<< /Length 23 >>\nstream\nxxxxxxxxxxxxxxxxxxxxxxx\nendstream",
        // Malformed: the header doesn't match (generation 1 written, 0 listed).
        b"23",
    ];
    for (i, target) in unusable.iter().enumerate() {
        let body = stream_body("/Length 2 0 R", "\n", "\n");
        let mut f = file(&[&body, target, b"23"]);
        if i == 5 {
            let at = f.windows(8).position(|w| w == b"2 0 obj\n").expect("obj 2");
            f[at.saturating_add(2)] = b'1';
        }
        let (_, bytes) = read(&f, 1).unwrap_or_else(|e| panic!("case {i}: {e}"));
        assert_eq!(bytes, DATA, "case {i}");
    }
}

/// Two streams whose lengths name each other, and a stream whose length names a stream whose
/// length names itself: reading a length never reads a stream body, so neither recurses, and
/// the result doesn't depend on which is resolved first.
#[test]
fn lengths_that_name_streams_do_not_recurse() {
    let a = stream_body("/Length 2 0 R", "\n", "\n");
    let b = stream_body("/Length 1 0 R", "\n", "\n");
    let f = file(&[&a, &b]);
    for order in [[1, 2], [2, 1]] {
        let doc = XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder))
            .expect("parses");
        for num in order {
            let value = doc.resolve(obj(num)).expect("resolves");
            assert_eq!(
                (&*doc
                    .stream_data(value.as_stream().expect("stream"))
                    .expect("data")),
                DATA
            );
        }
    }
    // A length that names a stream is unusable even when that stream is already cached.
    let doc =
        XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    doc.resolve(obj(2)).expect("resolves");
    let value = doc.resolve(obj(1)).expect("resolves");
    assert_eq!(
        (&*doc
            .stream_data(value.as_stream().expect("stream"))
            .expect("data")),
        DATA
    );
}

/// No `endstream` after an unusable length is `Malformed` at the data's start; so is a length
/// whose bytes run to the end of the file with no `endstream` after them.
#[test]
fn a_stream_without_endstream_is_malformed() {
    for dict in ["", "/Length 5", "/Length 99999", "/Length 1 0 R"] {
        let mut body = format!("<< {dict} >>\nstream\n").into_bytes();
        let start = [9, "1 0 obj\n".len(), body.len()].iter().sum::<usize>();
        body.extend(DATA);
        body.extend(b"\nendstrea");
        let f = file(&[&body]);
        assert_eq!(
            read(&f, 1).map(|_| ()),
            Err(SyntaxError::Malformed {
                what: "stream without endstream",
                offset: start
            }),
            "{dict}"
        );
        // The search reads to the end of the file: a budget of exactly what it charged still
        // answers `Malformed`; one byte less is the budget's error.
        let doc = XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder))
            .expect("parses");
        let malformed = doc.resolve(obj(1)).map(|_| ());
        let total = doc.read_state().0;
        let parsed = XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder))
            .expect("parses")
            .read_state()
            .0;
        // Pinned: the resolve charges each byte from the object's header (offset 9) to the end
        // of the file once, so a search that overcharges can't shift both budgets with it.
        assert_eq!(
            total.saturating_sub(parsed),
            f.len().saturating_sub(9),
            "{dict}"
        );
        let limits = |slack| Limits {
            lex_budget_factor: 0,
            lex_budget_slack: slack,
            ..Limits::default()
        };
        let at =
            XrefDocument::parse(&f, &limits(total), Box::new(crate::NoDecoder)).expect("parses");
        assert_eq!(at.resolve(obj(1)).map(|_| ()), malformed, "{dict}");
        let under = XrefDocument::parse(
            &f,
            &limits(total.saturating_sub(1)),
            Box::new(crate::NoDecoder),
        )
        .expect("parses");
        assert_eq!(
            under.resolve(obj(1)).map(|_| ()),
            Err(SyntaxError::LimitExceeded("bytes lexed per job")),
            "{dict}"
        );
    }
}

/// A value followed by something other than the `stream` keyword is not a stream: only a
/// dictionary can start one, and the keyword is a whole token after white space or comments.
#[test]
fn only_a_dictionary_followed_by_the_stream_keyword_is_a_stream() {
    let cases: [(&[u8], bool); 9] = [
        (b"<< >> stream\nx\nendstream", true),
        (b"<< >>% c\nstream\nx\nendstream", true),
        (b"<< >>stream\nx\nendstream", true),
        (b"<< >> streamx\nendstream", false),
        (b"<< >> stream1\nendstream", false),
        (b"<< >> % stream\nx\nendstream", false),
        (b"<< >> (stream)\nx\nendstream", false),
        (b"[ ] stream\nx\nendstream", false),
        (b"5 stream\nx\nendstream", false),
    ];
    for (body, is_stream) in cases {
        let f = file(&[body]);
        let doc = XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder))
            .expect("parses");
        let value = doc.resolve(obj(1)).expect("resolves");
        assert_eq!(
            value.as_stream().is_some(),
            is_stream,
            "{}",
            String::from_utf8_lossy(body)
        );
    }
}

/// A stream's span runs to `endstream`, so an object inside its data overlaps it, in either
/// resolve order (the data is skipped, not parsed).
#[test]
fn an_object_inside_stream_data_overlaps_the_stream() {
    let mut f = b"%PDF-1.7\n".to_vec();
    let one = f.len();
    f.extend(b"1 0 obj\n<< /Length 25 >>\nstream\n");
    let two = f.len();
    f.extend(b"2 0 obj\n<< /K 1 >>\nendobj\n\nendstream\nendobj\n");
    let xref_at = f.len();
    f.extend(
        format!(
            "xref\n0 3\n0000000000 65535 f\r\n{one:010} 00000 n\r\n{two:010} 00000 n\r\n\
             trailer\n<< /Size 3 >>\nstartxref\n{xref_at}\n%%EOF\n"
        )
        .as_bytes(),
    );
    let overlap = |at| {
        Err(SyntaxError::Malformed {
            what: "indirect objects overlap",
            offset: at,
        })
    };
    let doc =
        XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    let value = doc.resolve(obj(1)).expect("resolves");
    assert_eq!(
        doc.stream_data(value.as_stream().expect("stream"))
            .expect("data")
            .len(),
        25
    );
    assert_eq!(doc.resolve(obj(2)).map(|_| ()), overlap(two));
    let doc =
        XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    doc.resolve(obj(2)).expect("resolves");
    assert_eq!(doc.resolve(obj(1)).map(|_| ()), overlap(one));
}

/// The lexing budget is exact on each path: a budget of exactly the bytes the open and the
/// resolve charge passes, one byte less fails with the budget's error (not `Malformed`). Data
/// covered by a usable length is skipped, not charged.
#[test]
fn stream_reads_are_inside_the_lexing_budget() {
    let big = vec![b'x'; 4096];
    let with_data = |dict: &str| {
        let mut body = format!("<< {dict} >>\nstream\n").into_bytes();
        body.extend(&big);
        body.extend(b"\nendstream");
        body
    };
    let files = [
        ("direct", file(&[&with_data("/Length 4096")])),
        ("indirect", file(&[&with_data("/Length 2 0 R"), b"4096"])),
        ("recovered", file(&[&with_data("/Length 4095")])),
        ("missing", file(&[&with_data("")])),
    ];
    let spent = Err(SyntaxError::LimitExceeded("bytes lexed per job"));
    for (name, f) in &files {
        let doc =
            XrefDocument::parse(f, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
        let value = doc.resolve(obj(1)).expect("resolves");
        assert_eq!(
            (&*doc
                .stream_data(value.as_stream().expect("stream"))
                .expect("data")),
            big,
            "{name}"
        );
        let total = doc.read_state().0;
        let parsed = XrefDocument::parse(f, &Limits::default(), Box::new(crate::NoDecoder))
            .expect("parses")
            .read_state()
            .0;
        let resolve = total.saturating_sub(parsed);
        if matches!(*name, "direct" | "indirect") {
            assert!(resolve < 100, "{name}: data charged ({resolve} bytes)");
        } else {
            assert!(
                resolve > big.len(),
                "{name}: search not charged ({resolve})"
            );
        }
        let limits = |slack| Limits {
            lex_budget_factor: 0,
            lex_budget_slack: slack,
            ..Limits::default()
        };
        let at =
            XrefDocument::parse(f, &limits(total), Box::new(crate::NoDecoder)).expect("parses");
        assert_eq!(at.resolve(obj(1)), Ok(value), "{name}");
        let under = XrefDocument::parse(
            f,
            &limits(total.saturating_sub(1)),
            Box::new(crate::NoDecoder),
        )
        .expect("parses");
        assert_eq!(under.resolve(obj(1)).map(|_| ()), spent, "{name}");
    }
}

/// `stream_data` never panics on a range this document didn't make.
#[test]
fn stream_data_out_of_range_is_empty() {
    let f = file(&[b"<< /Length 0 >>\nstream\nendstream"]);
    let doc =
        XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    let foreign = |data| Stream {
        dict: crate::Dict::default(),
        data,
    };
    assert_eq!((&*doc.stream_data(&foreign(0..3)).expect("data")), b"%PD");
    assert!(
        doc.stream_data(&foreign(f.len()..f.len().saturating_add(1)))
            .expect("data")
            .is_empty()
    );
    assert!(
        doc.stream_data(&foreign(usize::MAX.saturating_sub(1)..usize::MAX))
            .expect("data")
            .is_empty()
    );
    let (high, low) = (5, 2);
    assert!(
        doc.stream_data(&foreign(high..low))
            .expect("data")
            .is_empty()
    );
}

/// Bytes one resolve of object 1 charges to the lexing budget.
fn resolve_charge(f: &[u8]) -> usize {
    let doc =
        XrefDocument::parse(f, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    let parsed = doc.read_state().0;
    let _ = doc.resolve(obj(1));
    doc.read_state().0.saturating_sub(parsed)
}

/// The look-ahead after a dictionary reads at most 6 bytes of the next token (#113): a long
/// token there costs what a 6-byte one does.
#[test]
fn the_stream_look_ahead_reads_a_bounded_part_of_the_next_token() {
    let six = file(&[b"<< >> xxxxxx"]);
    let long_token = format!("<< >> {}", "x".repeat(10_000));
    let long = file(&[long_token.as_bytes()]);
    // `<< >>`, then the space, then 6 bytes of the token.
    assert_eq!(resolve_charge(&six), "1 0 obj\n<< >> xxxxxx".len());
    assert_eq!(resolve_charge(&long), resolve_charge(&six));
    // A long token that starts with `stream` costs the same 6 bytes too.
    let prefixed = file(&[format!("<< >> stream{}", "x".repeat(10_000)).as_bytes()]);
    assert_eq!(resolve_charge(&prefixed), resolve_charge(&six));
}

/// A `/Length` that names the stream itself is unusable without parsing anything: it costs what
/// a reference to a missing object costs.
#[test]
fn a_length_naming_its_own_stream_parses_nothing() {
    let own = file(&[&stream_body("/Length 1 0 R", "\n", "\n")]);
    let missing = file(&[&stream_body("/Length 9 0 R", "\n", "\n")]);
    assert_eq!(own.len(), missing.len());
    assert_eq!(resolve_charge(&own), resolve_charge(&missing));
    // Control: a reference to a real (non-integer) object is parsed and charged.
    let other = file(&[&stream_body("/Length 2 0 R", "\n", "\n"), b"<< /N 1 >>"]);
    let charged = resolve_charge(&other);
    let baseline = resolve_charge(&missing);
    assert!(charged > baseline, "{charged} vs {baseline}");
}

/// The end-of-line marker is checked before an indirect `/Length` is read: a stream without one
/// is `Malformed` at the marker even when reading its length object would hit a limit.
#[test]
fn a_missing_marker_is_found_before_the_length_is_read() {
    let f = file(&[
        b"<< /Length 2 0 R >>\nstream(ab)\nendstream",
        b"(0123456789abcdefg)",
    ]);
    let limits = Limits {
        max_string_bytes_per_parse: 16,
        ..Limits::default()
    };
    let doc = XrefDocument::parse(&f, &limits, Box::new(crate::NoDecoder)).expect("parses");
    let at = f.windows(6).position(|w| w == b"stream").expect("keyword");
    // With an integer length object, the error is the same either way; that the length was
    // not read shows in the cache, which holds nothing.
    let g = file(&[b"<< /Length 2 0 R >>\nstream(ab)\nendstream", b"4"]);
    let lazy =
        XrefDocument::parse(&g, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    assert!(lazy.resolve(obj(1)).is_err());
    assert_eq!(lazy.retained_bytes(), 0);
    assert_eq!(
        doc.resolve(obj(1)).map(|_| ()),
        Err(SyntaxError::Malformed {
            what: "no end-of-line marker after stream",
            offset: at.saturating_add(6),
        })
    );
    // Control: with the marker, the length object is read and its limit is the answer.
    let f = file(&[
        b"<< /Length 2 0 R >>\nstream\n(ab)\nendstream",
        b"(0123456789abcdefg)",
    ]);
    let doc = XrefDocument::parse(&f, &limits, Box::new(crate::NoDecoder)).expect("parses");
    assert_eq!(
        doc.resolve(obj(1)).map(|_| ()),
        Err(SyntaxError::LimitExceeded("string bytes in one object"))
    );
}

/// Spaces after `stream` are charged: the same stream with two more spaces costs two more bytes.
#[test]
fn spaces_after_the_stream_keyword_are_charged() {
    let plain = file(&[&stream_body(&format!("/Length {}", len()), "\n", "\n")]);
    let spaced = file(&[&stream_body(&format!("/Length {}", len()), "  \n", "\n")]);
    assert_eq!(
        resolve_charge(&spaced),
        resolve_charge(&plain).saturating_add(2)
    );
}

/// ADR 0025 point 5: a VT counts as the marker only after at least one space. Through `resolve`
/// a VT right after `stream` continues the keyword (VT is a regular byte), so the guard is
/// pinned here on the lexer itself: at a VT with no space before it, nothing is skipped.
#[test]
fn a_vertical_tab_needs_a_space_before_it() {
    use crate::lexer::StreamEol::{Missing, Tolerated};
    let limits = Limits::default();
    for (data, found, pos) in [
        ("\x0ba", Missing, 0),
        (" \x0ba", Tolerated, 2),
        ("\x0b a", Missing, 0),
    ] {
        let budget = crate::lexer::LexBudget::new(data.len(), &limits);
        let mut p = crate::lexer::Parser::new(data.as_bytes(), 0, &limits, &budget);
        assert_eq!(p.lexer.skip_stream_eol(), Ok(found), "{data:?}");
        assert_eq!(p.lexer.pos(), pos, "{data:?}");
    }
}

/// #980: each start `skip_stream_eol` accepts, by branch, and what it answers. Only CR LF or LF
/// right after `stream` is §7.3.8.1's marker; every other accepted start is
/// `Tolerance::StreamDataStart`'s (a lone CR, a tab, a form feed, a VT after a space, and any of
/// them after spaces). The near misses: a tab before white space, and a regular byte.
#[test]
fn only_crlf_or_lf_right_after_stream_is_the_marker() {
    use crate::lexer::StreamEol::{Marker, Missing, Tolerated};
    let limits = Limits::default();
    for (data, found, pos) in [
        ("\na", Marker, 1),
        ("\r\na", Marker, 2),
        ("\ra", Tolerated, 1),
        ("\r\ra", Tolerated, 1),
        ("\ta", Tolerated, 1),
        ("\x0ca", Tolerated, 1),
        (" \na", Tolerated, 2),
        ("  \r\na", Tolerated, 4),
        (" \ra", Tolerated, 2),
        (" \ta", Tolerated, 2),
        (" \x0ca", Tolerated, 2),
        ("\t a", Missing, 0),
        (" a", Missing, 1),
        ("a", Missing, 0),
    ] {
        let budget = crate::lexer::LexBudget::new(data.len(), &limits);
        let mut p = crate::lexer::Parser::new(data.as_bytes(), 0, &limits, &budget);
        assert_eq!(p.lexer.skip_stream_eol(), Ok(found), "{data:?}");
        assert_eq!(p.lexer.pos(), pos, "{data:?}");
    }
}

/// #796 R1.1: a stream whose resolve fails after its indirect length was read leaves nothing of
/// the length behind (no cache entry, no retained bytes), and the length object's own resolve
/// then reports the tolerance it applies (`OffsetBeforeToken`: its offset is one space before
/// its header), whatever the order.
#[test]
fn a_failed_stream_leaves_its_length_object_unread() {
    let mut f = file(&[b"<< /Length 2 0 R >>\nstream\nabcdefghij", b"5"]);
    // Move object 2's entry one byte back, onto the LF before its header.
    let header = f.windows(8).position(|w| w == b"2 0 obj\n").expect("obj 2");
    let entry = format!("{header:010} 00000 n");
    let earlier = format!("{:010} 00000 n", header.saturating_sub(1));
    let at = f
        .windows(entry.len())
        .position(|w| w == entry.as_bytes())
        .expect("entry");
    f.splice(at..at.saturating_add(entry.len()), earlier.bytes());
    let alone =
        XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    assert!(alone.resolve(obj(2)).is_ok());
    let want = alone.recovery();
    assert!(
        want.tolerances()
            .contains(crate::Tolerance::OffsetBeforeToken)
    );
    let doc =
        XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    assert!(matches!(
        doc.resolve(obj(1)),
        Err(SyntaxError::Malformed {
            what: "stream without endstream",
            ..
        })
    ));
    assert_eq!(doc.retained_bytes(), 0);
    assert!(
        !doc.recovery()
            .tolerances()
            .contains(crate::Tolerance::OffsetBeforeToken)
    );
    assert_eq!(*doc.resolve(obj(2)).expect("resolves"), Object::Integer(5));
    assert_eq!(doc.recovery(), want);
}

/// #1120: a resolve that reads a repeated `/Length` notes `RepeatedKey` in the document's
/// report; one that fails (no `endstream`) takes it back, and a repeat of a key the resolve
/// doesn't read (`/Filter`, which no open decodes yet) notes nothing.
#[test]
fn a_repeated_length_is_reported_by_a_resolve_that_succeeds() {
    use crate::{Tolerance, Tolerances};
    let n = len();
    let repeated = Tolerances::of(&[Tolerance::RepeatedKey]);
    let ok = |dict: &str| stream_body(dict, "\n", "\n");
    let failed = |dict: &str| {
        let mut body = format!("<< {dict} >>\nstream\n").into_bytes();
        body.extend(DATA);
        body.extend(b"\nendstrea");
        body
    };
    for (body, resolves, want) in [
        (ok(&format!("/Length {n}")), true, Tolerances::NONE),
        (ok(&format!("/Length {n} /Length {n}")), true, repeated),
        // The last entry, 1, is not followed by `endstream`: the data is searched for (#980).
        (
            ok(&format!("/Length {n} /Length 1")),
            true,
            repeated.with(Tolerance::StreamLengthRecovered),
        ),
        (
            ok(&format!("/Length {n} /Filter [] /Filter []")),
            true,
            Tolerances::NONE,
        ),
        (
            failed(&format!("/Length {n} /Length {n}")),
            false,
            Tolerances::NONE,
        ),
    ] {
        let f = file(&[&body]);
        let doc = XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder))
            .expect("parses");
        assert_eq!(doc.recovery().tolerances(), Tolerances::NONE);
        assert_eq!(doc.resolve(obj(1)).is_ok(), resolves);
        assert_eq!(doc.recovery().tolerances(), want);
    }
}

/// #980 (specs/core/recovery.md, the three stream rows): each reading of `stream::read_body`
/// that ISO 32000-2 doesn't give notes its kind on a resolve that succeeds, and its near misses
/// note nothing. The start: every branch of `skip_stream_eol` that is not CR LF or LF right
/// after `stream`. The glued `endstream`: a regular byte after it, with a usable `/Length`; a
/// delimiter, white space (NUL included, Table 1) or `endobj` after a line break is no glue,
/// and a recovered length's search covers what follows its `endstream`. The recovered length:
/// missing, a real, too short, too long, negative.
#[test]
fn each_stream_reading_notes_its_kind() {
    use crate::{Tolerance, Tolerances};
    use Tolerance::StreamLengthRecovered as Recovered;
    use Tolerance::{EndstreamGlued as Glued, StreamDataStart as Start};
    let n = len();
    let usable = format!("/Length {n}");
    let body = |dict: &str, eol: &str, after: &str| {
        let mut b = stream_body(dict, eol, "\n");
        b.extend(after.as_bytes());
        b
    };
    let cases: Vec<(&str, Vec<u8>, Vec<Tolerance>)> = vec![
        ("lf", body(&usable, "\n", ""), vec![]),
        ("crlf", body(&usable, "\r\n", ""), vec![]),
        ("cr", body(&usable, "\r", ""), vec![Start]),
        ("space lf", body(&usable, " \n", ""), vec![Start]),
        ("spaces crlf", body(&usable, "  \r\n", ""), vec![Start]),
        ("tab", body(&usable, "\t", ""), vec![Start]),
        ("form feed", body(&usable, "\x0c", ""), vec![Start]),
        ("space vt", body(&usable, " \x0b", ""), vec![Start]),
        ("glued endobj", body(&usable, "\n", "endobj"), vec![Glued]),
        ("glued x", body(&usable, "\n", "x"), vec![Glued]),
        ("glued digit", body(&usable, "\n", "1"), vec![Glued]),
        ("delimiter", body(&usable, "\n", "%"), vec![]),
        ("paren", body(&usable, "\n", "()"), vec![]),
        ("nul", body(&usable, "\n", "\0"), vec![]),
        ("space", body(&usable, "\n", " "), vec![]),
        ("no length", body("", "\n", ""), vec![Recovered]),
        (
            "real",
            body(&format!("/Length {n}.0"), "\n", ""),
            vec![Recovered],
        ),
        ("short", body("/Length 3", "\n", ""), vec![Recovered]),
        (
            "long",
            body(&format!("/Length {}", n + 5), "\n", ""),
            vec![Recovered],
        ),
        (
            "past the end",
            body("/Length 100000", "\n", ""),
            vec![Recovered],
        ),
        ("negative", body("/Length -1", "\n", ""), vec![Recovered]),
        ("recovered glued", body("", "\n", "endobj"), vec![Recovered]),
        (
            "start, search, glued",
            body("", " \n", "x"),
            vec![Start, Recovered],
        ),
        ("start glued", body(&usable, "\r", "x"), vec![Start, Glued]),
    ];
    for (name, body, kinds) in cases {
        let f = file(&[&body]);
        let doc = XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder))
            .expect("parses");
        assert_eq!(doc.recovery().tolerances(), Tolerances::NONE, "{name}");
        let got = doc.resolve(obj(1)).expect(name);
        let stream = got.as_stream().expect(name);
        assert_eq!(&*doc.stream_data(stream).expect("data"), DATA, "{name}");
        assert_eq!(
            doc.recovery().tolerances(),
            Tolerances::of(&kinds),
            "{name}"
        );
    }
}

/// #980: a resolve that fails after its body was read (an object listed inside the data,
/// resolved first) takes back the kinds the body noted, as it takes back `OffsetBeforeToken`;
/// so does one that fails in the body (no `endstream` after a tolerated start).
#[test]
fn a_failed_stream_resolve_notes_no_stream_kind() {
    use crate::{Recovery, Tolerance, Tolerances};
    use Tolerance::{EndstreamGlued, StreamDataStart, StreamLengthRecovered};
    for (dict, eol, end, kinds) in [
        (
            "<< /Length 25 >>",
            " \n",
            "\nendstreamx",
            [StreamDataStart, EndstreamGlued],
        ),
        (
            "<< >>",
            "\r",
            "\nendstream",
            [StreamDataStart, StreamLengthRecovered],
        ),
    ] {
        let mut f = b"%PDF-1.7\n".to_vec();
        let one = f.len();
        f.extend(format!("1 0 obj\n{dict}\nstream{eol}").as_bytes());
        let two = f.len();
        f.extend(b"2 0 obj\n<< /K 1 >>\nendobj\n");
        f.extend(end.as_bytes());
        f.extend(b"\nendobj\n");
        let xref_at = f.len();
        f.extend(
            format!(
                "xref\n0 3\n0000000000 65535 f\r\n{one:010} 00000 n\r\n{two:010} 00000 n\r\n\
                 trailer\n<< /Size 3 >>\nstartxref\n{xref_at}\n%%EOF\n"
            )
            .as_bytes(),
        );
        let doc = XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder))
            .expect("parses");
        let whole = XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder))
            .expect("parses");
        // The control: resolved alone, the stream notes exactly its kinds.
        whole.resolve(obj(1)).expect("resolves");
        assert_eq!(
            whole.recovery(),
            Recovery::with_tolerances(Tolerances::of(&kinds)),
            "{dict}"
        );
        doc.resolve(obj(2)).expect("resolves");
        assert_eq!(
            doc.resolve(obj(1)).map(|_| ()),
            Err(SyntaxError::Malformed {
                what: "indirect objects overlap",
                offset: one,
            }),
            "{dict}"
        );
        assert_eq!(doc.recovery(), Recovery::default(), "{dict}");
    }
    let mut no_end = stream_body("", " \n", "\n");
    no_end.truncate(no_end.len() - b"endstream".len());
    let f = file(&[&no_end]);
    let doc =
        XrefDocument::parse(&f, &Limits::default(), Box::new(crate::NoDecoder)).expect("parses");
    let start = f
        .windows(8)
        .position(|w| w == b"stream \n")
        .expect("the keyword")
        .saturating_add(8);
    assert_eq!(
        doc.resolve(obj(1)).map(|_| ()),
        Err(SyntaxError::Malformed {
            what: "stream without endstream",
            offset: start,
        })
    );
    assert_eq!(doc.recovery(), Recovery::default());
}

/// PR #1320 S1.1, R2.1, S2.1: the rebuild scan's check at a usable length's end (`gap`) reads
/// at most `gap` + 9 bytes and makes no glued check. The read itself is pinned: `endstream`
/// ends chunk 0 and the byte after it, `x`, starts chunk 1, which the store doesn't hold. With
/// gap 4 the body reads without asking for chunk 1 (the marker, 4 spaces and `endstream`
/// charged, 14 bytes, no `EndstreamGlued`); with no gap the same body is `NeedData` for chunk 1,
/// and with every chunk held it notes `EndstreamGlued` for the same charge.
#[test]
fn the_scans_length_check_makes_no_glued_check() {
    use crate::lexer::{LexBudget, Parser};
    use crate::stream::{Length, read_body_within};
    use crate::{CHUNK, FileBytes, Tolerance};
    let limits = Limits::default();
    let body = b"\nabc    endstream";
    let start = CHUNK.saturating_sub(body.len());
    let mut data = vec![b'z'; start];
    data.extend(body);
    data.extend(b"x more");
    let store = |held: &[usize]| {
        let len = u64::try_from(data.len()).unwrap_or(u64::MAX);
        let mut s = FileBytes::new(len, &limits).expect("within the limit");
        for (i, chunk) in data.chunks(CHUNK).enumerate() {
            if held.contains(&i) {
                s.supply(i, chunk).expect("a new chunk");
            }
        }
        s
    };
    let range = start.saturating_add(1)..start.saturating_add(4);
    for (gap, held, glued) in [
        (Some(4), &[0][..], Some(false)),
        (None, &[0][..], None),
        (None, &[0, 1][..], Some(true)),
    ] {
        let bytes = store(held);
        let budget = LexBudget::new(data.len(), &limits);
        let mut p = Parser::new(crate::input::Input::from(&bytes), start, &limits, &budget);
        let got =
            read_body_within(&mut p.lexer, || Ok(Length::Value(3)), gap).map_err(SyntaxError::from);
        match glued {
            Some(glued) => {
                assert_eq!(got, Ok(range.clone()), "{gap:?} {held:?}");
                assert_eq!(budget.used(), 14, "{gap:?} {held:?}");
                assert_eq!(
                    budget.noted().contains(Tolerance::EndstreamGlued),
                    glued,
                    "{gap:?} {held:?}"
                );
            }
            None => assert!(
                matches!(&got, Err(SyntaxError::NeedData(set)) if set.as_slice() == [1]),
                "{gap:?} {held:?}: {got:?}"
            ),
        }
    }
}

/// #980: the glued `endstream` check, on the lexer: a regular byte runs the keyword on; white
/// space (NUL included), a delimiter or the end of the input don't. Nothing is charged.
#[test]
fn only_a_regular_byte_glues_to_endstream() {
    let limits = Limits::default();
    for (data, glued) in [
        ("e", true),
        ("1", true),
        ("\x0b", true),
        ("", false),
        ("\0", false),
        (" ", false),
        ("%", false),
        ("<", false),
    ] {
        let budget = crate::lexer::LexBudget::new(data.len(), &limits);
        let mut p = crate::lexer::Parser::new(data.as_bytes(), 0, &limits, &budget);
        assert_eq!(p.lexer.at_regular(), Ok(glued), "{data:?}");
        assert_eq!((p.lexer.pos(), budget.used()), (0, 0), "{data:?}");
    }
}
