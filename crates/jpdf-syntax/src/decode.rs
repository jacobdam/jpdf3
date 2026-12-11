//! The decoder seam (ADR 0049 points 1 to 3; docs/PRINCIPLES.md P34; specs/core/xref.md,
//! Filtered cross-reference streams): the stream data a reader meets while it reads a document
//! is decoded by the document's one [`StreamDecoder`], which a higher crate implements
//! (jpdf-filters, over the backend jpdf-engine builds), and charged to the document's one
//! [`DecodeBudget`], which lives here in the document's state.

use std::cell::Cell;
use std::fmt;

use crate::Limits;
use crate::cancel::Cancel;
use crate::error::SyntaxError;
use crate::object::Dict;
use crate::{objstm, xref_stream};

/// What a stream decoded through the seam is, so the decoder applies that kind's rules (ADR
/// 0049 point 1: an image filter is `Malformed` in both of today's kinds). Each later decoder
/// of stream data adds its own value (Requirements on future callers 1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum StreamKind {
    /// A cross-reference stream (§7.5.8), read by the chain read.
    XrefStream,
    /// An object stream (§7.5.7), read by a compressed resolve (#1037).
    ObjectStream,
}

/// Decodes the data of a stream the reader meets (ADR 0049 point 1). The document's limits and
/// decode budget come with each call: the decoder holds neither, so a caller's tightened
/// `max_decoded_bytes_per_stream` reaches every decode and every decode charges the one
/// counter.
pub trait StreamDecoder: fmt::Debug + Send {
    /// The decoded bytes of the stream of kind `kind` whose dictionary is `dict` and whose raw
    /// bytes, read whole, are `raw`, or an error: `Malformed` (at `offset`, the stream's), a
    /// `LimitExceeded` with the limit's own kind, `Unsupported` or `Cancelled`. A decode
    /// charges `budget` for the bytes it produces under `limits`, a failed one included
    /// (specs/core/filters.md, Per document).
    fn decode(
        &self,
        kind: StreamKind,
        dict: &Dict,
        raw: &[u8],
        offset: usize,
        limits: &Limits,
        budget: &DecodeBudget,
    ) -> Result<Vec<u8>, SyntaxError>;
}

/// The decoder of the tests and tools that read unfiltered streams only (ADR 0049 point 3): it
/// decodes nothing and charges nothing, and answers by kind the `Unsupported` the reader
/// returned before the seam (`filtered cross-reference streams`, `filtered object streams`).
#[derive(Debug, Clone, Copy, Default)]
pub struct NoDecoder;

impl StreamDecoder for NoDecoder {
    fn decode(
        &self,
        kind: StreamKind,
        _dict: &Dict,
        _raw: &[u8],
        _offset: usize,
        _limits: &Limits,
        _budget: &DecodeBudget,
    ) -> Result<Vec<u8>, SyntaxError> {
        Err(match kind {
            StreamKind::XrefStream => xref_stream::FILTERED,
            StreamKind::ObjectStream => objstm::FILTERED,
        })
    }
}

/// What is left of the decode budget, `Limits::max_decoded_bytes_per_job` (ADR 0046 point 2;
/// ADR 0049 point 2): every stage's output is charged here before it is allocated (a time bound
/// across many small bombs, not a memory bound). A document holds one, in its state beside the
/// lexing budget's counters, from the chain read on; a restore puts it back to its operation's
/// last commit point with the other counters (ADR 0045 point 4). Until #1242 it is per
/// document: a later job's decodes see an earlier job's charges.
///
/// Neither `Copy` nor `Clone`: a copy charged in place of the original would lose the charge.
///
/// It also holds the job's cancel signal (ADR 0046 point 7; specs/core/cancel.md): every
/// stage's budget checkpoint, where the stage reads its cap from the budget before it does any
/// work, checks the signal first, and a set signal ends the decode with nothing charged for
/// that stage.
#[derive(Debug)]
pub struct DecodeBudget {
    remaining: Cell<u64>,
    cancel: Cancel,
}

impl DecodeBudget {
    /// A full budget under `limits`, with no cancel signal (jpdf-filters' own tests and fuzz
    /// target; a document builds its one budget itself).
    pub fn new(limits: &Limits) -> Self {
        Self::with_cancel(limits, Cancel::never())
    }

    /// A full budget under `limits` that checks `cancel` at every stage's checkpoint.
    pub fn with_cancel(limits: &Limits, cancel: Cancel) -> Self {
        Self {
            remaining: Cell::new(limits.max_decoded_bytes_per_job),
            cancel,
        }
    }

    /// Bytes the stages may still produce.
    pub fn remaining(&self) -> u64 {
        self.remaining.get()
    }

    /// Whether the cancel signal is set: a stage's checkpoint, before it reads its cap.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_set()
    }

    /// Charges `n` bytes a stage produced, or, for a stage that failed, the bound on what it
    /// produced before failing (specs/core/filters.md, Limits, Per document). Callers keep `n`
    /// within the stage's cap, which is at most [`Self::remaining`]; a larger `n` leaves 0.
    pub fn charge(&self, n: usize) {
        let n = u64::try_from(n).unwrap_or(u64::MAX);
        self.remaining.set(self.remaining.get().saturating_sub(n));
    }

    /// Sets what is left back to `remaining`: a restore to a commit point.
    pub(crate) fn set_remaining(&self, remaining: u64) {
        self.remaining.set(remaining);
    }

    /// The signal every later checkpoint reads.
    pub(crate) fn set_cancel(&mut self, cancel: Cancel) {
        self.cancel = cancel;
    }
}

#[cfg(test)]
#[path = "decode_tests.rs"]
mod tests;
