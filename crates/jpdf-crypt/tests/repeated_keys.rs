//! #975 (part 2 of #739; P14, P22, ADR 0033 Decision point 2): a repeated key in the encryption
//! dictionary, its `/CF`, a `/CF` entry and the trailer entries `XrefDocument::open` selects
//! (`/Encrypt`, `/ID`), against the committed engine table.
//!
//! `tests/engines/repeated_keys.tsv` is the output of `tests/engines/repeated_keys.py`: for each
//! key jpdf-crypt reads for revisions 2 to 4 (a row key `<dictionary>.<key>`), each of part 1's
//! repeat shapes (`-` no entry, then one letter per entry in file order: `a` and `b` the key's
//! two values, `n` null) and each password (`user`, `owner`, `-` none), how qpdf, mutool and
//! pdfinfo read the file: its page widths, `e` (the password is refused) or `x` (an error).
//! This test builds the same files from the same texts (the `fnv` column ties them) and checks,
//! as part 1's crates/jpdf-cos/tests/repeated_keys.rs does:
//! - the table has exactly this test's rows, each tied to its file;
//! - each engine reads every file whose key has two or more entries, with each password, as it
//!   reads the file with the last entry alone (null included); `DISTINGUISHED` names the keys
//!   where that tells the last entry from the first in every engine; no repeat row splits the
//!   engines unless its last entry alone splits them the same way (`SPLIT`);
//! - jpdf (`XrefDocument::open`, then `jpdf_crypt::unlock` with the password) unlocks the base
//!   files as the password says, tells `a` from `b` on the keys `JPDF_DISTINGUISHED` names, and
//!   reads each repeat as its first entry today (`NULL_FIRST`, the repeated `/Encrypt`), so the
//!   rows `JPDF_UNLIKE_LAST` counts read unlike their last entry alone: part 3 (#976) changes
//!   them on purpose;
//! - PR #888's revision 5 and 6 probe rows, recorded in `R56` with their source, agree in both
//!   engines but `pdupwrong`.

use std::collections::BTreeMap;

use jpdf_backends::OwnCrypto;
use jpdf_syntax::{Limits, Opened, XrefDocument};

const TABLE: &str = include_str!("engines/repeated_keys.tsv");

/// `/O` and `/U` for the user password `user` and the owner password `owner` (revision 4, a
/// 16-byte key, `/P -4`, the first `/ID` element `ID0`), as the script computes them.
const O16: &str = "<0ba3835f88f90388e74e54584125ce142be0de24c6b0d37746e075b891756671>";
const U16: &str = "<b5eeee15d9561a1fad6c9d5a195dde3300000000000000000000000000000000>";
const O_WRONG: &str = "<1111111111111111111111111111111111111111111111111111111111111111>";
const U_WRONG: &str = "<2222222222222222222222222222222222222222222222222222222222222222>";
/// Revision 2's `/O` and `/U` for the same passwords (a 5-byte key), and that `/U` with its last
/// 16 bytes changed, which only revision 2 compares.
const O2: &str = "<94e8094419662a774442fb072e3d9f19e9d130ec09a4d0061e78fe920f7ab62f>";
const U2: &str = "<56a39de58f86fa456642db1674c3060f327a4e038275843997dccfd58ea7900e>";
const U2_TAIL: &str = "<56a39de58f86fa456642db1674c3060f33333333333333333333333333333333>";
/// Two `/ID` arrays whose two strings differ: the file key hashes the first of `ID0`.
const ID0: &str = "[<000102030405060708090a0b0c0d0e0f> <202122232425262728292a2b2c2d2e2f>]";
const ID1: &str = "[<101112131415161718191a1b1c1d1e1f> <303132333435363738393a3b3c3d3e3f>]";
const STDCF: &str = "<< /CFM /V2 /Length 16 >>";
const CF: &str = "<< /StdCF << /CFM /V2 /Length 16 >> >>";

