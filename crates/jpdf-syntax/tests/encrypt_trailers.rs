//! #861, ADR 0025 point 4: the trailer `/Encrypt` reading against the committed engine table.
//!
//! `tests/engines/encrypt_trailers.tsv` is the output of `tests/engines/encrypt_trailers.py`:
//! for every pair of `/Encrypt` shapes (older trailer, update trailer) of a two-revision file
//! and each shape of the update trailer's `/Root`, and for three-revision files with a middle
//! update, how qpdf, mutool and pdfinfo read it (`u`
//! unencrypted, `e` encrypted, `x` an error). This test builds the same file from the same
//! trailer texts (the `fnv` column, FNV-1a of the file, ties them) and checks the reader
//! (`XrefDocument::parse`, which "opens" means here) against the table, not its own rule:
//! - no file the reader opens is read as encrypted by any engine;
//! - every file it refuses is `Unsupported("encrypted documents")` (exit 3);
//! - two revisions, the update's `/Root` `1 0 R`: the reader opens exactly the files all three
//!   engines open unencrypted, except the refusals listed in
//!   `REFUSED_BEFORE_ENCRYPTION_IS_READ`, each with its issue;
//! - three revisions, the newest `/Root` `1 0 R`: exactly the files all three engines open
//!   unencrypted (#869 emptied the list of refusals these rows had);
//! - a duplicate `/Encrypt` or `/Root` key is read as its last entry (P22, #976): every row with
//!   one reads, in each engine and in jpdf, as the row with that entry alone, and the checks
//!   below read each duplicate shape so (`last_entry`);
//! - every row is pinned (S5.3 of PR #870), so a reader that swaps two rows' answers fails:
//!   the newest `/Root` `2 0 R` (one reference, which the engines can't open: `x x x` or, with
//!   `/Encrypt 9 0 R` as the last `/Encrypt` there, `e e e`), `99 0 R` (a missing object) or
//!   `1 1 R` (a generation object 1 doesn't have; #871) gets the answer of the same row with
//!   `1 0 R`; any other newest `/Root` that is not a reference (absent, null, another type, a
//!   last entry that is not a reference, or `0 0 R`, which names no object and which pdfinfo
//!   reads as no `/Root`, #871) gets "opened" exactly when no trailer has an `/Encrypt` value,
//!   since without a `/Root` reference a null decides nothing (the reader then keeps no
//!   `/Root`: since ADR 0039 point 3 an older trailer's is not read, so the open refuses such a
//!   file later, in jpdf-cos, with `trailer /Root is not a reference`; it keeps `0 0 R`, and
//!   the open fails there with `catalog is not a dictionary`);
//! - the set of combinations and the counts of files opened are pinned, as a second check;
//! - `XrefDocument::open` (#720) reads each row as `parse` does: plain exactly when `parse`
//!   opens it; otherwise the answer the newest trailer's `/Encrypt` shape gives (an encrypted
//!   document, or a refusal), with the count of each pinned.

use std::collections::{BTreeMap, BTreeSet};

use jpdf_syntax::{
    Dict, Limits, ObjRef, Object, Opened, Recovery, SyntaxError, Tolerance, Tolerances,
    XrefDocument,
};

const TABLE: &str = include_str!("engines/encrypt_trailers.tsv");

/// The `/Encrypt` text of each shape name, as in the script's `SHAPES`.
fn shape(name: &str) -> Option<&'static str> {
    Some(match name {
        "absent" => "",
        "null" => "/Encrypt null",
        "ref" => "/Encrypt 9 0 R",
        "missing-ref" => "/Encrypt 99 0 R",
        "bool" => "/Encrypt true",
        "int" => "/Encrypt 5",
        "real" => "/Encrypt 1.5",
        "string" => "/Encrypt (x)",
        "name" => "/Encrypt /N",
        "array" => "/Encrypt []",
        "dict" => "/Encrypt << >>",
        "null-null" => "/Encrypt null /Encrypt null",
        "ref-null" => "/Encrypt 9 0 R /Encrypt null",
        "null-ref" => "/Encrypt null /Encrypt 9 0 R",
        _ => return None,
    })
}

