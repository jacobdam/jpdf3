//! #861, ADR 0025 point 4: the trailer `/Encrypt` reading against the committed engine table.
//!
//! `tests/engines/encrypt_trailers.tsv` is the output of `tests/engines/encrypt_trailers.py`:
//! for every pair of `/Encrypt` shapes (older trailer, update trailer) of a two-revision file
//! and each shape of the update trailer's `/Root`, how qpdf, mutool and pdfinfo read it (`u`
//! unencrypted, `e` encrypted, `x` an error). This test builds the same file from the same
//! trailer texts (the `len` column ties them) and checks the reader against the table, not
//! against its own rule:
//! - no file the reader opens is read as encrypted by any engine;
//! - with the update's `/Root` a reference: every file the reader opens, all three engines
//!   open unencrypted, and every such file the reader opens, except the refusals listed in
//!   `REFUSED_BEFORE_ENCRYPTION_IS_READ`, each with its issue; every other file is
//!   `Unsupported("encrypted documents")` (exit 3);
//! - without it (absent, null, not a reference) the engines split on nearly every file
//!   (qpdf and mutool find no `/Root`): the reader opens only the files whose older trailer
//!   it takes `/Root` from (#78) and in which no trailer has a non-null `/Encrypt`.

use jpdf_syntax::{Limits, SyntaxError, XrefDocument};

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
/// read (M1, PLAN §8): `<update shape>:<older shapes, comma-separated>`.
/// - An update without `/Encrypt` over an older one (#869, an owner question).
/// - An indirect `/Encrypt` is not resolved, so a reference to a missing object counts as
///   present (specs/cli/jpdf-cli.md, A null value is no entry).
/// - A duplicate `/Encrypt` key: the first entry wins (#739); the engines keep the last.
const REFUSED_BEFORE_ENCRYPTION_IS_READ: &str = "\
    absent:ref,missing-ref,bool,int,real,string,name,array,dict,null-null,ref-null,null-ref \
    missing-ref:absent,null,ref,missing-ref,bool,int,real,string,name,array,dict,null-null,ref-null,null-ref \
    null-null:absent,null,ref,missing-ref,bool,int,real,string,name,array,dict,null-null,ref-null,null-ref \
    ref-null:absent,null,ref,missing-ref,bool,int,real,string,name,array,dict,null-null,ref-null,null-ref";

fn refused_before_encryption_is_read(old: &str, new: &str) -> bool {
    REFUSED_BEFORE_ENCRYPTION_IS_READ
        .split_whitespace()
        .filter_map(|row| row.split_once(':'))
        .any(|(n, olds)| n == new && olds.split(',').any(|o| o == old))
}

/// The update trailer's `/Root` of each shape name, as in the script's `ROOTS`.
fn root(name: &str) -> Option<&'static str> {
    Some(match name {
        "ref" => "/Root 1 0 R",
        "absent" => "",
        "null" => "/Root null",
        "string" => "/Root (x)",
        _ => return None,
    })
}

/// The two-revision file of the script's `build`.
fn build(old: &str, new: &str, root: &str) -> Vec<u8> {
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
    let first = data.len();
    data.extend(b"xref\n0 4\n0000000000 65535 f\r\n");
    for off in offs.iter().take(3) {
        data.extend(format!("{off:010} 00000 n\r\n").as_bytes());
    }
    let off9 = offs.get(3).copied().unwrap_or_default();
    data.extend(format!("9 1\n{off9:010} 00000 n\r\n").as_bytes());
    let id = "/ID [<00112233445566778899aabbccddeeff> <00112233445566778899aabbccddeeff>]";
    data.extend(format!("trailer\n<< /Size 10 /Root 1 0 R {id} {old} >>\n").as_bytes());
    data.extend(format!("startxref\n{first}\n%%EOF\n").as_bytes());
    let page = data.len();
    data.extend(b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 20 20] >>\nendobj\n");
    let second = data.len();
    data.extend(format!("xref\n3 1\n{page:010} 00000 n\r\n").as_bytes());
    data.extend(format!("trailer\n<< /Size 10 {root} {id} {new} /Prev {first} >>\n").as_bytes());
    data.extend(format!("startxref\n{second}\n%%EOF\n").as_bytes());
    data
}

#[test]
fn trailer_encrypt_reading_matches_the_engine_table() {
    let encrypted = Err(SyntaxError::Unsupported("encrypted documents"));
    let (mut rows, mut opened, mut opened_without_root) = (0, 0, 0);
    for line in TABLE.lines().filter(|l| !l.starts_with('#')).skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        let [old, new, root_name, len, qpdf, mutool, pdfinfo] = cols[..] else {
            panic!("bad row: {line}");
        };
        let (Some(old_text), Some(new_text), Some(root_text)) =
            (shape(old), shape(new), root(root_name))
        else {
            panic!("unknown shape: {line}");
        };
        let data = build(old_text, new_text, root_text);
        let at = format!("{old} | {new} | /Root {root_name}");
        assert_eq!(data.len().to_string(), len, "{at}: not the script's file");
        let engines = [qpdf, mutool, pdfinfo];
        let got = XrefDocument::parse(&data, &Limits::default()).map(|_| ());
        if got.is_ok() {
            assert!(
                !engines.contains(&"e"),
                "{at}: an engine reads it as encrypted"
            );
        }
        if root_name == "ref" {
            if engines == ["u", "u", "u"] && !refused_before_encryption_is_read(old, new) {
                assert_eq!(got, Ok(()), "{at}");
                opened += 1;
            } else {
                assert_eq!(got, encrypted, "{at}");
            }
        } else if got.is_ok() {
            opened_without_root += 1;
            // Only the older trailer's /Root is used, and no trailer has a non-null /Encrypt.
            assert!(
                matches!(old, "absent" | "null") && matches!(new, "absent" | "null"),
                "{at}"
            );
        } else {
            assert_eq!(got, encrypted, "{at}");
        }
        rows += 1;
    }
    // Every combination of the 14 shapes and the 4 /Root shapes. The files the reader opens
    // with the update's /Root a reference: an update's lone null over each older shape, and an
    // update without /Encrypt over an older trailer without it or with a lone null. Without it:
    // those last two and the update's lone null over the same two, for each of the 3 shapes.
    assert_eq!((rows, opened, opened_without_root), (14 * 14 * 4, 16, 12));
    // Each listed refusal is a file the engines open: a listed row that isn't would be a
    // refusal the list hides nothing for.
    for line in TABLE.lines().filter(|l| !l.starts_with('#')).skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if let [old, new, "ref", _, q, m, p] = cols[..]
            && refused_before_encryption_is_read(old, new)
        {
            assert_eq!([q, m, p], ["u", "u", "u"], "{old} | {new}");
        }
    }
}
