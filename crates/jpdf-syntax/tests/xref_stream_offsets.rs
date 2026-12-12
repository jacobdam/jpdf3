//! #1027, ADR 0025 points 2 to 4: two cross-reference stream readings against the committed
//! engine table, `tests/engines/xref_stream_offsets.tsv` (the output of
//! `tests/engines/xref_stream_offsets.py`, whose docstring describes the file each row reads).
//!
//! The page (object 3) is 11 wide through the stream section and 99 wide from a scan for
//! `N G obj` that keeps the last definition (a repair: qpdf's, mutool's, or the rebuild's,
//! specs/core/rebuild.md). The reader is checked against the table, not against its own rule:
//! - `prefix` rows: where qpdf and mutool both read the page through the section, the reader
//!   does too, noting `OffsetBeforeToken` when the offset is before the header's first byte;
//!   everywhere else it doesn't (a rebuild at `startxref` and `/Prev`, `XRefStmIgnored` at
//!   `/XRefStm`), but for the rows of [`header_number`] (#1499), right at a header;
//! - `length` rows: an indirect `/Length` reads exactly as no `/Length` (the `absent` row of
//!   its kind) where qpdf and mutool agree, and is `Unsupported` (so `XRefStmIgnored`) at
//!   `/XRefStm`, where they don't. The direct rows are controls, read where both engines read
//!   them and refused (a rebuild, or `XRefStmIgnored`) where they split (#1500).
//!
//! Every row is the script's input in its order, and the agreed counts are pinned.

use jpdf_syntax::{Limits, ObjRef, Object, Recovery, SyntaxError, Tolerance, XrefDocument};

const TABLE: &str = include_str!("engines/xref_stream_offsets.tsv");

/// Six records of `/W [1 4 1]`.
const DATA_LEN: usize = 36;

/// The `/Length` text (`None`: no key) and object 4's body of each length name, as in the
/// script's `LENGTHS`.
fn length(name: &str) -> Option<(Option<String>, String)> {
    let n = DATA_LEN;
    let direct = |v: String| Some((Some(v), "0".to_owned()));
    let four = |v: String| Some((Some("4 0 R".to_owned()), v));
    let other = |r: &str| Some((Some(r.to_owned()), n.to_string()));
    match name {
        "direct" => direct(n.to_string()),
        "absent" => Some((None, "0".to_owned())),
        "direct-short" => direct((n - 1).to_string()),
        "direct-name" => direct("/L".to_owned()),
        "ref" => four(n.to_string()),
        "ref-short" => four((n - 1).to_string()),
        "ref-over" => four((n + 1).to_string()),
        "ref-past-end" => four("100000".to_owned()),
        "ref-zero" => four("0".to_owned()),
        "ref-negative" => four("-1".to_owned()),
        "ref-real" => four(format!("{n}.0")),
        "ref-name" => four("/L".to_owned()),
        "ref-null" => four("null".to_owned()),
        "ref-ref" => four("6 0 R".to_owned()),
        "ref-free" => four("free".to_owned()),
        "ref-missing" => other("9 0 R"),
        "ref-gen" => other("4 1 R"),
        "ref-self" => other("5 0 R"),
        _ => None,
    }
}

/// The script's `CLASSES`: one byte of each class of its sweep, in its order.
const CLASSES: [u8; 13] = [
    0x00, 0x09, 0x0A, 0x0C, 0x0D, 0x20, 0x0B, 0x31, 0x2B, 0x2D, 0x30, 0x25, 0x61,
];

/// The script's `LENGTHS` names, in its order.
const LENGTHS: &str = "direct absent direct-short direct-name ref ref-short ref-over \
    ref-past-end ref-zero ref-negative ref-real ref-name ref-null ref-ref ref-free \
    ref-missing ref-gen ref-self";