/// The script's `KEYS`: the row key and the key's two values.
const KEYS: [(&str, &str, &str); 18] = [
    ("r4.Filter", "/Standard", "/Foo"),
    ("r4.V", "4", "2"),
    ("r4.R", "4", "2"),
    ("r4.P", "-4", "-8"),
    ("r4.O", O16, O_WRONG),
    ("r4.U", U16, U_WRONG),
    ("r4.EncryptMetadata", "true", "false"),
    ("r4.CF", CF, "<< /StdCF << /CFM /Foo >> >>"),
    ("r4.StmF", "/StdCF", "/Foo"),
    ("r4.StrF", "/StdCF", "/Foo"),
    ("r4.EFF", "/StdCF", "/Foo"),
    ("cf.StdCF", STDCF, "<< /CFM /Foo >>"),
    ("stdcf.CFM", "/V2", "/Foo"),
    ("stdcf.Length", "16", "5"),
    ("r3.Length", "128", "40"),
    ("r2.U", U2, U2_TAIL),
    ("trailer.ID", ID0, ID1),
    ("trailer.Encrypt", "9 0 R", "8 0 R"),
];

/// Part 1's `SHAPES`, and the passwords each file is read with (`-`: none).
const SHAPES: &str = "- a b n aa ab ba na an nn anb abn";
const PASSWORDS: [&str; 3] = ["user", "owner", "-"];

/// The script's `DICTS`.
fn dict(name: &str) -> Vec<(&'static str, &'static str)> {
    match name {
        "r4" => vec![
            ("Filter", "/Standard"),
            ("V", "4"),
            ("R", "4"),
            ("Length", "128"),
            ("P", "-4"),
            ("O", O16),
            ("U", U16),
            ("CF", CF),
            ("StmF", "/StdCF"),
            ("StrF", "/StdCF"),
        ],
        "r3" => vec![
            ("Filter", "/Standard"),
            ("V", "2"),
            ("R", "3"),
            ("Length", "128"),
            ("P", "-4"),
            ("O", O16),
            ("U", U16),
        ],
        "r2" => vec![
            ("Filter", "/Standard"),
            ("V", "1"),
            ("R", "2"),
            ("P", "-4"),
            ("O", O2),
            ("U", U2),
        ],
        "cf" => vec![("StdCF", STDCF)],
        "stdcf" => vec![("CFM", "/V2"), ("Length", "16")],
        _ => vec![
            ("Size", "10"),
            ("Root", "1 0 R"),
            ("Encrypt", "9 0 R"),
            ("ID", ID0),
        ],
    }
}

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

/// Part 1's `dict_text`.
fn dict_text(items: &[(&str, &str)], key: Option<&str>, values: &[String]) -> String {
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
    format!("<< {} >>", out.join(" "))
}

/// The script's `build`.
fn build(row: &str, shape: &str) -> Vec<u8> {
    let (where_, key) = row.split_once('.').unwrap_or_default();
    let (a, b) = KEYS
        .iter()
        .find(|(n, _, _)| *n == row)
        .map(|(_, a, b)| (*a, *b))
        .unwrap_or_default();
    let vals = values(shape, a, b);
    let text = |name: &str| dict_text(&dict(name), (where_ == name).then_some(key), &vals);
    let encrypt = if where_ == "stdcf" {
        let cf = format!("<< /StdCF {} >>", text("stdcf"));
        dict_text(&dict("r4"), Some("CF"), &[cf])
    } else if where_ == "cf" {
        dict_text(&dict("r4"), Some("CF"), &[text("cf")])
    } else if where_ == "r2" || where_ == "r3" {
        text(where_)
    } else {
        text("r4")
    };
    let wrong_u: Vec<(&str, &str)> = dict("r4")
        .into_iter()
        .map(|(k, v)| (k, if k == "U" { U_WRONG } else { v }))
        .collect();
    let objs: [(u32, String); 5] = [
        (1, "<< /Type /Catalog /Pages 2 0 R >>".to_owned()),
        (2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned()),
        (
            3,
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 103 50] >>".to_owned(),
        ),
        (8, dict_text(&wrong_u, None, &[])),
        (9, encrypt),
    ];
    let mut data = b"%PDF-1.7\n".to_vec();
    let mut offs = BTreeMap::new();
    for (n, body) in &objs {
        offs.insert(*n, data.len());
        data.extend_from_slice(format!("{n} 0 obj\n{body}\nendobj\n").as_bytes());
    }
    let at = data.len();
    let off = |n: u32| offs.get(&n).copied().unwrap_or_default();
    data.extend_from_slice(b"xref\n0 4\n0000000000 65535 f\r\n");
    for n in 1..4 {
        data.extend_from_slice(format!("{:010} 00000 n\r\n", off(n)).as_bytes());
    }
    data.extend_from_slice(
        format!("8 2\n{:010} 00000 n\r\n{:010} 00000 n\r\n", off(8), off(9)).as_bytes(),
    );
    let trailer = text("trailer");
    data.extend_from_slice(format!("trailer\n{trailer}\nstartxref\n{at}\n%%EOF\n").as_bytes());
    data
}

