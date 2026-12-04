//! The `backend_crypto` fuzz template: fuzz bytes read as the arguments of one hash and cipher
//! case (keys, IV, a split point and the payload), so every input is a valid call and the
//! fuzzer spends its time on the payload and key bytes (specs/tooling/fuzz.md).

/// Bytes before the payload: the flags, the RC4 key length, the split byte, the IV (16) and
/// the key material (32).
pub const CRYPTO_HEADER_LEN: usize = 3 + 16 + 32;

/// One case of the `backend_crypto` fuzz target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CryptoCase {
    /// The AES key: the first 16 bytes of the key material, or all 32 when bit 0 of the flags
    /// byte is set.
    pub aes_key: Vec<u8>,
    /// The RC4 key: `1 + byte 1` bytes (1 to 256), the key material repeated.
    pub rc4_key: Vec<u8>,
    /// The IV.
    pub iv: [u8; 16],
    /// Where the payload is split for the two-update hash: `byte 2` modulo `payload.len() + 1`.
    pub split: usize,
    /// Everything after the header.
    pub payload: Vec<u8>,
}

/// Reads `data` as a [`CryptoCase`]: byte 0 the flags, byte 1 the RC4 key length minus 1,
/// byte 2 the split byte, bytes 3–18 the IV, bytes 19–50 the key material, then the payload.
/// A short input reads as if padded with zero bytes (an empty payload).
pub fn crypto_from_fuzz_bytes(data: &[u8]) -> CryptoCase {
    let mut header = [0u8; CRYPTO_HEADER_LEN];
    for (dst, src) in header.iter_mut().zip(data) {
        *dst = *src;
    }
    let [flags, rc4_len, split, rest @ ..] = header;
    let (iv, material) = rest.split_at(16);
    let aes_len = if flags & 1 == 0 { 16 } else { 32 };
    let aes_key = material.iter().copied().take(aes_len).collect();
    let rc4_key = material
        .iter()
        .copied()
        .cycle()
        .take(usize::from(rc4_len).saturating_add(1))
        .collect();
    let mut iv_bytes = [0u8; 16];
    iv_bytes.copy_from_slice(iv);
    let payload = data.get(CRYPTO_HEADER_LEN..).unwrap_or(&[]).to_vec();
    let split = usize::from(split)
        .checked_rem(payload.len().saturating_add(1))
        .unwrap_or(0);
    CryptoCase {
        aes_key,
        rc4_key,
        iv: iv_bytes,
        split,
        payload,
    }
}

/// Seeds for `backend_crypto`: AES-128 with a partial last block, AES-256 with whole blocks,
/// a 256-byte RC4 key, and a header alone (an empty payload).
pub fn crypto_seeds() -> Vec<(&'static str, Vec<u8>)> {
    let seed = |flags: u8, rc4_len: u8, split: u8, payload: usize| {
        let mut bytes = vec![flags, rc4_len, split];
        bytes.extend((0u8..16).map(|i| i.wrapping_mul(17)));
        bytes.extend((0u8..32).map(|i| i.wrapping_mul(29).wrapping_add(3)));
        bytes.extend((0..payload).map(|i| u8::try_from(i % 251).unwrap_or(0)));
        bytes
    };
    vec![
        ("aes128-partial.bin", seed(0, 4, 7, 40)),
        ("aes256-whole.bin", seed(1, 15, 16, 48)),
        ("rc4-long-key.bin", seed(0, 255, 99, 100)),
        ("header-only.bin", seed(1, 0, 0, 0)),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_is_read_field_by_field() {
        let mut data = vec![1u8, 39, 10];
        data.extend(100u8..116);
        data.extend(200u8..232);
        data.extend([7, 8, 9]);
        let case = crypto_from_fuzz_bytes(&data);
        assert_eq!(case.aes_key, (200u8..232).collect::<Vec<_>>());
        assert_eq!(case.rc4_key.len(), 40);
        assert_eq!(case.rc4_key[..32], case.aes_key[..]);
        assert_eq!(case.rc4_key[32..], case.aes_key[..8]);
        assert_eq!(case.iv.to_vec(), (100u8..116).collect::<Vec<_>>());
        assert_eq!(case.payload, [7, 8, 9]);
        // 10 mod 4.
        assert_eq!(case.split, 2);

        // Bit 0 clear: AES-128 from the first 16 bytes of the material.
        data[0] = 0xfe;
        assert_eq!(
            crypto_from_fuzz_bytes(&data).aes_key,
            (200u8..216).collect::<Vec<_>>()
        );
    }

    #[test]
    fn short_and_extreme_inputs_still_give_valid_calls() {
        let empty = crypto_from_fuzz_bytes(&[]);
        assert_eq!((empty.aes_key.len(), empty.rc4_key.len()), (16, 1));
        assert_eq!((empty.split, empty.payload.len()), (0, 0));
        let longest = crypto_from_fuzz_bytes(&[1, 255, 255]);
        assert_eq!((longest.aes_key.len(), longest.rc4_key.len()), (32, 256));
        // The header exactly, and one payload byte past it.
        let exact = crypto_from_fuzz_bytes(&[0; CRYPTO_HEADER_LEN]);
        assert!(exact.payload.is_empty());
        let one = crypto_from_fuzz_bytes(&[3; CRYPTO_HEADER_LEN + 1]);
        assert_eq!((one.payload.len(), one.split), (1, 1));
    }

    #[test]
    fn a_short_header_keeps_the_bytes_it_has() {
        // Ends inside the IV: the bytes present are kept, the rest is zero.
        let case = crypto_from_fuzz_bytes(&[1, 0, 0, 0xab]);
        let mut iv = [0u8; 16];
        iv[0] = 0xab;
        assert_eq!(case.iv, iv);
        assert_eq!(case.aes_key, [0; 32]);
        assert!(case.payload.is_empty());
        // Ends inside the key material.
        let mut data = vec![1u8, 0, 0];
        data.extend([0x11; 16]);
        data.extend([0x22, 0x33]);
        let case = crypto_from_fuzz_bytes(&data);
        assert_eq!(case.iv, [0x11; 16]);
        let mut key = vec![0u8; 32];
        key[..2].copy_from_slice(&[0x22, 0x33]);
        assert_eq!(case.aes_key, key);
        assert_eq!(case.rc4_key, [0x22]);
        assert!(case.payload.is_empty());
    }

    #[test]
    fn the_seeds_cover_both_key_sizes_and_the_longest_rc4_key() {
        let cases: Vec<CryptoCase> = crypto_seeds()
            .iter()
            .map(|(_, bytes)| crypto_from_fuzz_bytes(bytes))
            .collect();
        let shape: Vec<(usize, usize, usize)> = cases
            .iter()
            .map(|c| (c.aes_key.len(), c.rc4_key.len(), c.payload.len()))
            .collect();
        assert_eq!(
            shape,
            [(16, 5, 40), (32, 16, 48), (16, 256, 100), (32, 1, 0)]
        );
    }
}
