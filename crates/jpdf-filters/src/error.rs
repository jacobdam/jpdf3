use std::fmt;

/// Typed errors from the filter pipeline.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FilterError {
    /// The stream dictionary or the encoded bytes violate ISO 32000-2 §7.4. `offset` is the
    /// byte position in the input of the stage that failed (0 for a dictionary error).
    Malformed { what: &'static str, offset: usize },
    /// A `Limits` bound (or the process's memory cap) was hit.
    LimitExceeded(&'static str),
    /// Valid PDF that this build does not decode yet.
    Unsupported(&'static str),
    /// The job's cancel signal was set at a stage's budget checkpoint (ADR 0046 point 7;
    /// specs/core/cancel.md). Not a result about the stream: the caller passes it on and cancels
    /// the job.
    Cancelled,
}

impl fmt::Display for FilterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed { what, offset } => {
                write!(f, "malformed stream: {what} at byte {offset}")
            }
            Self::LimitExceeded(which) => write!(f, "limit exceeded: {which}"),
            Self::Unsupported(what) => write!(f, "not implemented: {what}"),
            Self::Cancelled => write!(f, "cancelled"),
        }
    }
}

impl std::error::Error for FilterError {}

pub(crate) fn malformed(what: &'static str, offset: usize) -> FilterError {
    FilterError::Malformed { what, offset }
}
