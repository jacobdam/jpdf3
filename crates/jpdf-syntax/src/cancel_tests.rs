//! The cancel signal (ADR 0046 task 4, #1108; specs/core/cancel.md, Tests): a fake signal that
//! fires at checkpoint k, for every k of a job, gives `Cancelled`; a cancel then leaves the
//! state as it was at the job's `begin`, and the same call as a new job gives the uncancelled
//! result. A spent budget wins over a set signal.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use crate::doc_state::{LexBudget, Operation};
use crate::doc_state_tests::{four, obj, seen};
use crate::{Cancel, FileBytes, Limits, Object, SyntaxError, Tolerance, XrefDocument};

const PAGE: Operation = Operation::new(2);

/// A signal set at its `at`-th check only (1 is the first), and clear at every other: a reader
/// that swallowed a `Cancelled` would read on and return `Ok`. It counts every check.
struct FiresAt {
    at: usize,
    checks: AtomicUsize,
}

impl crate::CancelSignal for FiresAt {
    fn is_set(&self) -> bool {
        let n = self.checks.fetch_add(1, SeqCst).saturating_add(1);
        n == self.at
    }
}

fn fires_at(at: usize) -> (Arc<FiresAt>, Cancel) {
    let signal = Arc::new(FiresAt {
        at,
        checks: AtomicUsize::new(0),
    });
    let cancel = Cancel::new(Arc::clone(&signal) as Arc<dyn crate::CancelSignal>);
    (signal, cancel)
}

fn parse(data: &[u8], cancel: Cancel) -> Result<XrefDocument, SyntaxError> {
    let limits = Limits::default();
    let bytes = FileBytes::whole(data, &limits)?;
    XrefDocument::parse_bytes_with_cancel(bytes, &limits, cancel)
}

/// `four()` with its `startxref` offset broken: the chain read is `Malformed`, so the open is
/// the rebuild's scan, whose checkpoints are the lexing budget's too.
fn broken() -> Vec<u8> {
    let mut data = four();
    let at = data
        .windows(9)
        .rposition(|w| w == b"startxref")
        .expect("has startxref");
    data.truncate(at);
    data.extend(b"startxref\n9\n%%EOF\n");
    data
}

#[test]
fn never_and_a_flag() {
    assert_eq!(Cancel::never().check(), Ok(()));
    assert_eq!(Cancel::default().check(), Ok(()));
    let flag = Arc::new(AtomicBool::new(false));
    let cancel = Cancel::new(Arc::clone(&flag) as Arc<dyn crate::CancelSignal>);
    let shared = cancel.clone();
    assert_eq!(cancel.check(), Ok(()));
    assert!(!shared.is_set());
    flag.store(true, SeqCst);
    assert_eq!(cancel.check(), Err(SyntaxError::Cancelled));
    assert!(shared.is_set(), "a clone reads the same signal");
    assert_eq!(SyntaxError::Cancelled.to_string(), "cancelled");
}

/// The open of a reader is a job: a signal set at any of its checkpoints, for every k, is
/// `Cancelled`, and a signal set one check past the open's last stops the reader's next read,
/// so the reader returned (a rebuilt one too) keeps the signal. The files: a chain
/// read; a rebuild's scan, which makes checks after the chain read's (so the rebuild keeps the
/// signal); and a hybrid file whose `/XRefStm` stream is read (a cancel there is returned, not
/// read as `XRefStmIgnored`). The open with no signal gives the same reader as one whose signal
/// never fires.
#[test]
fn the_open_stops_at_every_checkpoint() {
    let hybrid = crate::xref_stream_tests::hybrid("", "/XRefStm {at}", "ok");
    for (data, rebuilt) in [(four(), false), (broken(), true), (hybrid, false)] {
        let (counter, cancel) = fires_at(usize::MAX);
        let doc = parse(&data, cancel).expect("opens");
        let checks = counter.checks.load(SeqCst);
        assert!(checks > 10, "{checks} checkpoints");
        let plain = XrefDocument::parse(&data, &Limits::default()).expect("opens");
        assert_eq!(seen(&doc), seen(&plain));
        assert_eq!(plain.recovery().rebuild().is_some(), rebuilt);
        assert!(
            !plain
                .recovery()
                .tolerances()
                .contains(Tolerance::XRefStmIgnored),
            "the hybrid's stream is read"
        );
        if rebuilt {
            let (chain, cancel) = fires_at(usize::MAX);
            crate::xref::chain_with_cancel(&data, &Limits::default(), cancel);
            let before = chain.checks.load(SeqCst);
            assert!(
                before > 0 && before < checks,
                "{before} of {checks} before the scan"
            );
        }
        // The reader the open returns keeps its signal (a rebuilt one too): a signal set at the
        // first check after the open stops the next read.
        let (_, cancel) = fires_at(checks.saturating_add(1));
        let opened = parse(&data, cancel).expect("opens");
        assert_eq!(opened.resolve(obj(1)), Err(SyntaxError::Cancelled));
        for k in 1..=checks {
            let (_, cancel) = fires_at(k);
            assert_eq!(
                parse(&data, cancel).err(),
                Some(SyntaxError::Cancelled),
                "k = {k}"
            );
        }
    }
}

