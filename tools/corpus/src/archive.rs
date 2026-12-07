//! `build`'s archive sources: the GovDocs1 and SafeDocs sample of the regress tier
//! (specs/tooling/corpus.md item 10, ADR 0023 items 5 and 6).
//!
//! Per sampled archive: its length (a `HEAD` request) and the tail, then the central
//! directory, read by range and parsed by [`crate::zip`]; the length and the git blob id of
//! the central-directory bytes must match the committed pins. Per sampled member: its local
//! header, then its compressed bytes, decoded as `fetch` decodes them and hashed. Nothing is
//! cached: a build reads every sampled member once.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use jpdf_backends::MinizFlate;

use crate::Error;
use crate::build::{Group, Row};
use crate::fetch::{self, Options};
use crate::manifest::{Entry, MAX_MEMBER_BYTES, MAX_MEMBER_CSIZE, MAX_ROWS, Member, Method};
use crate::sha1::git_blob_id;
use crate::sources::ArchiveSource;
use crate::zip::{self, CdEntry, Eocd, Skips, TAIL_LEN};

/// The committed pins file, relative to the repository root.
pub const PINS_REL: &str = "tools/corpus/manifests/archive-pins.tsv";
/// Largest pins file read (200 rows of about 150 bytes need 30 KB).
pub const MAX_PINS_BYTES: u64 = 1 << 20;

/// How `build` reads an archive host: by `HEAD` and by range. [`Curl`] is the real one; tests
/// serve built archives from memory.
pub trait Ranges: Sync {
    /// The archive's length in bytes.
    fn length(&self, url: &str) -> Result<u64, String>;
    /// Exactly `len` (≥ 1) bytes at `start`.
    fn read(&self, url: &str, start: u64, len: u64) -> Result<Vec<u8>, String>;
}

/// [`Ranges`] through the hardened curl of `fetch` (specs/tooling/corpus.md item 6).
#[derive(Debug)]
pub struct Curl(pub Options);

impl Ranges for Curl {
    fn length(&self, url: &str) -> Result<u64, String> {
        fetch::content_length(&self.0, url)
    }

    fn read(&self, url: &str, start: u64, len: u64) -> Result<Vec<u8>, String> {
        fetch::read_range(&self.0, url, start, len)
    }
}

/// One archive's pin: its length and the git blob id of its bytes from the central
/// directory's start to its end (the directory, the end record and its comment).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    pub url: String,
    pub length: u64,
    pub end_blob: String,
}

/// Parses the pins file: `#` comments, then `url<TAB>length<TAB>end_blob` rows, each URL once.
pub fn parse_pins(text: &str) -> Result<Vec<Pin>, String> {
    let mut seen = HashSet::new();
    let mut pins = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.starts_with('#') {
            continue;
        }
        let bad = |m: &str| format!("{PINS_REL}:{}: {m}", i.saturating_add(1));
        let [url, length, end_blob] = line.split('\t').collect::<Vec<_>>()[..] else {
            return Err(bad("expected url<TAB>length<TAB>end_blob"));
        };
        let length = crate::manifest::parse_decimal(length).ok_or_else(|| bad("bad length"))?;
        if end_blob.len() != 40
            || !end_blob
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            return Err(bad("bad blob id"));
        }
        if !seen.insert(url) {
            return Err(bad("URL pinned twice"));
        }
        pins.push(Pin {
            url: url.to_string(),
            length,
            end_blob: end_blob.to_string(),
        });
    }
    Ok(pins)
}

/// Reads and parses the pins file at `path` (at most [`MAX_PINS_BYTES`]).
pub fn load_pins(path: &std::path::Path) -> Result<Vec<Pin>, Error> {
    let bytes = crate::manifest::read_regular(path, MAX_PINS_BYTES)?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_PINS_BYTES {
        return Err(Error::Build(format!(
            "{PINS_REL}: larger than {MAX_PINS_BYTES} bytes"
        )));
    }
    let text =
        String::from_utf8(bytes).map_err(|_| Error::Build(format!("{PINS_REL}: not UTF-8")))?;
    parse_pins(&text).map_err(Error::Build)
}

/// The directory `build` writes its outputs to, relative to the repository root.
pub const MANIFESTS_REL: &str = "tools/corpus/manifests";

/// The real path of `<root>/<rel>`, refused unless it is that path under the real root (no
/// symlink at it or at any directory below `root`), so a build can't be pointed at another
/// file or directory of the repository through a committed link. A swap made on the disk
/// after this check is not caught (specs/tooling/corpus.md item 10).
pub fn repo_path(root: &std::path::Path, rel: &str) -> Result<std::path::PathBuf, Error> {
    let path = root.join(rel);
    let io = |source| Error::Io {
        path: path.display().to_string(),
        source,
    };
    let real = path.canonicalize().map_err(io)?;
    if real != root.canonicalize().map_err(io)?.join(rel) {
        return Err(Error::Build(format!(
            "{rel}: not at its own path (a symlink on the way)"
        )));
    }
    Ok(real)
}

