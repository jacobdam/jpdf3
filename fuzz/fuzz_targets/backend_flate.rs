//! The Flate adapter (`jpdf_backends::MinizFlate`, specs/core/backend-flate.md). Each input is
//! inflated raw, as zlib, and through the `jpdf_testgen::deflate_from_fuzz_ops` template
//! (valid block structure, so the fuzzer reaches Huffman decoding and back-references), each
//! under a small output cap: a result over the cap, in length or capacity, is a crash. A
//! templated stream that decodes completely is checked at its exact output cap and one below.
//! Then the input is deflated and inflated back, which must give it unchanged.
//! Spec: specs/tooling/fuzz.md.
#![no_main]
#![forbid(unsafe_code)]

use jpdf_backends::MinizFlate;
use jpdf_traits::{
    BackendError, CompressionLevel, DecodeLimits, DecodeStatus, Deflate, FlateFormat, Inflate,
};
use libfuzzer_sys::fuzz_target;

/// Output cap for the inflate calls: far above what a small input decodes to unless it is a
/// bomb, which must stop at the cap.
const CAP: usize = 1 << 20;

fn cap(n: usize) -> DecodeLimits {
    DecodeLimits {
        max_output_bytes: n,
        ..DecodeLimits::default()
    }
}

/// The global allocator at the fuzz cap, 1024 MiB (ADR 0017 §1): an allocation past it is
/// refused, which aborts, a crash libFuzzer saves. `init` makes it `jpdf-mem`'s gauge, as
/// jpdf-cli does, so the engine's own charges refuse at the soft cap first.
#[global_allocator]
static ALLOC: jpdf_alloc::CappedAlloc = jpdf_alloc::CappedAlloc::new(jpdf_alloc::FUZZ_CAP);

fuzz_target!(init: jpdf_mem::install(&ALLOC).expect("the only install"), |data: &[u8]| {
    let capped = cap(CAP);
    let templated = jpdf_testgen::deflate_from_fuzz_ops(data);
    for (input, format) in [
        (data, FlateFormat::Raw),
        (data, FlateFormat::Zlib),
        (templated.as_slice(), FlateFormat::Raw),
    ] {
        if let Ok(d) = MinizFlate.inflate(input, format, &capped) {
            assert!(d.value.capacity() <= CAP, "output capacity over the cap");
        }
    }

    // A templated stream that decodes completely to n bytes: the exact cap passes with the same
    // bytes and capacity within it, one below is over the limit.
    let full = MinizFlate.inflate(&templated, FlateFormat::Raw, &DecodeLimits::default());
    if let Ok(d) = full
        && d.status == DecodeStatus::Complete
        && let Some(below) = d.value.len().checked_sub(1)
    {
        let n = d.value.len();
        let at = MinizFlate.inflate(&templated, FlateFormat::Raw, &cap(n));
        assert!(
            matches!(&at, Ok(a) if a.value == d.value && a.value.capacity() <= n),
            "exact cap"
        );
        let over = MinizFlate.inflate(&templated, FlateFormat::Raw, &cap(below));
        assert_eq!(
            over,
            Err(BackendError::LimitExceeded("output")),
            "one below the cap"
        );
    }

    // The first byte picks the format and level, so every combination is reached.
    let first = data.first().copied().unwrap_or(0);
    let format = if first & 1 == 0 {
        FlateFormat::Zlib
    } else {
        FlateFormat::Raw
    };
    let level = match first >> 1 & 3 {
        0 => CompressionLevel::Fastest,
        1 => CompressionLevel::Best,
        _ => CompressionLevel::Default,
    };
    let unlimited = DecodeLimits::default();
    let compressed = MinizFlate.deflate(data, format, level, &unlimited);
    let Ok(compressed) = compressed else {
        panic!("deflate failed: {compressed:?}");
    };
    let back = MinizFlate.inflate(&compressed, format, &unlimited);
    assert!(
        matches!(&back, Ok(d) if d.status == DecodeStatus::Complete && d.value == data),
        "round trip changed the input"
    );
});