/// The resolves of objects 1 to 4 in one job.
fn job(doc: &XrefDocument) -> Result<Vec<Arc<Object>>, SyntaxError> {
    (1..=4).map(|n| doc.resolve(obj(n))).collect()
}

/// A job on an open reader, cancelled at checkpoint k for every k of it: the resolve that
/// reaches k is `Cancelled`, and `cancel` then leaves the state equal to its copy at `begin`.
/// The same job again with no signal, as a new job, gives the uncancelled values and state.
#[test]
fn a_job_cancelled_at_every_checkpoint_restores_its_begin() {
    let data = four();
    let mut doc = XrefDocument::parse(&data, &Limits::default()).expect("opens");
    let (counter, cancel) = fires_at(usize::MAX);
    doc.set_cancel(cancel);
    doc.begin(PAGE).unwrap();
    let at_begin = seen(&doc);
    let values = job(&doc).expect("resolves");
    let done = seen(&doc);
    let checks = counter.checks.load(SeqCst);
    assert!(checks > 4, "{checks} checkpoints");
    for k in 1..=checks {
        let mut doc = XrefDocument::parse(&data, &Limits::default()).expect("opens");
        let (_, cancel) = fires_at(k);
        doc.set_cancel(cancel);
        doc.begin(PAGE).unwrap();
        assert_eq!(seen(&doc), at_begin, "k = {k}");
        assert_eq!(job(&doc).err(), Some(SyntaxError::Cancelled), "k = {k}");
        doc.cancel().unwrap();
        assert_eq!(seen(&doc), at_begin, "k = {k}: restored");
        doc.set_cancel(Cancel::never());
        doc.begin(PAGE).unwrap();
        assert_eq!(job(&doc).as_ref().ok(), Some(&values), "k = {k}: again");
        assert_eq!(seen(&doc), done, "k = {k}: the same tally and state");
    }
}

/// The signal is not part of the tally: a restore and the `begin` of another job keep it.
#[test]
fn begin_and_restore_keep_the_signal() {
    let data = four();
    let mut doc = XrefDocument::parse(&data, &Limits::default()).expect("opens");
    let flag = Arc::new(AtomicBool::new(false));
    doc.set_cancel(Cancel::new(
        Arc::clone(&flag) as Arc<dyn crate::CancelSignal>
    ));
    doc.begin(PAGE).unwrap();
    doc.restore().unwrap();
    doc.begin(Operation::new(3)).unwrap();
    flag.store(true, SeqCst);
    assert_eq!(doc.resolve(obj(3)), Err(SyntaxError::Cancelled));
}

