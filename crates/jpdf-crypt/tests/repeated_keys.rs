//! #975 (part 2 of #739; P14, P22, ADR 0033 Decision point 2): a repeated key in the encryption
//! dictionary, its `/CF`, a `/CF` entry and the trailer entries `XrefDocument::open` selects
//! (`/Encrypt`, `/ID`), against the committed engine table.
//!
//! `tests/engines/repeated_keys.tsv` is the output of `tests/engines/repeated_keys.py`: for each
//! key jpdf-crypt reads for revisions 2 to 4 (a row key `<dictionary>.<key>`), each of part 1's
//! repeat shapes (`-` no entry, then one letter per entry in file order: `a` and `b` the key's
//! two values, `n` null) and each password (`user`, `owner`, `-` none), how qpdf, mutool and
//! pdfinfo read the file: its page widths, `e` (the password is refused) or `x` (an error).
//! Each file's page tree is in an object stream encrypted under the base dictionary's file key
//! and crypt filter (#1092), so an engine shows the page only where it decrypts that stream as
//! the passwords' `a` values say.
//! This test builds the same files from the same texts (the `fnv` column ties them) and checks,
//! as part 1's crates/jpdf-cos/tests/repeated_keys.rs does:
//! - the table has exactly this test's rows, each tied to its file;
//! - each engine reads every file whose key has two or more entries, with each password, as it
//!   reads the file with the last entry alone (null included); `DISTINGUISHED` names the keys
//!   where that tells the last entry from the first in every engine; no repeat row splits the
//!   engines unless its last entry alone splits them the same way (`SPLIT`);
//! - jpdf (`XrefDocument::open`, then `jpdf_crypt::unlock` with the password) unlocks the base
//!   files as the password says (which password, and the stream and string crypt filters),
//!   tells `a` from `b` on the keys `JPDF_DISTINGUISHED` names, and
//!   reads each repeat as the file with its last entry alone (`Dict::get`'s rule since part 3,
//!   #976);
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
const STDCF: &str = "<< /CFM /AESV2 /Length 16 >>";
const CF: &str = "<< /StdCF << /CFM /AESV2 /Length 16 >> >>";
/// The `b` of `cf.StdCF` and `r4.CF`: the `/StdCF` crypt filter as RC4.
const STDCF_RC4: &str = "<< /CFM /V2 /Length 16 >>";
const CF_RC4: &str = "<< /StdCF << /CFM /V2 /Length 16 >> >>";

/// The object stream (object 4) holding the page tree (objects 2 and 3), encrypted with each
/// dictionary's `a` file key by ISO 32000-2 §7.6.3.2 Algorithm 1, as the script prints them
/// to stderr (`OBJSTM`): `r4` AES-128-CBC (`/AESV2`; its first 16 bytes are the IV), `r3` RC4
/// with a 16-byte file key, `r2` RC4 with a 5-byte file key (each through Algorithm 1's
/// object key: 16 and 10 bytes). The `fnv` column ties them to the table.
const OBJSTM_R4: &str = "5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a11e5b66cbcce698fd5885bf80534631527946fbe7d3ef342d7be4e0470266086cfa715a6a9c0d19590bc5bb400e98fbd9ea2eaa8781bdd521335698f9681fa898169b0fa7e2586cc4904bc5e7a23902c39a5b8dec65085c18b3f94ca4c229a2128dbf2d31e298d9899eb883bc4dc127c";
const OBJSTM_R3: &str = "f331be8d89fcb3545a36ae3ed3276bbeec8604f713ae68c62610e0f631db6cdd37d9a42302c8e338c90855ee24020cd7f5083c4683c1a29f51c9f17204a92ddecaf7444790831dba4fcebc4e7f8bb77a22c4273236af7bb019b35d7b5a02edbd0316aff10d5678a15a1d";
const OBJSTM_R2: &str = "921da6f7421ac3c5f8423f8ec10442d305cc6d7b71e9dc6e4371bfc50187287baec5e2fa00e452e1c6885f3b347d83c4f5c59d3d7c73ec29232952bd8f3b31cc98beb33f8e8431156ccb1fc248d7d869bb80ab47d18b4b3d5beedc202883b98e1cac8c83922b91e3bbbd";
/// The object stream's header length (`/First`): `2 0 3 42` and a newline.
const OBJSTM_FIRST: usize = 9;

