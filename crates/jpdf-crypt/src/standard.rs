//! The entry point, and the file key and the password checks of revisions 2 to 4 (ISO
//! 32000-2 §7.6.4.3.2, §7.6.4.4: Algorithms 2 to 7), on the `Hasher` and `Cipher` traits
//! (P2, P3). Revisions 5 and 6 are in `aesv3`.

use std::fmt;

use jpdf_syntax::Dict;
use jpdf_traits::{BackendError, Cipher, DecodeLimits, HashAlgorithm, Hasher};

use crate::CryptError;
use crate::aesv3;
use crate::dict::{self, Scheme};
use crate::password::{self, Candidate};
use crate::secret::Secret;

/// The longest first `/ID` element read, in bytes (ADR 0022 point 5). Revisions 2 to 4 hash
/// it; a longer one is [`CryptError::Malformed`].
pub const MAX_ID_BYTES: usize = 1024;

/// The 32-byte padding string of Algorithm 2 step (a).
const PAD: [u8; 32] = [
    0x28, 0xBF, 0x4E, 0x5E, 0x4E, 0x75, 0x8A, 0x41, 0x64, 0x00, 0x4E, 0x56, 0xFF, 0xFA, 0x01, 0x08,
    0x2E, 0x2E, 0x00, 0xB6, 0xD0, 0x68, 0x3E, 0x80, 0x2F, 0x0C, 0xA9, 0xFE, 0x64, 0x53, 0x69, 0x7A,
];

/// The file key: 5 to 16 bytes for revisions 2 to 4, 32 for 5 and 6.
pub(crate) type FileKey = Secret<32>;
/// One MD5 output.
type Digest = Secret<16>;
/// A padded password, or an RC4 output of up to 32 bytes.
type Block = Secret<32>;

/// Which password unlocked the document (ADR 0022 point 2). The password itself is never
/// kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unlock {
    User,
    Owner,
}

/// What the `/Perms` check (Algorithm 13) found (ADR 0022 point 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PermsCheck {
    /// Revisions 2 to 5: no `/Perms` check (ISO 32000-2 defines it for revision 6); or a
    /// revision 6 `/Perms` shorter than 16 bytes (`PermsLength`, ADR 0033 Decision point 5).
    /// `/P` applies.
    NotChecked,
    /// `/Perms` decrypts with its `adb` marker to the permissions of `/P`.
    Match,
    /// `/Perms` decrypts with its marker to other permissions: the intersection of the two
    /// applies (the more restrictive grant for each bit).
    Mismatch,
    /// `/Perms` decrypts without its marker: `/P` alone applies.
    NoMarker,
}

/// An unlocked standard security handler: the validated scheme and the file key, which stays
/// inside this crate (P12).
pub struct StandardHandler {
    scheme: Scheme,
    unlocked_by: Unlock,
    permissions: u32,
    perms_check: PermsCheck,
    // Read by the decryption of strings and streams (#581); the tests read it now.
    _file_key: FileKey,
}

impl StandardHandler {
    pub fn scheme(&self) -> &Scheme {
        &self.scheme
    }

    pub fn unlocked_by(&self) -> Unlock {
        self.unlocked_by
    }

    /// The permissions that apply, as 32 bits (Table 22): `/P`, or for revision 6 the
    /// intersection of `/P` and `/Perms` when they differ ([`PermsCheck::Mismatch`]). An owner
    /// unlock's grant of every permission is ADR 0022 task 3's.
    pub fn permissions(&self) -> u32 {
        self.permissions
    }

    /// What the revision 6 `/Perms` check found, for the report (ADR 0022 point 8).
    pub fn perms_check(&self) -> PermsCheck {
        self.perms_check
    }

    #[cfg(test)]
    pub(crate) fn file_key(&self) -> &[u8] {
        self._file_key.as_slice()
    }
}

impl fmt::Debug for StandardHandler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("StandardHandler")
            .field("scheme", &self.scheme)
            .field("unlocked_by", &self.unlocked_by)
            .field("permissions", &self.permissions)
            .field("perms_check", &self.perms_check)
            .finish_non_exhaustive()
    }
}

