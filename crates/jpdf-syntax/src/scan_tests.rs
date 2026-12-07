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

/// The bound specs/core/rebuild.md (Limits, Work bound) states: bytes charged per byte of the
/// file, beyond the root's own.
const BOUND: usize = 9;

/// ADR 0021 point 4: the scan's work is linear in the file's size. Each unit repeated n, 2n and
/// 3n times adds exactly the same charge per n (no term grows with the count), and the whole
/// charge stays within [`BOUND`] bytes per byte of the file, plus the root's own bytes.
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
        assert!(
            c[2] <= BOUND * (len - ROOT.len()) + root,
            "{name}: {}",
            c[2]
        );
    }
    // Mixes after a stream with no `endstream` (its search charges the rest of the file once):
    // padded headers, each searched, looked back over and lexed; failed arrays whose header
    // bytes are lexed in the failed value, looked back over and lexed again (S2.3: 4.4 bytes
    // per byte, past the 4 the spec stated before); integers whose reference look-aheads read
    // the tokens after them again.
    for (unit, n) in [
        (UNITS[9], 300),
        (&b"9 0 obj [\n"[..], 2000),
        (&b"9 0 obj [1 2 R\n"[..], 2000),
        (&b"9 0 obj [1 2 3 4 5 6 7\n"[..], 2000),
    ] {
        let mut mix = ROOT.to_vec();
        mix.extend(b"9 0 obj << >> stream\n");
        for _ in 0..n {
            mix.extend(unit);
        }
        let c = charged(&mix);
        let name = String::from_utf8_lossy(unit);
        assert!(c <= BOUND * (mix.len() - ROOT.len()) + root, "{name}: {c}");
    }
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
/// section: the loop file charges exactly the section's bytes more, from `xref` to its
/// dictionary's `>>` (the chain read lexes them once; the newline after them, 1 of the
/// section's 64 bytes, is the scan's in both files), and builds the trailer's three objects
/// (the dictionary and two integers) more. Each file opens at exactly its charge and fails one
/// byte under it (S2.5), and at exactly its least object limit and fails one under.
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
    assert_eq!(section.trim_end().len(), 63);
    assert_eq!(looped_used, control_used + section.trim_end().len());
    let at_most = |slack| Limits {
        lex_budget_factor: 0,
        lex_budget_slack: slack,
        ..Limits::default()
    };
    for (data, used) in [(&looped, looped_used), (&control, control_used)] {
        assert!(parse(data, &at_most(used)).is_ok(), "{used}");
        assert_eq!(
            parse(data, &at_most(used - 1)),
            Err(SyntaxError::LimitExceeded("bytes lexed per document"))
        );
    }
    // `least_objects` checks one under each.
    assert_eq!(least_objects(&looped), least_objects(&control) + 3);
}

/// The byte read before a header's number and before `trailer` is charged (S1.1): a header
/// one byte into the file charges 3 bytes more than at its first byte (the leading byte is
/// searched once, and read twice by the look-back: once where the number's digits stop, once
/// as the byte before the number; R2.5), and the budget check falls between the last of
/// those and one past it.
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

/// A stream's direct `/Length` is checked by reading at most 4 bytes of white space and 9 more
/// at its end (S1.3, S2.1): streams whose `/Length` points into one long white-space run, each
/// with its own early `endstream`, stay under the bound when both the stream count and the
/// run grow, and the charge grows by the same amount each time both double.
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
    let mut c = Vec::new();
    for (streams, run) in [(100, 10_000), (200, 20_000), (300, 30_000)] {
        let data = file(streams, run);
        let used = charged(&data);
        assert!(
            used <= BOUND * (data.len() - ROOT.len()) + root,
            "{streams} {run}: {used}"
        );
        c.push(used);
    }
    assert_eq!(c[1] - c[0], c[2] - c[1]);
}

/// A direct `/Length` that misses `endstream` charges the white space it steps over (at most
/// 4 bytes) and the 9 bytes compared with `endstream` (R3.2), against the same file with the
/// unusable length `-1` (the same tokens): landing on 2 spaces and `zz` adds 11, landing on
/// `zz` adds 9; each file opens at exactly its charge and fails one byte under.
#[test]
fn a_missed_length_charges_its_check() {
    let file = |length: &str| {
        let mut data = ROOT.to_vec();
        data.extend(
            format!("9 0 obj << /Length {length} >> stream\nab  zz\nendstream endobj\n").as_bytes(),
        );
        data
    };
    let unusable = charged(&file("-1"));
    assert_eq!(charged(&file("02")), unusable + 2 + 9);
    assert_eq!(charged(&file("04")), unusable + 9);
    // A length that holds (S4.3): `ab` then 2 spaces and `endstream` charges those 2 and the 9
    // matched, where the unusable length's search charges `ab`, the spaces and the 9: 2 less.
    let held = |length: &str| {
        let mut data = ROOT.to_vec();
        data.extend(
            format!("9 0 obj << /Length {length} >> stream\nab  endstream endobj\n").as_bytes(),
        );
        data
    };
    assert_eq!(charged(&held("02")) + 2, charged(&held("-1")));
    for data in [file("02"), file("04"), file("-1"), held("02")] {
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
