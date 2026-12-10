//! The standard handler's encryption dictionary, revisions 2 to 6 (ISO 32000-2 §7.6.2
//! Table 20, §7.6.4.2 Table 21, §7.6.5 Table 25; ADR 0022 points 6 and 11).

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
    /// The tolerance kinds reading the dictionary applied (specs/core/recovery.md).
    pub tolerances: Tolerances,
    /// `/O` and `/U`: 32 bytes for revisions 2 to 4, whose last 16 are zero here (and the
    /// bytes past a shorter revision 3 or 4 `/U`, `UserFieldShort`); the
    /// leading 48 bytes for revisions 5 and 6 (a 32-byte revision 5 or 6 `/O` is all zero
    /// here, and `owner_short` set).
    pub(crate) owner: [u8; 48],
    pub(crate) user: [u8; 48],
    /// A revision 5 or 6 `/O` of 32 bytes (`OwnerFieldShort`): no owner password is checked.
    pub(crate) owner_short: bool,
    /// `/OE`, `/UE` and `/Perms` of revisions 5 and 6.
    pub(crate) aes: Option<AesFields>,
}

/// The values only revisions 5 and 6 read (Table 21).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AesFields {
    pub(crate) owner_key: [u8; 32],
    pub(crate) user_key: [u8; 32],
    /// The leading 16 bytes of a `/Perms` of 16 to 33 bytes; `None` for a shorter one, which
    /// is not checked (`PermsLength`).
    pub(crate) perms: Option<[u8; 16]>,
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
    let (permissions, mut tolerances) = match int(encrypt, b"P")? {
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
    let (owner, user, owner_short) = if revision >= 5 {
        // ADR 0033 Decision point 5: `/U` of 48 bytes or more, `/O` of 32 or of 48 or more,
        // each up to the string limit, as both engines read them (the table's rows).
        let o = aes_string(encrypt, b"O", "/O missing", "/O is not a string")?;
        let u = aes_string(encrypt, b"U", "/U missing", "/U is not a string")?;
        let (owner, owner_short) = match o.len() {
            32 => ([0; 48], true),
            48..=MAX_AES_FIELD_BYTES => (leading(o), false),
            _ => return Err(CryptError::Malformed("/O not 32 bytes or 48 or more")),
        };
        let user = match u.len() {
            48..=MAX_AES_FIELD_BYTES => leading(u),
            _ => return Err(CryptError::Malformed("/U not 48 bytes or more")),
        };
        if o.len() > 48 || u.len() > 48 {
            tolerances = tolerances.with(Tolerance::PasswordFieldLong);
        }
        if owner_short {
            tolerances = tolerances.with(Tolerance::OwnerFieldShort);
        }
        (owner, user, owner_short)
    } else {
        let owner = field::<32>(encrypt, b"O", "/O missing", "/O not 32 bytes")?;
        // Revisions 3 and 4 compare the first 16 bytes of `/U` (Algorithm 6), and both engines
        // open a `/U` of 16 to 31 bytes with either password (the engine table, P14); revision
        // 2 compares all 32, and every other length is refused by both.
        let u = aes_string(encrypt, b"U", "/U missing", "/U not 32 bytes")?;
        match (revision, u.len()) {
            (_, 32) => {}
            (3 | 4, 16..32) => tolerances = tolerances.with(Tolerance::UserFieldShort),
            _ => return Err(CryptError::Malformed("/U not 32 bytes")),
        }
        (leading(&owner), leading(u), false)
    };
    let aes = if revision >= 5 {
        let owner_key = field(encrypt, b"OE", "/OE missing", "/OE not 32 bytes")?;
        let user_key = field(encrypt, b"UE", "/UE missing", "/UE not 32 bytes")?;
        // ADR 0033 Decision point 5: any length from 0 to 33 bytes, as both engines read it;
        // qpdf checks the leading 16 bytes and warns on a shorter one.
        let perms = aes_string(
            encrypt,
            b"Perms",
            "/Perms missing",
            "/Perms is not a string",
        )?;
        if perms.len() != 16 {
            tolerances = tolerances.with(Tolerance::PermsLength);
        }
        let perms = match perms.len() {
            0..16 => None,
            16..=MAX_PERMS_BYTES => Some(leading(perms)),
            _ => return Err(CryptError::Malformed("/Perms longer than 33 bytes")),
        };
        Some(AesFields {
            owner_key,
            user_key,
            perms,
        })
    } else {
        None
    };
    let (encrypt_metadata, strings, streams, embedded_files) = if version >= 4 {
        let em = match get(encrypt, b"EncryptMetadata") {
            None => true,
            Some(Object::Bool(b)) => *b,
            Some(v) => return Err(not_a(v, "/EncryptMetadata is not a boolean")),
        };
        let streams = filter(encrypt, b"StmF", version, &mut tolerances)?;
        let strings = filter(encrypt, b"StrF", version, &mut tolerances)?;
        let eff = match get(encrypt, b"EFF") {
            None => streams,
            Some(_) => filter(encrypt, b"EFF", version, &mut tolerances)?,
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
        owner_short,
        tolerances,
        aes,
    })
}

