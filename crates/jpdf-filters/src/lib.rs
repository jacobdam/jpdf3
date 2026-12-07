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
mod lzw;
mod mem;
mod predict;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_lzw;

use std::borrow::Cow;

use jpdf_traits::Limits;

pub use chain::{ALL_FILTERS, Chain, Filter, MAX_FILTERS, Stage, chain};
pub use error::FilterError;

/// What is left of one document's decode budget, `Limits::max_decoded_bytes_per_document`:
/// every stage's output is charged here before it is allocated (a time bound across many small
/// bombs, not a memory bound). One per document, kept across [`decode`] calls.
///
/// Neither `Copy` nor `Clone`: a copy charged in place of the original would lose the charge.
#[derive(Debug, PartialEq, Eq)]
pub struct DecodeBudget {
    remaining: u64,
}

impl DecodeBudget {
    /// A full budget for a document opened with `limits`.
    pub fn new(limits: &Limits) -> Self {
        Self {
            remaining: limits.max_decoded_bytes_per_document,
        }
    }

    /// Bytes the document's stages may still produce.
    pub fn remaining(&self) -> u64 {
        self.remaining
    }
}

/// A stream's data after the pipeline: `data` decoded by every stage before the first image
/// filter, and `rest`, the stages not run (that image filter and every stage after it, with
/// their parameters; empty when the whole chain ran). `data` borrows the raw bytes when no
/// stage ran.
#[derive(Debug, PartialEq)]
pub struct Decoded<'s, 'd> {
    pub data: Cow<'s, [u8]>,
    pub rest: Chain<'d>,
}

/// Runs `chain` over a stream's raw bytes (ISO 32000-2 §7.4), stage by stage.
///
/// - ASCIIHexDecode, ASCII85Decode, RunLengthDecode and LZWDecode are decoded here, LZWDecode
///   with its `/DecodeParms` (`/EarlyChange` and the predictor, read before the stage runs).
/// - The first image filter (CCITTFaxDecode, JBIG2Decode, DCTDecode, JPXDecode) stops the
///   pipeline: it and the stages after it are returned in [`Decoded::rest`], to be decoded with
///   the image (M2).
/// - FlateDecode is `Unsupported` until it is added (#574), Crypt until the security handler's
///   crypt filters (#581).
///
/// Each stage first counts its output, stopping at its cap: the smaller of
/// `max_decoded_bytes_per_stream` and what `budget` has left (`Limits::decode_limits`). Over
/// it the call fails with `LimitExceeded("decoded bytes per stream")` or
/// `LimitExceeded("decoded bytes per document")`, whichever set the cap. Then the count is
/// charged to `budget` and a buffer of exactly that length is allocated (through `jpdf-mem`,
/// `LimitExceeded("memory")` when refused) and filled. The stage's input buffer is dropped once
/// the output is written, so at most two buffers, each within the per-stream cap, are alive at
/// once. A stage that fails leaves the charges of the stages before it, and its own once it
/// passed its count.
///
/// A predictor (`/Predictor` 2 or 10 to 15) runs after LZWDecode as a step of the same stage,
/// with the same count, charge, allocate and fill sequence and a cap taken after LZWDecode's
/// charge; LZWDecode's input is dropped before the predictor's buffer is allocated, so two
/// buffers are still the most alive at once.
pub fn decode<'s, 'd>(
    chain: &Chain<'d>,
    raw: &'s [u8],
    limits: &Limits,
    budget: &mut DecodeBudget,
) -> Result<Decoded<'s, 'd>, FilterError> {
    let mut data = Cow::Borrowed(raw);
    for (at, stage) in chain.stages().iter().enumerate() {
        let decoder = match stage.filter {
            Filter::AsciiHex => Decoder::AsciiHex,
            Filter::Ascii85 => Decoder::Ascii85,
            Filter::RunLength => Decoder::RunLength,
            Filter::Lzw => {
                let p = predict::parms(stage.parms)?;
                let out = step(&data, limits, budget, &mut |input, sink| {
                    lzw::lzw(input, p.early_change, sink)
                })?;
                data = Cow::Owned(out);
                if let Some(predictor) = p.predictor {
                    data = Cow::Owned(predicted(&predictor, &data, limits, budget)?);
                }
                continue;
            }
            Filter::Flate => return Err(FilterError::Unsupported("FlateDecode")),
            Filter::Crypt => return Err(FilterError::Unsupported("Crypt filter")),
            Filter::CcittFax | Filter::Jbig2 | Filter::Dct | Filter::Jpx => {
                return Ok(Decoded {
                    data,
                    rest: chain.tail_from(at),
                });
            }
        };
        let out = step(&data, limits, budget, &mut |input, sink| {
            run(decoder, input, sink)
        })?;
        data = Cow::Owned(out);
    }
    Ok(Decoded {
        data,
        rest: Chain::empty(),
    })
}

