use super::*;

fn limits(cap: usize) -> DecodeLimits {
    DecodeLimits {
        max_output_bytes: cap,
        ..DecodeLimits::default()
    }
}

fn unlimited() -> DecodeLimits {
    DecodeLimits::default()
}

/// Text that compresses (repeats) but isn't trivial, `n` bytes.
fn text(n: usize) -> Vec<u8> {
    b"jpdf flate adapter test line 0123456789\n"
        .iter()
        .copied()
        .cycle()
        .take(n)
        .collect()
}

/// Bytes that don't compress (xorshift), `n` bytes.
fn noise(n: usize, seed: u32) -> Vec<u8> {
    let mut x = seed | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            x.to_le_bytes().first().copied().unwrap_or(0)
        })
        .collect()
}

fn deflated(plain: &[u8], format: FlateFormat) -> Vec<u8> {
    MinizFlate
        .deflate(plain, format, CompressionLevel::Default, &unlimited())
        .unwrap_or_default()
}

#[test]
fn passes_the_flate_conformance_suite() {
    let report = jpdf_traits::conformance::flate::run(&MinizFlate, &MinizFlate);
    assert!(report.passed(), "{report}");
}

/// ADR 0017 Requirements on future callers, item 4: at the exact cap the output passes and its
/// buffer's capacity is within the cap; one below fails. Sizes straddle the growth steps
/// (`MIN_OUTPUT`, its doublings) and the first buffer's estimate from the input length.
#[test]
fn inflate_capacity_stays_within_the_cap_at_the_exact_boundary() {
    let sizes = "0 1 4095 4096 4097 8193 20000 65537 300000";
    for n in sizes.split(' ').filter_map(|s| s.parse::<usize>().ok()) {
        for plain in [text(n), noise(n, 7)] {
            for format in [FlateFormat::Zlib, FlateFormat::Raw] {
                let encoded = deflated(&plain, format);
                let at = MinizFlate.inflate(&encoded, format, &limits(n));
                let Ok(d) = at else {
                    panic!("{n} {format:?}: at the cap: {at:?}");
                };
                assert_eq!(d.status, DecodeStatus::Complete, "{n} {format:?}");
                assert!(d.value == plain, "{n} {format:?}: wrong bytes");
                assert!(
                    d.value.capacity() <= n,
                    "{n} {format:?}: capacity {}",
                    d.value.capacity()
                );
                if let Some(below) = n.checked_sub(1) {
                    let over = MinizFlate.inflate(&encoded, format, &limits(below));
                    assert_eq!(
                        over,
                        Err(BackendError::LimitExceeded("output")),
                        "{n} {format:?}"
                    );
                }
            }
        }
    }
}

/// The output buffer never grows (specs/core/memory-budget.md, the requirement on
/// jpdf-filters): its capacity is the first buffer when the output fits there, else exactly the
/// output's length, at an unlimited cap and at the cap equal to the output; one below is over
/// the limit. Zeros and text compress, so their first buffer (twice the input) is short and the
/// counting pass runs; noise doesn't, so it fits its first buffer. The sizes straddle
/// `MIN_OUTPUT` and the counting window's first fill and wraps.
#[test]
fn inflate_never_grows_its_buffer() {
    let sizes = "10 4096 4097 32767 32768 32769 65536 65537 100000 1048576";
    for n in sizes.split(' ').filter_map(|s| s.parse::<usize>().ok()) {
        for (name, plain) in [
            ("zeros", vec![0; n]),
            ("text", text(n)),
            ("noise", noise(n, 5)),
        ] {
            for format in [FlateFormat::Zlib, FlateFormat::Raw] {
                let encoded = deflated(&plain, format);
                let first = first_len(encoded.len(), usize::MAX);
                if name != "noise" && n > MIN_OUTPUT {
                    assert!(first < n, "{name} {n}: the counting pass must run");
                }
                for cap in [usize::MAX, n] {
                    let d = MinizFlate.inflate(&encoded, format, &limits(cap));
                    let Ok(d) = d else {
                        panic!("{name} {n} {format:?} at {cap}: {d:?}");
                    };
                    assert!(d.value == plain, "{name} {n} {format:?}: wrong bytes");
                    assert_eq!(d.status, DecodeStatus::Complete);
                    let expected = if n > first { n } else { first.min(cap) };
                    assert_eq!(
                        d.value.capacity(),
                        expected,
                        "{name} {n} {format:?} at {cap}"
                    );
                }
                assert_eq!(
                    MinizFlate.inflate(&encoded, format, &limits(n - 1)),
                    Err(BackendError::LimitExceeded("output")),
                    "{name} {n} {format:?}"
                );
            }
        }
    }
}

