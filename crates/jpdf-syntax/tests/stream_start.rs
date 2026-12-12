//! #796, ADR 0025 points 4 and 5: the start of a stream's data against the committed engine
//! table.
//!
//! `tests/engines/stream_start.tsv` is the output of `tests/engines/stream_start.py`: for every
//! input of ADR 0025 point 2's neighborhood (the 256-value sweep after the 57 prefixes, and the
//! 2,801 sequences of 0 to 4 bytes over the six Table 1 bytes and VT with each terminator and
//! after eight leading spaces), where qpdf and mutool start the data, as an offset from the byte
//! after `stream`, or `x`. This test builds the same object (`<< /Length 23 >>`, `stream`, the
//! input, the terminator, the rest of the data, `\nendstream`) in a file of its own and checks
//! the reader against the table, not against its own rule:
//! - an input whose first byte (after the eight spaces, if any) is regular continues the
//!   keyword (`streamabc` is one token, ISO 32000-2 §7.2.3), so the object is a dictionary
//!   followed by another keyword, which the reader doesn't read (specs/core/streams.md item 4);
//!   the engines never agree on a start there (qpdf reads data or fails, mutool always fails);
//! - an input both engines start at the same offset is accepted, and its data starts there;
//! - every other input is `Malformed("no end-of-line marker after stream")` (point 3: no
//!   framing exception applies to the start).
//!
//! The row counts and the agreed counts are pinned too, so a truncated table fails.
//!
//! #980: an accepted input reports `Tolerance::StreamDataStart` exactly when its data does not
//! start right after a CR LF or LF that directly follows `stream` (specs/core/recovery.md): the
//! kind is checked on every accepted row, against the table's start offset and the bytes before
//! it, and the rows without it are counted.

use std::sync::Arc;

use jpdf_syntax::{Limits, ObjRef, Object, SyntaxError, Tolerance, XrefDocument};

const TABLE: &str = include_str!("engines/stream_start.tsv");

/// The 22 data bytes after the terminator, as in the script's `DATA_TAIL`.
const DATA_TAIL: &[u8] = b"bcdefghijklmnopqrstuvw";

/// The file the script builds for one row (`build`): a catalog (1), an empty page tree (2) and
/// the stream (3), with its cross-reference table; and the offset where `stream` ends.
fn file(lead: usize, seq: &[u8], term: u8) -> (Vec<u8>, usize) {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for obj in [
        &b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n"[..],
        b"2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n",
    ] {
        offsets.push(out.len());
        out.extend(obj);
    }
    offsets.push(out.len());
    out.extend(b"3 0 obj\n<< /Length 23 >>\nstream");
    let end = out.len();
    out.extend(std::iter::repeat_n(b' ', lead));
    out.extend(seq);
    out.push(term);
    out.extend(DATA_TAIL);
    out.extend(b"\nendstream\nendobj\n");
    let xref = out.len();
    out.extend(b"xref\n0 4\n0000000000 65535 f \n");
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").bytes());
    (out, end)
}

/// Where the reader starts the data (`None`: the object is not a stream), and whether the
/// resolve reported `Tolerance::StreamDataStart`.
fn read(data: &[u8]) -> Result<(Option<usize>, bool), SyntaxError> {
    let doc = XrefDocument::parse(data, &Limits::default(), Box::new(jpdf_syntax::NoDecoder))?;
    let object: Arc<Object> = doc.resolve(ObjRef {
        num: 3,
        generation: 0,
    })?;
    let noted = doc
        .recovery()
        .tolerances()
        .contains(Tolerance::StreamDataStart);
    Ok((object.as_stream().map(|stream| stream.data.start), noted))
}

/// Rows whose first byte after `stream` is regular (VT is: it is not Table 1 white space). In
/// the sweep, the empty prefix's 240 regular values and the 8 prefixes that start with VT
/// (2,048): 2,288. In the sequences without leading spaces, the 400 that start with VT, with
/// each of the 3 terminators, and the empty one before `a`: 1,201.
const KEYWORD_ROWS: usize = 2_288 + 1_201;

/// Agreed rows whose data starts right after CR LF or LF after `stream`, so that report no
/// `StreamDataStart` (some report `StreamLengthRecovered`: after LF CR the CR is data, and
/// `/Length 23` ends before the data does):
/// every row with no leading spaces that starts with LF or CR LF. In the sweep, the prefixes LF
/// (256), LF and one more byte (7 × 256) and CR LF (256), and the values LF after the empty
/// prefix and after CR (2): 2,306. In the sequences, the 400 that start with LF and the 57 that
/// start with CR LF, each with 3 terminators: 1,371.
const MARKER_ROWS: usize = 2_306 + 1_371;

#[test]
fn the_data_starts_where_both_engines_start_it() {
    let mut lines = TABLE.lines();
    let header = lines.next().unwrap_or_default();
    assert!(
        header.starts_with("# qpdf version 12.4.2; mutool version 1.28.6; 31398 inputs"),
        "{header}"
    );
    assert_eq!(lines.next(), Some("kind\tlead\tseq\tterm\tqpdf\tmutool"));
    let (mut rows, mut sweep, mut keyword, mut agreed, mut agreed_plain) = (0, 0, 0, 0, 0);
    let mut marker = 0;
    for line in lines {
        let cols: Vec<&str> = line.split('\t').collect();
        let [kind, lead, seq, term, qpdf, mutool] = cols[..] else {
            panic!("row: {line}");
        };
        let lead: usize = lead.parse().expect("lead");
        let seq: Vec<u8> = (0..seq.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&seq[i..i + 2], 16).expect("hex"))
            .collect();
        let [term] = term.as_bytes() else {
            panic!("terminator: {line}");
        };
        let (data, end) = file(lead, &seq, *term);
        let read = read(&data);
        let noted = matches!(read, Ok((_, true)));
        let got = read.map(|(start, _)| start.map(|s| s.wrapping_sub(end)));
        rows += 1;
        sweep += usize::from(kind == "sweep");
        let both = qpdf == mutool && qpdf != "x";
        let first = data.get(end).copied().unwrap_or_default();
        if !b"\0\t\n\x0c\r ()<>[]{}/%".contains(&first) {
            keyword += 1;
            assert!(!both, "engines agree after a regular byte: {line}");
            assert!(matches!(got, Ok(None)), "read {got:?}: {line}");
            assert!(!noted, "no stream, no kind: {line}");
        } else if both {
            agreed += 1;
            if kind == "seq" && lead == 0 && *term == b'a' {
                agreed_plain += 1;
            }
            let want: usize = qpdf.parse().expect("offset");
            assert_eq!(got, Ok(Some(want)), "agreed: {line}");
            let before = data.get(end..end.saturating_add(want));
            let strict = matches!(before, Some(b"\n" | b"\r\n"));
            marker += usize::from(strict);
            assert_eq!(noted, !strict, "the start's kind: {line}");
        } else {
            assert!(
                matches!(
                    got,
                    Err(SyntaxError::Malformed {
                        what: "no end-of-line marker after stream",
                        ..
                    })
                ),
                "split ({qpdf} {mutool}), read {got:?}: {line}"
            );
        }
    }
    // ADR 0025: 14,592 sweep inputs and 2,801 sequences × 3 terminators × 2 leads; 1,084 of
    // the 2,801 plain sequences agreed.
    assert_eq!((rows, sweep), (31_398, 14_592));
    assert_eq!(keyword, KEYWORD_ROWS);
    assert_eq!((agreed, agreed_plain), (13_062, 1_084));
    assert_eq!(marker, MARKER_ROWS);
}
