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
//!   error) tells `a` from `b` on the keys `JPDF_DISTINGUISHED` names, and reads each such file as
//!   the file with its last entry alone, except the rows `JPDF_TODAY` lists, which part 3 (#976)
//!   changes on purpose, with the one-entry files jpdf reads each of them as today. That reading
//!   leaves out `RepeatedKey` (#1120), which says that a key repeats, not which entry was read;
//!   `jpdf_reports_each_repeat_it_reads` pins it on every row.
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

/// The rows (`<key>:<shape>`) jpdf reads unlike the file with their last entry alone, each with
/// the one-entry files (`-`, `a`, `b`, `n`) whose reading jpdf gives it today (none: `*`):
/// - `Dict::get` reads the first entry, a null included, so `ab` reads as `a`;
/// - `update.Prev:na` and `:nn` read as `b`: `Dict::get` answers the first null, which is
///   "/Prev is not an integer", the chain read's error `/N` gives, which since #1032 starts the
///   rebuild (`rebuilt BadSection`);
/// - `TrailerParts::fill_from` keeps the first usable `/Root` (a reference) and `/Size` (an
///   integer), skipping a null or another type with `TrailerEntryFallback`, so
///   the `na` rows of the `/Root` and `/Size` keys and the `ba` rows of the keys whose `b` is
///   not usable (`trailer.Root~str`, `update.Root~str`, `trailer.Size`) read as `a` with that
///   kind added, as no one-entry file does (`*`);
/// - `trailer.Encrypt:an`, `:nn` and `:abn` are refused as encrypted documents, as `a` and `b`
///   are (an unresolved reference counts as present): the trailer check asks whether
///   `Dict::get` answers anything, and it answers their first entry (for `nn`, the first null).
const JPDF_TODAY: &str = "\
    trailer.Root:ab=a trailer.Root:ba=b trailer.Root:na=* trailer.Root:an=a trailer.Root:anb=a trailer.Root:abn=a \
    trailer.Root~str:ab=a trailer.Root~str:ba=* trailer.Root~str:na=* trailer.Root~str:an=a trailer.Root~str:anb=a trailer.Root~str:abn=a \
    trailer.Size:ab=a trailer.Size:ba=* trailer.Size:na=* trailer.Size:an=a trailer.Size:anb=a trailer.Size:abn=a \
    trailer.Size~int:ab=a trailer.Size~int:ba=b trailer.Size~int:na=* trailer.Size~int:an=a trailer.Size~int:anb=a trailer.Size~int:abn=a \
    trailer.Encrypt:an=ab trailer.Encrypt:nn=ab trailer.Encrypt:abn=ab \
    update.Root:ab=a update.Root:ba=b update.Root:na=* update.Root:an=a update.Root:anb=a update.Root:abn=a \
    update.Root~str:ab=a update.Root~str:ba=* update.Root~str:na=* update.Root~str:an=a update.Root~str:anb=a update.Root~str:abn=a \
    update.Prev:ab=a update.Prev:ba=b update.Prev:na=b update.Prev:an=a update.Prev:nn=b update.Prev:anb=a update.Prev:abn=a \
    catalog.Pages:ab=a catalog.Pages:ba=b catalog.Pages:na=-n catalog.Pages:an=a catalog.Pages:anb=a catalog.Pages:abn=a \
    catalog.Type:ab=a catalog.Type:ba=-bn catalog.Type:na=-bn catalog.Type:an=a catalog.Type:anb=a catalog.Type:abn=a \
    pages.Kids:ab=a pages.Kids:ba=b pages.Kids:na=-n pages.Kids:an=a pages.Kids:anb=a pages.Kids:abn=a \
    pages.Count:ab=a pages.Count:ba=-bn pages.Count:na=-bn pages.Count:an=a pages.Count:anb=a pages.Count:abn=a \
    pages.Type:ab=a pages.Type:ba=-bn pages.Type:na=-bn pages.Type:an=a pages.Type:anb=a pages.Type:abn=a \
    page.Type:ab=a page.Type:ba=b page.Type:na=-n page.Type:an=a page.Type:anb=a page.Type:abn=a \
    page.Type~pages:ab=a page.Type~pages:ba=b page.Type~pages:na=-n page.Type~pages:an=a page.Type~pages:anb=a page.Type~pages:abn=a \
    page.Kids:na=-n page.Kids:an=ab page.Kids:abn=ab";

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
    XrefDocument::parse(data, &limits)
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

/// Which of the one-entry files (`-`, `a`, `b`, `n`) jpdf reads like `reading`, or `*`.
fn like(key: &str, reading: &str) -> String {
    let same: String = ["-", "a", "b", "n"]
        .into_iter()
        .filter(|s| jpdf(&build(key, s)) == reading)
        .collect();
    if same.is_empty() {
        "*".to_owned()
    } else {
        same
    }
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
/// usable, which fall back to the base trailer's untyped second catalog (`5 0 R`) with
/// `TrailerEntryFallback`, not to the update's typed `1 0 R`. And the cross-reference stream's
/// `/Type` in both orders (#976's issue): `/XRef` last is the stream, `/Catalog` last is not a
/// cross-reference section (`expected 'xref'` at the stream's object, with no rebuild yet,
/// #577), so the typed error is pinned for both.
const JPDF_EXACT: &str = "\
    trailer.Root:na=1+ trailer.Root~str:ba=1+ trailer.Root~str:na=1+ trailer.Size:ab=1+SizeMissing \
    trailer.Size:ba=1+ trailer.Size:na=1+ trailer.Size~int:a=1+ trailer.Size~int:b=1+SizeTooSmall \
    trailer.Size~int:ab=1+SizeTooSmall trailer.Size~int:ba=1+ trailer.Size~int:na=1+ \
    update.Root:na=1+ update.Root~str:ba=1+ update.Root~str:na=1+ \
    update.Root:an=1+TrailerEntryFallback,CatalogType,PageTreeRootType,UntypedPage \
    update.Root~str:ab=1+TrailerEntryFallback,CatalogType,PageTreeRootType,UntypedPage \
    xrefstm.Type:ab=x+malformed+PDF:+expected+'xref'+at+byte+527 xrefstm.Type:ba=1+";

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

/// #1120: every file jpdf opens reports `RepeatedKey` exactly when its row's key has two or
/// more entries (every key of the table is one jpdf reads), whatever their values, unless the
/// rebuild replaced the chain's view (specs/core/rebuild.md item 6: the chain read's kinds are
/// dropped with it, and the scan notes none; the walk and the resolves on the rebuilt view
/// still note theirs, but the four rebuilt rows repeat only `/Prev`). The rows jpdf refuses
/// report nothing.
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
    assert_eq!((repeated, single, rebuilt, refused), (101, 41, 4, 46));
}
