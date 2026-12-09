//! jpdf-engine — see PLAN.md §2.3.
//!
//! The facade every front end (CLI, bindings) goes through. The engine never touches the file
//! system: callers hand in bytes.
#![forbid(unsafe_code)]
// Input-derived arithmetic is checked; overflow panics in every profile (#77).
#![deny(clippy::arithmetic_side_effects)]

use std::fmt;

use jpdf_cos::CosError;
use jpdf_syntax::{SyntaxError, XrefDocument};

pub use jpdf_syntax::{
    CHUNK, FileBytes, Limits, RebuildCause, Recovery, SupplyError, Tolerance, Tolerances,
};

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
            // A store missing a chunk the open reads (`Document::open`): task 9 (#1159)
            // replaces this arm with the supply loop, which passes `NeedData` to the caller
            // (ADR 0045 point 11).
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

/// A document can move to the thread that runs it (ADR 0046 point 10; Enforcement 1): both the
/// reader and the engine's document are `Send`. Neither needs `Sync`.
const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<XrefDocument>();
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
    /// Opens the document whose file `bytes` holds (ADR 0045 point 11: the host supplies the
    /// file's chunks; the engine never fetches).
    ///
    /// `limits` can only tighten the defaults: every field is clamped to
    /// [`Limits::default`] first, because the value may come from Swift or JS
    /// (CONSTITUTION 5). A depth of 10^7, for example, would overflow the parser's stack. The
    /// store's declared length is checked against the clamped `max_file_size` again.
    ///
    /// A chunk the open needs that `bytes` doesn't hold is
    /// `Unsupported("reading a file in chunks")` until the supply loop (ADR 0045 task 9, #1159)
    /// returns `NeedData` to the caller; the store goes with the failed open.
    pub fn open(bytes: FileBytes, limits: &Limits) -> Result<Self, EngineError> {
        let limits = limits.clamped_to(&Limits::default());
        if bytes.len() > limits.max_file_size {
            return Err(EngineError::LimitExceeded("file size"));
        }
        Self::open_bytes(bytes, &limits)
    }

    /// [`Document::open`] of a file held in `bytes`, copied into the document's store
    /// ([`FileBytes::whole`]); [`Document::open_vec`] takes them without a copy.
    pub fn open_slice(bytes: &[u8], limits: &Limits) -> Result<Self, EngineError> {
        let limits = limits.clamped_to(&Limits::default());
        if bytes.len() > limits.max_file_size {
            return Err(EngineError::LimitExceeded("file size"));
        }
        Self::open_bytes(FileBytes::whole(bytes, &limits)?, &limits)
    }

    /// [`Document::open`] of a file read whole into `bytes`, which the document's store takes
    /// without copying ([`FileBytes::from_vec`]).
    pub fn open_vec(bytes: Vec<u8>, limits: &Limits) -> Result<Self, EngineError> {
        let limits = limits.clamped_to(&Limits::default());
        if bytes.len() > limits.max_file_size {
            return Err(EngineError::LimitExceeded("file size"));
        }
        Self::open_bytes(FileBytes::from_vec(bytes, &limits)?, &limits)
    }

    /// The open of the file `bytes` holds, under limits already clamped.
    fn open_bytes(bytes: FileBytes, limits: &Limits) -> Result<Self, EngineError> {
        // One job (ADR 0046 points 1 and 2; specs/core/job-tally.md item 4): the reader's tally is
        // zero when `parse_bytes` builds it and no operation is begun on it, so the chain read, the
        // walk and the used-entry rebuild with its second walk charge one tally against the per-job
        // limits, and the open's total work keeps the bound one budget gave it. No operation is
        // begun, so no write is logged (ADR 0045 task 9, #1159, brackets the open once task 10,
        // #1160, counts the log in P8).
        let xref = XrefDocument::parse_bytes(bytes, limits)?;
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
                    Some(rebuilt) => {
                        let again = jpdf_cos::flat_page_tree(&rebuilt, limits);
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
            walk => (first, walk),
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