/// Reads `encrypt` (its read values direct, ADR 0022 point 5) and unlocks it with `password`
/// (`None`: the empty password), tried as user password and then as owner password, each with
/// its candidates (ADR 0022 points 1 and 2). `first_id` is the first element of the `/ID` the
/// caller selected (point 5): the empty string for a document without one. Revisions 5 and 6
/// don't read it.
///
/// Work is bounded whatever the dictionary holds (point 11). Revisions 2 to 4: at most two
/// candidates, each checked as user password (52 MD5 runs and 20 RC4 passes for revisions 3
/// and 4, 1 and 1 for revision 2) and as owner password (51 more MD5 runs and 20 RC4 passes, 1
/// and 1, then a user check). Revisions 5 and 6: one candidate, at most three hashes (two
/// validations and one key) of at most 287 Algorithm 2.B rounds each (one AES call per
/// round), and two more AES calls (the key and, for revision 6, `/Perms`).
pub fn unlock(
    encrypt: &Dict,
    first_id: &[u8],
    password: Option<&str>,
    hasher: &dyn Hasher,
    cipher: &dyn Cipher,
) -> Result<StandardHandler, CryptError> {
    let text = password::text(password)?;
    let scheme = dict::parse(encrypt)?;
    if let Some(fields) = &scheme.aes {
        let ctx = aesv3::Ctx {
            scheme: &scheme,
            fields,
            hasher,
            cipher,
        };
        let Some((file_key, unlocked_by)) = ctx.unlock(&password::aes_candidate(text))? else {
            return Err(not_found(password));
        };
        let (permissions, perms_check) = ctx.perms(&file_key)?;
        return Ok(StandardHandler {
            scheme,
            unlocked_by,
            permissions,
            perms_check,
            _file_key: file_key,
        });
    }
    let candidates = password::candidates(Some(text))?;
    if first_id.len() > MAX_ID_BYTES {
        return Err(CryptError::Malformed(
            "first /ID element longer than 1024 bytes",
        ));
    }
    let ctx = Ctx {
        scheme: &scheme,
        id: first_id,
        hasher,
        cipher,
    };
    let mut found = None;
    for c in candidates.iter() {
        if let Some(key) = ctx.check_user(&pad(c))? {
            found = Some((key, Unlock::User));
            break;
        }
    }
    if found.is_none() {
        for c in candidates.iter() {
            if let Some(key) = ctx.check_owner(c)? {
                found = Some((key, Unlock::Owner));
                break;
            }
        }
    }
    match found {
        Some((file_key, unlocked_by)) => Ok(StandardHandler {
            permissions: scheme.permissions,
            perms_check: PermsCheck::NotChecked,
            scheme,
            unlocked_by,
            _file_key: file_key,
        }),
        None => Err(not_found(password)),
    }
}

/// No check unlocked: `IncorrectPassword` when the caller gave a password, else
/// `PasswordRequired` (ADR 0022 point 10).
fn not_found(password: Option<&str>) -> CryptError {
    if password.is_some() {
        CryptError::IncorrectPassword
    } else {
        CryptError::PasswordRequired
    }
}

/// Algorithm 2 step (a): the first 32 bytes of the candidate followed by `PAD`.
pub(crate) fn pad(c: &Candidate) -> Block {
    let p = c.as_slice();
    let mut buf = [0u8; 32];
    for (i, slot) in buf.iter_mut().enumerate() {
        *slot = match p.get(i) {
            Some(b) => *b,
            None => PAD.get(i.saturating_sub(p.len())).copied().unwrap_or(0),
        };
    }
    let out = Secret::from_prefix(&buf);
    buf = [0u8; 32];
    std::hint::black_box(&mut buf);
    out
}

struct Ctx<'a> {
    scheme: &'a Scheme,
    id: &'a [u8],
    hasher: &'a dyn Hasher,
    cipher: &'a dyn Cipher,
}

