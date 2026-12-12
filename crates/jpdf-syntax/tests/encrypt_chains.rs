//! #869 (S1.1, S2.1 and S3.2 of PR #1043): the newest trailer's `/Encrypt` decision over the
//! chains `tests/engines/encrypt_chains.py` builds (cross-reference streams and tables in both
//! orders, a nine-section chain, middle values), against its committed output
//! `tests/engines/encrypt_chains.tsv` (the `fnv` column ties each file to the script's). For
//! each row, `parse` and `open` open the file exactly when qpdf, mutool and pdfinfo all read it
//! unencrypted (`u u u`); then both documents report `EncryptAbsentOverOlder` (every such row
//! but `middle-ref-null` has an older `/Encrypt` value; its one `/Encrypt` key is read as its
//! last entry, a null, so it has none: P22, #976) and show page 3 at the width every engine
//! shows. Every other
//! row is refused: `parse` as an encrypted document, `open` with an exact error, the trailer
//! reading's for the two `-noroot` rows (`/Encrypt only in an older trailer`) and
//! `EncryptedDocument::new`'s for `newest-value` (`encrypted document without a first /ID
//! string`).

use jpdf_syntax::{Limits, ObjRef, Object, Opened, SyntaxError, Tolerance, XrefDocument};

const TABLE: &str = include_str!("engines/encrypt_chains.tsv");