/// The script's `rows()`: `(part, kind, prefix, length)` of every row, in table order, so a
/// table that drops, repeats or reorders an input fails (S1.8 of PR #1498).
fn inputs() -> Vec<(&'static str, &'static str, Vec<u8>, &'static str)> {
    let kinds = ["startxref", "prev", "xrefstm"];
    let mut out = Vec::new();
    for kind in kinds {
        for b in 0..=255u8 {
            out.push(("prefix", kind, vec![b], "direct"));
        }
    }
    let mut seqs: Vec<Vec<u8>> = vec![Vec::new()];
    let mut last: Vec<Vec<u8>> = vec![Vec::new()];
    for _ in 0..3 {
        let next: Vec<Vec<u8>> = last
            .iter()
            .flat_map(|s| CLASSES.iter().map(move |c| [&s[..], &[*c]].concat()))
            .collect();
        seqs.extend(next.iter().cloned());
        last = next;
    }
    for kind in kinds {
        for lead in [&b""[..], b"        "] {
            for s in &seqs {
                out.push(("prefix", kind, [lead, &s[..]].concat(), "direct"));
            }
        }
    }
    for kind in kinds {
        for name in LENGTHS.split_whitespace() {
            out.push(("length", kind, Vec::new(), name));
        }
    }
    out
}

/// Whether the offset is right at a header whose object number is another integer than 5
/// (`+5`, `15`, `-5`, `1115`: a sign or a nonzero digit before the `5`, no white space before
/// it; leading zeros keep it 5). mutool repairs every such file; qpdf reads some through the
/// section (`15`, `+5`) and repairs others (`-5`, `1115`), so on some rows both repair. The
/// reader reads them all through it, as at the offset itself it compares the number with
/// nothing, as before #1027. Filed as #1499; not #1027's reading. Past white space the reader
/// reads a section only if its records list the header's number (R1.1 of PR #1498), so those
/// rows follow the table like any other.
fn header_number(prefix: &[u8]) -> bool {
    let Some((first, rest)) = prefix.split_first() else {
        return false;
    };
    b"+-0123456789".contains(first)
        && rest.iter().all(u8::is_ascii_digit)
        && prefix.iter().any(|b| *b != b'0')
}

/// One record of `/W [1 4 1]`.
fn rec(kind: u8, a: usize, b: u8) -> Vec<u8> {
    let a = u32::try_from(a).unwrap_or(u32::MAX).to_be_bytes();
    [&[kind][..], &a, &[b]].concat()
}

fn obj(out: &mut Vec<u8>, n: u32, body: &str) -> usize {
    let at = out.len();
    out.extend(format!("{n} 0 obj\n{body}\nendobj\n").bytes());
    at
}

/// The script's `build`: the file for one row.
fn build(kind: &str, prefix: &[u8], length: Option<&str>, four: &str) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = obj(&mut out, 1, "<< /Type /Catalog /Pages 2 0 R >>");
    let two = obj(&mut out, 2, "<< /Type /Pages /Kids [3 0 R] /Count 1 >>");
    let page = |w: u32| format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {w} {w}] >>");
    let three = obj(&mut out, 3, &page(11));
    let four_at = obj(&mut out, 4, &four.replace("free", &DATA_LEN.to_string()));
    obj(&mut out, 3, &page(99));
    let stream_at = out.len();
    let at = stream_at.saturating_add(prefix.len());
    let four_rec = if four == "free" {
        rec(0, 0, 0)
    } else {
        rec(1, four_at, 0)
    };
    let data = [
        four_rec,
        rec(1, at, 0),
        rec(0, 0, 255),
        rec(1, one, 0),
        rec(1, two, 0),
        rec(1, three, 0),
    ]
    .concat();
    let root = if kind == "xrefstm" {
        ""
    } else {
        " /Root 1 0 R"
    };
    let length = length.map_or(String::new(), |l| format!(" /Length {l}"));
    out.extend(prefix);
    let dict = format!("/Type /XRef /Size 6 /W [1 4 1] /Index [4 2 0 4]{root}{length}");
    out.extend(format!("5 0 obj\n<< {dict} >>\nstream\n").bytes());
    out.extend(&data);
    out.extend(b"\nendstream\nendobj\n");
    let tail = |out: &mut Vec<u8>, at: usize| {
        out.extend(format!("startxref\n{at}\n%%EOF\n").bytes());
    };
    match kind {
        "startxref" => tail(&mut out, stream_at),
        "prev" => {
            tail(&mut out, stream_at);
            let six = obj(&mut out, 6, "(six)");
            let table = out.len();
            out.extend(format!("xref\n6 1\n{six:010} 00000 n \n").bytes());
            let trailer = format!("<< /Size 7 /Root 1 0 R /Prev {stream_at} >>");
            out.extend(format!("trailer\n{trailer}\n").bytes());
            tail(&mut out, table);
        }
        _ => {
            let table = out.len();
            out.extend(b"xref\n0 3\n0000000000 65535 f \n");
            out.extend(format!("{one:010} 00000 n \n{two:010} 00000 n \n").bytes());
            let trailer = format!("<< /Size 6 /Root 1 0 R /XRefStm {stream_at} >>");
            out.extend(format!("trailer\n{trailer}\n").bytes());
            tail(&mut out, table);
        }
    }
    out
}

