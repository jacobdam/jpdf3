//! #1025 (P14, ADR 0025 points 2 to 4): a cross-reference stream whose data is longer than the
//! records its `/Index` names, against the committed engine table.
//!
//! `tests/engines/xref_stream_long.tsv` is the output of `tests/engines/xref_stream_long.py`: for
//! each section the stream can be (`start`, `prev`, `hybrid`), each `/Size` and `/Index` shape, each length
//! from one byte short to 100 bytes over and each fill of the extra bytes, and for the 256
//! values of one extra byte, the in-use entries qpdf 12.4.2 and mutool 1.28.6 list (as the
//! object bodies their offsets hold), their page counts and warnings, and pdfinfo's page count.
//! This test builds the same files (the `fnv` column, FNV-1a of the file, ties them) and checks:
//! - the table has exactly this test's rows, in order, each tied to its file;
//! - with bytes over (the tolerance's neighbourhood), qpdf and mutool read a row alike (the same
//!   entries and pages) exactly when every `/Index` subsection lists an entry (`COUNTED`), and
//!   jpdf (`XrefDocument::parse`, each object resolved, and `flat_page_tree`) reads those rows
//!   as they do, with no rebuild and `XrefStreamDataLong`; it refuses the rest (a count of 0, or
//!   `/Index []`), as it refuses every row one byte short: the section is not read (a rebuild
//!   from `BadSection`, or for an `/XRefStm` the table alone, `XRefStmIgnored`);
//! - at the exact length jpdf reads as before, with no kind, as the engines do where they agree
//!   (the `COUNTED` shapes); they split on the others there too (#1372).
//!
//! The counts are pinned too, so a truncated table fails.

use jpdf_syntax::{
    Limits, ObjRef, Object, RebuildCause, Recovery, SyntaxError, Tolerance, Tolerances,
    XrefDocument,
};

const TABLE: &str = include_str!("engines/xref_stream_long.tsv");

const SECTIONS: [&str; 3] = ["start", "prev", "hybrid"];
/// The stream's `/Size` and `/Index` (the script's `INDEXES`): `/Index` absent, one
/// subsection, two, one under a `/Size` of 7 (object 5, which the `rec` fill's records name, is
/// below it), a gap (the page no tree names is object 7), a subsection of count 0 last and
/// first, and none. Each lists objects 0 to 4 (and 7 for `gap`), but `empty`, which lists none.
const INDEXES: [(&str, &str); 8] = [
    ("size", " /Size 5"),
    ("one", " /Size 5 /Index [0 5]"),
    ("two", " /Size 5 /Index [0 2 2 3]"),
    ("big", " /Size 7 /Index [0 5]"),
    ("gap", " /Size 8 /Index [0 5 7 1]"),
    ("zero-last", " /Size 5 /Index [0 5 5 0]"),
    ("zero-first", " /Size 5 /Index [0 0 0 5]"),
    ("empty", " /Size 5 /Index []"),
];

/// The shapes whose subsections each list an entry: the pattern `XrefStreamDataLong` reads.
const COUNTED: [&str; 5] = ["size", "one", "two", "big", "gap"];
const OVERS: [i32; 10] = [-1, 0, 1, 2, 3, 4, 5, 8, 9, 100];
const FILLS: [&str; 3] = ["zero", "ff", "rec"];

const PAGE: &str = "<< /Type /Page /Parent 2 0 R /Resources << >> /MediaBox [0 0 10 10] >>";
const ORPHAN: &str = "<< /Type /Page /Parent 2 0 R /Resources << >> /MediaBox [0 0 50 50] >>";

/// One row's input: section, `/Index` shape, bytes over (negative: cut), and the fill (`zero`,
/// `ff`, `rec`, or a byte value for the sweep).
#[derive(Clone, Copy, PartialEq, Debug)]
struct Input {
    section: &'static str,
    index: &'static str,
    over: i32,
    fill: Fill,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Fill {
    Byte(u8),
    Rec,
}

/// The script's `rows()`, in order, with each row's `family` and `fill` cells.
fn inputs() -> Vec<(&'static str, String, Input)> {
    let mut rows = Vec::new();
    for section in SECTIONS {
        for (index, _) in INDEXES {
            for over in OVERS {
                if over < 0 && index == "empty" {
                    continue;
                }
                let fills: &[&str] = if over <= 0 { &["-"] } else { &FILLS };
                for fill in fills {
                    let bytes = match *fill {
                        "ff" => Fill::Byte(0xFF),
                        "rec" => Fill::Rec,
                        _ => Fill::Byte(0),
                    };
                    let input = Input {
                        section,
                        index,
                        over,
                        fill: bytes,
                    };
                    rows.push(("grid", (*fill).to_string(), input));
                }
            }
        }
    }
    for value in 0..=255u8 {
        let input = Input {
            section: "start",
            index: "size",
            over: 1,
            fill: Fill::Byte(value),
        };
        rows.push(("sweep", format!("{value:02x}"), input));
    }
    rows
}

fn fnv1a64(data: &[u8]) -> String {
    let h = data.iter().fold(0xCBF2_9CE4_8422_2325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01B3)
    });
    format!("{h:016x}")
}

