//! The decode pipeline (`jpdf_filters`, specs/core/filters.md) for ASCIIHexDecode,
//! ASCII85Decode, RunLengthDecode, LZWDecode and the predictors. The bytes after the first
//! three are decoded raw by each (LZWDecode three times: `/EarlyChange` 1 and 0, and with the
//! predictor the first four bytes pick, `jpdf_testgen::PredictorCase::from_fuzz_bytes`),
//! twice: under a 1 MiB output cap, and under a cap of 0 to 65,535 bytes that bytes 1 and 2
//! give (not stream bytes, so any cap goes with any stream), which a RunLength or `z` bomb from
//! a 4 KiB input passes (up to 256 KiB; an LZW bomb, one more byte per code, reaches the 1 MiB
//! cap too) and which can cut a stream at any output byte. The two
//! results must agree: the same bytes when the uncapped output fits, the per-stream limit when
//! it doesn't (with a predictor, LZWDecode's output before it counts too, since it can be the
//! larger), and the same error (or the limit, if the cap comes first) when the stream is
//! refused. A returned buffer over its cap or with spare capacity is a crash.
//! Then the structure template, over the first 64 KiB of the bytes: they are encoded with each
//! filter (`jpdf_testgen::*_encode`; LZWDecode with both `/EarlyChange` values, a clear code
//! whenever its table is full), with two of them chained (the first byte picks the pair), and,
//! cut to whole rows, with the picked predictor then LZW (byte 4 picks `/EarlyChange`); each
//! must decode back to them at its exact output cap (the largest stage's output) and fail with
//! the per-stream limit one below. Each one-filter encoding with its end marker replaced by
//! something refused after all the data is out must be refused at that cap and hit the limit
//! one below. FlateDecode (#1005) joins later.
//! Spec: specs/tooling/fuzz.md.
#![no_main]
#![forbid(unsafe_code)]

use jpdf_backends::MinizFlate;
use jpdf_filters::{DecodeBudget, FilterError, chain, decode};
use jpdf_syntax::{Dict, Object};
use jpdf_testgen::PredictorCase;
use jpdf_traits::Limits;
use libfuzzer_sys::fuzz_target;

/// Output cap for the "uncapped" raw decodes: above the 256 KiB the largest RunLength or `z`
/// bomb of a 4 KiB input (libFuzzer's default length) decodes to. An LZW bomb of 4 KiB (a chain
/// of next-free codes, each one byte longer) decodes to about 5 MB, so its uncapped run stops at
/// this cap as well, and only the limit is compared.
const CAP: usize = 1 << 20;

/// The template's input bound: every intermediate (hex doubles it) stays far below
/// `Limits::default().max_decoded_bytes_per_stream`, so the exact caps only ever lower it.
const TEMPLATE_MAX: usize = 1 << 16;

const OVER: FilterError = FilterError::LimitExceeded("decoded bytes per stream");

const LZW: &str = "LZWDecode";

const FILTERS: [&str; 4] = ["ASCIIHexDecode", "ASCII85Decode", "RunLengthDecode", LZW];

type Decoded = Result<Vec<u8>, FilterError>;

/// `data` encoded for `filter` with its default parameters.
fn encode(filter: &str, data: &[u8]) -> Vec<u8> {
    match filter {
        "ASCIIHexDecode" => jpdf_testgen::ascii_hex_encode(data),
        "ASCII85Decode" => jpdf_testgen::ascii85_encode(data),
        "RunLengthDecode" => jpdf_testgen::run_length_encode(data),
        _ => jpdf_testgen::lzw_encode(data, true),
    }
}

/// An LZWDecode parameter dictionary: `/EarlyChange`, and the predictor's entries if any.
fn lzw_parms(early_change: bool, predictor: Option<&PredictorCase>) -> Dict {
    let int = |k: &str, v: u8| (k.as_bytes().to_vec(), Object::Integer(i64::from(v)));
    let mut d = vec![int("EarlyChange", u8::from(early_change))];
    if let Some(p) = predictor {
        d.extend([
            int("Predictor", p.predictor),
            int("Colors", p.colors),
            int("BitsPerComponent", p.bits),
            int("Columns", p.columns),
        ]);
    }
    Dict(d)
}

/// `encode(filter, data)` with its end marker replaced by something the decoder refuses after
/// all of `data` is out: a non-hex `G`, a `v` above `u` (only for whole ASCII85 groups, since a
/// partial group's bytes come out at the end marker), a literal run cut short, or no 257 (fewer
/// bits than a code after the last one).
fn broken(filter: &str, data: &[u8]) -> Option<Vec<u8>> {
    let replace = |cut: usize, with: u8| {
        let mut out = encode(filter, data);
        out.truncate(out.len().saturating_sub(cut));
        out.push(with);
        out
    };
    match filter {
        "ASCIIHexDecode" => Some(replace(1, b'G')),
        "ASCII85Decode" if data.len().is_multiple_of(4) => Some(replace(2, b'v')),
        "ASCII85Decode" => None,
        "RunLengthDecode" => Some(replace(1, 5)),
        _ => Some(jpdf_testgen::lzw_encode_unended(data, true)),
    }
}

