//! AES-128 and AES-256 (FIPS 197): the key expansion (§5.2), the cipher (§5.1) and the inverse
//! cipher (§5.3) on one 16-byte block. The S-box and its inverse are computed once from their
//! definition (§5.1.1: the multiplicative inverse in GF(2^8), then the affine transformation),
//! not typed in as tables.
//!
//! Table lookups depend on the key and the data, so this is not constant-time; no side-channel
//! resistance is claimed (ADR 0016, ADR 0022 point 4; specs/core/backend-crypto.md).

use std::sync::LazyLock;

/// The state: 16 bytes in FIPS 197's order (§3.4: byte `r + 4c` is row `r` of column `c`).
pub(super) type Block = [u8; 16];

/// The largest number of rounds (AES-256, §5 Figure 4) plus the initial round key.
const MAX_ROUND_KEYS: usize = 15;

/// The S-box and the inverse S-box (§5.1.1, §5.3.2).
struct Tables {
    sbox: [u8; 256],
    inv: [u8; 256],
}

static TABLES: LazyLock<Tables> = LazyLock::new(tables);

/// Builds both boxes: `S(x) = A · x^-1 ⊕ 0x63`, with `0^-1 = 0`, where the affine map `A`
/// (§5.1.1 equation 5.1) is `b ⊕ rotl(b, 1) ⊕ rotl(b, 2) ⊕ rotl(b, 3) ⊕ rotl(b, 4)`.
fn tables() -> Tables {
    let mut t = Tables {
        sbox: [0; 256],
        inv: [0; 256],
    };
    for x in 0..=u8::MAX {
        let b = inverse(x);
        let s =
            b ^ b.rotate_left(1) ^ b.rotate_left(2) ^ b.rotate_left(3) ^ b.rotate_left(4) ^ 0x63;
        if let Some(slot) = t.sbox.get_mut(usize::from(x)) {
            *slot = s;
        }
        if let Some(slot) = t.inv.get_mut(usize::from(s)) {
            *slot = x;
        }
    }
    t
}

/// `x` times 2 in GF(2^8) modulo `x^8 + x^4 + x^3 + x + 1` (§4.2.1 `xtime`).
fn xtime(x: u8) -> u8 {
    let reduce = if x & 0x80 == 0 { 0 } else { 0x1b };
    x.wrapping_shl(1) ^ reduce
}

/// The product of `a` and `b` in GF(2^8) (§4.2): the sum of `a · 2^k` over the bits `k` set in
/// `b`.
fn mul(mut a: u8, b: u8) -> u8 {
    let mut product = 0;
    for bit in 0..8 {
        if b.wrapping_shr(bit) & 1 == 1 {
            product ^= a;
        }
        a = xtime(a);
    }
    product
}

/// The multiplicative inverse in GF(2^8) (§4.2), `x^254`, with `0` for `0`: the nonzero
/// elements form a group of order 255, so `x^254 · x = 1`.
fn inverse(x: u8) -> u8 {
    // 254 = 0b1111_1110: square-and-multiply from the most significant bit.
    let mut result = 1u8;
    for bit in (0..8).rev() {
        result = mul(result, result);
        if 254u32.wrapping_shr(bit) & 1 == 1 {
            result = mul(result, x);
        }
    }
    result
}

fn sbox(x: u8) -> u8 {
    TABLES.sbox.get(usize::from(x)).copied().unwrap_or(0)
}

fn inv_sbox(x: u8) -> u8 {
    TABLES.inv.get(usize::from(x)).copied().unwrap_or(0)
}

/// An expanded key: the round keys `w[4r..4r+4]` of §5.2 as 16 bytes each.
///
/// It holds key material, so it has no `Debug` or `Clone` (ADR 0022 point 3); it lives on the
/// stack of one call and is not wiped (not claimed, ADR 0022 point 3).
pub(super) struct Aes {
    round_keys: [Block; MAX_ROUND_KEYS],
    /// `Nr`: 10 for AES-128, 14 for AES-256.
    rounds: usize,
}

impl Aes {
    /// Expands a 16- or 32-byte key (§5.2, `Nk` = 4 or 8 words); `None` for any other length.
    pub(super) fn new(key: &[u8]) -> Option<Self> {
        let (nk, rounds) = match key.len() {
            16 => (4usize, 10usize),
            32 => (8, 14),
            _ => return None,
        };
        // §5.2: `w[i]` for `i < Nk` is the key; then `w[i] = w[i - Nk] ⊕ temp`, where `temp`
        // is `w[i - 1]`, after `SubWord(RotWord(temp)) ⊕ Rcon[i / Nk]` when `i mod Nk = 0`
        // and, for `Nk = 8`, after `SubWord(temp)` when `i mod Nk = 4`.
        let mut w = [0u32; 4 * MAX_ROUND_KEYS];
        let (words, _) = key.as_chunks::<4>();
        for (slot, word) in w.iter_mut().zip(words) {
            *slot = u32::from_be_bytes(*word);
        }
        let total = rounds.saturating_add(1).saturating_mul(4);
        // `Rcon[i / Nk]`'s first byte: 1, then doubled in GF(2^8) at each use.
        let mut rcon = 1u8;
        // `phase` is `i mod Nk`, counted along with `i`.
        let mut phase = 0usize;
        for i in nk..total {
            let prev = w.get(i.saturating_sub(1)).copied().unwrap_or(0);
            let back = w.get(i.saturating_sub(nk)).copied().unwrap_or(0);
            let temp = if phase == 0 {
                let t = sub_word(prev.rotate_left(8)) ^ u32::from(rcon).wrapping_shl(24);
                rcon = xtime(rcon);
                t
            } else if nk == 8 && phase == 4 {
                sub_word(prev)
            } else {
                prev
            };
            if let Some(slot) = w.get_mut(i) {
                *slot = back ^ temp;
            }
            phase = if phase.saturating_add(1) == nk {
                0
            } else {
                phase.saturating_add(1)
            };
        }
        let mut round_keys = [[0u8; 16]; MAX_ROUND_KEYS];
        for (round_key, words) in round_keys.iter_mut().zip(w.as_chunks::<4>().0) {
            for (dst, word) in round_key.as_chunks_mut::<4>().0.iter_mut().zip(words) {
                *dst = word.to_be_bytes();
            }
        }
        Some(Self { round_keys, rounds })
    }

