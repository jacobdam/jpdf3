//! FlateDecode (ISO 32000-2 §7.4.4) as a pipeline stage, through the caller's
//! `jpdf_traits::Inflate` (P2, P3: this crate never names the backend). Spec:
//! specs/core/filters.md, item 3 (FlateDecode) and Errors.

use jpdf_traits::{BackendError, DecodeStatus, FlateFormat, Inflate, Limits};

use crate::error::{FilterError, malformed};
use crate::{DecodeBudget, checkpoint, mem, over_cap_error};

/// A FlateDecode stream that ends before its final block or its Adler-32 trailer, whatever the
/// backend decoded before that point.
pub(crate) const CUT_SHORT: &str = "FlateDecode: data ends before the end of the stream";
/// The backend found invalid deflate data or a bad zlib header.
pub(crate) const INVALID: &str = "FlateDecode: invalid data";
/// The backend refused the arguments it was called with (a backend bug, never the data's).
pub(crate) const BACKEND: &str = "FlateDecode: the backend refused its arguments";

/// The most output one byte of deflate data can give (RFC 1951): in a dynamic block, a one-bit
/// literal/length code for length 258 (code 285, no extra bits, §3.2.5) and a one-bit code for
/// the only distance code (distance 1, no extra bits; §3.2.7: one distance code is one bit,
/// never zero), so every 2 bits give at most 258 bytes and every byte 4 × 258. No block type
/// or code does better: a stored block copies its bytes, and every code has at least one bit.
pub(crate) const MAX_RATIO: usize = 1032;

/// What a FlateDecode stage that failed with backend error `e` is charged. `Truncated` means
/// nothing was decodable (`jpdf_traits::Inflate`), so 0. Every other error reports no length,
/// so the most a zlib stream of `input_len` bytes can decode to before any failure
/// ([`MAX_RATIO`] per byte), within the stage's `cap`, which the backend never decodes past,
/// stands for the bytes it produced.
pub(crate) fn failed_work(e: &BackendError, input_len: usize, cap: usize) -> usize {
    match e {
        BackendError::Truncated => 0,
        _ => input_len.saturating_mul(MAX_RATIO).min(cap),
    }
}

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
///
/// A stage that fails is charged its work too (#1009): a stream cut short the bytes decoded
/// before the cut, a buffer past the cap its length, both within the cap, and a backend error
/// [`failed_work`]. Each error is chosen before the charge, so the charge never changes which
/// limit it names.
pub(crate) fn flate(
    input: &[u8],
    inflate: &dyn Inflate,
    limits: &Limits,
    budget: &DecodeBudget,
) -> Result<Vec<u8>, FilterError> {
    checkpoint(budget)?;
    let decode_limits = limits.decode_limits(budget.remaining());
    let cap = decode_limits.max_output_bytes;
    let decoded = match inflate.inflate(input, FlateFormat::Zlib, &decode_limits) {
        Ok(decoded) => decoded,
        Err(e) => {
            let work = failed_work(&e, input.len(), cap);
            let e = backend_error(e, input, limits, budget);
            budget.charge(work);
            return Err(e);
        }
    };
    if decoded.status == DecodeStatus::Truncated {
        // Keeping the bytes decoded before the cut is a tolerance (P11), refused until its P14
        // measurement (#1006; specs/core/filters.md, Consensus behavior).
        budget.charge(decoded.value.len().min(cap));
        return Err(malformed(CUT_SHORT, input.len()));
    }
    let out = decoded.value;
    if out.capacity() > cap {
        let e = over_cap_error(limits, budget);
        budget.charge(out.len().min(cap));
        return Err(e);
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
