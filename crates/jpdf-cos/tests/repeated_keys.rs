//! #974 (part 1 of #739; P14, P22, ADR 0033): a repeated dictionary key, against the committed
//! engine table; #976 (part 3): jpdf's rule, read from it.
//!
//! `tests/engines/repeated_keys.tsv` is the output of `tests/engines/repeated_keys.py`: for each
//! key the reader reads (a row key `<dictionary>.<key>`) and each repeat shape (`-` no entry,
//! then one letter per entry in file order: `a` and `b` the key's two values, `n` null), how
//! qpdf, mutool and pdfinfo read the file: its page widths, `e` (asks for a password) or `x`
//! (an error). This test builds the same files from the same texts (the `fnv` column, FNV-1a of
//! the file, ties them) and checks:
//! - the table has exactly this test's rows, each tied to its file;
//! - each engine reads every file whose key has two or more entries as it reads the file with
//!   one entry, the last (null included), and the table tells the last entry from the first
//!   for the keys `DISTINGUISHED` names; where the engines read a repeat differently from each
//!   other (`SPLIT`), they read its last entry alone so too; byte-identical files of different
//!   rows read alike;
//! - jpdf (`XrefDocument::parse` and `flat_page_tree`: page count and tolerance kinds, or the
//!   error) tells `a` from `b` on the keys `JPDF_DISTINGUISHED` names, and reads every file with
//!   a repeat as the file with its last entry alone (`Dict::get`'s rule since #976). That
//!   reading leaves out `RepeatedKey` (#1120), which says that a key repeats, not which entry
//!   was read; `jpdf_reports_each_repeat_it_reads` pins it on every row.
//!
//! Each row compares a file with a repeat to the one-entry files of the same key, never to
//! another key's or to what the engines read for one entry: how jpdf reads one entry (a lone
//! null, an update without `/Root`) is not this table's question.

use std::collections::BTreeMap;

use jpdf_syntax::{Limits, Recovery, Tolerance, XrefDocument};

const TABLE: &str = include_str!("engines/repeated_keys.tsv");

/// The script's `KEYS`: the row key (`<dictionary>.<key>`, with a `~` suffix for a second pair of
/// values) and the key's two values (`PREV`: the base section's offset).
const KEYS: [(&str, &str, &str); 17] = [
    ("trailer.Root", "1 0 R", "5 0 R"),
    ("trailer.Root~str", "1 0 R", "(x)"),
    ("trailer.Size", "10", "/N"),
    ("trailer.Size~int", "10", "9"),
    ("trailer.Encrypt", "9 0 R", "99 0 R"),
    ("update.Root", "1 0 R", "5 0 R"),
    ("update.Root~str", "1 0 R", "(x)"),
    ("update.Prev", "PREV", "/N"),
    ("catalog.Pages", "2 0 R", "6 0 R"),
    ("catalog.Type", "/Catalog", "/Foo"),
    ("pages.Kids", "[3 0 R]", "[4 0 R]"),
    ("pages.Count", "1", "2"),
    ("pages.Type", "/Pages", "/Foo"),
    ("page.Type", "/Page", "/Foo"),
    ("page.Type~pages", "/Page", "/Pages"),
    ("page.Kids", "[4 0 R]", "[]"),
    ("xrefstm.Type", "/XRef", "/Catalog"),
];

/// The script's `SHAPES`, in its order.
const SHAPES: &str = "- a b n aa ab ba na an nn anb abn";

/// The keys whose `a` and `b` files every engine reads differently, so that the table tells
/// the first entry from the last there in all three. On each other key at least one engine
/// reads `a` and `b` alike (it doesn't read the key, or both values lead to the same page), so
/// a repeat can't show which entry that engine takes.
const DISTINGUISHED: &str = "trailer.Root trailer.Root~str trailer.Encrypt update.Root \
    update.Root~str catalog.Pages pages.Kids";

/// The repeat rows the engines read differently from each other.
const SPLIT: &str = "\
    update.Root:an update.Root:nn update.Root:abn \
    update.Root~str:ab update.Root~str:an update.Root~str:nn update.Root~str:anb update.Root~str:abn \
    update.Prev:ab update.Prev:an update.Prev:nn update.Prev:anb update.Prev:abn \
    pages.Kids:an pages.Kids:nn pages.Kids:abn \
    pages.Count:ab pages.Count:an pages.Count:nn pages.Count:anb pages.Count:abn \
    page.Type~pages:ab page.Type~pages:anb \
    page.Kids:aa page.Kids:ab page.Kids:ba page.Kids:na page.Kids:an page.Kids:nn page.Kids:anb page.Kids:abn";

