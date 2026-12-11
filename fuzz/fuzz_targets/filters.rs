//! The decode pipeline (`jpdf_filters`, specs/core/filters.md) for ASCIIHexDecode,
//! ASCII85Decode, RunLengthDecode, LZWDecode, FlateDecode (through `jpdf_backends::MinizFlate`)
//! and the predictors. The bytes after the first three are decoded raw by each (LZWDecode three
//! times: `/EarlyChange` 1 and 0, and with the predictor the first four bytes pick,
//! `jpdf_testgen::PredictorCase::from_fuzz_bytes`; FlateDecode also with that predictor), and
//! read as `jpdf_testgen::deflate_from_fuzz_ops` operations in a zlib wrapper, a stream decoded
//! by FlateDecode alone and with that predictor; each twice: under a 1 MiB output cap, and under a
//! cap of 0 to 65,535 bytes that bytes 1 and 2 give (not stream bytes, so any cap goes with any
//! stream), which a RunLength or `z` bomb from a 4 KiB input passes (up to 256 KiB; an LZW
//! bomb, one more byte per code, reaches the 1 MiB cap too) and which can cut a stream at any
//! output byte. The two results must agree: the same bytes when the uncapped output fits, the
//! per-stream limit when it doesn't (with a predictor, the decoder's output before it counts
//! too, since it can be the larger), and the same error (or the limit, if the cap comes first)
//! when the stream is refused. A returned buffer over its cap, or with spare capacity when a
//! `jpdf_filters` stage allocated it (FlateDecode's own buffer is the backend's: its first
//! buffer is twice the input, at least 4 KiB, within the cap), is a crash. The
//! operations' stream is decoded a third time under the 1 MiB cap with a document budget of
//! that small cap: the same bytes when they fit, charged their length to the budget, else the
//! document limit with the budget spent.
//! Then the structure template, over the first 64 KiB of the bytes: they are encoded with each
//! filter (`jpdf_testgen::*_encode`; LZWDecode with both `/EarlyChange` values, a clear code
//! whenever its table is full; FlateDecode by `MinizFlate`'s deflate), with two of them chained
//! (the first byte picks the pair), and, cut to whole rows, with the picked predictor then LZW
//! (byte 4 picks `/EarlyChange`) or FlateDecode; each must decode back to them at its exact
//! output cap (the largest stage's output) and fail with the per-stream limit one below, and the
//! FlateDecode encoding also at a document budget of exactly its length and with the document
//! limit one below. Each one-filter encoding with its end marker replaced by something refused
//! after all the data is out must be refused at that cap and hit the limit one below.
//! Spec: specs/tooling/fuzz.md.
#![no_main]
#![forbid(unsafe_code)]

use jpdf_backends::MinizFlate;
use jpdf_filters::{DecodeBudget, FilterError, chain, decode};
use jpdf_syntax::{Dict, Object};
use jpdf_testgen::PredictorCase;
use jpdf_traits::{CompressionLevel, Deflate, FlateFormat, Limits};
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

const OVER_JOB: FilterError = FilterError::LimitExceeded("decoded bytes per job");

const LZW: &str = "LZWDecode";

const FLATE: &str = "FlateDecode";

const FILTERS: [&str; 5] = [
    "ASCIIHexDecode",
    "ASCII85Decode",
    "RunLengthDecode",
    LZW,
    FLATE,
];

type Decoded = Result<Vec<u8>, FilterError>;

/// `data` encoded for `filter` with its default parameters.
fn encode(filter: &str, data: &[u8]) -> Vec<u8> {
    match filter {
        "ASCIIHexDecode" => jpdf_testgen::ascii_hex_encode(data),
        "ASCII85Decode" => jpdf_testgen::ascii85_encode(data),
        "RunLengthDecode" => jpdf_testgen::run_length_encode(data),
        LZW => jpdf_testgen::lzw_encode(data, true),
        _ => deflate(data),
    }
}

