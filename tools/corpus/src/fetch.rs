//! `fetch`: download a tier with hash checks (specs/tooling/corpus.md, item 6).

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use jpdf_backends::MinizFlate;
use jpdf_traits::{BackendError, DecodeLimits, DecodeStatus, FlateFormat, Inflate};

use crate::manifest::{Entry, Member, Method};
use crate::sha1::{Sha1, hex};

/// Attempts per file.
pub const ATTEMPTS: u32 = 3;
/// Allowed `--jobs` range.
pub const MAX_JOBS: usize = 32;
/// Bytes of curl's stderr kept for the error message.
const MAX_STDERR: u64 = 64 * 1024;

/// How to fetch.
#[derive(Debug, Clone)]
pub struct Options {
    /// The curl program (`curl` on `PATH`; tests pass a stand-in).
    pub curl: PathBuf,
    /// Parallel downloads, 1..=[`MAX_JOBS`].
    pub jobs: usize,
    /// Delay before the second attempt; doubled before the third.
    pub retry_delay: Duration,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            curl: PathBuf::from("curl"),
            jobs: 8,
            retry_delay: Duration::from_secs(1),
        }
    }
}

/// What happened to the rows.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub total: usize,
    /// Already present and verified.
    pub cached: usize,
    /// Downloaded and verified.
    pub downloaded: usize,
    /// `<url>: <problem>` for rows that could not be downloaded.
    pub failed: Vec<String>,
    /// `<url>: <problem>` for rows whose bytes had the wrong size or hash.
    pub integrity: Vec<String>,
}

impl Report {
    /// The judge's infrastructure rule: more than `max(1, total / 100)` rows missing.
    pub fn is_infra_failure(&self) -> bool {
        self.failed.len() > (self.total / 100).max(1)
    }

    /// The process exit code (spec "Errors"): 1 on any integrity failure (checked first),
    /// 75 above the infrastructure threshold, else 0.
    pub fn exit_code(&self) -> u8 {
        if !self.integrity.is_empty() {
            1
        } else if self.is_infra_failure() {
            75
        } else {
            0
        }
    }

    pub fn summary(&self) -> String {
        format!(
            "fetched {}/{} ({} cached, {} failed, {} integrity)",
            self.cached.saturating_add(self.downloaded),
            self.total,
            self.cached,
            self.failed.len(),
            self.integrity.len()
        )
    }
}

enum Outcome {
    Cached,
    Downloaded,
    Failed(String),
    Integrity(String),
}

/// The rows a fetch covers: blob-id order, then the first `limit` rows.
pub fn select(mut entries: Vec<Entry>, limit: Option<usize>) -> Vec<Entry> {
    entries.sort_by(|x, y| x.blob.cmp(&y.blob));
    if let Some(n) = limit {
        entries.truncate(n);
    }
    entries
}

/// Downloads `entries` into `dir/<blob>.pdf` (the directory must exist).
pub fn fetch(entries: &[Entry], dir: &Path, opts: &Options) -> Report {
    let next = AtomicUsize::new(0);
    let report = Mutex::new(Report {
        total: entries.len(),
        ..Report::default()
    });
    let jobs = opts.jobs.clamp(1, MAX_JOBS).min(entries.len().max(1));
    std::thread::scope(|s| {
        for _ in 0..jobs {
            s.spawn(|| {
                while let Some(e) = entries.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let outcome = fetch_one(e, dir, opts);
                    let mut r = report.lock().unwrap_or_else(PoisonError::into_inner);
                    match outcome {
                        Outcome::Cached => r.cached = r.cached.saturating_add(1),
                        Outcome::Downloaded => r.downloaded = r.downloaded.saturating_add(1),
                        Outcome::Failed(m) => r.failed.push(format!("{}: {m}", e.url)),
                        Outcome::Integrity(m) => r.integrity.push(format!("{}: {m}", e.url)),
                    }
                }
            });
        }
    });
    let mut r = report.into_inner().unwrap_or_else(PoisonError::into_inner);
    r.failed.sort();
    r.integrity.sort();
    r
}

/// Whether `path` is a regular file with the size and git blob id of `e` (the check `fetch`
/// makes before keeping a cached file). `cargo xtask nightly` runs only such files.
pub fn is_verified(path: &Path, e: &Entry) -> bool {
    verify(path, e).is_ok()
}

/// Why a file failed [`verify`].
enum VerifyError {
    /// Opening or reading failed (not evidence about the bytes).
    Io(String),
    /// Wrong size or blob id.
    Mismatch(String),
}

