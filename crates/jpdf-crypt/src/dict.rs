//! The standard handler's encryption dictionary, revisions 2 to 6 (ISO 32000-2 §7.6.2
//! Table 20, §7.6.4.2 Table 21, §7.6.5 Table 25; ADR 0022 points 6 and 11).

use jpdf_syntax::{Dict, Object};

use crate::CryptError;

/// How strings, streams or embedded files are decrypted (§7.6.5, `/CFM`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryptFilter {
    /// Not encrypted: `/Identity`, or `/CFM /None`.
    Identity,
    /// RC4 with the file key's length (`/V` 1 and 2, or `/CFM /V2`).
    Rc4,
    /// AES-128 in CBC mode (`/CFM /AESV2`).
    AesV2,
    /// AES-256 in CBC mode (`/CFM /AESV3`, `/V 5`).
    AesV3,
}

/// What the encryption dictionary says, once validated. Public file data only: no key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scheme {
    /// `/V`: 1, 2, 4 or 5.
    pub version: u8,
    /// `/R`: 2 to 6.
    pub revision: u8,
    /// The file key's length in bytes: 5 to 16, or 32 for `/V 5`.
    pub key_len: usize,
    /// `/P` as 32 bits (Table 22).
    pub permissions: u32,
    /// `/EncryptMetadata`; read for `/V` 4 and 5 only, `true` otherwise.
    pub encrypt_metadata: bool,
    /// The filter for strings (`/StrF` for `/V` 4 and 5).
    pub strings: CryptFilter,
    /// The filter for streams (`/StmF` for `/V` 4 and 5).
    pub streams: CryptFilter,
    /// The filter for embedded file streams (`/EFF` for `/V` 4 and 5, else as `streams`).
    pub embedded_files: CryptFilter,
    /// `/O` and `/U`: 32 bytes for revisions 2 to 4, whose last 16 are zero here; the
    /// leading 48 bytes for revisions 5 and 6.
    pub(crate) owner: [u8; 48],
    pub(crate) user: [u8; 48],
    /// `/OE`, `/UE` and `/Perms` of revisions 5 and 6.
    pub(crate) aes: Option<AesFields>,
}

/// The values only revisions 5 and 6 read (Table 21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AesFields {
    pub(crate) owner_key: [u8; 32],
    pub(crate) user_key: [u8; 32],
    pub(crate) perms: [u8; 16],
}

impl Scheme {
    /// `/O` as the revision reads it: 32 bytes, or 48 for revisions 5 and 6.
    pub(crate) fn o(&self) -> &[u8] {
        self.owner.get(..self.field_len()).unwrap_or(&self.owner)
    }

    /// `/U` as the revision reads it: 32 bytes, or 48 for revisions 5 and 6.
    pub(crate) fn u(&self) -> &[u8] {
        self.user.get(..self.field_len()).unwrap_or(&self.user)
    }

    fn field_len(&self) -> usize {
        if self.revision >= 5 { 48 } else { 32 }
    }
}

