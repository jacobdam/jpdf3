//! `jpdf_traits::Cipher` for [`OwnCrypto`]: RC4 and AES-CBC (ISO 32000-2 §7.6.3; FIPS 197,
//! SP 800-38A §6.2) with the PKCS #7 padding of §7.6.3 (specs/core/backend-crypto.md).
//!
//! Each call checks its arguments, then the output limit, then allocates its output once, at
//! its final length, through `jpdf-mem` (P8), and works on that buffer in place.

use super::aes::{Aes, Block};
use super::rc4::Rc4;
use super::{OwnCrypto, mem};
use jpdf_traits::{BackendError, Cipher, DecodeLimits, Direction, Padding};

/// The AES block size in bytes.
const BLOCK: usize = 16;

/// A buffer of `len` bytes (`len ≥ data.len()`): a copy of `data`, then zeros, charged through
/// `jpdf-mem`.
fn copy_of(data: &[u8], len: usize) -> Result<Vec<u8>, BackendError> {
    let mut out = mem(jpdf_mem::try_filled(0u8, len))?;
    if let Some(head) = out.get_mut(..data.len()) {
        head.copy_from_slice(data);
    }
    Ok(out)
}

/// `LimitExceeded("output")` when `len` is over the cap.
fn within(len: usize, limits: &DecodeLimits) -> Result<(), BackendError> {
    if len > limits.max_output_bytes {
        Err(BackendError::LimitExceeded("output"))
    } else {
        Ok(())
    }
}

impl Cipher for OwnCrypto {
    fn rc4(&self, key: &[u8], data: &[u8], limits: &DecodeLimits) -> Result<Vec<u8>, BackendError> {
        if !(1..=256).contains(&key.len()) {
            return Err(BackendError::InvalidArgument("RC4 key length"));
        }
        within(data.len(), limits)?;
        let mut out = copy_of(data, data.len())?;
        Rc4::new(key).apply(&mut out);
        Ok(out)
    }

    fn aes_cbc(
        &self,
        direction: Direction,
        key: &[u8],
        iv: &[u8; 16],
        data: &[u8],
        padding: Padding,
        limits: &DecodeLimits,
    ) -> Result<Vec<u8>, BackendError> {
        let aes = Aes::new(key).ok_or(BackendError::InvalidArgument("AES key length"))?;
        let whole = data.len().is_multiple_of(BLOCK);
        match direction {
            Direction::Encrypt => {
                let len = match padding {
                    // PKCS #7 always adds 1 to 16 bytes, so the length is the next multiple of
                    // 16 above `data.len()`.
                    Padding::Pkcs7 => data
                        .len()
                        .checked_add(BLOCK.saturating_sub(data.len() % BLOCK))
                        .ok_or(BackendError::LimitExceeded("output"))?,
                    Padding::None if whole => data.len(),
                    Padding::None => {
                        return Err(BackendError::InvalidArgument(
                            "AES data length is not a multiple of 16",
                        ));
                    }
                };
                within(len, limits)?;
                let mut out = copy_of(data, len)?;
                // The padding: `n` bytes of value `n` after the data (n = 1..=16).
                if let Some(tail) = out.get_mut(data.len()..) {
                    let n = u8::try_from(tail.len()).unwrap_or(0);
                    tail.fill(n);
                }
                encrypt_cbc(&aes, iv, &mut out);
                Ok(out)
            }
            Direction::Decrypt => {
                if !whole {
                    return Err(BackendError::Malformed(
                        "AES ciphertext length is not a multiple of 16",
                    ));
                }
                if padding == Padding::Pkcs7 && data.is_empty() {
                    return Err(BackendError::Malformed("AES ciphertext is empty"));
                }
                // The plaintext is at most as long as the ciphertext.
                within(data.len(), limits)?;
                let mut out = copy_of(data, data.len())?;
                decrypt_cbc(&aes, iv, &mut out);
                if padding == Padding::Pkcs7 {
                    let keep = unpadded_len(&out).ok_or(BackendError::Malformed("AES padding"))?;
                    out.truncate(keep);
                }
                Ok(out)
            }
        }
    }
}

/// CBC encryption in place (SP 800-38A §6.2): `C_j = CIPH(P_j ⊕ C_{j-1})`, `C_0` being the IV.
/// `buf` holds whole blocks (the caller checks); a partial tail is left alone.
fn encrypt_cbc(aes: &Aes, iv: &Block, buf: &mut [u8]) {
    let mut prev = *iv;
    for block in buf.as_chunks_mut::<BLOCK>().0 {
        for (b, p) in block.iter_mut().zip(prev) {
            *b ^= p;
        }
        aes.encrypt(block);
        prev = *block;
    }
}

/// CBC decryption in place (SP 800-38A §6.2): `P_j = CIPH^-1(C_j) ⊕ C_{j-1}`.
fn decrypt_cbc(aes: &Aes, iv: &Block, buf: &mut [u8]) {
    let mut prev = *iv;
    for block in buf.as_chunks_mut::<BLOCK>().0 {
        let cipher = *block;
        aes.decrypt(block);
        for (b, p) in block.iter_mut().zip(prev) {
            *b ^= p;
        }
        prev = cipher;
    }
}

/// The length of `plain` without its PKCS #7 padding, or `None` when the padding is invalid:
/// the last byte `n` must be 1 to 16, and each of the last `n` bytes must be `n` (every byte is
/// checked, not only the last; trait `Cipher::aes_cbc`).
fn unpadded_len(plain: &[u8]) -> Option<usize> {
    let &n = plain.last()?;
    let n_len = usize::from(n);
    if !(1..=BLOCK).contains(&n_len) {
        return None;
    }
    let keep = plain.len().checked_sub(n_len)?;
    let tail = plain.get(keep..)?;
    tail.iter().all(|&b| b == n).then_some(keep)
}

#[cfg(test)]
pub(super) mod probe {
    //! Test access to the padding check.
    pub(in super::super) fn unpadded_len(plain: &[u8]) -> Option<usize> {
        super::unpadded_len(plain)
    }
}
