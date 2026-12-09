//! The file key and the password checks of revisions 5 and 6 (ISO 32000-2 §7.6.4.3.3
//! Algorithm 2.A, §7.6.4.3.4 Algorithm 2.B, §7.6.4.4 Algorithms 11 to 13), on the `Hasher`
//! and `Cipher` traits (P2, P3).

use jpdf_traits::{BackendError, Cipher, DecodeLimits, Direction, HashAlgorithm, Hasher, Padding};

use crate::CryptError;
use crate::dict::{AesFields, Scheme};
use crate::password::AesCandidate;
use crate::secret::Secret;
use crate::standard::{FileKey, PermsCheck, Unlock};

/// Algorithm 2.B's least number of rounds (step e).
pub(crate) const MIN_ROUNDS: u32 = 64;

/// Algorithm 2.B's explicit loop cap (ADR 0022 point 11): the stop test ends the loop at the
/// latest after 255 + 32 = 287 rounds (it stops once the rounds done reach E's last byte
/// plus 32, and that byte is at most 255).
pub(crate) const MAX_ROUNDS: u32 = 287;

/// The longest K1 of Algorithm 2.B: 64 copies of a password of at most 127 bytes, a K of at
/// most 64 bytes and a `/U` of 48.
pub(crate) const MAX_K1_BYTES: usize = 64 * (127 + 64 + 48);

/// One SHA-2 output: 32, 48 or 64 bytes.
type Hash = Secret<64>;
/// The 32-byte hash Algorithm 2.B returns, or SHA-256's for revision 5.
type Key32 = Secret<32>;
/// K1 of Algorithm 2.B and its encryption E.
type Block = Secret<MAX_K1_BYTES>;

/// Algorithm 2.B step e, with `round` the number of rounds done (from 1): stop once at least
/// 64 are done and E's last byte is no greater than `round` − 32. qpdf 12.4.2 and mutool
/// 1.28.6 both read it so: `r6eq`'s `/U` stops at round 76 on a last byte of 44, and the
/// reading with "less than" derives another hash (specs/core/security-handler.md item 7).
pub(crate) fn stop(round: u32, last: u8) -> bool {
    round >= MIN_ROUNDS && u32::from(last).saturating_add(32) <= round
}

pub(crate) struct Ctx<'a> {
    pub(crate) scheme: &'a Scheme,
    pub(crate) fields: &'a AesFields,
    pub(crate) hasher: &'a dyn Hasher,
    pub(crate) cipher: &'a dyn Cipher,
}

