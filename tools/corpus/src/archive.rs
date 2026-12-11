//! `build`'s archive sources: the GovDocs1 and SafeDocs sample of the regress tier
//! (specs/tooling/corpus.md item 10, ADR 0023 items 5 and 6).
//!
//! Per sampled archive: its length (a `HEAD` request) and the tail, then the central
//! directory, read by range and parsed by [`crate::zip`]; the length and the git blob id of
//! the bytes from the central directory to the end must match the committed pins, which are
//! read as a repository input (ADR 0044, P29). Per planned member: its local header, then its
//! compressed bytes, decoded as `fetch` decodes them, checked against the directory's CRC-32
//! and hashed. Nothing is cached: a build reads every planned member once.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};

use jpdf_backends::MinizFlate;
use jpdf_fsio::RepoInput;

use crate::Error;
use crate::build::Group;
use crate::fetch::{self, Options};
use crate::manifest::{Entry, MAX_MEMBER_BYTES, MAX_MEMBER_CSIZE, MAX_ROWS, Member};
use crate::resume::{self, CheckFail, Kept, Store};
use crate::sha1::git_blob_id;
use crate::sources::ArchiveSource;
use crate::zip::{self, CdEntry, Eocd, Skips, TAIL_LEN};

/// The committed pins file, relative to the repository root.
pub const PINS_REL: &str = "tools/corpus/manifests/archive-pins.tsv";
/// Largest pins file read (200 rows of about 150 bytes need 30 KB).
pub const MAX_PINS_BYTES: u64 = 1 << 20;

/// How `build` reads an archive host: its length and byte ranges. [`Curl`] is the real one;
/// tests serve built archives from memory.
pub trait Ranges: Sync {
    /// The archive's length in bytes.
    fn length(&self, url: &str) -> Result<u64, String>;
    /// Exactly `len` (≥ 1) bytes at `start`.
    fn read(&self, url: &str, start: u64, len: u64) -> Result<Vec<u8>, String>;
}

/// [`Ranges`] through the hardened curl of `fetch` (specs/tooling/corpus.md item 6): a `HEAD`
/// request's `Content-Length`, and one ranged request per read.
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
    /// The pins file line it was read from; 0 for a pin taken from the host.
    pub line: usize,
}

/// Parses the regress pins file ([`parse_pins_at`] with [`PINS_REL`]).
#[cfg(test)]
pub(crate) fn parse_pins(text: &str) -> Result<Vec<Pin>, String> {
    parse_pins_at(text, PINS_REL)
}

/// Parses the pins file at `rel`: `#` comments, then `url<TAB>length<TAB>end_blob` rows, each
/// URL once. An error names the file's path and line and what was wrong with the line, never
/// bytes of it (ADR 0044 clause 4).
pub(crate) fn parse_pins_at(text: &str, rel: &str) -> Result<Vec<Pin>, String> {
    let mut seen = HashSet::new();
    let mut pins = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if line.starts_with('#') {
            continue;
        }
        let line_no = i.saturating_add(1);
        let bad = |m: &str| format!("{rel}:{line_no}: {m}");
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
            line: line_no,
        });
    }
    Ok(pins)
}

/// Reads the regress pins file of the checkout at `root` ([`load_pins_at`] with [`PINS_REL`]).
pub fn load_pins(root: &Path) -> Result<Vec<Pin>, Error> {
    load_pins_at(root, PINS_REL)
}

/// Reads the pins file at `rel` in the checkout at `root` as a repository input (P29: no link
/// at any component of its path, one hard link, at most [`MAX_PINS_BYTES`]) and parses it.
pub fn load_pins_at(root: &Path, rel: &str) -> Result<Vec<Pin>, Error> {
    let input =
        jpdf_fsio::read_repo_input(root, Path::new(rel), MAX_PINS_BYTES).map_err(Error::Repo)?;
    pins_from_at(&input, rel)
}

/// Parses regress pins read as a repository input ([`pins_from_at`] with [`PINS_REL`]).
pub fn pins_from(input: &RepoInput) -> Result<Vec<Pin>, Error> {
    pins_from_at(input, PINS_REL)
}

/// Parses pins read as a repository input from `rel` (only `jpdf_fsio::read_repo_input` makes
/// one, so no pins are parsed from a file opened another way; ADR 0044 Enforcement 1).
pub fn pins_from_at(input: &RepoInput, rel: &str) -> Result<Vec<Pin>, Error> {
    let text = std::str::from_utf8(input.bytes())
        .map_err(|_| Error::Build(format!("{rel}: not UTF-8")))?;
    parse_pins_at(text, rel).map_err(Error::Build)
}

