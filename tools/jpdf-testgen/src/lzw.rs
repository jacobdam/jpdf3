//! Encoders for the `filters` fuzz target's LZWDecode and predictor template (specs/tooling/
//! fuzz.md, #996): an LZW encoder (ISO 32000-2 §7.4.4.2) and the PNG and TIFF predictor
//! encoders (§7.4.4.4, Table 8), so the fuzzer reaches the decoder's widths, clears and
//! predictor rows from an empty corpus and the output can be checked against the bytes. The
//! tests pin each encoder's output by a fingerprint that qpdf decoded back to the input.

use std::collections::HashMap;

/// The width of the next code the decoder reads, with `next` table entries defined: 9 bits,
/// 10 once it has 512 entries, 11 at 1024, 12 at 2048, each one entry earlier with
/// `/EarlyChange 1` (§7.4.4.2, Table 8). The decoder adds an entry one code after the encoder.
fn width(next: u16, early_change: bool) -> u32 {
    match next.saturating_add(u16::from(early_change)) {
        0..512 => 9,
        512..1024 => 10,
        1024..2048 => 11,
        _ => 12,
    }
}

/// Codes packed high-order bit first; the last byte is padded with zeros.
#[derive(Debug, Default)]
struct Bits {
    out: Vec<u8>,
    acc: u32,
    held: u32,
}

impl Bits {
    fn put(&mut self, code: u16, width: u32) {
        // `held` < 8 before, so the accumulator holds at most 19 bits.
        self.acc = self.acc.wrapping_shl(width) | u32::from(code);
        self.held = self.held.wrapping_add(width);
        while self.held >= 8 {
            self.held = self.held.wrapping_sub(8);
            let byte = self.acc.wrapping_shr(self.held) & 0xff;
            self.out.push(u8::try_from(byte).unwrap_or(0));
        }
        self.acc &= 1u32.wrapping_shl(self.held).wrapping_sub(1);
    }

    fn finish(mut self) -> Vec<u8> {
        if self.held > 0 {
            self.put(0, 8u32.wrapping_sub(self.held));
        }
        self.out
    }
}

/// `data` as LZWDecode data for the given `/EarlyChange`: a clear code (256) first, each code
/// at the width the decoder reads it with, a clear code whenever the table is full (4096
/// entries), then the end-of-data code (257).
pub fn lzw_encode(data: &[u8], early_change: bool) -> Vec<u8> {
    lzw_codes(data, early_change, true).0
}

/// [`lzw_encode`] without the end-of-data code: every byte of `data` comes out, then the
/// decoder finds fewer bits than a code left and refuses the stream.
pub fn lzw_encode_unended(data: &[u8], early_change: bool) -> Vec<u8> {
    lzw_codes(data, early_change, false).0
}

/// What [`lzw_codes`] wrote besides its bytes: each width its codes took (bit `w` set for
/// `w` bits), and the clear codes after the first.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LzwStats {
    pub(crate) widths: u16,
    pub(crate) clears: usize,
}

/// The encoder: `end` writes the final 257.
pub(crate) fn lzw_codes(data: &[u8], early_change: bool, end: bool) -> (Vec<u8>, LzwStats) {
    let mut table: HashMap<(u16, u8), u16> = HashMap::new();
    let mut bits = Bits::default();
    let mut stats = LzwStats::default();
    let mut clears = 0usize;
    // The encoder's next entry, and the decoder's, one code behind.
    let (mut enc_next, mut dec_next, mut had_prev) = (258u16, 258u16, false);
    let mut emit = |bits: &mut Bits, code: u16, dec_next: &mut u16, had_prev: &mut bool| {
        let w = width(*dec_next, early_change);
        stats.widths |= 1u16.wrapping_shl(w);
        bits.put(code, w);
        if *had_prev && *dec_next < 4096 {
            *dec_next = dec_next.wrapping_add(1);
        }
        *had_prev = true;
    };
    bits.put(256, width(dec_next, early_change));
    let mut cur: Option<u16> = None;
    for &b in data {
        let Some(c) = cur else {
            cur = Some(u16::from(b));
            continue;
        };
        if let Some(&code) = table.get(&(c, b)) {
            cur = Some(code);
            continue;
        }
        emit(&mut bits, c, &mut dec_next, &mut had_prev);
        if enc_next < 4096 {
            table.insert((c, b), enc_next);
            enc_next = enc_next.wrapping_add(1);
        } else {
            bits.put(256, width(dec_next, early_change));
            clears = clears.wrapping_add(1);
            table.clear();
            (enc_next, dec_next, had_prev) = (258, 258, false);
        }
        cur = Some(u16::from(b));
    }
    if let Some(c) = cur {
        emit(&mut bits, c, &mut dec_next, &mut had_prev);
    }
    if end {
        bits.put(257, width(dec_next, early_change));
    }
    stats.clears = clears;
    (bits.finish(), stats)
}

