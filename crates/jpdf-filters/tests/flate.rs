//! FlateDecode through the jpdf-backends miniz adapter (specs/core/filters.md, Tests): the
//! public `decode` with a real `Inflate`, at the output caps and on damaged streams.

#![forbid(unsafe_code)]

use jpdf_backends::MinizFlate;
use jpdf_filters::{DecodeBudget, FilterError, chain, decode};
use jpdf_syntax::{Dict, Object};
use jpdf_traits::{BackendError, CompressionLevel, Deflate, FlateFormat, Limits};

fn name(n: &str) -> Object {
    Object::Name(n.as_bytes().to_vec())
}

/// `/Filter` `filters` (space-separated names) and, if any, `/DecodeParms` `parms` for the last.
fn dict(filters: &str, parms: Option<Dict>) -> Dict {
    let names: Vec<Object> = filters.split_whitespace().map(name).collect();
    let mut d = vec![(b"Filter".to_vec(), Object::Array(names.clone()))];
    if let Some(p) = parms {
        let mut all = vec![Object::Null; names.len().saturating_sub(1)];
        all.push(Object::Dict(p));
        d.push((b"DecodeParms".to_vec(), Object::Array(all)));
    }
    Dict(d)
}

fn limits(per_stream: usize, per_document: u64) -> Limits {
    Limits {
        max_decoded_bytes_per_stream: per_stream,
        max_decoded_bytes_per_document: per_document,
        ..Limits::default()
    }
}

/// `input` through `d`'s chain with the miniz adapter: the output and what the budget has left.
fn run(d: &Dict, input: &[u8], l: &Limits) -> (Result<Vec<u8>, FilterError>, u64) {
    let mut budget = DecodeBudget::new(l);
    let out = chain(d)
        .and_then(|c| decode(&c, input, l, &mut budget, &MinizFlate).map(|o| o.data.into_owned()));
    (out, budget.remaining())
}

/// `data` as a zlib stream (§7.4.4.1), or as a raw deflate stream.
fn deflate(data: &[u8], format: FlateFormat) -> Result<Vec<u8>, BackendError> {
    MinizFlate.deflate(
        data,
        format,
        CompressionLevel::Default,
        &Limits::default().decode_limits(u64::MAX),
    )
}

/// 3000 bytes with repeats, so the stream is shorter than its output.
fn text() -> Vec<u8> {
    (0..3000u32)
        .map(|i| u8::try_from(i % 61).unwrap_or(0) ^ b'a')
        .collect()
}

#[test]
fn a_zlib_stream_decodes_to_its_bytes_and_charges_them() {
    let data = text();
    let d = dict("FlateDecode", None);
    let (out, left) = run(
        &d,
        &deflate(&data, FlateFormat::Zlib).expect("deflate"),
        &limits(1 << 20, 1 << 20),
    );
    assert_eq!(out.as_ref(), Ok(&data));
    assert_eq!(left, (1 << 20) - 3000);
    // After ASCIIHexDecode, the stream as hex digits.
    let hex: String = deflate(b"abc", FlateFormat::Zlib)
        .expect("deflate")
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect();
    let d = dict("ASCIIHexDecode FlateDecode", None);
    let (out, _) = run(&d, format!("{hex}>").as_bytes(), &Limits::default());
    assert_eq!(out.as_deref(), Ok(&b"abc"[..]));
}

#[test]
fn the_output_caps_hold_at_the_exact_length_and_refuse_one_below() {
    let data = text();
    let stream = deflate(&data, FlateFormat::Zlib).expect("deflate");
    let d = dict("FlateDecode", None);
    for (l, want) in [
        (limits(3000, 1 << 20), Ok(data.clone())),
        (
            limits(2999, 1 << 20),
            Err(FilterError::LimitExceeded("decoded bytes per stream")),
        ),
        (limits(1 << 20, 3000), Ok(data.clone())),
        (
            limits(1 << 20, 2999),
            Err(FilterError::LimitExceeded("decoded bytes per document")),
        ),
    ] {
        let (out, left) = run(&d, &stream, &l);
        // A refusal at the cap is charged the cap (#1009): 2999, the limit that set it.
        let charged = if want.is_ok() { 3000 } else { 2999 };
        assert_eq!(out, want, "{l:?}");
        assert_eq!(left, l.max_decoded_bytes_per_document - charged, "{l:?}");
    }
}