/// Renders the regress pins file ([`write_pins_for`] the `regress` tier).
pub fn write_pins(pins: &[Pin]) -> String {
    write_pins_for(pins, "regress")
}

/// Renders the pins file of `tier` (the order given: the sources', then the archives').
pub fn write_pins_for(pins: &[Pin], tier: &str) -> String {
    let mut out = format!(
        "# Archive pins of the {tier} tier. Written by `jpdf-corpus build {tier} --repin`; do not edit.\n\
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
    /// Adds another archive's counts.
    pub fn add(&mut self, o: &Counts) {
        self.add_skips(&o.skipped);
        self.other = self.other.saturating_add(o.other);
        self.too_large = self.too_large.saturating_add(o.too_large);
        self.sampled = self.sampled.saturating_add(o.sampled);
    }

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

    /// The header line's text after `files=N`. A set that doesn't start at archive 0, ends
    /// before the last archive or leaves archives out (a `wide` shard) also gives
    /// ` first=<n> last=<n> except_every=<n>` after `every=`; the regress sets' lines are as
    /// before.
    pub fn header_tail(&self, src: &ArchiveSource) -> String {
        let s = &self.skipped;
        let end = src.end.min(src.archives);
        let range = if src.first != 0 || end != src.archives || src.except_every != 0 {
            format!(
                " first={} last={} except_every={}",
                src.first,
                end.saturating_sub(1),
                src.except_every
            )
        } else {
            String::new()
        };
        format!(
            " archives={} every={}{range} of={} modulus={} sampled={} too_large={} other={} \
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Planned {
    /// The index of its source in the `sources` given to [`plan_sample`].
    pub source: usize,
    pub url: String,
    /// What the host served: the pin `--repin` records, equal to the committed one otherwise.
    pub pin: Pin,
    pub eocd: Eocd,
    /// The sampled members within the size bounds, in central-directory order.
    pub members: Vec<CdEntry>,
    pub counts: Counts,
}

/// Reads one archive's length, tail and central directory; checks them against `pin` (none
/// when repinning) and selects its members.
fn plan(
    r: &dyn Ranges,
    source: usize,
    src: &ArchiveSource,
    url: &str,
    pin: Option<&Pin>,
    pins_rel: &str,
) -> Result<Planned, String> {
    let length = r.length(url)?;
    if let Some(p) = pin
        && p.length != length
    {
        return Err(format!(
            "length is {length}, not the pinned length ({pins_rel}:{})",
            p.line
        ));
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
            // Read through to the end: the read must end with the whole tail, which ties it to
            // its offset by content (a range answered from another offset, an older directory
            // say, ends otherwise; no `Content-Range` is read).
            let to_end = length.saturating_sub(eocd.cd_offset);
            read_cd = r.read(url, eocd.cd_offset, to_end)?;
            // `Ranges` promises exactly `to_end` bytes; a reader that breaks it (extra leading
            // bytes that still end with the tail would move the directory) is refused here.
            if u64::try_from(read_cd.len()).ok() != Some(to_end) {
                return Err(format!(
                    "directory read is {} bytes, expected {to_end}",
                    read_cd.len()
                ));
            }
            let split = usize::try_from(eocd.cd_size).map_err(|_| "directory too large")?;
            match read_cd.get(..split) {
                Some(cd) if read_cd.ends_with(&tail) => cd,
                _ => return Err("directory read does not end with the tail".into()),
            }
        }
    };
    let end_blob = git_blob_id(&[cd, record].concat());
    if let Some(p) = pin
        && p.end_blob != end_blob
    {
        return Err(format!(
            "central directory and end record blob id is {end_blob}, not the pinned one \
             ({pins_rel}:{})",
            p.line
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
        source,
        url: url.to_string(),
        pin: Pin {
            url: url.to_string(),
            length,
            end_blob,
            line: 0,
        },
        eocd,
        members,
        counts,
    })
}

/// Reads one member's local header and bytes, checks its CRC-32, keeps its decoded bytes in
/// the tier's fetch cache and returns what its archive's record keeps of it.
fn read_member(r: &dyn Ranges, store: &Store, p: &Planned, e: &CdEntry) -> Result<Kept, String> {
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
    let blob = git_blob_id(&bytes);
    store.keep(&blob, &bytes)?;
    Ok(Kept {
        name: e.name.clone(),
        header: e.header_offset,
        data: m.data,
        blob,
    })
}

/// A run's deadline (ADR 0050 point 4): once `now()` (seconds since the run started; tests
/// inject a clock) reaches `at`, no member of an archive none of whose members has started is
/// started.
pub struct Deadline<'a> {
    pub at: u64,
    pub now: &'a (dyn Fn() -> u64 + Sync),
}

impl std::fmt::Debug for Deadline<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Deadline").field("at", &self.at).finish()
    }
}

