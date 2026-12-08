//! The bounded zip reader `build` will use for archive sources from #940
//! (specs/tooling/corpus.md item 9, ADR 0023 item 5).
//!
//! Pure over byte slices: the caller makes the ranged reads (an archive's tail, its central
//! directory, each member's local file header) and passes the bytes in. Every structure is
//! hostile input: no zip crate, checked arithmetic, `get` for every read, and an error for
//! anything this reader doesn't understand. It reads only the records ADR 0023 needs (the
//! end-of-central-directory record, central-directory entries, local file headers) and
//! never touches member data: `fetch` reads that by the row's range.

use crate::manifest::{Member, Method, check_member_name};

/// End-of-central-directory record signature (`PK\x05\x06`; APPNOTE 4.3.16).
const EOCD_SIG: u32 = 0x0605_4b50;
/// Its fixed length, before the comment.
const EOCD_LEN: usize = 22;
/// Zip64 end-of-central-directory locator signature (`PK\x06\x07`) and length (APPNOTE 4.3.15).
const ZIP64_LOCATOR_SIG: u32 = 0x0706_4b50;
const ZIP64_LOCATOR_LEN: usize = 20;
/// Central-directory entry signature (`PK\x01\x02`) and fixed length (APPNOTE 4.3.12).
const CD_SIG: u32 = 0x0201_4b50;
const CD_ENTRY_LEN: usize = 46;
/// Local file header signature (`PK\x03\x04`) and fixed length (APPNOTE 4.3.7).
const LOCAL_SIG: u32 = 0x0403_4b50;
const LOCAL_LEN: u64 = 30;

/// Bytes of an archive's tail that hold its end-of-central-directory record whatever its
/// comment length, and the 20 bytes before it where a zip64 locator would sit: 22 plus the
/// longest comment (65 535) plus 20 (ADR 0023 item 5's 65 557 plus the locator).
pub const TAIL_LEN: u64 = 65_577;
/// Largest central directory read (ADR 0023 item 5).
pub const MAX_CD_BYTES: u64 = 2 << 20;

/// General-purpose flags that mean the member is encrypted: bit 0 (encrypted), bit 6
/// (strong encryption), bit 13 (central directory encryption masks local values).
const FLAGS_ENCRYPTED: u16 = 1 | 1 << 6 | 1 << 13;
/// General-purpose flag bit 3: sizes and CRC-32 follow the data in a data descriptor.
const FLAG_DATA_DESCRIPTOR: u16 = 1 << 3;
/// General-purpose flags a usable member may carry: bits 1 and 2 (deflate's compression
/// option) and bit 11 (UTF-8 names). Any other bit (4, 5 patched data, 7 to 10, 12, 14, 15)
/// is a skip, never guessed at (APPNOTE 4.4.4).
const FLAGS_ALLOWED: u16 = 1 << 1 | 1 << 2 | 1 << 11;

/// Where an archive's central directory lies (from its end-of-central-directory record).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Eocd {
    /// Number of central-directory entries.
    pub entries: u16,
    /// Absolute offset of the central directory.
    pub cd_offset: u64,
    /// Its length in bytes (≤ [`MAX_CD_BYTES`]); it ends exactly at the record.
    pub cd_size: u64,
}

/// One usable member from the central directory: a file stored or deflated, not encrypted,
/// with no data descriptor and a name the manifest row form accepts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CdEntry {
    pub name: String,
    pub method: Method,
    pub flags: u16,
    pub crc32: u32,
    /// Compressed length.
    pub csize: u64,
    /// Decompressed length.
    pub size: u64,
    /// Absolute offset of the member's local file header.
    pub header_offset: u64,
}

/// Central-directory entries left out, by reason (the source's header line counts them,
/// ADR 0023 item 5). Each entry counts once, under the first reason in this order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Skips {
    /// A name ending in `/`.
    pub directory: usize,
    /// General-purpose bit 0, 6 or 13 set.
    pub encrypted: usize,
    /// General-purpose bit 3 set.
    pub data_descriptor: usize,
    /// Any other general-purpose bit outside `FLAGS_ALLOWED` (bit 5, patched data, say).
    pub flags: usize,
    /// A compression method other than 0 or 8.
    pub method: usize,
    /// A name the manifest row form refuses (specs/tooling/corpus.md item 2).
    pub name: usize,
    /// An empty file (decompressed size 0): a row needs `size ≥ 1`.
    pub empty: usize,
}

