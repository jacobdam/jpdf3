//! jpdf-filters — see PLAN.md §2.3.
//!
//! The stream decode pipeline (ISO 32000-2 §7.4): a stream dictionary's `/Filter` and
//! `/DecodeParms` read into a [`Chain`], and its stages run in order under the decoded-size
//! limits. Spec: specs/core/filters.md.
#![forbid(unsafe_code)]
// Input-derived arithmetic is checked; overflow panics in every profile (#77).
#![deny(clippy::arithmetic_side_effects)]

mod ascii;
mod chain;
mod error;
mod flate;
mod lzw;
mod mem;
mod predict;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_flate;
#[cfg(test)]
mod tests_lzw;

use std::borrow::Cow;

use jpdf_syntax::{Cancel, Tolerances};
use jpdf_traits::{Inflate, Limits};

pub use chain::{ALL_FILTERS, Chain, Filter, MAX_FILTERS, Stage, chain};
pub use error::FilterError;

/// What is left of one job's decode budget, `Limits::max_decoded_bytes_per_job` (ADR 0046
/// point 2): every stage's output is charged here before it is allocated (a time bound across many
/// small bombs, not a memory bound). One per job, kept across the job's [`decode`] calls.
///
/// Neither `Copy` nor `Clone`: a copy charged in place of the original would lose the charge.
///
/// It also holds the job's cancel signal (ADR 0046 point 7; specs/core/cancel.md): every
/// stage's budget checkpoint, where the stage reads its cap from the budget before it does any
/// work, checks the signal first, and a set signal is `FilterError::Cancelled` with nothing
/// charged for that stage.
#[derive(Debug)]
pub struct DecodeBudget {
    remaining: u64,
    cancel: Cancel,
}

impl DecodeBudget {
    /// A full budget for a job under `limits`, with no cancel signal.
    pub fn new(limits: &Limits) -> Self {
        Self::with_cancel(limits, Cancel::never())
    }

    /// A full budget for a job under `limits` that checks `cancel` at every stage's checkpoint.
    pub fn with_cancel(limits: &Limits, cancel: Cancel) -> Self {
        Self {
            remaining: limits.max_decoded_bytes_per_job,
            cancel,
        }
    }

    /// A stage's budget checkpoint, before it reads its cap: `Cancelled` once the signal is
    /// set.
    fn checkpoint(&self) -> Result<(), FilterError> {
        if self.cancel.is_set() {
            return Err(FilterError::Cancelled);
        }
        Ok(())
    }

    /// Bytes the document's stages may still produce.
    pub fn remaining(&self) -> u64 {
        self.remaining
    }

    /// Charges `n` bytes a stage produced, or, for a stage that failed, the bound on what it
    /// produced before failing (specs/core/filters.md, Limits, Per document). Callers keep `n`
    /// within the stage's cap, and the cap is at most `remaining`, so the charge never
    /// underflows.
    fn charge(&mut self, n: usize) {
        self.remaining = self
            .remaining
            .saturating_sub(u64::try_from(n).unwrap_or(u64::MAX));
    }
}

/// A stream's data after the pipeline: `data` decoded by every stage before the first image
/// filter, and `rest`, the stages not run (that image filter and every stage after it, with
/// their parameters; empty when the whole chain ran). `data` borrows the raw bytes when no
/// stage ran. `tolerances` are the kinds the stages that ran applied (`FilterEodMissing`); nothing on the open's path decodes yet,
/// so no document report holds them (specs/core/recovery.md).
#[derive(Debug, PartialEq)]
pub struct Decoded<'s, 'd> {
    pub data: Cow<'s, [u8]>,
    pub rest: Chain<'d>,
    pub tolerances: Tolerances,
}

