//! jpdf-cli's global allocator and the environment that sets it up: `JPDF_MEM_CAP_MIB` and
//! `JPDF_MEM_REPORT` (ADR 0017 §1, §4 and Verification, task 7). Spec: specs/core/allocator.md
//! and specs/cli/jpdf-cli.md, Environment.
#![forbid(unsafe_code)]

use std::ffi::OsStr;
use std::fs::{DirBuilder, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use jpdf_testgen::{HEADER, Revision, page_tree, write_revision};

const CAP: &str = "JPDF_MEM_CAP_MIB";
const REPORT: &str = "JPDF_MEM_REPORT";
const MIB: usize = 1 << 20;
/// `H`, 1536 MiB, as a literal (jpdf-alloc's `HARD_CAP`).
const H: usize = 1_610_612_736;
const BAD_CAP: &str = "jpdf-cli: JPDF_MEM_CAP_MIB: expected a whole number of MiB, at least 129\n";

/// `jpdf-cli info FILE` with exactly the given memory variables set (both removed otherwise).
fn info(file: &Path, env: &[(&str, &OsStr)]) -> io::Result<Output> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_jpdf-cli"));
    cmd.arg("info").arg(file).env_remove(CAP).env_remove(REPORT);
    for (k, v) in env {
        cmd.env(k, v);
    }
    cmd.output()
}

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A fresh directory of this test's own under Cargo's per-target temporary directory (not the
/// shared system one) and a file path in it. `DirBuilder::create` fails if the directory
/// already exists, so nothing here writes into or removes another directory, and the file is
/// created with `create_new`. Both are removed when dropped.
struct Scratch {
    dir: PathBuf,
    path: PathBuf,
}

impl Scratch {
    /// The directory, created; `path` is not created.
    fn new() -> io::Result<Self> {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
            .join(format!("jpdf-cli-memory-{}-{n}", std::process::id()));
        DirBuilder::new().create(&dir)?;
        let path = dir.join("file.pdf");
        Ok(Self { dir, path })
    }
}

impl std::ops::Deref for Scratch {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
        let _ = std::fs::remove_dir(&self.dir);
    }
}

/// A valid one-page file of more than 2 MiB whose open reads every byte of it: the catalog
/// dictionary holds a 2 MiB comment line, so the lexer reads through it and the CLI supplies
/// each of its chunks (specs/cli/jpdf-cli.md, Reading FILE).
fn big_pdf() -> io::Result<Scratch> {
    let mut catalog = b"<< /Type /Catalog %".to_vec();
    catalog.resize(2 * MIB, b'x');
    catalog.extend_from_slice(b"\n/Pages 2 0 R >>");
    let mut objs = page_tree(1);
    objs[0] = catalog;
    written(&objs, b"")
}