/// Streams the file through SHA-1 (fixed buffer), reading at most `size + 1` bytes, and
/// checks its length and git blob id.
fn verify(path: &Path, e: &Entry) -> Result<(), VerifyError> {
    let io = |x: std::io::Error| VerifyError::Io(x.to_string());
    // Only a regular file: a FIFO planted in the cache would block a plain open forever, so
    // the open is non-blocking (where `jpdf_fsio::OPEN_FLAGS` is set) and the opened handle
    // is checked again.
    let not_file = || VerifyError::Io("not a regular file".into());
    if !std::fs::metadata(path).map_err(io)?.is_file() {
        return Err(not_file());
    }
    let file = jpdf_fsio::open_nonblocking(path).map_err(io)?;
    if !file.metadata().map_err(io)?.is_file() {
        return Err(not_file());
    }
    let mut file = file.take(e.size.saturating_add(1));
    let mut h = Sha1::new();
    h.update(format!("blob {}\0", e.size).as_bytes());
    let mut buf = [0u8; 64 * 1024];
    let mut len: u64 = 0;
    loop {
        let n = match file.read(&mut buf) {
            Ok(n) => n,
            Err(x) if x.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(x) => return Err(io(x)),
        };
        if n == 0 {
            break;
        }
        h.update(buf.get(..n).unwrap_or_default());
        len = len.saturating_add(u64::try_from(n).unwrap_or(u64::MAX));
    }
    if len != e.size {
        let got = if len > e.size {
            format!("more than {}", e.size)
        } else {
            len.to_string()
        };
        return Err(VerifyError::Mismatch(format!(
            "size is {got}, expected {}",
            e.size
        )));
    }
    let id = hex(&h.finish());
    if id != e.blob {
        return Err(VerifyError::Mismatch(format!(
            "blob id is {id}, expected {}",
            e.blob
        )));
    }
    Ok(())
}

/// Distinguishes `.part` files of concurrent runs and of calls within one run.
static PART_SEQ: AtomicUsize = AtomicUsize::new(0);

/// Why one download attempt failed.
enum Fail {
    /// Not evidence about the bytes: retried.
    Download(String),
    /// Wrong bytes (size, hash, a broken deflate stream): never retried.
    Integrity(String),
}

fn fetch_one(e: &Entry, dir: &Path, opts: &Options) -> Outcome {
    let dst = dir.join(format!("{}.pdf", e.blob));
    if verify(&dst, e).is_ok() {
        return Outcome::Cached;
    }
    let seq = PART_SEQ.fetch_add(1, Ordering::Relaxed);
    let part = dir.join(format!("{}.{}.{seq}.part", e.blob, std::process::id()));
    let mut delay = opts.retry_delay;
    let mut last = String::new();
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(delay);
            delay = delay.saturating_mul(2);
        }
        let _ = std::fs::remove_file(&part);
        let got = match &e.member {
            None => download_file(opts, e, &part),
            Some(m) => download_member(opts, e, m, &part),
        };
        match got {
            Ok(()) => {}
            Err(Fail::Integrity(m)) => {
                let _ = std::fs::remove_file(&part);
                return Outcome::Integrity(m);
            }
            Err(Fail::Download(m)) => {
                last = m;
                continue;
            }
        }
        return match verify(&part, e) {
            Ok(()) => match std::fs::rename(&part, &dst) {
                Ok(()) => Outcome::Downloaded,
                Err(x) => {
                    let _ = std::fs::remove_file(&part);
                    Outcome::Failed(format!("rename: {x}"))
                }
            },
            Err(VerifyError::Mismatch(m)) => {
                let _ = std::fs::remove_file(&part);
                Outcome::Integrity(m)
            }
            Err(VerifyError::Io(m)) => {
                let _ = std::fs::remove_file(&part);
                Outcome::Failed(format!("reading the download: {m}"))
            }
        };
    }
    let _ = std::fs::remove_file(&part);
    Outcome::Failed(last)
}

/// Creates `part`, which must not exist yet (`create_new`, so a planted file or symlink is
/// never written through).
fn create_part(part: &Path) -> Result<std::fs::File, Fail> {
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(part)
        .map_err(|x| Fail::Download(format!("creating {}: {x}", part.display())))
}

/// A git row: the body goes straight into `part`, at most `size + 1` bytes.
fn download_file(opts: &Options, e: &Entry, part: &Path) -> Result<(), Fail> {
    let mut file = create_part(part)?;
    let req = Request {
        url: e.fetch_url(),
        expected: e.size,
        what: "size",
        range: None,
        head: false,
    };
    run_curl(opts, &req, &mut file).map(drop)
}