fn values(shape: &str, a: &str, b: &str) -> Vec<String> {
    if shape == "-" {
        return Vec::new();
    }
    shape
        .chars()
        .map(|c| match c {
            'a' => a.to_owned(),
            'b' => b.to_owned(),
            _ => "null".to_owned(),
        })
        .collect()
}

/// The script's `dict_text`.
fn dict_text(items: &[(&str, &str)], key: Option<&str>, values: &[String]) -> Vec<u8> {
    let mut out: Vec<String> = Vec::new();
    let mut placed = false;
    for (k, v) in items {
        if Some(*k) == key {
            out.extend(values.iter().map(|x| format!("/{k} {x}")));
            placed = true;
        } else {
            out.push(format!("/{k} {v}"));
        }
    }
    if let (false, Some(k)) = (placed, key) {
        out.extend(values.iter().map(|x| format!("/{k} {x}")));
    }
    format!("<< {} >>", out.join(" ")).into_bytes()
}

/// The script's `build`.
fn build(row: &str, shape: &str) -> Vec<u8> {
    let (where_, key) = row
        .split('~')
        .next()
        .and_then(|r| r.split_once('.'))
        .unwrap_or_default();
    let (a, b) = KEYS
        .iter()
        .find(|(n, _, _)| *n == row)
        .map(|(_, a, b)| (*a, *b))
        .unwrap_or_default();
    let vals = values(shape, a, b);
    let page: &[(&str, &str)] = if row == "page.Kids" {
        &[("Parent", "2 0 R"), ("MediaBox", "[0 0 103 50]")]
    } else {
        &[
            ("Type", "/Page"),
            ("Parent", "2 0 R"),
            ("MediaBox", "[0 0 103 50]"),
        ]
    };
    let obj = |name: &str, items: &[(&str, &str)]| {
        dict_text(items, (where_ == name).then_some(key), &vals)
    };
    let encrypt = [
        b"<< /Filter /Standard /V 1 /R 2 /Length 40 /P -4 /O <".to_vec(),
        b"11".repeat(32),
        b"> /U <".to_vec(),
        b"22".repeat(32),
        b"> >>".to_vec(),
    ]
    .concat();
    let objs: [(u32, Vec<u8>); 7] = [
        (
            1,
            obj("catalog", &[("Type", "/Catalog"), ("Pages", "2 0 R")]),
        ),
        (
            2,
            obj(
                "pages",
                &[("Type", "/Pages"), ("Kids", "[3 0 R]"), ("Count", "1")],
            ),
        ),
        (3, obj("page", page)),
        (4, b"<< /Parent 6 0 R /MediaBox [0 0 104 50] >>".to_vec()),
        (5, b"<< /Pages 6 0 R >>".to_vec()),
        (6, b"<< /Kids [4 0 R] /Count 1 >>".to_vec()),
        (9, encrypt),
    ];
    let mut data = b"%PDF-1.7\n".to_vec();
    let mut offs = BTreeMap::new();
    for (n, body) in &objs {
        offs.insert(*n, data.len());
        data.extend_from_slice(format!("{n} 0 obj\n").as_bytes());
        data.extend_from_slice(body);
        data.extend_from_slice(b"\nendobj\n");
    }
    let base = data.len();
    if where_ == "xrefstm" {
        return xref_stream_file(data, &offs, key, &vals);
    }
    data.extend_from_slice(b"xref\n0 7\n0000000000 65535 f\r\n");
    let off = |n: u32| offs.get(&n).copied().unwrap_or_default();
    for n in 1..7 {
        data.extend_from_slice(format!("{:010} 00000 n\r\n", off(n)).as_bytes());
    }
    data.extend_from_slice(format!("9 1\n{:010} 00000 n\r\n", off(9)).as_bytes());
    let trailer = [("Size", "10"), ("Root", "1 0 R")];
    let section = |data: &mut Vec<u8>, dict: Vec<u8>, at: usize| {
        data.extend_from_slice(b"trailer\n");
        data.extend_from_slice(&dict);
        data.extend_from_slice(format!("\nstartxref\n{at}\n%%EOF\n").as_bytes());
    };
    if where_ != "update" {
        let dict = dict_text(&trailer, (where_ == "trailer").then_some(key), &vals);
        section(&mut data, dict, base);
        return data;
    }
    // The base trailer names the second catalog, so a fallback to it is told from the
    // update's `1 0 R` (S1.4 of PR #977).
    let base_trailer = [("Size", "10"), ("Root", "5 0 R")];
    section(&mut data, dict_text(&base_trailer, None, &[]), base);
    let page = data.len();
    data.extend_from_slice(
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 113 50] >>\nendobj\n",
    );
    let at = data.len();
    data.extend_from_slice(format!("xref\n3 1\n{page:010} 00000 n\r\n").as_bytes());
    let vals: Vec<String> = vals
        .iter()
        .map(|v| v.replace("PREV", &base.to_string()))
        .collect();
    let base_text = base.to_string();
    let update = [
        ("Size", "10"),
        ("Root", "1 0 R"),
        ("Prev", base_text.as_str()),
    ];
    section(&mut data, dict_text(&update, Some(key), &vals), at);
    data
}