/// A valid one-page file of 192 MiB whose open reads only its last chunks: a comment line after
/// the header holds a 192 MiB hole (sparse on disk, read as zero bytes), and the objects, their
/// table and `startxref` follow it. No read of the open reaches the comment (the objects are
/// found through the table), so its chunks are read only by the read-ahead, which stops at the
/// 64 MiB floor (specs/cli/jpdf-cli.md, Reading FILE step 4).
fn unread_pdf() -> io::Result<Scratch> {
    let mut head = HEADER.to_vec();
    head.extend_from_slice(b"%");
    let tail_at = head.len() + 192 * MIB;
    let mut tail = b"\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in page_tree(1).iter().enumerate() {
        offsets.push(tail_at + tail.len());
        tail.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        tail.extend_from_slice(body);
        tail.extend_from_slice(b"\nendobj\n");
    }
    let xref_at = tail_at + tail.len();
    tail.extend_from_slice(b"xref\n0 4\n0000000000 65535 f\r\n");
    for o in offsets {
        tail.extend_from_slice(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    tail.extend_from_slice(
        format!("trailer\n<< /Size 4 /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
    );
    let file = Scratch::new()?;
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&*file)?;
    f.write_all(&head)?;
    f.set_len(u64::try_from(tail_at).unwrap())?;
    f.seek(SeekFrom::Start(u64::try_from(tail_at).unwrap()))?;
    f.write_all(&tail)?;
    Ok(file)
}

/// `HEADER`, `lead`, then `objs` numbered from 1 with their table, in a new scratch file.
fn written(objs: &[Vec<u8>], lead: &[u8]) -> io::Result<Scratch> {
    let mut bytes = HEADER.to_vec();
    bytes.extend_from_slice(lead);
    let objs: Vec<&[u8]> = objs.iter().map(Vec::as_slice).collect();
    write_revision(
        &mut bytes,
        &Revision {
            first_num: 1,
            objects: &objs,
            size: 4,
            prev: None,
            trailer_extra: b"",
        },
    );
    let file = Scratch::new()?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&*file)?
        .write_all(&bytes)?;
    Ok(file)
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// The report line's fields: (peak, cap), after checking its shape. On Linux it ends with a
/// `VmPeak` in kB that covers the counted peak (the heap is part of the address space), so a
/// report that can't read it, or reads a number below the counted peak, fails.
fn report_fields(line: &str) -> Option<(usize, usize)> {
    let rest = line.strip_prefix("jpdf-cli: memory: peak ")?;
    let (peak, rest) = rest.split_once(" bytes, cap ")?;
    let (cap, rest) = rest.split_once(" bytes")?;
    let peak: usize = peak.parse().ok()?;
    let vm_ok = if cfg!(target_os = "linux") {
        rest.strip_prefix(", VmPeak ")
            .and_then(|r| r.strip_suffix(" kB"))
            .and_then(|k| k.parse::<usize>().ok())
            .and_then(|k| k.checked_mul(1024))
            .is_some_and(|bytes| bytes >= peak && bytes > 0)
    } else {
        rest.is_empty()
    };
    vm_ok.then_some(())?;
    Some((peak, cap.parse().ok()?))
}

/// With the report on, a run prints its counted peak and the cap `H` on one stderr line; the
/// peak covers the 2 MiB the open reads (its chunks, held in the store) and stays under the
/// cap. With the report off, nothing.
#[test]
fn the_report_shows_the_counted_peak_and_the_cap() -> io::Result<()> {
    let f = big_pdf()?;
    let size = usize::try_from(std::fs::metadata(&*f)?.len()).unwrap();
    let o = info(&f, &[(REPORT, OsStr::new("1"))])?;
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(text(&o.stdout), "{\"pages\": 1}\n");
    let err = text(&o.stderr);
    let line = err.strip_suffix('\n').unwrap();
    assert!(!line.contains('\n'), "one line: {err:?}");
    let (peak, cap) = report_fields(line).unwrap();
    assert_eq!(cap, H);
    assert!(peak > size && peak < H, "{peak} for a {size}-byte file");

    let o = info(&f, &[])?;
    assert_eq!(o.status.code(), Some(0));
    assert_eq!(text(&o.stderr), "", "no report unless asked for");
    Ok(())
}

/// The chunks the open never reads are never read into memory past the read-ahead (#1260; ADR
/// 0045 point 11): `unread_pdf`'s 192 MiB comment is held only up to the 64 MiB floor, so the
/// counted peak stays under 80 MiB, where reading the file whole held more than its size
/// (`the_report_shows_the_counted_peak_and_the_cap`).
#[test]
fn unread_chunks_are_not_held() -> io::Result<()> {
    let f = unread_pdf()?;
    let size = usize::try_from(std::fs::metadata(&*f)?.len()).unwrap();
    assert!(size > 192 * MIB);
    let o = info(&f, &[(REPORT, OsStr::new("1"))])?;
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(text(&o.stdout), "{\"pages\": 1}\n");
    let err = text(&o.stderr);
    let (peak, _) = report_fields(err.strip_suffix('\n').unwrap()).unwrap();
    assert!(
        peak > 64 * MIB && peak < 80 * MIB,
        "{peak} for a {size}-byte file read at its end and to the floor"
    );
    Ok(())
}

/// `JPDF_MEM_CAP_MIB` as the allocator sees it (the report's cap): exactly `H` is `H`, any
/// value above it is clamped to `H`, a value below it is taken, the lowest value (129) passes.
#[test]
fn the_cap_variable_lowers_and_never_raises() -> io::Result<()> {
    let f = big_pdf()?;
    let cases = [
        ("1536", H),
        ("1537", H),
        ("4096", H),
        ("99999999999999999999999999", H),
        ("1535", H - MIB),
        ("0160", 160 * MIB),
        ("129", 129 * MIB),
    ];
    for (value, want) in cases {
        let o = info(&f, &[(CAP, OsStr::new(value)), (REPORT, OsStr::new("1"))])?;
        let err = text(&o.stderr);
        let report = err.lines().last().and_then(report_fields);
        assert_eq!(report.map(|(_, cap)| cap), Some(want), "{value}: {err}");
        if value == "129" {
            // `S` is 1 MiB, below the 2 MiB file (the next test).
            assert_eq!(o.status.code(), Some(2), "{value}: {err}");
        } else {
            assert_eq!(o.status.code(), Some(0), "{value}: {err}");
            assert_eq!(text(&o.stdout), "{\"pages\": 1}\n");
        }
    }
    Ok(())
}

/// A lowered cap makes a valid file fail with exit 2 `limit exceeded: memory`, and the report,
/// when asked for, follows the failure line; the same file passes at a cap that leaves room.
#[test]
fn a_lowered_cap_fails_a_valid_file_with_limit_exceeded_memory() -> io::Result<()> {
    let f = big_pdf()?;
    // S = 129 MiB − 128 MiB = 1 MiB, below the 2 MiB file buffer.
    let o = info(&f, &[(CAP, OsStr::new("129"))])?;
    assert_eq!(o.status.code(), Some(2));
    assert_eq!(text(&o.stdout), "");
    assert_eq!(text(&o.stderr), "jpdf-cli: limit exceeded: memory\n");

    let o = info(&f, &[(CAP, OsStr::new("129")), (REPORT, OsStr::new("1"))])?;
    assert_eq!(o.status.code(), Some(2));
    let err = text(&o.stderr);
    let lines: Vec<&str> = err.lines().collect();
    assert_eq!(lines.len(), 2, "{err}");
    assert_eq!(lines[0], "jpdf-cli: limit exceeded: memory");
    let (peak, cap) = report_fields(lines[1]).unwrap();
    assert_eq!(cap, 129 * MIB);
    assert!(
        peak < 2 * MIB,
        "the refused chunk was never held, nor the file whole: {peak}"
    );

    // S = 32 MiB: room for the file.
    let o = info(&f, &[(CAP, OsStr::new("160"))])?;
    assert_eq!(o.status.code(), Some(0), "{}", text(&o.stderr));
    assert_eq!(text(&o.stdout), "{\"pages\": 1}\n");
    Ok(())
}

/// A malformed cap or report value is a usage error before the file is read: the file here
/// doesn't exist, so reading it would print `cannot read` instead. No report follows it.
#[test]
fn a_malformed_variable_is_a_usage_error_before_the_file_is_read() -> io::Result<()> {
    // A path in a fresh directory, never created.
    let missing = Scratch::new()?;
    let mut bad_caps: Vec<&OsStr> = "128 0 1 -1 +200 0x200 200M 200.5 1537x"
        .split(' ')
        .map(OsStr::new)
        .collect();
    bad_caps.extend(["", " 200", "200 ", "\u{661}\u{662}\u{669}"].map(OsStr::new));
    #[cfg(unix)]
    let not_utf8 = {
        use std::os::unix::ffi::OsStrExt;
        OsStr::from_bytes(b"200\xff")
    };
    #[cfg(unix)]
    bad_caps.push(not_utf8);
    for value in bad_caps {
        for report in [None, Some("1")] {
            let mut env = vec![(CAP, value)];
            env.extend(report.map(|r| (REPORT, OsStr::new(r))));
            let o = info(&missing, &env)?;
            assert_eq!(o.status.code(), Some(2), "{value:?}");
            assert_eq!(text(&o.stdout), "");
            assert_eq!(text(&o.stderr), BAD_CAP, "{value:?} {report:?}");
        }
    }
    for value in ["", "0", "01", "true", " 1"] {
        let o = info(&missing, &[(REPORT, OsStr::new(value))])?;
        assert_eq!(o.status.code(), Some(2), "{value:?}");
        assert_eq!(
            text(&o.stderr),
            "jpdf-cli: JPDF_MEM_REPORT: expected 1\n",
            "{value:?}"
        );
    }
    // The near miss: valid values reach the file read.
    let o = info(
        &missing,
        &[(CAP, OsStr::new("129")), (REPORT, OsStr::new("1"))],
    )?;
    let err = text(&o.stderr);
    assert_eq!(o.status.code(), Some(2));
    assert!(err.starts_with("jpdf-cli: cannot read "), "{err}");
    assert_eq!(err.lines().count(), 2, "{err}");
    Ok(())
}
