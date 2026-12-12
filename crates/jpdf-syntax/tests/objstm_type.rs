//! #1038 (P14, ADR 0025 point 2): an object stream whose `/Type` is not the name `ObjStm`,
//! against the committed engine table.
//!
//! `tests/engines/objstm_type.tsv` is the output of `tests/engines/objstm_type.py`: a
//! cross-reference stream file whose object stream (5) holds the page (3, `/MediaBox [0 0 13
//! 17]`) and the string `(in)` (6), with each `/Type` shape in place of `/Type /ObjStm` (absent,
//! null, each other object type, names one edit away, the name written with a `#` escape,
//! references to `/ObjStm`, to `null`, past `/Size`, to the object stream itself, to a compressed
//! object in it and to the catalog). For each, qpdf 12.4.2's and mutool 1.28.6's reading of
//! object 6, the page objects qpdf lists, the media box of each page mutool and pdfinfo 26.11.0
//! show, and each engine's warnings. This test builds the same files (the `fnv` column, FNV-1a
//! of the file, ties them) and checks:
//! - the table has exactly this test's rows, in order, each tied to its file;
//! - jpdf (`XrefDocument::parse`) reads each row as the table says (ADR 0025 point 4): where qpdf
//!   and mutool print object 6 alike and the three engines show the same pages (qpdf's page
//!   objects, mutool's and pdfinfo's media boxes), jpdf resolves object 6 to that value and its
//!   own page tree (`/Root`, `/Pages`, `/Kids`) reaches exactly those page objects with those
//!   boxes, with no rebuild; on any other row it refuses the file or an object on that path;
//! - jpdf notes `ObjStmType` (alone, in the raw set and in its iteration) exactly where `/Type`, as `Dict::get` reads it (P22; a
//!   reference is not followed), is not the name `ObjStm`: on every row but `/Type /ObjStm` and
//!   `/Type /Obj#53tm`;
//! - the measurement the spec states: all 22 rows are agreed, and qpdf's only warning is that
//!   the object stream "has wrong type" where `/Type`, resolved, is not `/ObjStm` (with a loop
//!   warning before it for `6 0 R`); mutool and pdfinfo print none.

use jpdf_syntax::{Limits, ObjRef, Object, Tolerance, Tolerances, XrefDocument};

const TABLE: &str = include_str!("engines/objstm_type.tsv");

/// The script's `TYPES`, in its order.
const TYPES: [&str; 22] = [
    "/Type /ObjStm",
    "-",
    "/Type null",
    "/Type /XRef",
    "/Type /objstm",
    "/Type /ObjSt",
    "/Type /ObjStmX",
    "/Type (ObjStm)",
    "/Type <4F626A53746D>",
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
    "/Type 6 0 R",
    "/Type 1 0 R",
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
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 13 17] /Resources << >> >>",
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

/// A reading: object 6's string, and each page as its object number and media box, in order.
type Reading = (Vec<u8>, Vec<(u32, Vec<f64>)>);

/// Numbers separated by spaces, as reals.
fn numbers(text: &str) -> Option<Vec<f64>> {
    text.split(' ').map(|n| n.parse().ok()).collect()
}

/// What the table says jpdf reads on a row: object 6's string (qpdf and mutool print it alike,
/// as a literal string) and the pages: the page objects qpdf lists, in order, each with its media
/// box (mutool's and pdfinfo's alike, one per page); `None` on any other row.
fn agreed(qpdf: &str, refs: &str, mutool: &str, boxes: &str, pdfinfo: &str) -> Option<Reading> {
    if qpdf != mutool {
        return None;
    }
    let six = qpdf
        .strip_prefix('(')?
        .strip_suffix(')')?
        .as_bytes()
        .to_vec();
    let refs = refs
        .split(';')
        .map(|r| r.strip_suffix(" 0 R")?.parse().ok())
        .collect::<Option<Vec<u32>>>()?;
    let media = boxes.split(';').map(numbers).collect::<Option<Vec<_>>>()?;
    let info = pdfinfo
        .split(';')
        .map(numbers)
        .collect::<Option<Vec<_>>>()?;
    (media == info && refs.len() == media.len() && media.iter().all(|m| m.len() == 4))
        .then(|| (six, refs.into_iter().zip(media).collect()))
}

