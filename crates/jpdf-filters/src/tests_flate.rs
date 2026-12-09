//! FlateDecode in the pipeline through a fake `Inflate` (specs/core/filters.md, item 3's
//! FlateDecode, item 4 and Tests): what the stage passes down, what it charges, and each
//! backend result's mapping. tests/flate.rs runs the same stage through the miniz adapter.

use std::cell::RefCell;

use jpdf_syntax::{Dict, Object};
use jpdf_traits::{
    BackendError, DecodeLimits, DecodeStatus, DecodeUsage, Decoded as Inflated, FlateFormat,
    Inflate, Limits,
};

use crate::flate::{BACKEND, CUT_SHORT, INVALID};
use crate::tests::{dict, limits, malformed, name, names};
use crate::{Chain, DecodeBudget, Filter, FilterError, chain};

/// Returns `out` (its bytes in a buffer of capacity `capacity`, with `status`) or its error, and
/// records each call's input, format and output cap.
struct Fake {
    out: Result<(Vec<u8>, usize, DecodeStatus), BackendError>,
    calls: RefCell<Vec<(Vec<u8>, FlateFormat, usize)>>,
}

impl Fake {
    fn new(out: Result<(Vec<u8>, usize, DecodeStatus), BackendError>) -> Self {
        Self {
            out,
            calls: RefCell::new(Vec::new()),
        }
    }

    /// `bytes` decoded completely, in a buffer of exactly their length.
    fn complete(bytes: &[u8]) -> Self {
        Self::new(Ok((bytes.to_vec(), bytes.len(), DecodeStatus::Complete)))
    }

    fn calls(&self) -> Vec<(Vec<u8>, FlateFormat, usize)> {
        self.calls.borrow().clone()
    }
}

impl Inflate for Fake {
    fn inflate(
        &self,
        input: &[u8],
        format: FlateFormat,
        limits: &DecodeLimits,
    ) -> Result<Inflated<Vec<u8>>, BackendError> {
        self.calls
            .borrow_mut()
            .push((input.to_vec(), format, limits.max_output_bytes));
        let (bytes, capacity, status) = self.out.clone()?;
        let mut value = Vec::with_capacity(capacity);
        value.extend_from_slice(&bytes);
        Ok(Inflated {
            value,
            status,
            usage: DecodeUsage::default(),
        })
    }
}

/// `input` through the named filters (with `/DecodeParms` `parms` for every stage, if any) and
/// `inflate`, with `limits`: the output and what the budget has left (also on an error).
fn run(
    filters: &str,
    parms: Option<Dict>,
    input: &[u8],
    inflate: &dyn Inflate,
    limits: &Limits,
) -> (Result<Vec<u8>, FilterError>, u64) {
    let mut entries = vec![("Filter", names(filters))];
    if let Some(p) = parms {
        let n = filters.split_whitespace().count();
        entries.push(("DecodeParms", Object::Array(vec![Object::Dict(p); n])));
    }
    let d = dict(entries);
    let mut budget = DecodeBudget::new(limits);
    let out = chain(&d).and_then(|c| {
        crate::decode(&c, input, limits, &mut budget, inflate).map(|o| o.data.into_owned())
    });
    (out, budget.remaining())
}

/// Integer entries `K=v` as a dictionary.
fn ints(list: &str) -> Dict {
    let mut entries = Vec::new();
    for pair in list.split_whitespace() {
        let (k, v) = pair.split_once('=').unwrap_or((pair, "0"));
        entries.push((k, Object::Integer(v.parse().unwrap_or(0))));
    }
    dict(entries)
}

#[test]
fn the_stage_passes_its_input_and_cap_down_and_charges_the_output() {
    let fake = Fake::complete(b"hello");
    let (out, left) = run("FlateDecode", None, b"zlib", &fake, &limits(100, 1000));
    assert_eq!(out.as_deref(), Ok(&b"hello"[..]));
    assert_eq!(left, 1000 - 5);
    // The zlib framing of §7.4.4.1, and the per-stream limit as the cap.
    assert_eq!(fake.calls(), [(b"zlib".to_vec(), FlateFormat::Zlib, 100)]);
    // After a stage that ran: its output is the input, and the cap is what the budget has left.
    let fake = Fake::complete(b"hello");
    let (out, left) = run(
        "ASCIIHexDecode FlateDecode",
        None,
        b"7A6C>",
        &fake,
        &limits(100, 30),
    );
    assert_eq!(out.as_deref(), Ok(&b"hello"[..]));
    assert_eq!(left, 30 - 2 - 5);
    assert_eq!(fake.calls(), [(b"zl".to_vec(), FlateFormat::Zlib, 28)]);
}