/// A predictor's parameters (Table 8): `/Predictor` 2 (TIFF) or 10 to 15 (PNG), `/Colors`,
/// `/BitsPerComponent` and `/Columns`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PredictorCase {
    pub predictor: u8,
    pub colors: u8,
    pub bits: u8,
    pub columns: u8,
}

impl PredictorCase {
    /// The case four fuzz bytes pick (little-endian `x`): `/Predictor` from 2 and 10 to 15
    /// (`x % 7`), `/Colors` 1 to 4, `/BitsPerComponent` 1, 2, 4, 8 or 16, `/Columns` 1 to 64.
    pub fn from_fuzz_bytes(bytes: [u8; 4]) -> Self {
        let x = u32::from_le_bytes(bytes);
        let pick = |n: u32, of: u32| {
            u8::try_from(
                x.checked_div(n)
                    .and_then(|v| v.checked_rem(of))
                    .unwrap_or(0),
            )
            .unwrap_or(0)
        };
        Self {
            predictor: [2, 10, 11, 12, 13, 14, 15]
                .get(usize::from(pick(1, 7)))
                .copied()
                .unwrap_or(2),
            colors: pick(7, 4).wrapping_add(1),
            bits: [1, 2, 4, 8, 16]
                .get(usize::from(pick(28, 5)))
                .copied()
                .unwrap_or(8),
            columns: pick(140, 64).wrapping_add(1),
        }
    }

    fn png(&self) -> bool {
        self.predictor >= 10
    }

    fn group_bits(&self) -> usize {
        usize::from(self.colors).wrapping_mul(usize::from(self.bits))
    }

    /// Decoded bytes per row: `/Columns` sample groups rounded up to a whole byte (§7.4.4.4).
    pub fn row_len(&self) -> usize {
        self.group_bits()
            .wrapping_mul(usize::from(self.columns))
            .div_ceil(8)
    }

    /// `data` cut to whole rows, with a TIFF row's padding bits (after its last sample)
    /// cleared, since the decoder writes them as zero: what the encoding decodes back to.
    pub fn rows_of(&self, data: &[u8]) -> Vec<u8> {
        let row = self.row_len();
        let mut out = data
            .get(
                ..data
                    .len()
                    .wrapping_sub(data.len().checked_rem(row).unwrap_or(0)),
            )
            .unwrap_or_default()
            .to_vec();
        let used = u32::try_from(self.group_bits().wrapping_mul(usize::from(self.columns)) % 8)
            .unwrap_or(0);
        if !self.png() && used > 0 {
            for r in out.chunks_exact_mut(row.max(1)) {
                if let Some(last) = r.last_mut() {
                    *last &= !(u8::MAX.wrapping_shr(used));
                }
            }
        }
        out
    }

    /// `rows` (whole rows, see [`Self::rows_of`]) encoded with the predictor. PNG rows take
    /// the algorithms 0 to 4 in turn (row r gets `(r + /Predictor) % 5`), so every one is used
    /// whatever `/Predictor` says (§7.4.4.4: the row's tag byte decides).
    pub fn encode(&self, rows: &[u8]) -> Vec<u8> {
        let row = self.row_len().max(1);
        let mut out = Vec::new();
        let mut prev: &[u8] = &[];
        for (r, cur) in rows.chunks_exact(row).enumerate() {
            if self.png() {
                let tag =
                    u8::try_from(r.wrapping_add(usize::from(self.predictor)) % 5).unwrap_or(0);
                out.push(tag);
                out.extend(png_row(
                    tag,
                    cur,
                    prev,
                    self.group_bits().div_ceil(8).max(1),
                ));
                prev = cur;
            } else {
                out.extend(self.tiff_row(cur));
            }
        }
        out
    }

