//! Revisions 2 to 4 against their engine table (P14; ADR 0025; specs/core/security-handler.md
//! item 7, #881).
//!
//! `tests/engines/r234.tsv` is the output of `probe/r234.py probe`: one file per row, a vector
//! of `VECTORS` (`r2`, `r3`, `r4rc4`, `r4aes`, and `r3l40`, `r3l40t`, `r3l48t`, the short keys
//! of Algorithm 3 step c) with one entry of its encryption dictionary changed (`variant`: `=`
//! for none, `/O` or `/U` as the vector's leading n bytes then zero bytes or `n.ff` then 0xFF
//! bytes, an `r3` `/P` spelling whose `/U` and content stream are recomputed from its low 32
//! bits, or a crypt filter `/Length` value, `@` for a space), read with each password of its
//! vector (`-`: none) by qpdf and mutool. The cells are `r56_table`'s. This test builds the same
//! files (the `sha256` column ties them) and checks:
//! - the table has exactly the script's rows, in its order;
//! - each row both engines open, and decrypt the content stream of to its plain text, is one
//!   jpdf opens (`XrefDocument::open`, then `unlock`) as qpdf does: the same password kind, the
//!   whole file key the content stream is encrypted with (qpdf's cell holds its first 4
//!   bytes), the row's tolerance kinds (`kinds`), and for a `/P` row its low 32 bits;
//! - each other row (refused by both, or split) is one jpdf does not unlock: a wrong password
//!   (`IncorrectPassword`, or `PasswordRequired` with none) when both engines open its file with
//!   another password, else a dictionary jpdf refuses (`Malformed` or `Unsupported` from reading
//!   it, before any password check).

use std::fmt::Write as _;

use jpdf_syntax::{Limits, Opened, XrefDocument};
use jpdf_traits::{Cipher, DecodeLimits, Direction, HashAlgorithm, Hasher, Padding};

use super::r56_table::{cell_ok, direct, hex_of, lit, tie, value};
use super::*;

const TABLE: &str = include_str!("../../tests/engines/r234.tsv");

/// The script's `BASES`, `PS`, `LENGTHS`, `PLAIN` and `IV`.
const BASES: [(&str, &str); 7] = [
    ("r2", "user2 owner2 -"),
    ("r3", "user3 owner3 -"),
    ("r4rc4", "user4 owner4 -"),
    ("r4aes", "user4a owner4a -"),
    ("r3l40", "user40 owner40 -"),
    ("r3l40t", "user40 owner40 -"),
    ("r3l48t", "user owner -"),
];
const PS: &str = "-4 4294967292 2147483647 2147483648 4294967295 -2147483648 -2147483649 \
    4294967296 8589934588 -4294967300 9223372036854775807 -9223372036854775808 1 1.5";
const LENGTHS: &str = "- -2147483648 2147483647 2147483648 4294967295 4294967296 \
    -9223372036854775808 9223372036854775807 16.0 128.0 5.0 16.5 128.5 .5 0.0 -1.0 /16 /128 \
    /Foo true false null (16) (128) <10> [16] [128] [] <<>> <<@/Length@128>> 6@0@R 5@0@R";
const PLAIN: &[u8] = b"0 0 m 103 100 l S\n";
const IV: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

/// The script's `rows()`: (base, key, variant).
fn rows() -> Vec<(&'static str, &'static str, String)> {
    let mut out: Vec<_> = BASES
        .iter()
        .map(|(b, _)| (*b, "-", "=".to_owned()))
        .collect();
    for base in ["r2", "r3", "r4rc4", "r4aes"] {
        for key in ["O", "U"] {
            out.extend((0..67).map(|n| (base, key, n.to_string())));
            out.extend((33..67).map(|n| (base, key, format!("{n}.ff"))));
        }
    }
    out.extend(PS.split(' ').map(|p| ("r3", "P", p.to_owned())));
    for base in ["r4rc4", "r4aes"] {
        out.extend((-1..1025).map(|n| (base, "Length", n.to_string())));
        out.extend(
            LENGTHS
                .split_whitespace()
                .map(|t| (base, "Length", t.to_owned())),
        );
    }
    out
}