/// The most entries the encryption dictionary, its `/CF` and a `/CF` entry it uses may have
/// (12 keys are defined for the first, a few for the others). Checked before any lookup, so
/// the lookups are bounded work whatever the caller built.
pub const MAX_DICT_ENTRIES: usize = 64;

/// The longest revision 5 or 6 `/O` or `/U` read: the parser's default string limit
/// (`Limits::default().max_string_bytes_per_parse`, 32 MiB), the engine table's longest rows
/// (ADR 0033 Decision point 5). Longer is `Malformed`.
pub const MAX_AES_FIELD_BYTES: usize = 32 << 20;

/// The longest `/Perms` read: the engine table's longest row (ADR 0033 Decision point 5).
const MAX_PERMS_BYTES: usize = 33;

/// The `/AESV3` crypt filter `/Length` integers past -1 to 1024 that both engines read alike
/// (the engine table's rows; 2147483647 splits them).
const AESV3_LENGTH_EXTREMES: [i64; 6] = [
    i64::MIN,
    -2_147_483_648,
    2_147_483_648,
    4_294_967_295,
    4_294_967_296,
    i64::MAX,
];

/// The `/AESV3` crypt filter `/Length` reals both engines read alike: the engine table's agreed
/// real rows, compared bit for bit. mutool turns a real into an integer by a rule of its own (it
/// splits the engines on 40.9, 48.5 and 2147483648.0, not on 47.9 or 4294967296.0), so no
/// rule over reals is read: any other real is not in the table.
const AESV3_LENGTH_REALS: [f64; 10] = [
    -2.0,
    -1.5,
    0.0,
    0.5,
    16.0,
    32.0,
    32.5,
    47.9,
    256.0,
    4_294_967_296.0,
];

/// The `/V2` and `/AESV2` crypt filter `/Length` reals both engines read as 16 bytes: the
/// engine table's agreed real rows, compared bit for bit (16.5 and 128.5 split them).
const V4_LENGTH_REALS: [f64; 2] = [16.0, 128.0];

/// The longest crypt filter name looked up in `/CF` (the 127-byte name limit of ISO 32000-2
/// Annex C).
const MAX_NAME_BYTES: usize = 127;

/// Every lookup in the encryption dictionary, its `/CF` and a `/CF` entry; the tests count
/// them to check that the entry bound comes first. A repeated key is read as `Dict::get` reads
/// it, by jpdf-syntax's one rule (ADR 0033 Decision point 1, P22): this crate compares no
/// values and inspects no entries for repeats.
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

/// A string entry of exactly `N` bytes.
fn field<const N: usize>(
    d: &Dict,
    key: &'static [u8],
    missing: &'static str,
    wrong: &'static str,
) -> Result<[u8; N], CryptError> {
    match get(d, key) {
        None => Err(CryptError::Malformed(missing)),
        Some(Object::String(s)) => {
            <[u8; N]>::try_from(s.as_slice()).map_err(|_| CryptError::Malformed(wrong))
        }
        Some(v) => Err(not_a(v, wrong)),
    }
}

/// A string entry of any length, read by the caller.
fn aes_string<'a>(
    d: &'a Dict,
    key: &'static [u8],
    missing: &'static str,
    wrong: &'static str,
) -> Result<&'a [u8], CryptError> {
    match get(d, key) {
        None => Err(CryptError::Malformed(missing)),
        Some(Object::String(s)) => Ok(s.as_slice()),
        Some(v) => Err(not_a(v, wrong)),
    }
}

/// The leading `N` bytes of `s`, zero-filled if it is shorter (a 32-byte `/O` or `/U` of
/// revisions 2 to 4 in the 48-byte field; other callers check the length first).
fn leading<const N: usize>(s: &[u8]) -> [u8; N] {
    let mut out = [0u8; N];
    for (o, b) in out.iter_mut().zip(s) {
        *o = *b;
    }
    out
}

