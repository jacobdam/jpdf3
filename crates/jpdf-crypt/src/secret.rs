//! Fixed-size storage for key material (ADR 0022 point 3, P12).

use std::fmt;

/// Up to `N` secret bytes: a password candidate, a key or an intermediate hash.
///
/// The storage is a fixed array, so nothing reallocates and leaves a copy behind. The type
/// has no derived `Debug`, `Display`, `Clone`, `Serialize` or `PartialEq`: its `Debug` prints
/// the type name only, and the bytes are reachable only inside this crate. On drop the bytes
/// are overwritten with zeros and passed through `black_box`; that is best effort, not a
/// guarantee (safe Rust has no volatile write).
pub(crate) struct Secret<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> Secret<N> {
    /// A copy of `src`, or `None` when it is longer than `N`.
    pub(crate) fn from_slice(src: &[u8]) -> Option<Self> {
        let mut bytes = [0u8; N];
        bytes.get_mut(..src.len())?.copy_from_slice(src);
        Some(Self {
            bytes,
            len: src.len(),
        })
    }

    /// A copy of the first `N` bytes of `src` (all of them when it is shorter).
    pub(crate) fn from_prefix(src: &[u8]) -> Self {
        let n = src.len().min(N);
        let mut bytes = [0u8; N];
        if let (Some(dst), Some(src)) = (bytes.get_mut(..n), src.get(..n)) {
            dst.copy_from_slice(src);
        }
        Self { bytes, len: n }
    }

    /// A copy of the bytes a backend returned, which are then overwritten in place whatever
    /// their length, so the caller drops a zeroed `Vec`. `None` when it is longer than `N`.
    pub(crate) fn from_vec(v: &mut Vec<u8>) -> Option<Self> {
        let secret = Self::from_slice(v);
        wipe(v);
        secret
    }

    /// Appends `b`; `false` (and nothing appended) when all `N` bytes are in use.
    pub(crate) fn push(&mut self, b: u8) -> bool {
        match self.bytes.get_mut(self.len) {
            Some(slot) => {
                *slot = b;
                self.len = self.len.saturating_add(1);
                true
            }
            None => false,
        }
    }

    /// Appends all of `src`; `false` (and nothing appended) when it doesn't fit.
    pub(crate) fn extend(&mut self, src: &[u8]) -> bool {
        let end = self.len.saturating_add(src.len());
        match self.bytes.get_mut(self.len..end) {
            Some(dst) => {
                dst.copy_from_slice(src);
                self.len = end;
                true
            }
            None => false,
        }
    }

    /// Empties it, overwriting the bytes in use with zeros.
    pub(crate) fn clear(&mut self) {
        if let Some(used) = self.bytes.get_mut(..self.len) {
            used.fill(0);
        }
        self.len = 0;
    }

    pub(crate) fn as_slice(&self) -> &[u8] {
        self.bytes.get(..self.len).unwrap_or(&[])
    }

    /// The first `n` bytes (all of them when `n` is larger).
    pub(crate) fn prefix(&self, n: usize) -> &[u8] {
        let s = self.as_slice();
        s.get(..n).unwrap_or(s)
    }

    /// A copy with every byte XORed with `x` (Algorithms 5 and 7, steps with `i`).
    pub(crate) fn xor_each(&self, x: u8) -> Self {
        let mut out = Self {
            bytes: self.bytes,
            len: self.len,
        };
        for b in &mut out.bytes {
            *b ^= x;
        }
        out
    }
}

impl<const N: usize> Drop for Secret<N> {
    fn drop(&mut self) {
        self.bytes = [0u8; N];
        std::hint::black_box(&mut self.bytes);
    }
}

impl<const N: usize> fmt::Debug for Secret<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

/// Overwrites a backend's returned buffer before it is dropped (ADR 0022 point 3).
pub(crate) fn wipe(v: &mut Vec<u8>) {
    v.iter_mut().for_each(|b| *b = 0);
    std::hint::black_box(v);
}

/// `Drop`'s wipe has no test, and the mutant that empties it survives (audit 0009, #971): Rust
/// forbids calling `drop` directly, and reading the bytes after the value is gone takes code
/// the crate forbids (CONSTITUTION 3), so no safe test can observe it. Review guards it; the
/// `black_box` makes removing the store less likely, best effort only (docs/PRINCIPLES.md P12).
#[cfg(test)]
mod tests {
    use super::Secret;

    /// `clear` zeroes the bytes that were in use, not only the length.
    #[test]
    fn clear_zeroes_the_used_bytes() {
        let mut s = Secret::<4>::from_prefix(&[1, 2, 3]);
        s.clear();
        assert_eq!(s.bytes, [0; 4]);
        assert_eq!(s.len, 0);
        // Full storage too.
        let mut s = Secret::<4>::from_prefix(&[1, 2, 3, 4]);
        s.clear();
        assert_eq!((s.bytes, s.len), ([0; 4], 0));
    }
}
