//! The revision 5 and 6 tolerances against their engine table (P14; ADR 0033 Decision point 5;
//! specs/core/security-handler.md item 7).
//!
//! `tests/engines/r56_tolerances.tsv` is the output of `probe/r56.py probe`: one file per row,
//! a base vector of `VECTORS` (`r5`, `r6`, `r6empty`) with one entry of its encryption
//! dictionary changed (`variant`: the base's leading n bytes then zero bytes, a tail `n.00` or
//! `n.ff`, `-` for no entry, or an `/AESV3` `/Length` value), read with each password of its
//! base (`-`: none) by qpdf and mutool. A cell is `U` or `O` (who unlocked it, qpdf only) and
//! the file key's first 8 hex digits, or `o` (mutool opened it), with `,t` (the content stream
//! decrypts to the plain text), `,t!` (it doesn't) and `,w` (warnings); or `e` (a refused
//! password) or `x` (a refused dictionary). This test builds the same files (the `sha256` column
//! ties them) and checks:
//! - the table has exactly the script's rows, in its order;
//! - each row both engines open (`,t` where the stream is read, never `,t!`) is one jpdf opens
//!   (`XrefDocument::open`, then `unlock`) as qpdf does: the same password kind and file key,
//!   with the tolerance kinds its shape names (`kinds`); the rows at the parser's string
//!   limit and one byte under it are refused by the parser first (`LimitExceeded`; a limit
//!   comes before a tolerance, CONSTITUTION 4);
//! - each other row (refused by both, or split) is one jpdf opens and does not unlock.

use std::fmt::Write as _;

use jpdf_syntax::{EncryptedDocument, Limits, Opened, SyntaxError, XrefDocument};
use jpdf_traits::{Cipher, Direction, HashAlgorithm, Hasher, Padding};

use super::aesv3::VECTORS;
use super::*;
use crate::{MAX_AES_FIELD_BYTES, Scheme};

const TABLE: &str = include_str!("../../tests/engines/r56_tolerances.tsv");

/// The script's `STRING_LIMIT`, `TAILS`, `BASES`, `LENGTHS`, `PLAIN` and `IV`.
const STRING_LIMIT: usize = 32 << 20;
const TAILS: [usize; 4] = [1024, 8 << 20, STRING_LIMIT - 1, STRING_LIMIT];
const BASES: [(&str, &str); 3] = [
    ("r5", "user5 owner5 -"),
    ("r6", "user6 owner6 -"),
    ("r6empty", "- owner6e"),
];
const LENGTHS: &str = "- -2147483648 2147483647 2147483648 4294967295 4294967296 \
    -9223372036854775808 9223372036854775807 32.0 256.0 16.0 32.5 .5 0.0 -1.5 -2.0 40.9 41.0 47.9 \
    48.5 1023.0 1024.9 2147483647.0 2147483648.0 4294967296.0 /32 /Foo /41 /255 true false null \
    (32) (41) <20> <ff> [32] [41] [] <<>> <<@/Length@41>> 6@0@R";
const PLAIN: &[u8] = b"0 0 m 103 100 l S\n";
const IV: [u8; 16] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

/// The script's `rows()`: (base, key, variant).
fn rows() -> Vec<(&'static str, &'static str, String)> {
    let mut out = Vec::new();
    for base in ["r5", "r6"] {
        for key in ["O", "U"] {
            out.extend((0..67).map(|n| (base, key, n.to_string())));
            out.extend((49..67).map(|n| (base, key, format!("{n}.ff"))));
            for n in TAILS {
                out.extend(["00", "ff"].map(|f| (base, key, format!("{n}.{f}"))));
            }
        }
        for key in ["OE", "UE", "Perms"] {
            out.extend((0..34).map(|n| (base, key, n.to_string())));
            if key == "Perms" {
                out.extend((17..34).map(|n| (base, key, format!("{n}.ff"))));
            }
            out.push((base, key, "-".to_owned()));
        }
    }
    out.extend((-1..1025).map(|n| ("r6empty", "Length", n.to_string())));
    out.extend(
        LENGTHS
            .split_whitespace()
            .map(|t| ("r6empty", "Length", t.to_owned())),
    );
    out
}