impl Deadline<'_> {
    fn passed(&self) -> bool {
        (self.now)() >= self.at
    }
}

/// What [`sample_at`] gives: the groups and pins to publish, or, when its deadline left an
/// archive without a record, how many of the planned archives have one.
#[derive(Debug)]
pub enum Sampled {
    Done(Vec<Group>, Vec<Pin>),
    Partial { done: usize, planned: usize },
}

/// One archive's state while its members are read.
#[derive(Default)]
struct Reading {
    /// Whether its first claimed member started (`Some(false)`: the deadline had passed).
    started: Option<bool>,
    left: usize,
    kept: Vec<Option<Kept>>,
    /// Its record is written.
    done: bool,
}

/// Reads every planned member of the archives `which` (indices into `planned`, in plan
/// order) on `jobs` threads, members claimed in plan order, and writes each archive's record
/// once all its members are kept. After the first error no worker starts another member; the
/// first error in plan order is returned. Returns which of `which` have a record.
fn read_archives(
    r: &dyn Ranges,
    store: &Store,
    planned: &[Planned],
    which: &[usize],
    jobs: usize,
    deadline: Option<&Deadline>,
) -> Result<Vec<bool>, String> {
    let mut state: Vec<Reading> = planned.iter().map(|_| Reading::default()).collect();
    let mut work = Vec::new();
    for &a in which {
        let p = planned.get(a).ok_or("no archive")?;
        if p.members.is_empty() {
            store.write(p, &[]).map_err(|m| format!("{}: {m}", p.url))?;
        }
        let s = state.get_mut(a).ok_or("no archive")?;
        s.left = p.members.len();
        s.kept = vec![None; p.members.len()];
        s.done = p.members.is_empty();
        work.extend((0..p.members.len()).map(|m| (a, m)));
    }
    let total = work.len();
    let next = AtomicUsize::new(0);
    let finished = AtomicUsize::new(0);
    let failed = AtomicBool::new(false);
    let state = Mutex::new(state);
    let errors: Mutex<Vec<Option<String>>> = Mutex::new(vec![None; total]);
    let lock = || state.lock().unwrap_or_else(PoisonError::into_inner);
    std::thread::scope(|sc| {
        for _ in 0..jobs.clamp(1, fetch::MAX_JOBS).min(total.max(1)) {
            sc.spawn(|| {
                loop {
                    let k = next.fetch_add(1, Ordering::SeqCst);
                    if failed.load(Ordering::SeqCst) {
                        break;
                    }
                    let Some(&(a, m)) = work.get(k) else { break };
                    let (Some(p), Some(e)) = (
                        planned.get(a),
                        planned.get(a).and_then(|p| p.members.get(m)),
                    ) else {
                        break;
                    };
                    {
                        let mut st = lock();
                        let Some(s) = st.get_mut(a) else { break };
                        let go = *s
                            .started
                            .get_or_insert_with(|| !deadline.is_some_and(Deadline::passed));
                        if !go {
                            continue;
                        }
                    }
                    let got = read_member(r, store, p, e).and_then(|kept| {
                        let members = {
                            let mut st = lock();
                            let s = st.get_mut(a).ok_or("no archive")?;
                            if let Some(slot) = s.kept.get_mut(m) {
                                *slot = Some(kept);
                            }
                            s.left = s.left.saturating_sub(1);
                            if s.left > 0 {
                                return Ok(());
                            }
                            s.kept.iter().cloned().collect::<Option<Vec<Kept>>>()
                        };
                        store.write(p, &members.ok_or("a member is missing")?)?;
                        if let Some(s) = lock().get_mut(a) {
                            s.done = true;
                        }
                        Ok(())
                    });
                    if let Err(msg) = got {
                        failed.store(true, Ordering::SeqCst);
                        let mut errs = errors.lock().unwrap_or_else(PoisonError::into_inner);
                        if let Some(slot) = errs.get_mut(k) {
                            *slot = Some(format!("{}: {}: {msg}", p.url, e.name));
                        }
                        continue;
                    }
                    let n = finished.fetch_add(1, Ordering::Relaxed).saturating_add(1);
                    if n.is_multiple_of(1000) {
                        eprintln!("archives: {n}/{total} members");
                    }
                }
            });
        }
    });
    let errors = errors.into_inner().unwrap_or_else(PoisonError::into_inner);
    if let Some(first) = errors.into_iter().flatten().next() {
        return Err(first);
    }
    let state = state.into_inner().unwrap_or_else(PoisonError::into_inner);
    Ok(which
        .iter()
        .map(|&a| state.get(a).is_some_and(|s| s.done))
        .collect())
}

