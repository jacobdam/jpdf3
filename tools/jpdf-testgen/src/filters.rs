//! Encoders for the `filters` fuzz target's structure template (specs/tooling/fuzz.md): the
//! fuzz bytes encoded with ASCIIHexDecode, ASCII85Decode or RunLengthDecode (ISO 32000-2
//! §7.4.2, §7.4.3, §7.4.5), so the fuzzer reaches every decoder branch from an empty corpus and
//! the decoder's output can be checked against the bytes. The ASCII85 vectors in the tests come
//! from CPython's `base64.a85encode`, an independent implementation.

/// `data` as ASCIIHexDecode data: upper-case digit pairs, a line feed between 32-byte chunks, `>`.
pub fn ascii_hex_encode(data: &[u8]) -> Vec<u8> {
    let digit =
        |d: u8| char::from_digit(u32::from(d), 16).map_or(b'?', |c| c.to_ascii_uppercase() as u8);
    let mut out = Vec::new();
    for (i, chunk) in data.chunks(32).enumerate() {
        if i > 0 {
            out.push(b'\n');
        }
        for b in chunk {
            out.extend([digit(b >> 4), digit(b & 15)]);
        }
    }
    out.push(b'>');
    out
}

/// `data` as ASCII85Decode data: `z` for a whole zero group, a final partial group of k bytes
/// as k + 1 characters, a space between every 10 groups, then `~>`.
pub fn ascii85_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for (i, chunk) in data.chunks(4).enumerate() {
        if i > 0 && i.is_multiple_of(10) {
            out.push(b' ');
        }
        let mut group = [0u8; 4];
        for (slot, b) in group.iter_mut().zip(chunk) {
            *slot = *b;
        }
        let mut value = u32::from_be_bytes(group);
        if chunk.len() == 4 && value == 0 {
            out.push(b'z');
            continue;
        }
        let mut digits = [0u8; 5];
        for d in digits.iter_mut().rev() {
            *d = u8::try_from(value.wrapping_rem(85)).map_or(b'?', |v| v.wrapping_add(b'!'));
            value = value.wrapping_div(85);
        }
        out.extend(digits.iter().take(chunk.len().saturating_add(1)));
    }
    out.extend_from_slice(b"~>");
    out
}

/// `data` as RunLengthDecode data: a run of 2 to 128 equal bytes as a repeat, other bytes as
/// literal runs of at most 128, then the end marker 128.
pub fn run_length_encode(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut literal: Vec<u8> = Vec::new();
    let flush = |out: &mut Vec<u8>, literal: &mut Vec<u8>| {
        for chunk in literal.chunks(128) {
            out.push(u8::try_from(chunk.len().saturating_sub(1)).unwrap_or(0));
            out.extend_from_slice(chunk);
        }
        literal.clear();
    };
    let mut rest = data;
    while let Some(&first) = rest.first() {
        let run = rest.iter().take(128).take_while(|b| **b == first).count();
        if run >= 2 {
            flush(&mut out, &mut literal);
            out.push(u8::try_from(257usize.saturating_sub(run)).unwrap_or(0));
            out.push(first);
        } else {
            literal.push(first);
        }
        rest = rest.get(run..).unwrap_or_default();
    }
    flush(&mut out, &mut literal);
    out.push(128);
    out
}

