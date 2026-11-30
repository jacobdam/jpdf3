//! The Flate adapter (`jpdf_backends::MinizFlate`, specs/core/backend-flate.md). Each input is
//! inflated raw, as zlib, and through the `jpdf_testgen::deflate_from_fuzz_ops` template
//! (valid block structure, so the fuzzer reaches Huffman decoding and back-references), each
//! under a small output cap: a result over the cap, in length or capacity, is a crash. Then the
//! input is deflated and inflated back, which must give it unchanged.
//! Spec: specs/tooling/fuzz.md.
#![no_main]
#![forbid(unsafe_code)]

use jpdf_backends::MinizFlate;
use jpdf_traits::{CompressionLevel, DecodeLimits, DecodeStatus, Deflate, FlateFormat, Inflate};
use libfuzzer_sys::fuzz_target;

/// Output cap for the inflate calls: far above what a small input decodes to unless it is a
/// bomb, which must stop at the cap.
const CAP: usize = 1 << 20;

fuzz_target!(|data: &[u8]| {
    let capped = DecodeLimits {
        max_output_bytes: CAP,
        ..DecodeLimits::default()
    };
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
