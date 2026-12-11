//! The memory charging path of jpdf-cli under a fake gauge (ADR 0017 task 5; #514;
//! specs/core/runtime-memory.md, Tests). Each test installs its own gauge in its thread's meter
//! (`crate::mem::meter`), so the soft-cap boundary is exact and no other test's reservation is
//! seen.

use std::ffi::OsString;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_engine::EngineError;
use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};

use crate::{Failure, mem, report};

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

/// A file of `chunks` chunks (the last one partial) whose open reads every chunk: a one-page
/// file without `startxref`, so the rebuild scan reads it all (specs/core/rebuild.md), padded
/// by a comment after the header.
fn scanned_file(chunks: usize) -> Vec<u8> {
    let mut file = jpdf_testgen::HEADER.to_vec();
    file.push(b'%');
    file.resize(
        jpdf_engine::CHUNK
            .saturating_mul(chunks.saturating_sub(1))
            .saturating_add(1),
        b'x',
    );
    file.push(b'\n');
    for (num, body) in jpdf_testgen::page_tree(1).iter().enumerate() {
        file.extend_from_slice(format!("{} 0 obj\n", num.saturating_add(1)).as_bytes());
        file.extend_from_slice(body);
        file.extend_from_slice(b"\nendobj\n");
    }
    file.extend_from_slice(b"trailer\n<< /Root 1 0 R >>\n");
    file
}

/// The supply loop's result on `file` read from memory, with a failure as its message.
fn opened(file: &[u8]) -> Result<usize, String> {
    let path = std::path::Path::new("mem.pdf");
    crate::supply::open(
        path,
        &mut io::Cursor::new(file),
        file.len(),
        &jpdf_engine::Limits::default(),
    )
    .map(|doc| doc.page_count())
    .map_err(|f| f.message.into_owned())
}

/// One checkpoint per chunk read (P8: the supply's copy is charged): a file the open reads
/// whole gives as many gauge reads as it has chunks, and 20 more chunks give 20 more.
#[test]
fn reading_checkpoints_every_chunk() {
    let gauge = fake();
    let reads = |chunks: usize| {
        gauge.unlimited();
        assert_eq!(opened(&scanned_file(chunks)), Ok(1), "{chunks} chunks");
        gauge.reads()
    };
    assert_eq!(reads(3), 3);
    assert_eq!(reads(23) - reads(3), 20);
}

