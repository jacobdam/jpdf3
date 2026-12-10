//! The decode pipeline (`jpdf_filters`, specs/core/filters.md) for ASCIIHexDecode,
//! ASCII85Decode and RunLengthDecode. The bytes are decoded raw by each under a 1 MiB output
//! cap: a result over the cap, or with spare capacity, is a crash. Then the structure template:
//! the bytes encoded with each filter (`jpdf_testgen::*_encode`), and with two of them chained
//! (the first byte picks the pair), must decode back to them at their exact output cap and fail
//! with the per-stream limit one below. LZWDecode and the predictors (#996) and FlateDecode
//! (#1005) join later. Spec: specs/tooling/fuzz.md.
#![no_main]
#![forbid(unsafe_code)]

use jpdf_backends::MinizFlate;
use jpdf_filters::{DecodeBudget, FilterError, chain, decode};
use jpdf_syntax::{Dict, Object};
use jpdf_traits::Limits;
use libfuzzer_sys::fuzz_target;

/// Output cap for the raw decodes: far above what a small input decodes to unless it is a
/// RunLength bomb, which must stop at the cap.
const CAP: usize = 1 << 20;

const FILTERS: [&str; 3] = ["ASCIIHexDecode", "ASCII85Decode", "RunLengthDecode"];

fn encode(filter: &str, data: &[u8]) -> Vec<u8> {
    match filter {
        "ASCIIHexDecode" => jpdf_testgen::ascii_hex_encode(data),
        "ASCII85Decode" => jpdf_testgen::ascii85_encode(data),
        _ => jpdf_testgen::run_length_encode(data),
    }
}

/// `input` through the named filters (first decodes first) with a per-stream cap of `cap`.
fn run(filters: &[&str], input: &[u8], cap: usize) -> Result<Vec<u8>, FilterError> {
    let names = filters
        .iter()
        .map(|f| Object::Name(f.as_bytes().to_vec()))
        .collect();
    let dict = Dict(vec![(b"Filter".to_vec(), Object::Array(names))]);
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
fn round_trip(filters: &[&str], encoded: &[u8], data: &[u8], largest: usize) {
    assert_eq!(
        run(filters, encoded, largest).as_deref(),
        Ok(data),
        "{filters:?}"
    );
    if let Some(below) = largest.checked_sub(1) {
        assert_eq!(
            run(filters, encoded, below),
            Err(FilterError::LimitExceeded("decoded bytes per stream")),
            "{filters:?} one below"
        );
    }
}

/// The global allocator at the fuzz cap, 1024 MiB (ADR 0017 §1): an allocation past it is
/// refused, which aborts, a crash libFuzzer saves. `init` makes it `jpdf-mem`'s gauge, as
/// jpdf-cli does, so the pipeline's own charges refuse at the soft cap first.
#[global_allocator]
static ALLOC: jpdf_alloc::CappedAlloc = jpdf_alloc::CappedAlloc::new(jpdf_alloc::FUZZ_CAP);

fuzz_target!(init: jpdf_mem::install(&ALLOC).expect("the only install"), |data: &[u8]| {
    for f in FILTERS {
        // Hostile bytes: any result is fine as long as it holds the cap.
        let _ = run(&[f], data, CAP);
        round_trip(&[f], &encode(f, data), data, data.len());
    }
    // Two stages: `inner` encodes the data, `outer` encodes that; the chain lists `outer`
    // first, since it decodes first.
    let pick = usize::from(data.first().copied().unwrap_or(0));
    let outer = FILTERS[pick % 3];
    let inner = FILTERS[pick / 3 % 3];
    let once = encode(inner, data);
    let twice = encode(outer, &once);
    round_trip(&[outer, inner], &twice, data, once.len().max(data.len()));
});