/// Reads the pins file at `<root>/`[`PINS_REL`] through [`repo_path`].
pub fn load_repo_pins(root: &std::path::Path) -> Result<Vec<Pin>, Error> {
    load_pins(&repo_path(root, PINS_REL)?)
}

/// Renders the pins file (the order given: the sources', then the archives').
pub fn write_pins(pins: &[Pin]) -> String {
    let mut out = String::from(
        "# Archive pins of the regress tier. Written by `jpdf-corpus build regress --repin`; do not edit.\n\
         # Spec: specs/tooling/corpus.md item 10. A build whose archive length, or bytes from the\n\
         # central directory to the end, differ from the pin fails.\n\
         # columns: url<TAB>length<TAB>git blob id of the bytes from the central directory to the end\n",
    );
    for p in pins {
        out.push_str(&format!("{}\t{}\t{}\n", p.url, p.length, p.end_blob));
    }
    out
}

/// Members left out of one source's sample, for its header line.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Usable members that are not a `.pdf` named the set's way.
    pub other: usize,
    /// Sampled members over the size bounds (`size` > 16 MiB or `csize` > 16 MiB + 64 KiB).
    pub too_large: usize,
    /// Members sampled within the bounds (before the dedupe).
    pub sampled: usize,
    /// The zip reader's skips, summed over the archives.
    pub skipped: Skips,
}

impl Counts {
    fn add_skips(&mut self, s: &Skips) {
        let k = &mut self.skipped;
        k.directory = k.directory.saturating_add(s.directory);
        k.encrypted = k.encrypted.saturating_add(s.encrypted);
        k.data_descriptor = k.data_descriptor.saturating_add(s.data_descriptor);
        k.flags = k.flags.saturating_add(s.flags);
        k.method = k.method.saturating_add(s.method);
        k.name = k.name.saturating_add(s.name);
        k.empty = k.empty.saturating_add(s.empty);
    }

    /// The header line's text after `files=N`.
    pub fn header_tail(&self, src: &ArchiveSource) -> String {
        let s = &self.skipped;
        format!(
            " archives={} every={} of={} modulus={} sampled={} too_large={} other={} \
             skipped: directory={} encrypted={} data_descriptor={} flags={} method={} name={} \
             empty={} license: {}",
            src.sampled().count(),
            src.every,
            src.archives,
            src.modulus,
            self.sampled,
            self.too_large,
            self.other,
            s.directory,
            s.encrypted,
            s.data_descriptor,
            s.flags,
            s.method,
            s.name,
            s.empty,
            src.license
        )
    }
}

/// One archive read up to its central directory, with its sampled members.
struct Planned {
    url: String,
    pin: Pin,
    eocd: Eocd,
    members: Vec<CdEntry>,
    counts: Counts,
}

/// Reads one archive's length, tail and central directory; checks them against `pin` (none
/// when repinning) and selects its members.
fn plan(
    r: &dyn Ranges,
    src: &ArchiveSource,
    url: &str,
    pin: Option<&Pin>,
) -> Result<Planned, String> {
    let length = r.length(url)?;
    if let Some(p) = pin
        && p.length != length
    {
        return Err(format!("length is {length}, pinned {}", p.length));
    }
    let tail_len = length.min(TAIL_LEN);
    let tail = r.read(url, length.saturating_sub(tail_len), tail_len)?;
    let eocd = zip::find_eocd(&tail, length)?;
    // The pinned bytes run from the directory's start to the archive's end: the directory,
    // the end record and its comment (which ends the tail), so a member can't move by bytes
    // taken from the comment.
    let record_len = eocd
        .cd_offset
        .checked_add(eocd.cd_size)
        .and_then(|end| length.checked_sub(end))
        .and_then(|n| usize::try_from(n).ok())
        .ok_or("end record outside the archive")?;
    let record = tail
        .get(tail.len().saturating_sub(record_len)..)
        .ok_or("end record outside the tail")?;
    let read_cd;
    let cd = match zip::cd_in_tail(&tail, length, &eocd) {
        Some(cd) => cd,
        None => {
            // Read through to the end: the read must end with the tail's end record and
            // comment, which ties it to its offset by content (a range answered from another
            // offset, an older directory say, ends otherwise; no `Content-Range` is read).
            let to_end = length.saturating_sub(eocd.cd_offset);
            read_cd = r.read(url, eocd.cd_offset, to_end)?;
            let split = usize::try_from(eocd.cd_size).map_err(|_| "directory too large")?;
            match (read_cd.get(..split), read_cd.get(split..)) {
                (Some(cd), Some(rest)) if rest == record => cd,
                _ => return Err("directory read does not end with the tail's end record".into()),
            }
        }
    };
    let end_blob = git_blob_id(&[cd, record].concat());
    if let Some(p) = pin
        && p.end_blob != end_blob
    {
        return Err(format!(
            "central directory and end record blob id is {end_blob}, pinned {}",
            p.end_blob
        ));
    }
    let dir = zip::parse_central_directory(cd, &eocd)?;
    let mut counts = Counts::default();
    counts.add_skips(&dir.skipped);
    let mut members = Vec::new();
    for e in dir.members {
        if src.file_number(&e.name).is_none() {
            counts.other = counts.other.saturating_add(1);
        } else if !src.takes(&e.name) {
            // Outside the sample: not a skip.
        } else if e.size > MAX_MEMBER_BYTES || e.csize > MAX_MEMBER_CSIZE {
            counts.too_large = counts.too_large.saturating_add(1);
        } else {
            counts.sampled = counts.sampled.saturating_add(1);
            members.push(e);
        }
    }
    Ok(Planned {
        url: url.to_string(),
        pin: Pin {
            url: url.to_string(),
            length,
            end_blob,
        },
        eocd,
        members,
        counts,
    })
}