fn fnv1a64(data: &[u8]) -> String {
    let h = data.iter().fold(0xCBF2_9CE4_8422_2325_u64, |h, b| {
        (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01B3)
    });
    format!("{h:016x}")
}

/// jpdf's reading with `password` (`-`: none): `User` or `Owner` (which password unlocked
/// it), `plain` (not encrypted), or the error.
fn jpdf(data: &[u8], password: &str) -> String {
    let limits = Limits::default();
    let doc = match XrefDocument::open(data, &limits) {
        Ok(Opened::Encrypted(doc)) => doc,
        Ok(Opened::Plain(_)) => return "plain".to_owned(),
        Err(e) => return format!("x {e}"),
    };
    let password = (password != "-").then_some(password);
    match jpdf_crypt::unlock(
        doc.encryption(),
        doc.first_id(),
        password,
        &OwnCrypto,
        &OwnCrypto,
    ) {
        Ok(handler) => format!("{:?}", handler.unlocked_by()),
        Err(e) => format!("x {e}"),
    }
}

type Row = (String, String, String);

/// The table's rows: `(key, shape, password)` to the three engines' readings.
fn table() -> BTreeMap<Row, [String; 3]> {
    let mut rows = BTreeMap::new();
    let mut lines = TABLE.lines();
    let versions = lines.next().unwrap_or_default();
    let fields: Vec<&str> = versions
        .strip_prefix("# ")
        .unwrap_or_default()
        .split("; ")
        .collect();
    assert_eq!(fields.len(), 3, "{versions}");
    for (field, name) in fields.iter().zip(ENGINES) {
        let version = field
            .strip_prefix(name)
            .and_then(|v| v.strip_prefix(" version "))
            .unwrap_or_default();
        let parts: Vec<&str> = version.split('.').collect();
        assert!(
            parts.len() >= 2
                && parts
                    .iter()
                    .all(|d| !d.is_empty() && d.bytes().all(|b| b.is_ascii_digit())),
            "{name}'s field is `{name} version <n>.<n>[.<n>…]`: {versions}"
        );
    }
    assert_eq!(
        lines.next(),
        Some("key\tshape\tpassword\tfnv\tqpdf\tmutool\tpdfinfo")
    );
    for line in lines {
        let f: Vec<&str> = line.split('\t').collect();
        assert_eq!(f.len(), 7, "a row has seven fields: {line:?}");
        let [key, shape, pw, fnv, q, m, p] = <[&str; 7]>::try_from(f).unwrap_or_default();
        assert_eq!(
            fnv,
            fnv1a64(&build(key, shape)),
            "the file of {key} {shape}"
        );
        for cell in [q, m, p] {
            assert!(reading_ok(cell), "{key} {shape} {pw}: {cell:?}");
        }
        let readings = [q.to_owned(), m.to_owned(), p.to_owned()];
        let row = (key.to_owned(), shape.to_owned(), pw.to_owned());
        assert!(
            rows.insert(row, readings).is_none(),
            "{key} {shape} {pw} twice"
        );
    }
    rows
}

/// A reading cell: `e`, `x`, or page widths in decimal, comma-separated.
fn reading_ok(cell: &str) -> bool {
    cell == "e"
        || cell == "x"
        || cell
            .split(',')
            .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_digit()))
}