/// A parsed central directory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Directory {
    /// Usable members, in central-directory order.
    pub members: Vec<CdEntry>,
    pub skipped: Skips,
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    let end = at.checked_add(2)?;
    let s = b.get(at..end)?;
    Some(u16::from_le_bytes(s.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let end = at.checked_add(4)?;
    let s = b.get(at..end)?;
    Some(u32::from_le_bytes(s.try_into().ok()?))
}

/// Widens a `usize` (a slice length or index) to `u64`; never fails on the platforms this
/// tool builds for (64-bit macOS and Linux).
fn wide(n: usize) -> Result<u64, String> {
    u64::try_from(n).map_err(|_| "length does not fit u64".to_string())
}

/// Finds the end-of-central-directory record in `tail`, the last `min(archive_len,
/// TAIL_LEN)` bytes of an archive of `archive_len` bytes (any other length is an error, so a
/// short read can't hide a candidate).
///
/// A candidate is a signature whose record, with the comment length it states, ends exactly
/// at the archive's end. Exactly one candidate must exist: none is an error, and more than
/// one (a fake record inside a real one's comment) is an error, never a guess. Then: no zip64
/// locator right before it,
/// disk numbers 0, the entry counts agree, no zip64 sentinel value, the central directory at
/// most [`MAX_CD_BYTES`] and ending exactly at the record's offset (checked arithmetic).
pub fn find_eocd(tail: &[u8], archive_len: u64) -> Result<Eocd, String> {
    let want = archive_len.min(TAIL_LEN);
    let len = wide(tail.len())?;
    if len != want {
        return Err(format!(
            "tail is {len} bytes, expected {want} of a {archive_len}-byte archive"
        ));
    }
    let mut found = None;
    for at in 0..tail.len() {
        if u32_at(tail, at) != Some(EOCD_SIG) {
            continue;
        }
        let Some(comment) = u16_at(tail, at.saturating_add(20)) else {
            continue; // too close to the end for a record
        };
        let end = at
            .checked_add(EOCD_LEN)
            .and_then(|e| e.checked_add(usize::from(comment)));
        if end != Some(tail.len()) {
            continue;
        }
        if found.is_some() {
            return Err("more than one end-of-central-directory candidate".to_string());
        }
        found = Some(at);
    }
    let at = found.ok_or("no end-of-central-directory record")?;
    // The record's absolute offset: the tail starts at archive_len - len.
    let start = archive_len
        .checked_sub(len)
        .ok_or("tail longer than the archive")?;
    let record = start
        .checked_add(wide(at)?)
        .ok_or("record offset overflows")?;
    // A zip64 locator sits right before the record. The tail always holds those 20 bytes
    // when the archive does: a full tail puts the record at least 20 bytes in, and a shorter
    // one is the whole archive.
    if let Some(loc) = at.checked_sub(ZIP64_LOCATOR_LEN)
        && u32_at(tail, loc) == Some(ZIP64_LOCATOR_SIG)
    {
        return Err("zip64 archive (locator before the record)".to_string());
    }
    let field = |off: usize| u16_at(tail, at.saturating_add(off)).ok_or("short record");
    let field32 = |off: usize| u32_at(tail, at.saturating_add(off)).ok_or("short record");
    let (disk, cd_disk) = (field(4)?, field(6)?);
    let (here, total) = (field(8)?, field(10)?);
    let (cd_size, cd_offset) = (field32(12)?, field32(16)?);
    if disk != 0 || cd_disk != 0 {
        return Err(format!(
            "multi-disk archive (disk {disk}, directory on {cd_disk})"
        ));
    }
    if here != total {
        return Err(format!(
            "entry counts differ ({here} on this disk, {total})"
        ));
    }
    if total == u16::MAX || cd_size == u32::MAX || cd_offset == u32::MAX {
        return Err("zip64 sentinel in the end-of-central-directory record".to_string());
    }
    let (cd_size, cd_offset) = (u64::from(cd_size), u64::from(cd_offset));
    if cd_size > MAX_CD_BYTES {
        return Err(format!(
            "central directory is {cd_size} bytes, over {MAX_CD_BYTES}"
        ));
    }
    if cd_offset.checked_add(cd_size) != Some(record) {
        return Err(format!(
            "central directory {cd_offset}+{cd_size} does not end at the record ({record})"
        ));
    }
    Ok(Eocd {
        entries: total,
        cd_offset,
        cd_size,
    })
}

/// The central directory's bytes if `tail` (as passed to [`find_eocd`]) holds them, else
/// `None` and the caller reads it by range (specs/tooling/corpus.md item 10).
pub fn cd_in_tail<'a>(tail: &'a [u8], archive_len: u64, eocd: &Eocd) -> Option<&'a [u8]> {
    let start = archive_len.checked_sub(wide(tail.len()).ok()?)?;
    let from = usize::try_from(eocd.cd_offset.checked_sub(start)?).ok()?;
    let to = from.checked_add(usize::try_from(eocd.cd_size).ok()?)?;
    tail.get(from..to)
}

