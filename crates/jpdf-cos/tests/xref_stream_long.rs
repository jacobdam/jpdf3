//! #1025 (P14, ADR 0025 points 2 to 4): a cross-reference stream whose data is longer than the
//! records its `/Index` names, against the committed engine table.
//!
//! `tests/engines/xref_stream_long.tsv` is the output of `tests/engines/xref_stream_long.py`: for
//! each section the stream can be (`start`, `prev`, `hybrid`), each `/Index` shape, each length
//! from one byte short to 100 bytes over and each fill of the extra bytes, and for the 256
//! values of one extra byte, the in-use entries qpdf 12.4.2 and mutool 1.28.6 list (as the
//! object bodies their offsets hold), their page counts and warnings, and pdfinfo's page count.
//! This test builds the same files (the `fnv` column, FNV-1a of the file, ties them) and checks:
//! - the table has exactly this test's rows, in order, each tied to its file;
//! - a row both engines read alike (the same entries and pages) is read by jpdf
//!   (`XrefDocument::parse`, each object resolved, and `flat_page_tree`) with those entries and
//!   pages, no rebuild, and `XrefStreamDataLong` exactly when bytes are left over;
//! - every other row is refused: the section is not read (a rebuild from `BadSection`, or for
//!   an `/XRefStm` the table alone, `XRefStmIgnored`).
//!
//! The counts are pinned too, so a truncated table fails; and every row with bytes left over
//! is agreed, so the reader takes the whole set (specs/core/xref.md item 6).

use jpdf_syntax::{
    Limits, ObjRef, Object, RebuildCause, Recovery, SyntaxError, Tolerance, Tolerances,
    XrefDocument,
};

const TABLE: &str = include_str!("engines/xref_stream_long.tsv");

const SECTIONS: [&str; 3] = ["start", "prev", "hybrid"];
/// The stream's `/Size` and `/Index`: `/Index` absent, one subsection, two, and one under a
/// `/Size` of 7, so that object 5, which the `rec` fill's records name, is below `/Size`.
const INDEXES: [(&str, &str); 4] = [
    ("size", " /Size 5"),
    ("one", " /Size 5 /Index [0 5]"),
    ("two", " /Size 5 /Index [0 2 2 3]"),
    ("big", " /Size 7 /Index [0 5]"),
];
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
    let five = put(&mut out, 5, ORPHAN);
    let four = out.len();
    let mut body = record(0, 0)?;
    for at in [one, two, three, four] {
        body.extend(record(1, at)?);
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
            let rest = format!(" /Size 7 /Root 1 0 R /Index [3 1 6 1] /Prev {four}");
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
            let trailer = format!("trailer\n<< /Size 5 /Root 1 0 R /XRefStm {four} >>\n");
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

/// jpdf's reading: the objects 1 to 7 that resolve, labelled as the table's entry lists, the
/// page count (`x`: the walk fails), and the report.
fn jpdf(data: &[u8]) -> Result<(String, String, Recovery), SyntaxError> {
    let limits = Limits::default();
    let doc = XrefDocument::parse(data, &limits)?;
    let mut entries = Vec::new();
    for num in 1..=7u32 {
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
    let (mut agreed, mut refused) = (0, 0);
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
        let (entries, pages, report) = jpdf(&data).expect("opens");
        if qpdf != "x" && qpdf == mutool && qpdf_pages == mutool_pages {
            agreed += 1;
            assert_eq!(entries, qpdf, "entries: {line}");
            assert_eq!(pages, qpdf_pages, "pages: {line}");
            let kinds = if input.over > 0 {
                long
            } else {
                Tolerances::NONE
            };
            assert_eq!(report, Recovery::with_tolerances(kinds), "report: {line}");
        } else {
            refused += 1;
            assert!(
                !report.tolerances().contains(Tolerance::XrefStreamDataLong),
                "{line}"
            );
            if input.section == "hybrid" {
                let ignored = Tolerances::NONE.with(Tolerance::XRefStmIgnored);
                assert_eq!(report.rebuild(), None, "{line}");
                assert_eq!(report.tolerances(), ignored, "{line}");
                // The table alone: page 3 is listed by the stream only, so the walk fails.
                assert_eq!(
                    (entries.as_str(), pages.as_str()),
                    ("1c 2t 4x", "x"),
                    "{line}"
                );
            } else {
                assert_eq!(report.rebuild(), Some(RebuildCause::BadSection), "{line}");
            }
        }
    }
    // 3 sections × 4 `/Index` shapes × (2 lengths with one fill + 8 with three), and the
    // sweep; every refused row is one byte short.
    assert_eq!((rows.len(), agreed, refused), (568, 556, 12));
}