/// Each chunk read refused in turn, alone: the memory limit, ending at that read.
#[test]
fn a_refusal_at_any_chunk_read_is_the_memory_limit() {
    let gauge = fake();
    let file = scanned_file(5);
    for k in 0..5 {
        gauge.refuse(k);
        assert_eq!(opened(&file), Err(mem::MEMORY.to_owned()), "read {k}");
        assert_eq!(gauge.reads(), k + 1, "read {k}");
    }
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
        crate::start(
            ["info", "/nonexistent-jpdf-801/x.pdf"].map(OsString::from),
            &mut Vec::new(),
        )
        .map_err(|f| (f.code, f.message.into_owned()))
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
        crate::start(
            ["info", "/nonexistent-jpdf-801/x.pdf"].map(OsString::from),
            &mut Vec::new(),
        ),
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
            .map_err(|f| f.message.into_owned())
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

/// What a failure shows: its exit code and text.
fn shown(f: Failure) -> (u8, String) {
    (f.code, f.message.into_owned())
}

/// The memory failure, as `shown` gives it.
fn memory() -> (u8, String) {
    (2, mem::MEMORY.to_owned())
}

/// `parse_args`' failure for `args` (split at spaces).
fn parse_failure(args: &str) -> Failure {
    let args: Vec<OsString> = args.split(' ').map(OsString::from).collect();
    match crate::parse_args(&args) {
        Err(f) => f,
        Ok(inv) => panic!("{args:?} parsed: {inv:?}"),
    }
}

/// One message builder: what it shows with room, and the gauge read its one charge is.
struct Built {
    name: &'static str,
    build: Box<dyn Fn() -> Failure>,
    want: (u8, String),
}

fn built(name: &'static str, build: impl Fn() -> Failure + 'static, code: u8, text: &str) -> Built {
    Built {
        name,
        build: Box::new(build),
        want: (code, text.to_owned()),
    }
}

/// Every message built from values (specs/core/runtime-memory.md item 4, #802): with no limit
/// it is its text and one gauge read (its one charge, exactly its length); with exactly its
/// length of room it is the same text; with one byte less, or that read refused, it is the
/// memory failure, exit 2, and the run ends at that read.
#[test]
fn every_message_needs_its_length_exactly() {
    let gauge = fake();
    let dir = std::env::temp_dir();
    let missing = std::path::PathBuf::from("/nonexistent-jpdf-802/x.pdf");
    let missing_text = match std::fs::metadata(&missing) {
        Err(e) => format!("cannot read {missing:?}: {e}"),
        Ok(_) => panic!("{missing:?} exists"),
    };
    let usage = crate::USAGE;
    let cases = vec![
        built(
            "unknown command",
            || parse_failure("nope a.pdf"),
            2,
            &format!("unknown command \"nope\"; {usage}"),
        ),
        built(
            "unknown command, flag form",
            || parse_failure("--password=secret a.pdf"),
            2,
            &format!("unknown command \"--password=…\"; {usage}"),
        ),
        built(
            "unknown flag",
            || parse_failure("info a.pdf --pass=secret"),
            2,
            "info: unknown flag \"--pass=…\"",
        ),
        built(
            "unknown flag, no =",
            || parse_failure("info a.pdf --pass"),
            2,
            "info: unknown flag \"--pass\"",
        ),
        built(
            "given twice",
            || parse_failure("info a.pdf --password x --password y"),
            2,
            "--password given twice",
        ),
        built(
            "needs a value",
            || parse_failure("info a.pdf --password"),
            2,
            "--password needs a value",
        ),
        built(
            "unexpected argument",
            || parse_failure("info a.pdf b.pdf"),
            2,
            "unexpected argument \"b.pdf\"",
        ),
        built(
            "missing FILE",
            || parse_failure("info"),
            2,
            "info: missing FILE",
        ),
        built(
            "missing flag",
            || parse_failure("text a.pdf"),
            2,
            "text: missing --page",
        ),
        built(
            "page",
            || parse_failure("text a.pdf --page 0"),
            2,
            "--page: expected a page number >= 1",
        ),
        built(
            "dpi",
            || parse_failure("render a.pdf --page 1 --out o --dpi 0"),
            2,
            "--dpi: expected an integer in 1..=2400",
        ),
        built(
            "rect",
            || parse_failure("redact a.pdf --out o --page 1 --rect 1,2,3"),
            2,
            "--rect: expected x0,y0,x1,y1",
        ),
        built(
            "color",
            || {
                parse_failure(
                    "annotate a.pdf --out o --page 1 --kind highlight --rect 1,2,3,4 --color 1,2",
                )
            },
            2,
            "--color: expected R,G,B with each in 0..=255",
        ),
        built(
            "kind",
            || parse_failure("annotate a.pdf --kind ink"),
            2,
            "--kind: only `highlight` is supported",
        ),
        built(
            "save",
            || parse_failure("annotate a.pdf --save full"),
            2,
            "--save: only `incremental` is supported",
        ),
        built(
            "mode",
            || parse_failure("rewrite a.pdf --mode incremental"),
            2,
            "--mode: only `full` is supported",
        ),
        built(
            "not implemented",
            || match crate::run(
                &[
                    "render", "a.pdf", "--page", "1", "--dpi", "72", "--out", "o",
                ]
                .map(OsString::from),
                &mut Vec::new(),
            ) {
                Err(f) => f,
                Ok(()) => panic!("render ran"),
            },
            3,
            "not implemented: render",
        ),
        built(
            "engine error",
            || {
                Failure::from(EngineError::Malformed {
                    what: "bad xref",
                    offset: Some(17),
                })
            },
            2,
            "malformed PDF: bad xref at byte 17",
        ),
        built(
            "engine Unsupported",
            || Failure::from(EngineError::Unsupported("JBIG2")),
            3,
            "not implemented: JBIG2",
        ),
        built(
            "not a regular file",
            move || match crate::check_metadata(
                &dir,
                &std::fs::metadata(&dir).expect("temp dir"),
                1,
            ) {
                Err(f) => f,
                Ok(n) => panic!("accepted a directory: {n}"),
            },
            2,
            &format!("cannot read {:?}: not a regular file", std::env::temp_dir()),
        ),
        built(
            "cannot read",
            move || match crate::open_file(&missing, 1) {
                Err(f) => f,
                Ok((_, n)) => panic!("opened {n} bytes"),
            },
            2,
            &missing_text,
        ),
        built(
            "cap variable",
            || match mem::cap_bytes(Some("1".as_ref())) {
                Err(f) => f,
                Ok(n) => panic!("cap {n}"),
            },
            2,
            "JPDF_MEM_CAP_MIB: expected a whole number of MiB, at least 129",
        ),
        built(
            "report variable",
            || match mem::report_on(Some("2".as_ref())) {
                Err(f) => f,
                Ok(on) => panic!("report {on}"),
            },
            2,
            "JPDF_MEM_REPORT: expected 1",
        ),
        built(
            "gauge installed twice",
            || mem::already_installed(jpdf_mem::AlreadyInstalled),
            2,
            "memory gauge already installed",
        ),
    ];
    let cases: Vec<Built> = cases.into_iter().chain(unix_cases()).collect();
    assert_eq!(cases.len(), if cfg!(unix) { 26 } else { 24 });
    for case in &cases {
        let name = case.name;
        let len = case.want.1.len();
        gauge.unlimited();
        assert_eq!(shown((case.build)()), case.want, "{name}");
        assert_eq!(gauge.reads(), 1, "{name}: one charge");
        gauge.limit(0, len);
        assert_eq!(
            shown((case.build)()),
            case.want,
            "{name}: exactly its length"
        );
        gauge.limit(0, len - 1);
        assert_eq!(shown((case.build)()), memory(), "{name}: one byte less");
        assert_eq!(gauge.reads(), 1, "{name}");
        gauge.refuse(0);
        assert_eq!(shown((case.build)()), memory(), "{name}: refused");
    }
}

/// The message of a file that shrank after its size was read is built through the meter too:
/// its one charge is the gauge read after the chunk read's checkpoint, and needs exactly its
/// length (specs/cli/jpdf-cli.md, Errors).
#[test]
fn the_shrank_message_needs_its_length_exactly() {
    let gauge = fake();
    let file = jpdf_testgen::minimal_pdf(1);
    let short = file.get(..file.len() - 1).expect("non-empty");
    let run = || {
        crate::supply::open(
            "x.pdf".as_ref(),
            &mut io::Cursor::new(short),
            file.len(),
            &jpdf_engine::Limits::default(),
        )
        .map(|doc| doc.page_count())
        .map_err(shown)
    };
    let want = (
        2,
        "cannot read \"x.pdf\": the file shrank while it was read".to_owned(),
    );
    gauge.unlimited();
    assert_eq!(run(), Err(want.clone()));
    assert_eq!(
        gauge.reads(),
        2,
        "the checkpoint, then the message's charge"
    );
    gauge.limit(1, want.1.len());
    assert_eq!(run(), Err(want.clone()));
    gauge.limit(1, want.1.len() - 1);
    assert_eq!(run(), Err(memory()));
    assert_eq!(gauge.reads(), 2);
}

/// A `Display` that writes `first` the first time it is formatted and `then` every time after.
struct Shifting {
    calls: std::cell::Cell<usize>,
    first: &'static str,
    then: &'static str,
}

impl std::fmt::Display for Shifting {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let n = self.calls.get();
        self.calls.set(n.saturating_add(1));
        f.write_str(if n == 0 { self.first } else { self.then })
    }
}

