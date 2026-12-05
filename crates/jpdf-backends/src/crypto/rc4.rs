//! RC4 (ISO 32000-2 §7.6.3, Algorithm 1: the encryption of strings and streams with
//! revisions 2–4): the key-scheduling step fills a 256-byte permutation from the key, and each
//! output byte is the input byte XOR the next keystream byte. Encryption and decryption are the
//! same operation.

/// The RC4 state: the permutation `S` and the two indices `i` and `j`.
///
/// It holds key material, so it has no `Debug` or `Clone` (ADR 0022 point 3); it lives on the
/// stack of one call and is not wiped (not claimed, ADR 0022 point 3).
pub(super) struct Rc4 {
    s: [u8; 256],
    i: u8,
    j: u8,
}

impl Rc4 {
    /// The key-scheduling step: `S` starts as the identity, then for each position `i`,
    /// `j = j + S[i] + key[i mod keylength]` and `S[i]` and `S[j]` swap. `key` must not be
    /// empty (the caller checks 1–256 bytes); an empty key leaves the identity.
    pub(super) fn new(key: &[u8]) -> Self {
        let mut s = [0u8; 256];
        for (slot, value) in s.iter_mut().zip(0..=u8::MAX) {
            *slot = value;
        }
        let mut state = Self { s, i: 0, j: 0 };
        let mut j = 0u8;
        // `cycle` repeats the key over the 256 positions (`key[i mod keylength]`).
        for (i, &k) in (0..=u8::MAX).zip(key.iter().cycle()) {
            j = j.wrapping_add(state.get(i)).wrapping_add(k);
            state.swap(i, j);
        }
        state
    }

    /// `S[index]`. A `u8` index is always inside the 256-byte array; `get` keeps the code free
    /// of panicking indexing.
    fn get(&self, index: u8) -> u8 {
        self.s.get(usize::from(index)).copied().unwrap_or(0)
    }

    /// Swaps `S[a]` and `S[b]`.
    fn swap(&mut self, a: u8, b: u8) {
        let (va, vb) = (self.get(a), self.get(b));
        if let Some(slot) = self.s.get_mut(usize::from(a)) {
            *slot = vb;
        }
        if let Some(slot) = self.s.get_mut(usize::from(b)) {
            *slot = va;
        }
    }

    /// XORs `data` with the next `data.len()` keystream bytes: `i = i + 1`, `j = j + S[i]`,
    /// swap `S[i]` and `S[j]`, then the keystream byte is `S[S[i] + S[j]]`.
    pub(super) fn apply(&mut self, data: &mut [u8]) {
        for byte in data {
            self.i = self.i.wrapping_add(1);
            self.j = self.j.wrapping_add(self.get(self.i));
            self.swap(self.i, self.j);
            let k = self.get(self.get(self.i).wrapping_add(self.get(self.j)));
            *byte ^= k;
        }
    }
}
