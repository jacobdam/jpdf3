//! The decoder seam (ADR 0049 points 1 to 3; docs/PRINCIPLES.md P34; specs/core/xref.md,
//! Filtered cross-reference streams): the stream data a reader meets while it reads a document
//! is decoded by the document's one [`StreamDecoder`], which a higher crate implements
//! (jpdf-filters, over the backend jpdf-engine builds), and charged to the document's one
//! [`DecodeBudget`], which lives in the document's state (`doc_state.rs`).

use std::fmt;

use crate::Limits;
use crate::doc_state::DecodeBudget;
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

    /// The error this decoder gives every stream of kind `kind`, whatever its data, if it
    /// decodes none: the reader returns it after the stream's framing and before it reads the
    /// data whole, so such a decoder costs no whole read, no copy of the data and no decode
    /// charge; the framing still reads, and may copy, the bytes it looks at (the `endstream`
    /// search, an end-of-line across a chunk boundary), as before the seam (`NoDecoder`: the
    /// reader's answer before the seam, given where it was). `None`, the default: the data is
    /// read whole and decoded.
    fn refusal(&self, kind: StreamKind) -> Option<SyntaxError> {
        let _ = kind;
        None
    }
}

/// The decoder of the tests and tools that read unfiltered streams only (ADR 0049 point 3): it
/// decodes nothing, reads no data whole and makes no decode charge ([`StreamDecoder::refusal`]),
/// and answers by kind the `Unsupported` the reader returned before the seam (`filtered
/// cross-reference streams`, `filtered object streams`).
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
        Err(Self::answer(kind))
    }

    fn refusal(&self, kind: StreamKind) -> Option<SyntaxError> {
        Some(Self::answer(kind))
    }
}

impl NoDecoder {
    /// Its answer to a stream of kind `kind`.
    fn answer(kind: StreamKind) -> SyntaxError {
        match kind {
            StreamKind::XrefStream => xref_stream::FILTERED,
            StreamKind::ObjectStream => objstm::FILTERED,
        }
    }
}

#[cfg(test)]
#[path = "decode_tests.rs"]
pub(crate) mod tests;
