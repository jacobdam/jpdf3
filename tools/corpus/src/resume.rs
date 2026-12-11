//! What a `build` run keeps for the next one (ADR 0050, specs/tooling/corpus.md item 10): a
//! record per sampled archive under `<cache>/build/<tier>/`, the members' decoded bytes in the
//! tier's fetch cache `<cache>/<tier>/`, and the per-tier lock. A record is hostile input: it
//! is read with no link followed at its name, non-blocking, from a regular file, under a cap,
//! and parsed strictly. Only [`check`] makes a [`Checked`] archive, the one input the publish
//! step takes (ADR 0050 Enforcement 1).

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::Error;
use crate::archive::{Planned, Ranges, crc32};
use crate::build::Row;
use crate::manifest::{Entry, MAX_MEMBER_BYTES, Method};
use crate::sha1::git_blob_id;
use crate::zip;

/// Largest record read: 65 535 members (the zip reader's limit) of at most 339 bytes each, with
/// the two header lines (ADR 0050 point 2).
pub const MAX_RECORD_BYTES: u64 = 32 << 20;
/// A record's first line.
const MAGIC: &str = "jpdf-corpus archive record 1";
/// The lock file's name in `build/<tier>/`.
const LOCK: &str = "lock";
/// Staged records end so; a run holding the lock removes the ones a killed run left.
const STAGED: &str = ".tmp";

/// Distinguishes staged records and kept-file `.part` files within one run.
static SEQ: AtomicUsize = AtomicUsize::new(0);

/// One planned member as a record keeps it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kept {
    pub name: String,
    /// The local header's offset (the central directory's).
    pub header: u64,
    /// The data offset the local header gave when the bytes were read.
    pub data: u64,
    /// The git blob id of the decoded bytes.
    pub blob: String,
}

/// A record read and matched against this run's plan of its archive (the skip check of ADR 0050
/// point 6), not yet checked for publishing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub members: Vec<Kept>,
}

/// An archive whose record passed the publish check in this run (ADR 0050 point 6): its rows,
/// each data offset from a local header this run read. Only [`check`] makes one.
#[derive(Debug)]
pub struct Checked {
    rows: Vec<Row>,
}

impl Checked {
    /// The archive's rows, in central-directory order.
    pub fn into_rows(self) -> Vec<Row> {
        self.rows
    }
}

/// The records, the kept files and the lock of one tier. The lock is held while this lives.
#[derive(Debug)]
pub struct Store {
    dir: PathBuf,
    kept: PathBuf,
    _lock: File,
    /// Every line [`Store::say`] printed, in order (the tests read them).
    said: std::sync::Mutex<Vec<String>>,
}

/// Opens `path` for reading (and with `create`, also for writing, made when missing) with no
/// symbolic link followed at its name, non-blocking: macOS's `O_NOFOLLOW_ANY` (no link at any
/// component, which holds because the cache path is canonical, specs/tooling/corpus.md item 7),
/// Linux's `O_NOFOLLOW` (the last component only), each with `jpdf_fsio::OPEN_FLAGS`.
#[cfg(unix)]
fn open_no_link(path: &Path, create: bool) -> std::io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let (Some(no_link), Some(nonblock)) = (jpdf_fsio::NO_LINK_FLAGS, jpdf_fsio::OPEN_FLAGS) else {
        return Err(std::io::Error::other(
            "no no-link open on this target (specs/tooling/fsio.md)",
        ));
    };
    let nofollow = match no_link {
        jpdf_fsio::NoLinkFlags::Any { nofollow_any, .. } => nofollow_any,
        jpdf_fsio::NoLinkFlags::Walk { nofollow, .. } => nofollow,
    };
    OpenOptions::new()
        .read(true)
        .write(create)
        .create(create)
        .custom_flags(nofollow | nonblock)
        .open(path)
}

#[cfg(not(unix))]
fn open_no_link(_: &Path, _: bool) -> std::io::Result<File> {
    Err(std::io::Error::other("no no-link open on this target"))
}