/// Files the three engines open unencrypted that the reader still refuses, until encryption is
/// read (M1, PLAN §8): `<update shape>:<older shapes, comma-separated>`, over the one-entry
/// shapes (`last_entry`). An update without `/Encrypt` over an older one is not among them since
/// the owner's ruling on #869, option 1, nor, since #976, a duplicate `/Encrypt` key (P22: read
/// as its last entry, as the engines read it).
/// - An indirect `/Encrypt` is not resolved, so a reference to a missing object counts as
///   present (specs/cli/jpdf-cli.md, A null value is no entry).
const REFUSED_BEFORE_ENCRYPTION_IS_READ: &str = "\
    missing-ref:absent,null,ref,missing-ref,bool,int,real,string,name,array,dict";

/// The one-entry shape a duplicate key's shape reads as (P22, #976): its last entry, so
/// `null-null` and `ref-null` (an `/Encrypt` or a `/Root` whose last entry is null) read as
/// `null`, and `null-ref` as `ref`. Every other shape is its own.
fn last_entry(name: &str) -> &str {
    match name {
        "null-null" | "ref-null" => "null",
        "null-ref" => "ref",
        other => other,
    }
}

/// A row: the older, middle (`none` in two revisions) and newest `/Encrypt` shapes, and the
/// newest `/Root` shape.
type Row<'a> = (&'a str, &'a str, &'a str, &'a str);

/// The row whose shapes are `row`'s, each read as its last entry.
fn one_entry(row: Row<'_>) -> Row<'_> {
    (
        last_entry(row.0),
        last_entry(row.1),
        last_entry(row.2),
        last_entry(row.3),
    )
}

/// An error without its offset, which moves with the length of the duplicate's text.
fn error(e: &SyntaxError) -> String {
    match e {
        SyntaxError::Malformed { what, .. } => format!("Malformed({what})"),
        other => format!("{other:?}"),
    }
}

/// A report without `RepeatedKey` (#1120), which says that a key repeats, not which entry was
/// read: a repeat and its last entry alone differ only by it (`jpdf_reports_each_repeat_it_reads`
/// in jpdf-cos pins it on the trailer `/Encrypt` rows).
fn read_as(recovery: Recovery) -> Recovery {
    let kinds: Vec<Tolerance> = recovery
        .tolerances()
        .iter()
        .filter(|k| *k != Tolerance::RepeatedKey)
        .collect();
    Recovery::new(recovery.rebuild(), Tolerances::of(&kinds))
}

/// jpdf's whole reading of a file: `parse`'s answer and tolerance kinds but `RepeatedKey`, and
/// `open`'s answer (an error without its offset).
fn whole_reading(data: &[u8]) -> String {
    let limits = Limits::default();
    let parsed = match XrefDocument::parse(data, &limits, Box::new(jpdf_syntax::NoDecoder)) {
        Ok(doc) => format!("parsed {:?}", read_as(doc.recovery())),
        Err(e) => error(&e),
    };
    let opened = match XrefDocument::open(data, &limits, Box::new(jpdf_syntax::NoDecoder)) {
        Ok(Opened::Plain(doc)) => format!("plain {:?}", read_as(doc.recovery())),
        Ok(Opened::Encrypted(doc)) => format!(
            "encrypted {:?} {:?} {:?}",
            doc.encryption_ref(),
            doc.encryption(),
            doc.first_id()
        ),
        Err(e) => error(&e),
    };
    format!("{parsed} / {opened}")
}

fn refused_before_encryption_is_read(old: &str, new: &str) -> bool {
    REFUSED_BEFORE_ENCRYPTION_IS_READ
        .split_whitespace()
        .filter_map(|row| row.split_once(':'))
        .any(|(n, olds)| n == new && olds.split(',').any(|o| o == old))
}

/// The shape names of the script's `SHAPES` and `ROOTS`, in its order.
const SHAPES: &str = "absent null ref missing-ref bool int real string name array dict null-null \
                      ref-null null-ref";
const ROOTS: &str =
    "ref absent null string ref-null null-ref ref2 dict bool int real name array zero missing gen";

/// The update trailer's `/Root` of each shape name, as in the script's `ROOTS`.
fn root(name: &str) -> Option<&'static str> {
    Some(match name {
        "ref" => "/Root 1 0 R",
        "absent" => "",
        "null" => "/Root null",
        "string" => "/Root (x)",
        "ref-null" => "/Root 1 0 R /Root null",
        "null-ref" => "/Root null /Root 1 0 R",
        "ref2" => "/Root 2 0 R",
        "dict" => "/Root << /Type /Catalog /Pages 2 0 R >>",
        "bool" => "/Root true",
        "int" => "/Root 1",
        "real" => "/Root 1.5",
        "name" => "/Root /Catalog",
        "array" => "/Root [1 0 R]",
        "zero" => "/Root 0 0 R",
        "missing" => "/Root 99 0 R",
        "gen" => "/Root 1 1 R",
        _ => return None,
    })
}

