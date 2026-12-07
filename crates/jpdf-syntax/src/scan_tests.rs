//! The rebuild scan's bounds (ADR 0021 point 4; specs/core/rebuild.md items 5 and 6).

use crate::{Limits, RebuildCause, SyntaxError, XrefDocument};

/// A catalog and a one-page tree, with no `startxref`: every file here is rebuilt.
const ROOT: &[u8] = b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n3 0 obj << /Type /Page >> endobj\n";

fn hostile(unit: &[u8], n: usize) -> Vec<u8> {
    let mut data = ROOT.to_vec();
    for _ in 0..n {
        data.extend(unit);
    }
    data
}

/// Bytes the rebuild charged, for a file that opens.
fn charged(data: &[u8]) -> usize {
    let doc = XrefDocument::parse(data, &Limits::default()).expect("rebuilt");
    assert_eq!(doc.recovery().rebuild(), Some(RebuildCause::NoStartxref));
    doc.read_state().0
}

/// The units the work bound is tested on: fake headers nested in unterminated strings, arrays
/// and dictionaries, bare `obj` and `trailer` keywords, streams with no `endstream`, values
/// that end before a fake header, closed strings, headers padded with long white-space runs,
/// values followed by a comment that runs to the end of the file's one line, fake headers in
/// comments, and names that spell the keywords.
const UNITS: [&[u8]; 15] = [
    b"9 0 obj (",
    b"9 0 obj <<",
    b"obj ",
    b"trailer ",
    b"9 0 obj << >> stream\n",
    b"9 0 obj 7 ",
    b"(x) ",
    b"9 0 obj [ 9 0 obj ",
    b"9 0 obj << /A 1 8 0 obj ",
    b"9                                                                0                                                                obj ",
    // A comment after a value, all on one line: the look-ahead steps over the rest of the line,
    // whose `obj`s are not searched again (R1.2).
    b"9 0 obj 7 %",
    b"9 0 obj << >> %",
    // A fake header in a comment, and names spelling the keywords (S1.4).
    b"% 9 0 obj 9 0 obj\n",
    b"/trailer /obj ",
    b"/9 0 obj ",
];

/// ADR 0021 point 4: the scan's work is linear in the file's size. Each unit repeated n, 2n and
/// 3n times adds exactly the same charge per n (no term grows with the count), and the whole
/// charge stays within the bound specs/core/rebuild.md item 6 states: 4 bytes per byte of the
/// file, plus the root's own bytes.
#[test]
fn the_scan_is_linear_on_hostile_shapes() {
    let root = charged(ROOT);
    for unit in UNITS {
        let c: Vec<usize> = [500, 1000, 1500]
            .iter()
            .map(|n| charged(&hostile(unit, *n)))
            .collect();
        let name = String::from_utf8_lossy(unit);
        assert_eq!(c[1] - c[0], c[2] - c[1], "{name}");
        let len = hostile(unit, 1500).len();
        assert!(c[2] <= 4 * (len - ROOT.len()) + root, "{name}: {}", c[2]);
    }
    // The worst mix: a stream with no `endstream` (its search charges the rest of the file once),
    // then padded headers, each searched, looked back over and lexed.
    let mut mix = ROOT.to_vec();
    mix.extend(b"9 0 obj << >> stream\n");
    let tail = hostile(UNITS[9], 300);
    mix.extend(&tail[ROOT.len()..]);
    let c = charged(&mix);
    assert!(c <= 4 * (mix.len() - ROOT.len()) + root, "mix: {c}");
}

/// Every `Ok` comes after a budget check of every byte charged (ADR 0021 point 4): a budget of
/// exactly the bytes the rebuild charged opens, one less is the budget's error, mid-scan.
#[test]
fn the_rebuild_answers_within_the_budget() {
    for data in [ROOT.to_vec(), hostile(UNITS[4], 10), hostile(UNITS[0], 10)] {
        let used = charged(&data);
        let with = |slack| {
            let limits = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: slack,
                ..Limits::default()
            };
            XrefDocument::parse(&data, &limits).map(|d| d.read_state().0)
        };
        assert_eq!(with(used), Ok(used));
        assert_eq!(
            with(used - 1),
            Err(SyntaxError::LimitExceeded("bytes lexed per document"))
        );
    }
}

/// The smallest `max_objects_per_document` at which `data` opens.
fn least_objects(data: &[u8]) -> usize {
    let at = |n| {
        let limits = Limits {
            max_objects_per_document: n,
            ..Limits::default()
        };
        XrefDocument::parse(data, &limits).map(|_| ())
    };
    let least = (1..1000).find(|n| at(*n).is_ok()).unwrap_or(0);
    assert_eq!(
        at(least.saturating_sub(1)),
        Err(SyntaxError::LimitExceeded("objects per document"))
    );
    least
}