    /// TIFF Predictor 2 on one row: each sample from the `/Colors`-th on less the sample
    /// `/Colors` before it, modulo 2^`/BitsPerComponent`; padding bits kept.
    fn tiff_row(&self, cur: &[u8]) -> Vec<u8> {
        let bits = u32::from(self.bits);
        let colors = usize::from(self.colors);
        let samples = colors.wrapping_mul(usize::from(self.columns));
        let mut out = cur.to_vec();
        for k in (colors..samples).rev() {
            let here = sample(cur, k, bits);
            let left = sample(cur, k.wrapping_sub(colors), bits);
            set_sample(&mut out, k, bits, here.wrapping_sub(left));
        }
        out
    }
}

/// One PNG row encoded with filter type `tag` (0 None, 1 Sub, 2 Up, 3 Average, 4 Paeth): each
/// byte less its prediction from the byte `bpp` to the left (a), above (b) and above-left (c),
/// each 0 outside the image, modulo 256.
fn png_row(tag: u8, cur: &[u8], prev: &[u8], bpp: usize) -> Vec<u8> {
    let at = |s: &[u8], i: Option<usize>| i.and_then(|i| s.get(i)).copied().unwrap_or(0);
    cur.iter()
        .enumerate()
        .map(|(i, &x)| {
            let left = i.checked_sub(bpp);
            let (a, b, c) = (at(cur, left), at(prev, Some(i)), at(prev, left));
            let p = match tag {
                1 => a,
                2 => b,
                3 => u8::try_from(u16::from(a).wrapping_add(u16::from(b)) / 2).unwrap_or(0),
                4 => paeth(a, b, c),
                _ => 0,
            };
            x.wrapping_sub(p)
        })
        .collect()
}

/// The PNG specification's Paeth predictor: of a, b and c, the one nearest a + b - c, ties in
/// that order.
fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a)
        .wrapping_add(i16::from(b))
        .wrapping_sub(i16::from(c));
    let d = |v: u8| p.wrapping_sub(i16::from(v)).unsigned_abs();
    let (pa, pb, pc) = (d(a), d(b), d(c));
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}

/// Sample `k` of `row` at `bits` bits (high-order bits first; 16 bits big-endian).
fn sample(row: &[u8], k: usize, bits: u32) -> u16 {
    let bit = k.wrapping_mul(usize::try_from(bits).unwrap_or(8));
    let get = |i: usize| row.get(i).copied().unwrap_or(0);
    match bits {
        16 => u16::from_be_bytes([get(bit / 8), get((bit / 8).wrapping_add(1))]),
        _ => {
            let shift = 8u32
                .wrapping_sub(bits)
                .wrapping_sub(u32::try_from(bit % 8).unwrap_or(0));
            u16::from(get(bit / 8).wrapping_shr(shift)) & mask(bits)
        }
    }
}

/// Sets sample `k` of `row` to `value` modulo 2^`bits`.
fn set_sample(row: &mut [u8], k: usize, bits: u32, value: u16) {
    let bit = k.wrapping_mul(usize::try_from(bits).unwrap_or(8));
    if bits == 16 {
        for (i, v) in value.to_be_bytes().into_iter().enumerate() {
            if let Some(b) = row.get_mut((bit / 8).wrapping_add(i)) {
                *b = v;
            }
        }
        return;
    }
    let shift = 8u32
        .wrapping_sub(bits)
        .wrapping_sub(u32::try_from(bit % 8).unwrap_or(0));
    let m = u8::try_from(mask(bits))
        .unwrap_or(u8::MAX)
        .wrapping_shl(shift);
    let v = u8::try_from(value & mask(bits))
        .unwrap_or(0)
        .wrapping_shl(shift);
    if let Some(b) = row.get_mut(bit / 8) {
        *b = (*b & !m) | v;
    }
}

