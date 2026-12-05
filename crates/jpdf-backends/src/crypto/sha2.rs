//! SHA-256, SHA-384 and SHA-512 (FIPS 180-4 §4.1.2, §4.1.3, §4.2.2, §4.2.3, §5.3, §6.2, §6.4,
//! §6.5): eight words of chaining value, read and written big-endian; SHA-256 has 32-bit
//! words, 64-byte blocks and 64 steps, SHA-512 64-bit words, 128-byte blocks and 80 steps.
//! SHA-384 is SHA-512 with its own initial value, truncated to 48 bytes (§6.5).
//!
//! The constants are the first 32 or 64 bits of the fractional parts of the square roots
//! (initial values) and cube roots (K) of the first primes (§4.2.2, §4.2.3, §5.3.2–§5.3.5);
//! they were checked against those definitions with exact integer roots in CPython when
//! written.

use super::{Compress, Length, get_words, put_words};

/// FIPS 180-4 §5.3.3: SHA-256's H(0).
const IV_256: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

/// FIPS 180-4 §4.2.2: SHA-256's K.
const K_256: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// FIPS 180-4 §5.3.5: SHA-512's H(0).
const IV_512: [u64; 8] = [
    0x6a09_e667_f3bc_c908,
    0xbb67_ae85_84ca_a73b,
    0x3c6e_f372_fe94_f82b,
    0xa54f_f53a_5f1d_36f1,
    0x510e_527f_ade6_82d1,
    0x9b05_688c_2b3e_6c1f,
    0x1f83_d9ab_fb41_bd6b,
    0x5be0_cd19_137e_2179,
];

/// FIPS 180-4 §5.3.4: SHA-384's H(0) (the 9th to 16th primes).
const IV_384: [u64; 8] = [
    0xcbbb_9d5d_c105_9ed8,
    0x629a_292a_367c_d507,
    0x9159_015a_3070_dd17,
    0x152f_ecd8_f70e_5939,
    0x6733_2667_ffc0_0b31,
    0x8eb4_4a87_6858_1511,
    0xdb0c_2e0d_64f9_8fa7,
    0x47b5_481d_befa_4fa4,
];