/// A base vector's fields: `/R`, `/P`, `/EncryptMetadata`, then `/O`, `/U`, `/OE`, `/UE`,
/// `/Perms` and the file key.
struct Base {
    r: String,
    p: String,
    em: bool,
    fields: [(&'static str, Vec<u8>); 5],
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
        r: f[1].to_owned(),
        p: f[2].to_owned(),
        em: f[3] == "true",
        fields: [
            ("O", hex(f[4])),
            ("U", hex(f[5])),
            ("OE", hex(f[6])),
            ("UE", hex(f[7])),
            ("Perms", hex(f[8])),
        ],
        key: hex(f[9]),
    }
}

/// The script's `value`: the base's leading n bytes, then the fill byte (0 by default).
pub(super) fn value(base: &[u8], variant: &str) -> Vec<u8> {
    let (n, fill) = variant.split_once('.').unwrap_or((variant, "00"));
    let n: usize = n.parse().unwrap_or(0);
    let fill = if fill == "ff" { 0xFF } else { 0 };
    let mut v = base.get(..n.min(base.len())).unwrap_or(&[]).to_vec();
    v.resize(n, fill);
    v
}

/// The script's `lit`. Runs of bytes it writes as themselves are copied whole (the long
/// tails, in an unoptimized test build).
pub(super) fn lit(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len().saturating_add(2));
    out.push(b'(');
    for run in b.split_inclusive(|c| b"\\()\r\n".contains(c)) {
        let (last, head) = run.split_last().map_or((None, run), |(l, h)| (Some(*l), h));
        match last {
            Some(c @ (b'\\' | b'(' | b')')) => {
                out.extend_from_slice(head);
                out.extend([b'\\', c]);
            }
            Some(b'\r') => {
                out.extend_from_slice(head);
                out.extend(*b"\\r");
            }
            Some(b'\n') => {
                out.extend_from_slice(head);
                out.extend(*b"\\n");
            }
            _ => out.extend_from_slice(run),
        }
    }
    out.push(b')');
    out
}

/// The script's `build`: the row's file.
fn build(b: &Base, key: &str, variant: &str) -> Vec<u8> {
    let mut enc: Vec<u8> = format!(
        "<< /Filter /Standard /V 5 /R {} /Length 256 /P {}",
        b.r, b.p
    )
    .into_bytes();
    for (k, v) in &b.fields {
        let v = match (*k == key, variant) {
            (false, _) => lit(v),
            (true, "-") => continue,
            (true, _) => lit(&value(v, variant)),
        };
        enc.extend(format!(" /{k} ").bytes());
        enc.extend(v);
    }
    let length = if key == "Length" {
        variant.replace('@', " ")
    } else {
        "32".to_owned()
    };
    let length = match length.as_str() {
        "-" => String::new(),
        l => format!(" /Length {l}"),
    };
    let em = if b.em { "true" } else { "false" };
    enc.extend(
        format!(
            " /EncryptMetadata {em} /CF << /StdCF << /CFM /AESV3 /AuthEvent /DocOpen{length} \
             >> >> /StmF /StdCF /StrF /StdCF >>"
        )
        .bytes(),
    );
    let limits = jpdf_traits::DecodeLimits {
        max_output_bytes: 64,
        max_image_pixels: 0,
        max_image_dimension: 0,
        max_image_components: 0,
        max_working_bytes: 0,
        max_ops: 0,
    };
    let Ok(cipher) = OwnCrypto.aes_cbc(
        Direction::Encrypt,
        &b.key,
        &IV,
        PLAIN,
        Padding::Pkcs7,
        &limits,
    ) else {
        panic!("the content stream")
    };
    let mut stream = format!(
        "<< /Length {} >>\nstream\n",
        IV.len().saturating_add(cipher.len())
    )
    .into_bytes();
    stream.extend(IV);
    stream.extend(cipher);
    stream.extend(*b"\nendstream");
    let objs: [Vec<u8>; 6] = [
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [4 0 R] /Count 1 >>".to_vec(),
        enc,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 103 100] /Contents 5 0 R >>".to_vec(),
        stream,
        b"32".to_vec(),
    ];
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut xref = String::from("xref\n0 7\n0000000000 65535 f \n");
    for (i, o) in objs.iter().enumerate() {
        let _ = writeln!(xref, "{:010} 00000 n ", out.len());
        out.extend(format!("{} 0 obj\n", i.saturating_add(1)).bytes());
        out.extend(o);
        out.extend(*b"\nendobj\n");
    }
    let x = out.len();
    out.extend(xref.bytes());
    out.extend(
        format!(
            "trailer\n<< /Size 7 /Root 1 0 R /Encrypt 3 0 R /ID [<000102030405060708090a0b0c0d0e0f> \
             <000102030405060708090a0b0c0d0e0f>] >>\nstartxref\n{x}\n%%EOF\n"
        )
        .bytes(),
    );
    out
}

