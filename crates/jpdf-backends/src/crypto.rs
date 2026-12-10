//! Our own [`Hasher`]: MD5 (RFC 1321), SHA-1, SHA-256, SHA-384 and SHA-512 (FIPS 180-4), and
//! our own [`jpdf_traits::Cipher`]: RC4 (ISO 32000-2 §7.6.3) and AES-128/256 in CBC mode
//! (FIPS 197, SP 800-38A; `cipher.rs`), written from those documents
//! (specs/core/backend-crypto.md; ADR 0016 decision 2, #455, #570).
//! No third-party crate and no code from another engine or crypto library (CONSTITUTION 16).
//!
//! All five share one Merkle–Damgård framing ([`Framed`]): a block buffer, a byte count, and
//! the padding of RFC 1321 §3.1–3.2 and FIPS 180-4 §5.1 (a `1` bit, zeros, then the message
//! length in bits). Each algorithm supplies only its compression function and digest
//! encoding ([`Compress`]).

mod aes;
mod cipher;
mod md5;
mod rc4;
mod sha1;
mod sha2;

#[cfg(test)]
mod cipher_tests;
#[cfg(test)]
mod tests;

use jpdf_traits::{BackendError, HashAlgorithm, HashState, Hasher};

/// Our own crypto backend. It holds no state: each call builds its own hash state, so one value
/// can serve any number of calls and threads.
#[derive(Debug, Clone, Copy, Default)]
pub struct OwnCrypto;

/// A refused `jpdf-mem` charge (ADR 0017 §2: backends report it as `LimitExceeded("memory")`).
fn mem<T>(result: Result<T, jpdf_mem::MemError>) -> Result<T, BackendError> {
    result.map_err(|_| BackendError::LimitExceeded("memory"))
}

/// A new hash state for `core`. Each state is a fixed-size value (at most 128 bytes of buffer
/// plus the chaining value), boxed through `jpdf-mem` so a refused charge is an error, not an
/// abort.
fn boxed<C: Compress<B> + 'static, const B: usize>(
    core: C,
) -> Result<Box<dyn HashState>, BackendError> {
    // The digest's buffer comes first, so `finish` allocates nothing (P8).
    let out = mem(jpdf_mem::try_filled(0u8, C::OUTPUT))?;
    let state: Box<dyn HashState> = mem(jpdf_mem::try_box(Framed::new(core, out)))?;
    Ok(state)
}

impl Hasher for OwnCrypto {
    fn start(&self, algorithm: HashAlgorithm) -> Result<Box<dyn HashState>, BackendError> {
        match algorithm {
            HashAlgorithm::Md5 => boxed(md5::Md5::new()),
            HashAlgorithm::Sha1 => boxed(sha1::Sha1::new()),
            HashAlgorithm::Sha256 => boxed(sha2::Sha256::new()),
            HashAlgorithm::Sha384 => boxed(sha2::Sha384Out::new()),
            HashAlgorithm::Sha512 => boxed(sha2::Sha512Out::new()),
        }
    }
}

/// How the message length is written in the last block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Length {
    /// MD5 (RFC 1321 §3.2): the low 64 bits of the bit length, least significant byte first.
    Le64,
    /// SHA-1, SHA-256 (FIPS 180-4 §5.1.1): the bit length as 64 bits, most significant first.
    /// FIPS 180-4 defines messages shorter than 2^64 bits only; longer ones keep the low 64
    /// bits, as MD5 does.
    Be64,
    /// SHA-384, SHA-512 (FIPS 180-4 §5.1.2): the bit length as 128 bits, most significant
    /// first.
    Be128,
}

impl Length {
    /// The encoded length field of a message of `bytes` bytes (the count kept modulo 2^128),
    /// 8 or 16 bytes long.
    fn field(self, bytes: u128) -> [u8; 16] {
        // The bit count modulo 2^128; each encoding keeps the bits it has room for.
        let bits = bytes.wrapping_shl(3);
        let mut out = [0u8; 16];
        match self {
            Self::Le64 => {
                let low = bits.to_le_bytes();
                if let (Some(dst), Some(src)) = (out.get_mut(..8), low.get(..8)) {
                    dst.copy_from_slice(src);
                }
            }
            Self::Be64 => {
                let all = bits.to_be_bytes();
                if let (Some(dst), Some(src)) = (out.get_mut(..8), all.get(8..)) {
                    dst.copy_from_slice(src);
                }
            }
            Self::Be128 => out = bits.to_be_bytes(),
        }
        out
    }

    /// Bytes of the length field.
    fn len(self) -> usize {
        match self {
            Self::Le64 | Self::Be64 => 8,
            Self::Be128 => 16,
        }
    }
}