#[test]
fn the_output_is_charged_by_its_length_its_buffer_held_within_the_cap() {
    // Five bytes in a buffer of 40: 5 are charged, and a cap of 40 holds the buffer.
    let fake = Fake::new(Ok((b"hello".to_vec(), 40, DecodeStatus::Complete)));
    let (out, left) = run("FlateDecode", None, b"z", &fake, &limits(40, 1000));
    assert_eq!(out.as_deref(), Ok(&b"hello"[..]));
    assert_eq!(left, 1000 - 5);
    // A buffer one past the cap: refused with the limit that set it, charged its length (#1009).
    let stream = FilterError::LimitExceeded("decoded bytes per stream");
    let document = FilterError::LimitExceeded("decoded bytes per job");
    for (l, want) in [
        (limits(39, 1000), &stream),
        (limits(39, 39), &stream),
        (limits(1000, 39), &document),
    ] {
        let fake = Fake::new(Ok((b"hello".to_vec(), 40, DecodeStatus::Complete)));
        let (out, left) = run("FlateDecode", None, b"z", &fake, &l);
        assert_eq!(out.as_ref(), Err(want), "{l:?}");
        assert_eq!(left, l.max_decoded_bytes_per_job - 5, "{l:?}");
    }
}

#[test]
fn a_truncated_stream_is_refused_whatever_was_decoded() {
    let fake = Fake::new(Ok((b"partial".to_vec(), 7, DecodeStatus::Truncated)));
    let (out, left) = run("FlateDecode", None, b"12345", &fake, &limits(100, 1000));
    assert_eq!(out, Err(malformed(CUT_SHORT, 5)));
    // Charged the 7 bytes decoded before the cut (#1009).
    assert_eq!(left, 1000 - 7);
}

#[test]
fn each_backend_error_maps_to_one_filter_error() {
    let stream = FilterError::LimitExceeded("decoded bytes per stream");
    let document = FilterError::LimitExceeded("decoded bytes per job");
    let cases = [
        (BackendError::Truncated, malformed(CUT_SHORT, 3)),
        (BackendError::Malformed("bad block"), malformed(INVALID, 0)),
        (BackendError::InvalidArgument("x"), malformed(BACKEND, 0)),
        (
            BackendError::Unsupported("preset dictionary"),
            FilterError::Unsupported("preset dictionary"),
        ),
        (
            BackendError::LimitExceeded("memory"),
            FilterError::LimitExceeded("memory"),
        ),
        (BackendError::LimitExceeded("output"), stream.clone()),
    ];
    for (e, want) in cases {
        // Each error is charged the most 3 input bytes decode to, 3 × 1032, within the cap of
        // 10 000, but `Truncated`, which means nothing was decoded, 0 (#1009).
        let charged = if e == BackendError::Truncated {
            0
        } else {
            3096
        };
        let fake = Fake::new(Err(e.clone()));
        let (out, left) = run("FlateDecode", None, b"abc", &fake, &limits(10_000, 100_000));
        assert_eq!(out, Err(want), "{e:?}");
        assert_eq!(left, 100_000 - charged, "{e:?}");
    }
    // The output limit is the document budget's when that set the cap (ties go to the stream).
    for (l, want) in [(limits(100, 99), document), (limits(99, 99), stream)] {
        let fake = Fake::new(Err(BackendError::LimitExceeded("output")));
        let (out, _) = run("FlateDecode", None, b"abc", &fake, &l);
        assert_eq!(out, Err(want), "{l:?}");
    }
}

#[test]
fn a_failed_flate_stage_keeps_the_charges_before_it() {
    let fake = Fake::new(Err(BackendError::Malformed("bad")));
    let (out, left) = run(
        "ASCIIHexDecode FlateDecode",
        None,
        b"4142>",
        &fake,
        &limits(100, 1000),
    );
    assert_eq!(out, Err(malformed(INVALID, 0)));
    // Stage 1's 2 bytes, then the failed stage's bound: 2 × 1032 within its cap of 100 (#1009).
    assert_eq!(left, 1000 - 2 - 100);
}

