//! #1038 (P14, ADR 0025 point 2): an object stream whose `/Type` is not the name `ObjStm`,
//! against the committed engine table.
//!
//! `tests/engines/objstm_type.tsv` is the output of `tests/engines/objstm_type.py`: a
//! cross-reference stream file whose object stream (5) holds the page (3) and the string `(in)`
//! (6), with each `/Type` shape in place of `/Type /ObjStm` (absent, null, each other object
//! type, names one edit away, the name written with a `#` escape, references to `/ObjStm`, to
//! `null`, past `/Size` and to the object stream itself). For each, qpdf 12.4.2's and mutool
//! 1.28.6's reading of object 6, their page counts and warnings, and pdfinfo 26.11.0's page
//! count. This test builds the same files (the `fnv` column, FNV-1a of the file, ties them) and
//! checks:
//! - the table has exactly this test's rows, in order, each tied to its file;
//! - every engine reads object 6 as `(in)` and shows the one page on every row (qpdf warns that
//!   the object stream "has wrong type" where `/Type`, resolved, is not `/ObjStm`), so every row
//!   is agreed (ADR 0025 point 3);
//! - jpdf (`XrefDocument::parse`, objects 3 and 6 resolved) reads every row as they do, with no
//!   rebuild, and notes `ObjStmType` exactly where `/Type`, as `Dict::get` reads it (P22; a
//!   reference is not followed), is not the name `ObjStm`: on every row but `/Type /ObjStm` and
//!   `/Type /Obj#53tm`.

use jpdf_syntax::{Limits, ObjRef, Object, Tolerance, Tolerances, XrefDocument};

const TABLE: &str = include_str!("engines/objstm_type.tsv");

/// The script's `TYPES`, in its order.
const TYPES: [&str; 19] = [
    "/Type /ObjStm",
    "-",
    "/Type null",
    "/Type /XRef",
    "/Type /objstm",
    "/Type /ObjSt",
    "/Type /ObjStmX",
    "/Type (ObjStm)",
    "/Type /",
    "/Type /Obj#53tm",
    "/Type 1",
    "/Type 1.5",
    "/Type true",
    "/Type [/ObjStm]",
    "/Type << /ObjStm 1 >>",
    "/Type 7 0 R",
    "/Type 8 0 R",
    "/Type 9 0 R",
    "/Type 5 0 R",
];

/// The rows whose `/Type` jpdf reads as the name `ObjStm`.
const NAMED: [&str; 2] = ["/Type /ObjStm", "/Type /Obj#53tm"];

const DIRECT: [(u8, &str); 4] = [
    (1, "<< /Type /Catalog /Pages 2 0 R >>"),
    (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
    (7, "/ObjStm"),
    (8, "null"),
];
const COMPRESSED: [(u8, &str); 2] = [
    (
        3,
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] /Resources << >> >>",
    ),
    (6, "(in)"),
];