/// A text whose second pass comes out longer than its count (a `Display` that changes between
/// calls) grows its buffer through the meter, never past it: "ab" counted, "abcd" written, so
/// the 2-byte buffer grows to 8 (`jpdf-mem`'s minimum), 6 bytes more, read 1. 6 bytes of room
/// pass, 5 are the memory failure; a shorter second pass needs nothing more.
#[test]
fn a_longer_second_pass_grows_through_the_meter() {
    let gauge = fake();
    let text = |first, then| {
        let d = Shifting {
            calls: std::cell::Cell::new(0),
            first,
            then,
        };
        mem::text(format_args!("{d}")).map_err(shown)
    };
    gauge.unlimited();
    assert_eq!(text("ab", "abcd"), Ok("abcd".to_owned()));
    assert_eq!(gauge.reads(), 2);
    gauge.limit(1, 6);
    assert_eq!(text("ab", "abcd"), Ok("abcd".to_owned()));
    gauge.limit(1, 5);
    assert_eq!(text("ab", "abcd"), Err(memory()));
    gauge.unlimited();
    assert_eq!(text("abcd", "ab"), Ok("ab".to_owned()));
    assert_eq!(gauge.reads(), 1);
}

/// A writer that fails every write.
struct Broken;

impl io::Write for Broken {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("broken pipe for the test"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// A one-page PDF in a fresh temp file, for runs that reach the output.
fn one_page_pdf(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("jpdf-cli-mem-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    let path = dir.join(name);
    std::fs::write(&path, jpdf_testgen::minimal_pdf(1)).expect("write the PDF");
    path
}

/// `info`'s output-write failure is built through the meter too: its charge is the run's last
/// gauge read, which needs exactly the message's length.
#[test]
fn the_write_failure_needs_its_length_exactly() {
    let gauge = fake();
    let path = one_page_pdf("write.pdf");
    let args = ["info".into(), path.clone().into_os_string()];
    let run = || crate::run(&args, &mut Broken).map_err(shown);
    let want = (
        2,
        "cannot write output: broken pipe for the test".to_owned(),
    );
    gauge.unlimited();
    assert_eq!(run(), Err(want.clone()));
    let last = gauge.reads() - 1;
    gauge.limit(last, want.1.len());
    assert_eq!(run(), Err(want.clone()));
    gauge.limit(last, want.1.len() - 1);
    assert_eq!(run(), Err(memory()));
    assert_eq!(gauge.reads(), last + 1);
    let _ = std::fs::remove_file(path);
}

/// What `main` does, with its stdout observable (PR #801 S3.1): a run that succeeds writes the
/// page count and nothing to stderr; a refusal at any gauge read of that run (the argument
/// list, the one chunk read's checkpoint) writes nothing to stdout, exactly
/// `jpdf-cli: limit exceeded: memory` to stderr, and is exit 2; so is a refused message (a
/// missing file's `cannot read`, read 1).
#[test]
fn a_refusal_writes_nothing_to_stdout() {
    let gauge = fake();
    let path = one_page_pdf("main.pdf");
    let main = |file: &std::path::Path| {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let code = crate::finish(
            crate::start(
                [OsString::from("info"), file.as_os_str().to_owned()],
                &mut out,
            ),
            &mut err,
        );
        let text = |b: Vec<u8>| String::from_utf8(b).expect("UTF-8");
        (code, text(out), text(err))
    };
    let refused = (
        2,
        String::new(),
        "jpdf-cli: limit exceeded: memory\n".to_owned(),
    );
    gauge.unlimited();
    assert_eq!(
        main(&path),
        (0, "{\"pages\": 1}\n".to_owned(), String::new())
    );
    let total = gauge.reads();
    assert_eq!(total, 2, "the argument list, the one chunk's checkpoint");
    for k in 0..total {
        gauge.refuse(k);
        assert_eq!(main(&path), refused, "read {k}");
        assert_eq!(gauge.reads(), k + 1, "read {k}");
    }
    let missing = std::path::Path::new("/nonexistent-jpdf-802/x.pdf");
    gauge.refuse(1);
    assert_eq!(main(missing), refused);
    assert_eq!(gauge.reads(), 2);
    let _ = std::fs::remove_file(path);
}

/// `validate_flag`'s lists are checked part by part, with nothing collected, and accept exactly
/// what the collecting check they replace accepted (here as the oracle) over the boundary
/// shapes: one part short, one too many, a trailing comma, an empty text, a bad part at each
/// position.
#[test]
fn the_lists_accept_what_the_collecting_check_did() {
    let rect_before = |t: &str| {
        let parts: Result<Vec<f64>, _> = t.split(',').map(str::parse::<f64>).collect();
        matches!(parts, Ok(p) if p.len() == 4 && p.iter().all(|v| v.is_finite()))
    };
    let color_before = |t: &str| {
        let parts: Result<Vec<u8>, _> = t.split(',').map(str::parse::<u8>).collect();
        matches!(parts, Ok(p) if p.len() == 3)
    };
    let rects = concat!(
        "1,2,3,4 0,0,0,0 -1.5,2e3,3,4 1,2,3 1,2,3,4,5 1,2,3,4, ,1,2,3,4 1,,3,4 inf,2,3,4 ",
        "1,NaN,3,4 1,2,-inf,4 1,2,3,x 1,2,3,1e999 1;2;3;4 , ,,,"
    );
    let colors = concat!(
        "0,0,0 255,255,255 1,2 1,2,3,4 1,2,3, 256,0,0 0,256,0 0,0,256 -1,0,0 x,0,0 0,0,x  ",
        ",0,0 1,,3 ,, 1.0,2,3"
    );
    let mut checked = 0;
    for (flag, texts, before) in [
        ("rect", rects, &rect_before as &dyn Fn(&str) -> bool),
        ("color", colors, &color_before),
    ] {
        for t in texts.split(' ').chain([""]) {
            let now = crate::validate_flag(flag, t.as_ref()).is_ok();
            assert_eq!(now, before(t), "--{flag} {t:?}");
            checked += 1;
        }
    }
    assert_eq!(checked, 34);
    assert!(rect_before("1,2,3,4") && color_before("0,0,0"));
}

/// The message cases of `every_message_needs_its_length_exactly` that need an argument that is
/// not UTF-8 (Unix bytes).
#[cfg(unix)]
fn unix_cases() -> Vec<Built> {
    use std::os::unix::ffi::OsStringExt;
    let parse_bytes = |args: [&[u8]; 3]| {
        let args = args.map(|a| OsString::from_vec(a.to_vec()));
        match crate::parse_args(&args) {
            Err(f) => f,
            Ok(inv) => panic!("parsed: {inv:?}"),
        }
    };
    vec![
        built(
            "flag not UTF-8",
            move || parse_bytes([b"info", b"a.pdf", b"--b\xffd=v\xff"]),
            2,
            "flag \"--b\\xFFd=…\" is not valid UTF-8",
        ),
        built(
            "value not UTF-8",
            move || parse_bytes([b"text", b"--page", b"\xff"]),
            2,
            "--page: not valid UTF-8",
        ),
    ]
}

/// Elsewhere an `OsString` can't be built from arbitrary bytes: no such cases.
#[cfg(not(unix))]
fn unix_cases() -> Vec<Built> {
    Vec::new()
}