/// Every object the scan builds counts against `max_objects_per_document`, used or not: an
/// unused `[1 2 3]` adds its 4 objects, at the limit and one under.
#[test]
fn the_scan_counts_every_object_it_builds() {
    let mut more = ROOT.to_vec();
    more.extend(b"9 0 obj [1 2 3] endobj\n");
    assert_eq!(least_objects(&more), least_objects(ROOT) + 4);
}

/// A chain that reads a section and then fails (a `/Prev` loop) keeps its charges and its
/// objects when the rebuild starts (S1.10). The control replaces only the `startxref` offset
/// with one past the end (same width), so the scan sees the same bytes and the chain reads no
/// section: the loop file charges at least its trailer dictionary's bytes more, and builds the trailer's
/// three objects (the dictionary and two integers) more. A budget that only the control's
/// charge fits refuses the loop file.
#[test]
fn the_rebuild_keeps_the_chain_reads_charges() {
    let at = ROOT.len();
    let dict = format!("<< /Size 1 /Prev {at:06} >>");
    let section = format!("xref\n0 1\n0000000000 65535 f\r\ntrailer\n{dict}\n");
    let file = |offset: &str| {
        let mut data = ROOT.to_vec();
        data.extend(section.as_bytes());
        data.extend(format!("startxref\n{offset}\n%%EOF\n").as_bytes());
        data
    };
    let looped = file(&format!("{at:06}"));
    let control = file("999999");
    let parse = |data: &[u8], limits: &Limits| {
        XrefDocument::parse(data, limits).map(|d| (d.read_state().0, d.recovery().rebuild()))
    };
    let (looped_used, cause) = parse(&looped, &Limits::default()).expect("rebuilt");
    assert_eq!(cause, Some(RebuildCause::PrevLoop));
    let (control_used, cause) = parse(&control, &Limits::default()).expect("rebuilt");
    assert_eq!(cause, Some(RebuildCause::NoSectionAtOffset));
    assert!(
        looped_used >= control_used + dict.len(),
        "{looped_used} {control_used}"
    );
    let limits = Limits {
        lex_budget_factor: 0,
        lex_budget_slack: control_used,
        ..Limits::default()
    };
    assert!(parse(&control, &limits).is_ok());
    assert_eq!(
        parse(&looped, &limits),
        Err(SyntaxError::LimitExceeded("bytes lexed per document"))
    );
    assert_eq!(least_objects(&looped), least_objects(&control) + 3);
}

/// The byte read before a header's number and before `trailer` is charged (S1.1): a header
/// or trailer one byte into the file charges 3 bytes more than at its first byte (the byte
/// searched, the byte the look-back stops at, the byte before), and the budget check falls
/// between the last of those and one past it.
#[test]
fn the_reads_before_a_keyword_are_charged() {
    let at_start = b"1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n3 0 obj << /Type /Page >> endobj\n";
    let mut shifted = b" ".to_vec();
    shifted.extend(at_start);
    assert_eq!(charged(&shifted), charged(at_start) + 3);
    let mut trailer_start = b"trailer << /Root 1 0 R >>\n".to_vec();
    trailer_start.extend(at_start);
    let mut trailer_shifted = b" ".to_vec();
    trailer_shifted.extend(&trailer_start);
    // The extra byte is searched once and read once as the byte before `trailer`; the header
    // after it is unchanged.
    assert_eq!(charged(&trailer_shifted), charged(&trailer_start) + 2);
    for data in [shifted, trailer_shifted] {
        let used = charged(&data);
        let with = |slack| {
            let limits = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: slack,
                ..Limits::default()
            };
            XrefDocument::parse(&data, &limits).map(|d| d.read_state().0)
        };
        assert_eq!(with(used), Ok(used));
        assert_eq!(
            with(used - 1),
            Err(SyntaxError::LimitExceeded("bytes lexed per document"))
        );
    }
}

/// The scan never probes a stream's direct `/Length` (S1.3): streams whose `/Length` points
/// past a long white-space run, each with its own early `endstream`, charge linearly when both
/// the stream count and the run grow.
#[test]
fn stream_lengths_add_no_work() {
    let file = |streams: usize, run: usize| {
        let mut data = ROOT.to_vec();
        for _ in 0..streams {
            data.extend(
                format!("9 0 obj << /Length {run} >> stream\nx\nendstream endobj\n").as_bytes(),
            );
        }
        data.extend(vec![b' '; run]);
        data
    };
    let root = charged(ROOT);
    for (streams, run) in [(100, 10_000), (200, 20_000), (400, 40_000)] {
        let data = file(streams, run);
        let c = charged(&data);
        assert!(
            c <= 4 * (data.len() - ROOT.len()) + root,
            "{streams} {run}: {c}"
        );
    }
}
