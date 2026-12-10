//! What the engine-table tests share (engine_table.rs, lzw_table.rs): the one-stream file their
//! scripts build for a row, its read through jpdf-syntax and jpdf-filters, and the table cells.

use jpdf_backends::MinizFlate;
use jpdf_filters::{DecodeBudget, FilterError, chain, decode};
use jpdf_syntax::{Limits, ObjRef, Object, Tolerances, XrefDocument};

/// The file a script builds for one row (`build`, with the row as its only stream): a catalog,
/// an empty page tree and the stream `<< /Length N <entries> >>` as object 3.
pub fn file(entries: &str, data: &[u8]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for obj in [
        &b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n"[..],
        b"2 0 obj\n<< /Type /Pages /Kids [] /Count 0 >>\nendobj\n",
    ] {
        offsets.push(out.len());
        out.extend(obj);
    }
    offsets.push(out.len());
    out.extend(format!("3 0 obj\n<< /Length {} {entries} >>\nstream\n", data.len()).bytes());
    out.extend(data);
    out.extend(b"\nendstream\nendobj\n");
    let xref = out.len();
    out.extend(b"xref\n0 4\n0000000000 65535 f \n");
    for o in offsets {
        out.extend(format!("{o:010} 00000 n \n").bytes());
    }
    out.extend(format!("trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").bytes());
    out
}

/// The stream's decoded bytes and the kinds the decode reported, or the decode's error.
pub fn read(entries: &str, data: &[u8]) -> Result<(Vec<u8>, Tolerances), FilterError> {
    let bytes = file(entries, data);
    let limits = Limits::default();
    let doc = XrefDocument::parse(&bytes, &limits).expect("the file parses");
    let object = doc
        .resolve(ObjRef {
            num: 3,
            generation: 0,
        })
        .expect("object 3 resolves");
    let Object::Stream(stream) = &*object else {
        panic!("object 3 is not a stream");
    };
    let raw = doc.stream_data(stream).expect("stream data");
    let mut budget = DecodeBudget::new(&limits);
    let out = decode(
        &chain(&stream.dict)?,
        &raw,
        &limits,
        &mut budget,
        &MinizFlate,
    )?;
    Ok((out.data.into_owned(), out.tolerances))
}

pub fn unhex(s: &str) -> Vec<u8> {
    s.as_bytes()
        .chunks(2)
        .map(|pair| {
            let pair = std::str::from_utf8(pair).expect("ASCII");
            u8::from_str_radix(pair, 16).expect("hex")
        })
        .collect()
}

/// A reading's bytes (`None` for `x`), with `+` read as `lead` bytes `A` (the decoded lead of
/// both scripts).
pub fn reading(cell: &str, lead: usize) -> Option<Vec<u8>> {
    match cell {
        "x" => None,
        _ => Some(match cell.strip_prefix('+') {
            Some(rest) => [vec![b'A'; lead], unhex(rest)].concat(),
            None => unhex(cell),
        }),
    }
}
