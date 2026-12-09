//! The cancel signal of a job (ADR 0046 point 7; specs/core/cancel.md): time is bounded by
//! cancellation, not by a clock. A job checks the signal at every budget checkpoint (the
//! lexing budget's `LexBudget::check` and its object charge here, a decode stage's budget read
//! in `jpdf-filters`), and a set signal ends the job with [`SyntaxError::Cancelled`]. No engine
//! code reads the time.

use std::fmt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::SyntaxError;

/// What a host sets to cancel a job. On native platforms it is an [`AtomicBool`] the host sets
/// from another thread; tests use fakes that fire at a chosen checkpoint. It is read, never
/// written, by the engine.
pub trait CancelSignal: Send + Sync {
    /// Whether the job should stop now. Read once per checkpoint.
    fn is_set(&self) -> bool;
}

impl CancelSignal for AtomicBool {
    fn is_set(&self) -> bool {
        // A flag with no data behind it: no ordering with other memory is needed.
        self.load(Ordering::Relaxed)
    }
}

/// The signal a reader checks, or none ([`Cancel::never`], the default: a host with no user to
/// cancel its work, such as `jpdf-cli`, the limits harness and the fuzz targets). Cloning it
/// shares the signal, so the reader and the decode budget of one job read the same one.
#[derive(Clone, Default)]
pub struct Cancel(Option<Arc<dyn CancelSignal>>);

impl Cancel {
    /// No signal: every check passes.
    pub const fn never() -> Self {
        Self(None)
    }

    /// The signal `signal`.
    pub fn new(signal: Arc<dyn CancelSignal>) -> Self {
        Self(Some(signal))
    }

    /// `Err(Cancelled)` once the signal is set.
    pub fn check(&self) -> Result<(), SyntaxError> {
        match &self.0 {
            Some(signal) if signal.is_set() => Err(SyntaxError::Cancelled),
            _ => Ok(()),
        }
    }

    /// Whether the signal is set (the check of a crate whose error type is not
    /// [`SyntaxError`]).
    pub fn is_set(&self) -> bool {
        self.check().is_err()
    }
}

impl fmt::Debug for Cancel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.0 {
            Some(_) => f.write_str("Cancel(signal)"),
            None => f.write_str("Cancel(never)"),
        }
    }
}