/// FNV-1a, 64 bits, as the script's `fnv1a64`.
fn fnv1a64(data: &[u8]) -> String {
    let hash = data.iter().fold(0xcbf2_9ce4_8422_2325_u64, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    });
    format!("{hash:016x}")
}

/// The file of the script's `build`: the base revision with trailer `old`, an update per entry
/// of `mids` (each with its own `/Root 1 0 R`), then the newest update with `new` and `root`.
fn build(old: &str, mids: &[&str], new: &str, root: &str) -> Vec<u8> {
    let mut data = b"%PDF-1.7\n".to_vec();
    let dict9 = format!(
        "<< /Filter /Standard /V 1 /R 2 /Length 40 /P -4 /O <{}> /U <{}> >>",
        "11".repeat(32),
        "22".repeat(32)
    );
    let objs = [
        (1, "<< /Type /Catalog /Pages 2 0 R >>".to_string()),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_string()),
        (
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 10 10] >>".to_string(),
        ),
        (9, dict9),
    ];
    let mut offs = Vec::new();
    for (n, body) in &objs {
        offs.push(data.len());
        data.extend(format!("{n} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let mut prev = data.len();
    data.extend(b"xref\n0 4\n0000000000 65535 f\r\n");
    for off in offs.iter().take(3) {
        data.extend(format!("{off:010} 00000 n\r\n").as_bytes());
    }
    let off9 = offs.get(3).copied().unwrap_or_default();
    data.extend(format!("9 1\n{off9:010} 00000 n\r\n").as_bytes());
    let id = "/ID [<00112233445566778899aabbccddeeff> <00112233445566778899aabbccddeeff>]";
    data.extend(format!("trailer\n<< /Size 10 /Root 1 0 R {id} {old} >>\n").as_bytes());
    data.extend(format!("startxref\n{prev}\n%%EOF\n").as_bytes());
    let updates = mids
        .iter()
        .map(|m| (*m, "/Root 1 0 R"))
        .chain([(new, root)]);
    for (width, (enc, rt)) in (20..).zip(updates) {
        let page = data.len();
        data.extend(
            format!(
                "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} 20] >>\nendobj\n"
            )
            .as_bytes(),
        );
        let at = data.len();
        data.extend(format!("xref\n3 1\n{page:010} 00000 n\r\n").as_bytes());
        data.extend(format!("trailer\n<< /Size 10 {rt} {id} {enc} /Prev {prev} >>\n").as_bytes());
        data.extend(format!("startxref\n{at}\n%%EOF\n").as_bytes());
        prev = at;
    }
    data
}

/// #720: `open` reads a row as `parse` does: plain exactly when `parse` opens it. Where `parse`
/// refuses it, the newest trailer's `/Encrypt` shape `new` decides the answer row by row (S1.7
/// of PR #947): `ref` is object 9 and `dict` the direct `<< >>`, each with the row's `/ID`;
/// another value is not a dictionary; and with no value there (`absent` or a `null`, which
/// decide nothing without a `/Root` reference there, #869) the older trailer's is refused. The
/// shapes are one-entry shapes (`last_entry`).
fn open_agrees_with_parse(
    data: &[u8],
    parsed: &Result<(), SyntaxError>,
    new: &str,
    at: &str,
) -> Result<&'static str, String> {
    let opened = XrefDocument::open(data, &Limits::default(), Box::new(jpdf_syntax::NoDecoder));
    let got = match (&opened, parsed) {
        (Ok(Opened::Plain(_)), Ok(())) => return Ok("plain"),
        (_, Ok(())) => return Err(format!("{at}: open {opened:?}, parse opens it")),
        (Ok(Opened::Plain(_)), Err(_)) => {
            return Err(format!("{at}: open plain, parse {parsed:?}"));
        }
        (Ok(Opened::Encrypted(doc)), Err(_)) => {
            let hex: String = doc.first_id().iter().map(|b| format!("{b:02x}")).collect();
            assert_eq!(hex, "00112233445566778899aabbccddeeff", "{at}");
            match doc.encryption_ref() {
                Some(r) => {
                    let nine = ObjRef {
                        num: 9,
                        generation: 0,
                    };
                    assert_eq!(r, nine, "{at}");
                    assert!(doc.encryption().get(b"Filter").is_some(), "{at}");
                    "object 9"
                }
                None => {
                    assert_eq!(doc.encryption(), &Dict::default(), "{at}");
                    "direct"
                }
            }
        }
        (Err(SyntaxError::Malformed { what, .. }), Err(_)) => {
            assert_eq!(*what, "/Encrypt is not a dictionary", "{at}");
            "not a dictionary"
        }
        (Err(SyntaxError::Unsupported("/Encrypt only in an older trailer")), Err(_)) => "older",
        (Err(e), Err(_)) => return Err(format!("{at}: open {e:?}")),
    };
    let want = match new {
        "ref" => "object 9",
        "dict" => "direct",
        "absent" | "null" => "older",
        _ => "not a dictionary",
    };
    if got == want {
        Ok(got)
    } else {
        Err(format!(
            "{at}: open {got}, the newest trailer's /Encrypt gives {want}"
        ))
    }
}

/// An opened row (S1.2 of PR #1043) reads page 3 from the newest update, whose `/MediaBox`
/// width is 20 plus the number of middle updates (`build`), and reports the newest trailer's
/// reading exactly when an older trailer has an `/Encrypt` value it left unread:
/// `EncryptAbsentOverOlder` for no key there, `EncryptNullOverOlder` for a lone null.
fn opened_reads_the_newest_revision(
    doc: &XrefDocument,
    (old, mid, new): (&str, &str, &str),
    at: &str,
) {
    let width = if mid == "none" { 20 } else { 21 };
    let page = doc.resolve(ObjRef {
        num: 3,
        generation: 0,
    });
    let got = page
        .as_ref()
        .ok()
        .and_then(|o| o.as_dict())
        .and_then(|d| d.get(b"MediaBox"));
    let want = Object::Array([0, 0, width, 20].into_iter().map(Object::Integer).collect());
    assert_eq!(got, Some(&want), "{at}");
    let value = |s: &str| !matches!(s, "none" | "absent" | "null");
    let ignored = value(old) || value(mid);
    let kinds = doc.recovery().tolerances();
    assert_eq!(
        kinds.contains(Tolerance::EncryptAbsentOverOlder),
        ignored && new == "absent",
        "{at}"
    );
    assert_eq!(
        kinds.contains(Tolerance::EncryptNullOverOlder),
        ignored && new == "null",
        "{at}"
    );
}

#[test]
fn trailer_encrypt_reading_matches_the_engine_table() {
    let encrypted = Err(SyntaxError::Unsupported("encrypted documents"));
    let mut keys = BTreeSet::new();
    // The reader's answer (opened or not) for every row, for the per-row checks after the loop.
    let mut answers = BTreeMap::new();
    // Each row's engine readings and jpdf's whole reading, for the duplicate check.
    let (mut engines_of, mut wholes) = (BTreeMap::new(), BTreeMap::new());
    let mut open_kinds: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut opened, mut opened_without_root, mut opened_three) = (0, 0, 0);
    for line in TABLE.lines().filter(|l| !l.starts_with('#')).skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        let [old, mid, new, root_name, fnv, qpdf, mutool, pdfinfo] = cols[..] else {
            panic!("bad row: {line}");
        };
        let (Some(old_text), Some(new_text), Some(root_text)) =
            (shape(old), shape(new), root(root_name))
        else {
            panic!("unknown shape: {line}");
        };
        let mids: Vec<&str> = match mid {
            "none" => Vec::new(),
            m => vec![shape(m).unwrap_or_else(|| panic!("unknown shape: {line}"))],
        };
        let data = build(old_text, &mids, new_text, root_text);
        let at = format!("{old} | {mid} | {new} | /Root {root_name}");
        assert_eq!(fnv1a64(&data), fnv, "{at}: not the script's file");
        let row = (old, mid, new, root_name);
        assert!(keys.insert(row), "{at}: twice");
        let engines = [qpdf, mutool, pdfinfo];
        engines_of.insert(row, engines);
        wholes.insert(row, whole_reading(&data));
        let got = XrefDocument::parse(&data, &Limits::default(), Box::new(jpdf_syntax::NoDecoder))
            .map(|_| ());
        answers.insert(row, got.is_ok());
        // The model reads each duplicate as its last entry; `duplicates_read_as_their_last_entry`
        // below checks that against the engines and jpdf row by row.
        let (old, mid, new, root_name) = one_entry(row);
        *open_kinds
            .entry(open_agrees_with_parse(&data, &got, new, &at).unwrap_or_else(|e| panic!("{e}")))
            .or_insert(0) += 1;
        if let Ok(doc) =
            XrefDocument::parse(&data, &Limits::default(), Box::new(jpdf_syntax::NoDecoder))
        {
            opened_reads_the_newest_revision(&doc, (old, mid, new), &at);
        }
        // And the document `open` returns (S2.2 of PR #1043).
        if let Ok(Opened::Plain(doc)) =
            XrefDocument::open(&data, &Limits::default(), Box::new(jpdf_syntax::NoDecoder))
        {
            opened_reads_the_newest_revision(&doc, (old, mid, new), &at);
        }
        if got.is_ok() {
            assert!(
                !engines.contains(&"e"),
                "{at}: an engine reads it as encrypted"
            );
        } else {
            assert_eq!(got, encrypted, "{at}");
        }
        if mid != "none" {
            // Three revisions (S2.2, S4.2): with the newest /Root `1 0 R`, the reader opens
            // exactly the files all three engines open unencrypted.
            if got.is_ok() {
                opened_three += 1;
            }
            if root_name == "ref" {
                assert_eq!(got.is_ok(), engines == ["u", "u", "u"], "{at}");
            }
        } else if root_name == "ref" {
            if engines == ["u", "u", "u"] && !refused_before_encryption_is_read(old, new) {
                assert_eq!(got, Ok(()), "{at}");
                opened += 1;
            } else {
                assert_eq!(got, encrypted, "{at}");
            }
        } else if got.is_ok() {
            opened_without_root += 1;
        }
    }
    // Every row whose newest /Root is not a reference to the catalog (S5.3): `2 0 R`, `99 0 R`
    // (a missing object) and `1 1 R` (a generation object 1 doesn't have) answer as the same
    // row with `1 0 R`, which the checks above pin to the engines; any other /Root, `0 0 R`
    // included (object 0 is no object, #871), opens exactly when no trailer has an /Encrypt
    // value (no key, or a null last entry).
    for (&(old, mid, new, root_name), &opened_row) in &answers {
        let at = format!("{old} | {mid} | {new} | /Root {root_name}");
        let want = match last_entry(root_name) {
            "ref" => continue,
            "ref2" | "missing" | "gen" => answers.get(&(old, mid, new, "ref")).copied(),
            _ => Some(
                [old, mid, new]
                    .iter()
                    .all(|s| matches!(last_entry(s), "none" | "absent" | "null")),
            ),
        };
        assert_eq!(Some(opened_row), want, "{at}");
    }
    duplicates_read_as_their_last_entry(&engines_of, &wholes);
    // Every combination, once: 14 x 14 shapes x 16 /Root shapes in two revisions, and
    // 3 x 3 x 3 x 16 in three.
    let mut expected = BTreeSet::new();
    let shapes: Vec<&str> = SHAPES.split_whitespace().collect();
    for root in ROOTS.split_whitespace() {
        for old in &shapes {
            for new in &shapes {
                expected.insert((*old, "none", *new, root));
            }
        }
        for old in shapes.iter().take(3) {
            for mid in shapes.iter().take(3) {
                for new in shapes.iter().take(3) {
                    expected.insert((*old, *mid, *new, root));
                }
            }
        }
    }
    assert_eq!(keys, expected);
    // How `open` reads the rows (#720), each also checked row by row above, pinned as a second
    // check: the shapes `ref` and `dict` in the newest trailer are documents, its other values
    // (`missing-ref` included, whose object is null) are not dictionaries, and a value only in
    // an older trailer is refused.
    let kinds: Vec<(&str, usize)> = open_kinds.into_iter().collect();
    assert_eq!(
        kinds,
        [
            ("direct", 224),
            ("not a dictionary", 1568),
            ("object 9", 592),
            ("older", 550),
            ("plain", 634)
        ]
    );
    assert_eq!(keys.len(), 14 * 14 * 16 + 3 * 3 * 3 * 16);
    // Opened (#976: a duplicate reads as its last entry, `last_entry`), with "no value" an
    // /Encrypt shape that is absent or whose last entry is null (4 shapes: `absent`, `null`,
    // `null-null`, `ref-null`). Two revisions, the update's /Root `1 0 R` or `null 1 0 R`
    // (2 shapes): an update with no value over each older shape (4 x 14 per /Root shape). With
    // each of `2 0 R`, `99 0 R` and `1 1 R`, the same 56. With each of the 11 other /Root shapes
    // (`0 0 R` among them), an update with no value over an older trailer with no value (4 x 4).
    // Three revisions, the newest /Root one of the 2 shapes: a newest `absent` or `null` over any
    // 9 older pairs (18 per /Root shape); with each of the 3 unresolved references, the same 18;
    // with the 11 others, a newest `absent` or `null` over older and middle ones `absent` or
    // `null` (2 newest shapes times 4 pairs).
    assert_eq!(
        (opened, opened_without_root, opened_three),
        (2 * 56, 3 * 56 + 11 * 16, 2 * 18 + 3 * 18 + 11 * 2 * 4)
    );
    // Each listed refusal is a file the engines open: a listed row that isn't would be a
    // refusal the list hides nothing for.
    for line in TABLE.lines().filter(|l| !l.starts_with('#')).skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if let [old, "none", new, "ref", _, q, m, p] = cols[..]
            && refused_before_encryption_is_read(last_entry(old), last_entry(new))
        {
            assert_eq!([q, m, p], ["u", "u", "u"], "{old} | {new}");
        }
    }
}

/// P22 (#976): every row with a duplicate `/Encrypt` or `/Root` key reads as the row holding its
/// last entry alone (`one_entry`), in each engine and in jpdf (`parse`'s answer and kinds, and
/// `open`'s answer): in two revisions, every row with one of the 3 duplicate `/Encrypt` shapes
/// in either trailer or one of the 2 duplicate `/Root` shapes in the newest (all but the
/// 11 x 11 x 14 rows without); in three, the rows with a duplicate `/Root` (3 x 3 x 3 x 2).
fn duplicates_read_as_their_last_entry(
    engines_of: &BTreeMap<Row<'_>, [&str; 3]>,
    wholes: &BTreeMap<Row<'_>, String>,
) {
    let mut rows: usize = 0;
    for (&row, engines) in engines_of {
        let single = one_entry(row);
        if single == row {
            continue;
        }
        assert_eq!(engines_of.get(&single), Some(engines), "engines: {row:?}");
        assert_eq!(wholes.get(&single), wholes.get(&row), "jpdf: {row:?}");
        rows = rows.saturating_add(1);
    }
    assert_eq!(rows, 14 * 14 * 16 - 11 * 11 * 14 + 3 * 3 * 3 * 2);
}