/// An archive row (ADR 0023 item 2): one ranged request for the member's `csize` compressed
/// bytes (at most `csize + 1` held in memory), decoded by [`decode_member`], then written to
/// `part`. No zip structure is parsed.
fn download_member(opts: &Options, e: &Entry, m: &Member, part: &Path) -> Result<(), Fail> {
    let req = Request {
        url: e.fetch_url(),
        expected: m.csize,
        what: "compressed size",
        range: Some(m.range()),
        head: false,
    };
    let mut body = body_buffer(m.csize.saturating_add(1))?;
    run_curl(opts, &req, &mut body)?;
    let bytes = decode_member(&MinizFlate, e, m, body).map_err(Fail::Integrity)?;
    let mut file = create_part(part)?;
    file.write_all(&bytes)
        .map_err(|x| Fail::Download(format!("writing {}: {x}", part.display())))
}

/// The buffer for an archive member's body: room for exactly `cap` bytes (`csize + 1`, the
/// copy cap), reserved before the copy, so it never grows past them (a `Vec` grown by the
/// copy would double its capacity, up to 32 MiB for a body at the cap). A refused reservation
/// is a download failure: it says nothing about the bytes.
fn body_buffer(cap: u64) -> Result<Vec<u8>, Fail> {
    let mut body = Vec::new();
    usize::try_from(cap)
        .ok()
        .and_then(|n| body.try_reserve_exact(n).ok())
        .ok_or_else(|| Fail::Download(format!("cannot reserve {cap} bytes for the body")))?;
    Ok(body)
}

/// Turns an archive member's compressed bytes into the file (ADR 0023 item 2), or says why
/// they are wrong (an integrity failure): the body must be exactly `csize` bytes; a stored
/// member must have `csize = size`; a deflated one goes through `inflate` as a raw stream
/// capped at `size` bytes, must end (not truncated) and give exactly `size` bytes. The blob id
/// is checked afterwards, as for any row.
pub fn decode_member(
    inflate: &dyn Inflate,
    e: &Entry,
    m: &Member,
    body: Vec<u8>,
) -> Result<Vec<u8>, String> {
    let got = u64::try_from(body.len()).unwrap_or(u64::MAX);
    if got != m.csize {
        return Err(format!("compressed size is {got}, expected {}", m.csize));
    }
    match m.method {
        Method::Stored if m.csize == e.size => Ok(body),
        Method::Stored => Err(format!(
            "stored member has compressed size {} but size {}",
            m.csize, e.size
        )),
        Method::Deflate => {
            // ≤ 16 MiB (the parser's bound), so it fits `usize`; if not, nothing is decoded.
            let cap = usize::try_from(e.size)
                .map_err(|_| format!("size {} does not fit in memory", e.size))?;
            let limits = DecodeLimits {
                max_output_bytes: cap,
                ..DecodeLimits::default()
            };
            let out = inflate
                .inflate(&body, FlateFormat::Raw, &limits)
                .map_err(|x| match x {
                    BackendError::LimitExceeded("output") => {
                        format!("inflated size is more than {}, expected {}", e.size, e.size)
                    }
                    other => format!("inflate: {other}"),
                })?;
            let len = out.value.len();
            if out.status != DecodeStatus::Complete {
                return Err(format!(
                    "deflate stream is truncated (inflated {len} bytes, expected {})",
                    e.size
                ));
            }
            if u64::try_from(len).ok() != Some(e.size) {
                return Err(format!("inflated size is {len}, expected {}", e.size));
            }
            Ok(out.value)
        }
    }
}

/// Most bytes of response headers `content_length` reads.
const MAX_HEADERS: u64 = 64 * 1024;

/// Runs one request for `build`, retried like a download (up to [`ATTEMPTS`]); a failure
/// about the bytes is not retried.
fn with_retries<T>(opts: &Options, mut f: impl FnMut() -> Result<T, Fail>) -> Result<T, String> {
    let mut delay = opts.retry_delay;
    let mut last = String::new();
    for attempt in 0..ATTEMPTS {
        if attempt > 0 {
            std::thread::sleep(delay);
            delay = delay.saturating_mul(2);
        }
        match f() {
            Ok(v) => return Ok(v),
            Err(Fail::Integrity(m)) => return Err(m),
            Err(Fail::Download(m)) => last = m,
        }
    }
    Err(last)
}