/// FIPS 180-4 §4.2.3: SHA-384's and SHA-512's K.
const K_512: [u64; 80] = [
    0x428a_2f98_d728_ae22,
    0x7137_4491_23ef_65cd,
    0xb5c0_fbcf_ec4d_3b2f,
    0xe9b5_dba5_8189_dbbc,
    0x3956_c25b_f348_b538,
    0x59f1_11f1_b605_d019,
    0x923f_82a4_af19_4f9b,
    0xab1c_5ed5_da6d_8118,
    0xd807_aa98_a303_0242,
    0x1283_5b01_4570_6fbe,
    0x2431_85be_4ee4_b28c,
    0x550c_7dc3_d5ff_b4e2,
    0x72be_5d74_f27b_896f,
    0x80de_b1fe_3b16_96b1,
    0x9bdc_06a7_25c7_1235,
    0xc19b_f174_cf69_2694,
    0xe49b_69c1_9ef1_4ad2,
    0xefbe_4786_384f_25e3,
    0x0fc1_9dc6_8b8c_d5b5,
    0x240c_a1cc_77ac_9c65,
    0x2de9_2c6f_592b_0275,
    0x4a74_84aa_6ea6_e483,
    0x5cb0_a9dc_bd41_fbd4,
    0x76f9_88da_8311_53b5,
    0x983e_5152_ee66_dfab,
    0xa831_c66d_2db4_3210,
    0xb003_27c8_98fb_213f,
    0xbf59_7fc7_beef_0ee4,
    0xc6e0_0bf3_3da8_8fc2,
    0xd5a7_9147_930a_a725,
    0x06ca_6351_e003_826f,
    0x1429_2967_0a0e_6e70,
    0x27b7_0a85_46d2_2ffc,
    0x2e1b_2138_5c26_c926,
    0x4d2c_6dfc_5ac4_2aed,
    0x5338_0d13_9d95_b3df,
    0x650a_7354_8baf_63de,
    0x766a_0abb_3c77_b2a8,
    0x81c2_c92e_47ed_aee6,
    0x9272_2c85_1482_353b,
    0xa2bf_e8a1_4cf1_0364,
    0xa81a_664b_bc42_3001,
    0xc24b_8b70_d0f8_9791,
    0xc76c_51a3_0654_be30,
    0xd192_e819_d6ef_5218,
    0xd699_0624_5565_a910,
    0xf40e_3585_5771_202a,
    0x106a_a070_32bb_d1b8,
    0x19a4_c116_b8d2_d0c8,
    0x1e37_6c08_5141_ab53,
    0x2748_774c_df8e_eb99,
    0x34b0_bcb5_e19b_48a8,
    0x391c_0cb3_c5c9_5a63,
    0x4ed8_aa4a_e341_8acb,
    0x5b9c_ca4f_7763_e373,
    0x682e_6ff3_d6b2_b8a3,
    0x748f_82ee_5def_b2fc,
    0x78a5_636f_4317_2f60,
    0x84c8_7814_a1f0_ab72,
    0x8cc7_0208_1a64_39ec,
    0x90be_fffa_2363_1e28,
    0xa450_6ceb_de82_bde9,
    0xbef9_a3f7_b2c6_7915,
    0xc671_78f2_e372_532b,
    0xca27_3ece_ea26_619c,
    0xd186_b8c7_21c0_c207,
    0xeada_7dd6_cde0_eb1e,
    0xf57d_4f7f_ee6e_d178,
    0x06f0_67aa_7217_6fba,
    0x0a63_7dc5_a2c8_98a6,
    0x113f_9804_bef9_0dae,
    0x1b71_0b35_131c_471b,
    0x28db_77f5_2304_7d84,
    0x32ca_ab7b_40c7_2493,
    0x3c9e_be0a_15c9_bebc,
    0x431d_67c4_9c10_0d4c,
    0x4cc5_d4be_cb3e_42b6,
    0x597f_299c_fc65_7e2a,
    0x5fcb_6fab_3ad6_faec,
    0x6c44_198c_4a47_5817,
];

/// The SHA-256 chaining value.
#[derive(Debug, Clone)]
pub(super) struct Sha256 {
    h: [u32; 8],
}

impl Sha256 {
    pub(super) fn new() -> Self {
        Self { h: IV_256 }
    }
}

impl Compress<64> for Sha256 {
    const LENGTH: Length = Length::Be64;
    const OUTPUT: usize = 32;

    fn compress(&mut self, block: &[u8; 64]) {
        // FIPS 180-4 §4.1.2's functions.
        let big_s0 = |x: u32| x.rotate_right(2) ^ x.rotate_right(13) ^ x.rotate_right(22);
        let big_s1 = |x: u32| x.rotate_right(6) ^ x.rotate_right(11) ^ x.rotate_right(25);
        let small_s0 = |x: u32| x.rotate_right(7) ^ x.rotate_right(18) ^ (x >> 3);
        let small_s1 = |x: u32| x.rotate_right(17) ^ x.rotate_right(19) ^ (x >> 10);
        // The message schedule (§6.2.2 step 1) as a window of the next 16 words: `w[0]` is
        // W(t); W(t+16) = σ1(W(t+14)) + W(t+9) + σ0(W(t+1)) + W(t).
        let mut w: [u32; 16] = get_words(block, u32::from_be_bytes);
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
        for &k in &K_256 {
            let [w0, w1, _, _, _, _, _, _, _, w9, _, _, _, _, w14, _] = w;
            let ch = (e & f) ^ (!e & g);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t1 = h
                .wrapping_add(big_s1(e))
                .wrapping_add(ch)
                .wrapping_add(k)
                .wrapping_add(w0);
            let t2 = big_s0(a).wrapping_add(maj);
            (a, b, c, d, e, f, g, h) = (t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g);
            w.rotate_left(1);
            if let Some(last) = w.last_mut() {
                *last = small_s1(w14)
                    .wrapping_add(w9)
                    .wrapping_add(small_s0(w1))
                    .wrapping_add(w0);
            }
        }
        for (hv, v) in self.h.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *hv = hv.wrapping_add(v);
        }
    }

    fn chaining_bytes(&self) -> [u8; 64] {
        let mut out = [0; 64];
        put_words(&mut out, &self.h, u32::to_be_bytes);
        out
    }
}