fn fnv1a64(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in data {
        h = (h ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3);
    }
    format!("{h:016x}")
}

/// Whether object 5, the cross-reference stream, resolves as a stream (S1.2 of PR #1498).
fn stream_resolves(data: &[u8]) -> bool {
    XrefDocument::parse(data, &Limits::default()).is_ok_and(|doc| {
        doc.resolve(ObjRef {
            num: 5,
            generation: 0,
        })
        .is_ok_and(|o| o.as_stream().is_some())
    })
}

/// The reader's reading: the page's width (none when object 3 is not a page with a
/// `/MediaBox`) and the recovery report, or the open's error.
fn read(data: &[u8]) -> Result<(Option<i64>, Recovery), SyntaxError> {
    let doc = XrefDocument::parse(data, &Limits::default())?;
    let page = doc.resolve(ObjRef {
        num: 3,
        generation: 0,
    })?;
    let width = page
        .as_dict()
        .and_then(|d| d.get(b"MediaBox"))
        .and_then(Object::as_array)
        .and_then(|a| a.get(2))
        .and_then(Object::as_integer);
    Ok((width, doc.recovery()))
}

/// Lowercase hex, as the script's `bytes.hex()`.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// An engine's cell without its warning mark: `11`, `99` or `x`.
fn width(cell: &str) -> &str {
    cell.strip_suffix('w').unwrap_or(cell)
}