/// Reads and validates `encrypt`. Every value it reads must be direct: the caller resolves
/// references first (ADR 0022 point 5, task 1), so one left here is `Unsupported`.
pub(crate) fn parse(encrypt: &Dict) -> Result<Scheme, CryptError> {
    bounded(encrypt)?;
    match get(encrypt, b"Filter")? {
        None => return Err(CryptError::Malformed("/Filter missing")),
        Some(Object::Name(n)) if n.as_slice() == b"Standard" => {}
        Some(Object::Name(_)) => {
            return Err(CryptError::Unsupported(
                "security handler other than /Standard",
            ));
        }
        Some(v) => return Err(not_a(v, "/Filter is not a name")),
    }
    let version = int(encrypt, b"V")?.unwrap_or_default();
    let revision = int(encrypt, b"R")?.ok_or(CryptError::Malformed("/R missing"))?;
    let (version, revision) = match (version, revision) {
        (_, r) if r > 6 => {
            return Err(CryptError::Unsupported("security handler revision above 6"));
        }
        (3, _) => return Err(CryptError::Unsupported("/V 3 (unpublished algorithm)")),
        (1, 2 | 3) | (2, 3) | (4, 4) | (5, 5 | 6) => (version, revision),
        _ => {
            return Err(CryptError::Malformed(
                "/V and /R are not a pair ISO 32000-2 defines",
            ));
        }
    };
    let (Ok(version), Ok(revision)) = (u8::try_from(version), u8::try_from(revision)) else {
        return Err(CryptError::Malformed(
            "/V and /R are not a pair ISO 32000-2 defines",
        ));
    };
    let key_len = match version {
        2 => {
            let bits = int(encrypt, b"Length")?.unwrap_or(40);
            if !(40..=128).contains(&bits) || bits % 8 != 0 {
                return Err(CryptError::Malformed(
                    "/Length not a multiple of 8 from 40 to 128",
                ));
            }
            usize::try_from(bits / 8).map_err(|_| CryptError::Malformed("/Length"))?
        }
        4 => 16,
        5 => 32,
        _ => 5,
    };
    // Any integer, read by its low 32 bits (two's complement): -4, 4294967292 and 8589934588
    // are the same flags, as qpdf 12.4.2 and mutool 1.28.6 both read them (P14; the probe is
    // in specs/core/security-handler.md item 7).
    let permissions = match int(encrypt, b"P")? {
        None => return Err(CryptError::Malformed("/P missing")),
        Some(p) => u32::try_from(p & 0xFFFF_FFFF).map_err(|_| CryptError::Malformed("/P"))?,
    };
    let (owner, user) = if revision >= 5 {
        (
            field48(encrypt, b"O", "/O missing", "/O shorter than 48 bytes")?,
            field48(encrypt, b"U", "/U missing", "/U shorter than 48 bytes")?,
        )
    } else {
        (
            widen(field::<32>(encrypt, b"O", "/O missing", "/O not 32 bytes")?),
            widen(field::<32>(encrypt, b"U", "/U missing", "/U not 32 bytes")?),
        )
    };
    let aes = if revision >= 5 {
        Some(AesFields {
            owner_key: field(encrypt, b"OE", "/OE missing", "/OE not 32 bytes")?,
            user_key: field(encrypt, b"UE", "/UE missing", "/UE not 32 bytes")?,
            perms: field(encrypt, b"Perms", "/Perms missing", "/Perms not 16 bytes")?,
        })
    } else {
        None
    };
    let (encrypt_metadata, strings, streams, embedded_files) = if version >= 4 {
        let em = match get(encrypt, b"EncryptMetadata")? {
            None => true,
            Some(Object::Bool(b)) => *b,
            Some(v) => return Err(not_a(v, "/EncryptMetadata is not a boolean")),
        };
        let streams = filter(encrypt, b"StmF", version)?;
        let strings = filter(encrypt, b"StrF", version)?;
        let eff = match get(encrypt, b"EFF")? {
            None => streams,
            Some(_) => filter(encrypt, b"EFF", version)?,
        };
        (em, strings, streams, eff)
    } else {
        (true, CryptFilter::Rc4, CryptFilter::Rc4, CryptFilter::Rc4)
    };
    Ok(Scheme {
        version,
        revision,
        key_len,
        permissions,
        encrypt_metadata,
        strings,
        streams,
        embedded_files,
        owner,
        user,
        aes,
    })
}

/// The most entries the encryption dictionary, its `/CF` and a `/CF` entry it uses may have
/// (12 keys are defined for the first, a few for the others). Checked before any lookup, so
/// the lookups are bounded work whatever the caller built.
pub const MAX_DICT_ENTRIES: usize = 64;

/// The longest crypt filter name looked up in `/CF` (the 127-byte name limit of ISO 32000-2
/// Annex C).
const MAX_NAME_BYTES: usize = 127;