/// The SHA-512 chaining value; SHA-384 uses it too, with its own initial value and a shorter
/// digest ([`Sha384Out`]).
#[derive(Debug, Clone)]
pub(super) struct Sha512 {
    h: [u64; 8],
}

impl Sha512 {
    fn compress_block(&mut self, block: &[u8; 128]) {
        // FIPS 180-4 §4.1.3's functions.
        let big_s0 = |x: u64| x.rotate_right(28) ^ x.rotate_right(34) ^ x.rotate_right(39);
        let big_s1 = |x: u64| x.rotate_right(14) ^ x.rotate_right(18) ^ x.rotate_right(41);
        let small_s0 = |x: u64| x.rotate_right(1) ^ x.rotate_right(8) ^ (x >> 7);
        let small_s1 = |x: u64| x.rotate_right(19) ^ x.rotate_right(61) ^ (x >> 6);
        // The message schedule (§6.4.2 step 1), as in SHA-256.
        let mut w: [u64; 16] = get_words(block, u64::from_be_bytes);
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
        for &k in &K_512 {
            let [w0, w1, _, _, _, _, _, _, _, w9, _, _, _, _, w14, _] = w;
            let ch = (e & f) ^ (!e & g);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t1 = h
                .wrapping_add(big_s1(e))
                .wrapping_add(ch)
                .wrapping_add(k)
                .wrapping_add(w0);
            let t2 = big_s0(a).wrapping_add(maj);
            (a, b, c, d, e, f, g, h) = (t1.wrapping_add(t2), a, b, c, d.wrapping_add(t1), e, f, g);
            w.rotate_left(1);
            if let Some(last) = w.last_mut() {
                *last = small_s1(w14)
                    .wrapping_add(w9)
                    .wrapping_add(small_s0(w1))
                    .wrapping_add(w0);
            }
        }
        for (hv, v) in self.h.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *hv = hv.wrapping_add(v);
        }
    }

    fn bytes(&self) -> [u8; 64] {
        let mut out = [0; 64];
        put_words(&mut out, &self.h, u64::to_be_bytes);
        out
    }
}

/// SHA-512 (§6.4).
#[derive(Debug, Clone)]
pub(super) struct Sha512Out(Sha512);

/// SHA-384 (§6.5): SHA-512's computation from [`IV_384`], the first 48 bytes of its result.
#[derive(Debug, Clone)]
pub(super) struct Sha384Out(Sha512);

impl Sha512Out {
    pub(super) fn new() -> Self {
        Self(Sha512 { h: IV_512 })
    }
}

impl Sha384Out {
    pub(super) fn new() -> Self {
        Self(Sha512 { h: IV_384 })
    }
}

impl Compress<128> for Sha512Out {
    const LENGTH: Length = Length::Be128;
    const OUTPUT: usize = 64;

    fn compress(&mut self, block: &[u8; 128]) {
        self.0.compress_block(block);
    }

    fn chaining_bytes(&self) -> [u8; 64] {
        self.0.bytes()
    }
}

impl Compress<128> for Sha384Out {
    const LENGTH: Length = Length::Be128;
    const OUTPUT: usize = 48;

    fn compress(&mut self, block: &[u8; 128]) {
        self.0.compress_block(block);
    }

    fn chaining_bytes(&self) -> [u8; 64] {
        self.0.bytes()
    }
}