/// `data` as a zlib stream from `MinizFlate`'s deflate at its default level.
fn deflate(data: &[u8]) -> Vec<u8> {
    let unlimited = Limits::default().decode_limits(u64::MAX);
    MinizFlate
        .deflate(
            data,
            FlateFormat::Zlib,
            CompressionLevel::Default,
            &unlimited,
        )
        .expect("the template's input deflates within the default per-stream limit")
}

/// `raw` read as `jpdf_testgen::deflate_from_fuzz_ops` operations, in a zlib wrapper whose
/// Adler-32 is 0: what the stream decodes to isn't known before it is decoded, and the inflate
/// adapter ignores a mismatch (`jpdf_traits::Inflate`), as consensus readers do.
fn zlib_ops(raw: &[u8]) -> Vec<u8> {
    let deflate = jpdf_testgen::deflate_from_fuzz_ops(raw);
    [&[0x78, 0x01][..], &deflate, &[0; 4]].concat()
}

/// An LZWDecode or FlateDecode parameter dictionary: `/EarlyChange` if given, and the
/// predictor's entries if any.
fn decode_parms(early_change: Option<bool>, predictor: Option<&PredictorCase>) -> Dict {
    let int = |k: &str, v: u8| (k.as_bytes().to_vec(), Object::Integer(i64::from(v)));
    let mut d: Vec<_> = early_change
        .map(|e| int("EarlyChange", u8::from(e)))
        .into_iter()
        .collect();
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
/// partial group's bytes come out at the end marker), a literal run cut short, no 257 (fewer
/// bits than a code after the last one), or no Adler-32 (a zlib stream cut short).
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
        LZW => Some(jpdf_testgen::lzw_encode_unended(data, true)),
        _ => {
            let mut zlib = deflate(data);
            zlib.truncate(zlib.len().saturating_sub(4));
            Some(zlib)
        }
    }
}

