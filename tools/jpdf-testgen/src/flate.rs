//! The `backend_flate` fuzz template: a raw deflate stream (RFC 1951) built from fuzz bytes,
//! so the fuzzer spends its time inside Huffman blocks, back-references and block sequences
//! instead of rediscovering the block header (ops/LESSONS.md, fuzz; specs/tooling/fuzz.md).

/// Most operations [`deflate_from_fuzz_ops`] reads; the rest of the input is ignored.
pub const MAX_FLATE_OPS: usize = 4096;

/// The `backend_flate` fuzz template. `data` is read as operations, one opcode byte each
/// (its low two bits) followed by its arguments, written into fixed-Huffman blocks (RFC 1951
/// §3.2.6) and stored blocks (§3.2.4):
///
/// - `0`, byte `b`: the literal `b`;
/// - `1`, bytes `l`, `d0`, `d1`: a copy of length `3 + l` (3 to 258) from distance
///   `1 + (d0 | d1 << 8) % 32768`, which may point before the start of the output (a stream
///   decoders must reject);
/// - `2`: end the current block and start a new fixed-Huffman one;
/// - `3`, byte `n`, then `n` bytes: end the current block and write a stored block of those
///   bytes, then continue in a new fixed-Huffman block.
///
/// The last block is marked final and the stream ends there; a missing argument ends the
/// input. Output size is linear in the input size: at most 3 bytes per input byte (a `3, 0`
/// op writes 6 bytes), plus 6 bytes.
pub fn deflate_from_fuzz_ops(data: &[u8]) -> Vec<u8> {
    let mut bits = BitWriter::default();
    let mut bytes = data.iter().copied();
    let mut ops = 0usize;
    start_fixed(&mut bits, false);
    while let Some(op) = bytes.next() {
        if ops >= MAX_FLATE_OPS {
            break;
        }
        ops = ops.saturating_add(1);
        match op & 3 {
            0 => {
                let Some(b) = bytes.next() else { break };
                literal(&mut bits, b);
            }
            1 => {
                let (Some(l), Some(d0), Some(d1)) = (bytes.next(), bytes.next(), bytes.next())
                else {
                    break;
                };
                let dist = (usize::from(d0) | usize::from(d1) << 8) % 32_768;
                copy(
                    &mut bits,
                    3usize.saturating_add(usize::from(l)),
                    dist.saturating_add(1),
                );
            }
            2 => {
                end_block(&mut bits);
                start_fixed(&mut bits, false);
            }
            _ => {
                let Some(n) = bytes.next() else { break };
                let stored: Vec<u8> = bytes.by_ref().take(usize::from(n)).collect();
                end_block(&mut bits);
                bits.lsb_first(0, 1); // BFINAL
                bits.lsb_first(0, 2); // BTYPE = 00, stored
                bits.align();
                let len = u16::try_from(stored.len()).unwrap_or(u16::MAX);
                bits.lsb_first(u32::from(len), 16);
                bits.lsb_first(u32::from(!len), 16);
                for b in stored {
                    bits.lsb_first(u32::from(b), 8);
                }
                start_fixed(&mut bits, false);
            }
        }
    }
    end_block(&mut bits);
    // An empty final stored block ends the stream: the blocks before it can't know they are
    // the last one.
    bits.lsb_first(1, 1);
    bits.lsb_first(0, 2);
    bits.align();
    bits.lsb_first(0, 16);
    bits.lsb_first(0xffff, 16);
    bits.finish()
}

/// Seed inputs for `backend_flate` in the [`deflate_from_fuzz_ops`] format: literals,
/// overlapping and long copies, block changes and a stored block.
pub fn flate_seeds() -> Vec<(&'static str, Vec<u8>)> {
    let mut text = Vec::new();
    for &b in b"jpdf flate seed " {
        text.extend([0, b]);
    }
    let mut copies = text.clone();
    copies.extend([1, 255, 15, 0, 1, 0, 0, 0, 2, 0, b'x', 1, 100, 1, 0]);
    let mut stored = text.clone();
    stored.extend([3, 5, b'h', b'e', b'l', b'l', b'o', 1, 10, 4, 0]);
    vec![
        ("literals.bin", text),
        ("copies.bin", copies),
        ("stored.bin", stored),
        ("too-far.bin", vec![0, b'a', 1, 0, 9, 0]),
    ]
}

/// The Adler-32 checksum of `data` (RFC 1950 §8.2).
pub fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &byte in data {
        a = a.wrapping_add(u32::from(byte)) % 65_521;
        b = b.wrapping_add(a) % 65_521;
    }
    b << 16 | a
}

/// `deflate`, a raw deflate stream, as a zlib stream (RFC 1950 §2.2): the header `78 01` (a
/// 32 KiB window, no preset dictionary), then the stream, then the Adler-32 of `decoded`, what
/// the stream decodes to.
pub fn zlib_wrap(deflate: &[u8], decoded: &[u8]) -> Vec<u8> {
    [&[0x78, 0x01][..], deflate, &adler32(decoded).to_be_bytes()].concat()
}

