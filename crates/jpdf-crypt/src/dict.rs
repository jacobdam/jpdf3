//! The standard handler's encryption dictionary, revisions 2 to 4 (ISO 32000-2 §7.6.2
//! Table 20, §7.6.4.2 Table 21, §7.6.5 Table 25; ADR 0022 point 6).

use jpdf_syntax::{Dict, Object, Tolerance, Tolerances};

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
}

/// What the encryption dictionary says, once validated. Public file data only: no key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scheme {
    /// `/V`: 1, 2 or 4.
    pub version: u8,
    /// `/R`: 2, 3 or 4.
    pub revision: u8,
    /// The file key's length in bytes: 5 to 16.
    pub key_len: usize,
    /// `/P` as 32 bits (Table 22).
    pub permissions: u32,
    /// `/EncryptMetadata`; read for revision 4 only, `true` otherwise.
    pub encrypt_metadata: bool,
    /// The filter for strings (`/StrF` for `/V 4`).
    pub strings: CryptFilter,
    /// The filter for streams (`/StmF` for `/V 4`).
    pub streams: CryptFilter,
    /// The filter for embedded file streams (`/EFF` for `/V 4`, else as `streams`).
    pub embedded_files: CryptFilter,
    pub(crate) owner: [u8; 32],
    pub(crate) user: [u8; 32],
    /// The tolerance kinds reading the dictionary applied (specs/core/recovery.md).
    pub tolerances: Tolerances,
}

/// Reads and validates `encrypt`. Every value it reads must be direct: the caller resolves
/// references first (ADR 0022 point 5, task 1), so one left here is `Unsupported`.
pub(crate) fn parse(encrypt: &Dict) -> Result<Scheme, CryptError> {
    bounded(encrypt)?;
    match get(encrypt, b"Filter") {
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
        (5, 5 | 6) => {
            return Err(CryptError::Unsupported(
                "security handler revisions 5 and 6",
            ));
        }
        (1, 2 | 3) | (2, 3) | (4, 4) => (version, revision),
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
        _ => 5,
    };
    // Any integer, read by its low 32 bits (two's complement): -4, 4294967292 and 8589934588
    // are the same flags, as qpdf 12.4.2 and mutool 1.28.6 both read them (P14; the probe is
    // in specs/core/security-handler.md item 7).
    let (permissions, tolerances) = match int(encrypt, b"P")? {
        None => return Err(CryptError::Malformed("/P missing")),
        Some(p) => (
            u32::try_from(p & 0xFFFF_FFFF).map_err(|_| CryptError::Malformed("/P"))?,
            if i32::try_from(p).is_ok() {
                Tolerances::NONE
            } else {
                Tolerances::NONE.with(Tolerance::PermissionsOutOfRange)
            },
        ),
    };
    let owner = field32(encrypt, b"O", "/O missing", "/O not 32 bytes")?;
    let user = field32(encrypt, b"U", "/U missing", "/U not 32 bytes")?;
    let (encrypt_metadata, strings, streams, embedded_files) = if version == 4 {
        let em = match get(encrypt, b"EncryptMetadata") {
            None => true,
            Some(Object::Bool(b)) => *b,
            Some(v) => return Err(not_a(v, "/EncryptMetadata is not a boolean")),
        };
        let streams = filter(encrypt, b"StmF")?;
        let strings = filter(encrypt, b"StrF")?;
        let eff = match get(encrypt, b"EFF") {
            None => streams,
            Some(_) => filter(encrypt, b"EFF")?,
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
        tolerances,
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
fn get<'a>(d: &'a Dict, key: &[u8]) -> Option<&'a Object> {
    #[cfg(test)]
    LOOKUPS.with(|n| n.set(n.get().saturating_add(1)));
    d.get(key)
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
    match get(d, key) {
        None => Ok(None),
        Some(Object::Integer(i)) => Ok(Some(*i)),
        Some(v) => Err(not_a(v, "an integer entry is not an integer")),
    }
}

fn field32(
    d: &Dict,
    key: &'static [u8],
    missing: &'static str,
    wrong: &'static str,
) -> Result<[u8; 32], CryptError> {
    match get(d, key) {
        None => Err(CryptError::Malformed(missing)),
        Some(Object::String(s)) => {
            <[u8; 32]>::try_from(s.as_slice()).map_err(|_| CryptError::Malformed(wrong))
        }
        Some(v) => Err(not_a(v, wrong)),
    }
}

/// `/StmF`, `/StrF` or `/EFF` of a `/V 4` dictionary: `/Identity` (the default), or the name
/// of an entry of `/CF` whose `/CFM` is `/None`, `/V2` or `/AESV2` and whose `/Length`, if
/// present, is 16 (bytes, the standard handler's unit, §7.6.5 Table 25).
fn filter(d: &Dict, key: &'static [u8]) -> Result<CryptFilter, CryptError> {
    let name = match get(d, key) {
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
    let cf = match get(d, b"CF") {
        None => return Err(CryptError::Malformed("crypt filter not in /CF")),
        Some(Object::Dict(cf)) => bounded(cf).map(|()| cf)?,
        Some(v) => return Err(not_a(v, "/CF is not a dictionary")),
    };
    let entry = match get(cf, name) {
        None => return Err(CryptError::Malformed("crypt filter not in /CF")),
        Some(Object::Dict(e)) => bounded(e).map(|()| e)?,
        Some(v) => return Err(not_a(v, "a /CF entry is not a dictionary")),
    };
    let filter = match get(entry, b"CFM") {
        None => CryptFilter::Identity,
        Some(Object::Name(m)) => match m.as_slice() {
            b"None" => CryptFilter::Identity,
            b"V2" => CryptFilter::Rc4,
            b"AESV2" => CryptFilter::AesV2,
            _ => {
                return Err(CryptError::Malformed(
                    "/CFM not /None, /V2 or /AESV2 for /V 4",
                ));
            }
        },
        Some(v) => return Err(not_a(v, "/CFM is not a name")),
    };
    if filter != CryptFilter::Identity {
        match get(entry, b"Length") {
            None | Some(Object::Integer(16)) => {}
            Some(Object::Integer(_)) => {
                return Err(CryptError::Unsupported(
                    "crypt filter /Length other than 16 bytes",
                ));
            }
            Some(v) => return Err(not_a(v, "crypt filter /Length is not an integer")),
        }
    }
    Ok(filter)
}