/// One algorithm's compression function over `B`-byte blocks and its digest encoding.
trait Compress<const B: usize> {
    /// How the length is written in the last block.
    const LENGTH: Length;
    /// Digest length in bytes ([`HashAlgorithm::output_len`]).
    const OUTPUT: usize;
    /// Processes one block into the chaining value.
    fn compress(&mut self, block: &[u8; B]);
    /// The chaining value as bytes, at least [`Self::OUTPUT`] of them (SHA-384 truncates the
    /// 64 bytes of SHA-512's).
    fn chaining_bytes(&self) -> [u8; 64];
}

/// Zero bytes for the padding, as many as the largest block.
const ZEROS: [u8; 128] = [0; 128];

/// The Merkle–Damgård framing shared by every algorithm: buffers input into `B`-byte blocks,
/// counts it, and pads the last block. No `Debug` or `Clone`, nor on the chaining values: key
/// derivation feeds it the password and the file key, and the cipher states leave them out for
/// the same reason (specs/core/backend-crypto.md, Key material).
struct Framed<C, const B: usize> {
    core: C,
    /// Input not yet compressed: `buf[..filled]`, always less than one block.
    buf: [u8; B],
    filled: usize,
    /// Bytes fed so far, modulo 2^128.
    total: u128,
    /// The digest's buffer, [`Compress::OUTPUT`] bytes, charged through `jpdf-mem` when the
    /// state is made; `digest` fills it.
    out: Vec<u8>,
}

impl<C: Compress<B>, const B: usize> Framed<C, B> {
    fn new(core: C, out: Vec<u8>) -> Self {
        Self {
            core,
            buf: [0; B],
            filled: 0,
            total: 0,
            out,
        }
    }

    /// Feeds bytes to the compression function without counting them (the padding goes
    /// through here too).
    fn absorb(&mut self, mut data: &[u8]) {
        while !data.is_empty() {
            if self.filled == 0 {
                // Whole blocks straight from the input, no copy.
                let (blocks, rest) = data.as_chunks::<B>();
                for block in blocks {
                    self.core.compress(block);
                }
                data = rest;
                if data.is_empty() {
                    return;
                }
            }
            // `filled < B` always holds here, so `room` is at least 1.
            let room = B.saturating_sub(self.filled);
            let take = room.min(data.len());
            let Some((head, rest)) = data.split_at_checked(take) else {
                return;
            };
            let end = self.filled.saturating_add(take);
            if let Some(dst) = self.buf.get_mut(self.filled..end) {
                dst.copy_from_slice(head);
            }
            self.filled = end;
            if self.filled == B {
                self.core.compress(&self.buf);
                self.filled = 0;
            }
            data = rest;
        }
    }

    /// The padded last block(s) and the digest.
    fn digest(mut self) -> Vec<u8> {
        let length = C::LENGTH.field(self.total);
        // The `1` bit, then zeros until exactly the length field's bytes are left in the block
        // (one more block when fewer than that are left after the `1` bit).
        self.absorb(&[0x80]);
        let end = B.saturating_sub(C::LENGTH.len());
        // `filled < B` and `end < B`, so the run is shorter than one block.
        let zeros = match end.checked_sub(self.filled) {
            Some(n) => n,
            None => B.saturating_sub(self.filled).saturating_add(end),
        };
        self.absorb(ZEROS.get(..zeros).unwrap_or(&[]));
        self.absorb(length.get(..C::LENGTH.len()).unwrap_or(&[]));
        let bytes = self.core.chaining_bytes();
        let digest = bytes.get(..C::OUTPUT).unwrap_or(&[]);
        self.out.truncate(digest.len());
        for (to, from) in self.out.iter_mut().zip(digest) {
            *to = *from;
        }
        self.out
    }
}

impl<C: Compress<B>, const B: usize> HashState for Framed<C, B> {
    fn update(&mut self, data: &[u8]) {
        let n = u128::try_from(data.len()).unwrap_or(u128::MAX);
        self.total = self.total.wrapping_add(n);
        self.absorb(data);
    }

    fn finish(self: Box<Self>) -> Vec<u8> {
        (*self).digest()
    }
}

/// Writes `words` into `out` with `to_bytes` (each word's bytes in its encoding order).
fn put_words<W: Copy, const N: usize>(
    out: &mut [u8],
    words: &[W],
    to_bytes: impl Fn(W) -> [u8; N],
) {
    for (dst, w) in out.as_chunks_mut::<N>().0.iter_mut().zip(words) {
        *dst = to_bytes(*w);
    }
}

/// Reads `block` as words with `from_bytes`.
fn get_words<W: Copy + Default, const N: usize, const M: usize>(
    block: &[u8],
    from_bytes: impl Fn([u8; N]) -> W,
) -> [W; M] {
    let mut words = [W::default(); M];
    for (w, src) in words.iter_mut().zip(block.as_chunks::<N>().0) {
        *w = from_bytes(*src);
    }
    words
}