/// A numeric array's values, as reals.
fn reals(array: &[Object]) -> Option<Vec<f64>> {
    array
        .iter()
        .map(|n| match n {
            Object::Integer(i) => i.to_string().parse().ok(),
            Object::Real(r) => Some(*r),
            _ => None,
        })
        .collect()
}

/// jpdf's reading of a file, in [`agreed`]'s terms, the pages found from its own page tree (the
/// trailer's `/Root`, its `/Pages`, that node's `/Kids`, each kid a `/Type /Page` dictionary with
/// a numeric media box; the files have one level), and the kinds it noted, as the raw set and as
/// its public iteration; `None` when the file doesn't open with its own cross-reference (no
/// rebuild) or an object on that path doesn't resolve to those shapes.
fn jpdf(data: &[u8]) -> Option<(Reading, Tolerances, Vec<Tolerance>)> {
    let doc = XrefDocument::parse(data, &Limits::default()).ok()?;
    let Object::String(six) = (*doc.resolve(obj(6)).ok()?).clone() else {
        return None;
    };
    let root = doc.trailer().get(b"Root")?.as_ref()?;
    let catalog = doc.resolve(root).ok()?;
    let tree = doc
        .resolve(catalog.as_dict()?.get(b"Pages")?.as_ref()?)
        .ok()?;
    let kids = tree.as_dict()?.get(b"Kids")?.as_array()?;
    let pages = kids
        .iter()
        .map(|kid| {
            let kid = kid.as_ref()?;
            let page = doc.resolve(kid).ok()?;
            let dict = page.as_dict()?;
            (dict.get(b"Type").and_then(Object::as_name) == Some(b"Page")).then_some(())?;
            Some((kid.num, reals(dict.get(b"MediaBox")?.as_array()?)?))
        })
        .collect::<Option<Vec<_>>>()?;
    let recovery = doc.recovery();
    recovery.rebuild().is_none().then_some(())?;
    let kinds = recovery.tolerances();
    Some(((six, pages), kinds, kinds.iter().collect()))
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

/// Every row: tied to its file, read by jpdf as the table says, with `ObjStmType` exactly where
/// `/Type` is not the name `ObjStm`; then the measurement the spec states.
#[test]
fn jpdf_reads_every_object_stream_type_as_the_engines_do() {
    let rows = rows();
    assert_eq!(rows.len(), TYPES.len(), "22 rows");
    let mut agreed_rows = 0;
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
        let expected = agreed(qpdf, qpdf_pages, mutool, mutool_pages, pdfinfo_pages);
        let kinds = if NAMED.contains(&type_text) {
            vec![]
        } else {
            vec![Tolerance::ObjStmType]
        };
        let set = Tolerances::of(&kinds);
        match &expected {
            Some(reading) => {
                agreed_rows += 1;
                let got = jpdf(&data);
                assert_eq!(got, Some((reading.clone(), set, kinds)), "{type_text}");
            }
            // A split row: jpdf refuses the file or one of the two objects.
            None => assert_eq!(jpdf(&data), None, "{type_text}"),
        }
        // The measurement as the spec states it.
        assert_eq!(
            expected,
            Some((b"in".to_vec(), vec![(3, vec![0.0, 0.0, 13.0, 17.0])])),
            "{type_text}: agreed, with the page and its box"
        );
        assert_eq!((mutool_warn, pdfinfo_warn), ("-", "-"), "{type_text}");
        let resolved_named = NAMED.contains(&type_text) || type_text == "/Type 7 0 R";
        // A reference to object 6, in the object stream, adds its loop warning first.
        let loop_warn = "WARNING: F (offset 319): loop detected resolving object 6 0 | ";
        let qpdf_warn = if type_text == "/Type 6 0 R" {
            qpdf_warn
                .strip_prefix(loop_warn)
                .unwrap_or("no loop warning")
        } else {
            qpdf_warn
        };
        let wrong = qpdf_warn.starts_with("WARNING: F (object 5 0, offset ")
            && qpdf_warn.ends_with("): supposed object stream 5 has wrong type")
            && !qpdf_warn.contains(" | ");
        assert_eq!(
            (qpdf_warn == "-", wrong),
            (resolved_named, !resolved_named),
            "{type_text}: {qpdf_warn}"
        );
    }
    assert_eq!(agreed_rows, 22, "every row agreed");
}