/// Fuzz-template ops: `n` bytes of noise in stored blocks of at most 255 bytes.
fn stored_ops(n: usize) -> Vec<u8> {
    let data = noise(n, 21);
    let mut ops = Vec::new();
    for chunk in data.chunks(255) {
        ops.extend([3, u8::try_from(chunk.len()).unwrap_or(0)]);
        ops.extend_from_slice(chunk);
    }
    ops
}

/// Fuzz-template op: a copy of 258 bytes from `dist` bytes back (1 to 32 768).
fn copy_op(dist: usize) -> [u8; 4] {
    let [d0, d1, ..] = dist.saturating_sub(1).to_le_bytes();
    [1, 255, d0, d1]
}

/// The counting pass decodes into a window that is non-wrapping until it is first full, so a
/// distance past the start of the output is `Malformed` there as in a buffer of the output's
/// length, not counted as a copy of the window's zeros (which would make an over-cap stream
/// `LimitExceeded`). After the window wraps, the largest distances copy the right bytes.
#[test]
fn the_counting_pass_refuses_a_distance_past_the_start() {
    // A literal and 38 copies of distance 1 (9805 bytes from a few hundred bytes of input, so
    // the first buffer is `MIN_OUTPUT` and the copy from `dist` back is past it, where only the
    // counting pass sees it), then 80 copies of distance 1: 30 703 bytes when it is valid.
    let ops = |dist: usize| {
        let mut ops = vec![0, b'x'];
        for _ in 0..38 {
            ops.extend(copy_op(1));
        }
        ops.extend(copy_op(dist));
        for _ in 0..80 {
            ops.extend(copy_op(1));
        }
        ops
    };
    for dist in [9806, 20_000, 32_768] {
        let stream = jpdf_testgen::deflate_from_fuzz_ops(&ops(dist));
        assert_eq!(first_len(stream.len(), usize::MAX), MIN_OUTPUT);
        for cap in [usize::MAX, 30_703, 15_000] {
            assert_eq!(
                MinizFlate.inflate(&stream, FlateFormat::Raw, &limits(cap)),
                Err(BackendError::Malformed("invalid flate data")),
                "distance {dist} at cap {cap}"
            );
        }
    }
    // Its neighbor: a copy from exactly the start.
    let data = ops(9805);
    let stream = jpdf_testgen::deflate_from_fuzz_ops(&data);
    let plain = model_of_fuzz_ops(&data).unwrap_or_default();
    assert_eq!(plain.len(), 30_703);
    let d = MinizFlate.inflate(&stream, FlateFormat::Raw, &limits(30_703));
    assert_eq!(
        d.map(|d| (d.status, d.value.capacity(), d.value == plain)),
        Ok((DecodeStatus::Complete, 30_703, true))
    );
    assert_eq!(
        MinizFlate.inflate(&stream, FlateFormat::Raw, &limits(15_000)),
        Err(BackendError::LimitExceeded("output"))
    );
    // Past the first window fill: copies from 32 768 and 32 767 back, through the wrap, then
    // 200 copies of distance 1 so the first buffer is short of the output.
    let mut data = stored_ops(40_000);
    data.extend(copy_op(32_768));
    data.extend(copy_op(32_767));
    for _ in 0..200 {
        data.extend(copy_op(1));
    }
    let stream = jpdf_testgen::deflate_from_fuzz_ops(&data);
    let plain = model_of_fuzz_ops(&data).unwrap_or_default();
    assert_eq!(plain.len(), 92_116);
    assert!(first_len(stream.len(), usize::MAX) < 92_116);
    let d = MinizFlate.inflate(&stream, FlateFormat::Raw, &unlimited());
    assert_eq!(
        d.map(|d| (d.status, d.value == plain)),
        Ok((DecodeStatus::Complete, true))
    );
}