/// The script's `tie`: the first 16 hex digits of the file's SHA-256.
pub(super) fn tie(data: &[u8]) -> String {
    let Ok(d) = OwnCrypto.digest(HashAlgorithm::Sha256, data) else {
        panic!("SHA-256")
    };
    hex_of(&d, 8)
}

/// `d` with each reference among its values replaced by the object it resolves to, as the
/// open's caller passes it to `unlock` (ADR 0022 point 5; specs/core/security-handler.md item
/// 1: the open resolves exactly the references the dictionary names).
pub(super) fn direct(doc: &EncryptedDocument, v: &Object) -> Object {
    match v {
        Object::Ref(r) => doc.resolve(*r).map_or(Object::Null, |o| (*o).clone()),
        Object::Array(a) => Object::Array(a.iter().map(|o| direct(doc, o)).collect()),
        Object::Dict(d) => Object::Dict(Dict(
            d.0.iter()
                .map(|(k, o)| (k.clone(), direct(doc, o)))
                .collect(),
        )),
        o => o.clone(),
    }
}

/// The tolerance kinds a row's shape names: a `/O` or `/U` longer than 48 bytes, a 32-byte
/// `/O`, a `/Perms` that is not 16 bytes, an `/AESV3` `/Length` other than none, 32 or 256.
fn kinds(key: &str, variant: &str) -> Tolerances {
    let n: usize = variant
        .split('.')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0);
    let kind = match key {
        "O" | "U" if n > 48 => Some(Tolerance::PasswordFieldLong),
        "O" if n == 32 => Some(Tolerance::OwnerFieldShort),
        "Perms" if n != 16 => Some(Tolerance::PermsLength),
        // `null` is no entry (P22: `Dict::get` answers `None` for it), and `6 0 R` resolves
        // to 32.
        "Length" if !["-", "32", "256", "null", "6@0@R"].contains(&variant) => {
            Some(Tolerance::CryptFilterLength)
        }
        _ => None,
    };
    Tolerances::of(kind.as_slice())
}

/// A cell both engines' columns may hold (the script's vocabulary).
pub(super) fn cell_ok(cell: &str, qpdf: bool) -> bool {
    let mut parts = cell.split(',');
    let head = parts.next().unwrap_or_default();
    let head_ok = match head.split_once(':') {
        Some((who, key)) => {
            qpdf && ["U", "O"].contains(&who)
                && key.len() == 8
                && key.bytes().all(|b| b.is_ascii_hexdigit())
        }
        None => ["e", "x"].contains(&head) || (!qpdf && head == "o"),
    };
    let opens = head.contains(':') || head == "o";
    head_ok && parts.all(|p| opens && ["t", "t!", "w"].contains(&p))
}

/// What an unlock gave, for the memo: who, the key's first 8 hex digits and the tolerance kinds
/// of the handler's scheme (what the caller gets), or the error.
type Reading = Result<(Unlock, String, Tolerances), CryptError>;

