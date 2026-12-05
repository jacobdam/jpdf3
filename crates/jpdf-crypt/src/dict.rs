//! The standard handler's encryption dictionary, revisions 2 to 4 (ISO 32000-2 §7.6.2
//! Table 20, §7.6.4.2 Table 21, §7.6.5 Table 25; ADR 0022 point 6).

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
}

/// Reads and validates `encrypt`. Every value it reads must be direct: the caller resolves
/// references first (ADR 0022 point 5, task 1), so one left here is `Unsupported`.
pub(crate) fn parse(encrypt: &Dict) -> Result<Scheme, CryptError> {
    match encrypt.get(b"Filter") {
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
    let permissions = match int(encrypt, b"P")? {
        None => return Err(CryptError::Malformed("/P missing")),
        Some(p) => u32::try_from(p)
            .ok()
            .or_else(|| {
                i32::try_from(p)
                    .ok()
                    .map(|p| u32::from_ne_bytes(p.to_ne_bytes()))
            })
            .ok_or(CryptError::Malformed("/P outside 32 bits"))?,
    };
    let owner = field32(encrypt, b"O", "/O missing", "/O not 32 bytes")?;
    let user = field32(encrypt, b"U", "/U missing", "/U not 32 bytes")?;
    let (encrypt_metadata, strings, streams, embedded_files) = if version == 4 {
        let em = match encrypt.get(b"EncryptMetadata") {
            None => true,
            Some(Object::Bool(b)) => *b,
            Some(v) => return Err(not_a(v, "/EncryptMetadata is not a boolean")),
        };
        let streams = filter(encrypt, b"StmF")?;
        let strings = filter(encrypt, b"StrF")?;
        let eff = match encrypt.get(b"EFF") {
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
    })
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
    match d.get(key) {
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
    match d.get(key) {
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
    let name = match d.get(key) {
        None => return Ok(CryptFilter::Identity),
        Some(Object::Name(n)) => n.as_slice(),
        Some(v) => return Err(not_a(v, "/StmF, /StrF or /EFF is not a name")),
    };
    if name == b"Identity" {
        return Ok(CryptFilter::Identity);
    }
    let cf = match d.get(b"CF") {
        None => return Err(CryptError::Malformed("crypt filter not in /CF")),
        Some(Object::Dict(cf)) => cf,
        Some(v) => return Err(not_a(v, "/CF is not a dictionary")),
    };
    let entry = match cf.get(name) {
        None => return Err(CryptError::Malformed("crypt filter not in /CF")),
        Some(Object::Dict(e)) => e,
        Some(v) => return Err(not_a(v, "a /CF entry is not a dictionary")),
    };
    let filter = match entry.get(b"CFM") {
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
        match entry.get(b"Length") {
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