/// One record of `/W [1 2 1]`: type, a two-byte offset, generation 0.
fn record(kind: u8, offset: usize) -> Option<Vec<u8>> {
    let [hi, lo] = u16::try_from(offset).ok()?.to_be_bytes();
    Some(vec![kind, hi, lo, 0])
}

fn stream_obj(out: &mut Vec<u8>, num: u32, rest: &str, data: &[u8]) {
    out.extend(
        format!(
            "{num} 0 obj\n<< /Type /XRef /W [1 2 1]{rest} /Length {} >>\nstream\n",
            data.len()
        )
        .as_bytes(),
    );
    out.extend(data);
    out.extend(b"\nendstream\nendobj\n");
}

/// Writes object `num` at the end of `out`; returns its offset.
fn put(out: &mut Vec<u8>, num: u32, body: &str) -> usize {
    let at = out.len();
    out.extend(format!("{num} 0 obj\n{body}\nendobj\n").as_bytes());
    at
}

/// The script's `build`.
fn build(input: Input) -> Option<Vec<u8>> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = put(&mut out, 1, "<< /Type /Catalog /Pages 2 0 R >>");
    let two = put(&mut out, 2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    let three = put(&mut out, 3, PAGE);
    let gap = input.index == "gap";
    let five = put(&mut out, if gap { 7 } else { 5 }, ORPHAN);
    let four = out.len();
    let mut body = record(0, 0)?;
    for at in [one, two, three, four] {
        body.extend(record(1, at)?);
    }
    if gap {
        body.extend(record(1, five)?);
    }
    if input.index == "empty" {
        body.clear();
    }
    match (usize::try_from(input.over), input.fill) {
        (Err(_), _) => {
            let cut = usize::try_from(input.over.unsigned_abs()).ok()?;
            body.truncate(body.len().checked_sub(cut)?);
        }
        (Ok(over), Fill::Rec) => body.extend(record(1, five)?.repeat(25).get(..over)?),
        (Ok(over), Fill::Byte(b)) => body.extend(std::iter::repeat_n(b, over)),
    }
    let index = INDEXES.iter().find(|(name, _)| *name == input.index)?.1;
    stream_obj(&mut out, 4, &format!("{index} /Root 1 0 R"), &body);
    match input.section {
        "start" => out.extend(format!("startxref\n{four}\n%%EOF\n").as_bytes()),
        "prev" => {
            out.extend(format!("startxref\n{four}\n%%EOF\n").as_bytes());
            let page = put(&mut out, 3, &PAGE.replace("10 10", "20 20"));
            let at = out.len();
            let update = [record(1, page)?, record(1, at)?].concat();
            let rest = format!(
                " /Size {} /Root 1 0 R /Index [3 1 6 1] /Prev {four}",
                if gap { 8 } else { 7 }
            );
            stream_obj(&mut out, 6, &rest, &update);
            out.extend(format!("startxref\n{at}\n%%EOF\n").as_bytes());
        }
        _ => {
            let at = out.len();
            out.extend(b"xref\n0 3\n0000000000 65535 f\r\n");
            for n in [one, two] {
                out.extend(format!("{n:010} 00000 n\r\n").as_bytes());
            }
            out.extend(format!("4 1\n{four:010} 00000 n\r\n").as_bytes());
            let size = index.split(' ').nth(2)?;
            let trailer = format!("trailer\n<< /Size {size} /Root 1 0 R /XRefStm {four} >>\n");
            out.extend(trailer.as_bytes());
            out.extend(format!("startxref\n{at}\n%%EOF\n").as_bytes());
        }
    }
    Some(out)
}

/// The label of an object body, as the script's `LABELS`: `c`, `t`, `a` (MediaBox 10), `b`
/// (20), `o` (50), `x` (a cross-reference stream); `None` for null (no entry).
fn label(obj: &Object) -> Option<&'static str> {
    if let Some(stream) = obj.as_stream() {
        let xref = stream.dict.get(b"Type").and_then(Object::as_name) == Some(b"XRef");
        return Some(if xref { "x" } else { "?" });
    }
    let dict = obj.as_dict()?;
    Some(match dict.get(b"Type").and_then(Object::as_name) {
        Some(b"Catalog") => "c",
        Some(b"Pages") => "t",
        Some(b"Page") => {
            let width = dict
                .get(b"MediaBox")
                .and_then(Object::as_array)
                .and_then(|a| a.get(2))
                .and_then(Object::as_integer);
            match width {
                Some(10) => "a",
                Some(20) => "b",
                Some(50) => "o",
                _ => "?",
            }
        }
        _ => "?",
    })
}