/// The table's rows after its two header lines, checked against the script's rows in order.
fn table() -> Vec<[&'static str; 7]> {
    let mut lines = TABLE.lines();
    let versions = lines.next().unwrap_or_default();
    assert!(
        versions.starts_with("# qpdf version ") && versions.contains("; mutool version "),
        "{versions}"
    );
    assert_eq!(
        lines.next(),
        Some("base\tkey\tvariant\tpassword\tsha256\tqpdf\tmutool")
    );
    let rows: Vec<[&str; 7]> = lines
        .map(|l| <[&str; 7]>::try_from(l.split('\t').collect::<Vec<_>>()).unwrap_or_default())
        .collect();
    let want: Vec<(&str, &str, String, &str)> = rows_by_password();
    let got: Vec<(&str, &str, String, &str)> = rows
        .iter()
        .map(|f| (f[0], f[1], f[2].to_owned(), f[3]))
        .collect();
    assert_eq!(got, want, "the script's rows, in order");
    for f in &rows {
        assert!(cell_ok(f[5], true) && cell_ok(f[6], false), "{f:?}");
    }
    rows
}

/// `rows()` with each base's passwords.
fn rows_by_password() -> Vec<(&'static str, &'static str, String, &'static str)> {
    rows()
        .into_iter()
        .flat_map(|(b, k, v)| {
            let pws = BASES.iter().find(|(n, _)| *n == b).map_or("", |x| x.1);
            pws.split(' ').map(move |pw| (b, k, v.clone(), pw))
        })
        .collect()
}

/// Whether a row is an `/O` or `/U` tail of 8 MiB or more (the slow files, checked by their
/// own tests).
fn long_tail(key: &str, variant: &str) -> bool {
    let n = variant
        .split('.')
        .next()
        .and_then(|n| n.parse::<usize>().ok());
    ["O", "U"].contains(&key) && n.is_some_and(|n| n >= 8 << 20)
}

/// What `check` counted: rows, rows both engines open, rows the parser's limit stops, and
/// the tolerance kinds seen.
type Counts = (u32, u32, u32, Tolerances);

