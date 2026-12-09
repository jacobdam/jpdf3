//! jpdf-engine — see PLAN.md §2.3.
//!
//! The facade every front end (CLI, bindings) goes through. The engine never touches the file
//! system: callers hand in bytes.
#![forbid(unsafe_code)]
// Input-derived arithmetic is checked; overflow panics in every profile (#77).
#![deny(clippy::arithmetic_side_effects)]

use std::fmt;

use jpdf_cos::CosError;
use jpdf_syntax::{Operation, SyntaxError, XrefDocument};

pub use jpdf_syntax::{Limits, RebuildCause, Recovery, Tolerance, Tolerances};

/// Typed engine errors. Every failure on hostile input ends up here; nothing panics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// Invalid or corrupt input. `offset` is a byte position when known.
    Malformed {
        what: &'static str,
        offset: Option<usize>,
    },
    /// A `Limits` bound was hit.
    LimitExceeded(&'static str),
    /// Valid input that needs a feature this build lacks.
    Unsupported(&'static str),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed {
                what,
                offset: Some(o),
            } => write!(f, "malformed PDF: {what} at byte {o}"),
            Self::Malformed { what, offset: None } => write!(f, "malformed PDF: {what}"),
            Self::LimitExceeded(which) => write!(f, "limit exceeded: {which}"),
            Self::Unsupported(what) => write!(f, "not implemented: {what}"),
        }
    }
}

impl std::error::Error for EngineError {}

impl From<SyntaxError> for EngineError {
    fn from(e: SyntaxError) -> Self {
        match e {
            SyntaxError::Malformed { what, offset } => Self::Malformed {
                what,
                offset: Some(offset),
            },
            SyntaxError::LimitExceeded(w) => Self::LimitExceeded(w),
            SyntaxError::Unsupported(w) => Self::Unsupported(w),
            // No reader returns `NeedData` yet: `Document::open` reads a whole slice until ADR
            // 0045 task 5 (#1157), and task 9 (#1159) replaces this arm with the supply loop,
            // which passes it to the caller (ADR 0045 point 11).
            SyntaxError::NeedData(_) => Self::Unsupported("reading a file in chunks"),
        }
    }
}

impl From<CosError> for EngineError {
    fn from(e: CosError) -> Self {
        match e {
            CosError::Syntax(s) => s.into(),
            CosError::Malformed(what) => Self::Malformed { what, offset: None },
            CosError::LimitExceeded(w) => Self::LimitExceeded(w),
            CosError::Unsupported(w) => Self::Unsupported(w),
        }
    }
}

/// The job `open` is (ADR 0046 point 1): a document runs one `open`, so one number does.
const OPEN: Operation = Operation::new(0);

/// A document can move to the thread that runs it (ADR 0046 point 10; Enforcement 1): both the
/// reader and the engine's document are `Send`. Neither needs `Sync`.
const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<XrefDocument<'static>>();
    assert_send::<Document>();
};

/// An opened document.
#[derive(Debug)]
pub struct Document {
    page_count: usize,
    /// What the open recovered from, fixed when `open` returns.
    recovery: Recovery,
    /// The clamped limits from `open`. Later operations on this document use these, so a
    /// caller can't hand in looser limits after opening (specs/core/limits-ceiling.md).
    limits: Limits,
}

impl Document {
    /// Opens a document from its bytes.
    ///
    /// `limits` can only tighten the defaults: every field is clamped to
    /// [`Limits::default`] first, because the value may come from Swift or JS
    /// (CONSTITUTION 5). A depth of 10^7, for example, would overflow the parser's stack.
    pub fn open(bytes: &[u8], limits: &Limits) -> Result<Self, EngineError> {
        let limits = limits.clamped_to(&Limits::default());
        let limits = &limits;
        if bytes.len() > limits.max_file_size {
            return Err(EngineError::LimitExceeded("file size"));
        }
        // One job (ADR 0046 points 1 and 2; specs/core/job-tally.md): the chain read, the walk
        // and the used-entry rebuild with its second walk charge one tally, from zero, against
        // the per-job limits, so the open's total work keeps the bound one budget gave it.
        let xref = XrefDocument::parse_as_job(bytes, limits, OPEN)?;
        let walk = jpdf_cos::flat_page_tree(&xref, limits);
        // ADR 0021 point 2's second trigger (specs/core/rebuild.md item 1): an entry the walk
        // used didn't hold its object. Once the walk has ended `Ok` or `Malformed` (a limit or
        // an unsupported feature is final, point 3), the view is dropped, rebuilt by the scan,
        // and walked again. A rebuilt view never misses, so this runs at most once, and never
        // after `open` returns (point 5). When the scan finds no root, or when the first walk
        // ended `Ok` and the walk of the rebuilt view ends `Malformed`, the open answers what
        // the first walk did, as without the rebuild (point 4: a file that can't be repaired
        // reads as it did). A limit or an unsupported feature in the second walk is final.
        let first = xref.recovery();
        let (recovery, walk) = match walk {
            Ok(_)
            | Err(CosError::Malformed(_) | CosError::Syntax(SyntaxError::Malformed { .. }))
                if xref.missed_entry() =>
            {
                match xref.rebuild_used_entry()? {
                    Some(mut rebuilt) => {
                        let again = jpdf_cos::flat_page_tree(&rebuilt, limits);
                        rebuilt.end();
                        match (&walk, &again) {
                            (
                                Ok(_),
                                Err(
                                    CosError::Malformed(_)
                                    | CosError::Syntax(SyntaxError::Malformed { .. }),
                                ),
                            ) => (first, walk),
                            _ => (rebuilt.recovery(), again),
                        }
                    }
                    None => (first, walk),
                }
            }
            walk => {
                let mut xref = xref;
                xref.end();
                (first, walk)
            }
        };
        let (page_count, walked) = walk?;
        Ok(Self {
            page_count,
            recovery: recovery.adding(walked),
            limits: limits.clone(),
        })
    }

    pub fn page_count(&self) -> usize {
        self.page_count
    }

    /// What the open recovered from (ADR 0021 point 6; specs/core/recovery.md): the rebuild's
    /// cause, when the scan's view replaced the file's cross-reference (specs/core/rebuild.md),
    /// and every tolerance the open applied, in each layer.
    pub fn recovery(&self) -> Recovery {
        self.recovery
    }

    /// The limits this document enforces: the caller's, clamped to the defaults.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }
}