/// `data` as a zlib stream of stored blocks (RFC 1951 §3.2.4), each at most 65,535 bytes, the
/// last one final (one empty final block for no data).
pub fn zlib_stored(data: &[u8]) -> Vec<u8> {
    let mut deflate = Vec::new();
    let mut blocks = data.chunks(usize::from(u16::MAX)).peekable();
    if blocks.peek().is_none() {
        deflate.extend([1, 0, 0, 0xff, 0xff]);
    }
    while let Some(block) = blocks.next() {
        let len = u16::try_from(block.len()).unwrap_or(u16::MAX);
        deflate.push(u8::from(blocks.peek().is_none()));
        deflate.extend(len.to_le_bytes());
        deflate.extend((!len).to_le_bytes());
        deflate.extend_from_slice(block);
    }
    zlib_wrap(&deflate, data)
}

fn start_fixed(bits: &mut BitWriter, last: bool) {
    bits.lsb_first(u32::from(last), 1);
    bits.lsb_first(1, 2); // BTYPE = 01, fixed Huffman
}

fn end_block(bits: &mut BitWriter) {
    bits.code(0, 7); // symbol 256: 0000000
}

/// A literal in the fixed code: 0–143 are 8 bits from 0x30, 144–255 are 9 bits from 0x190.
fn literal(bits: &mut BitWriter, b: u8) {
    if b < 144 {
        bits.code(0x30_u32.saturating_add(u32::from(b)), 8);
    } else {
        bits.code(
            0x190_u32.saturating_add(u32::from(b.saturating_sub(144))),
            9,
        );
    }
}

