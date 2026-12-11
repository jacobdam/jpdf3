//! `Document::open` is one job (ADR 0046 points 1 and 2, task 1, #1105; specs/core/job-tally.md):
//! the cross-reference read and the page tree walk charge one tally against the per-job limits,
//! so a two-page file whose read and walk each fit a budget, but not together, is refused.

use jpdf_engine::{Document, EngineError, Limits};
use jpdf_syntax::{Operation, XrefDocument};
use jpdf_testgen::minimal_pdf;

/// The default limits with `set` applied to the per-job field under test.
fn with(set: fn(&mut Limits, usize), value: usize) -> Limits {
    let mut l = Limits {
        lex_budget_factor: 0,
        ..Limits::default()
    };
    set(&mut l, value);
    l
}

/// The smallest value of the field `set` sets for which `fits` holds (monotonic in the value).
fn least(set: fn(&mut Limits, usize), fits: impl Fn(&Limits) -> bool) -> usize {
    let (mut lo, mut hi) = (0usize, 1usize << 24);
    assert!(fits(&with(set, hi)), "fits at {hi}");
    while lo < hi {
        let mid = lo.saturating_add(hi.saturating_sub(lo) / 2);
        if fits(&with(set, mid)) {
            hi = mid;
        } else {
            lo = mid.saturating_add(1);
        }
    }
    lo
}

/// The read alone, and the walk alone in a job of its own after the read, both fit `l`.
fn read_and_walk_each_fit(bytes: &[u8], l: &Limits) -> bool {
    let Ok(mut doc) = XrefDocument::parse(bytes, l, Box::new(jpdf_syntax::NoDecoder)) else {
        return false;
    };
    if doc.begin(Operation::new(7)).is_err() {
        return false;
    }
    jpdf_cos::flat_page_tree(&doc, l).is_ok()
}

/// For the per-job field `set` sets: `open` passes at the least value it opens with and is
/// `LimitExceeded(kind)` one below, where the read alone and the walk alone in a fresh job both
/// still fit: the walk is charged on the read's tally, not on one of its own.
fn open_is_one_job(set: fn(&mut Limits, usize), kind: &'static str) {
    let file = minimal_pdf(2);
    let opens = |l: &Limits| Document::open_slice(&file, l).is_ok();
    let at = least(set, opens);
    assert_eq!(
        Document::open_slice(&file, &with(set, at)).map(|d| d.page_count()),
        Ok(2)
    );
    assert!(at > 0);
    let below = with(set, at.saturating_sub(1));
    assert_eq!(
        Document::open_slice(&file, &below).map(|d| d.page_count()),
        Err(EngineError::LimitExceeded(kind))
    );
    assert!(
        read_and_walk_each_fit(&file, &below),
        "the read and the walk each fit {kind} at {}",
        at.saturating_sub(1)
    );
}

#[test]
fn the_lexing_budget_bounds_the_whole_open() {
    open_is_one_job(|l, v| l.lex_budget_slack = v, "bytes lexed per job");
}

#[test]
fn the_object_count_bounds_the_whole_open() {
    open_is_one_job(|l, v| l.max_objects_per_job = v, "objects per job");
}