/// A vector of `VECTORS`: `/V`, `/R`, `/Length`, `/CFM`, `/O`, `/U`, the first `/ID` element
/// and the file key.
struct Base {
    v: String,
    r: String,
    length: String,
    cfm: String,
    o: Vec<u8>,
    u: Vec<u8>,
    id: Vec<u8>,
    key: Vec<u8>,
}

fn base(name: &str) -> Base {
    let Some(f) = VECTORS
        .lines()
        .map(|l| l.split(' ').collect::<Vec<_>>())
        .find(|f| f[0] == name)
    else {
        panic!("{name}")
    };
    Base {
        v: f[1].to_owned(),
        r: f[2].to_owned(),
        length: f[3].to_owned(),
        cfm: f[4].to_owned(),
        o: hex(f[6]),
        u: hex(&f[7].replace('_', UPAD)),
        id: hex(f[8]),
        key: hex(f[9]),
    }
}

fn md5(parts: &[&[u8]]) -> Vec<u8> {
    let Ok(d) = OwnCrypto.digest(HashAlgorithm::Md5, &parts.concat()) else {
        panic!("MD5")
    };
    d
}

fn limits() -> DecodeLimits {
    DecodeLimits {
        max_output_bytes: 64,
        max_image_pixels: 0,
        max_image_dimension: 0,
        max_image_components: 0,
        max_working_bytes: 0,
        max_ops: 0,
    }
}

fn rc4(key: &[u8], data: &[u8]) -> Vec<u8> {
    let Ok(x) = OwnCrypto.rc4(key, data, &limits()) else {
        panic!("RC4")
    };
    x
}

/// The script's `file_key` and `user_field` for `r3` (`user3`, a 16-byte key): Algorithms 2
/// and 5 with `/P`'s low 32 bits.
fn forged(b: &Base, p: i64) -> (Vec<u8>, Vec<u8>) {
    let pw = [&b"user3"[..], &PAD_BYTES[..27]].concat();
    let low = u32::try_from(p & 0xFFFF_FFFF).unwrap_or_default();
    let mut d = md5(&[&pw, &b.o, &low.to_le_bytes(), &b.id]);
    for _ in 0..50 {
        d = md5(&[&d]);
    }
    let mut x = rc4(&d, &md5(&[&PAD_BYTES, &b.id]));
    for i in 1..20u8 {
        let k: Vec<u8> = d.iter().map(|c| c ^ i).collect();
        x = rc4(&k, &x);
    }
    x.extend(hex(UPAD));
    (d, x)
}

/// Algorithm 2 step (a)'s padding string.
const PAD_BYTES: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

