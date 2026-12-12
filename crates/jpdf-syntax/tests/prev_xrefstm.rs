//! #1028 (P14, ADR 0025 point 2): a hybrid file whose `/Prev` names the cross-reference stream
//! its `/XRefStm` already names, against the committed engine table.
//!
//! `tests/engines/prev_xrefstm.tsv` is the output of `tests/engines/prev_xrefstm.py`: for each
//! table trailer (`/XRefStm S`, `/Prev S`, both; each with and without `/Root`) and each
//! dictionary of the stream at S (nothing, a `/Prev` to an older table listing object 9, a
//! `/Root` to a second catalog, both), the in-use entries qpdf 12.4.2 and mutool 1.28.6 list
//! (as the object bodies their offsets hold), their page counts and warnings, and pdfinfo's
//! page count. This test builds the same files (the `fnv` column, FNV-1a of the file, ties
//! them) and checks:
//! - the table has exactly this test's rows, in order, each tied to its file;
//! - qpdf and mutool list the same entries in every row, and read `both` (`/XRefStm S /Prev S`)
//!   as they read `prev` (`/Prev S`): the stream's dictionary is an older trailer, its `/Prev`
//!   followed (object 9 listed) under a `/Prev` to it and never under the `/XRefStm` alone;
//! - jpdf (`XrefDocument::parse`, objects 3 and 9 resolved, the trailer's `/Root`) lists object
//!   9 exactly where they do, with no rebuild and no tolerance, and reads `both` as `prev`;
//!   `/Root` is read from the table's trailer alone (`XrefDocument::trailer`, ADR 0039 point 3),
//!   so without one there is none, as qpdf finds none (mutool shows no page; pdfinfo shows the
//!   pages of the stream dictionary's `/Root`, even under the `/XRefStm` alone);
//! - the stream counts once against `max_xref_sections` and its records once against
//!   `max_xref_entries` (#1028): each file opens at its distinct counts and fails one under.

use jpdf_syntax::{Limits, ObjRef, Object, SyntaxError, Tolerances, XrefDocument};

const TABLE: &str = include_str!("engines/prev_xrefstm.tsv");

const TRAILERS: [&str; 6] = [
    "stm",
    "prev",
    "both",
    "stm-noroot",
    "prev-noroot",
    "both-noroot",
];
const DICTS: [&str; 4] = ["-", "prev", "root", "both"];