/// At one checkpoint, a spent lexing budget or object count is `LimitExceeded` even with the
/// signal set: the limit is checked first. Under the limit, the set signal is `Cancelled`.
#[test]
fn a_spent_budget_wins_over_the_signal() {
    let limits = Limits {
        lex_budget_factor: 0,
        lex_budget_slack: 10,
        max_objects_per_job: 1,
        ..Limits::default()
    };
    let mut budget = LexBudget::new(0, &limits);
    budget.set_cancel(Cancel::new(
        Arc::new(AtomicBool::new(true)) as Arc<dyn crate::CancelSignal>
    ));
    budget.charge(10);
    assert_eq!(budget.check(), Err(SyntaxError::Cancelled), "at the budget");
    budget.charge_one();
    assert_eq!(
        budget.check(),
        Err(SyntaxError::LimitExceeded("bytes lexed per job"))
    );
    assert_eq!(
        budget.charge_object(),
        Err(SyntaxError::Cancelled),
        "at the count"
    );
    assert_eq!(
        budget.charge_object(),
        Err(SyntaxError::LimitExceeded("objects per job"))
    );
}

/// One parse of `src`, a slice (one run, no chunk boundary to stop a span), with a signal set at
/// its `at`-th check only: the parse's result, the bytes lexed when it answered, and the checks
/// the signal saw.
fn parse_slice_firing_at(src: &[u8], at: usize) -> (Result<Object, SyntaxError>, usize, usize) {
    let limits = Limits::default();
    let mut budget = LexBudget::new(src.len(), &limits);
    let (signal, cancel) = fires_at(at);
    budget.set_cancel(cancel);
    let parsed = crate::lexer::Parser::new(src, 0, &limits, &budget)
        .parse_object()
        .map_err(SyntaxError::from);
    (parsed, budget.used(), signal.checks.load(SeqCst))
}

/// The bytes each iteration of the literal string loop takes from `n` plain bytes (#1456): a
/// byte that finds the buffer full is pushed, which doubles the capacity (to at least 8);
/// otherwise one span fills the room left, at most 64 KiB of it.
fn plain_steps(n: usize) -> Vec<usize> {
    let (mut len, mut cap, mut steps) = (0_usize, 0_usize, Vec::new());
    while len < n {
        let step = if cap == len {
            cap = cap.saturating_mul(2).max(8);
            1
        } else {
            cap.saturating_sub(len)
                .min(64 * 1024)
                .min(n.saturating_sub(len))
        };
        len = len.saturating_add(step);
        steps.push(step);
    }
    steps
}

/// #1456 (R1.1, S2.1 of PR #1458): a literal string's plain bytes are taken a span of at most
/// 64 KiB (`PLAIN_SPAN`) at a time, each span checked, so the cancel signal (and the memory
/// checkpoint, the same check) runs at least once per 64 KiB of a plain run, also on a slice
/// input, where the run held is the whole slice. The signal set at each check in turn stops the
/// parse there, so the bytes lexed at consecutive checks differ by what one iteration took:
/// those differences hold, in order, exactly the steps of [`plain_steps`] (1-byte pushes at
/// each full buffer, spans filling the room left up to 64 KiB). On 300 000 plain bytes, after
/// the push at 131 072 bytes the 131 071 bytes of room are taken as 65 536 and 65 535, and
/// after the push at 262 144 the last 37 855 bytes as one span. A span of any other length on
/// this input changes a difference (`PLAIN_SPAN` at 65 535, 65 537 or `usize::MAX` does); a
/// bound that differs from 64 KiB only on other inputs (one that grows with a longer run, say)
/// is not seen here (S3.1 of PR #1458).
#[test]
fn a_plain_runs_spans_are_each_checked_and_at_most_64_kib() {
    let n = 300_000;
    let src = [&b"("[..], &vec![b'p'; n], b")"].concat();
    let (whole, _, checks) = parse_slice_firing_at(&src, usize::MAX);
    assert_eq!(whole, Ok(Object::String(vec![b'p'; n])));
    let lexed: Vec<usize> = (1..=checks)
        .map(|at| {
            let (r, used, _) = parse_slice_firing_at(&src, at);
            assert_eq!(r, Err(SyntaxError::Cancelled), "check {at}");
            used
        })
        .collect();
    let taken: Vec<usize> = lexed
        .windows(2)
        .map(|w| w[1].saturating_sub(w[0]))
        .collect();
    let steps = plain_steps(n);
    assert!(
        steps.contains(&(64 * 1024)) && steps.contains(&65_535),
        "{steps:?}"
    );
    assert!(
        taken.windows(steps.len()).any(|w| w == steps.as_slice()),
        "{taken:?} lacks {steps:?}"
    );
}
