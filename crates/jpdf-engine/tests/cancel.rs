//! `Document::open_vec_with_cancel` (ADR 0046 point 7, task 4, #1108; specs/core/cancel.md): a
//! fake signal that fires at checkpoint k, for every k of the open's job, gives `Cancelled`, and
//! the same open again as a new job gives the uncancelled document.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use jpdf_engine::{Cancel, CancelSignal, Document, EngineError, Limits, RebuildCause};
use jpdf_syntax::{FileBytes, XrefDocument};
use jpdf_testgen::minimal_pdf;

/// A signal set at its `at`-th check only (1 is the first), and clear at every other: an open
/// that swallowed a `Cancelled` would read on and return a document. It counts every check.
struct FiresAt {
    at: usize,
    checks: AtomicUsize,
}

impl CancelSignal for FiresAt {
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
    let cancel = Cancel::new(Arc::clone(&signal) as Arc<dyn CancelSignal>);
    (signal, cancel)
}

/// What an open gives: the page count and the recovery, or the error.
fn open(pdf: &[u8], cancel: Cancel) -> Result<(usize, jpdf_engine::Recovery), EngineError> {
    Document::open_vec_with_cancel(pdf.to_vec(), &Limits::default(), cancel)
        .map(|d| (d.page_count(), d.recovery()))
}

/// `minimal_pdf(2)` with its last cross-reference entry moved to the first's offset: the walk
/// misses that object, so the open rebuilds by the scan and walks again (the used-entry
/// trigger), and all three run under the open's one signal.
fn used_entry() -> Option<Vec<u8>> {
    let mut pdf = minimal_pdf(2);
    // Edited as bytes: the header's binary comment is not UTF-8 (a lossy copy moves offsets).
    let entries: Vec<usize> = pdf
        .windows(20)
        .enumerate()
        .filter(|(_, w)| w.ends_with(b" 00000 n\r\n"))
        .map(|(at, _)| at)
        .collect();
    let (first, last) = (*entries.first()?, *entries.last()?);
    let from = pdf.get(first..first.saturating_add(10))?.to_vec();
    pdf.get_mut(last..last.saturating_add(10))?
        .copy_from_slice(&from);
    Some(pdf)
}

#[test]
fn the_open_stops_at_every_checkpoint_and_opens_again() {
    let used = used_entry().expect("minimal_pdf has a classic table");
    for (pdf, rebuild) in [
        (minimal_pdf(2), None),
        (used, Some(RebuildCause::UsedEntry)),
    ] {
        let (counter, cancel) = fires_at(usize::MAX);
        let whole = open(&pdf, cancel);
        let plain =
            Document::open_slice(&pdf, &Limits::default()).map(|d| (d.page_count(), d.recovery()));
        assert_eq!(whole, plain);
        let recovery = whole.as_ref().map(|(_, r)| r.rebuild());
        assert_eq!(recovery, Ok(rebuild));
        let checks = counter.checks.load(SeqCst);
        assert!(checks > 10, "{checks} checkpoints");
        if rebuild.is_some() {
            // The chain read, the first walk (which misses: the rebuild's trigger) and the
            // rebuild's scan alone: the second walk makes checks after them, so it checks the
            // open's signal. And the chain read with the first walk alone: the scan makes
            // checks after them.
            let (first, cancel) = fires_at(usize::MAX);
            let limits = Limits::default();
            let bytes = FileBytes::whole(&pdf, &limits).expect("store");
            let xref = XrefDocument::parse_bytes_with_cancel(
                bytes,
                &limits,
                cancel,
                Box::new(jpdf_syntax::NoDecoder),
            )
            .expect("reads");
            assert!(
                jpdf_cos::flat_page_tree(&xref, &limits).is_err(),
                "the first walk misses"
            );
            let walked = first.checks.load(SeqCst);
            let rebuilt = xref.rebuild_used_entry().expect("rebuilds");
            assert!(rebuilt.is_some(), "the scan finds a root");
            let scanned = first.checks.load(SeqCst);
            assert!(
                0 < walked && walked < scanned && scanned < checks,
                "{walked} after the walk, {scanned} after the scan, of {checks}"
            );
        }
        for k in 1..=checks {
            let (_, cancel) = fires_at(k);
            assert_eq!(open(&pdf, cancel), Err(EngineError::Cancelled), "k = {k}");
            assert_eq!(open(&pdf, Cancel::never()), whole, "k = {k}: a new job");
        }
        let (_, cancel) = fires_at(checks.saturating_add(1));
        assert_eq!(open(&pdf, cancel), whole);
    }
}

/// A flag the host set before the open: the first checkpoint stops it.
#[test]
fn a_flag_set_before_the_open() {
    let flag = Arc::new(AtomicBool::new(true));
    let cancel = Cancel::new(flag as Arc<dyn CancelSignal>);
    assert_eq!(open(&minimal_pdf(1), cancel), Err(EngineError::Cancelled));
    assert_eq!(EngineError::Cancelled.to_string(), "cancelled");
}