/// Reads exactly `len` (≥ 1) bytes at `start` of the unencoded `url` with one ranged request
/// (`build`'s archive reads, ADR 0023 item 5; specs/tooling/corpus.md item 10). At most
/// `len + 1` bytes are held; a body of another length is an error.
pub fn read_range(opts: &Options, url: &str, start: u64, len: u64) -> Result<Vec<u8>, String> {
    let last = len
        .checked_sub(1)
        .and_then(|n| start.checked_add(n))
        .ok_or_else(|| format!("bad range of {len} bytes at {start}"))?;
    let req = Request {
        url: crate::manifest::encode_url(url),
        expected: len,
        what: "range",
        range: Some(format!("{start}-{last}")),
        head: false,
    };
    let body = with_retries(opts, || {
        let mut body = body_buffer(len.saturating_add(1))?;
        run_curl(opts, &req, &mut body)?;
        Ok(body)
    })?;
    let got = u64::try_from(body.len()).unwrap_or(u64::MAX);
    if got != len {
        return Err(format!("range is {got} bytes, expected {len}"));
    }
    Ok(body)
}

/// The length the host gives for the unencoded `url`: the `Content-Length` of a `HEAD`
/// response (at most 64 KiB of headers), which must appear exactly once.
pub fn content_length(opts: &Options, url: &str) -> Result<u64, String> {
    let req = Request {
        url: crate::manifest::encode_url(url),
        expected: MAX_HEADERS,
        what: "response headers",
        range: None,
        head: true,
    };
    let headers = with_retries(opts, || {
        let mut out = Vec::new();
        run_curl(opts, &req, &mut out)?;
        Ok(out)
    })?;
    let text = String::from_utf8_lossy(&headers);
    let mut lengths = text.lines().filter_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case("content-length")
            .then(|| value.trim())
    });
    match (lengths.next(), lengths.next()) {
        (Some(v), None) => {
            crate::manifest::parse_decimal(v).ok_or_else(|| format!("bad Content-Length {v:?}"))
        }
        (None, _) => Err("no Content-Length in the response".into()),
        (Some(_), Some(_)) => Err("more than one Content-Length in the response".into()),
    }
}

/// One curl run.
struct Request {
    /// The encoded URL (no fragment).
    url: String,
    /// Bytes the body must have: `--max-filesize`, and the copy cap is one more.
    expected: u64,
    /// What `expected` measures, for the overflow message.
    what: &'static str,
    /// `--range` for an archive member.
    range: Option<String>,
    /// `--head`: the response headers are the body (`build`'s archive length).
    head: bool,
}