impl Ctx<'_> {
    fn md5(&self, parts: &[&[u8]]) -> Result<Digest, CryptError> {
        let mut state = self.hasher.start(HashAlgorithm::Md5)?;
        for p in parts {
            state.update(p);
        }
        Secret::from_vec(&mut state.finish())
            .filter(|d| d.as_slice().len() == 16)
            .ok_or(CryptError::Backend(BackendError::InvalidArgument(
                "MD5 digest length",
            )))
    }

    fn rc4(&self, key: &[u8], data: &[u8]) -> Result<Block, CryptError> {
        let limits = DecodeLimits {
            max_output_bytes: 32,
            max_image_pixels: 0,
            max_image_dimension: 0,
            max_image_components: 0,
            max_working_bytes: 0,
            max_ops: 0,
        };
        // RC4's output is as long as its input (the `Cipher` contract); another length is the
        // backend's error, never a wrong password.
        Secret::from_vec(&mut self.cipher.rc4(key, data, &limits)?)
            .filter(|x| x.as_slice().len() == data.len())
            .ok_or(CryptError::Backend(BackendError::InvalidArgument(
                "RC4 output length",
            )))
    }

    /// Algorithm 2: the file key from a padded password.
    fn file_key(&self, padded: &Block) -> Result<FileKey, CryptError> {
        let s = self.scheme;
        let p = s.permissions.to_le_bytes();
        let no_metadata: &[u8] = if s.revision >= 4 && !s.encrypt_metadata {
            &[0xFF; 4]
        } else {
            &[]
        };
        let mut d = self.md5(&[padded.as_slice(), s.o(), &p, self.id, no_metadata])?;
        if s.revision >= 3 {
            for _ in 0..50 {
                d = self.md5(&[d.prefix(s.key_len)])?;
            }
        }
        Ok(Secret::from_prefix(d.prefix(s.key_len)))
    }

    /// Algorithms 4 and 5 compute `/U` from a file key; Algorithm 6 compares it with the
    /// file's: all 32 bytes for revision 2, the first 16 for revisions 3 and 4. A plain
    /// comparison (ADR 0022 point 4).
    fn check_user(&self, padded: &Block) -> Result<Option<FileKey>, CryptError> {
        let s = self.scheme;
        let key = self.file_key(padded)?;
        let matches = if s.revision == 2 {
            self.rc4(key.as_slice(), &PAD)?.as_slice() == s.u()
        } else {
            let h = self.md5(&[&PAD, self.id])?;
            let mut x = self.rc4(key.as_slice(), h.as_slice())?;
            for i in 1..=19u8 {
                x = self.rc4(key.xor_each(i).as_slice(), x.as_slice())?;
            }
            Some(x.as_slice()) == s.u().get(..16)
        };
        Ok(matches.then_some(key))
    }

    /// Algorithm 7: the RC4 key of Algorithm 3 steps (a) to (d) from the owner candidate
    /// decrypts `/O` into the user password, which Algorithm 6 then checks. Step (c)'s 50 MD5
    /// runs hash the first n bytes of each digest, as qpdf 12.4.2 and mutool 1.28.6 both read
    /// it (P14); ISO 32000-2's text hashes the whole digest, which is the same bytes for a
    /// 16-byte key and differs only for a shorter one (specs/core/security-handler.md item 7).
    fn check_owner(&self, candidate: &Candidate) -> Result<Option<FileKey>, CryptError> {
        let s = self.scheme;
        let mut d = self.md5(&[pad(candidate).as_slice()])?;
        if s.revision >= 3 {
            for _ in 0..50 {
                d = self.md5(&[d.prefix(s.key_len)])?;
            }
        }
        let key: FileKey = Secret::from_prefix(d.prefix(s.key_len));
        let user = if s.revision == 2 {
            self.rc4(key.as_slice(), s.o())?
        } else {
            let mut x = self.rc4(key.xor_each(19).as_slice(), s.o())?;
            for i in (0..19u8).rev() {
                x = self.rc4(key.xor_each(i).as_slice(), x.as_slice())?;
            }
            x
        };
        self.check_user(&user)
    }
}