/// A failed FlateDecode stage is charged its work (#1009): a backend error, which reports no
/// length, the most its input can decode to (1032 bytes per input byte) within the cap; a cut
/// stream or a buffer past the cap its length within the cap. Each error is chosen before the
/// charge.
#[test]
fn a_failed_flate_stage_is_charged_its_work() {
    // One input byte: 1032 under a cap above it, at it, and one below it.
    for (cap, charged) in [(2000, 1032), (1032, 1032), (1031, 1031)] {
        let fake = Fake::new(Err(BackendError::Malformed("bad")));
        let (out, left) = run("FlateDecode", None, b"x", &fake, &limits(cap, 10_000));
        assert_eq!(out, Err(malformed(INVALID, 0)), "{cap}");
        assert_eq!(left, 10_000 - charged, "{cap}");
    }
    let stream = FilterError::LimitExceeded("decoded bytes per stream");
    // The per-stream cap of 100 sets the cap with 150 left; a charge taken first would leave 50
    // and name the document.
    let fake = Fake::new(Err(BackendError::LimitExceeded("output")));
    let (out, left) = run("FlateDecode", None, b"abc", &fake, &limits(100, 150));
    assert_eq!(out, Err(stream.clone()));
    assert_eq!(left, 50);
    // A buffer past the cap: the same order (39 left after the 5 charged would name the
    // document), and a length past the cap is charged the cap.
    let fake = Fake::new(Ok((b"hello".to_vec(), 40, DecodeStatus::Complete)));
    let (out, left) = run("FlateDecode", None, b"z", &fake, &limits(39, 40));
    assert_eq!((out, left), (Err(stream.clone()), 35));
    let fake = Fake::new(Ok((b"hello".to_vec(), 40, DecodeStatus::Complete)));
    let (out, left) = run("FlateDecode", None, b"z", &fake, &limits(3, 1000));
    assert_eq!((out, left), (Err(stream), 1000 - 3));
    // A cut stream whose bytes pass the cap is charged the cap.
    let fake = Fake::new(Ok((b"partial".to_vec(), 7, DecodeStatus::Truncated)));
    let (out, left) = run("FlateDecode", None, b"12345", &fake, &limits(5, 1000));
    assert_eq!((out, left), (Err(malformed(CUT_SHORT, 5)), 1000 - 5));
}

/// A predictor step that fails after counting rows is charged the rows counted (#1009).
#[test]
fn a_failed_predictor_step_is_charged_its_count() {
    // PNG over rows of three bytes: the first row's algorithm byte is 0, the second's 5.
    let fake = Fake::complete(b"\x00\x01\x02\x03\x05\x01\x01\x01");
    let png = ints("Predictor=12 Columns=3");
    let (out, left) = run("FlateDecode", Some(png), b"z", &fake, &limits(100, 1000));
    assert_eq!(
        out,
        Err(malformed("PNG predictor: row algorithm byte above 4", 4))
    );
    assert_eq!(left, 1000 - 8 - 3);
}

#[test]
fn the_predictor_runs_on_the_inflated_bytes() {
    // PNG Up over two rows of three bytes: the second row adds the first.
    let rows = b"\x02\x01\x02\x03\x02\x01\x01\x01";
    let png = ints("Predictor=12 Columns=3");
    let fake = Fake::complete(rows);
    let (out, left) = run(
        "FlateDecode",
        Some(png.clone()),
        b"z",
        &fake,
        &limits(100, 1000),
    );
    assert_eq!(out.as_deref(), Ok(&b"\x01\x02\x03\x02\x03\x04"[..]));
    assert_eq!(left, 1000 - 8 - 6);
    // TIFF 2 over one row of three 8-bit samples.
    let fake = Fake::complete(b"\x01\x01\x01");
    let tiff = ints("Predictor=2 Columns=3");
    let (out, _) = run("FlateDecode", Some(tiff), b"z", &fake, &limits(100, 1000));
    assert_eq!(out.as_deref(), Ok(&b"\x01\x02\x03"[..]));
    // The predictor's cap is taken after FlateDecode's charge: 8 + 6 fits 14, not 13.
    let fake = Fake::complete(rows);
    let (out, _) = run(
        "FlateDecode",
        Some(png.clone()),
        b"z",
        &fake,
        &limits(100, 14),
    );
    assert!(out.is_ok());
    let fake = Fake::complete(rows);
    let (out, left) = run("FlateDecode", Some(png), b"z", &fake, &limits(100, 13));
    assert_eq!(
        out,
        Err(FilterError::LimitExceeded("decoded bytes per job"))
    );
    // The refused predictor step is charged its cap, the 5 left (#1009).
    assert_eq!(left, 0);
}