/// Runs curl with the body on stdout and copies at most `expected + 1` bytes of it into
/// `sink`. curl < 8.4 doesn't enforce `--max-filesize` without a Content-Length; the cap here
/// does. On overflow curl is killed and the result is an integrity failure, like curl's own
/// exit 63; a server that ignores `--range` and sends the whole archive is cut there too.
/// Redirects fail (`--max-redirs 0`, curl exit 47): no source host redirects, and a redirect
/// target's host was never checked. Returns the bytes copied.
fn run_curl(opts: &Options, req: &Request, sink: &mut impl Write) -> Result<u64, Fail> {
    let mut cmd = Command::new(&opts.curl);
    // `-q` must come first: it stops curl from reading a .curlrc.
    cmd.args([
        "-q",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        // Send the path as written: curl would otherwise drop `./` and `../` segments and
        // request another object key than the manifest names.
        "--path-as-is",
        "--max-redirs",
        "0",
        "--connect-timeout",
        "30",
        "--max-time",
        "300",
    ]);
    if req.head {
        // curl compares `--max-filesize` with the length a HEAD response announces (the
        // archive's) and exits 63, so a HEAD request has only the copy cap.
        cmd.arg("--head");
    } else {
        cmd.arg("--max-filesize").arg(req.expected.to_string());
    }
    if let Some(range) = &req.range {
        cmd.arg("--range").arg(range);
    }
    let mut child = cmd
        .arg("--url")
        .arg(&req.url)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|x| Fail::Download(format!("cannot run {}: {x}", opts.curl.display())))?;
    let stderr = child.stderr.take().map(|pipe| {
        std::thread::spawn(move || {
            let mut buf = Vec::new();
            let mut pipe = pipe;
            let _ = (&mut pipe).take(MAX_STDERR).read_to_end(&mut buf);
            // Drain the rest, so a chatty curl never blocks on a full stderr pipe.
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
            buf
        })
    });
    let cap = req.expected.saturating_add(1);
    let copied = match child.stdout.take() {
        Some(out) => std::io::copy(&mut out.take(cap), sink),
        None => Ok(0),
    };
    let overflow = matches!(copied, Ok(n) if n >= cap);
    if overflow {
        // More than expected: stop curl instead of draining the rest.
        let _ = child.kill();
    }
    let status = child.wait();
    let stderr = stderr.and_then(|h| h.join().ok()).unwrap_or_default();
    if overflow {
        // Reported like curl's own exit 63, with the count of bytes that reached the sink.
        let copied = copied.unwrap_or(0);
        return Err(Fail::Integrity(format!(
            "{} is more than {}, expected {} (stopped after {copied} bytes)",
            req.what, req.expected, req.expected
        )));
    }
    let status = status.map_err(|x| Fail::Download(format!("curl: {x}")))?;
    if !status.success() {
        let code = status.code();
        let mut msg = String::from_utf8_lossy(&stderr).trim().to_string();
        msg.truncate(msg.floor_char_boundary(300));
        let msg = format!("curl exit {code:?}: {msg}");
        // 63: the server announced more than `expected` (`--max-filesize`).
        return Err(if code == Some(63) {
            Fail::Integrity(msg)
        } else {
            Fail::Download(msg)
        });
    }
    copied.map_err(|x| Fail::Download(format!("writing the download: {x}")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use jpdf_traits::{CompressionLevel, Deflate};

    fn raw_deflate(bytes: &[u8]) -> Vec<u8> {
        let limits = DecodeLimits::default();
        MinizFlate
            .deflate(bytes, FlateFormat::Raw, CompressionLevel::Default, &limits)
            .unwrap()
    }

    fn entry(size: u64, csize: u64, method: Method) -> (Entry, Member) {
        let m = Member {
            name: "a.pdf".into(),
            data: 30,
            csize,
            method,
        };
        let e = Entry {
            blob: String::new(),
            size,
            url: String::new(),
            member: Some(m.clone()),
        };
        (e, m)
    }

    fn decode(size: u64, csize: u64, method: Method, body: &[u8]) -> Result<Vec<u8>, String> {
        let (e, m) = entry(size, csize, method);
        decode_member(&MinizFlate, &e, &m, body.to_vec())
    }

    /// A body at the copy cap fills the reserved buffer without growing it (R1.1 of PR #936).
    #[test]
    fn the_body_buffer_never_grows_past_the_cap() {
        let cap = crate::manifest::MAX_MEMBER_CSIZE + 1;
        let Ok(mut body) = body_buffer(cap) else {
            panic!("reserve")
        };
        let want = usize::try_from(cap).unwrap();
        assert_eq!(body.capacity(), want);
        let copied = std::io::copy(&mut std::io::repeat(7).take(cap), &mut body).unwrap();
        assert_eq!((copied, body.len(), body.capacity()), (cap, want, want));
    }

    #[test]
    fn stored_members() {
        assert_eq!(decode(3, 3, Method::Stored, b"abc").unwrap(), b"abc");
        let m = decode(4, 3, Method::Stored, b"abc").unwrap_err();
        assert_eq!(m, "stored member has compressed size 3 but size 4");
        let m = decode(3, 4, Method::Stored, b"abc").unwrap_err();
        assert_eq!(m, "compressed size is 3, expected 4");
        let m = decode(3, 3, Method::Stored, b"abcd").unwrap_err();
        assert_eq!(m, "compressed size is 4, expected 3");
    }

    #[test]
    fn deflated_members() {
        let file = b"%PDF-1.7 deflated member, deflated member, deflated member".repeat(9);
        let z = raw_deflate(&file);
        let (size, csize) = (file.len() as u64, z.len() as u64);
        assert_eq!(decode(size, csize, Method::Deflate, &z).unwrap(), file);
        // The body must be exactly `csize` bytes.
        let m = decode(size, csize + 1, Method::Deflate, &z).unwrap_err();
        assert_eq!(
            m,
            format!("compressed size is {csize}, expected {}", csize + 1)
        );
        // One byte more output than `size`: the cap stops it.
        let m = decode(size - 1, csize, Method::Deflate, &z).unwrap_err();
        let want = format!(
            "inflated size is more than {}, expected {}",
            size - 1,
            size - 1
        );
        assert_eq!(m, want);
        // A stream that ends early: truncated, even when its output is the right length.
        let cut = z.get(..z.len() - 1).unwrap();
        let m = decode(size, csize - 1, Method::Deflate, cut).unwrap_err();
        assert!(m.starts_with("deflate stream is truncated"), "{m}");
        // A complete stream with less output than `size`.
        let short = raw_deflate(b"%PDF");
        let m = decode(5, short.len() as u64, Method::Deflate, &short).unwrap_err();
        assert_eq!(m, "inflated size is 4, expected 5");
        // Not deflate at all (block type 3 is reserved).
        let m = decode(5, 1, Method::Deflate, &[0x07]).unwrap_err();
        assert!(m.starts_with("inflate: malformed input"), "{m}");
    }
}