/// Every cut of streams whose output passes the first buffer and the counting window: the
/// counted length is what the second pass decodes, a prefix of the plaintext, the same at the
/// cap equal to it, over the limit one below.
#[test]
fn every_cut_counts_what_the_second_pass_decodes() {
    for plain in [text(70_000), vec![0; 70_000]] {
        let raw = deflated(&plain, FlateFormat::Raw);
        let mut past_window = 0;
        for cut in 1..raw.len() {
            let prefix = raw.get(..cut).unwrap_or(&[]);
            let Ok(full) = MinizFlate.inflate(prefix, FlateFormat::Raw, &unlimited()) else {
                continue;
            };
            let n = full.value.len();
            assert!(plain.starts_with(&full.value), "cut {cut}");
            if n > WINDOW {
                past_window += 1;
            }
            let at = MinizFlate.inflate(prefix, FlateFormat::Raw, &limits(n));
            assert_eq!(at, Ok(full), "cut {cut}");
            if let Some(below) = n.checked_sub(1) {
                assert_eq!(
                    MinizFlate.inflate(prefix, FlateFormat::Raw, &limits(below)),
                    Err(BackendError::LimitExceeded("output")),
                    "cut {cut}"
                );
            }
        }
        assert!(past_window > 0);
    }
}

#[test]
fn deflate_capacity_stays_within_the_cap_at_the_exact_boundary() {
    let sizes = "0 1 5000 70000 300000";
    for n in sizes.split(' ').filter_map(|s| s.parse::<usize>().ok()) {
        for plain in [text(n), noise(n, 9)] {
            for format in [FlateFormat::Zlib, FlateFormat::Raw] {
                let level = CompressionLevel::Default;
                let reference = deflated(&plain, format);
                let len = reference.len();
                let at = MinizFlate.deflate(&plain, format, level, &limits(len));
                let Ok(out) = at else {
                    panic!("{n} {format:?}: at the cap: {at:?}");
                };
                assert!(
                    out == reference,
                    "{n} {format:?}: output depends on the cap"
                );
                assert!(out.capacity() <= len, "{n} {format:?}: {}", out.capacity());
                let below = len.saturating_sub(1);
                assert_eq!(
                    MinizFlate.deflate(&plain, format, level, &limits(below)),
                    Err(BackendError::LimitExceeded("output")),
                    "{n} {format:?}"
                );
            }
        }
    }
}

#[test]
fn inflate_errors_map_to_their_variants() {
    // BFINAL = 1, BTYPE = 11 (reserved, RFC 1951 §3.2.3): miniz_oxide's `Failed`.
    assert_eq!(
        MinizFlate.inflate(&[0x07], FlateFormat::Raw, &unlimited()),
        Err(BackendError::Malformed("invalid flate data"))
    );
    // CM = 7 is not deflate (RFC 1950 §2.2): 0x77 with FLG 0x09 passes FCHECK
    // (0x7709 = 31 × 983), so only the CM check rejects it; 0x78 0x01 is a valid header.
    let mut bad_header = deflated(b"abc", FlateFormat::Zlib);
    assert_eq!(bad_header.get(..1), Some(&[0x78][..]));
    if let (Some(cmf), Some(flg)) = (bad_header.first().copied(), bad_header.get(1).copied()) {
        assert_eq!((u16::from(cmf) << 8 | u16::from(flg)) % 31, 0);
    }
    let mut good_header = bad_header.clone();
    for (header, cmf, flg) in [
        (&mut bad_header, 0x77, 0x09),
        (&mut good_header, 0x78, 0x01),
    ] {
        assert_eq!((u16::from(cmf) << 8 | u16::from(flg)) % 31, 0);
        if let Some(h) = header.get_mut(..2) {
            h.copy_from_slice(&[cmf, flg]);
        }
    }
    assert_eq!(
        MinizFlate
            .inflate(&good_header, FlateFormat::Zlib, &unlimited())
            .map(|d| d.value),
        Ok(b"abc".to_vec())
    );
    assert_eq!(
        MinizFlate.inflate(&bad_header, FlateFormat::Zlib, &unlimited()),
        Err(BackendError::Malformed("invalid flate data"))
    );
    // With the buffer already at the cap (caps 1 and 2 are below the first buffer's 4096
    // bytes), `Failed` is still `Malformed`: only `HasMoreOutput` at the cap runs the probe,
    // which reports a failed state as output past the cap.
    for cap in [1, 2] {
        for (input, format) in [
            (&[0x07][..], FlateFormat::Raw),
            (&bad_header[..], FlateFormat::Zlib),
        ] {
            assert_eq!(
                MinizFlate.inflate(input, format, &limits(cap)),
                Err(BackendError::Malformed("invalid flate data")),
                "{input:?} {format:?} cap {cap}"
            );
        }
    }
    // Nothing decodable: `Truncated`, in both formats; a zlib header alone has no output.
    let zlib = deflated(b"abc", FlateFormat::Zlib);
    for (input, format) in [
        (&[][..], FlateFormat::Raw),
        (&[][..], FlateFormat::Zlib),
        (zlib.get(..2).unwrap_or(&[]), FlateFormat::Zlib),
    ] {
        assert_eq!(
            MinizFlate.inflate(input, format, &unlimited()),
            Err(BackendError::Truncated),
            "{input:?} {format:?}"
        );
    }
}