// RFC 1951 §3.2.5 length and distance tables.
const LEN_BASE: [u16; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u16; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

/// A copy of `len` (3–258) bytes from `dist` (1–32768) back. Length symbols 257–279 are
/// 7-bit codes from 1, 280–285 are 8-bit codes from 0xc0; distances are 5-bit codes.
fn copy(bits: &mut BitWriter, len: usize, dist: usize) {
    let (code, extra) = split(&LEN_BASE, len);
    let sym = u32::try_from(code).unwrap_or(0).saturating_add(257);
    if sym < 280 {
        bits.code(sym.saturating_sub(256), 7);
    } else {
        bits.code(sym.saturating_sub(280).saturating_add(0xc0), 8);
    }
    bits.lsb_first(extra, LEN_EXTRA.get(code).copied().unwrap_or(0));
    let (code, extra) = split(&DIST_BASE, dist);
    bits.code(u32::try_from(code).unwrap_or(0), 5);
    bits.lsb_first(extra, DIST_EXTRA.get(code).copied().unwrap_or(0));
}

/// The code whose base is the largest at most `value`, and `value` minus that base.
fn split(base: &[u16], value: usize) -> (usize, u32) {
    let code = base
        .iter()
        .rposition(|&b| usize::from(b) <= value)
        .unwrap_or(0);
    let extra = base
        .get(code)
        .map_or(0, |&b| value.saturating_sub(usize::from(b)));
    (code, u32::try_from(extra).unwrap_or(0))
}

/// Writes bits least significant first into bytes (RFC 1951 §3.1.1).
#[derive(Default)]
struct BitWriter {
    out: Vec<u8>,
    acc: u8,
    used: u32,
}

impl BitWriter {
    fn bit(&mut self, bit: u32) {
        if bit & 1 == 1 {
            self.acc |= 1 << self.used;
        }
        self.used = self.used.saturating_add(1);
        if self.used == 8 {
            self.out.push(self.acc);
            self.acc = 0;
            self.used = 0;
        }
    }

    /// `n` bits of `value`, least significant first (header fields, extra bits).
    fn lsb_first(&mut self, value: u32, n: u32) {
        for i in 0..n {
            self.bit(value.checked_shr(i).unwrap_or(0));
        }
    }

    /// A Huffman code of `n` bits, most significant first.
    fn code(&mut self, code: u32, n: u32) {
        for i in (0..n).rev() {
            self.bit(code.checked_shr(i).unwrap_or(0));
        }
    }

    fn align(&mut self) {
        while self.used > 0 {
            self.bit(0);
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.used > 0 {
            self.out.push(self.acc);
        }
        self.out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stored block on its own, byte for byte (RFC 1951 §3.2.4). CPython's
    /// `zlib.decompress(bytes, -15)` reads this stream as `b"hi"` (checked once, 2026-11-30).
    #[test]
    fn a_stored_block_has_the_rfc_layout() {
        let out = deflate_from_fuzz_ops(&[3, 2, b'h', b'i']);
        let expected = [
            0x02, 0x00, // fixed block (BFINAL 0, BTYPE 01), its end code, stored header, pad
            0x02, 0x00, 0xfd, 0xff, b'h', b'i', // LEN 2, NLEN, the bytes
            0x02, 0x04, // a fixed block and its end code, the final stored header, pad
            0x00, 0x00, 0xff, 0xff, // LEN 0, NLEN
        ];
        assert_eq!(out, expected);
    }

    /// What each seed decodes to, as CPython's `zlib.decompress(stream, -15)` read the
    /// template's output (checked once, 2026-11-30; `too-far.bin` it rejects with "invalid
    /// distance too far back"). A change to the writer changes these and must be re-checked.
    #[test]
    fn seeds_decode_as_an_independent_inflater_read_them() {
        let got: Vec<(&str, (usize, u32))> = flate_seeds()
            .iter()
            .map(|(name, data)| (*name, fingerprint(&deflate_from_fuzz_ops(data))))
            .collect();
        assert_eq!(got, SEEDS);
    }

    #[test]
    fn empty_input_is_an_empty_fixed_block_and_a_final_stored_block() {
        assert_eq!(
            deflate_from_fuzz_ops(&[]),
            [0x02, 0x04, 0x00, 0x00, 0xff, 0xff]
        );
    }

    /// Fingerprints of the seeds' streams, each decoded once by CPython: `jpdf flate seed `;
    /// that text 17 times, then `jpppp`, `x` and `px` repeated; `jpdf flate seed ` then
    /// `hellohellohellohel`; and an error ("invalid distance too far back"). The test pins the
    /// streams; the decoded text is what CPython printed, not asserted here.
    const SEEDS: [(&str, (usize, u32)); 4] = [
        ("literals.bin", (22, 2_185_678_204)),
        ("copies.bin", (30, 4_098_019_590)),
        ("stored.bin", (35, 1_381_648_730)),
        ("too-far.bin", (9, 2_085_664_616)),
    ];

    /// Length and a multiplicative hash, enough to notice a changed stream.
    fn fingerprint(stream: &[u8]) -> (usize, u32) {
        let hash = stream
            .iter()
            .fold(17u32, |h, &b| h.wrapping_mul(31).wrapping_add(u32::from(b)));
        (stream.len(), hash)
    }

    /// Adler-32 vectors and stored zlib streams as CPython 3 gives them (`zlib.adler32`;
    /// `zlib.compress(data, 0)` for `hello`, checked once, 2026-12-11).
    #[test]
    fn zlib_wrapping_matches_cpython() {
        assert_eq!(adler32(b""), 1);
        assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
        assert_eq!(adler32(&[b'a'; 259]), 0xd9a8_6224);
        assert_eq!(
            zlib_stored(b"hello"),
            b"\x78\x01\x01\x05\x00\xfa\xff\x68\x65\x6c\x6c\x6f\x06\x2c\x02\x15"
        );
        assert_eq!(
            zlib_stored(b""),
            b"\x78\x01\x01\x00\x00\xff\xff\x00\x00\x00\x01"
        );
        // Two blocks: the first not final, the second final with the last byte.
        let long = vec![7u8; 65_536];
        let z = zlib_stored(&long);
        let at = |i: usize| z.get(i).copied();
        assert_eq!((at(2), at(3), at(4)), (Some(0), Some(0xff), Some(0xff)));
        assert_eq!(
            (at(65_542), at(65_543), at(65_544)),
            (Some(1), Some(1), Some(0))
        );
        assert_eq!(z.len(), 2 + 5 + 65_535 + 5 + 1 + 4);
    }

    #[test]
    fn length_and_distance_codes_cover_the_tables() {
        assert_eq!(split(&LEN_BASE, 3), (0, 0));
        assert_eq!(split(&LEN_BASE, 10), (7, 0));
        assert_eq!(split(&LEN_BASE, 12), (8, 1));
        assert_eq!(split(&LEN_BASE, 257), (27, 30));
        assert_eq!(split(&LEN_BASE, 258), (28, 0));
        assert_eq!(split(&DIST_BASE, 1), (0, 0));
        assert_eq!(split(&DIST_BASE, 24_576), (28, 8191));
        assert_eq!(split(&DIST_BASE, 32_768), (29, 8191));
    }

    #[test]
    fn op_count_and_output_are_bounded() {
        // Every op a 2-byte literal: the cap stops at MAX_FLATE_OPS of them.
        let many: Vec<u8> = (0..2 * MAX_FLATE_OPS + 100)
            .map(|i| u8::from(i % 2 == 1) * 4)
            .collect();
        let capped = deflate_from_fuzz_ops(&many);
        let exact = deflate_from_fuzz_ops(many.get(..2 * MAX_FLATE_OPS).unwrap_or(&[]));
        assert_eq!(capped, exact);
        // A missing argument ends the input there.
        assert_eq!(
            deflate_from_fuzz_ops(&[0, b'a', 1, 0]),
            deflate_from_fuzz_ops(&[0, b'a'])
        );
        // The worst op per input byte: an empty stored block (`3, 0`), 6 bytes for 2.
        let stored: Vec<u8> = [3u8, 0].repeat(MAX_FLATE_OPS);
        assert_eq!(deflate_from_fuzz_ops(&stored).len(), 3 * stored.len() + 6);
        for worst in [vec![1u8; 10_000], vec![0u8; 10_000], vec![2u8; 10_000]] {
            assert!(deflate_from_fuzz_ops(&worst).len() <= 3 * worst.len() + 6);
        }
    }
}