/// Parses a central directory of exactly `eocd.cd_size` bytes holding exactly
/// `eocd.entries` entries (no bytes left over). Every entry, skipped or not, must lie before
/// the central directory: its local header, name and compressed bytes end at or before
/// `eocd.cd_offset` (the extra field's length is known only from the local header, which
/// [`member`] checks). Zip64 sentinels and a non-zero start disk are errors, as is a usable
/// (not skipped) stored entry whose two sizes differ.
pub fn parse_central_directory(cd: &[u8], eocd: &Eocd) -> Result<Directory, String> {
    // `find_eocd` checked this already; a caller-made `Eocd` is checked again here.
    if eocd.cd_size > MAX_CD_BYTES {
        return Err(format!(
            "central directory is {} bytes, over {MAX_CD_BYTES}",
            eocd.cd_size
        ));
    }
    if wide(cd.len())? != eocd.cd_size {
        return Err(format!(
            "central directory is {} bytes, expected {}",
            cd.len(),
            eocd.cd_size
        ));
    }
    let mut dir = Directory::default();
    let mut at = 0usize;
    for n in 0..eocd.entries {
        let bad = |what: &str| format!("central directory entry {n}: {what}");
        let short = || bad("truncated");
        if u32_at(cd, at) != Some(CD_SIG) {
            return Err(bad("bad signature"));
        }
        let f16 = |off: usize| u16_at(cd, at.saturating_add(off)).ok_or_else(short);
        let f32 = |off: usize| u32_at(cd, at.saturating_add(off)).ok_or_else(short);
        let (flags, method) = (f16(8)?, f16(10)?);
        let (crc32, csize, size) = (f32(16)?, f32(20)?, f32(24)?);
        let (name_len, extra_len, comment_len) = (f16(28)?, f16(30)?, f16(32)?);
        let (disk, header_offset) = (f16(34)?, f32(42)?);
        let name_at = at.checked_add(CD_ENTRY_LEN).ok_or_else(short)?;
        let name_end = name_at
            .checked_add(usize::from(name_len))
            .ok_or_else(short)?;
        let raw_name = cd.get(name_at..name_end).ok_or_else(short)?;
        let next = name_end
            .checked_add(usize::from(extra_len))
            .and_then(|e| e.checked_add(usize::from(comment_len)))
            .ok_or_else(short)?;
        if next > cd.len() {
            return Err(short());
        }
        if csize == u32::MAX || size == u32::MAX || header_offset == u32::MAX {
            return Err(bad("zip64 sentinel"));
        }
        if disk != 0 {
            return Err(bad("starts on another disk"));
        }
        let (csize, size) = (u64::from(csize), u64::from(size));
        let end = u64::from(header_offset)
            .checked_add(LOCAL_LEN)
            .and_then(|e| e.checked_add(u64::from(name_len)))
            .and_then(|e| e.checked_add(csize));
        if end.is_none_or(|e| e > eocd.cd_offset) {
            return Err(bad("member runs past the central directory"));
        }
        at = next;
        let name = std::str::from_utf8(raw_name).ok();
        let skips = &mut dir.skipped;
        // The directory test reads the raw bytes, so a legacy-encoded name ending in `/` is a
        // directory too.
        let counter = if raw_name.ends_with(b"/") {
            Some(&mut skips.directory)
        } else if flags & FLAGS_ENCRYPTED != 0 {
            Some(&mut skips.encrypted)
        } else if flags & FLAG_DATA_DESCRIPTOR != 0 {
            Some(&mut skips.data_descriptor)
        } else if flags & !FLAGS_ALLOWED != 0 {
            Some(&mut skips.flags)
        } else if method != 0 && method != 8 {
            Some(&mut skips.method)
        } else if name.is_none_or(|s| check_member_name(s).is_err()) {
            Some(&mut skips.name)
        } else if size == 0 {
            Some(&mut skips.empty)
        } else {
            None
        };
        if let Some(c) = counter {
            *c = c.saturating_add(1);
            continue;
        }
        let (Some(name), Some(method)) = (name, method_of(method)) else {
            return Err(bad("unreachable skip"));
        };
        // Only a usable entry is checked: an encrypted stored one has `csize = size + 12`.
        if method == Method::Stored && csize != size {
            return Err(bad("stored member with two sizes"));
        }
        dir.members.push(CdEntry {
            name: name.to_string(),
            method,
            flags,
            crc32,
            csize,
            size,
            header_offset: u64::from(header_offset),
        });
    }
    if at != cd.len() {
        return Err(format!(
            "{} bytes after the last central directory entry",
            cd.len().saturating_sub(at)
        ));
    }
    Ok(dir)
}