/// Checks the rows `select` picks (by base, key and variant): each reads as both engines agree,
/// opened (with qpdf's password kind and key, and the row's tolerance kinds) where both open
/// it, not unlocked anywhere else. The unlock is memoized by the scheme the dictionary reads to
/// (the rows' fields mostly read the same leading bytes), so each distinct one runs once; the
/// file is built and read for every row.
fn check(select: impl Fn(&str, &str, &str) -> bool) -> Counts {
    let limits = Limits::default();
    assert_eq!(limits.max_string_bytes_per_parse, STRING_LIMIT);
    assert_eq!(MAX_AES_FIELD_BYTES, STRING_LIMIT);
    let mut memo: Vec<(Scheme, &str, Reading)> = Vec::new();
    let mut file: Option<(String, Vec<u8>)> = None;
    let mut counts: Counts = (0, 0, 0, Tolerances::NONE);
    for row in table() {
        let [b, key, variant, pw, sha, q, m] = row;
        if !select(b, key, variant) {
            continue;
        }
        counts.0 = counts.0.saturating_add(1);
        let id = format!("{b} {key} {variant}");
        if file.as_ref().is_none_or(|(i, _)| *i != id) {
            let data = build(&base(b), key, variant);
            assert_eq!(tie(&data), sha, "the file of {id}");
            file = Some((id.clone(), data));
        }
        let data = file.as_ref().map_or(&[][..], |(_, d)| d.as_slice());
        let line = row.join(" ");
        let doc = match XrefDocument::open(data, &limits, Box::new(jpdf_syntax::NoDecoder)) {
            Ok(Opened::Encrypted(doc)) => doc,
            Ok(Opened::Plain(_)) => panic!("{line}: plain"),
            Err(e) => {
                // The parser's limit counts every string and name of the object, so the rows
                // at the limit and one byte under it stop there (ADR 0033 Decision point 5).
                let n = variant.split('.').next().unwrap_or_default();
                let at_limit = [STRING_LIMIT - 1, STRING_LIMIT].map(|l| l.to_string());
                assert!(at_limit.iter().any(|l| l == n), "{line}: {e}");
                let want = SyntaxError::LimitExceeded("string bytes in one object");
                assert_eq!(e, want, "{line}");
                counts.2 = counts.2.saturating_add(1);
                continue;
            }
        };
        let password = (pw != "-").then_some(pw);
        let Object::Dict(enc) = direct(&doc, &Object::Dict(doc.encryption().clone())) else {
            panic!("{line}")
        };
        let parsed = crate::dict::parse(&enc);
        let reading = match &parsed {
            Err(e) => Err(e.clone()),
            Ok(s) => {
                let bare = s.clone();
                match memo.iter().find(|(m, p, _)| *m == bare && *p == pw) {
                    Some((_, _, r)) => r.clone(),
                    None => {
                        let r = unlock(&enc, doc.first_id(), password, &OwnCrypto, &OwnCrypto).map(
                            |h| {
                                let kinds = h.scheme().tolerances;
                                (h.unlocked_by(), hex_of(h.file_key(), 4), kinds)
                            },
                        );
                        memo.push((bare, pw, r.clone()));
                        r
                    }
                }
            }
        };
        let both_open = q.contains(':') && m.starts_with('o') && !line.contains("t!");
        let text_read = key != "Length" || (q.contains(",t") && m.contains(",t"));
        if both_open && text_read {
            let who = if q.starts_with('O') {
                Unlock::Owner
            } else {
                Unlock::User
            };
            let qkey = q.get(2..10).unwrap_or_default();
            assert_eq!(qkey, hex_of(&base(b).key, 4), "{line}: qpdf's key");
            let tolerances = kinds(key, variant);
            assert_eq!(reading, Ok((who, qkey.to_owned(), tolerances)), "{line}");
            counts.1 = counts.1.saturating_add(1);
            counts.3 = counts.3.union(tolerances);
        } else {
            assert!(reading.is_err(), "{line}: {reading:?}");
        }
    }
    counts
}

pub(super) fn hex_of(b: &[u8], n: usize) -> String {
    b.iter().take(n).map(|b| format!("{b:02x}")).collect()
}

/// The table is the script's rows in its order, each cell in its vocabulary.
#[test]
fn table_has_the_scripts_rows() {
    assert_eq!(table().len(), 3984);
}

/// Every row but the long tails: the four kinds each appear, and the counts pin the rows.
#[test]
fn rows_read_as_the_engines_agree() {
    let (n, agreed, by_limit, seen) = check(|_, k, v| !long_tail(k, v));
    assert_eq!((n, agreed, by_limit), (3912, 924, 0));
    assert_eq!(
        seen.iter().collect::<Vec<_>>(),
        [
            Tolerance::PasswordFieldLong,
            Tolerance::OwnerFieldShort,
            Tolerance::PermsLength,
            Tolerance::CryptFilterLength
        ]
    );
}

/// The `/O` and `/U` tails of 8 MiB, one byte under the string limit and at it, each all 0
/// and all 0xFF: both engines open them all; jpdf opens the 8 MiB ones and its parser stops
/// the others. One test per base and key (each builds and reads its 32 MiB files).
fn tails(base: &str, key: &str) {
    let (n, agreed, by_limit, seen) = check(|b, k, v| b == base && k == key && long_tail(k, v));
    assert_eq!((n, agreed, by_limit), (18, 4, 12));
    assert_eq!(seen, Tolerances::of(&[Tolerance::PasswordFieldLong]));
}

#[test]
fn r5_o_tails_read_as_the_engines_agree() {
    tails("r5", "O");
}

#[test]
fn r5_u_tails_read_as_the_engines_agree() {
    tails("r5", "U");
}

#[test]
fn r6_o_tails_read_as_the_engines_agree() {
    tails("r6", "O");
}

#[test]
fn r6_u_tails_read_as_the_engines_agree() {
    tails("r6", "U");
}
