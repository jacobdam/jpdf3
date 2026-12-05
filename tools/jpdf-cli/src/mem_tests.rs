//! The memory charging path of jpdf-cli under a fake gauge (ADR 0017 task 5; #514;
//! specs/core/runtime-memory.md, Tests). Each test installs its own gauge in its thread's meter
//! (`crate::mem::meter`), so the soft-cap boundary is exact and no other test's reservation is
//! seen.

use std::ffi::OsString;
use std::io::{self, Read};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_engine::EngineError;
use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};

use crate::{Capped, Failure, mem, read_capped, report};

/// A soft cap of 2^30 bytes (it fits a 32-bit `usize`). `reads` counts the calls of `counted`, one per check (a helper's
/// admission, a checkpoint). At read `at` (0-based) the gauge counts all but `left` bytes of
/// the soft cap, so that check passes exactly when it asks for at most `left`; every other read
/// counts nothing. `left == REFUSED` at read `at` counts every byte of the address space, so
/// that check fails whatever it asks for (a checkpoint too).
struct Fake {
    reads: AtomicUsize,
    at: AtomicUsize,
    left: AtomicUsize,
}

const SOFT: usize = 1 << 30;

const REFUSED: usize = usize::MAX;

impl Gauge for Fake {
    fn counted(&self) -> usize {
        let n = self.reads.fetch_add(1, SeqCst);
        if n != self.at.load(SeqCst) {
            0
        } else if self.left.load(SeqCst) == REFUSED {
            usize::MAX
        } else {
            SOFT.saturating_sub(self.left.load(SeqCst))
        }
    }

    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN.saturating_add(SOFT)
    }
}

impl Fake {
    /// Read `at` has `left` bytes of room (`usize::MAX` reads: none limited), reads reset.
    fn limit(&self, at: usize, left: usize) {
        self.at.store(at, SeqCst);
        self.left.store(left, SeqCst);
        self.reads.store(0, SeqCst);
    }

    /// Read `at` is refused, reads reset.
    fn refuse(&self, at: usize) {
        self.limit(at, REFUSED);
    }

    /// Nothing limited, reads reset.
    fn unlimited(&self) {
        self.limit(usize::MAX, 0);
    }

    fn reads(&self) -> usize {
        self.reads.load(SeqCst)
    }
}

/// Installs a fresh fake gauge in this test thread's meter.
fn fake() -> &'static Fake {
    let gauge: &'static Fake = Box::leak(Box::new(Fake {
        reads: AtomicUsize::new(0),
        at: AtomicUsize::new(usize::MAX),
        left: AtomicUsize::new(0),
    }));
    crate::mem::meter()
        .install(gauge)
        .expect("one gauge per test thread");
    gauge
}

/// The result of `read_capped`, with a failure as its message.
fn read(reader: impl Read, expected: usize, max: usize) -> Result<usize, String> {
    match read_capped(reader, expected, max) {
        Ok(bytes) => Ok(bytes.len()),
        Err(Capped::Fail(f)) => Err(f.message),
        Err(Capped::Io(e)) => panic!("unexpected I/O error {e}"),
    }
}

/// Gives one byte per `read` call.
struct Trickle(usize);

impl Read for Trickle {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match (self.0, buf.first_mut()) {
            (0, _) | (_, None) => Ok(0),
            (_, Some(b)) => {
                *b = 7;
                self.0 = self.0.saturating_sub(1);
                Ok(1)
            }
        }
    }
}

/// The buffer is reserved at the metadata size plus one, charged first: 100 bytes of a file
/// whose metadata said 100 need 101 bytes of room, and 100 is `limit exceeded: memory`. The
/// reads are that admission, then one checkpoint per `read` call (the 100 bytes, then the end).
#[test]
fn the_file_buffer_needs_its_size_exactly() {
    let gauge = fake();
    let data = [7u8; 100];
    gauge.unlimited();
    assert_eq!(read(&data[..], 100, 1000), Ok(100));
    assert_eq!(gauge.reads(), 3);
    gauge.limit(0, 101);
    assert_eq!(read(&data[..], 100, 1000), Ok(100));
    gauge.limit(0, 100);
    assert_eq!(read(&data[..], 100, 1000), Err(mem::MEMORY.to_owned()));
    assert_eq!(gauge.reads(), 1, "the refusal ends the read");
}

/// A source longer than its metadata said grows the buffer through the meter: metadata 0, 100
/// bytes read, so the 1-byte buffer grows to 100 (99 bytes more), read 2, after the first
/// read's checkpoint. 99 bytes of room pass, 98 are the memory limit.
#[test]
fn a_growing_file_needs_its_growth_exactly() {
    let gauge = fake();
    let data = [7u8; 100];
    gauge.unlimited();
    assert_eq!(read(&data[..], 0, 1000), Ok(100));
    assert_eq!(gauge.reads(), 4);
    gauge.limit(2, 99);
    assert_eq!(read(&data[..], 0, 1000), Ok(100));
    gauge.limit(2, 98);
    assert_eq!(read(&data[..], 0, 1000), Err(mem::MEMORY.to_owned()));
    assert_eq!(gauge.reads(), 3);
}

