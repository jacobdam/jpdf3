//! FlateDecode (ISO 32000-2 §7.4.4) as a pipeline stage, through the caller's
//! `jpdf_traits::Inflate` (P2, P3: this crate never names the backend). Spec:
//! specs/core/filters.md, item 3 (FlateDecode) and Errors.

use jpdf_traits::{BackendError, DecodeStatus, FlateFormat, Inflate, Limits};

use crate::error::{FilterError, malformed};
use crate::{DecodeBudget, mem, over_cap_error};

/// A FlateDecode stream that ends before its final block or its Adler-32 trailer, whatever the
/// backend decoded before that point.
pub(crate) const CUT_SHORT: &str = "FlateDecode: data ends before the end of the stream";
/// The backend found invalid deflate data or a bad zlib header.
pub(crate) const INVALID: &str = "FlateDecode: invalid data";
/// The backend refused the arguments it was called with (a backend bug, never the data's).
pub(crate) const BACKEND: &str = "FlateDecode: the backend refused its arguments";

/// One FlateDecode stage over `input`: the zlib stream (§7.4.4.1) inflated by `inflate` with the
/// stage's cap (the smaller of the per-stream limit and what `budget` has left) as its
/// `max_output_bytes`, then the output's length charged to `budget`.
///
/// Unlike the counted stages, the output is allocated by the backend as it decodes (through
/// `jpdf-mem`, its buffer never past the cap, `jpdf_traits::Inflate`), so the charge comes
/// after the call. The budget counts bytes produced (a time bound), so the length is charged,
/// not the buffer's capacity: the miniz adapter's first buffer is 4 KiB whatever the output.
/// A buffer whose capacity passes the cap is refused with the limit that set the cap, as a
/// decode past it would be, so the buffer held stays within the cap.
pub(crate) fn flate(
    input: &[u8],
    inflate: &dyn Inflate,
    limits: &Limits,
    budget: &mut DecodeBudget,
) -> Result<Vec<u8>, FilterError> {
    let decode_limits = limits.decode_limits(budget.remaining);
    let cap = decode_limits.max_output_bytes;
    let decoded = inflate
        .inflate(input, FlateFormat::Zlib, &decode_limits)
        .map_err(|e| backend_error(e, input, limits, budget))?;
    if decoded.status == DecodeStatus::Truncated {
        // Keeping the bytes decoded before the cut is a tolerance (P11), refused until its P14
        // measurement (#1006; specs/core/filters.md, Consensus behavior).
        return Err(malformed(CUT_SHORT, input.len()));
    }
    let out = decoded.value;
    if out.capacity() > cap {
        return Err(over_cap_error(limits, budget));
    }
    budget.charge(out.len());
    Ok(out)
}

/// A backend error as the stage's error. Offsets: the backend reports none, so a cut-short
/// stream is at the input's end and invalid data at 0.
fn backend_error(
    e: BackendError,
    input: &[u8],
    limits: &Limits,
    budget: &DecodeBudget,
) -> FilterError {
    match e {
        BackendError::LimitExceeded("memory") => mem::MEMORY,
        BackendError::LimitExceeded(_) => over_cap_error(limits, budget),
        BackendError::Truncated => malformed(CUT_SHORT, input.len()),
        BackendError::Malformed(_) => malformed(INVALID, 0),
        BackendError::Unsupported(what) => FilterError::Unsupported(what),
        BackendError::InvalidArgument(_) => malformed(BACKEND, 0),
    }
}