/// The script's `build`: the row's file, and the key its content stream is encrypted with.
fn build(b: &Base, key: &str, variant: &str) -> (Vec<u8>, Vec<u8>) {
    let (mut o, mut u, mut p, mut k) = (b.o.clone(), b.u.clone(), "-4", b.key.clone());
    match key {
        "O" => o = value(&o, variant),
        "U" => u = value(&u, variant),
        "P" => {
            p = variant;
            if let Ok(n) = variant.parse::<i64>() {
                (k, u) = forged(b, n);
            }
        }
        _ => {}
    }
    let mut enc = format!(
        "<< /Filter /Standard /V {} /R {} /Length {} /P {p} /O ",
        b.v, b.r, b.length
    )
    .into_bytes();
    enc.extend(lit(&o));
    enc.extend(*b" /U ");
    enc.extend(lit(&u));
    if b.cfm != "-" {
        let length = if key == "Length" {
            variant.replace('@', " ")
        } else {
            "16".to_owned()
        };
        let length = match length.as_str() {
            "-" => String::new(),
            l => format!(" /Length {l}"),
        };
        enc.extend(
            format!(
                " /CF << /StdCF << /CFM /{} /AuthEvent /DocOpen{length} >> >> /StmF /StdCF \
                 /StrF /StdCF",
                b.cfm
            )
            .bytes(),
        );
    }
    enc.extend(*b" >>");
    // Algorithm 1: the object key of object 5, generation 0.
    let aes = b.cfm == "AESV2";
    let salt: &[u8] = if aes { b"sAlT" } else { b"" };
    let ok = md5(&[&k, &[5, 0, 0, 0, 0], salt]);
    let ok = ok.get(..k.len().saturating_add(5).min(16)).unwrap_or(&ok);
    let data = if aes {
        let Ok(c) = OwnCrypto.aes_cbc(
            Direction::Encrypt,
            ok,
            &IV,
            PLAIN,
            Padding::Pkcs7,
            &limits(),
        ) else {
            panic!("AES")
        };
        [&IV[..], &c].concat()
    } else {
        rc4(ok, PLAIN)
    };
    let mut stream = format!("<< /Length {} >>\nstream\n", data.len()).into_bytes();
    stream.extend(data);
    stream.extend(*b"\nendstream");
    let objs: [Vec<u8>; 6] = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec(),
        enc,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 103 100] /Contents 5 0 R >>".to_vec(),
        stream,
        b"16".to_vec(),
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut xref = String::from("xref\n0 7\n0000000000 65535 f \n");
    for (i, ob) in objs.iter().enumerate() {
        let _ = writeln!(xref, "{:010} 00000 n ", out.len());
        out.extend(format!("{} 0 obj\n", i.saturating_add(1)).bytes());
        out.extend(ob);
        out.extend(*b"\nendobj\n");
    }
    let x = out.len();
    out.extend(xref.bytes());
    let id = hex_of(&b.id, b.id.len());
    out.extend(
        format!(
            "trailer\n<< /Size 7 /Root 1 0 R /Encrypt 3 0 R /ID [<{id}> <{id}>] >>\n\
             startxref\n{x}\n%%EOF\n"
        )
        .bytes(),
    );
    (out, k)
}

/// The tolerance kinds a row's shape names: a revision 3 or 4 `/U` of 16 to 31 bytes, a crypt
/// filter `/Length` other than none and 16 (`null` is no entry, P22, and `6 0 R` resolves to
/// 16), a `/P` outside the signed 32-bit range.
fn kinds(b: &str, key: &str, variant: &str) -> Tolerances {
    let n: i64 = variant
        .split('.')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let kind = match key {
        "U" if b != "r2" && (16..32).contains(&n) && !variant.contains('.') => {
            Some(Tolerance::UserFieldShort)
        }
        "Length" if !["-", "16", "null", "6@0@R"].contains(&variant) => {
            Some(Tolerance::CryptFilterLength)
        }
        "P" if i32::try_from(n).is_err() => Some(Tolerance::PermissionsOutOfRange),
        _ => None,
    };
    Tolerances::of(kind.as_slice())
}

/// The table's rows after its two header lines, checked against the script's rows in order.
fn table() -> Vec<[&'static str; 7]> {
    let mut lines = TABLE.lines();
    let versions = lines.next().unwrap_or_default();
    assert!(
        versions.starts_with("# qpdf version 12.4.2; mutool version 1.28.6"),
        "{versions}"
    );
    assert_eq!(
        lines.next(),
        Some("base\tkey\tvariant\tpassword\tsha256\tqpdf\tmutool")
    );
    let read: Vec<[&str; 7]> = lines
        .map(|l| <[&str; 7]>::try_from(l.split('\t').collect::<Vec<_>>()).unwrap_or_default())
        .collect();
    let want: Vec<(&str, &str, String, &str)> = rows()
        .into_iter()
        .flat_map(|(b, k, v)| {
            let pws = BASES.iter().find(|(n, _)| *n == b).map_or("", |x| x.1);
            pws.split(' ').map(move |pw| (b, k, v.clone(), pw))
        })
        .collect();
    let got: Vec<(&str, &str, String, &str)> = read
        .iter()
        .map(|f| (f[0], f[1], f[2].to_owned(), f[3]))
        .collect();
    assert_eq!(got, want, "the script's rows, in order");
    for f in &read {
        assert!(cell_ok(f[5], true) && cell_ok(f[6], false), "{f:?}");
    }
    read
}

/// Rows, rows both engines open, and the tolerance kinds seen.
type Counts = (u32, u32, Tolerances);