impl Store {
    /// Takes the tier's lock and removes the staged records a killed run left (ADR 0050 point
    /// 2). Another run holding the lock, or anything but a regular file at the lock's name, is
    /// a usage error; any other failure of the lock is an error. Both come before any request.
    pub fn open(cache: &Path, tier: &str) -> Result<Self, Error> {
        let dir = crate::sub_dir(&crate::sub_dir(cache, "build")?, tier)?;
        let kept = crate::sub_dir(cache, tier)?;
        let path = dir.join(LOCK);
        let usage = |what: &str| {
            Error::Usage(format!(
                "{}: {what}; remove it (one build per tier at a time)",
                path.display()
            ))
        };
        let io = |source| Error::Io {
            path: path.display().to_string(),
            source,
        };
        let lock = match open_no_link(&path, true) {
            Ok(f) => f,
            Err(e) => match std::fs::symlink_metadata(&path) {
                Ok(m) if !m.is_file() => return Err(usage("not a regular file")),
                _ => return Err(io(e)),
            },
        };
        if !lock.metadata().map_err(io)?.is_file() {
            return Err(usage("not a regular file"));
        }
        match lock.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                return Err(Error::Usage(format!(
                    "{}: another build of {tier} holds the lock",
                    path.display()
                )));
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(io(e)),
        }
        let entries = std::fs::read_dir(&dir).map_err(|source| Error::Io {
            path: dir.display().to_string(),
            source,
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| Error::Io {
                path: dir.display().to_string(),
                source,
            })?;
            if entry.file_name().to_string_lossy().ends_with(STAGED) {
                let p = entry.path();
                std::fs::remove_file(&p).map_err(|source| Error::Io {
                    path: p.display().to_string(),
                    source,
                })?;
            }
        }
        Ok(Self {
            dir,
            kept,
            _lock: lock,
            said: std::sync::Mutex::default(),
        })
    }

    /// Prints `line` on stderr and keeps it for [`Store::said`]: a record not used, an archive
    /// read, a round's counts (specs/tooling/corpus.md item 10).
    pub fn say(&self, line: String) {
        eprintln!("{line}");
        let mut said = self
            .said
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        said.push(line);
    }

    /// The lines [`Store::say`] printed so far.
    pub fn said(&self) -> Vec<String> {
        self.said
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// The record's path: a name from the archive's URL, so two sources never share one.
    fn record_path(&self, url: &str) -> PathBuf {
        self.dir
            .join(format!("{}.rec", git_blob_id(url.as_bytes())))
    }

    /// The kept file of `blob` (the tier's fetch cache).
    pub fn kept_path(&self, blob: &str) -> PathBuf {
        self.kept.join(format!("{blob}.pdf"))
    }

    /// Reads the record of `p` and matches it against the plan (point 6's skip check): `Ok(None)`
    /// when there is none, `Err(reason)` when there is one this run must not use.
    pub fn load(&self, p: &Planned) -> Result<Option<Record>, String> {
        let path = self.record_path(&p.url);
        let file = match open_no_link(&path, false) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(format!("opening it: {e}")),
        };
        let meta = file.metadata().map_err(|e| format!("reading it: {e}"))?;
        if !meta.is_file() {
            return Err("not a regular file".into());
        }
        let mut bytes = Vec::new();
        file.take(MAX_RECORD_BYTES.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|e| format!("reading it: {e}"))?;
        if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_RECORD_BYTES {
            return Err(format!("more than {MAX_RECORD_BYTES} bytes"));
        }
        let text = std::str::from_utf8(&bytes).map_err(|_| "not UTF-8".to_string())?;
        let Parsed {
            url,
            length,
            end_blob,
            members,
        } = parse(text)?;
        if url != p.url {
            return Err("its URL differs".into());
        }
        if length != p.pin.length || end_blob != p.pin.end_blob {
            return Err("its pin differs".into());
        }
        let planned: Vec<(&str, u64)> = p
            .members
            .iter()
            .map(|e| (e.name.as_str(), e.header_offset))
            .collect();
        let got: Vec<(&str, u64)> = members
            .iter()
            .map(|m| (m.name.as_str(), m.header))
            .collect();
        if got != planned {
            return Err("its members differ from the plan".into());
        }
        Ok(Some(Record { members }))
    }

    /// Deletes the record of `p` (a regular file, or whatever else is at its name).
    pub fn discard(&self, p: &Planned) -> Result<(), String> {
        let path = self.record_path(&p.url);
        let gone = match std::fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => std::fs::remove_dir_all(&path),
            Ok(_) => std::fs::remove_file(&path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e),
        };
        gone.map_err(|e| format!("{}: removing it: {e}", path.display()))
    }

    /// Writes the record of `p` once every planned member is kept: staged under a new name,
    /// then renamed into place (never written through a link).
    pub fn write(&self, p: &Planned, members: &[Kept]) -> Result<(), String> {
        let mut text = format!("{MAGIC}\n{}\t{}\t{}\n", p.url, p.pin.length, p.pin.end_blob);
        for m in members {
            text.push_str(&format!(
                "{}\t{}\t{}\t{}\n",
                m.name, m.header, m.data, m.blob
            ));
        }
        let path = self.record_path(&p.url);
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let staged = path.with_extension(format!("{}.{seq}{STAGED}", std::process::id()));
        let fail = |e: std::io::Error| {
            let _ = std::fs::remove_file(&staged);
            format!("writing its record: {e}")
        };
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&staged)
            .map_err(|e| format!("writing its record: {e}"))?;
        f.write_all(text.as_bytes())
            .and_then(|()| f.sync_all())
            .map_err(fail)?;
        std::fs::rename(&staged, &path).map_err(fail)
    }

    /// Keeps a member's decoded bytes as `fetch` keeps a file (specs/tooling/corpus.md item 6):
    /// a `.part` file created new, checked for size and blob id, then renamed. A verified file
    /// already there is kept as it is.
    pub fn keep(&self, blob: &str, bytes: &[u8]) -> Result<(), String> {
        let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
        let e = Entry {
            blob: blob.to_string(),
            size,
            url: String::new(),
            member: None,
        };
        let dst = self.kept_path(blob);
        if crate::fetch::is_verified(&dst, &e) {
            return Ok(());
        }
        let seq = SEQ.fetch_add(1, Ordering::Relaxed);
        let part = self
            .kept
            .join(format!("{blob}.{}.{seq}.part", std::process::id()));
        let fail = |m: String| {
            let _ = std::fs::remove_file(&part);
            format!("keeping {}: {m}", dst.display())
        };
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&part)
            .map_err(|e| format!("keeping {}: {e}", dst.display()))?;
        f.write_all(bytes).map_err(|e| fail(e.to_string()))?;
        drop(f);
        if !crate::fetch::is_verified(&part, &e) {
            return Err(fail("the written file does not verify".into()));
        }
        std::fs::rename(&part, &dst).map_err(|e| fail(e.to_string()))
    }
}