/// Seeds for `filters`, each read raw and encoded by the template, at most 4096 bytes
/// (libFuzzer's default length, which a longer seed would raise): plain text, a zero group,
/// long runs and a byte ramp; and three whose raw part (after the 3-byte header) is LZWDecode
/// data: ISO 32000-2 §7.4.4.2's example, the encoding of 6000 bytes whose codes take every
/// width (a clear mid-stream needs more than 4096 bytes of codes; the template makes one from
/// 4096 varied bytes), and PNG rows (`/Predictor 12`, 3 colors, 8 bits, 10 columns, which the
/// header and the stream's first byte pick, [`crate::PredictorCase::from_fuzz_bytes`]); and
/// three whose raw part is a FlateDecode (zlib) stream: text in a stored block, 259 bytes from a
/// literal and a fixed-Huffman copy, and the same PNG rows in stored blocks.
pub fn filters_seeds() -> Vec<(&'static str, Vec<u8>)> {
    let mut x: u32 = 7;
    let varied: Vec<u8> = (0..6000)
        .map(|_| {
            x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
            b"abcdefgh"
                .get(usize::try_from(x.wrapping_shr(16) % 8).unwrap_or(0))
                .copied()
                .unwrap_or(b'a')
        })
        .collect();
    // 1361 = 3 + 7 × 2 + 28 × 3 + 140 × 9 picks the case above; the stream's first byte, the
    // top byte of the pick, is 0x80 for LZW (a clear code's first 8 bits) and 0x78 for zlib.
    let header = |top: u32| {
        let y = (1361u32.wrapping_add(8960).wrapping_sub((top << 24) % 8960)) % 8960;
        let [h0, h1, h2, _] = y.to_le_bytes();
        [h0, h1, h2]
    };
    let case = crate::PredictorCase {
        predictor: 12,
        colors: 3,
        bits: 8,
        columns: 10,
    };
    let rows = case.rows_of(varied.get(..2000).unwrap_or_default());
    let png = case.encode(&rows);
    // A literal `a`, then a copy of 258 bytes from distance 1 (RFC 1951 §3.2.5).
    let copy = crate::deflate_from_fuzz_ops(&[0, b'a', 1, 255, 0, 0]);
    vec![
        ("text.bin", b"Hello world, ASCII85 and hex".to_vec()),
        ("zeros.bin", [&[0u8; 9][..], b"ab"].concat()),
        ("runs.bin", [&[7u8; 300][..], b"xyz", &[1u8; 2]].concat()),
        ("ramp.bin", (0u8..=255).collect()),
        (
            "lzw-iso.bin",
            b"\0\xff\xff\x80\x0b\x60\x50\x22\x0c\x0c\x85\x01".to_vec(),
        ),
        (
            "lzw-widths.bin",
            [&[5u8, 0, 0x40][..], &crate::lzw_encode(&varied, true)].concat(),
        ),
        (
            "lzw-png.bin",
            [&header(0x80)[..], &crate::lzw_encode(&png, true)].concat(),
        ),
        (
            "flate-stored.bin",
            [
                &[4u8, 0, 1][..],
                &crate::zlib_stored(b"FlateDecode, stored"),
            ]
            .concat(),
        ),
        (
            "flate-copy.bin",
            [&[9u8, 0x10, 0][..], &crate::zlib_wrap(&copy, &[b'a'; 259])].concat(),
        ),
        (
            "flate-png.bin",
            [&header(0x78)[..], &crate::zlib_stored(&png)].concat(),
        ),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ascii85_matches_cpython() {
        // (input, base64.a85encode(input)); the encoder adds `~>`.
        let cases: &[(&[u8], &[u8])] = &[
            (b"Hello world", b"87cURD]j7BEbo7"),
            (b"\0\0\0\0", b"z"),
            (b"\xff\xff\xff\xff", b"s8W-!"),
            (b"A", b"5l"),
            (b"AB", b"5sb"),
            (b"ABC", b"5sdp"),
            (b"ABCD", b"5sdq,"),
            (b"\0\0\0\0ABCDE", b"z5sdq,70"),
            (b"", b""),
        ];
        for (input, expected) in cases {
            assert_eq!(ascii85_encode(input), [*expected, b"~>"].concat());
        }
    }

    #[test]
    fn ascii_hex_and_run_length_shapes() {
        assert_eq!(ascii_hex_encode(b"\x01\xab"), b"01AB>");
        assert_eq!(
            ascii_hex_encode(&[0u8; 33])
                .iter()
                .filter(|b| **b == b'\n')
                .count(),
            1
        );
        assert_eq!(run_length_encode(b"abccc"), b"\x01ab\xfec\x80");
        assert_eq!(run_length_encode(&[5u8; 130]), b"\x81\x05\xff\x05\x80");
        let literal: Vec<u8> = (0u8..=129).collect();
        let encoded = run_length_encode(&literal);
        let at = |i: usize| encoded.get(i).copied();
        assert_eq!((at(0), at(129), at(130)), (Some(127), Some(1), Some(128)));
        assert_eq!(run_length_encode(b""), b"\x80");
    }

    /// The LZW and FlateDecode seeds' header picks what their docs say: each PNG seed's first
    /// four bytes give `/Predictor 12`, 3 colors, 8 bits, 10 columns, and its stream is whole
    /// rows. CPython's `zlib.decompress` read the three FlateDecode seeds' raw parts as their
    /// docs say (checked once, 2026-12-11).
    #[test]
    fn seeds_pick_their_cases() {
        let seeds = filters_seeds();
        let get = |name: &str| {
            seeds
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, b)| b.clone())
                .unwrap_or_default()
        };
        for (name, top) in [("lzw-png.bin", 0x80), ("flate-png.bin", 0x78)] {
            let png = get(name);
            let case = crate::PredictorCase::from_fuzz_bytes([png[0], png[1], png[2], png[3]]);
            assert_eq!(
                (case.predictor, case.colors, case.bits, case.columns),
                (12, 3, 8, 10),
                "{name}"
            );
            assert_eq!(png[3], top, "{name}");
        }
        let rows = (2000 / 30) * 30;
        let flate_png = get("flate-png.bin");
        assert_eq!(flate_png.len(), 3 + 2 + 5 + rows / 30 * 31 + 4);
        let stored = crate::zlib_stored(b"FlateDecode, stored");
        assert_eq!(get("flate-stored.bin").get(3..), Some(&stored[..]));
        let copy = crate::deflate_from_fuzz_ops(&[0, b'a', 1, 255, 0, 0]);
        let copy = crate::zlib_wrap(&copy, &[b'a'; 259]);
        assert_eq!(get("flate-copy.bin").get(3..), Some(&copy[..]));
        assert_eq!(get("lzw-iso.bin")[3], 0x80);
        let (widths, stats) = crate::lzw::lzw_codes(&varied_6000(), true, true);
        assert_eq!(get("lzw-widths.bin").get(3..), Some(&widths[..]));
        assert_eq!(stats.widths, 0b1_1110_0000_0000, "9 to 12 bits");
        for (name, bytes) in &seeds {
            assert!(bytes.len() <= 4096, "{name}: {}", bytes.len());
        }
    }

    /// The bytes `lzw-widths.bin` encodes (filters_seeds's generator).
    fn varied_6000() -> Vec<u8> {
        let mut x: u32 = 7;
        (0..6000)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                b"abcdefgh"[usize::try_from(x.wrapping_shr(16) % 8).unwrap_or(0)]
            })
            .collect()
    }
}