#[test]
fn inflate_salvages_a_truncated_stream_and_tolerates_a_bad_checksum() {
    let plain = noise(5000, 3);
    let zlib = deflated(&plain, FlateFormat::Zlib);
    // Cut inside the Adler-32 trailer: every byte decoded, reported as truncated.
    let cut = zlib.get(..zlib.len().saturating_sub(2)).unwrap_or(&[]);
    let d = MinizFlate.inflate(cut, FlateFormat::Zlib, &unlimited());
    assert_eq!(
        d.as_ref().map(|d| (d.status, d.value == plain)),
        Ok((DecodeStatus::Truncated, true))
    );
    // Cut in the middle: a non-empty prefix.
    let half = zlib.get(..zlib.len() / 2).unwrap_or(&[]);
    let d = MinizFlate.inflate(half, FlateFormat::Zlib, &unlimited());
    let Ok(d) = d else {
        panic!("{d:?}");
    };
    assert_eq!(d.status, DecodeStatus::Truncated);
    assert!(!d.value.is_empty() && plain.starts_with(&d.value));
    // A truncated stream whose decoded bytes fill the cap exactly is truncated, not over the
    // cap (R1.1 of PR #724: this input under a cap of 10 was `LimitExceeded`).
    let ten = deflated(b"abcdefghij", FlateFormat::Raw);
    let cut = ten.get(..ten.len().saturating_sub(1)).unwrap_or(&[]);
    for cap in [10, 11, 1 << 20] {
        let d = MinizFlate.inflate(cut, FlateFormat::Raw, &limits(cap));
        assert_eq!(
            d.map(|d| (d.status, d.value)),
            Ok((DecodeStatus::Truncated, b"abcdefghij".to_vec())),
            "cap {cap}"
        );
    }
    assert_eq!(
        MinizFlate.inflate(cut, FlateFormat::Raw, &limits(9)),
        Err(BackendError::LimitExceeded("output"))
    );
    // `4b 04` (S1.2 of PR #724): a fixed block with the literal `a`, cut before its end code.
    // CPython's zlib also gives `a` and an unfinished stream.
    for cap in [1, 2] {
        let d = MinizFlate.inflate(&[0x4b, 0x04], FlateFormat::Raw, &limits(cap));
        assert_eq!(
            d.map(|d| (d.status, d.value.capacity() <= cap, d.value)),
            Ok((DecodeStatus::Truncated, true, b"a".to_vec())),
            "cap {cap}"
        );
    }
    assert_eq!(
        MinizFlate.inflate(&[0x4b, 0x04], FlateFormat::Raw, &limits(0)),
        Err(BackendError::LimitExceeded("output"))
    );
    // A stored block cut short with its bytes filling the cap (R2.1 of PR #724): truncated at
    // the cap and above, over the limit one below. CPython's zlib also gives the prefix with
    // `eof` false. Raw and zlib, LEN 2 cut after 1 byte, and LEN 5000 cut after 4096.
    let mut long = vec![0x01, 0x88, 0x13, 0x77, 0xec];
    long.extend(noise(4096, 11));
    let cases: [(Vec<u8>, FlateFormat, usize); 3] = [
        (
            vec![0x01, 0x02, 0x00, 0xfd, 0xff, 0x61],
            FlateFormat::Raw,
            1,
        ),
        (
            vec![0x78, 0x01, 0x01, 0x02, 0x00, 0xfd, 0xff, 0x61],
            FlateFormat::Zlib,
            1,
        ),
        (long, FlateFormat::Raw, 4096),
    ];
    for (input, format, n) in &cases {
        for cap in [*n, n + 1, 1 << 20] {
            let d = MinizFlate.inflate(input, *format, &limits(cap));
            let Ok(d) = d else {
                panic!("{format:?} {n} at cap {cap}: {d:?}");
            };
            assert_eq!(
                (d.status, d.value.len()),
                (DecodeStatus::Truncated, *n),
                "cap {cap}"
            );
            assert!(d.value.capacity() <= cap);
        }
        assert_eq!(
            MinizFlate.inflate(input, *format, &limits(n - 1)),
            Err(BackendError::LimitExceeded("output")),
            "{format:?} {n}"
        );
    }
    // Every cut of a stream of stored blocks (noise does not compress) and of a Huffman-coded
    // one, at the cap equal to what the cut decodes to: never `LimitExceeded`.
    for plain in [noise(9000, 12), text(9000)] {
        let raw = deflated(&plain, FlateFormat::Raw);
        for cut in (1..raw.len()).step_by(7) {
            let prefix = raw.get(..cut).unwrap_or(&[]);
            let Ok(full) = MinizFlate.inflate(prefix, FlateFormat::Raw, &unlimited()) else {
                continue;
            };
            let at = MinizFlate.inflate(prefix, FlateFormat::Raw, &limits(full.value.len()));
            assert_eq!(at, Ok(full), "cut {cut}");
        }
    }
    // Output past the cap is still over the limit at the cap, whatever is pending: a copy of
    // distance 1 (zeros), a long-distance copy (a repeated noise block), a literal (noise in a
    // fixed block, which the template writes).
    let zeros = deflated(&[0; 10_000], FlateFormat::Raw);
    let mut repeated = noise(3000, 13);
    repeated.extend(noise(3000, 13));
    let repeated_raw = deflated(&repeated, FlateFormat::Raw);
    let literals = jpdf_testgen::deflate_from_fuzz_ops(&[0, b'a', 0, b'b', 0, b'c']);
    for (input, n) in [(&zeros, 10_000), (&repeated_raw, 6000), (&literals, 3)] {
        for cap in [0, 1, n / 2, n - 1] {
            assert_eq!(
                MinizFlate.inflate(input, FlateFormat::Raw, &limits(cap)),
                Err(BackendError::LimitExceeded("output")),
                "{n} at cap {cap}"
            );
        }
        let d = MinizFlate.inflate(input, FlateFormat::Raw, &limits(n));
        assert_eq!(d.map(|d| d.status), Ok(DecodeStatus::Complete), "{n}");
    }
    // A wrong Adler-32: the same bytes, complete.
    let mut bad_sum = zlib.clone();
    if let Some(last) = bad_sum.last_mut() {
        *last ^= 0x5a;
    }
    let d = MinizFlate.inflate(&bad_sum, FlateFormat::Zlib, &unlimited());
    assert_eq!(
        d.map(|d| (d.status, d.value == plain)),
        Ok((DecodeStatus::Complete, true))
    );
}