#[test]
fn parameters_are_read_before_the_backend_runs() {
    // /EarlyChange is checked for FlateDecode too, but changes nothing.
    for (p, want) in [
        (
            "Predictor=3",
            Err(malformed("/Predictor is not 1, 2 or 10 to 15", 0)),
        ),
        ("Colors=0", Err(malformed("/Colors is below 1", 0))),
        (
            "EarlyChange=2",
            Err(malformed("/EarlyChange is not 0 or 1", 0)),
        ),
        ("EarlyChange=0", Ok(b"abc".to_vec())),
        ("EarlyChange=1", Ok(b"abc".to_vec())),
    ] {
        let fake = Fake::complete(b"abc");
        let (out, _) = run(
            "FlateDecode",
            Some(ints(p)),
            b"z",
            &fake,
            &limits(100, 1000),
        );
        assert_eq!(out, want, "{p}");
        assert_eq!(fake.calls().len(), usize::from(want.is_ok()), "{p}");
    }
}

#[test]
fn an_image_filter_after_flate_is_left_in_rest() -> Result<(), FilterError> {
    let d = dict(vec![("Filter", names("FlateDecode DCTDecode"))]);
    let c = chain(&d)?;
    let l = limits(100, 1000);
    let mut budget = DecodeBudget::new(&l);
    let fake = Fake::complete(b"jpeg");
    let out = crate::decode(&c, b"z", &l, &mut budget, &fake)?;
    assert_eq!(&*out.data, b"jpeg");
    assert_eq!(out.rest, c.tail_from(1));
    assert_eq!(
        out.rest.stages().first().map(|s| s.filter),
        Some(Filter::Dct)
    );
    // FlateDecode by its name alone, with no array.
    let d = dict(vec![("Filter", name("FlateDecode"))]);
    let out = crate::decode(&chain(&d)?, b"z", &l, &mut budget, &fake)?;
    assert_eq!((&*out.data, out.rest), (&b"jpeg"[..], Chain::empty()));
    Ok(())
}

/// A signal set at its `at`-th check only (1 is the first); it counts every check.
struct FiresAt {
    at: usize,
    checks: std::sync::atomic::AtomicUsize,
}

impl jpdf_syntax::CancelSignal for FiresAt {
    fn is_set(&self) -> bool {
        let n = self
            .checks
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst)
            .saturating_add(1);
        n == self.at
    }
}

/// The cancel signal at every stage's checkpoint (ADR 0046 point 7; specs/core/cancel.md): a
/// chain of a counted stage (ASCIIHexDecode), FlateDecode and its predictor has three
/// checkpoints, one before each stage reads its cap. A signal set at checkpoint k is
/// `Cancelled` with the charges of the stages before k only, and the backend is called only
/// when its checkpoint passed; a fourth check is never made.
#[test]
fn the_cancel_signal_is_checked_before_every_stage() -> Result<(), FilterError> {
    use std::sync::Arc;
    use std::sync::atomic::Ordering::SeqCst;
    let d = dict(vec![
        ("Filter", names("ASCIIHexDecode FlateDecode")),
        (
            "DecodeParms",
            Object::Array(vec![
                Object::Null,
                Object::Dict(ints("Predictor=2 Columns=1")),
            ]),
        ),
    ]);
    let c = chain(&d)?;
    let l = limits(100, 1000);
    // Before stage k: nothing; "zlib" (4) from the hex stage; then 3 from FlateDecode.
    for (k, left, calls) in [(1, 1000, 0), (2, 996, 0), (3, 993, 1), (4, 990, 1)] {
        let signal = Arc::new(FiresAt {
            at: k,
            checks: std::sync::atomic::AtomicUsize::new(0),
        });
        let cancel = jpdf_syntax::Cancel::new(Arc::clone(&signal) as Arc<_>);
        let mut budget = DecodeBudget::with_cancel(&l, cancel);
        let fake = Fake::complete(b"abc");
        let out = crate::decode(&c, b"7a6c6962>", &l, &mut budget, &fake);
        if k == 4 {
            assert_eq!(out.map(|o| o.data.into_owned()), Ok(b"abc".to_vec()));
        } else {
            assert_eq!(out.err(), Some(FilterError::Cancelled), "k = {k}");
        }
        assert_eq!(budget.remaining(), left, "k = {k}");
        assert_eq!(fake.calls().len(), calls, "k = {k}");
        assert_eq!(signal.checks.load(SeqCst), k.min(3), "k = {k}");
    }
    assert_eq!(FilterError::Cancelled.to_string(), "cancelled");
    Ok(())
}