/// Reads one member's local header and bytes and returns its row.
fn member_row(r: &dyn Ranges, p: &Planned, e: &CdEntry) -> Result<Row, String> {
    let header = r.read(&p.url, e.header_offset, zip::local_header_len(e))?;
    let m: Member = zip::member(&header, e, &p.eocd)?;
    let body = r.read(&p.url, m.data, m.csize)?;
    // `decode_member` reads the row's size only; the blob id is computed from its output.
    let probe = Entry {
        blob: String::new(),
        size: e.size,
        url: String::new(),
        member: None,
    };
    let bytes = fetch::decode_member(&MinizFlate, &probe, &m, body)?;
    // The blob id is computed from these bytes, so it can't catch a changed member: the
    // CRC-32 the central directory (pinned) records can, unless the change was made to keep it.
    let crc = crc32(&bytes);
    if crc != e.crc32 {
        return Err(format!(
            "CRC-32 is {crc:08x}, the central directory says {:08x}",
            e.crc32
        ));
    }
    let method = match m.method {
        Method::Stored => 0,
        Method::Deflate => 8,
    };
    let url = format!(
        "{}#zip={};data={};csize={};method={method}",
        p.url, m.name, m.data, m.csize
    );
    Ok(Row {
        blob: git_blob_id(&bytes),
        size: e.size,
        url,
    })
}

/// The CRC-32 of zip members (APPNOTE 4.4.7: ISO 3309, reflected polynomial `0xEDB88320`,
/// initial value and final XOR `0xFFFFFFFF`), bit by bit.
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for &b in data {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let low = crc & 1;
            crc = (crc >> 1) ^ (0xEDB8_8320 & low.wrapping_neg());
        }
    }
    !crc
}

/// More members sampled than a manifest holds fail the build, checked as each archive is
/// planned (before any member is read).
fn check_sampled(sampled: usize) -> Result<(), String> {
    if sampled > MAX_ROWS {
        return Err(format!(
            "{sampled} members sampled, more than a manifest holds ({MAX_ROWS})"
        ));
    }
    Ok(())
}

/// Runs `f` over `items` on `jobs` threads, results in item order; after the first error
/// no worker starts another item, except one whose check had already passed (in flight), and
/// the first error (in item order) is returned.
fn par_map<T: Sync, R: Send>(
    items: &[T],
    jobs: usize,
    f: impl Fn(&T) -> Result<R, String> + Sync,
) -> Result<Vec<R>, String> {
    let next = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let out: Mutex<Vec<Option<Result<R, String>>>> =
        Mutex::new(items.iter().map(|_| None).collect());
    std::thread::scope(|s| {
        for _ in 0..jobs.clamp(1, fetch::MAX_JOBS).min(items.len().max(1)) {
            s.spawn(|| {
                loop {
                    // A worker checks the failure flag after each claim: once it is set, no
                    // worker passes the check again. A worker that passed it just before the
                    // failure was recorded still starts its item (in flight, like items
                    // already started).
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    if failed.load(Ordering::SeqCst) {
                        break;
                    }
                    let Some(item) = items.get(i) else { break };
                    let got = f(item);
                    if got.is_err() {
                        failed.store(true, Ordering::SeqCst);
                    }
                    let mut o = out.lock().unwrap_or_else(PoisonError::into_inner);
                    if let Some(slot) = o.get_mut(i) {
                        *slot = Some(got);
                    }
                }
            });
        }
    });
    let out = out.into_inner().unwrap_or_else(PoisonError::into_inner);
    collect(out)
}