/// The script's `CASES`: one `(kind, trailer entries)` per section, oldest first.
fn case(name: &str) -> Option<Vec<(char, &'static str)>> {
    let (e, r) = ("/Root 1 0 R /Encrypt 9 0 R", "/Root 1 0 R");
    let three = |mid: &'static str| vec![('t', r), ('t', mid), ('t', r)];
    Some(match name {
        "table-stream" => vec![('t', e), ('s', r)],
        "table-stream-noroot" => vec![('t', e), ('s', "")],
        "stream-table" => vec![('s', e), ('t', r)],
        "stream-table-noroot" => vec![('s', e), ('t', "")],
        "table-stream-table" => vec![('t', r), ('s', e), ('t', r)],
        "nine-tables" => [('t', e)].into_iter().chain([('t', r); 8]).collect(),
        "middle-string" => three("/Root 1 0 R /Encrypt (x)"),
        "middle-int" => three("/Root 1 0 R /Encrypt 5"),
        "middle-dict" => three("/Root 1 0 R /Encrypt << >>"),
        "middle-ref-null" => three("/Root 1 0 R /Encrypt 9 0 R /Encrypt null"),
        "newest-value" => vec![('t', r), ('s', e)],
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

fn obj(data: &mut Vec<u8>, n: usize, body: &[u8]) -> usize {
    let at = data.len();
    data.extend(format!("{n} 0 obj\n").as_bytes());
    data.extend(body);
    data.extend(b"\nendobj\n");
    at
}

fn page(width: usize) -> Vec<u8> {
    format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} 10] >>").into_bytes()
}

fn rec(out: &mut Vec<u8>, kind: u8, off: usize, generation: u8) {
    out.push(kind);
    let off = u32::try_from(off).unwrap_or(u32::MAX);
    out.extend(off.to_be_bytes());
    out.push(generation);
}

/// The script's `build`.
fn build(sections: &[(char, &str)]) -> Vec<u8> {
    let mut data = b"%PDF-1.7\n".to_vec();
    let dict9 = format!(
        "<< /Filter /Standard /V 1 /R 2 /Length 40 /P -4 /O <{}> /U <{}> >>",
        "11".repeat(32),
        "22".repeat(32)
    );
    let mut prev: Option<usize> = None;
    for (i, (kind, entries)) in sections.iter().enumerate() {
        let offs = if i == 0 {
            vec![
                obj(&mut data, 1, b"<< /Type /Catalog /Pages 2 0 R >>"),
                obj(&mut data, 2, b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>"),
                obj(&mut data, 3, &page(10)),
                obj(&mut data, 9, dict9.as_bytes()),
            ]
        } else {
            vec![obj(&mut data, 3, &page(i.saturating_add(10)))]
        };
        let tail = prev.map(|p| format!(" /Prev {p}")).unwrap_or_default();
        let at = data.len();
        if *kind == 't' {
            if i == 0 {
                data.extend(b"xref\n0 4\n0000000000 65535 f\r\n");
                for o in offs.iter().take(3) {
                    data.extend(format!("{o:010} 00000 n\r\n").as_bytes());
                }
                let o9 = offs.get(3).copied().unwrap_or_default();
                data.extend(format!("9 1\n{o9:010} 00000 n\r\n").as_bytes());
            } else {
                let o = offs.first().copied().unwrap_or_default();
                data.extend(format!("xref\n3 1\n{o:010} 00000 n\r\n").as_bytes());
            }
            data.extend(format!("trailer\n<< /Size 20 {entries}{tail} >>\n").as_bytes());
        } else {
            let n = i.saturating_add(10);
            let mut recs = Vec::new();
            let index = if i == 0 {
                rec(&mut recs, 0, 0, 255);
                for o in &offs {
                    rec(&mut recs, 1, *o, 0);
                }
                rec(&mut recs, 1, at, 0);
                "0 4 9 2".to_string()
            } else {
                rec(&mut recs, 1, offs.first().copied().unwrap_or_default(), 0);
                rec(&mut recs, 1, at, 0);
                format!("3 1 {n} 1")
            };
            let head = format!(
                "<< /Type /XRef /Size 20 /W [1 4 1] /Index [{index}] /Length {} {entries}{tail} >>",
                recs.len()
            );
            data.extend(format!("{n} 0 obj\n{head}\nstream\n").as_bytes());
            data.extend(&recs);
            data.extend(b"\nendstream\nendobj\n");
        }
        data.extend(format!("startxref\n{at}\n%%EOF\n").as_bytes());
        prev = Some(at);
    }
    data
}

/// Page 3's `/MediaBox` width and the two `/Encrypt` kinds of a document.
fn reading(doc: &XrefDocument) -> (Option<i64>, bool, bool) {
    let page = doc.resolve(ObjRef {
        num: 3,
        generation: 0,
    });
    let width = page
        .ok()
        .and_then(|p| match p.as_dict().and_then(|d| d.get(b"MediaBox")) {
            Some(Object::Array(a)) => a.get(2).and_then(Object::as_integer),
            _ => None,
        });
    let kinds = doc.recovery().tolerances();
    (
        width,
        kinds.contains(Tolerance::EncryptAbsentOverOlder),
        kinds.contains(Tolerance::EncryptNullOverOlder),
    )
}

#[test]
fn chain_encrypt_reading_matches_the_engine_table() {
    let mut names = Vec::new();
    for line in TABLE.lines().filter(|l| !l.starts_with('#')).skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        let [name, fnv, q, m, p, qw, mw, pw] = cols[..] else {
            panic!("bad row: {line}");
        };
        let sections = case(name).unwrap_or_else(|| panic!("unknown case: {line}"));
        let data = build(&sections);
        assert_eq!(fnv1a64(&data), fnv, "{name}: not the script's file");
        names.push(name);
        let parsed = XrefDocument::parse(&data, &Limits::default());
        let opened = XrefDocument::open(&data, &Limits::default());
        if [q, m, p] == ["u", "u", "u"] {
            let want: Option<i64> = qw.parse().ok();
            assert!(
                want.is_some() && qw == mw && mw == pw,
                "{name}: engines disagree"
            );
            // `middle-ref-null`'s one `/Encrypt` key, in the middle trailer, has a null last
            // entry: no value there (P22, #976), so nothing older is left unread.
            let absent_over_older = name != "middle-ref-null";
            let doc = parsed.unwrap_or_else(|e| panic!("{name}: {e:?}"));
            assert_eq!(
                reading(&doc),
                (want, absent_over_older, false),
                "{name}: parse"
            );
            let Ok(Opened::Plain(doc)) = opened else {
                panic!("{name}: open {opened:?}");
            };
            assert_eq!(
                reading(&doc),
                (want, absent_over_older, false),
                "{name}: open"
            );
        } else {
            assert_eq!(
                parsed.map(|_| ()),
                Err(SyntaxError::Unsupported("encrypted documents")),
                "{name}"
            );
            // The exact refusal (S4.1 of PR #1043): without the newest `/Root` the older value
            // is never selected; a newest value is selected, and these files have no `/ID`.
            let want = if name.ends_with("-noroot") {
                "/Encrypt only in an older trailer"
            } else {
                "encrypted document without a first /ID string"
            };
            assert_eq!(
                opened.map(|_| ()),
                Err(SyntaxError::Unsupported(want)),
                "{name}"
            );
        }
    }
    assert_eq!(names.len(), 11);
}