#[test]
fn a_bomb_stops_at_the_cap() {
    // 64 MiB of zeros in a stream of about 64 KiB, under a 1 MiB cap.
    let zeros = vec![0u8; 64 << 20];
    let stream = deflate(&zeros, FlateFormat::Zlib).expect("deflate");
    assert!(stream.len() < 1 << 17, "{}", stream.len());
    let (out, left) = run(
        &dict("FlateDecode", None),
        &stream,
        &limits(1 << 20, 1 << 30),
    );
    assert_eq!(
        out,
        Err(FilterError::LimitExceeded("decoded bytes per stream"))
    );
    // The refused stage is charged its cap, the most its backend decoded (#1009).
    assert_eq!(left, (1 << 30) - (1 << 20));
}

#[test]
fn damaged_streams() {
    let data = text();
    let stream = deflate(&data, FlateFormat::Zlib).expect("deflate");
    let d = dict("FlateDecode", None);
    let l = Limits::default();
    let cut = "FlateDecode: data ends before the end of the stream";
    let malformed = |what, offset| Err(FilterError::Malformed { what, offset });
    // A bad Adler-32 isn't compared (the adapter's rule): the bytes are the same.
    let mut bad_sum = stream.clone();
    if let Some(last) = bad_sum.last_mut() {
        *last ^= 1;
    }
    assert_eq!(run(&d, &bad_sum, &l).0.as_ref(), Ok(&data));
    // No Adler-32 trailer, or a stream cut in its data: refused, at the input's end.
    let no_sum = &stream[..stream.len() - 4];
    assert_eq!(run(&d, no_sum, &l).0, malformed(cut, no_sum.len()));
    let half = &stream[..stream.len() / 2];
    assert_eq!(run(&d, half, &l).0, malformed(cut, half.len()));
    // Nothing decodable: no data at all, or a zlib header alone.
    assert_eq!(run(&d, b"", &l).0, malformed(cut, 0));
    assert_eq!(run(&d, &stream[..2], &l).0, malformed(cut, 2));
    // A bad zlib header (its check bits off), or a raw deflate stream with no header.
    let invalid = "FlateDecode: invalid data";
    let mut bad_header = stream.clone();
    if let Some(flg) = bad_header.get_mut(1) {
        *flg ^= 1;
    }
    assert_eq!(run(&d, &bad_header, &l).0, malformed(invalid, 0));
    let raw = deflate(&data, FlateFormat::Raw).expect("deflate");
    assert_eq!(run(&d, &raw, &l).0, malformed(invalid, 0));
}

#[test]
fn a_png_predictor_after_flate() {
    // /Columns 4, /Colors 1: two PNG Sub rows and one Up row.
    let encoded = b"\x01\x01\x01\x01\x01\x01\x02\x02\x02\x02\x02\x01\x01\x01\x01";
    let mut p = Dict(vec![
        (b"Predictor".to_vec(), Object::Integer(12)),
        (b"Columns".to_vec(), Object::Integer(4)),
    ]);
    let (out, left) = run(
        &dict("FlateDecode", Some(p.clone())),
        &deflate(encoded, FlateFormat::Zlib).expect("deflate"),
        &limits(100, 1000),
    );
    assert_eq!(
        out.as_deref(),
        Ok(&b"\x01\x02\x03\x04\x02\x04\x06\x08\x03\x05\x07\x09"[..])
    );
    assert_eq!(left, 1000 - 15 - 12);
    // A last row cut short: offset of its first byte in FlateDecode's output.
    p.0.push((b"Colors".to_vec(), Object::Integer(2)));
    let (out, _) = run(
        &dict("FlateDecode", Some(p)),
        &deflate(encoded, FlateFormat::Zlib).expect("deflate"),
        &limits(100, 1000),
    );
    assert_eq!(
        out,
        Err(FilterError::Malformed {
            what: "predictor: last row cut short",
            offset: 9
        })
    );
}