/// FNV-1a, 64 bits, as the script's `fnv1a64`.
fn fnv1a64(data: &[u8]) -> String {
    let hash = data.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// Two bytes of an offset (every file here is under 64 KiB).
fn two(offset: usize) -> [u8; 2] {
    u16::try_from(offset).unwrap_or(u16::MAX).to_be_bytes()
}

/// The script's `build`.
fn build(type_text: &str) -> Vec<u8> {
    let mut data = b"%PDF-1.7\n".to_vec();
    let mut offs = [0usize; 9];
    for (num, body) in DIRECT {
        if let Some(o) = offs.get_mut(usize::from(num)) {
            *o = data.len();
        }
        data.extend(format!("{num} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let (mut table, mut body) = (String::new(), String::new());
    for (num, text) in COMPRESSED {
        table.push_str(&format!("{num} {} ", body.len()));
        body.push_str(text);
        body.push('\n');
    }
    let content = format!("{table}{body}");
    let objstm_at = data.len();
    let head = if type_text == "-" {
        String::new()
    } else {
        format!("{type_text} ")
    };
    data.extend(
        format!(
            "5 0 obj\n<< {head}/N {} /First {} /Length {} >>\nstream\n{content}\nendstream\nendobj\n",
            COMPRESSED.len(),
            table.len(),
            content.len()
        )
        .as_bytes(),
    );
    let xref_at = data.len();
    let mut recs = Vec::new();
    for num in 0..9u8 {
        let off = match num {
            4 => xref_at,
            5 => objstm_at,
            n => offs.get(usize::from(n)).copied().unwrap_or(0),
        };
        let index = COMPRESSED.iter().position(|(n, _)| *n == num);
        match (num, index) {
            (0, _) => recs.extend([0, 0, 0, 0xFF]),
            (_, Some(i)) => recs.extend([2, 0, 5, u8::try_from(i).unwrap_or(u8::MAX)]),
            _ => {
                let [hi, lo] = two(off);
                recs.extend([1, hi, lo, 0]);
            }
        }
    }
    data.extend(
        format!(
            "4 0 obj\n<< /Type /XRef /Size 9 /W [1 2 1] /Root 1 0 R /Length {} >>\nstream\n",
            recs.len()
        )
        .as_bytes(),
    );
    data.extend(&recs);
    data.extend(format!("\nendstream\nendobj\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    data
}

fn obj(num: u32) -> ObjRef {
    ObjRef { num, generation: 0 }
}

/// jpdf's reading of a file: object 6, whether object 3 is the page, the tolerances and whether
/// the file's own cross-reference was read (no rebuild); `None` when it doesn't open.
fn jpdf(data: &[u8]) -> Option<(Object, bool, Tolerances, bool)> {
    let doc = XrefDocument::parse(data, &Limits::default()).ok()?;
    let six = doc.resolve(obj(6)).ok()?;
    let page = doc.resolve(obj(3)).ok()?;
    let is_page = matches!(&*page, Object::Dict(d) if d.get(b"MediaBox").is_some());
    let recovery = doc.recovery();
    Some((
        (*six).clone(),
        is_page,
        recovery.tolerances(),
        recovery.rebuild().is_none(),
    ))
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
            "type\tfnv\tqpdf\tqpdf_pages\tqpdf_warn\tmutool\tmutool_pages\tmutool_warn\tpdfinfo_pages\tpdfinfo_warn"
        )
    );
    lines.map(|l| l.split('\t').collect()).collect()
}

/// Every row: tied to its file, read alike by the engines, and by jpdf as they read it, with
/// `ObjStmType` exactly where `/Type` is not the name `ObjStm`.
#[test]
fn jpdf_reads_every_object_stream_type_as_the_engines_do() {
    let rows = rows();
    assert_eq!(rows.len(), TYPES.len(), "19 rows");
    let typed = Tolerances::NONE.with(Tolerance::ObjStmType);
    for (row, type_text) in rows.iter().zip(TYPES) {
        let [
            t,
            fnv,
            qpdf,
            qpdf_pages,
            qpdf_warn,
            mutool,
            mutool_pages,
            mutool_warn,
            pdfinfo_pages,
            pdfinfo_warn,
        ] = row[..]
        else {
            panic!("{row:?}: 10 cells");
        };
        assert_eq!(t, type_text);
        let data = build(type_text);
        assert_eq!(fnv, fnv1a64(&data), "{type_text}: the script's file");
        // The engines agree: object 6 and the one page on every row.
        assert_eq!(
            (qpdf, qpdf_pages, mutool, mutool_pages, pdfinfo_pages),
            ("(in)", "1", "(in)", "1", "1"),
            "{type_text}"
        );
        assert_eq!((mutool_warn, pdfinfo_warn), ("-", "-"), "{type_text}");
        // qpdf's only message is the wrong type, where `/Type`, resolved, is not `/ObjStm`.
        let resolved_named = NAMED.contains(&type_text) || type_text == "/Type 7 0 R";
        let wrong = qpdf_warn.starts_with("WARNING: F (object 5 0, offset ")
            && qpdf_warn.ends_with("): supposed object stream 5 has wrong type")
            && !qpdf_warn.contains(" | ");
        assert_eq!(
            (qpdf_warn == "-", wrong),
            (resolved_named, !resolved_named),
            "{type_text}: {qpdf_warn}"
        );
        let kinds = if NAMED.contains(&type_text) {
            Tolerances::NONE
        } else {
            typed
        };
        assert_eq!(
            jpdf(&data),
            Some((Object::String(b"in".to_vec()), true, kinds, true)),
            "{type_text}"
        );
    }
}