/// Each read refused in turn, alone, for a file that keeps its size and one that grows: the
/// memory limit, ending at that read.
#[test]
fn a_refusal_at_any_read_of_the_file_is_the_memory_limit() {
    let gauge = fake();
    let data = [7u8; 100];
    for (expected, total) in [(100, 3), (0, 4)] {
        for k in 0..total {
            gauge.refuse(k);
            assert_eq!(
                read(&data[..], expected, 1000),
                Err(mem::MEMORY.to_owned()),
                "expected {expected}, read {k}"
            );
            assert_eq!(gauge.reads(), k + 1, "expected {expected}, read {k}");
        }
    }
}

/// One checkpoint per `read` call: 2000 more one-byte reads give 2000 more checkpoints.
#[test]
fn reading_checkpoints_every_call() {
    let gauge = fake();
    let reads = |n: usize| {
        gauge.unlimited();
        assert_eq!(read(Trickle(n), n, n), Ok(n));
        gauge.reads()
    };
    assert_eq!(reads(2010) - reads(10), 2000);
}

/// The argument list, through `start` (what `main` runs): 2 arguments need exactly 2 × 24 bytes
/// of room (the iterator's exact size is reserved up front), and one byte less is the memory
/// limit, which comes before any file is looked at; with the room, the run goes on to the file
/// (missing here) and fails on it instead.
#[test]
fn the_argument_list_needs_its_size_exactly() {
    assert_eq!(size_of::<OsString>(), 24);
    let gauge = fake();
    let run = || {
        crate::start(["info", "/nonexistent-jpdf-801/x.pdf"].map(OsString::from))
            .map_err(|f| (f.code, f.message))
    };
    gauge.limit(0, 48);
    match run() {
        Err((2, m)) => assert!(m.starts_with("cannot read "), "{m}"),
        other => panic!("expected the missing file, got {other:?}"),
    }
    gauge.limit(0, 47);
    assert_eq!(run(), Err((2, mem::MEMORY.to_owned())));
    assert_eq!(gauge.reads(), 1);
    // What `main` does with it: the one stderr line and exit 2.
    gauge.limit(0, 47);
    let mut err = Vec::new();
    let code = crate::finish(
        crate::start(["info", "/nonexistent-jpdf-801/x.pdf"].map(OsString::from)),
        &mut err,
    );
    assert_eq!(
        (code, String::from_utf8(err).expect("UTF-8")),
        (2, "jpdf-cli: limit exceeded: memory\n".to_owned())
    );
    let mut err = Vec::new();
    assert_eq!(crate::finish(Ok(()), &mut err), 0);
    assert!(err.is_empty());
}

/// The size limit comes before a growth for bytes past it: metadata 50, limit 100, so the
/// 51-byte buffer must grow for a longer source. 101 bytes are `limit exceeded: file size`
/// even with that growth refused (read 2), and no growth is charged; exactly 100 bytes need
/// the growth and are the memory limit when it is refused.
#[test]
fn the_size_limit_comes_before_the_growth() {
    let gauge = fake();
    gauge.refuse(2);
    assert_eq!(
        read(&[7u8; 101][..], 50, 100),
        Err("limit exceeded: file size".to_owned())
    );
    assert_eq!(
        gauge.reads(),
        2,
        "the admission and one checkpoint, no growth"
    );
    gauge.refuse(2);
    assert_eq!(read(&[7u8; 100][..], 50, 100), Err(mem::MEMORY.to_owned()));
    gauge.unlimited();
    assert_eq!(read(&[7u8; 100][..], 50, 100), Ok(100));
}

/// A memory limit from the engine (jpdf-syntax's or jpdf-cos', passed through unchanged) is
/// exit 2 with `jpdf-cli: limit exceeded: memory`, as is the CLI's own refusal.
#[test]
fn the_memory_limit_is_exit_2() {
    for f in [
        Failure::from(EngineError::LimitExceeded("memory")),
        Failure::usage(mem::MEMORY),
    ] {
        let mut out = Vec::new();
        report(&mut out, &f).expect("writes");
        assert_eq!(
            (f.code, String::from_utf8(out).expect("UTF-8")),
            (2, "jpdf-cli: limit exceeded: memory\n".to_owned())
        );
    }
}

/// `parse_args` records flags in a `u32` bit set (no allocation): every command fits it, each
/// flag has its own bit, and a flag given twice or a missing required one is still caught.
#[test]
fn every_command_fits_the_flag_bit_set() {
    for cmd in crate::COMMANDS {
        let n = cmd.required.len() + cmd.optional.len();
        assert!(n <= crate::MAX_FLAGS, "{}", cmd.name);
        let bits: u32 = (0..n).map(crate::flag_bit).fold(0, |a, b| a | b);
        assert_eq!(bits.count_ones() as usize, n, "{}", cmd.name);
    }
    assert_eq!(crate::flag_bit(31), 1 << 31);
    assert_eq!(crate::flag_bit(32), 0);
    let parse = |args: &[&str]| {
        let args: Vec<OsString> = args.iter().map(OsString::from).collect();
        crate::parse_args(&args)
            .map(|i| (i.command, i.file.to_path_buf()))
            .map_err(|f| f.message)
    };
    assert_eq!(
        parse(&["text", "a.pdf", "--page", "1"]),
        Ok(("text", std::path::PathBuf::from("a.pdf")))
    );
    assert_eq!(
        parse(&["info", "a.pdf", "--password", "x", "--password", "y"]),
        Err("--password given twice".to_owned())
    );
    assert_eq!(
        parse(&[
            "render",
            "a.pdf",
            "--page",
            "1",
            "--out",
            "o",
            "--password",
            "p"
        ]),
        Err("render: missing --dpi".to_owned())
    );
}