/// Runs `chain` over a stream's raw bytes (ISO 32000-2 §7.4), stage by stage.
///
/// - ASCIIHexDecode, ASCII85Decode, RunLengthDecode and LZWDecode are decoded here, LZWDecode
///   with its `/DecodeParms` (`/EarlyChange` and the predictor, read before the stage runs).
/// - FlateDecode is decoded by `inflate`, the caller's `jpdf_traits::Inflate` adapter, with its
///   `/DecodeParms` read as LZWDecode's are (its predictor runs the same way; `/EarlyChange` is
///   checked but unused).
/// - The first image filter (CCITTFaxDecode, JBIG2Decode, DCTDecode, JPXDecode) stops the
///   pipeline: it and the stages after it are returned in [`Decoded::rest`], to be decoded with
///   the image (M2).
/// - Crypt is `Unsupported` until the security handler's crypt filters (#581).
///
/// Each stage but FlateDecode first counts its output, stopping at its cap: the smaller of
/// `max_decoded_bytes_per_stream` and what `budget` has left (`Limits::decode_limits`). Over
/// it the call fails with `LimitExceeded("decoded bytes per stream")` or
/// `LimitExceeded("decoded bytes per job")`, whichever set the cap. Then the count is
/// charged to `budget` and a buffer of exactly that length is allocated (through `jpdf-mem`,
/// `LimitExceeded("memory")` when refused) and filled. The stage's input buffer is dropped once
/// the output is written, so at most two buffers, each within the per-stream cap, are alive at
/// once. A stage that fails leaves the charges of the stages before it, and is charged for its
/// own work: a counting pass that stops at its cap is charged the cap (it read its input up to
/// there), one that fails otherwise the count it reached; a stage that fails after its count
/// keeps that charge (#1009). The error is chosen before the failed stage's charge, so the
/// charge never changes which limit it names.
///
/// FlateDecode can't count its output first: `inflate` gets the stage's cap as its
/// `max_output_bytes` and allocates as it decodes, and the output's length is charged after the
/// call, its buffer's capacity checked against the cap (the same errors at the cap). A stream
/// cut short is `Malformed`, even with bytes decoded before the cut (no tolerance yet,
/// specs/core/filters.md), and is charged the bytes decoded; a buffer past the cap is charged
/// its length, within the cap; a backend error, which reports no length, is charged the most a
/// zlib stream of the input's length can decode to, within the cap (`flate::failed_work`).
///
/// A predictor (`/Predictor` 2 or 10 to 15) runs after LZWDecode or FlateDecode as a step of
/// the same stage, with the same count, charge, allocate and fill sequence and a cap taken after
/// the decoder's charge; the decoder's input is dropped before the predictor's buffer is
/// allocated, so two buffers are still the most alive at once.
pub fn decode<'s, 'd>(
    chain: &Chain<'d>,
    raw: &'s [u8],
    limits: &Limits,
    budget: &mut DecodeBudget,
    inflate: &dyn Inflate,
) -> Result<Decoded<'s, 'd>, FilterError> {
    let mut data = Cow::Borrowed(raw);
    let mut tolerances = Tolerances::NONE;
    // qpdf decodes no chain whose ASCIIHexDecode stage has a parameter dictionary, so a missing
    // `>` is read only in a chain with none (#985; PR #1322 R2.1).
    let parms = chain.stages().iter().any(|s| s.parms.is_some());
    for (at, stage) in chain.stages().iter().enumerate() {
        let decoder = match stage.filter {
            Filter::AsciiHex => Decoder::AsciiHex { parms },
            Filter::Ascii85 => Decoder::Ascii85,
            Filter::RunLength => Decoder::RunLength,
            Filter::Lzw | Filter::Flate => {
                let p = predict::parms(stage.parms)?;
                let out = match stage.filter {
                    Filter::Flate => flate::flate(&data, inflate, limits, budget)?,
                    _ => {
                        step(&data, limits, budget, &mut |input, sink| {
                            lzw::lzw(input, p.early_change, sink).map(|()| Tolerances::NONE)
                        })?
                        .0
                    }
                };
                data = Cow::Owned(out);
                if let Some(predictor) = p.predictor {
                    data = Cow::Owned(predicted(&predictor, &data, limits, budget)?);
                }
                continue;
            }
            Filter::Crypt => return Err(FilterError::Unsupported("Crypt filter")),
            Filter::CcittFax | Filter::Jbig2 | Filter::Dct | Filter::Jpx => {
                return Ok(Decoded {
                    data,
                    rest: chain.tail_from(at),
                    tolerances,
                });
            }
        };
        let (out, noted) = step(&data, limits, budget, &mut |input, sink| {
            run(decoder, input, sink)
        })?;
        tolerances = tolerances.union(noted);
        data = Cow::Owned(out);
    }
    Ok(Decoded {
        data,
        rest: Chain::empty(),
        tolerances,
    })
}