fn row(k: &str, s: &str, pw: &str) -> Row {
    (k.to_owned(), s.to_owned(), pw.to_owned())
}

#[test]
fn table_has_this_tests_rows_each_tied_to_its_file() {
    let rows = table();
    let mut want: Vec<Row> = Vec::new();
    for (k, _, _) in KEYS {
        for s in SHAPES.split_whitespace() {
            for pw in PASSWORDS {
                want.push(row(k, s, pw));
            }
        }
    }
    want.sort();
    let got: Vec<Row> = rows.keys().cloned().collect();
    assert_eq!(got, want);
    assert_eq!(got.len(), 18 * 12 * 3);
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

/// The keys (`<key>:<password>`) whose `a` and `b` files every engine reads differently with
/// that password, so that the table tells the first entry from the last there in all three.
/// With no password every engine refuses `a`, and only `/Filter /Foo` (an error in all three)
/// reads unlike it in all three.
/// With a password, on each other key at least one engine reads `a` and `b` alike: all three
/// open `/V 2` over `/R 4`, `/EFF /Foo` and the `r4.CF`, `cf.StdCF` and `stdcf.CFM` `b` files
/// (they hold no string or stream to decrypt); pdfinfo opens `/R 2`, and qpdf and pdfinfo
/// `/StmF /Foo` and `/StrF /Foo`; qpdf opens a `/StdCF` `/Length 5`.
const DISTINGUISHED: &str = "\
    r4.Filter:user r4.Filter:owner r4.Filter:- r4.P:user r4.P:owner r4.O:user r4.O:owner \
    r4.U:user r4.U:owner r4.EncryptMetadata:user r4.EncryptMetadata:owner r3.Length:user \
    r3.Length:owner r2.U:user r2.U:owner trailer.ID:user trailer.ID:owner trailer.Encrypt:user \
    trailer.Encrypt:owner";

/// The repeat rows (`<key>:<shape>:<password>`) the engines read differently from each other.
const SPLIT: &str = "\
    r4.V:ab:- r4.V:an:user r4.V:an:owner r4.V:an:- r4.V:nn:user r4.V:nn:owner r4.V:nn:- \
    r4.V:anb:- r4.V:abn:user r4.V:abn:owner r4.V:abn:- r4.R:ab:user r4.R:ab:owner r4.R:ab:- \
    r4.R:an:user r4.R:an:owner r4.R:an:- r4.R:nn:user r4.R:nn:owner r4.R:nn:- r4.R:anb:user \
    r4.R:anb:owner r4.R:anb:- r4.R:abn:user r4.R:abn:owner r4.R:abn:- r4.P:an:user \
    r4.P:an:owner r4.P:an:- r4.P:nn:user r4.P:nn:owner r4.P:nn:- r4.P:abn:user r4.P:abn:owner \
    r4.P:abn:- r4.O:an:user r4.O:an:owner r4.O:an:- r4.O:nn:user r4.O:nn:owner r4.O:nn:- \
    r4.O:abn:user r4.O:abn:owner r4.O:abn:- r4.U:an:user r4.U:an:owner r4.U:an:- r4.U:nn:user \
    r4.U:nn:owner r4.U:nn:- r4.U:abn:user r4.U:abn:owner r4.U:abn:- r4.CF:ab:- r4.CF:an:- \
    r4.CF:nn:- r4.CF:anb:- r4.CF:abn:- r4.StmF:ab:user r4.StmF:ab:owner r4.StmF:ab:- \
    r4.StmF:an:- r4.StmF:nn:- r4.StmF:anb:user r4.StmF:anb:owner r4.StmF:anb:- r4.StmF:abn:- \
    r4.StrF:ab:user r4.StrF:ab:owner r4.StrF:ab:- r4.StrF:an:- r4.StrF:nn:- r4.StrF:anb:user \
    r4.StrF:anb:owner r4.StrF:anb:- r4.StrF:abn:- cf.StdCF:ab:- cf.StdCF:an:user \
    cf.StdCF:an:owner cf.StdCF:an:- cf.StdCF:nn:user cf.StdCF:nn:owner cf.StdCF:nn:- \
    cf.StdCF:anb:- cf.StdCF:abn:user cf.StdCF:abn:owner cf.StdCF:abn:- stdcf.CFM:ab:- \
    stdcf.CFM:an:- stdcf.CFM:nn:- stdcf.CFM:anb:- stdcf.CFM:abn:- stdcf.Length:ab:user \
    stdcf.Length:ab:owner stdcf.Length:anb:user stdcf.Length:anb:owner r3.Length:an:user \
    r3.Length:an:owner r3.Length:nn:user r3.Length:nn:owner r3.Length:abn:user \
    r3.Length:abn:owner r2.U:an:user r2.U:an:owner r2.U:an:- r2.U:nn:user r2.U:nn:owner \
    r2.U:nn:- r2.U:abn:user r2.U:abn:owner r2.U:abn:-";

#[test]
fn every_engine_reads_a_repeated_key_as_its_last_entry() {
    let rows = table();
    let at = |k: &str, s: &str, pw: &str| &rows[&row(k, s, pw)];
    let mut checked = 0;
    for (k, _, _) in KEYS {
        for s in repeats() {
            for pw in PASSWORDS {
                for (i, engine) in ENGINES.iter().enumerate() {
                    assert_eq!(
                        at(k, s, pw)[i],
                        at(k, &last(s), pw)[i],
                        "{engine} {k} {s} {pw}"
                    );
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 18 * 8 * 3 * 3);
    // Where an engine reads `a` and `b` alike, a null can still show its choice: with a
    // password mutool shows `cf.StdCF`'s `a` and `b` alike (`103`) but fails `n`, and so `an`.
    for pw in ["user", "owner"] {
        for (shape, want) in [("a", "103"), ("b", "103"), ("n", "x"), ("an", "x")] {
            assert_eq!(at("cf.StdCF", shape, pw)[1], want, "mutool {shape} {pw}");
        }
    }
    // Revision 2 compares all 32 bytes of `/U`: with either password every engine opens `a` and
    // refuses `b` (its last 16 bytes changed), so `ab` is refused and `ba` opened.
    for pw in ["user", "owner"] {
        for (shape, want) in [("a", "103"), ("b", "e"), ("ab", "e"), ("ba", "103")] {
            assert_eq!(
                at("r2.U", shape, pw),
                &[want; 3].map(String::from),
                "{shape} {pw}"
            );
        }
    }
    let mut distinguished = Vec::new();
    for (k, _, _) in KEYS {
        for pw in PASSWORDS {
            if at(k, "a", pw)
                .iter()
                .zip(at(k, "b", pw))
                .all(|(a, b)| a != b)
            {
                distinguished.push(format!("{k}:{pw}"));
            }
        }
    }
    assert_eq!(distinguished.join(" "), words(DISTINGUISHED));
    // There the first and last entries are told apart: `ab` never reads as `a`.
    for kp in DISTINGUISHED.split_whitespace() {
        let (k, pw) = kp.split_once(':').unwrap_or_default();
        for ((ab, a), engine) in at(k, "ab", pw).iter().zip(at(k, "a", pw)).zip(ENGINES) {
            assert_ne!(ab, a, "{engine} {kp}");
        }
    }
}

/// `text` with its words joined by one space.
fn words(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Where the engines read a repeat differently from each other, they read its last entry alone
/// so too: the split is on what that value means, never on which entry a repeat reads.
#[test]
fn the_engines_split_on_a_repeat_only_where_they_split_on_its_last_entry() {
    let rows = table();
    let mut split = Vec::new();
    for (k, _, _) in KEYS {
        for s in repeats() {
            for pw in PASSWORDS {
                let r = &rows[&row(k, s, pw)];
                if r.iter().any(|x| *x != r[0]) {
                    assert_eq!(r, &rows[&row(k, &last(s), pw)], "{k} {s} {pw}");
                    split.push(format!("{k}:{s}:{pw}"));
                }
            }
        }
    }
    assert_eq!(split.join(" "), words(SPLIT));
}

/// A lone null reads as no entry in every engine, row and password: the rows `-` and `n` read
/// alike everywhere.
#[test]
fn every_engine_reads_a_lone_null_as_no_entry() {
    let rows = table();
    let mut checked = 0;
    for (k, _, _) in KEYS {
        for pw in PASSWORDS {
            assert_eq!(rows[&row(k, "-", pw)], rows[&row(k, "n", pw)], "{k} {pw}");
            checked += 1;
        }
    }
    assert_eq!(checked, 18 * 3);
}

/// Byte-identical files (one `fnv`) have one reading per password in each engine, and the base
/// file (`a` of an `r4` key) reads as the script's controls read it: `103` with the user and
/// the owner password, `e` with none.
#[test]
fn identical_files_read_alike() {
    let rows = table();
    let mut by_file: BTreeMap<(String, String), &[String; 3]> = BTreeMap::new();
    let mut shared = 0;
    for ((k, s, pw), r) in &rows {
        if let Some(seen) = by_file.insert((fnv1a64(&build(k, s)), pw.clone()), r) {
            assert_eq!(seen, r, "{k} {s} {pw}");
            shared += 1;
        }
    }
    // The base file is the `a` row of every `r4`, `cf`, `stdcf` and `trailer` key but
    // `/EncryptMetadata` and `/EFF`, whose `-` row it is: 15 more rows. `r4.CF` `b` is also
    // `cf.StdCF` `b`: one more. Each with three passwords.
    assert_eq!(shared, 16 * 3);
    for (pw, want) in [("user", "103"), ("owner", "103"), ("-", "e")] {
        let want = [want; 3].map(String::from);
        assert_eq!(rows[&row("r4.U", "a", pw)], want, "{pw}");
    }
}

/// The keys (`<key>:<password>`) whose `a` and `b` files jpdf reads differently with that
/// password. Each `b` of a scheme or crypt filter key (`/Filter`, `/V`, `/R`, `/CF`, `/StmF`,
/// `/StrF`, `/EFF`, `/CF`'s `/StdCF`, `/StdCF`'s `/CFM` and `/Length`) is malformed or
/// unsupported to jpdf with every password. A `b` that changes the file key or the `/U` it is
/// checked against (`/P`, `/O`, `/U` of `r4` and `r2`, `/EncryptMetadata`, `r3`'s `/Length`,
/// `/ID`, `8 0 R`) reads unlike `a` only with a password: with none, both are
/// `PasswordRequired`.
const JPDF_DISTINGUISHED: &str = "\
    r4.Filter:user r4.Filter:owner r4.Filter:- r4.V:user r4.V:owner r4.V:- r4.R:user \
    r4.R:owner r4.R:- r4.P:user r4.P:owner r4.O:user r4.O:owner r4.U:user r4.U:owner \
    r4.EncryptMetadata:user r4.EncryptMetadata:owner r4.CF:user r4.CF:owner r4.CF:- \
    r4.StmF:user r4.StmF:owner r4.StmF:- r4.StrF:user r4.StrF:owner r4.StrF:- r4.EFF:user \
    r4.EFF:owner r4.EFF:- cf.StdCF:user cf.StdCF:owner cf.StdCF:- stdcf.CFM:user \
    stdcf.CFM:owner stdcf.CFM:- stdcf.Length:user stdcf.Length:owner stdcf.Length:- \
    r3.Length:user r3.Length:owner r2.U:user r2.U:owner trailer.ID:user trailer.ID:owner \
    trailer.Encrypt:user trailer.Encrypt:owner";

/// What jpdf reads for each of the one-entry files and passwords, or `*`.
fn like(key: &str, pw: &str, reading: &str) -> String {
    let same: String = ["-", "a", "b", "n"]
        .into_iter()
        .filter(|s| jpdf(&build(key, s), pw) == reading)
        .collect();
    if same.is_empty() {
        "*".to_owned()
    } else {
        same
    }
}

#[test]
fn jpdf_tells_a_from_b_on_the_keys_it_reads() {
    let mut distinguished = Vec::new();
    for (k, _, _) in KEYS {
        for pw in PASSWORDS {
            if jpdf(&build(k, "a"), pw) != jpdf(&build(k, "b"), pw) {
                distinguished.push(format!("{k}:{pw}"));
            }
        }
    }
    assert_eq!(distinguished.join(" "), words(JPDF_DISTINGUISHED));
}

/// jpdf's error for a repeat whose first entry is null (`na`, `nn`), with every password.
const NULL_FIRST: [(&str, &str); 17] = [
    (
        "r4.Filter",
        "malformed encryption dictionary: /Filter is not a name",
    ),
    ("r4.V", INTEGER),
    ("r4.R", INTEGER),
    ("r4.P", INTEGER),
    ("r4.O", "malformed encryption dictionary: /O not 32 bytes"),
    ("r4.U", "malformed encryption dictionary: /U not 32 bytes"),
    (
        "r4.EncryptMetadata",
        "malformed encryption dictionary: /EncryptMetadata is not a boolean",
    ),
    (
        "r4.CF",
        "malformed encryption dictionary: /CF is not a dictionary",
    ),
    (
        "cf.StdCF",
        "malformed encryption dictionary: a /CF entry is not a dictionary",
    ),
    ("r4.StmF", FILTER_NAME),
    ("r4.StrF", FILTER_NAME),
    ("r4.EFF", FILTER_NAME),
    (
        "stdcf.CFM",
        "malformed encryption dictionary: /CFM is not a name",
    ),
    (
        "stdcf.Length",
        "malformed encryption dictionary: crypt filter /Length is not an integer",
    ),
    ("r3.Length", INTEGER),
    ("r2.U", "malformed encryption dictionary: /U not 32 bytes"),
    (
        "trailer.ID",
        "not implemented: encrypted document without a first /ID string",
    ),
];
const INTEGER: &str = "malformed encryption dictionary: an integer entry is not an integer";
const FILTER_NAME: &str = "malformed encryption dictionary: /StmF, /StrF or /EFF is not a name";

/// jpdf reads a repeat today as `Dict::get` answers it, the first entry (#558, part 1's
/// finding for the other dictionaries):
/// - a first entry `a` or `b`: the repeat reads as the file with that entry alone;
/// - a first null (`na`, `nn`): `Dict::get` answers `Some(Null)`, which jpdf-crypt reads as a
///   value of the wrong type (`NULL_FIRST` pins each error), as no one-entry file reads (`*`);
///   `take_first_id` reads it as no `/ID`, as the `-` and `n` files read (`-n`);
/// - the trailer's `/Encrypt`: `XrefDocument::open` refuses every repeat, `aa` included, as
///   `Unsupported("duplicate /Encrypt key")`.
#[test]
fn jpdf_reads_a_repeated_key_as_its_first_entry_today() {
    let mut checked = 0;
    for (k, _, _) in KEYS {
        for s in repeats() {
            for pw in PASSWORDS {
                let reading = jpdf(&build(k, s), pw);
                let first = s.get(..1).unwrap_or_default();
                if k == "trailer.Encrypt" {
                    assert_eq!(
                        reading, "x not implemented: duplicate /Encrypt key",
                        "{s} {pw}"
                    );
                } else if first == "n" {
                    let error = NULL_FIRST
                        .iter()
                        .find(|(key, _)| *key == k)
                        .map(|(_, e)| *e)
                        .unwrap_or_default();
                    assert_eq!(reading, format!("x {error}"), "{k} {s} {pw}");
                    let want = if k == "trailer.ID" { "-n" } else { "*" };
                    assert_eq!(like(k, pw, &reading), want, "{k} {s} {pw}");
                } else {
                    assert_eq!(reading, jpdf(&build(k, first), pw), "{k} {s} {pw}");
                }
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 18 * 8 * 3);
}

/// Per key, how many of its 24 repeat rows (8 shapes, 3 passwords) jpdf reads unlike the file
/// with their last entry alone: the rows #976 changes on purpose. By
/// `jpdf_reads_a_repeated_key_as_its_first_entry_today`, a row reads like its last entry
/// alone exactly where its first entry's reading (a first null's, for `na` and `nn`) is the
/// last entry's.
const JPDF_UNLIKE_LAST: &str = "\
    r4.Filter=21 r4.V=21 r4.R=21 r4.P=18 r4.O=18 r4.U=18 r4.EncryptMetadata=12 r4.CF=21 \
    r4.StmF=15 r4.StrF=15 r4.EFF=15 cf.StdCF=21 stdcf.CFM=15 stdcf.Length=15 r3.Length=16 \
    r2.U=18 trailer.ID=15 trailer.Encrypt=24";

#[test]
fn jpdf_reads_these_repeat_rows_unlike_their_last_entry() {
    let mut counts = Vec::new();
    let mut total = 0;
    for (k, _, _) in KEYS {
        let mut n = 0;
        for s in repeats() {
            for pw in PASSWORDS {
                if jpdf(&build(k, s), pw) != jpdf(&build(k, &last(s)), pw) {
                    n += 1;
                }
            }
        }
        counts.push(format!("{k}={n}"));
        total += n;
    }
    assert_eq!(counts.join(" "), words(JPDF_UNLIKE_LAST));
    assert_eq!(total, 319);
}

/// PR #888's revision 5 and 6 rows for a key twice, recorded with their source (ADR 0033
/// Decision point 2) for #976 to read with this table: each row is a file name, the password,
/// then qpdf's and mutool's outcome.
const R56: &str = include_str!("engines/r56_repeats.txt");

/// The engines agree on every recorded row but `pdupwrong` (qpdf refuses `/P /Wrong` last,
/// mutool opens it with a warning). Both refuse exactly the rows whose last `/U` or `/O` is
/// `/Wrong` and open the others, as this table's last-entry reading has it.
#[test]
fn the_revision_5_and_6_rows_agree_but_pdupwrong() {
    let mut opened = Vec::new();
    let mut refused = Vec::new();
    let mut split = Vec::new();
    for line in R56.lines().filter(|l| !l.starts_with('#')) {
        let f: Vec<&str> = line.split('|').map(str::trim).collect();
        let [name_pw, q, m] = <[&str; 3]>::try_from(f).unwrap_or_default();
        let (name, pw) = name_pw.split_once(' ').unwrap_or_default();
        assert_eq!(pw.trim(), "user", "{line}");
        let q = q.strip_prefix("qpdf: ").unwrap_or_default();
        let m = m.strip_prefix("mutool: ").unwrap_or_default();
        match (q.starts_with("opens"), m.starts_with("opens")) {
            (true, true) => opened.push(name),
            (false, false) => {
                assert_eq!(q, "refuses", "{line}");
                assert!(m.starts_with("refuses: "), "{line}");
                refused.push(name);
            }
            _ => {
                // qpdf refuses `/P /Wrong` last; mutool opens it with a warning.
                assert_eq!((q, m), ("refuses", "opens (warns)"), "{line}");
                split.push(name);
            }
        }
    }
    assert_eq!(
        opened.join(" "),
        "udupright udupsame pdupsame lengthdup foodup u49dupright emnulldup cfreorder"
    );
    assert_eq!(refused.join(" "), "udupwrong odupwrong u49dupwrong");
    assert_eq!(split.join(" "), "pdupwrong");
}

/// jpdf's whole reading of each revision's base file and its `aa` repeat: the user password
/// unlocks it as `User`, the owner password as `Owner`, and with none a password is required.
/// The other tests compare readings with each other; this one pins them.
#[test]
fn jpdf_unlocks_the_base_files_by_password() {
    let mut checked = 0;
    for k in ["r4.U", "r3.Length", "r2.U"] {
        for s in ["a", "aa"] {
            for (pw, want) in [
                ("user", "User"),
                ("owner", "Owner"),
                ("-", "x a password is required"),
            ] {
                assert_eq!(jpdf(&build(k, s), pw), want, "{k} {s} {pw}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 18);
}
