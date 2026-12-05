//! MD5 (RFC 1321 §3.3–3.5): four 32-bit words of chaining value, 64-byte blocks read as
//! little-endian words, 64 steps in four rounds.

use super::{Compress, Length, get_words, put_words};

/// RFC 1321 §3.3: the initial chaining value A, B, C, D.
const IV: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];

/// RFC 1321 §3.4: T[i] = floor(2^32 × |sin(i)|) for i = 1..64 (checked against that formula
/// with CPython's `math.sin` when written).
const T: [u32; 64] = [
    0xd76a_a478,
    0xe8c7_b756,
    0x2420_70db,
    0xc1bd_ceee,
    0xf57c_0faf,
    0x4787_c62a,
    0xa830_4613,
    0xfd46_9501,
    0x6980_98d8,
    0x8b44_f7af,
    0xffff_5bb1,
    0x895c_d7be,
    0x6b90_1122,
    0xfd98_7193,
    0xa679_438e,
    0x49b4_0821,
    0xf61e_2562,
    0xc040_b340,
    0x265e_5a51,
    0xe9b6_c7aa,
    0xd62f_105d,
    0x0244_1453,
    0xd8a1_e681,
    0xe7d3_fbc8,
    0x21e1_cde6,
    0xc337_07d6,
    0xf4d5_0d87,
    0x455a_14ed,
    0xa9e3_e905,
    0xfcef_a3f8,
    0x676f_02d9,
    0x8d2a_4c8a,
    0xfffa_3942,
    0x8771_f681,
    0x6d9d_6122,
    0xfde5_380c,
    0xa4be_ea44,
    0x4bde_cfa9,
    0xf6bb_4b60,
    0xbebf_bc70,
    0x289b_7ec6,
    0xeaa1_27fa,
    0xd4ef_3085,
    0x0488_1d05,
    0xd9d4_d039,
    0xe6db_99e5,
    0x1fa2_7cf8,
    0xc4ac_5665,
    0xf429_2244,
    0x432a_ff97,
    0xab94_23a7,
    0xfc93_a039,
    0x655b_59c3,
    0x8f0c_cc92,
    0xffef_f47d,
    0x8584_5dd1,
    0x6fa8_7e4f,
    0xfe2c_e6e0,
    0xa301_4314,
    0x4e08_11a1,
    0xf753_7e82,
    0xbd3a_f235,
    0x2ad7_d2bb,
    0xeb86_d391,
];

/// RFC 1321 §3.4: the rotations of each round, used in turn by its 16 steps.
const S: [[u32; 4]; 4] = [
    [7, 12, 17, 22],
    [5, 9, 14, 20],
    [4, 11, 16, 23],
    [6, 10, 15, 21],
];

/// RFC 1321 §3.4: the message word X[k] each step reads, as listed in its four rounds
/// (round 1: k = i; round 2: 1, 6, 11, …; round 3: 5, 8, 11, …; round 4: 0, 7, 14, …).
const K: [usize; 64] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, //
    1, 6, 11, 0, 5, 10, 15, 4, 9, 14, 3, 8, 13, 2, 7, 12, //
    5, 8, 11, 14, 1, 4, 7, 10, 13, 0, 3, 6, 9, 12, 15, 2, //
    0, 7, 14, 5, 12, 3, 10, 1, 8, 15, 6, 13, 4, 11, 2, 9,
];

/// The MD5 chaining value.
#[derive(Debug, Clone)]
pub(super) struct Md5 {
    h: [u32; 4],
}

impl Md5 {
    pub(super) fn new() -> Self {
        Self { h: IV }
    }
}

impl Compress<64> for Md5 {
    const LENGTH: Length = Length::Le64;
    const OUTPUT: usize = 16;

    fn compress(&mut self, block: &[u8; 64]) {
        let x: [u32; 16] = get_words(block, u32::from_le_bytes);
        let [mut a, mut b, mut c, mut d] = self.h;
        let mut steps = T.iter().zip(&K);
        for (round, shifts) in S.iter().enumerate() {
            for (&s, (&t, &k)) in shifts.iter().cycle().zip(steps.by_ref().take(16)) {
                // RFC 1321 §3.4's auxiliary functions F, G, H and I, one per round.
                let f = match round {
                    0 => (b & c) | (!b & d),
                    1 => (b & d) | (c & !d),
                    2 => b ^ c ^ d,
                    _ => c ^ (b | !d),
                };
                let word = x.get(k).copied().unwrap_or(0);
                // a = b + ((a + f + X[k] + T[i]) <<< s), then the registers rotate.
                let sum = a.wrapping_add(f).wrapping_add(word).wrapping_add(t);
                let next = b.wrapping_add(sum.rotate_left(s));
                (a, b, c, d) = (d, next, b, c);
            }
        }
        for (h, v) in self.h.iter_mut().zip([a, b, c, d]) {
            *h = h.wrapping_add(v);
        }
    }

    fn chaining_bytes(&self) -> [u8; 64] {
        let mut out = [0; 64];
        put_words(&mut out, &self.h, u32::to_le_bytes);
        out
    }
}