/// `0`, or a decimal with no sign or leading zero.
fn offset(text: &str) -> Option<u64> {
    if text == "0" {
        return Some(0);
    }
    crate::manifest::parse_decimal(text)
}

/// Whether `text` is 40 lowercase hex digits.
fn is_blob(text: &str) -> bool {
    text.len() == 40
        && text
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// A record's fields as written.
struct Parsed {
    url: String,
    length: u64,
    end_blob: String,
    members: Vec<Kept>,
}

/// Splits `line` (line `no` of the record) at tabs into exactly `n` fields, none empty and
/// none holding a control character.
fn fields(line: &str, n: usize, no: usize) -> Result<Vec<String>, String> {
    let f: Vec<&str> = line.split('\t').collect();
    if f.len() != n
        || f.iter()
            .any(|x| x.is_empty() || x.chars().any(char::is_control))
    {
        return Err(format!("line {no}: expected {n} fields"));
    }
    Ok(f.into_iter().map(str::to_string).collect())
}

/// Parses a record strictly: the magic line, `url<TAB>length<TAB>end_blob`, then one
/// `name<TAB>header<TAB>data<TAB>blob` line per member; every line ends with a newline, no
/// field is empty or holds a control character, and each blob id is 40 lowercase hex digits.
fn parse(text: &str) -> Result<Parsed, String> {
    let body = text
        .strip_suffix('\n')
        .ok_or("does not end with a newline")?;
    let mut lines = body.split('\n');
    if lines.next() != Some(MAGIC) {
        return Err("bad first line".into());
    }
    let head = fields(lines.next().ok_or("no archive line")?, 3, 2)?;
    let [url, length, end_blob] = &head[..] else {
        return Err("line 2: expected 3 fields".into());
    };
    let length = offset(length).ok_or("line 2: bad length")?;
    if !is_blob(end_blob) {
        return Err("line 2: bad blob id".into());
    }
    let mut members = Vec::new();
    for (i, line) in lines.enumerate() {
        let no = i.saturating_add(3);
        let f = fields(line, 4, no)?;
        let [name, header, data, blob] = &f[..] else {
            return Err(format!("line {no}: expected 4 fields"));
        };
        if !is_blob(blob) {
            return Err(format!("line {no}: bad blob id"));
        }
        members.push(Kept {
            name: name.clone(),
            header: offset(header).ok_or_else(|| format!("line {no}: bad header offset"))?,
            data: offset(data).ok_or_else(|| format!("line {no}: bad data offset"))?,
            blob: blob.clone(),
        });
    }
    Ok(Parsed {
        url: url.clone(),
        length,
        end_blob: end_blob.clone(),
        members,
    })
}

/// Why a record failed the publish check.
#[derive(Debug)]
pub enum CheckFail {
    /// The record is not used and its archive is read again (never an error).
    Unused(String),
    /// A request failed: the build fails.
    Request(String),
}

/// Checks a kept file: a regular file of `size` bytes with git blob id `blob` and CRC-32 `crc`.
fn check_kept(path: &Path, size: u64, blob: &str, crc: u32) -> Result<(), String> {
    let name = path.display();
    if !std::fs::metadata(path)
        .map_err(|e| format!("kept file {name}: {e}"))?
        .is_file()
    {
        return Err(format!("kept file {name}: not a regular file"));
    }
    let f = jpdf_fsio::open_nonblocking(path).map_err(|e| format!("kept file {name}: {e}"))?;
    if !f
        .metadata()
        .map_err(|e| format!("kept file {name}: {e}"))?
        .is_file()
    {
        return Err(format!("kept file {name}: not a regular file"));
    }
    let mut bytes = Vec::new();
    f.take(size.min(MAX_MEMBER_BYTES).saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|e| format!("kept file {name}: {e}"))?;
    if u64::try_from(bytes.len()).ok() != Some(size) {
        return Err(format!("kept file {name}: not {size} bytes"));
    }
    if git_blob_id(&bytes) != blob {
        return Err(format!("kept file {name}: another blob id"));
    }
    if crc32(&bytes) != crc {
        return Err(format!(
            "kept file {name}: CRC-32 differs from the central directory's"
        ));
    }
    Ok(())
}

/// The publish check (ADR 0050 point 6) of `rec` for `p`: each kept file passes `fetch`'s
/// verification and the pinned CRC-32, and each local header, read again from the host, gives
/// the record's data offset. The rows take that offset from this run's read.
pub fn check(
    r: &dyn Ranges,
    store: &Store,
    p: &Planned,
    rec: &Record,
) -> Result<Checked, CheckFail> {
    let mut rows = Vec::with_capacity(rec.members.len());
    for (e, k) in p.members.iter().zip(&rec.members) {
        check_kept(&store.kept_path(&k.blob), e.size, &k.blob, e.crc32)
            .map_err(CheckFail::Unused)?;
    }
    for (e, k) in p.members.iter().zip(&rec.members) {
        let header = r
            .read(&p.url, e.header_offset, zip::local_header_len(e))
            .map_err(|m| CheckFail::Request(format!("{}: {}: {m}", p.url, e.name)))?;
        let m = zip::member(&header, e, &p.eocd).map_err(CheckFail::Unused)?;
        if m.data != k.data {
            return Err(CheckFail::Unused(format!(
                "{}: local header gives data offset {}, the record {}",
                e.name, m.data, k.data
            )));
        }
        let method = match m.method {
            Method::Stored => 0,
            Method::Deflate => 8,
        };
        rows.push(Row {
            blob: k.blob.clone(),
            size: e.size,
            url: format!(
                "{}#zip={};data={};csize={};method={method}",
                p.url, m.name, m.data, m.csize
            ),
        });
    }
    Ok(Checked { rows })
}