/// An archive is read at most this many times in one run: a record this run wrote that fails
/// the publish check again after its archive was read again means the host changed it while
/// the run read it, and the build fails.
const READS_PER_RUN: u8 = 2;

/// The skip check of every planned archive's record (ADR 0050 point 6): `true` for an
/// archive to read. A record not used is printed with its reason and deleted.
fn to_read(store: &Store, planned: &[Planned]) -> Result<Vec<bool>, String> {
    let mut need = Vec::with_capacity(planned.len());
    for p in planned {
        need.push(match store.load(p) {
            Ok(Some(_)) => false,
            Ok(None) => true,
            Err(why) => {
                store.say(format!("record not used: {}: {why}", p.url));
                store.discard(p)?;
                true
            }
        });
    }
    Ok(need)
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

/// [`plan_sample_at`] with the regress pins file's path in its errors.
pub fn plan_sample(
    r: &dyn Ranges,
    sources: &[ArchiveSource],
    pins: Option<&[Pin]>,
    jobs: usize,
) -> Result<Vec<Planned>, Error> {
    plan_sample_at(r, sources, pins, PINS_REL, jobs)
}

/// Plans the sample of `sources` (ADR 0023 items 6 and 7): one [`Planned`] per sampled archive,
/// in source order, then archive order. With `pins` (read from `pins_rel`, which errors name),
/// every sampled archive must have one, none may be left over, and each must match; `None`
/// takes them from the host (`--repin`). More than [`MAX_ROWS`] sampled members fail it,
/// charged as each archive is planned.
pub fn plan_sample_at(
    r: &dyn Ranges,
    sources: &[ArchiveSource],
    pins: Option<&[Pin]>,
    pins_rel: &str,
    jobs: usize,
) -> Result<Vec<Planned>, Error> {
    let by_url: Option<HashMap<&str, &Pin>> =
        pins.map(|ps| ps.iter().map(|p| (p.url.as_str(), p)).collect());
    let mut archives = Vec::new();
    for (s, src) in sources.iter().enumerate() {
        for n in src.sampled() {
            archives.push((s, src.archive_url(n)));
        }
    }
    if let Some(ps) = pins {
        let wanted: HashSet<&str> = archives.iter().map(|(_, u)| u.as_str()).collect();
        if let Some(extra) = ps.iter().find(|p| !wanted.contains(p.url.as_str())) {
            // The pins file's line, not its URL: an error holds no bytes of a repository input.
            return Err(Error::Build(format!(
                "{pins_rel}:{}: pinned but not sampled",
                extra.line
            )));
        }
    }
    let sampled = AtomicUsize::new(0);
    par_map(&archives, jobs, |(s, url)| {
        let pin = match &by_url {
            Some(map) => match map.get(url.as_str()) {
                Some(p) => Some(*p),
                None => return Err(format!("{url}: not pinned (--repin records it)")),
            },
            None => None,
        };
        let src = sources.get(*s).ok_or("no source")?;
        let p = plan(r, *s, src, url, pin, pins_rel).map_err(|m| format!("{url}: {m}"))?;
        // Charged as each archive is planned, so at most one planned archive per job is held
        // past the cap, and no member is read when the sample is over it.
        let n = p.members.len();
        check_sampled(sampled.fetch_add(n, Ordering::SeqCst).saturating_add(n))?;
        Ok(p)
    })
    .map_err(Error::Build)
}

/// Each source's counts, summed over its planned archives (its header line's numbers).
pub fn source_counts(sources: &[ArchiveSource], planned: &[Planned]) -> Vec<Counts> {
    let mut counts = vec![Counts::default(); sources.len()];
    for p in planned {
        if let Some(c) = counts.get_mut(p.source) {
            c.add(&p.counts);
        }
    }
    counts
}

/// Samples the regress archives ([`sample_at`] with [`PINS_REL`]).
pub fn sample(
    r: &dyn Ranges,
    sources: &[ArchiveSource],
    pins: Option<&[Pin]>,
    jobs: usize,
    store: &Store,
    deadline: Option<&Deadline>,
) -> Result<Sampled, Error> {
    sample_at(r, sources, pins, PINS_REL, jobs, store, deadline)
}

/// Samples `sources` (ADR 0023 item 6, ADR 0050): [`plan_sample_at`], then each archive's
/// record in `store` checked against the plan, the archives without a usable one read
/// ([`read_archives`], up to `jobs` members at once, under `deadline`), and, once every
/// archive has a record, every record checked again for publishing ([`resume::check`]); an
/// archive whose record fails is read again. Returns one [`Group`] per source (its rows in
/// archive, then directory order, and its header line's counts) and the pins as served
/// (`--repin` writes them; equal to `pins` otherwise), or [`Sampled::Partial`].
pub fn sample_at(
    r: &dyn Ranges,
    sources: &[ArchiveSource],
    pins: Option<&[Pin]>,
    pins_rel: &str,
    jobs: usize,
    store: &Store,
    deadline: Option<&Deadline>,
) -> Result<Sampled, Error> {
    let planned = plan_sample_at(r, sources, pins, pins_rel, jobs)?;
    let mut need = to_read(store, &planned).map_err(Error::Build)?;
    let mut reads = vec![0u8; planned.len()];
    loop {
        let which: Vec<usize> = (0..planned.len())
            .filter(|&i| need.get(i) == Some(&true))
            .collect();
        let members: usize = which
            .iter()
            .filter_map(|&i| planned.get(i))
            .map(|p| p.members.len())
            .sum();
        eprintln!(
            "archives: {} planned, {} to read ({members} members)",
            planned.len(),
            which.len()
        );
        for &i in &which {
            let (Some(n), Some(p)) = (reads.get_mut(i), planned.get(i)) else {
                continue;
            };
            *n = n.saturating_add(1);
            if *n > READS_PER_RUN {
                return Err(Error::Build(format!(
                    "{}: its record failed the publish check after this run read it again",
                    p.url
                )));
            }
            store.say(format!("archive read: {}", p.url));
        }
        let done =
            read_archives(r, store, &planned, &which, jobs, deadline).map_err(Error::Build)?;
        let left = done.iter().filter(|d| !**d).count();
        if left > 0 {
            let planned = planned.len();
            return Ok(Sampled::Partial {
                done: planned.saturating_sub(left),
                planned,
            });
        }
        // The publish check, on every record, those this run wrote included.
        let checked = par_map(&planned, jobs, |p| match store.load(p) {
            Ok(Some(rec)) => match resume::check(r, store, p, &rec) {
                Ok(c) => Ok(Ok(c)),
                Err(CheckFail::Unused(why)) => Ok(Err(why)),
                Err(CheckFail::Request(m)) => Err(m),
            },
            Ok(None) => Ok(Err("no record".to_string())),
            Err(why) => Ok(Err(why)),
        })
        .map_err(Error::Build)?;
        let mut rows = Vec::with_capacity(planned.len());
        let mut again = false;
        for ((p, got), n) in planned.iter().zip(checked).zip(need.iter_mut()) {
            match got {
                Ok(c) => {
                    *n = false;
                    rows.push(c.into_rows());
                }
                Err(why) => {
                    store.say(format!("record not used: {}: {why}", p.url));
                    store.discard(p).map_err(Error::Build)?;
                    *n = true;
                    again = true;
                }
            }
        }
        if again {
            continue;
        }
        let mut groups: Vec<Group> = sources
            .iter()
            .zip(source_counts(sources, &planned))
            .map(|(src, c)| Group {
                head: format!("source {} {}", src.name, src.base),
                tail: c.header_tail(src),
                rows: Vec::new(),
            })
            .collect();
        for (p, rows) in planned.iter().zip(rows) {
            if let Some(g) = groups.get_mut(p.source) {
                g.rows.extend(rows);
            }
        }
        let pins = planned.into_iter().map(|p| p.pin).collect();
        return Ok(Sampled::Done(groups, pins));
    }
}

#[cfg(test)]
#[path = "archive_tests.rs"]
mod tests;