/// The script's `xref_stream_file`: `data` closed by object 10, an unfiltered cross-reference
/// stream (`/W [1 4 2]`, objects 0 to 10) whose `key` has `values`, at `startxref`.
fn xref_stream_file(
    mut data: Vec<u8>,
    offs: &BTreeMap<u32, usize>,
    key: &str,
    values: &[String],
) -> Vec<u8> {
    let at = data.len();
    let mut rows = Vec::new();
    for n in 0..11_u32 {
        let off = if n == 10 {
            Some(at)
        } else {
            offs.get(&n).copied()
        };
        match off {
            Some(off) => {
                rows.push(1);
                rows.extend_from_slice(&u32::try_from(off).unwrap_or(u32::MAX).to_be_bytes());
                rows.extend_from_slice(&[0, 0]);
            }
            None => {
                rows.extend_from_slice(&[0, 0, 0, 0, 0]);
                rows.extend_from_slice(if n == 0 { &[0xff, 0xff] } else { &[0, 0] });
            }
        }
    }
    let length = rows.len().to_string();
    let items = [
        ("Type", "/XRef"),
        ("Size", "11"),
        ("W", "[1 4 2]"),
        ("Root", "1 0 R"),
        ("Length", length.as_str()),
    ];
    data.extend_from_slice(b"10 0 obj\n");
    data.extend_from_slice(&dict_text(&items, Some(key), values));
    data.extend_from_slice(b"\nstream\n");
    data.extend_from_slice(&rows);
    data.extend_from_slice(format!("\nendstream\nendobj\nstartxref\n{at}\n%%EOF\n").as_bytes());
    data
}

fn fnv1a64(data: &[u8]) -> String {
    let h = data.iter().fold(0xCBF2_9CE4_8422_2325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01B3)
    });
    format!("{h:016x}")
}

/// jpdf's open: `XrefDocument::parse`, then the page walk; the page count and the report.
fn open(data: &[u8]) -> Result<(usize, Recovery), jpdf_cos::CosError> {
    let limits = Limits::default();
    XrefDocument::parse(data, &limits, Box::new(jpdf_syntax::NoDecoder))
        .map_err(jpdf_cos::CosError::from)
        .and_then(|doc| {
            let (pages, walked) = jpdf_cos::flat_page_tree(&doc, &limits)?;
            Ok((pages, doc.recovery().adding(walked)))
        })
}

/// jpdf's reading: the page count, the tolerance kinds but `RepeatedKey` and the rebuild's
/// cause, or the error.
fn jpdf(data: &[u8]) -> String {
    match open(data) {
        // Since #1032 a file whose chain read is malformed (`update.Prev`'s `/N`) is rebuilt;
        // the cause is part of the reading, so the rebuilt view is told from the chain's.
        Ok((pages, recovery)) => {
            let kinds: Vec<String> = recovery
                .tolerances()
                .iter()
                .filter(|k| *k != Tolerance::RepeatedKey)
                .map(|k| format!("{k:?}"))
                .collect();
            match recovery.rebuild() {
                None => format!("{pages} {}", kinds.join(",")),
                Some(cause) => format!("{pages} {} rebuilt {cause:?}", kinds.join(",")),
            }
        }
        Err(e) => format!("x {e}"),
    }
}