/// The script's `KEYS`: the row key and the key's two values.
const KEYS: [(&str, &str, &str); 18] = [
    ("r4.Filter", "/Standard", "/Foo"),
    ("r4.V", "4", "2"),
    ("r4.R", "4", "2"),
    ("r4.P", "-4", "-8"),
    ("r4.O", O16, O_WRONG),
    ("r4.U", U16, U_WRONG),
    ("r4.EncryptMetadata", "true", "false"),
    ("r4.CF", CF, CF_RC4),
    ("r4.StmF", "/StdCF", "/Identity"),
    ("r4.StrF", "/StdCF", "/Foo"),
    ("r4.EFF", "/StdCF", "/Foo"),
    ("cf.StdCF", STDCF, STDCF_RC4),
    ("stdcf.CFM", "/AESV2", "/None"),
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
        "stdcf" => vec![("CFM", "/AESV2"), ("Length", "16")],
        // The cross-reference stream's dictionary (object 10): 11 rows of 7 bytes.
        _ => vec![
            ("Type", "/XRef"),
            ("Size", "11"),
            ("W", "[1 4 2]"),
            ("Root", "1 0 R"),
            ("Encrypt", "9 0 R"),
            ("ID", ID0),
            ("Length", "77"),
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
    let stream = hex(match where_ {
        "r3" => OBJSTM_R3,
        "r2" => OBJSTM_R2,
        _ => OBJSTM_R4,
    });
    let mut objstm = format!(
        "<< /Type /ObjStm /N 2 /First {OBJSTM_FIRST} /Length {} >>\nstream\n",
        stream.len()
    )
    .into_bytes();
    objstm.extend_from_slice(&stream);
    objstm.extend_from_slice(b"\nendstream");
    let objs: [(u32, Vec<u8>); 4] = [
        (1, b"<< /Type /Catalog /Pages 2 0 R >>".to_vec()),
        (4, objstm),
        (8, dict_text(&wrong_u, None, &[]).into_bytes()),
        (9, encrypt.into_bytes()),
    ];
    let mut data = b"%PDF-1.7\n".to_vec();
    let mut offs = BTreeMap::new();
    for (n, body) in &objs {
        offs.insert(*n, data.len());
        data.extend_from_slice(format!("{n} 0 obj\n").as_bytes());
        data.extend_from_slice(body);
        data.extend_from_slice(b"\nendobj\n");
    }
    let at = data.len();
    offs.insert(10, at);
    // ISO 32000-2 §7.5.8.3: `/W [1 4 2]`; objects 2 and 3 are entries 0 and 1 of object 4.
    let mut rows = Vec::new();
    for n in 0..11_u32 {
        let (kind, field, gen_or_index): (u8, usize, u16) = match (n, offs.get(&n)) {
            (2, _) => (2, 4, 0),
            (3, _) => (2, 4, 1),
            (_, Some(off)) => (1, *off, 0),
            (0, None) => (0, 0, 65535),
            _ => (0, 0, 0),
        };
        rows.extend_from_slice(&[kind]);
        rows.extend_from_slice(&u32::try_from(field).unwrap_or(u32::MAX).to_be_bytes());
        rows.extend_from_slice(&gen_or_index.to_be_bytes());
    }
    let trailer = text("trailer");
    data.extend_from_slice(format!("10 0 obj\n{trailer}\nstream\n").as_bytes());
    data.extend_from_slice(&rows);
    data.extend_from_slice(format!("\nendstream\nendobj\nstartxref\n{at}\n%%EOF\n").as_bytes());
    data
}

/// The bytes of a hex constant (two lowercase digits per byte).
fn hex(text: &str) -> Vec<u8> {
    assert!(
        text.len().is_multiple_of(2)
            && text
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)),
        "not lowercase hex of whole bytes: {text}"
    );
    text.as_bytes()
        .chunks(2)
        .map(|pair| {
            let text = std::str::from_utf8(pair).unwrap_or_default();
            u8::from_str_radix(text, 16).unwrap_or_default()
        })
        .collect()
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
        Ok(handler) => {
            let scheme = handler.scheme();
            format!(
                "{:?} streams {:?} strings {:?}",
                handler.unlocked_by(),
                scheme.streams,
                scheme.strings
            )
        }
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
/// With a password, the page tree's encrypted object stream (#1092) tells `a` from `b` in all
/// three on every key but four: all three show the page of `/EFF /Foo` (the file has no
/// embedded file), and qpdf that of `/StrF /Foo` (no string is encrypted), `/CFM /None` and a
/// `/StdCF` `/Length 5`.
const DISTINGUISHED: &str = "\
    r4.Filter:user r4.Filter:owner r4.Filter:- r4.V:user r4.V:owner r4.R:user r4.R:owner \
    r4.P:user r4.P:owner r4.O:user r4.O:owner r4.U:user r4.U:owner r4.EncryptMetadata:user \
    r4.EncryptMetadata:owner r4.CF:user r4.CF:owner r4.StmF:user r4.StmF:owner cf.StdCF:user \
    cf.StdCF:owner r3.Length:user r3.Length:owner r2.U:user r2.U:owner trailer.ID:user \
    trailer.ID:owner trailer.Encrypt:user trailer.Encrypt:owner";