/// Whether both engines open a row's file (with qpdf's key cell and the plain text).
fn both_open(q: &str, m: &str) -> bool {
    q.contains(':') && m.starts_with('o') && !q.contains("t!") && !m.contains("t!")
}

/// Checks every row: read as both engines agree.
fn check() -> Counts {
    let limits = Limits::default();
    let mut file: Option<(String, Vec<u8>, Vec<u8>)> = None;
    let mut counts: Counts = (0, 0, Tolerances::NONE);
    let rows = table();
    // The files (base, key, variant) both engines open with some password.
    let agreed: Vec<[&str; 3]> = rows
        .iter()
        .filter(|f| both_open(f[5], f[6]))
        .map(|f| [f[0], f[1], f[2]])
        .collect();
    for row in rows {
        let [b, key, variant, pw, sha, q, m] = row;
        counts.0 = counts.0.saturating_add(1);
        let id = format!("{b} {key} {variant}");
        if file.as_ref().is_none_or(|(i, _, _)| *i != id) {
            let (data, k) = build(&base(b), key, variant);
            assert_eq!(tie(&data), sha, "the file of {id}");
            file = Some((id.clone(), data, k));
        }
        let (data, file_key) = file
            .as_ref()
            .map_or((&[][..], &[][..]), |(_, d, k)| (d.as_slice(), k.as_slice()));
        let line = row.join(" ");
        let doc = match XrefDocument::open(data, &limits, Box::new(jpdf_syntax::NoDecoder)) {
            Ok(Opened::Encrypted(doc)) => doc,
            other => panic!("{line}: {:?}", other.err()),
        };
        let Object::Dict(enc) = direct(&doc, &Object::Dict(doc.encryption().clone())) else {
            panic!("{line}")
        };
        let password = (pw != "-").then_some(pw);
        let reading = unlock(&enc, doc.first_id(), password, &OwnCrypto, &OwnCrypto).map(|h| {
            let s = h.scheme();
            (
                h.unlocked_by(),
                hex_of(h.file_key(), 32),
                s.tolerances,
                s.permissions,
            )
        });
        if both_open(q, m) {
            let who = if q.starts_with('O') {
                Unlock::Owner
            } else {
                Unlock::User
            };
            let qkey = q.get(2..10).unwrap_or_default();
            assert_eq!(qkey, hex_of(file_key, 4), "{line}: qpdf's key");
            let tolerances = kinds(b, key, variant);
            let p = if key == "P" {
                variant.parse::<i64>().unwrap_or_default()
            } else {
                -4
            };
            let low = u32::try_from(p & 0xFFFF_FFFF).unwrap_or_default();
            // qpdf's cell holds the key's first 4 bytes; jpdf's whole key is the one the
            // file's content stream is encrypted with, which both engines decrypted.
            let whole = hex_of(file_key, 32);
            assert_eq!(reading, Ok((who, whole, tolerances, low)), "{line}");
            counts.1 = counts.1.saturating_add(1);
            counts.2 = counts.2.union(tolerances);
        } else if agreed.contains(&[b, key, variant]) {
            let want = if pw == "-" {
                CryptError::PasswordRequired
            } else {
                CryptError::IncorrectPassword
            };
            assert_eq!(reading, Err(want), "{line}");
        } else {
            let parsed = crate::dict::parse(&enc);
            assert!(
                matches!(
                    parsed,
                    Err(CryptError::Malformed(_) | CryptError::Unsupported(_))
                ),
                "{line}: {parsed:?}"
            );
        }
    }
    counts
}

/// The table is the script's rows in its order, each cell in its vocabulary.
#[test]
fn table_has_the_scripts_rows() {
    assert_eq!(table().len(), 8835);
}

/// Every row: the three kinds each appear, and the counts pin the rows.
#[test]
fn rows_read_as_the_engines_agree() {
    let (n, agreed, seen) = check();
    assert_eq!((n, agreed), (8835, 235));
    assert_eq!(
        seen.iter().collect::<Vec<_>>(),
        [
            Tolerance::PermissionsOutOfRange,
            Tolerance::CryptFilterLength,
            Tolerance::UserFieldShort,
        ]
    );
}