/// `input` through the named filters (first decodes first) with a per-stream cap of `cap`;
/// `parms`, if any, is the `/DecodeParms` of each LZWDecode stage (null for the others).
fn run(filters: &[&str], parms: Option<&Dict>, input: &[u8], cap: usize) -> Decoded {
    let names = filters
        .iter()
        .map(|f| Object::Name(f.as_bytes().to_vec()))
        .collect();
    let mut dict = Dict(vec![(b"Filter".to_vec(), Object::Array(names))]);
    if let Some(p) = parms {
        let each = filters
            .iter()
            .map(|f| match *f == LZW {
                true => Object::Dict(p.clone()),
                false => Object::Null,
            })
            .collect();
        dict.0.push((b"DecodeParms".to_vec(), Object::Array(each)));
    }
    let limits = Limits {
        max_decoded_bytes_per_stream: cap,
        ..Limits::default()
    };
    let mut budget = DecodeBudget::new(&limits);
    let out = decode(&chain(&dict)?, input, &limits, &mut budget, &MinizFlate)?;
    assert!(out.rest.stages().is_empty(), "no image filter here");
    let data = out.data.into_owned();
    assert!(data.len() <= cap, "output over the cap");
    assert_eq!(data.len(), data.capacity(), "spare capacity");
    Ok(data)
}

/// `encoded` decodes to exactly `data` at a cap of the largest stage output, and fails with the
/// per-stream limit one below it.
fn round_trip(filters: &[&str], parms: Option<&Dict>, encoded: &[u8], data: &[u8], largest: usize) {
    assert_eq!(
        run(filters, parms, encoded, largest).as_deref(),
        Ok(data),
        "{filters:?} {parms:?}"
    );
    if let Some(below) = largest.checked_sub(1) {
        assert_eq!(
            run(filters, parms, encoded, below),
            Err(OVER),
            "{filters:?} {parms:?} one below"
        );
    }
}

/// Hostile bytes decoded at `CAP` and at `cap` (by `decode`): any result is fine as long as the
/// two agree. `largest` is the largest stage output of the uncapped run when it succeeds
/// (`None`: its output's length).
fn agree(what: &str, cap: usize, decode: impl Fn(usize) -> Decoded, largest: Option<usize>) {
    match (decode(CAP), decode(cap)) {
        (Ok(full), Ok(capped)) => assert_eq!(full, capped, "{what} under the cap"),
        (Ok(full), Err(e)) => {
            let largest = largest.unwrap_or(full.len());
            assert!(
                largest > cap && e == OVER,
                "{what}: {e:?} for {largest} bytes"
            )
        }
        (Err(e), Ok(capped)) => panic!("{what}: {e:?} uncapped, {} bytes capped", capped.len()),
        (Err(full), Err(capped)) => {
            assert!(
                capped == full || capped == OVER,
                "{what}: {full:?} vs {capped:?}"
            )
        }
    }
}

/// The global allocator at the fuzz cap, 1024 MiB (ADR 0017 §1): an allocation past it is
/// refused, which aborts, a crash libFuzzer saves. `init` makes it `jpdf-mem`'s gauge, as
/// jpdf-cli does, so the pipeline's own charges refuse at the soft cap first.
#[global_allocator]
static ALLOC: jpdf_alloc::CappedAlloc = jpdf_alloc::CappedAlloc::new(jpdf_alloc::FUZZ_CAP);

fuzz_target!(init: jpdf_mem::install(&ALLOC).expect("the only install"), |data: &[u8]| {
    let at = |i: usize| data.get(i).copied().unwrap_or(0);
    let cap = usize::from(u16::from_le_bytes([at(1), at(2)]));
    let raw = data.get(3..).unwrap_or_default();
    let case = PredictorCase::from_fuzz_bytes([at(0), at(1), at(2), at(3)]);
    let early0 = lzw_parms(false, None);
    for f in FILTERS {
        agree(f, cap, |c| run(&[f], None, raw, c), None);
    }
    agree("LZW EarlyChange 0", cap, |c| run(&[LZW], Some(&early0), raw, c), None);
    // With a predictor, LZWDecode's whole output is the predictor's input.
    let predicted = lzw_parms(true, Some(&case));
    let with = |c| run(&[LZW], Some(&predicted), raw, c);
    let largest = with(CAP).ok().map(|d| {
        let lzw = run(&[LZW], None, raw, CAP).map_or(0, |l| l.len());
        d.len().max(lzw)
    });
    agree("LZW predictor", cap, with, largest);

    let data = data.get(..TEMPLATE_MAX).unwrap_or(data);
    for f in FILTERS {
        round_trip(&[f], None, &encode(f, data), data, data.len());
        // A stream refused after all of `data` is out: the refusal at a cap that holds `data`,
        // the per-stream limit one below, so a cap checked only after a parse that succeeds
        // fails here (reading past the cap is #1333's).
        if let Some(bad) = broken(f, data) {
            let at = run(&[f], None, &bad, data.len());
            assert!(matches!(at, Err(FilterError::Malformed { .. })), "{f}: {at:?}");
            if let Some(below) = data.len().checked_sub(1) {
                assert_eq!(run(&[f], None, &bad, below), Err(OVER), "{f} refused, one below");
            }
        }
    }
    let lzw0 = jpdf_testgen::lzw_encode(data, false);
    round_trip(&[LZW], Some(&early0), &lzw0, data, data.len());
    // Whole rows through the predictor, then LZW, whose output (the predictor's input) is the
    // larger stage: a PNG row's tag byte, or the same length for TIFF.
    let early = at(4) & 1 == 1;
    let rows = case.rows_of(data);
    let filtered = case.encode(&rows);
    let parms = lzw_parms(early, Some(&case));
    let encoded = jpdf_testgen::lzw_encode(&filtered, early);
    round_trip(&[LZW], Some(&parms), &encoded, &rows, filtered.len());
    // Two stages: `inner` encodes the data, `outer` encodes that; the chain lists `outer`
    // first, since it decodes first.
    let pick = usize::from(data.first().copied().unwrap_or(0));
    let outer = FILTERS[pick % 4];
    let inner = FILTERS[pick / 4 % 4];
    let once = encode(inner, data);
    let twice = encode(outer, &once);
    round_trip(&[outer, inner], None, &twice, data, once.len().max(data.len()));
});