/// Every lookup in the encryption dictionary, its `/CF` and a `/CF` entry; the tests count
/// them to check that the entry bound comes first.
///
/// A key read here that appears twice with different values is `Malformed`: `Dict::get` reads
/// the first value, qpdf 12.4.2 and mutool 1.28.6 the last (a wrong second `/U` or `/O` after
/// a valid one makes both refuse a file the first value would open), and reading the last
/// would be a tolerance with no `Recovery` kind. A key repeated with the same value, and a key
/// this crate doesn't read, change nothing: both engines open such files
/// (specs/core/security-handler.md items 3 and 7). Only the entries after the first with this
/// key are compared with it, and only when both values are scalars (a number, a boolean, null,
/// a name, or a string of at most [`MAX_COMPARED_BYTES`]); a repeated dictionary, array,
/// reference or longer string is refused without a comparison. So a lookup is at most 64 key
/// comparisons against a name of at most 127 bytes and 63 value comparisons of at most 1024
/// bytes each, whatever the values hold.
fn get<'a>(d: &'a Dict, key: &[u8]) -> Result<Option<&'a Object>, CryptError> {
    #[cfg(test)]
    LOOKUPS.with(|n| n.set(n.get().saturating_add(1)));
    let first = d.get(key);
    let mut same_key =
        d.0.iter()
            .filter(|(k, _)| k.as_slice() == key)
            .map(|(_, v)| v);
    let Some(head) = same_key.next() else {
        return Ok(None);
    };
    let mut repeated = false;
    for later in same_key {
        if !(scalar(head) && scalar(later) && later == head) {
            return Err(CryptError::Malformed(
                "a key read twice with different values",
            ));
        }
        repeated = true;
    }
    // Every value null, once or more: the key is absent, as one null is (`Dict::get`).
    if repeated && matches!(head, Object::Null) {
        return Ok(None);
    }
    Ok(first)
}

/// The longest string a repeated key's values are compared at (a revision 5 or 6 `/O` or `/U`
/// is 48 bytes); a longer repeated string is refused.
const MAX_COMPARED_BYTES: usize = 1024;

/// A value that two entries of one key may share: compared at a fixed cost.
fn scalar(v: &Object) -> bool {
    match v {
        Object::Integer(_) | Object::Real(_) | Object::Bool(_) | Object::Null => true,
        Object::Name(n) => n.len() <= MAX_NAME_BYTES,
        Object::String(s) => s.len() <= MAX_COMPARED_BYTES,
        _ => false,
    }
}