#[test]
fn a_zero_cap_accepts_only_empty_output() {
    for format in [FlateFormat::Zlib, FlateFormat::Raw] {
        let empty = deflated(&[], format);
        let d = MinizFlate.inflate(&empty, format, &limits(0));
        assert_eq!(
            d.map(|d| (d.status, d.value.len(), d.value.capacity())),
            Ok((DecodeStatus::Complete, 0, 0)),
            "{format:?}"
        );
        let one = deflated(b"x", format);
        assert_eq!(
            MinizFlate.inflate(&one, format, &limits(0)),
            Err(BackendError::LimitExceeded("output")),
            "{format:?}"
        );
        // Deflate always writes at least an end-of-stream block.
        assert_eq!(
            MinizFlate.deflate(&[], format, CompressionLevel::Default, &limits(0)),
            Err(BackendError::LimitExceeded("output")),
            "{format:?}"
        );
    }
}

/// The three levels are three different settings: an adapter that mapped them all to one
/// level would pass the suite's round trips.
#[test]
fn compression_levels_differ() {
    // Words in random order: many matches of varied length and distance, so a deeper search
    // finds better ones (periodic text compresses the same at every level).
    let words = "page font stream object xref trailer catalog annotation form field \
                 signature image filter encrypt outline metadata";
    let words: Vec<&str> = words.split_whitespace().collect();
    let mut plain = Vec::new();
    for b in noise(40_000, 5) {
        if let Some(w) = words.get(usize::from(b) % words.len()) {
            plain.extend_from_slice(w.as_bytes());
            plain.push(b' ');
        }
    }
    let out: Vec<Vec<u8>> = [
        CompressionLevel::Fastest,
        CompressionLevel::Default,
        CompressionLevel::Best,
    ]
    .into_iter()
    .map(|level| {
        MinizFlate
            .deflate(&plain, FlateFormat::Raw, level, &unlimited())
            .unwrap_or_default()
    })
    .collect();
    let [fastest, default, best] = out.as_slice() else {
        panic!("three outputs");
    };
    assert!(fastest != default && default != best && fastest != best);
    // 57 119, 37 748 and 36 016 bytes with miniz_oxide 0.8.9.
    assert!(best.len() < default.len() && default.len() < fastest.len());
}