/// The table's rows: `(key, shape)` to the three engines' readings.
fn table() -> BTreeMap<(String, String), [String; 3]> {
    let mut rows = BTreeMap::new();
    let mut lines = TABLE.lines();
    assert!(
        lines
            .next()
            .is_some_and(|l| l.starts_with("# qpdf version ")),
        "the engine versions line"
    );
    assert_eq!(lines.next(), Some("key\tshape\tfnv\tqpdf\tmutool\tpdfinfo"));
    for line in lines {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 6, "a row has six fields: {line:?}");
        let [key, shape, fnv, q, m, p] = <[&str; 6]>::try_from(f).unwrap_or_default();
        assert_eq!(
            fnv,
            fnv1a64(&build(key, shape)),
            "the file of {key} {shape}"
        );
        let readings = [q.to_owned(), m.to_owned(), p.to_owned()];
        assert!(
            rows.insert((key.to_owned(), shape.to_owned()), readings)
                .is_none(),
            "{key} {shape} twice"
        );
    }
    rows
}

#[test]
fn table_has_this_tests_rows_each_tied_to_its_file() {
    let rows = table();
    let want: Vec<(String, String)> = KEYS
        .iter()
        .flat_map(|(k, _, _)| {
            SHAPES
                .split_whitespace()
                .map(move |s| ((*k).to_owned(), s.to_owned()))
        })
        .collect();
    let got: Vec<(String, String)> = rows.keys().cloned().collect();
    let mut sorted = want.clone();
    sorted.sort();
    assert_eq!(got, sorted);
    assert_eq!(got.len(), 17 * 12);
}

/// The one-entry file a row's last entry gives: `-`, `a`, `b` or `n`.
fn last(shape: &str) -> String {
    shape.chars().last().map_or("-".to_owned(), String::from)
}

/// The shapes with two or more entries.
fn repeats() -> impl Iterator<Item = &'static str> {
    SHAPES.split_whitespace().filter(|s| s.len() > 1)
}

const ENGINES: [&str; 3] = ["qpdf", "mutool", "pdfinfo"];