/// jpdf's reading: the objects 1 to 8 that resolve, labelled as the table's entry lists, the
/// page count (`x`: the walk fails), and the report.
fn jpdf(data: &[u8]) -> Result<(String, String, Recovery), SyntaxError> {
    let limits = Limits::default();
    let doc = XrefDocument::parse(data, &limits, Box::new(jpdf_syntax::NoDecoder))?;
    let mut entries = Vec::new();
    for num in 1..=8u32 {
        let obj = doc.resolve(ObjRef { num, generation: 0 })?;
        if let Some(l) = label(&obj) {
            entries.push(format!("{num}{l}"));
        }
    }
    let syntax = doc.recovery();
    let (pages, report) = match jpdf_cos::flat_page_tree(&doc, &limits) {
        Ok((pages, walked)) => {
            let kinds = syntax.tolerances().union(walked);
            (pages.to_string(), Recovery::new(syntax.rebuild(), kinds))
        }
        Err(_) => ("x".to_string(), syntax),
    };
    Ok((entries.join(" "), pages, report))
}

/// A refused row: the section is not read. A `startxref` or `/Prev` section is `BadSection`, so
/// the rebuild reads the file; an `/XRefStm` is ignored, and the table alone lists no page 3.
fn refused(section: &str, read: &(String, String, Recovery), line: &str) {
    let (entries, pages, report) = read;
    if section == "hybrid" {
        let ignored = Recovery::with_tolerances(Tolerances::NONE.with(Tolerance::XRefStmIgnored));
        assert_eq!(*report, ignored, "refused: {line}");
        assert_eq!(
            (entries.as_str(), pages.as_str()),
            ("1c 2t 4x", "x"),
            "{line}"
        );
    } else {
        assert_eq!(report.rebuild(), Some(RebuildCause::BadSection), "{line}");
    }
}

#[test]
fn a_long_stream_is_read_as_both_engines_read_it() {
    let mut lines = TABLE.lines();
    assert_eq!(
        lines.next(),
        Some("# qpdf version 12.4.2; mutool version 1.28.6; pdfinfo version 26.11.0")
    );
    assert_eq!(
        lines.next(),
        Some(
            "family\tsection\tindex\tover\tfill\tfnv\tqpdf\tqpdf_pages\tqpdf_warn\tmutool\t\
             mutool_pages\tmutool_warn\tpdfinfo_pages\tpdfinfo_warn"
        )
    );
    let inputs = inputs();
    let rows: Vec<&str> = lines.collect();
    assert_eq!(rows.len(), inputs.len());
    let long = Tolerances::NONE.with(Tolerance::XrefStreamDataLong);
    let (mut agreed, mut split, mut exact, mut exact_split, mut short) = (0, 0, 0, 0, 0);
    for (line, (family, fill, input)) in rows.iter().zip(&inputs) {
        let cols: Vec<&str> = line.split('\t').collect();
        let [
            fam,
            section,
            index,
            over,
            fill_cell,
            fnv,
            qpdf,
            qpdf_pages,
            _,
            mutool,
            mutool_pages,
            ..,
        ] = cols[..]
        else {
            panic!("row: {line}");
        };
        let key = (
            *family,
            input.section,
            input.index,
            input.over.to_string(),
            fill.as_str(),
        );
        assert_eq!(
            (fam, section, index, over.to_string(), fill_cell),
            key,
            "{line}"
        );
        let data = build(*input).expect("file");
        assert_eq!(fnv, fnv1a64(&data), "{line}");
        let read = jpdf(&data).expect("opens");
        let both = qpdf != "x" && qpdf == mutool && qpdf_pages == mutool_pages;
        match input.over.signum() {
            // The tolerance's neighbourhood: the engines agree exactly on the shapes whose
            // subsections each list an entry, and jpdf reads those as they do, with the kind.
            1 => {
                assert_eq!(both, COUNTED.contains(&input.index), "agreement: {line}");
                if both {
                    agreed += 1;
                    let want = Recovery::with_tolerances(long);
                    let want = (qpdf.to_string(), qpdf_pages.to_string(), want);
                    assert_eq!(read, want, "agreed: {line}");
                } else {
                    split += 1;
                    refused(input.section, &read, line);
                }
            }
            // The exact length is not this tolerance's: read as before, with no kind. The
            // engines split on a count of 0 and on `/Index []` there too (#1372).
            0 => {
                let (entries, pages, report) = &read;
                assert_eq!(*report, Recovery::default(), "exact: {line}");
                if both {
                    exact += 1;
                    assert_eq!(
                        (entries.as_str(), pages.as_str()),
                        (qpdf, qpdf_pages),
                        "{line}"
                    );
                } else {
                    exact_split += 1;
                    assert!(!COUNTED.contains(&input.index), "{line}");
                }
            }
            // One byte short: refused, as before. The engines split on every shape but `gap`,
            // where qpdf's reconstruction and mutool agree (R2.1 of PR #1371, #1373).
            _ => {
                short += 1;
                assert_eq!(both, input.index == "gap", "short: {line}");
                refused(input.section, &read, line);
            }
        }
    }
    // Over: 3 sections × 8 shapes × 8 lengths × 3 fills, 5 shapes agreed, and the 256-value
    // sweep (agreed). Exact: 3 × 8, 5 shapes agreed. Short: 3 × 7 (`empty` has no records to
    // cut).
    assert_eq!(rows.len(), 877);
    assert_eq!((agreed, split), (360 + 256, 216), "over");
    assert_eq!((exact, exact_split, short), (15, 9, 21));
}