#[test]
fn sizes_grow_within_the_cap() {
    assert_eq!(first_len(0, 0), 0);
    assert_eq!(first_len(0, 100), 100);
    assert_eq!(first_len(0, usize::MAX), MIN_OUTPUT);
    assert_eq!(first_len(10_000, usize::MAX), 20_000);
    assert_eq!(first_len(usize::MAX, 7), 7);
    assert_eq!(grown_len(0, 1, usize::MAX), MIN_OUTPUT);
    assert_eq!(
        grown_len(MIN_OUTPUT, MIN_OUTPUT + 1, usize::MAX),
        2 * MIN_OUTPUT
    );
    assert_eq!(
        grown_len(MIN_OUTPUT, 3 * MIN_OUTPUT, usize::MAX),
        3 * MIN_OUTPUT
    );
    assert_eq!(
        grown_len(MIN_OUTPUT, MIN_OUTPUT + 1, MIN_OUTPUT + 1),
        MIN_OUTPUT + 1
    );
    assert_eq!(grown_len(usize::MAX, usize::MAX, usize::MAX), usize::MAX);
}

#[test]
fn a_refused_charge_is_a_memory_limit() {
    for e in [
        jpdf_mem::MemError::Alloc,
        jpdf_mem::MemError::Overflow,
        jpdf_mem::MemError::SoftCap { requested: 1 },
    ] {
        assert_eq!(
            mem::<()>(Err(e)),
            Err(BackendError::LimitExceeded("memory"))
        );
    }
    assert_eq!(mem(Ok(3)), Ok(3));
}