impl Ctx<'_> {
    /// The candidate as user password (Algorithm 11), then as owner password (Algorithm 12;
    /// not for a 32-byte `/O`, which has no salts, ADR 0033 Decision point 5); the file key and
    /// who unlocked it, or `None`.
    pub(crate) fn unlock(
        &self,
        pw: &AesCandidate,
    ) -> Result<Option<(FileKey, Unlock)>, CryptError> {
        let u = self.scheme.u();
        if let Some(key) = self.check(pw, u, &[], &self.fields.user_key)? {
            return Ok(Some((key, Unlock::User)));
        }
        if self.scheme.owner_short {
            return Ok(None);
        }
        let o = self.scheme.o();
        Ok(self
            .check(pw, o, u, &self.fields.owner_key)?
            .map(|key| (key, Unlock::Owner)))
    }

    /// Algorithm 11 (`udata` empty, `field` `/U`, `wrapped` `/UE`) or 12 (`udata` the 48 bytes
    /// of `/U`, `field` `/O`, `wrapped` `/OE`): the hash of the candidate, the validation salt
    /// (bytes 32 to 39) and `udata` is compared with the first 32 bytes; when equal, the hash
    /// with the key salt (bytes 40 to 47) decrypts `wrapped` into the file key (Algorithm 2.A
    /// steps d and e: AES-256, CBC, a zero IV, no padding). A plain comparison (ADR 0022
    /// point 4).
    fn check(
        &self,
        pw: &AesCandidate,
        field: &[u8],
        udata: &[u8],
        wrapped: &[u8; 32],
    ) -> Result<Option<FileKey>, CryptError> {
        let (stored, validation, key_salt) = (
            field.get(..32).unwrap_or(&[]),
            field.get(32..40).unwrap_or(&[]),
            field.get(40..48).unwrap_or(&[]),
        );
        if self.hash(pw, validation, udata)?.as_slice() != stored {
            return Ok(None);
        }
        let k = self.hash(pw, key_salt, udata)?;
        self.aes::<32>(Direction::Decrypt, k.as_slice(), &[0; 16], wrapped)
            .map(Some)
    }

    /// Algorithm 13, for revision 6 (ISO 32000-2 defines it for revision 6 only, and ADR 0022
    /// point 8 applies it there): `/Perms` decrypted with the file key (AES-256 in ECB mode on
    /// one block, which is CBC with a zero IV). With the `adb` marker in bytes 9 to 11, bytes 0
    /// to 3 (low-order first) are permissions: equal to `/P`, they apply; different, the
    /// document gets the intersection of the two. Without the marker, `/P` alone applies. Byte
    /// 8 (`T` or `F`, `/EncryptMetadata`) is not compared. A `/Perms` shorter than 16 bytes
    /// is not checked (`PermsLength`, ADR 0033 Decision point 5). Returns the permissions that
    /// apply and what the check found.
    pub(crate) fn perms(&self, key: &FileKey) -> Result<(u32, PermsCheck), CryptError> {
        let p = self.scheme.permissions;
        let (6, Some(perms)) = (self.scheme.revision, &self.fields.perms) else {
            return Ok((p, PermsCheck::NotChecked));
        };
        let block = self.aes::<16>(Direction::Decrypt, key.as_slice(), &[0; 16], perms)?;
        let b = block.as_slice();
        if b.get(9..12) != Some(b"adb".as_slice()) {
            return Ok((p, PermsCheck::NoMarker));
        }
        let mut low = [0u8; 4];
        for (dst, src) in low.iter_mut().zip(b) {
            *dst = *src;
        }
        let perms = u32::from_le_bytes(low);
        Ok(if perms == p {
            (p, PermsCheck::Match)
        } else {
            (p & perms, PermsCheck::Mismatch)
        })
    }

    /// Algorithm 2.A's hash: Algorithm 2.B for revision 6, and for revision 5 SHA-256 of the
    /// password, the salt and `udata`. ISO 32000-2 deprecates revision 5 and gives it no hash
    /// of its own; the single SHA-256 is Adobe's Extension Level 3 (Adobe Supplement to ISO
    /// 32000, BaseVersion 1.7), which qpdf 12.4.2 writes (`r5`) and mutool 1.28.6 reads
    /// (`r5f`; specs/core/security-handler.md item 7).
    fn hash(&self, pw: &AesCandidate, salt: &[u8], udata: &[u8]) -> Result<Key32, CryptError> {
        let k = self.sha(HashAlgorithm::Sha256, &[pw.as_slice(), salt, udata])?;
        if self.scheme.revision == 5 {
            return Ok(Secret::from_prefix(k.as_slice()));
        }
        self.rounds(pw, k, udata, stop)
    }

    /// Algorithm 2.B steps a to f from K (step a's SHA-256), ending when `stop` says so after
    /// a round or after [`MAX_ROUNDS`] rounds; the first 32 bytes of the last K. Each round
    /// builds K1 in one fixed buffer and makes one AES call and one SHA-2 run over at most
    /// [`MAX_K1_BYTES`] bytes.
    pub(crate) fn rounds(
        &self,
        pw: &AesCandidate,
        mut k: Hash,
        udata: &[u8],
        stop: fn(u32, u8) -> bool,
    ) -> Result<Key32, CryptError> {
        let mut k1 = Block::from_prefix(&[]);
        for round in 1..=MAX_ROUNDS {
            // Step a: K1 is 64 copies of the password, K and `udata`.
            k1.clear();
            for _ in 0..64 {
                if !(k1.extend(pw.as_slice()) && k1.extend(k.as_slice()) && k1.extend(udata)) {
                    return Err(length("Algorithm 2.B input length"));
                }
            }
            // Step b: E is K1 encrypted with AES-128 in CBC mode, the first 16 bytes of K the
            // key and the next 16 the IV, no padding (K1 is a multiple of 64 bytes long).
            let iv = k
                .as_slice()
                .get(16..32)
                .and_then(|iv| <&[u8; 16]>::try_from(iv).ok())
                .ok_or(length("SHA-2 digest length"))?;
            let e =
                self.aes::<MAX_K1_BYTES>(Direction::Encrypt, k.prefix(16), iv, k1.as_slice())?;
            // Step c: the first 16 bytes of E as a big-endian number, modulo 3. Since 256 is 1
            // modulo 3, that is the sum of the 16 bytes modulo 3.
            let sum = e
                .prefix(16)
                .iter()
                .fold(0u32, |acc, b| acc.saturating_add(u32::from(*b)));
            let algorithm = match sum % 3 {
                0 => HashAlgorithm::Sha256,
                1 => HashAlgorithm::Sha384,
                _ => HashAlgorithm::Sha512,
            };
            // Step d: the new K.
            k = self.sha(algorithm, &[e.as_slice()])?;
            // Steps e and f.
            if stop(round, e.as_slice().last().copied().unwrap_or(0)) {
                break;
            }
        }
        Ok(Secret::from_prefix(k.prefix(32)))
    }

    fn sha(&self, algorithm: HashAlgorithm, parts: &[&[u8]]) -> Result<Hash, CryptError> {
        let mut state = self.hasher.start(algorithm)?;
        for p in parts {
            state.update(p);
        }
        Secret::from_vec(&mut state.finish())
            .filter(|d| d.as_slice().len() == algorithm.output_len())
            .ok_or(length("SHA-2 digest length"))
    }

    /// AES-CBC without padding, its output cap `N` bytes (32 for `/OE` and `/UE`, 16 for
    /// `/Perms`, [`MAX_K1_BYTES`] in Algorithm 2.B): fixed caps, as RC4's 32 (spec Limits).
    /// Its output is as long as its input (the `Cipher` contract); another length is the
    /// backend's error.
    fn aes<const N: usize>(
        &self,
        direction: Direction,
        key: &[u8],
        iv: &[u8; 16],
        data: &[u8],
    ) -> Result<Secret<N>, CryptError> {
        let limits = DecodeLimits {
            max_output_bytes: N,
            max_image_pixels: 0,
            max_image_dimension: 0,
            max_image_components: 0,
            max_working_bytes: 0,
            max_ops: 0,
        };
        let mut out = self
            .cipher
            .aes_cbc(direction, key, iv, data, Padding::None, &limits)?;
        Secret::from_vec(&mut out)
            .filter(|x| x.as_slice().len() == data.len())
            .ok_or(length("AES output length"))
    }
}

fn length(what: &'static str) -> CryptError {
    CryptError::Backend(BackendError::InvalidArgument(what))
}