const OBJECTS: [(usize, &str); 7] = [
    (1, "<< /Type /Catalog /Pages 2 0 R >>"),
    (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
    (
        3,
        "<< /Type /Page /Parent 2 0 R /Resources << >> /MediaBox [0 0 10 10] >>",
    ),
    (6, "<< /Type /Catalog /Pages 7 0 R >>"),
    (7, "<< /Type /Pages /Kids [3 0 R 8 0 R] /Count 2 >>"),
    (
        8,
        "<< /Type /Page /Parent 7 0 R /Resources << >> /MediaBox [0 0 20 20] >>",
    ),
    (9, "(old)"),
];

/// FNV-1a, 64 bits, as the script's `fnv1a64`.
fn fnv1a64(data: &[u8]) -> String {
    let hash = data.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// One record of `/W [1 2 1]`: type 1, a two-byte offset, generation 0.
fn record(offset: usize) -> Vec<u8> {
    // Every file here is under 64 KiB.
    let [hi, lo] = u16::try_from(offset).unwrap_or(u16::MAX).to_be_bytes();
    vec![1, hi, lo, 0]
}

/// The script's `build`.
fn build(trailer: &str, dict: &str) -> Vec<u8> {
    let mut data = b"%PDF-1.7\n".to_vec();
    let mut offs = Vec::new();
    for (num, body) in OBJECTS {
        offs.push((num, data.len()));
        data.extend(format!("{num} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let off = |n: usize| offs.iter().find(|(m, _)| *m == n).map_or(0, |(_, o)| *o);
    let p = data.len();
    data.extend(
        format!(
            "xref\n0 1\n0000000000 65535 f\r\n9 1\n{:010} 00000 n\r\n",
            off(9)
        )
        .as_bytes(),
    );
    data.extend(b"trailer\n<< /Size 10 /Root 1 0 R >>\n");
    let s = data.len();
    let mut extra = String::new();
    if matches!(dict, "prev" | "both") {
        extra.push_str(&format!(" /Prev {p}"));
    }
    if matches!(dict, "root" | "both") {
        extra.push_str(" /Root 6 0 R");
    }
    let mut recs = record(off(3));
    recs.extend(record(s));
    data.extend(
        format!(
            "5 0 obj\n<< /Type /XRef /W [1 2 1] /Size 10 /Index [3 1 5 1]{extra} /Length {} >>\nstream\n",
            recs.len()
        )
        .as_bytes(),
    );
    data.extend(&recs);
    data.extend(b"\nendstream\nendobj\n");
    let at = data.len();
    data.extend(b"xref\n0 3\n0000000000 65535 f\r\n");
    for n in [1, 2] {
        data.extend(format!("{:010} 00000 n\r\n", off(n)).as_bytes());
    }
    data.extend(b"6 3\n");
    for n in [6, 7, 8] {
        data.extend(format!("{:010} 00000 n\r\n", off(n)).as_bytes());
    }
    let mut keys = "/Size 10".to_string();
    if !trailer.ends_with("-noroot") {
        keys.push_str(" /Root 1 0 R");
    }
    let kind = trailer.trim_end_matches("-noroot");
    if matches!(kind, "stm" | "both") {
        keys.push_str(&format!(" /XRefStm {s}"));
    }
    if matches!(kind, "prev" | "both") {
        keys.push_str(&format!(" /Prev {s}"));
    }
    data.extend(format!("trailer\n<< {keys} >>\nstartxref\n{at}\n%%EOF\n").as_bytes());
    data
}

fn obj(num: u32) -> ObjRef {
    ObjRef { num, generation: 0 }
}

/// jpdf's reading of a file: object 9 listed (`9o`, its string) or not (`-`), the trailer's
/// `/Root`, and the tolerances; `None` when it doesn't open or object 3 isn't the page.
fn jpdf(data: &[u8]) -> Option<(&'static str, Option<u32>, Tolerances, bool)> {
    let doc = XrefDocument::parse(data, &Limits::default()).ok()?;
    let page = doc.resolve(obj(3)).ok()?;
    let Object::Dict(page) = &*page else {
        return None;
    };
    page.get(b"MediaBox")?;
    let nine = match doc.resolve(obj(9)).map(|v| (*v).clone()) {
        Ok(Object::String(s)) if s.as_slice() == b"old" => "9o",
        Ok(Object::Null) => "-",
        _ => return None,
    };
    let root = match doc.trailer().get(b"Root") {
        Some(Object::Ref(r)) => Some(r.num),
        _ => None,
    };
    let recovery = doc.recovery();
    Some((nine, root, recovery.tolerances(), recovery.is_intact()))
}

/// The table's rows, after its version line and header, as cells.
fn rows() -> Vec<Vec<&'static str>> {
    let mut lines = TABLE.lines();
    assert_eq!(
        lines.next(),
        Some("# qpdf version 12.4.2; mutool version 1.28.6; pdfinfo version 26.11.0")
    );
    assert_eq!(
        lines.next(),
        Some(
            "trailer\tdict\tfnv\tqpdf\tqpdf_pages\tqpdf_warn\tmutool\tmutool_pages\tmutool_warn\tpdfinfo_pages\tpdfinfo_warn"
        )
    );
    lines.map(|l| l.split('\t').collect()).collect()
}

/// Every row: tied to its file, the engines' reading (qpdf and mutool alike; `both` as `prev`),
/// and jpdf's: object 9 listed exactly where they list it, `/Root` only from the table's
/// trailer, no tolerance, no rebuild.
#[test]
fn jpdf_reads_a_prev_to_the_xrefstm_stream_as_qpdf_and_mutool_do() {
    let rows = rows();
    let inputs: Vec<(&str, &str)> = TRAILERS
        .iter()
        .flat_map(|t| DICTS.iter().map(move |d| (*t, *d)))
        .collect();
    assert_eq!(rows.len(), inputs.len(), "24 rows");
    for (row, (trailer, dict)) in rows.iter().zip(&inputs) {
        assert_eq!(row.len(), 11, "{row:?}");
        let [
            t,
            d,
            fnv,
            qpdf,
            qpdf_pages,
            _,
            mutool,
            mutool_pages,
            _,
            pdfinfo_pages,
            _,
        ] = row[..]
        else {
            panic!("{row:?}: 11 cells");
        };
        assert_eq!((t, d), (*trailer, *dict));
        let data = build(trailer, dict);
        assert_eq!(fnv, fnv1a64(&data), "{trailer} {dict}: the script's file");
        // The stream's own `/Prev` is followed exactly when the table's `/Prev` names it.
        let kind = trailer.trim_end_matches("-noroot");
        let follows = kind != "stm" && matches!(*dict, "prev" | "both");
        let listed = if follows {
            "1c 2t 3a 5x 6d 7u 8b 9o"
        } else {
            "1c 2t 3a 5x 6d 7u 8b"
        };
        let has_root = !trailer.ends_with("-noroot");
        assert_eq!(mutool, listed, "{trailer} {dict}");
        // Pages: catalog 1's one page under the table's `/Root`. Without it qpdf opens nothing
        // and mutool shows no page, while pdfinfo shows catalog 6's two pages whenever the
        // stream's dictionary has `/Root 6 0 R`, under the `/XRefStm` alone too, and otherwise
        // one page.
        let stream_root = matches!(*dict, "root" | "both");
        let pages = match (has_root, stream_root) {
            (true, _) => ("1", "1", "1"),
            (false, true) => ("x", "0", "2"),
            (false, false) => ("x", "0", "1"),
        };
        assert_eq!(
            (qpdf_pages, mutool_pages, pdfinfo_pages),
            pages,
            "{trailer} {dict}"
        );
        // qpdf finds no `/Root` without the table's: the stream's dictionary doesn't lend one.
        assert_eq!(
            qpdf,
            if has_root { listed } else { "x" },
            "{trailer} {dict}"
        );
        if kind == "both" {
            let prev = trailer.replace("both", "prev");
            let twin = rows
                .iter()
                .find(|r| r[0] == prev && r[1] == *dict)
                .expect("the prev row");
            assert_eq!(row[3..], twin[3..], "{trailer} {dict} reads as {prev}");
        }
        let nine = if follows { "9o" } else { "-" };
        let root = has_root.then_some(1);
        assert_eq!(
            jpdf(&data),
            Some((nine, root, Tolerances::NONE, true)),
            "{trailer} {dict}"
        );
    }
}

const ENTRIES: SyntaxError = SyntaxError::LimitExceeded("cross-reference entries");
const SECTIONS: SyntaxError = SyntaxError::LimitExceeded("cross-reference sections");

/// Opens `data` at these two limits.
fn open(data: &[u8], entries: usize, sections: usize) -> Result<(), SyntaxError> {
    let limits = Limits {
        max_xref_entries: entries,
        max_xref_sections: sections,
        ..Limits::default()
    };
    XrefDocument::parse(data, &limits).map(|_| ())
}

/// The order #1028 leaves to #1504: the newest table's `/XRefStm` reads the stream at S and its
/// `/Prev` names an older table, whose own `/Prev` names S, whose own `/Prev` names the oldest
/// table, which alone lists object 9. The stream is kept only for its own trailer's `/Prev`, so
/// this `/Prev` reads it again, its dictionary a trailer (object 9 is found through its
/// `/Prev`): it counts twice against both limits, as on main before #1028 (5 sections for 4
/// distinct ones; 10 records for 8: the newest table's 3, the stream's 2 twice, the older
/// table's 1, the oldest table's 2). The same when the older table's trailer names S as its
/// `/XRefStm` too (S3.2 of PR #1503): that offset was tried, so it is not read there, and the
/// `/Prev` from that trailer reads it again.
#[test]
fn a_prev_from_another_trailer_reads_the_stream_again() {
    for repeat in [false, true] {
        let data = other_trailer(repeat);
        let doc = XrefDocument::parse(&data, &Limits::default()).expect("opens");
        assert!(matches!(
            &*doc.resolve(obj(3)).expect("the page"),
            Object::Dict(_)
        ));
        assert_eq!(
            doc.resolve(obj(9)).map(|v| (*v).clone()),
            Ok(Object::String(b"old".to_vec())),
            "{repeat}"
        );
        assert!(doc.recovery().is_intact(), "{repeat}");
        assert_eq!(open(&data, 10, 5), Ok(()), "{repeat}");
        assert_eq!(open(&data, 9, 5), Err(ENTRIES), "{repeat}");
        assert_eq!(open(&data, 10, 4), Err(SECTIONS), "{repeat}");
    }
    // S4.3 of PR #1503: the older trailer's repeated `/XRefStm S` is not read there, so it
    // costs exactly its key's bytes of the lexing budget and one object, one under failing.
    let (plain, repeat) = (other_trailer(false), other_trailer(true));
    let key = repeat.len().saturating_sub(plain.len());
    let lex = |n| Limits {
        lex_budget_factor: 0,
        lex_budget_slack: n,
        ..Limits::default()
    };
    let objects = |n| Limits {
        max_objects_per_job: n,
        ..Limits::default()
    };
    let (r, p) = (least(&repeat, lex), least(&plain, lex));
    let spent = Err(SyntaxError::LimitExceeded("bytes lexed per job"));
    assert_eq!(r, (p.0.saturating_add(key), spent), "key {key}");
    let (r, p) = (least(&repeat, objects), least(&plain, objects));
    let made = Err(SyntaxError::LimitExceeded("objects per job"));
    assert_eq!(r, (p.0.saturating_add(1), made));
}

/// The file of `a_prev_from_another_trailer_reads_the_stream_again`; with `repeat`, the older
/// table's trailer has `/XRefStm S` before its `/Prev S`.
fn other_trailer(repeat: bool) -> Vec<u8> {
    let mut data = b"%PDF-1.7\n".to_vec();
    let mut offs = Vec::new();
    for (num, body) in OBJECTS.iter().take(3).chain(OBJECTS.iter().skip(6)) {
        offs.extend([data.len()]);
        data.extend(format!("{num} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let oldest = data.len();
    let nine = offs.get(3).copied().unwrap_or(0);
    data.extend(format!("xref\n0 1\n0000000000 65535 f\r\n9 1\n{nine:010} 00000 n\r\n").as_bytes());
    data.extend(b"trailer\n<< /Size 10 /Root 1 0 R >>\n");
    let s = data.len();
    let mut recs = record(offs.get(2).copied().unwrap_or(0));
    recs.extend(record(s));
    data.extend(
        format!(
            "4 0 obj\n<< /Type /XRef /W [1 2 1] /Size 10 /Index [3 2] /Prev {oldest} /Length {} >>\nstream\n",
            recs.len()
        )
        .as_bytes(),
    );
    data.extend(&recs);
    data.extend(b"\nendstream\nendobj\n");
    let older = data.len();
    data.extend(b"xref\n0 1\n0000000000 65535 f\r\n");
    let stm = if repeat {
        format!(" /XRefStm {s}")
    } else {
        String::new()
    };
    data.extend(format!("trailer\n<< /Size 10 /Root 1 0 R{stm} /Prev {s} >>\n").as_bytes());
    let newest = data.len();
    data.extend(b"xref\n0 3\n0000000000 65535 f\r\n");
    for o in offs.iter().take(2) {
        data.extend(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    data.extend(
        format!("trailer\n<< /Size 10 /Root 1 0 R /XRefStm {s} /Prev {older} >>\n").as_bytes(),
    );
    data.extend(format!("startxref\n{newest}\n%%EOF\n").as_bytes());
    data
}

/// The smallest `n` (up to 10 000) at which `data` opens under `limits(n)`, and the error one
/// under it.
fn least(data: &[u8], limits: impl Fn(usize) -> Limits) -> (usize, Result<(), SyntaxError>) {
    let opens = |n| XrefDocument::parse(data, &limits(n)).map(|_| ());
    let n = (1..10_000).find(|n| opens(*n).is_ok()).unwrap_or(0);
    (n, opens(n.saturating_sub(1)))
}

/// #1028 (S2.2 of PR #1503): the shared stream is not lexed or parsed again. Against an
/// independent measure, its `prev` twin, which differs only by the key: a `both` file needs
/// exactly the bytes of ` /XRefStm S` more of the lexing budget, and one object more of
/// `max_objects_per_job` (each `/Prev` or `/XRefStm` key costs one, as `stm -` and `prev -`
/// need the same), for every stream dictionary; one under fails with that limit. Reading the
/// stream again, as on main, needed about 100 bytes and 13 objects more. And against its `stm`
/// twin (S3.1 of PR #1503), which reads S through the `/XRefStm` alone, so a reread of every
/// dictionary a `/Prev` reaches, which would raise the `prev` twin as much, still fails: where
/// the stream's own `/Prev` is not followed (`-`, `root`), a `both` file needs exactly the bytes
/// of ` /Prev S` and one object more.
#[test]
fn the_shared_stream_is_lexed_once() {
    let lex = |n| Limits {
        lex_budget_factor: 0,
        lex_budget_slack: n,
        ..Limits::default()
    };
    let objects = |n| Limits {
        max_objects_per_job: n,
        ..Limits::default()
    };
    let spent = Err(SyntaxError::LimitExceeded("bytes lexed per job"));
    let made = Err(SyntaxError::LimitExceeded("objects per job"));
    for dict in DICTS {
        let (both, prev) = (build("both", dict), build("prev", dict));
        let key = both.len().saturating_sub(prev.len());
        let (b, p) = (least(&both, lex), least(&prev, lex));
        assert_eq!(
            b,
            (p.0.saturating_add(key), spent.clone()),
            "{dict}: key {key}"
        );
        let (b, p) = (least(&both, objects), least(&prev, objects));
        assert_eq!(b, (p.0.saturating_add(1), made.clone()), "{dict}");
    }
    for dict in ["-", "root"] {
        let (both, stm) = (build("both", dict), build("stm", dict));
        let key = both.len().saturating_sub(stm.len());
        let (b, t) = (least(&both, lex), least(&stm, lex));
        assert_eq!(
            b,
            (t.0.saturating_add(key), spent.clone()),
            "{dict}: key {key}"
        );
        let (b, t) = (least(&both, objects), least(&stm, objects));
        assert_eq!(b, (t.0.saturating_add(1), made.clone()), "{dict}");
    }
    // S4.2 of PR #1503: where the stream's own `/Prev` is followed no twin reads S alone, so
    // the minima are pinned (main's read again needed 497 and 521 bytes, 36 and 38 objects).
    for (dict, bytes, count) in [("prev", 389, 22), ("both", 401, 23)] {
        let both = build("both", dict);
        assert_eq!(least(&both, lex), (bytes, spent.clone()), "{dict}");
        assert_eq!(least(&both, objects), (count, made.clone()), "{dict}");
    }
}

/// #1028: the stream a `/Prev` and an `/XRefStm` both name counts once against
/// `max_xref_sections`, and its records once against `max_xref_entries`: each file opens at its
/// distinct counts (the table's 6 records, the stream's 2, and the older table's 2 when the
/// stream's `/Prev` is followed; 2 or 3 sections) and fails one under either. Before #1028 a
/// `both` file needed one section and the stream's 2 records more than its `prev` twin.
#[test]
fn the_shared_stream_counts_once() {
    let (entries, sections) = (ENTRIES, SECTIONS);
    for trailer in ["stm", "prev", "both"] {
        for dict in DICTS {
            let follows = trailer != "stm" && matches!(dict, "prev" | "both");
            let (e, s) = if follows { (10, 3) } else { (8, 2) };
            let data = build(trailer, dict);
            let case = format!("{trailer} {dict}");
            assert_eq!(open(&data, e, s), Ok(()), "{case}");
            assert_eq!(open(&data, e - 1, s), Err(entries.clone()), "{case}");
            assert_eq!(open(&data, e, s - 1), Err(sections.clone()), "{case}");
        }
    }
}