/// The results in item order, or the first error recorded in item order: a slot a worker
/// skipped after a failure never hides that failure, wherever its item is.
fn collect<R>(out: Vec<Option<Result<R, String>>>) -> Result<Vec<R>, String> {
    let mut done = Vec::with_capacity(out.len());
    let mut skipped = false;
    for slot in out {
        match slot {
            Some(Ok(v)) => done.push(v),
            Some(Err(m)) => return Err(m),
            None => skipped = true,
        }
    }
    if skipped {
        return Err("stopped after an earlier error".into());
    }
    Ok(done)
}

/// Samples `sources` (ADR 0023 item 6) and returns one [`Group`] per source plus the pins
/// read. With `pins`, every sampled archive must have one, none may be left over, and each
/// must match; `None` records them (`--repin`).
pub fn sample(
    r: &dyn Ranges,
    sources: &[ArchiveSource],
    pins: Option<&[Pin]>,
    jobs: usize,
) -> Result<(Vec<Group>, Vec<Pin>), Error> {
    let by_url: Option<HashMap<&str, &Pin>> =
        pins.map(|ps| ps.iter().map(|p| (p.url.as_str(), p)).collect());
    let mut archives = Vec::new();
    for (s, src) in sources.iter().enumerate() {
        for n in src.sampled() {
            archives.push((s, src.archive_url(n)));
        }
    }
    if let Some(map) = &by_url {
        let wanted: HashSet<&str> = archives.iter().map(|(_, u)| u.as_str()).collect();
        if let Some(extra) = map.keys().find(|u| !wanted.contains(*u)) {
            return Err(Error::Build(format!("{extra}: pinned but not sampled")));
        }
    }
    let sampled = AtomicUsize::new(0);
    let planned = par_map(&archives, jobs, |(s, url)| {
        let pin = match &by_url {
            Some(map) => match map.get(url.as_str()) {
                Some(p) => Some(*p),
                None => return Err(format!("{url}: not pinned (--repin records it)")),
            },
            None => None,
        };
        let src = sources.get(*s).ok_or("no source")?;
        let p = plan(r, src, url, pin).map_err(|m| format!("{url}: {m}"))?;
        // Charged as each archive is planned, so at most one planned archive per job is held
        // past the cap, and no member is read when the sample is over it.
        let n = p.members.len();
        check_sampled(sampled.fetch_add(n, Ordering::SeqCst).saturating_add(n))?;
        Ok(p)
    })
    .map_err(Error::Build)?;
    let work: Vec<(usize, &CdEntry)> = planned
        .iter()
        .enumerate()
        .flat_map(|(i, p)| p.members.iter().map(move |e| (i, e)))
        .collect();
    let done = AtomicUsize::new(0);
    let rows = par_map(&work, jobs, |(i, e)| {
        let p = planned.get(*i).ok_or("no archive")?;
        let row = member_row(r, p, e).map_err(|m| format!("{}: {}: {m}", p.url, e.name))?;
        let n = done.fetch_add(1, Ordering::Relaxed).saturating_add(1);
        if n.is_multiple_of(1000) {
            eprintln!("archives: {n}/{} members", work.len());
        }
        Ok(row)
    })
    .map_err(Error::Build)?;
    let mut groups: Vec<Group> = sources
        .iter()
        .map(|src| Group {
            head: format!("source {} {}", src.name, src.base),
            tail: String::new(),
            rows: Vec::new(),
        })
        .collect();
    let mut counts = vec![Counts::default(); sources.len()];
    for ((s, _), p) in archives.iter().zip(&planned) {
        if let Some(c) = counts.get_mut(*s) {
            c.add_skips(&p.counts.skipped);
            c.other = c.other.saturating_add(p.counts.other);
            c.too_large = c.too_large.saturating_add(p.counts.too_large);
            c.sampled = c.sampled.saturating_add(p.counts.sampled);
        }
    }
    for ((i, _), row) in work.iter().zip(rows) {
        let s = archives.get(*i).map(|a| a.0);
        if let Some(g) = s.and_then(|s| groups.get_mut(s)) {
            g.rows.push(row);
        }
    }
    for ((g, c), src) in groups.iter_mut().zip(&counts).zip(sources) {
        g.tail = c.header_tail(src);
    }
    let pins = planned.into_iter().map(|p| p.pin).collect();
    Ok((groups, pins))
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