#[cfg(test)]
thread_local! {
    /// The lookups `get` made on this thread.
    pub(crate) static LOOKUPS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn bounded(d: &Dict) -> Result<(), CryptError> {
    if d.0.len() > MAX_DICT_ENTRIES {
        return Err(CryptError::Malformed(
            "dictionary with more than 64 entries",
        ));
    }
    Ok(())
}

/// A reference where a direct value was read is `Unsupported` (the caller resolves them);
/// any other wrong type is `Malformed`.
fn not_a(v: &Object, what: &'static str) -> CryptError {
    match v {
        Object::Ref(_) => CryptError::Unsupported("indirect value in the encryption dictionary"),
        _ => CryptError::Malformed(what),
    }
}

/// An integer entry, or `None` when absent.
fn int(d: &Dict, key: &'static [u8]) -> Result<Option<i64>, CryptError> {
    match get(d, key)? {
        None => Ok(None),
        Some(Object::Integer(i)) => Ok(Some(*i)),
        Some(v) => Err(not_a(v, "an integer entry is not an integer")),
    }
}

/// A string entry of exactly `N` bytes.
fn field<const N: usize>(
    d: &Dict,
    key: &'static [u8],
    missing: &'static str,
    wrong: &'static str,
) -> Result<[u8; N], CryptError> {
    match get(d, key)? {
        None => Err(CryptError::Malformed(missing)),
        Some(Object::String(s)) => {
            <[u8; N]>::try_from(s.as_slice()).map_err(|_| CryptError::Malformed(wrong))
        }
        Some(v) => Err(not_a(v, wrong)),
    }
}

/// `/O` or `/U` of revisions 5 and 6: at least 48 bytes, read by the leading 48 (ADR 0022
/// point 11's tolerance; qpdf 12.4.2 and mutool 1.28.6 both open 49 and 64 bytes; at 47
/// mutool refuses and qpdf opens, so shorter is `Malformed`, specs/core/security-handler.md
/// item 7).
fn field48(
    d: &Dict,
    key: &'static [u8],
    missing: &'static str,
    short: &'static str,
) -> Result<[u8; 48], CryptError> {
    match get(d, key)? {
        None => Err(CryptError::Malformed(missing)),
        Some(Object::String(s)) => s
            .get(..48)
            .and_then(|lead| <[u8; 48]>::try_from(lead).ok())
            .ok_or(CryptError::Malformed(short)),
        Some(v) => Err(not_a(v, short)),
    }
}

/// A 32-byte `/O` or `/U` in the 48-byte field, its last 16 bytes zero.
fn widen(v: [u8; 32]) -> [u8; 48] {
    let mut out = [0u8; 48];
    for (o, b) in out.iter_mut().zip(v) {
        *o = b;
    }
    out
}

/// `/StmF`, `/StrF` or `/EFF` of a `/V` 4 or 5 dictionary: `/Identity` (the default), or the
/// name of an entry of `/CF` whose `/CFM` is `/None` or, for `/V 4`, `/V2` or `/AESV2` with a
/// `/Length` of 16 if present, for `/V 5`, `/AESV3` with a `/Length` of 32 (bytes, the
/// standard handler's unit, §7.6.5 Table 25), 256 (bits) or 16 if present.
fn filter(d: &Dict, key: &'static [u8], version: u8) -> Result<CryptFilter, CryptError> {
    let name = match get(d, key)? {
        None => return Ok(CryptFilter::Identity),
        Some(Object::Name(n)) => n.as_slice(),
        Some(v) => return Err(not_a(v, "/StmF, /StrF or /EFF is not a name")),
    };
    if name == b"Identity" {
        return Ok(CryptFilter::Identity);
    }
    if name.len() > MAX_NAME_BYTES {
        return Err(CryptError::Malformed(
            "crypt filter name longer than 127 bytes",
        ));
    }
    let cf = match get(d, b"CF")? {
        None => return Err(CryptError::Malformed("crypt filter not in /CF")),
        Some(Object::Dict(cf)) => bounded(cf).map(|()| cf)?,
        Some(v) => return Err(not_a(v, "/CF is not a dictionary")),
    };
    let entry = match get(cf, name)? {
        None => return Err(CryptError::Malformed("crypt filter not in /CF")),
        Some(Object::Dict(e)) => bounded(e).map(|()| e)?,
        Some(v) => return Err(not_a(v, "a /CF entry is not a dictionary")),
    };
    let filter = match get(entry, b"CFM")? {
        None => CryptFilter::Identity,
        Some(Object::Name(m)) => match (version, m.as_slice()) {
            (_, b"None") => CryptFilter::Identity,
            (4, b"V2") => CryptFilter::Rc4,
            (4, b"AESV2") => CryptFilter::AesV2,
            (5, b"AESV3") => CryptFilter::AesV3,
            (4, _) => {
                return Err(CryptError::Malformed(
                    "/CFM not /None, /V2 or /AESV2 for /V 4",
                ));
            }
            _ => return Err(CryptError::Malformed("/CFM not /None or /AESV3 for /V 5")),
        },
        Some(v) => return Err(not_a(v, "/CFM is not a name")),
    };
    // `/AESV3`'s 32-byte key is also written as 256 (bits); qpdf 12.4.2 and mutool 1.28.6 both
    // decrypt the same data with `/Length` 16, 32 and 256 (mutool warns at 16 and reads 256
    // bits), and only these three are read (specs/core/security-handler.md item 7; #889).
    let (lengths, wrong): (&[i64], _) = if version == 5 {
        (
            &[16, 32, 256],
            "crypt filter /Length other than 16, 32 or 256",
        )
    } else {
        (&[16], "crypt filter /Length other than 16 bytes")
    };
    if filter != CryptFilter::Identity {
        match get(entry, b"Length")? {
            None => {}
            Some(Object::Integer(n)) if lengths.contains(n) => {}
            Some(Object::Integer(_)) => return Err(CryptError::Unsupported(wrong)),
            Some(v) => return Err(not_a(v, "crypt filter /Length is not an integer")),
        }
    }
    Ok(filter)
}