/// The low `bits` bits set.
fn mask(bits: u32) -> u16 {
    1u16.wrapping_shl(bits).wrapping_sub(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes `crates/jpdf-filters/src/tests_lzw.rs` round-trips: a fixed linear
    /// congruential generator over a 6-letter alphabet.
    fn sample_data(n: usize) -> Vec<u8> {
        let mut x: u32 = 12345;
        (0..n)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                b"abcdef"[usize::try_from((x >> 16) % 6).unwrap_or(0)]
            })
            .collect()
    }

    /// FNV-1a, 64 bits.
    fn fnv(bytes: &[u8]) -> u64 {
        bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, b| {
            (h ^ u64::from(*b)).wrapping_mul(0x0000_0100_0000_01b3)
        })
    }

    /// 4096 bytes of the template's length (a libFuzzer input's default) clear the table
    /// mid-stream when they vary enough, for both `/EarlyChange` values; without the 257 the
    /// stream is the same up to its last data code.
    #[test]
    fn lzw_clears_within_a_default_fuzz_input() {
        let mut x: u32 = 1;
        let data: Vec<u8> = (0..4096)
            .map(|_| {
                x = x.wrapping_mul(1_103_515_245).wrapping_add(12345);
                x.to_be_bytes()[1]
            })
            .collect();
        for e in [true, false] {
            let (bytes, stats) = lzw_codes(&data, e, true);
            assert_eq!(stats.clears, 1, "EarlyChange {e}");
            assert_eq!(stats.widths, 0b1_1110_0000_0000, "EarlyChange {e}");
            let unended = lzw_encode_unended(&data, e);
            assert!(
                unended.len() < bytes.len() && bytes.starts_with(&unended[..unended.len() - 1])
            );
        }
    }

    /// ISO 32000-2 §7.4.4.2's example comes out as its codes 256 45 258 258 65 259 66 257.
    #[test]
    fn lzw_writes_the_iso_example() {
        let plain = b"\x2d\x2d\x2d\x2d\x2d\x41\x2d\x2d\x2d\x42";
        let codes = b"\x80\x0b\x60\x50\x22\x0c\x0c\x85\x01";
        assert_eq!(lzw_encode(plain, true), codes);
        assert_eq!(lzw_encode(plain, false), codes);
        // A clear code and the end-of-data code, 9 bits each.
        assert_eq!(lzw_encode(b"", true), b"\x80\x40\x40");
    }

    /// The same lengths and fingerprints as tests_lzw.rs's `round_trips_through_every_width_
    /// and_a_full_table`, whose outputs qpdf 12.4.2 decoded back to the 40,000 bytes (every
    /// width, and clears at 4096 entries), and as this encoder's outputs qpdf 12.4.2 decoded
    /// back again on 2026-12-11.
    #[test]
    fn lzw_matches_the_qpdf_checked_fingerprints() {
        let data = sample_data(40_000);
        assert_eq!(fnv(&data), 0x7fc7_371a_2d52_23a2);
        let one = lzw_encode(&data, true);
        let zero = lzw_encode(&data, false);
        assert_eq!((one.len(), fnv(&one)), (15512, 0x59d7_e470_c5eb_8954));
        assert_eq!((zero.len(), fnv(&zero)), (15511, 0xb8c0_9373_51da_b6bd));
    }

    /// Each case's encoding of `sample_data` cut to rows, pinned by a fingerprint. qpdf 12.4.2
    /// decoded each one back to its rows (`--filtered-stream-data`, 2026-12-11), as an
    /// LZWDecode stream with these `/DecodeParms` written by [`lzw_encode`] (`/EarlyChange` 1
    /// for the even rows, 0 for the odd). The rows cover TIFF with 1, 2, 4, 8 and 16 bits
    /// and padding bits, and PNG with every row algorithm and a multi-byte sample group.
    #[test]
    fn predictors_match_the_qpdf_checked_fingerprints() {
        let data: Vec<u8> = sample_data(3000)
            .iter()
            .enumerate()
            .map(|(i, b)| b.wrapping_mul(u8::try_from(i % 251).unwrap_or(0)))
            .collect();
        let rows = "2:1:1:13 2:3:2:7 2:2:4:5 2:3:8:9 2:2:16:6 2:4:16:64 10:1:8:16 12:3:8:10 \
                    15:4:16:3 11:1:1:13 13:2:4:9";
        let expected: &[(usize, u64)] = &[
            (3000, 0x2f08_991e_2431_d4fb),
            (3000, 0x5c24_91e2_8fbc_39c1),
            (3000, 0xc871_9b44_4d72_ab2b),
            (2997, 0x97ad_04b7_77ce_4e54),
            (3000, 0x05e9_fce6_78f1_d9e4),
            (2560, 0x6281_a2a4_7714_cd73),
            (3179, 0x8537_2c23_3792_69ce),
            (3100, 0x6a7b_afc4_52c5_9af1),
            (3125, 0x3cc9_caa1_036e_7b5e),
            (4500, 0x02d0_92b0_0b9e_71be),
            (3330, 0x38cb_fbd4_8709_af86),
        ];
        let mut got = Vec::new();
        for case in rows.split_whitespace() {
            let v: Vec<u8> = case.split(':').map(|x| x.parse().unwrap_or(0)).collect();
            let p = PredictorCase {
                predictor: v[0],
                colors: v[1],
                bits: v[2],
                columns: v[3],
            };
            let enc = p.encode(&p.rows_of(&data));
            got.push((enc.len(), fnv(&enc)));
        }
        assert_eq!(got, expected);
    }

    /// Small cases by hand: TIFF subtracts the sample `/Colors` before, modulo 2^bits, and
    /// keeps padding bits; PNG Sub, Up, Average and Paeth on two 3-byte rows.
    #[test]
    fn predictor_rows_by_hand() {
        let tiff = |colors, bits, columns| PredictorCase {
            predictor: 2,
            colors,
            bits,
            columns,
        };
        assert_eq!(tiff(1, 8, 3).encode(&[10, 7, 9]), [10, 253, 2]);
        assert_eq!(tiff(2, 8, 2).encode(&[1, 2, 5, 9]), [1, 2, 4, 7]);
        // 4-bit samples 1 3 2 and a padding nibble kept: 1, 3-1, 2-3 = 15.
        assert_eq!(tiff(1, 4, 3).encode(&[0x13, 0x2a]), [0x12, 0xfa]);
        assert_eq!(tiff(1, 16, 2).encode(&[1, 0, 0, 1]), [1, 0, 0xff, 1]);
        assert_eq!(tiff(1, 4, 3).rows_of(&[0x13, 0x2a, 7]), [0x13, 0x20]);
        // PNG, one byte per pixel: row 0 gets (0 + 10) % 5 = 0 (None), row 1 gets 1 (Sub).
        let png = |predictor| PredictorCase {
            predictor,
            colors: 1,
            bits: 8,
            columns: 3,
        };
        let rows = [10, 20, 30, 11, 22, 33];
        assert_eq!(png(10).encode(&rows), [0, 10, 20, 30, 1, 11, 11, 11]);
        // 12: Up then Average; 13: Average then Paeth.
        assert_eq!(png(12).encode(&rows), [2, 10, 20, 30, 3, 6, 7, 7]);
        assert_eq!(png(13).encode(&rows), [3, 10, 15, 20, 4, 1, 2, 3]);
    }

    /// Every parameter value is reachable from the fuzz bytes, and nothing else comes out.
    #[test]
    fn fuzz_bytes_reach_every_parameter() {
        let mut seen = std::collections::BTreeSet::new();
        for x in (0u32..8960).chain([u32::MAX, u32::MAX - 1]) {
            let p = PredictorCase::from_fuzz_bytes(x.to_le_bytes());
            assert!(matches!(p.predictor, 2 | 10..=15), "{p:?}");
            assert!(matches!(p.colors, 1..=4), "{p:?}");
            assert!(matches!(p.bits, 1 | 2 | 4 | 8 | 16), "{p:?}");
            assert!(matches!(p.columns, 1..=64), "{p:?}");
            seen.insert((p.predictor, p.colors, p.bits, p.columns));
        }
        assert_eq!(seen.len(), 7 * 4 * 5 * 64);
    }
}