    /// The round keys this key length uses: `Nr + 1` of them.
    fn keys(&self) -> &[Block] {
        self.round_keys
            .get(..=self.rounds)
            .unwrap_or(&self.round_keys)
    }

    /// The cipher (§5.1, Figure 5).
    pub(super) fn encrypt(&self, block: &mut Block) {
        let Some((first, rest)) = self.keys().split_first() else {
            return;
        };
        let Some((last, middle)) = rest.split_last() else {
            return;
        };
        add_round_key(block, first);
        for key in middle {
            sub_bytes(block, sbox);
            shift_rows(block, &SHIFT);
            mix_columns(block, [2, 3, 1, 1]);
            add_round_key(block, key);
        }
        sub_bytes(block, sbox);
        shift_rows(block, &SHIFT);
        add_round_key(block, last);
    }

    /// The inverse cipher (§5.3, Figure 12).
    pub(super) fn decrypt(&self, block: &mut Block) {
        let Some((first, rest)) = self.keys().split_first() else {
            return;
        };
        let Some((last, middle)) = rest.split_last() else {
            return;
        };
        add_round_key(block, last);
        for key in middle.iter().rev() {
            shift_rows(block, &INV_SHIFT);
            sub_bytes(block, inv_sbox);
            add_round_key(block, key);
            mix_columns(block, [14, 11, 13, 9]);
        }
        shift_rows(block, &INV_SHIFT);
        sub_bytes(block, inv_sbox);
        add_round_key(block, first);
    }
}

/// `SubWord` (§5.2): the S-box on each byte of a word.
fn sub_word(word: u32) -> u32 {
    u32::from_be_bytes(word.to_be_bytes().map(sbox))
}

/// `AddRoundKey` (§5.1.4).
fn add_round_key(block: &mut Block, key: &Block) {
    for (b, k) in block.iter_mut().zip(key) {
        *b ^= k;
    }
}

/// `SubBytes` (§5.1.1) with `sbox`, `InvSubBytes` (§5.3.2) with `inv_sbox`.
fn sub_bytes(block: &mut Block, f: fn(u8) -> u8) {
    for b in block.iter_mut() {
        *b = f(*b);
    }
}

/// `ShiftRows` (§5.1.2): row `r` moves left by `r` columns, so the new byte at `r + 4c` is
/// the old byte at `r + 4((c + r) mod 4)`.
const SHIFT: [usize; 16] = [0, 5, 10, 15, 4, 9, 14, 3, 8, 13, 2, 7, 12, 1, 6, 11];

/// `InvShiftRows` (§5.3.1): row `r` moves right by `r` columns, the new byte at `r + 4c` is
/// the old byte at `r + 4((c - r) mod 4)`.
const INV_SHIFT: [usize; 16] = [0, 13, 10, 7, 4, 1, 14, 11, 8, 5, 2, 15, 12, 9, 6, 3];

/// Applies a byte permutation: the new byte `i` is the old byte `from[i]`.
fn shift_rows(block: &mut Block, from: &[usize; 16]) {
    let old = *block;
    for (dst, &src) in block.iter_mut().zip(from) {
        *dst = old.get(src).copied().unwrap_or(0);
    }
}

/// `MixColumns` (§5.1.3) with the coefficients `[2, 3, 1, 1]`, `InvMixColumns` (§5.3.3) with
/// `[14, 11, 13, 9]`: each column is multiplied by the circulant matrix whose first row is the
/// coefficients, so output row `r` is `Σ_k m[(k - r) mod 4] · a[k]`.
fn mix_columns(block: &mut Block, m: [u8; 4]) {
    let [m0, m1, m2, m3] = m;
    for column in block.as_chunks_mut::<4>().0 {
        let [a0, a1, a2, a3] = *column;
        let row =
            |c0: u8, c1: u8, c2: u8, c3: u8| mul(a0, c0) ^ mul(a1, c1) ^ mul(a2, c2) ^ mul(a3, c3);
        *column = [
            row(m0, m1, m2, m3),
            row(m3, m0, m1, m2),
            row(m2, m3, m0, m1),
            row(m1, m2, m3, m0),
        ];
    }
}

#[cfg(test)]
pub(super) mod probe {
    //! Test access to the building blocks.
    use super::{Aes, inv_sbox, mul, sbox};

    pub(in super::super) fn s(x: u8) -> u8 {
        sbox(x)
    }
    pub(in super::super) fn inv(x: u8) -> u8 {
        inv_sbox(x)
    }
    pub(in super::super) fn gf_mul(a: u8, b: u8) -> u8 {
        mul(a, b)
    }
    /// The expanded key as the words `w[0..4(Nr + 1)]` of §5.2.
    pub(in super::super) fn words(key: &[u8]) -> Option<Vec<u32>> {
        let aes = Aes::new(key)?;
        Some(
            aes.keys()
                .iter()
                .flat_map(|k| k.as_chunks::<4>().0.iter().map(|w| u32::from_be_bytes(*w)))
                .collect(),
        )
    }
}