fn method_of(m: u16) -> Option<Method> {
    match m {
        0 => Some(Method::Stored),
        8 => Some(Method::Deflate),
        _ => None,
    }
}

/// How many bytes to read at `entry.header_offset` for [`member`]: the local header's fixed
/// 30 bytes and the name. [`member`] reads the extra field's length, never its bytes, and
/// [`parse_central_directory`] checked that these bytes lie before the central directory.
pub fn local_header_len(entry: &CdEntry) -> u64 {
    LOCAL_LEN.saturating_add(wide(entry.name.len()).unwrap_or(u64::MAX))
}

/// Checks a member's local file header (`header`: the bytes read at `entry.header_offset`,
/// at least the header's own length) against its central-directory entry and returns where
/// its compressed bytes lie. The signature, flags, method, CRC-32, both sizes and the name
/// must match the central directory, and the compressed bytes must end at or before the
/// central directory. An empty compressed stream (`csize` 0) can't be a row and is an error.
pub fn member(header: &[u8], entry: &CdEntry, eocd: &Eocd) -> Result<Member, String> {
    let bad = |what: &str| format!("{}: local header: {what}", entry.name);
    let short = || bad("truncated");
    if u32_at(header, 0) != Some(LOCAL_SIG) {
        return Err(bad("bad signature"));
    }
    let f16 = |off: usize| u16_at(header, off).ok_or_else(short);
    let f32 = |off: usize| u32_at(header, off).ok_or_else(short);
    let method = method_of(f16(8)?);
    if f16(6)? != entry.flags || method != Some(entry.method) {
        return Err(bad("flags or method differ from the central directory"));
    }
    if f32(14)? != entry.crc32
        || u64::from(f32(18)?) != entry.csize
        || u64::from(f32(22)?) != entry.size
    {
        return Err(bad("CRC-32 or sizes differ from the central directory"));
    }
    let (name_len, extra_len) = (f16(26)?, f16(28)?);
    let name_end = 30usize
        .checked_add(usize::from(name_len))
        .ok_or_else(short)?;
    if header.get(30..name_end) != Some(entry.name.as_bytes()) {
        return Err(bad("name differs from the central directory"));
    }
    let data = entry
        .header_offset
        .checked_add(LOCAL_LEN)
        .and_then(|d| d.checked_add(u64::from(name_len)))
        .and_then(|d| d.checked_add(u64::from(extra_len)))
        .ok_or_else(|| bad("offset overflows"))?;
    if data
        .checked_add(entry.csize)
        .is_none_or(|e| e > eocd.cd_offset)
    {
        return Err(bad("member runs past the central directory"));
    }
    if entry.csize == 0 {
        return Err(bad("empty compressed stream"));
    }
    Ok(Member {
        name: entry.name.clone(),
        data,
        csize: entry.csize,
        method: entry.method,
    })
}

#[cfg(test)]
#[path = "zip_tests.rs"]
mod tests;
