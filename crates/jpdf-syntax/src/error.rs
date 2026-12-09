use std::fmt;

use crate::file_bytes::ChunkSet;

/// Typed errors from the syntax layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyntaxError {
    /// The input violates ISO 32000-2 in a way we cannot recover from.
    Malformed { what: &'static str, offset: usize },
    /// A `Limits` bound was hit.
    LimitExceeded(&'static str),
    /// Valid PDF that this build does not handle yet.
    Unsupported(&'static str),
    /// A read needs chunks of the file the host has not supplied yet: the missing chunks of the
    /// range read (ADR 0045 point 2). Not `Malformed` and not a tolerance: every reader passes
    /// it on unchanged, and the host supplies the chunks and reruns the operation.
    NeedData(ChunkSet),
    /// The job's cancel signal was set at a budget checkpoint (ADR 0046 point 7;
    /// specs/core/cancel.md). Not a result: like `NeedData`, every reader passes it on
    /// unchanged, and the engine then cancels the job's operation (ADR 0045 point 5).
    Cancelled,
}

impl fmt::Display for SyntaxError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { what, offset } => write!(f, "malformed PDF: {what} at byte {offset}"),
            Self::LimitExceeded(which) => write!(f, "limit exceeded: {which}"),
            Self::Unsupported(what) => write!(f, "not implemented: {what}"),
            Self::NeedData(chunks) => match chunks.as_slice().len() {
                1 => write!(f, "file bytes needed: 1 chunk"),
                n => write!(f, "file bytes needed: {n} chunks"),
            },
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for SyntaxError {}

pub(crate) fn malformed(what: &'static str, offset: usize) -> SyntaxError {
    SyntaxError::Malformed { what, offset }
}