#[test]
fn every_engine_reads_a_repeated_key_as_its_last_entry() {
    let rows = table();
    let at = |k: &str, s: &str| &rows[&(k.to_owned(), s.to_owned())];
    let mut checked = 0;
    for (k, _, _) in KEYS {
        for s in repeats() {
            for (i, engine) in ENGINES.iter().enumerate() {
                assert_eq!(at(k, s)[i], at(k, &last(s))[i], "{engine} {k} {s}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 17 * 8 * 3);
    // Where every engine reads `a` and `b` differently, a repeat shows which entry it takes.
    let distinguished: Vec<&str> = KEYS
        .iter()
        .map(|(k, _, _)| *k)
        .filter(|k| at(k, "a").iter().zip(at(k, "b")).all(|(a, b)| a != b))
        .collect();
    assert_eq!(distinguished.join(" "), DISTINGUISHED);
    // So the first and last entries are told apart: `ab` reads as `b`, not `a`, in every engine.
    for k in DISTINGUISHED.split_whitespace() {
        for ((ab, a), engine) in at(k, "ab").iter().zip(at(k, "a")).zip(ENGINES) {
            assert_ne!(ab, a, "{engine} {k}");
        }
    }
}

/// A lone null reads as no entry (§7.3.7) in every engine, but for pdfinfo's untyped kid with
/// `/Kids null`, which it reads unlike a kid with no `/Kids`. That is a null, not a repeat; it
/// is recorded here because ADR 0033 asks that a repeat whose read entry is null read as no
/// entry, and this is the one row where an engine tells the two apart.
#[test]
fn every_engine_reads_a_lone_null_as_no_entry_but_one() {
    let rows = table();
    let mut differ = Vec::new();
    for (k, _, _) in KEYS {
        let (none, null) = (
            &rows[&(k.to_owned(), "-".to_owned())],
            &rows[&(k.to_owned(), "n".to_owned())],
        );
        for (i, engine) in ENGINES.iter().enumerate() {
            if none[i] != null[i] {
                differ.push(format!("{engine}:{k}"));
            }
        }
    }
    assert_eq!(differ, ["pdfinfo:page.Kids"]);
}

/// Where the engines read a repeat differently from each other, it is because they read its
/// last entry alone differently: every split repeat row's last-entry row splits the same way.
/// The split rows are pinned, so #976 applies ADR 0033's rule for a split to exactly these.
/// None of them splits on the repeat itself
/// (`every_engine_reads_a_repeated_key_as_its_last_entry`).
#[test]
fn the_engines_split_on_a_repeat_only_where_they_split_on_its_last_entry() {
    let rows = table();
    let at = |k: &str, s: &str| &rows[&(k.to_owned(), s.to_owned())];
    let mut split = Vec::new();
    for (k, _, _) in KEYS {
        for s in repeats() {
            let r = at(k, s);
            if r.iter().any(|x| *x != r[0]) {
                assert_eq!(r, at(k, &last(s)), "{k} {s}");
                split.push(format!("{k}:{s}"));
            }
        }
    }
    assert_eq!(
        split.join(" "),
        SPLIT.split_whitespace().collect::<Vec<_>>().join(" ")
    );
}

/// Byte-identical files (one `fnv`) have one reading in each engine, and the files every row
/// key shares are read as the script's controls read them: the base file (`a` of a one-revision
/// key) as `103` and the second catalog (`trailer.Root` `b`) as `104` (S1.8 of PR #977).
#[test]
fn identical_files_read_alike() {
    let rows = table();
    let mut by_fnv: BTreeMap<String, &[String; 3]> = BTreeMap::new();
    let mut shared = 0;
    for ((k, s), r) in &rows {
        let fnv = fnv1a64(&build(k, s));
        if let Some(seen) = by_fnv.insert(fnv, r) {
            assert_eq!(seen, r, "{k} {s}");
            shared += 1;
        }
    }
    assert!(
        shared > 10,
        "the table has files several rows share: {shared}"
    );
    let base = ["103", "103", "103"].map(String::from);
    assert_eq!(rows[&("catalog.Pages".to_owned(), "a".to_owned())], base);
    let second = ["104", "104", "104"].map(String::from);
    assert_eq!(rows[&("trailer.Root".to_owned(), "b".to_owned())], second);
}

/// The keys whose `a` and `b` files jpdf reads differently (page count, tolerance kinds,
/// rebuild or error), so that its reading of a repeat there shows which entry it took. jpdf refuses both
/// `trailer.Encrypt` files (an unresolved reference counts as present) and both `page.Kids`
/// files (a nested page tree), so on those two keys only a null entry tells a repeat's
/// readings apart (`trailer.Encrypt:na` is refused, as `a` is, while `an` opens, as `n` does).
const JPDF_DISTINGUISHED: &str = "trailer.Root trailer.Root~str trailer.Size \
    trailer.Size~int update.Root update.Root~str update.Prev catalog.Pages catalog.Type \
    pages.Kids pages.Count pages.Type page.Type page.Type~pages xrefstm.Type";

#[test]
fn jpdf_tells_a_from_b_on_the_keys_it_reads() {
    let distinguished: Vec<&str> = KEYS
        .iter()
        .map(|(k, _, _)| *k)
        .filter(|k| jpdf(&build(k, "a")) != jpdf(&build(k, "b")))
        .collect();
    assert_eq!(
        distinguished.join(" "),
        JPDF_DISTINGUISHED
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    );
}

/// P22's rule (#976): jpdf reads every repeat row as the file with its last entry alone, as each
/// engine does (`every_engine_reads_a_repeated_key_as_its_last_entry`). Before #976, 91 of the
/// 128 rows read otherwise (`Dict::get` read the first entry, `TrailerParts::fill_from` the first
/// usable one, and the trailer `/Encrypt` check refused a first entry whatever followed it).
/// Where the engines split on a repeat (`SPLIT`), they split as on its last entry alone, so
/// jpdf reads that row as it reads its last entry, whose reading is not this table's question.
#[test]
fn jpdf_reads_a_repeated_key_as_its_last_entry() {
    let mut differ = Vec::new();
    let mut checked = 0;
    for (k, _, _) in KEYS {
        for s in repeats() {
            if jpdf(&build(k, s)) != jpdf(&build(k, &last(s))) {
                differ.push(format!("{k}:{s}"));
            }
            checked += 1;
        }
    }
    assert_eq!(differ, Vec::<String>::new());
    assert_eq!(checked, 17 * 8);
}

/// jpdf's whole reading (page count, `+`, tolerance kinds) of the rows where it was not the last
/// entry's before #976 and no one-entry file read so (first usable entry with
/// `TrailerEntryFallback` added), of the `/Size` order rows, where the size jpdf keeps decides
/// `SizeTooSmall` (S2.1, S2.2 of PR #977), and of the update rows whose last `/Root` is not
/// usable, which keep no `/Root` (ADR 0039 point 3, #1011: an older trailer's is not read) and
/// are refused as the update with that last entry alone is (before #1011 they fell back to the
/// base trailer's untyped second catalog with `TrailerEntryFallback`, S1.1 of PR #1121). And the
/// cross-reference stream's `/Type` in both orders (#976's issue): `/XRef` last is the stream;
/// `/Catalog` last is not a cross-reference section, so the chain read fails there (`expected
/// 'xref'`, pinned in jpdf-syntax's `a_prev_stream_is_read_by_its_last_type`) and since #1032 the
/// rebuild reads the file (`NoSectionAtOffset`), as it reads the stream with `/Catalog` alone.
const JPDF_EXACT: &str = "\
    trailer.Root:na=1+ trailer.Root~str:ba=1+ trailer.Root~str:na=1+ trailer.Size:ab=1+SizeMissing \
    trailer.Size:ba=1+ trailer.Size:na=1+ trailer.Size~int:a=1+ trailer.Size~int:b=1+SizeTooSmall \
    trailer.Size~int:ab=1+SizeTooSmall trailer.Size~int:ba=1+ trailer.Size~int:na=1+ \
    update.Root:na=1+ update.Root~str:ba=1+ update.Root~str:na=1+ \
    update.Root:an=x+malformed+PDF:+trailer+/Root+is+not+a+reference \
    update.Root~str:ab=x+malformed+PDF:+trailer+/Root+is+not+a+reference \
    xrefstm.Type:ab=1++rebuilt+NoSectionAtOffset xrefstm.Type:ba=1+";

#[test]
fn jpdf_readings_of_the_changed_rows_are_pinned() {
    let mut checked = 0;
    for row in JPDF_EXACT.split_whitespace() {
        let (row, want) = row.split_once('=').unwrap_or_default();
        let (key, shape) = row.split_once(':').unwrap_or_default();
        assert_eq!(jpdf(&build(key, shape)).replace(' ', "+"), want, "{row}");
        checked += 1;
    }
    assert_eq!(checked, 18);
}

const XREF_TABLE: &str = include_str!("engines/repeated_keys_xref.tsv");

/// The script's `xref_variant`: object 9's record in the cross-reference stream made free at
/// generation 7, so a reader that uses the stream reads object 9 as free and one that rebuilds
/// the table finds `9 0 obj` in use.
fn xref_variant(mut data: Vec<u8>) -> Vec<u8> {
    let find = |data: &[u8], what: &[u8], from: usize| {
        data.get(from..)
            .and_then(|tail| tail.windows(what.len()).position(|w| w == what))
            .map(|i| i.saturating_add(from))
    };
    let object = find(&data, b"10 0 obj\n", 0).unwrap_or_default();
    let stream = find(&data, b"\nstream\n", object).unwrap_or_default();
    let at = stream.saturating_add(8).saturating_add(9 * 7);
    if let Some(record) = data.get_mut(at..at.saturating_add(7)) {
        record.copy_from_slice(&[0, 0, 0, 0, 0, 0, 7]);
    }
    data
}

/// S2.4 of PR #1121: the `xrefstm.Type` rows show page 103 in every engine and shape, so they
/// can't show whether an engine used the stream. On `xref_variant` of each order and its
/// one-entry controls, qpdf uses the stream exactly when `/XRef` is the last `/Type` (`free`)
/// and rebuilds the table otherwise (`used`), and mutool reads the stream's records whatever
/// the `/Type` (`free7`). jpdf reads object 9 as qpdf does: free (null) from the stream, in use
/// from the rebuild (#1032).
#[test]
fn the_xref_stream_type_decides_whether_the_stream_is_used() {
    let mut lines = XREF_TABLE.lines();
    assert!(
        lines
            .next()
            .is_some_and(|l| l.starts_with("# qpdf version "))
    );
    assert_eq!(lines.next(), Some("shape\tfnv\tqpdf\tmutool"));
    let mut rows = Vec::new();
    for line in lines {
        let f: Vec<&str> = line.split('\t').collect();
        let [shape, fnv, q, m] = <[&str; 4]>::try_from(f).unwrap_or_default();
        let data = xref_variant(build("xrefstm.Type", shape));
        assert_eq!(fnv, fnv1a64(&data), "{shape}");
        let doc = XrefDocument::parse(&data, &Limits::default(), Box::new(jpdf_syntax::NoDecoder))
            .expect("opens");
        let nine = doc.resolve(jpdf_syntax::ObjRef {
            num: 9,
            generation: 0,
        });
        let jpdf = match nine.as_deref() {
            Ok(jpdf_syntax::Object::Null) => "free",
            Ok(_) => "used",
            Err(_) => "x",
        };
        rows.push(format!("{shape}={q},{m},{jpdf}"));
    }
    assert_eq!(
        rows.join(" "),
        "a=free,free7,free b=used,free7,used ab=used,free7,used ba=free,free7,free"
    );
}

/// The split repeat rows jpdf opens (S1.2 of PR #1121). Each reads as its last entry alone, a
/// one-entry file jpdf already opened before #976 with the same engine split, so the rule adds no
/// reading of its own; each still meets ADR 0039's test for an exempt tolerance the engines
/// split on, checked here row by row: qpdf, or two of the three engines, show as many pages as
/// jpdf opens, and no engine shows more (jpdf hides no page). `page.Kids:an`, `:nn` and `:abn`
/// read as the untyped kid with `/Kids null` (`UntypedPage`): qpdf and mutool show page 103, as
/// jpdf does, and pdfinfo a page it could not read (`0`, item 3's one lone-null exception;
/// with no `/Kids`, `page.Kids:-`, all three show 103).
const JPDF_OPENS_SPLIT: &str = "update.Prev:ab update.Prev:anb pages.Count:ab pages.Count:an \
    pages.Count:nn pages.Count:anb pages.Count:abn page.Kids:an page.Kids:nn page.Kids:abn";

/// The pages an engine reading shows: one per width but a `0` (a page it could not read); none
/// for `x`.
fn shown(reading: &str) -> usize {
    if reading == "x" {
        return 0;
    }
    reading.split(',').filter(|w| *w != "0").count()
}

#[test]
fn split_repeats_jpdf_opens_meet_adr_0039() {
    let table = table();
    let mut opened = Vec::new();
    for row in SPLIT.split_whitespace() {
        let (key, shape) = row.split_once(':').unwrap_or_default();
        let reading = jpdf(&build(key, shape));
        if reading.starts_with('x') {
            continue;
        }
        let pages: usize = reading
            .split(' ')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or_default();
        let engines = table
            .get(&(key.to_owned(), shape.to_owned()))
            .cloned()
            .unwrap_or_default();
        let counts = engines.each_ref().map(|r| shown(r));
        let agree = counts.iter().filter(|c| **c == pages).count();
        assert!(
            counts[0] == pages || agree >= 2,
            "{row}: {pages} {engines:?}"
        );
        assert!(
            counts.iter().all(|c| *c <= pages),
            "{row}: {pages} {engines:?}"
        );
        assert_eq!(reading, jpdf(&build(key, &last(shape))), "{row}");
        opened.push(row);
    }
    assert_eq!(
        opened.join(" "),
        JPDF_OPENS_SPLIT
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    );
}

/// #1120: every file jpdf opens reports `RepeatedKey` exactly when its row's key has two or
/// more entries (every key of the table is one jpdf reads), whatever their values, unless the
/// rebuild replaced the chain's view (specs/core/rebuild.md item 6: the chain read's kinds are
/// dropped with it, and the scan notes none; the walk and the resolves on the rebuilt view
/// still note theirs, but the eleven rebuilt rows repeat only `/Prev` or the cross-reference
/// stream's `/Type`, which only the chain read reads). The rows jpdf refuses report nothing.
#[test]
fn jpdf_reports_each_repeat_it_reads() {
    let (mut repeated, mut single, mut rebuilt, mut refused) = (0, 0, 0, 0);
    for (k, _, _) in KEYS {
        for s in SHAPES.split_whitespace() {
            let Ok((_, recovery)) = open(&build(k, s)) else {
                refused += 1;
                continue;
            };
            let reported = recovery.tolerances().contains(Tolerance::RepeatedKey);
            if recovery.rebuild().is_some() {
                rebuilt += 1;
                assert!(!reported, "{k}:{s}");
            } else if s.len() > 1 {
                repeated += 1;
                assert!(reported, "{k}:{s}");
            } else {
                single += 1;
                assert!(!reported, "{k}:{s}");
            }
        }
    }
    assert_eq!((repeated, single, rebuilt, refused), (90, 42, 11, 61));
}
