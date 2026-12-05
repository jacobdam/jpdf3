//! SHA-1 (FIPS 180-4 §4.1.1, §4.2.1, §5.3.1, §6.1.2): five 32-bit words of chaining value,
//! 64-byte blocks read as big-endian words, 80 steps.

use super::{Compress, Length, get_words, put_words};

/// FIPS 180-4 §5.3.1: H(0).
const IV: [u32; 5] = [
    0x6745_2301,
    0xefcd_ab89,
    0x98ba_dcfe,
    0x1032_5476,
    0xc3d2_e1f0,
];

/// FIPS 180-4 §4.2.1: K for steps 0–19, 20–39, 40–59 and 60–79.
const K: [u32; 4] = [0x5a82_7999, 0x6ed9_eba1, 0x8f1b_bcdc, 0xca62_c1d6];

/// The SHA-1 chaining value.
#[derive(Debug, Clone)]
pub(super) struct Sha1 {
    h: [u32; 5],
}

impl Sha1 {
    pub(super) fn new() -> Self {
        Self { h: IV }
    }
}

impl Compress<64> for Sha1 {
    const LENGTH: Length = Length::Be64;
    const OUTPUT: usize = 20;

    fn compress(&mut self, block: &[u8; 64]) {
        // The message schedule (FIPS 180-4 §6.1.2 step 1) as a window of the next 16 words:
        // `w[0]` is W(t); W(t+16) = ROTL1(W(t+13) ^ W(t+8) ^ W(t+2) ^ W(t)).
        let mut w: [u32; 16] = get_words(block, u32::from_be_bytes);
        let [mut a, mut b, mut c, mut d, mut e] = self.h;
        for (stage, &k) in K.iter().enumerate() {
            for _ in 0..20 {
                // FIPS 180-4 §4.1.1: Ch, Parity, Maj, Parity.
                let f = match stage {
                    0 => (b & c) ^ (!b & d),
                    2 => (b & c) ^ (b & d) ^ (c & d),
                    _ => b ^ c ^ d,
                };
                let [w0, _, w2, _, _, _, _, _, w8, _, _, _, _, w13, _, _] = w;
                let t = a
                    .rotate_left(5)
                    .wrapping_add(f)
                    .wrapping_add(e)
                    .wrapping_add(k)
                    .wrapping_add(w0);
                (a, b, c, d, e) = (t, a, b.rotate_left(30), c, d);
                w.rotate_left(1);
                if let Some(last) = w.last_mut() {
                    *last = (w13 ^ w8 ^ w2 ^ w0).rotate_left(1);
                }
            }
        }
        for (h, v) in self.h.iter_mut().zip([a, b, c, d, e]) {
            *h = h.wrapping_add(v);
        }
    }

    fn chaining_bytes(&self) -> [u8; 64] {
        let mut out = [0; 64];
        put_words(&mut out, &self.h, u32::to_be_bytes);
        out
    }
}