/// Whether both engines read an `/AESV3` crypt filter with this integer `/Length` as they read
/// one with 32 (ADR 0033 Decision point 5; the engine table): -1 to 40, the multiples of 8 from
/// 48 to 1024 (the others split them), and `AESV3_LENGTH_EXTREMES`. Any other integer is not
/// in the table.
fn aesv3_length_agreed(n: i64) -> bool {
    match n {
        -1..=40 => true,
        41..=1024 => n % 8 == 0,
        _ => AESV3_LENGTH_EXTREMES.contains(&n),
    }
}

/// `/StmF`, `/StrF` or `/EFF` of a `/V` 4 or 5 dictionary: `/Identity` (the default), or the
/// name of an entry of `/CF` whose `/CFM` is `/None` or, for `/V 4`, `/V2` or `/AESV2` with a
/// `/Length` of 16 if present, for `/V 5`, `/AESV3` with a `/Length` of 32 (bytes, the
/// standard handler's unit, §7.6.5 Table 25) or 256 (bits, the same table) if present, or
/// one the engine table of its version marks agreed (for `/V 4`, the integer 128, a real of
/// `V4_LENGTH_REALS`; for `/V 5`, an integer `aesv3_length_agreed` accepts, a real of
/// `AESV3_LENGTH_REALS`; for both, a direct value of another type but a reference), which adds
/// `CryptFilterLength` to `tolerances`.
fn filter(
    d: &Dict,
    key: &'static [u8],
    version: u8,
    tolerances: &mut Tolerances,
) -> Result<CryptFilter, CryptError> {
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
    // `/AESV3`: the two values ISO 32000-2 Table 25 gives, 32, since "the standard security
    // handler expresses the Length entry in bytes (e.g., 32 means a length of 256 bits)", and
    // 256, since "when CFM is AESV3, the Length key shall have a value of 256", and the values
    // the engine table marks agreed (ADR 0033 Decision point 5, specs/core/security-handler.md
    // item 7): the file key is 32 bytes whatever `/Length` says, and both engines decrypt the
    // table's stream alike at each of them. A reference stays `Unsupported` (the caller
    // resolves them), and an integer or real the table doesn't hold or splits on is
    // `Unsupported`. A name, string, array, dictionary or boolean is read whatever it holds:
    // the table's rows of each type open in both engines, those holding 41 or 255 (`/41`,
    // `(41)`, `[41]`, `<< /Length 41 >>`) included, though 41 and 255 split them as integers.
    let tolerated = match (filter, get(entry, b"Length")) {
        (CryptFilter::Identity, _) | (_, None) => false,
        (CryptFilter::AesV3, Some(Object::Integer(32 | 256))) => false,
        (CryptFilter::AesV3, Some(Object::Integer(n))) if aesv3_length_agreed(*n) => true,
        (CryptFilter::AesV3, Some(Object::Integer(_))) => {
            return Err(CryptError::Unsupported(
                "crypt filter /Length not in the engine table",
            ));
        }
        (CryptFilter::AesV3, Some(Object::Ref(_))) => {
            return Err(CryptError::Unsupported(
                "indirect value in the encryption dictionary",
            ));
        }
        (CryptFilter::AesV3, Some(Object::Real(r))) => {
            if !AESV3_LENGTH_REALS
                .iter()
                .any(|a| a.to_bits() == r.to_bits())
            {
                return Err(CryptError::Unsupported(
                    "crypt filter /Length not in the engine table",
                ));
            }
            true
        }
        (CryptFilter::AesV3, Some(_)) => true,
        // `/V2` and `/AESV2` (`r234_table`, specs/core/security-handler.md item 7): qpdf
        // ignores `/Length` and mutool reads it as bytes below 40 and as bits from 40, so they
        // agree on 16 and 128 (the 16-byte key), the reals 16.0 and 128.0, and every value of
        // another type (a stream too: a resolved reference to one), which both open to the
        // 16-byte key; they split on every other number
        // (mutool refuses 5 to 15 and 40 to 120 as a wrong password, the rest as an invalid
        // key length).
        (_, Some(Object::Integer(16))) => false,
        (_, Some(Object::Integer(128))) => true,
        (_, Some(Object::Real(r)))
            if V4_LENGTH_REALS.iter().any(|a| a.to_bits() == r.to_bits()) =>
        {
            true
        }
        (_, Some(Object::Integer(_) | Object::Real(_))) => {
            return Err(CryptError::Unsupported(
                "crypt filter /Length not in the engine table",
            ));
        }
        (_, Some(Object::Ref(_))) => {
            return Err(CryptError::Unsupported(
                "indirect value in the encryption dictionary",
            ));
        }
        (_, Some(_)) => true,
    };
    if tolerated {
        *tolerances = tolerances.with(Tolerance::CryptFilterLength);
    }
    Ok(filter)
}