/// The repeat rows (`<key>:<shape>:<password>`) the engines read differently from each other.
const SPLIT: &str = "\
    r4.V:ab:- r4.V:an:user r4.V:an:owner r4.V:an:- r4.V:nn:user r4.V:nn:owner r4.V:nn:- \
    r4.V:anb:- r4.V:abn:user r4.V:abn:owner r4.V:abn:- r4.R:ab:user r4.R:ab:owner r4.R:ab:- \
    r4.R:an:user r4.R:an:owner r4.R:an:- r4.R:nn:user r4.R:nn:owner r4.R:nn:- r4.R:anb:user \
    r4.R:anb:owner r4.R:anb:- r4.R:abn:user r4.R:abn:owner r4.R:abn:- r4.P:an:user r4.P:an:owner \
    r4.P:an:- r4.P:nn:user r4.P:nn:owner r4.P:nn:- r4.P:abn:user r4.P:abn:owner r4.P:abn:- \
    r4.CF:an:user r4.CF:an:owner r4.CF:an:- r4.CF:nn:user r4.CF:nn:owner r4.CF:nn:- \
    r4.CF:abn:user r4.CF:abn:owner r4.CF:abn:- r4.StmF:ab:- r4.StmF:an:- r4.StmF:nn:- \
    r4.StmF:anb:- r4.StmF:abn:- r4.StrF:ab:user r4.StrF:ab:owner r4.StrF:ab:- r4.StrF:an:user \
    r4.StrF:an:owner r4.StrF:an:- r4.StrF:nn:user r4.StrF:nn:owner r4.StrF:nn:- r4.StrF:anb:user \
    r4.StrF:anb:owner r4.StrF:anb:- r4.StrF:abn:user r4.StrF:abn:owner r4.StrF:abn:- \
    cf.StdCF:an:user cf.StdCF:an:owner cf.StdCF:an:- cf.StdCF:nn:user cf.StdCF:nn:owner \
    cf.StdCF:nn:- cf.StdCF:abn:user cf.StdCF:abn:owner cf.StdCF:abn:- stdcf.CFM:ab:user \
    stdcf.CFM:ab:owner stdcf.CFM:ab:- stdcf.CFM:an:- stdcf.CFM:nn:- stdcf.CFM:anb:user \
    stdcf.CFM:anb:owner stdcf.CFM:anb:- stdcf.CFM:abn:- stdcf.Length:ab:user \
    stdcf.Length:ab:owner stdcf.Length:anb:user stdcf.Length:anb:owner r3.Length:an:user \
    r3.Length:an:owner r3.Length:nn:user r3.Length:nn:owner r3.Length:abn:user \
    r3.Length:abn:owner";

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
    // password qpdf shows `stdcf.CFM`'s `a` (`/AESV2`) and `b` (`/None`) alike (`103`) but
    // fails `n` (a `/StdCF` with no `/CFM`), and so `an`.
    for pw in ["user", "owner"] {
        for (shape, want) in [("a", "103"), ("b", "103"), ("n", "x"), ("an", "x")] {
            assert_eq!(at("stdcf.CFM", shape, pw)[0], want, "qpdf {shape} {pw}");
        }
    }
    // mutool shows no page of a `/StdCF` that is null or missing, alone or last: the rows of
    // `cf.StdCF` with no entry or a null last read `x` with a password, as its `b` (RC4) does,
    // and `ba` reads as `a`.
    for pw in ["user", "owner"] {
        for (shape, want) in "a:103 b:x -:x n:x an:x nn:x abn:x ba:103"
            .split_whitespace()
            .filter_map(|sw| sw.split_once(':'))
        {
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
/// password. The `b` of `/Filter`, `/V`, `/R`, `/StrF`, `/EFF` and `/StdCF`'s `/Length` is
/// malformed or unsupported to jpdf with every password. A `b` that names another crypt
/// filter jpdf supports (`/CF` and its `/StdCF` as RC4, `/StmF /Identity`, `/CFM /None`)
/// unlocks with a password, to other filters in jpdf's reading, and needs a password with
/// none, as `a` does. A `b` that changes the file key or the `/U` it is checked against (`/P`,
/// `/O`, `/U` of `r4` and `r2`, `/EncryptMetadata`, `r3`'s `/Length`, `/ID`, `8 0 R`) reads
/// unlike `a` only with a password: with none, both are `PasswordRequired`.
const JPDF_DISTINGUISHED: &str = "\
    r4.Filter:user r4.Filter:owner r4.Filter:- r4.V:user r4.V:owner r4.V:- r4.R:user r4.R:owner \
    r4.R:- r4.P:user r4.P:owner r4.O:user r4.O:owner r4.U:user r4.U:owner \
    r4.EncryptMetadata:user r4.EncryptMetadata:owner r4.CF:user r4.CF:owner r4.StmF:user \
    r4.StmF:owner r4.StrF:user r4.StrF:owner r4.StrF:- r4.EFF:user r4.EFF:owner r4.EFF:- \
    cf.StdCF:user cf.StdCF:owner stdcf.CFM:user stdcf.CFM:owner stdcf.Length:user \
    stdcf.Length:owner stdcf.Length:- r3.Length:user r3.Length:owner r2.U:user r2.U:owner \
    trailer.ID:user trailer.ID:owner trailer.Encrypt:user trailer.Encrypt:owner";

/// jpdf's whole reading of the `b` files that name another supported crypt filter, and of
/// their `ab` and `ba` repeats, with the user and the owner password (each unlocking as
/// itself): `ab` takes `b`'s filters, `ba` `a`'s
/// (`/AESV2` for both), where every engine shows `a`'s page and none `b`'s
/// (`DISTINGUISHED`; `stdcf.CFM`, which qpdf shows with either, aside).
#[test]
fn jpdf_reads_the_crypt_filter_of_the_last_entry() {
    let aes = "streams AesV2 strings AesV2";
    let mut checked = 0;
    for (k, b) in [
        ("r4.CF", "streams Rc4 strings Rc4"),
        ("cf.StdCF", "streams Rc4 strings Rc4"),
        ("stdcf.CFM", "streams Identity strings Identity"),
        ("r4.StmF", "streams Identity strings AesV2"),
    ] {
        for (pw, by) in [("user", "User"), ("owner", "Owner")] {
            for (s, filters) in [("a", aes), ("b", b), ("ab", b), ("ba", aes)] {
                assert_eq!(
                    jpdf(&build(k, s), pw),
                    format!("{by} {filters}"),
                    "{k} {s} {pw}"
                );
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 4 * 2 * 4);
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

/// P22's rule (#976): jpdf reads every repeat row, with each password, as the file with its last
/// entry alone, as each engine does (`every_engine_reads_a_repeated_key_as_its_last_entry`).
/// Before #976, 319 of the 432 rows read otherwise: `Dict::get` answered the first entry (a
/// first null as `Some(Null)`, which jpdf-crypt refused as a value of the wrong type), and
/// `XrefDocument::open` refused every repeated trailer `/Encrypt` as
/// `Unsupported("duplicate /Encrypt key")`, `aa` included. On the keys `JPDF_DISTINGUISHED`
/// names, the last entry is told from the first: `r2.U:ab`, which every engine refuses with
/// both passwords, is refused (`b`'s `/U` doesn't match), and `r2.U:ba` unlocks.
#[test]
fn jpdf_reads_a_repeated_key_as_its_last_entry() {
    let mut differ = Vec::new();
    let mut checked = 0;
    for (k, _, _) in KEYS {
        for s in repeats() {
            for pw in PASSWORDS {
                if jpdf(&build(k, s), pw) != jpdf(&build(k, &last(s)), pw) {
                    differ.push(format!("{k}:{s}:{pw}"));
                }
                checked += 1;
            }
        }
    }
    assert_eq!(differ, Vec::<String>::new());
    assert_eq!(checked, 18 * 8 * 3);
    for pw in ["user", "owner"] {
        assert_eq!(
            jpdf(&build("r2.U", "ab"), pw),
            "x incorrect password",
            "{pw}"
        );
        assert_eq!(
            jpdf(&build("r2.U", "ba"), pw),
            jpdf(&build("r2.U", "a"), pw)
        );
    }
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
/// unlocks it as `User`, the owner password as `Owner`, with the crypt filters the script
/// encrypted the object stream with (`r4`'s `/StdCF` is `/AESV2`, revisions 2 and 3 are RC4),
/// and with none a password is required. The other tests compare readings with each other;
/// this one pins them.
#[test]
fn jpdf_unlocks_the_base_files_by_password() {
    let mut checked = 0;
    for (k, filter) in [("r4.U", "AesV2"), ("r3.Length", "Rc4"), ("r2.U", "Rc4")] {
        for s in ["a", "aa"] {
            for (pw, want) in [
                ("user", format!("User streams {filter} strings {filter}")),
                ("owner", format!("Owner streams {filter} strings {filter}")),
                ("-", "x a password is required".to_owned()),
            ] {
                assert_eq!(jpdf(&build(k, s), pw), want, "{k} {s} {pw}");
                checked += 1;
            }
        }
    }
    assert_eq!(checked, 18);
}