/// What `jpdf_testgen::deflate_from_fuzz_ops` means, computed directly: the plaintext, or
/// `None` when a copy reaches before the start of the output.
fn model_of_fuzz_ops(data: &[u8]) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::new();
    let mut bytes = data.iter().copied();
    let mut ops = 0;
    while let Some(op) = bytes.next() {
        if ops >= jpdf_testgen::MAX_FLATE_OPS {
            break;
        }
        ops = ops.saturating_add(1);
        match op & 3 {
            0 => match bytes.next() {
                Some(b) => out.push(b),
                None => break,
            },
            1 => {
                let (Some(l), Some(d0), Some(d1)) = (bytes.next(), bytes.next(), bytes.next())
                else {
                    break;
                };
                let dist = ((usize::from(d0) | usize::from(d1) << 8) % 32_768).saturating_add(1);
                let start = out.len().checked_sub(dist)?;
                for i in 0..usize::from(l).saturating_add(3) {
                    let b = *out.get(start.saturating_add(i))?;
                    out.push(b);
                }
            }
            2 => {}
            _ => {
                let Some(n) = bytes.next() else { break };
                out.extend(bytes.by_ref().take(usize::from(n)));
            }
        }
    }
    Some(out)
}

/// The fuzz template's streams decode to what their ops say, so the fuzzer explores valid
/// streams and not just rejections; an op whose copy reaches too far back is `Malformed`.
#[test]
fn the_fuzz_template_decodes_to_its_ops() {
    let mut inputs: Vec<Vec<u8>> = jpdf_testgen::flate_seeds()
        .into_iter()
        .map(|(_, data)| data)
        .collect();
    for seed in 1..200u32 {
        let len = usize::try_from(seed.saturating_mul(7) % 500).unwrap_or(0);
        let mut data = noise(len, seed);
        // Most random copies reach before the start; small distance bytes keep half of the
        // inputs valid.
        if seed % 2 == 0 {
            for (i, b) in data.iter_mut().enumerate() {
                if i % 4 != 0 {
                    *b %= 8;
                }
            }
        }
        inputs.push(data);
    }
    let mut valid = 0;
    for data in &inputs {
        let stream = jpdf_testgen::deflate_from_fuzz_ops(data);
        let got = MinizFlate.inflate(&stream, FlateFormat::Raw, &unlimited());
        match model_of_fuzz_ops(data) {
            Some(plain) => {
                valid += 1;
                assert_eq!(
                    got.map(|d| (d.status, d.value == plain)),
                    Ok((DecodeStatus::Complete, true)),
                    "{data:?}"
                );
            }
            None => assert_eq!(
                got,
                Err(BackendError::Malformed("invalid flate data")),
                "{data:?}"
            ),
        }
    }
    // 36 of the 203 inputs are valid with these seeds.
    assert!(valid >= 30, "only {valid} valid inputs");
}
/// Length and a multiplicative hash, enough to notice changed output.
fn fingerprint(stream: &[u8]) -> (usize, u32) {
    let hash = stream
        .iter()
        .fold(17u32, |h, &b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
    (stream.len(), hash)
}

/// `Deflate`'s output for two inputs at every level and format, read once by an independent
/// decoder: CPython's `zlib.decompress` (`wbits` 15 for zlib, −15 for raw) gave back each input
/// (2026-11-30, PR #724 R1.2). A change of these streams (a miniz_oxide bump, another level
/// mapping) fails here and must be re-checked that way.
#[test]
fn deflate_output_is_what_an_independent_inflater_read() {
    let mut got = Vec::new();
    for plain in [text(3000), noise(1000, 4)] {
        for format in [FlateFormat::Zlib, FlateFormat::Raw] {
            for level in [
                CompressionLevel::Fastest,
                CompressionLevel::Default,
                CompressionLevel::Best,
            ] {
                let out = MinizFlate.deflate(&plain, format, level, &unlimited());
                got.push(out.map(|o| fingerprint(&o)));
            }
        }
    }
    // Text then noise; within each, zlib then raw, each at Fastest, Default, Best.
    let want: Vec<Result<(usize, u32), BackendError>> = vec![
        Ok((84, 1_654_489_856)),
        Ok((73, 999_978_493)),
        Ok((73, 3_383_903_231)),
        Ok((78, 3_012_221_531)),
        Ok((67, 4_077_481_925)),
        Ok((67, 4_077_481_925)),
        Ok((1011, 3_069_397_060)),
        Ok((1011, 1_906_902_281)),
        Ok((1011, 4_018_884_747)),
        Ok((1005, 1_736_936_316)),
        Ok((1005, 1_736_936_316)),
        Ok((1005, 1_736_936_316)),
    ];
    assert_eq!(got, want);
}