#[test]
fn stream_sections_read_where_both_engines_read_them() {
    let mut lines = TABLE.lines();
    let header = lines.next().unwrap_or_default();
    assert!(
        header.starts_with(
            "# qpdf version 12.4.2; mutool version 1.28.6; pdfinfo version 26.11.0; 15102 rows"
        ),
        "{header}"
    );
    let columns = "part\tkind\tprefix\tlength\tfnv\tqpdf\tmutool\tpdfinfo";
    assert_eq!(lines.next(), Some(columns));
    let (mut rows, mut agreed, mut before, mut numbers) = (0, 0, 0, 0);
    let mut absent = std::collections::HashMap::new();
    let table: Vec<&str> = lines.collect();
    // Every input of the script, each once, in its order.
    let wanted = inputs();
    assert_eq!(table.len(), wanted.len());
    for (line, (part, kind, prefix, name)) in table.iter().zip(&wanted) {
        let row = format!("{part}\t{kind}\t{}\t{name}\t", hex(prefix));
        assert!(line.starts_with(&row), "{line} is not {row}");
    }
    // The `absent` rows first: an indirect `/Length` is compared with them.
    for pass in [true, false] {
        for line in &table {
            let cols: Vec<&str> = line.split('\t').collect();
            let [part, kind, prefix, name, fnv, qpdf, mutool, _] = cols[..] else {
                panic!("row: {line}");
            };
            if pass != (name == "absent") {
                continue;
            }
            let prefix: Vec<u8> = (0..prefix.len())
                .step_by(2)
                .map(|i| u8::from_str_radix(&prefix[i..i + 2], 16).expect("hex"))
                .collect();
            assert_eq!(hex(&prefix), cols[2], "{line}");
            let (l, four) = length(name).expect("length name");
            let data = build(kind, &prefix, l.as_deref(), &four);
            assert_eq!(fnv1a64(&data), fnv, "the script's file: {line}");
            let got = read(&data);
            rows += 1;
            let both = width(qpdf) == "11" && width(mutool) == "11";
            agreed += usize::from(both);
            let through = matches!(got, Ok((Some(11), _)));
            let kinds = got.as_ref().map(|(_, r)| r.tolerances()).ok();
            let has = |k| kinds.is_some_and(|t| t.contains(k));
            let not_through = |line: &str| {
                assert!(!through, "read through the section: {line}");
                if kind == "xrefstm" {
                    assert!(has(Tolerance::XRefStmIgnored), "{got:?}: {line}");
                } else {
                    assert!(
                        matches!(&got, Ok((_, r)) if r.rebuild().is_some()),
                        "{got:?}"
                    );
                }
            };
            if part == "prefix" {
                assert_eq!(name, "direct", "{line}");
                if header_number(&prefix) {
                    numbers += 1;
                    assert!(through, "{got:?}: {line}");
                } else if both {
                    assert!(through, "{got:?}: {line}");
                    // Leading zeros are the header's own first bytes (`05`).
                    let skipped = prefix.iter().any(|b| *b != b'0');
                    before += usize::from(skipped);
                    let rebuilt = got.as_ref().map(|(_, r)| r.rebuild());
                    assert_eq!(rebuilt, Ok(None), "{line}");
                    assert_eq!(has(Tolerance::OffsetBeforeToken), skipped, "{line}");
                    // The stream's own entry, at its header, resolves past the white space;
                    // where a zero starts the header (`05`) the entry points inside its first
                    // token, as at that offset on main (#1499).
                    if !prefix.contains(&b'0') {
                        assert!(stream_resolves(&data), "object 5: {line}");
                    }
                } else {
                    not_through(line);
                }
                continue;
            }
            if name == "direct" || name.starts_with("direct-") || name == "absent" {
                if both {
                    assert!(through, "{got:?}: {line}");
                } else {
                    not_through(line);
                }
                if name == "absent" {
                    absent.insert(kind, got);
                }
            } else if both {
                // Read as no `/Length` at all: the same page and the same report.
                assert_eq!(Some(&got), absent.get(kind), "{line}");
                assert!(has(Tolerance::StreamLengthRecovered), "{line}");
            } else {
                assert_eq!(kind, "xrefstm", "{line}");
                not_through(line);
            }
        }
    }
    // 3 × 256 swept values, 3 × 2 × 2,380 sequences of 0 to 3 bytes over 13 classes (with and
    // without eight leading spaces), 3 × 18 lengths.
    assert_eq!(rows, 768 + 14_280 + 54);
    // Agreed: per kind, every prefix of Table 1 white space then zeros, `[NUL HT LF FF CR SP]*
    // 0*`: in the sweep the six white-space bytes and `0` (7); in the sequences, those of `a`
    // white-space bytes then `b` zeros, `a + b <= 3`, 1 + 7 + 43 + 259 = 310, again after the
    // eight spaces (627). `before`: all but the 5 that are zeros or nothing (`0`, ``, `0`,
    // `00`, `000`). Plus 17 length rows at `startxref` and `/Prev` (all but `direct-short`)
    // and 1 at `/XRefStm` (`direct`).
    assert_eq!((agreed, before), (3 * 627 + 2 * 17 + 1, 3 * 622));
    // Header numbers at the offset: per kind, `+`, `-` and `1` to `9` in the sweep (11); in the
    // sequences without leading spaces, a first byte of `1`, `+`, `-`, `0` and then zeros and
    // ones, not all zeros: 3 + (8 - 1) + (16 - 1) = 25 (36).
    assert_eq!(numbers, 3 * 36);
}