/// The decoders that take no parameters.
#[derive(Clone, Copy)]
enum Decoder {
    /// `parms`: a stage of the chain has a parameter dictionary, so a missing `>` is not read
    /// (qpdf decodes no chain whose ASCIIHexDecode stage has one; #985, PR #1322 R2.1).
    AsciiHex {
        parms: bool,
    },
    Ascii85,
    RunLength,
}

/// A decoder over one input, into either pass's sink, returning the tolerance kinds it applied.
trait Pass: FnMut(&[u8], &mut dyn ascii::Sink) -> Result<Tolerances, FilterError> {}
impl<F: FnMut(&[u8], &mut dyn ascii::Sink) -> Result<Tolerances, FilterError>> Pass for F {}

/// One stage: counts `decoder`'s output over `input` up to the cap, charges the count to
/// `budget`, allocates exactly that much and fills it with a second run. Returns the output and
/// the kinds the counting pass applied (the filling pass reads the same input the same way).
fn step(
    input: &[u8],
    limits: &Limits,
    budget: &mut DecodeBudget,
    decoder: &mut impl Pass,
) -> Result<(Vec<u8>, Tolerances), FilterError> {
    budget.checkpoint()?;
    let cap = limits.decode_limits(budget.remaining).max_output_bytes;
    let mut count = ascii::Count { n: 0, cap };
    let noted = match decoder(input, &mut count) {
        Ok(noted) => noted,
        Err(e) => return Err(failed(e, &count, limits, budget)),
    };
    let mut out = charge(count.n, budget)?;
    let mut fill = ascii::Fill {
        buf: &mut out,
        pos: 0,
    };
    decoder(input, &mut fill)?;
    Ok((out, noted))
}

/// The predictor step after LZWDecode: the same sequence as [`step`], with the predictor's own
/// passes.
fn predicted(
    predictor: &predict::Predictor,
    input: &[u8],
    limits: &Limits,
    budget: &mut DecodeBudget,
) -> Result<Vec<u8>, FilterError> {
    budget.checkpoint()?;
    let cap = limits.decode_limits(budget.remaining).max_output_bytes;
    let mut count = ascii::Count { n: 0, cap };
    if let Err(e) = predictor.count(input, &mut count) {
        return Err(failed(e, &count, limits, budget));
    }
    let mut out = charge(count.n, budget)?;
    predictor.fill(input, &mut out)?;
    Ok(out)
}

/// Charges `n` counted bytes to `budget`, then allocates them (zeroed, exact capacity).
fn charge(n: usize, budget: &mut DecodeBudget) -> Result<Vec<u8>, FilterError> {
    budget.charge(n);
    mem::zeroed(n)
}

/// One stage's decoder (only the filters [`decode`] runs reach it).
fn run(
    decoder: Decoder,
    input: &[u8],
    sink: &mut dyn ascii::Sink,
) -> Result<Tolerances, FilterError> {
    match decoder {
        Decoder::AsciiHex { parms } => ascii::ascii_hex(input, !parms, sink),
        Decoder::Ascii85 => ascii::ascii85(input, sink),
        Decoder::RunLength => ascii::run_length(input, sink),
    }
}

/// A counting pass that failed with `e`: its error, then its work charged to `budget`. One that
/// stopped at its cap fails with the limit that set the cap (the per-stream limit, ties
/// included, else the document budget) and is charged the cap, which its pass read up to,
/// whatever count it held before the step that would pass it. Any other error passes through
/// and is charged the count reached. The error is chosen before the charge.
fn failed(
    e: FilterError,
    count: &ascii::Count,
    limits: &Limits,
    budget: &mut DecodeBudget,
) -> FilterError {
    let (e, work) = if e == ascii::OVER_CAP {
        (over_cap_error(limits, budget), count.cap)
    } else {
        (e, count.n)
    };
    budget.charge(work);
    e
}

/// The limit that set a stage's cap: the per-stream limit when it is at most what `budget` has
/// left (ties included), else the document budget.
fn over_cap_error(limits: &Limits, budget: &DecodeBudget) -> FilterError {
    let per_stream = u64::try_from(limits.max_decoded_bytes_per_stream).unwrap_or(u64::MAX);
    if per_stream <= budget.remaining {
        FilterError::LimitExceeded("decoded bytes per stream")
    } else {
        FilterError::LimitExceeded("decoded bytes per job")
    }
}