/// The decoders that take no parameters.
#[derive(Clone, Copy)]
enum Decoder {
    AsciiHex,
    Ascii85,
    RunLength,
}

/// A decoder over one input, into either pass's sink.
trait Pass: FnMut(&[u8], &mut dyn ascii::Sink) -> Result<(), FilterError> {}
impl<F: FnMut(&[u8], &mut dyn ascii::Sink) -> Result<(), FilterError>> Pass for F {}

/// One stage: counts `decoder`'s output over `input` up to the cap, charges the count to
/// `budget`, allocates exactly that much and fills it with a second run.
fn step(
    input: &[u8],
    limits: &Limits,
    budget: &mut DecodeBudget,
    decoder: &mut impl Pass,
) -> Result<Vec<u8>, FilterError> {
    let cap = limits.decode_limits(budget.remaining).max_output_bytes;
    let mut count = ascii::Count { n: 0, cap };
    decoder(input, &mut count).map_err(|e| over_cap(e, limits, budget))?;
    let mut out = charge(count.n, budget)?;
    let mut fill = ascii::Fill {
        buf: &mut out,
        pos: 0,
    };
    decoder(input, &mut fill)?;
    Ok(out)
}

/// The predictor step after LZWDecode: the same sequence as [`step`], with the predictor's own
/// passes.
fn predicted(
    predictor: &predict::Predictor,
    input: &[u8],
    limits: &Limits,
    budget: &mut DecodeBudget,
) -> Result<Vec<u8>, FilterError> {
    let cap = limits.decode_limits(budget.remaining).max_output_bytes;
    let mut count = ascii::Count { n: 0, cap };
    predictor
        .count(input, &mut count)
        .map_err(|e| over_cap(e, limits, budget))?;
    let mut out = charge(count.n, budget)?;
    predictor.fill(input, &mut out)?;
    Ok(out)
}

/// Charges `n` counted bytes to `budget`, then allocates them (zeroed, exact capacity).
fn charge(n: usize, budget: &mut DecodeBudget) -> Result<Vec<u8>, FilterError> {
    // `n <= cap <= remaining`, so the charge never underflows.
    budget.remaining = budget
        .remaining
        .saturating_sub(u64::try_from(n).unwrap_or(u64::MAX));
    mem::zeroed(n)
}

/// One stage's decoder (only the filters [`decode`] runs reach it).
fn run(decoder: Decoder, input: &[u8], sink: &mut dyn ascii::Sink) -> Result<(), FilterError> {
    match decoder {
        Decoder::AsciiHex => ascii::ascii_hex(input, sink),
        Decoder::Ascii85 => ascii::ascii85(input, sink),
        Decoder::RunLength => ascii::run_length(input, sink),
    }
}

/// The limit a counting pass that stopped at its cap hit: the per-stream limit when it set the
/// cap (ties included), else the document budget. Other errors pass through.
fn over_cap(e: FilterError, limits: &Limits, budget: &DecodeBudget) -> FilterError {
    if e != ascii::OVER_CAP {
        return e;
    }
    let per_stream = u64::try_from(limits.max_decoded_bytes_per_stream).unwrap_or(u64::MAX);
    if per_stream <= budget.remaining {
        FilterError::LimitExceeded("decoded bytes per stream")
    } else {
        FilterError::LimitExceeded("decoded bytes per document")
    }
}