/// `input` through the named filters (first decodes first) with a per-stream cap of `cap`;
/// `parms`, if any, is the `/DecodeParms` of each LZWDecode and FlateDecode stage (null for the
/// others).
fn run(filters: &[&str], parms: Option<&Dict>, input: &[u8], cap: usize) -> Decoded {
    let names = filters
        .iter()
        .map(|f| Object::Name(f.as_bytes().to_vec()))
        .collect();
    let mut dict = Dict(vec![(b"Filter".to_vec(), Object::Array(names))]);
    if let Some(p) = parms {
        let each = filters
            .iter()
            .map(|f| match matches!(*f, LZW | FLATE) {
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
    assert!(data.capacity() <= cap, "output over the cap");
    // A predictor's buffer is `jpdf_filters`', allocated exactly; FlateDecode's is the backend's.
    let predicted = parms.is_some_and(|p| p.0.iter().any(|(k, _)| k == b"Predictor"));
    if filters.last() != Some(&FLATE) || predicted {
        assert_eq!(data.len(), data.capacity(), "spare capacity");
    }
    Ok(data)
}

/// `input` through one FlateDecode stage under the 1 MiB per-stream cap and a document budget
/// of `job` bytes. A success is charged its length (not its buffer's capacity); a stage stopped
/// by the document limit spends the budget, as every stage stopped by its cap is charged the
/// cap.
fn flate_job(input: &[u8], job: usize) -> Decoded {
    let limits = Limits {
        max_decoded_bytes_per_stream: CAP,
        max_decoded_bytes_per_job: u64::try_from(job).expect("a usize fits a u64"),
        ..Limits::default()
    };
    let mut budget = DecodeBudget::new(&limits);
    let dict = Dict(vec![(
        b"Filter".to_vec(),
        Object::Name(FLATE.as_bytes().to_vec()),
    )]);
    let out = decode(&chain(&dict)?, input, &limits, &mut budget, &MinizFlate);
    let left = budget.remaining();
    let charged = limits.max_decoded_bytes_per_job.saturating_sub(left);
    match out {
        Ok(out) => {
            let data = out.data.into_owned();
            assert!(data.capacity() <= job.min(CAP), "output over the cap");
            assert_eq!(
                charged,
                data.len() as u64,
                "a success is charged its length"
            );
            Ok(data)
        }
        Err(e) => {
            if e == OVER_JOB {
                assert_eq!(left, 0, "the document limit spends the budget");
            }
            Err(e)
        }
    }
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
/// two agree, `over` being the limit `cap` sets. `largest` is the largest stage output of the
/// uncapped run when it succeeds (`None`: its output's length).
fn agree(
    what: &str,
    over: FilterError,
    cap: usize,
    decode: impl Fn(usize) -> Decoded,
    largest: Option<usize>,
) {
    match (decode(CAP), decode(cap)) {
        (Ok(full), Ok(capped)) => assert_eq!(full, capped, "{what} under the cap"),
        (Ok(full), Err(e)) => {
            let largest = largest.unwrap_or(full.len());
            assert!(
                largest > cap && e == over,
                "{what}: {e:?} for {largest} bytes"
            )
        }
        (Err(e), Ok(capped)) => panic!("{what}: {e:?} uncapped, {} bytes capped", capped.len()),
        (Err(full), Err(capped)) => {
            assert!(
                capped == full || capped == over,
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
    let early0 = decode_parms(Some(false), None);
    for f in FILTERS {
        agree(f, OVER, cap, |c| run(&[f], None, raw, c), None);
    }
    let lzw0 = |c| run(&[LZW], Some(&early0), raw, c);
    agree("LZW EarlyChange 0", OVER, cap, lzw0, None);
    let ops = zlib_ops(raw);
    agree("Flate ops", OVER, cap, |c| run(&[FLATE], None, &ops, c), None);
    agree("Flate ops, job", OVER_JOB, cap, |c| flate_job(&ops, c), None);
    // With a predictor, the decoder's whole output is the predictor's input.
    let cases = [(LZW, raw, Some(true)), (FLATE, raw, None), (FLATE, &ops[..], None)];
    for (f, input, early) in cases {
        let predicted = decode_parms(early, Some(&case));
        let with = |c| run(&[f], Some(&predicted), input, c);
        let largest = with(CAP).ok().map(|d| {
            let decoded = run(&[f], None, input, CAP).map_or(0, |l| l.len());
            d.len().max(decoded)
        });
        agree(&format!("{f} predictor"), OVER, cap, with, largest);
    }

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
    // The document budget sets the cap: exactly the output's length, then one below.
    let zlib = encode(FLATE, data);
    assert_eq!(flate_job(&zlib, data.len()).as_deref(), Ok(data), "Flate, job");
    if let Some(below) = data.len().checked_sub(1) {
        assert_eq!(flate_job(&zlib, below), Err(OVER_JOB), "Flate, job one below");
    }
    // Whole rows through the predictor, then LZW or FlateDecode, whose output (the predictor's
    // input) is the larger stage: a PNG row's tag byte, or the same length for TIFF.
    let early = at(4) & 1 == 1;
    let rows = case.rows_of(data);
    let filtered = case.encode(&rows);
    let parms = decode_parms(Some(early), Some(&case));
    let encoded = jpdf_testgen::lzw_encode(&filtered, early);
    round_trip(&[LZW], Some(&parms), &encoded, &rows, filtered.len());
    let parms = decode_parms(None, Some(&case));
    round_trip(&[FLATE], Some(&parms), &deflate(&filtered), &rows, filtered.len());
    // Two stages: `inner` encodes the data, `outer` encodes that; the chain lists `outer`
    // first, since it decodes first.
    let pick = usize::from(data.first().copied().unwrap_or(0));
    let outer = FILTERS[pick % 5];
    let inner = FILTERS[pick / 5 % 5];
    let once = encode(inner, data);
    let twice = encode(outer, &once);
    round_trip(&[outer, inner], None, &twice, data, once.len().max(data.len()));
});
