//! [`Inflate`] and [`Deflate`] through miniz_oxide 0.8.9 (ISO 32000-2 §7.4.4; RFC 1950, 1951;
//! specs/core/backend-flate.md, ADR 0016 decision 1).
//!
//! The adapter owns every runtime-sized buffer: miniz_oxide's low-level API writes into a slice
//! the adapter hands it (inflate) or passes each compressed chunk to a callback (deflate), so
//! the output grows only through `jpdf-mem` and never past `max_output_bytes`, capacity
//! included. miniz_oxide's own heap use is the compressor's fixed buffers, admitted with
//! `jpdf_mem::admit` before they exist (ADR 0017 Requirements on future callers, item 4).

use jpdf_traits::{
    BackendError, CompressionLevel, DecodeLimits, DecodeStatus, DecodeUsage, Decoded, Deflate,
    FlateFormat, Inflate,
};
use miniz_oxide::deflate::core::{
    CompressorOxide, TDEFLFlush, TDEFLStatus, compress_to_output, create_comp_flags_from_zip_params,
};
use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress, inflate_flags};

/// The miniz_oxide Flate adapter. It holds no state: each call builds its own
/// (de)compressor, so one value can serve any number of calls and threads.
#[derive(Debug, Clone, Copy, Default)]
pub struct MinizFlate;

/// The smallest output buffer the adapter allocates (when the cap allows it).
pub(crate) const MIN_OUTPUT: usize = 4096;

/// An upper bound on what `CompressorOxide::new` allocates on the heap in miniz_oxide 0.8.9,
/// admitted before it is built: the dictionary (`LZ_DICT_SIZE + MAX_MATCH_LEN` = 33 026 bytes),
/// the hash chain and hash table (2 × 32 768 `u16`, 131 072 bytes), the local output buffer
/// (`OUT_BUF_SIZE` = 85 196 bytes) and the Huffman tables (3 × 288 × 5 = 4 320 bytes), 253 614
/// bytes in all, rounded up. The `CompressorOxide` value itself (its 64 KiB LZ code buffer
/// inline) is boxed through `jpdf_mem::try_box`, which admits its size on its own. This is
/// read from the 0.8.9 source, not measured; a bump re-reads it (admission rule 5).
pub(crate) const DEFLATE_HEAP_BYTES: usize = 320 * 1024;

/// A refused `jpdf-mem` charge (ADR 0017 §2: backends report it as `LimitExceeded("memory")`).
fn mem<T>(result: Result<T, jpdf_mem::MemError>) -> Result<T, BackendError> {
    result.map_err(|_| BackendError::LimitExceeded("memory"))
}

/// The first output buffer's length: twice the input, at least [`MIN_OUTPUT`], at most `cap`.
fn first_len(input_len: usize, cap: usize) -> usize {
    input_len.saturating_mul(2).max(MIN_OUTPUT).min(cap)
}

/// The next buffer length after `len`: double it, at least `needed` and [`MIN_OUTPUT`], at
/// most `cap`. Callers check `needed <= cap` first.
fn grown_len(len: usize, needed: usize, cap: usize) -> usize {
    len.saturating_mul(2).max(needed).max(MIN_OUTPUT).min(cap)
}

impl Inflate for MinizFlate {
    fn inflate(
        &self,
        input: &[u8],
        format: FlateFormat,
        limits: &DecodeLimits,
    ) -> Result<Decoded<Vec<u8>>, BackendError> {
        let cap = limits.max_output_bytes;
        // A non-wrapping output buffer: the decoded bytes are the back-reference window, so
        // the decompressor needs no window of its own. The whole input is passed at once, so
        // `HAS_MORE_INPUT` is not set: the end of the input in a Huffman block is
        // `FailedCannotMakeProgress` (truncated); with the flag, miniz_oxide would report it as
        // `HasMoreOutput` whenever the buffer is full. A stored block cut short still reports
        // `HasMoreOutput` on a full buffer (it checks for room before input), so at the cap
        // `status_past_cap` decides. The Adler-32 is read but not compared: consensus readers
        // ignore a mismatch, and the bytes don't change (jpdf_traits::Inflate).
        let mut flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF
            | inflate_flags::TINFL_FLAG_IGNORE_ADLER32;
        if format == FlateFormat::Zlib {
            flags |= inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER;
        }
        // 10 504 bytes of state and tables (0.8.9, 64-bit), on the stack; `decompress`
        // allocates nothing.
        let mut state = DecompressorOxide::new();
        let mut out = mem(jpdf_mem::try_filled(0u8, first_len(input.len(), cap)))?;
        let mut in_pos = 0usize;
        let mut out_pos = 0usize;
        // Each pass either returns or grows `out` (at least doubling it, up to `cap`), so the
        // loop runs at most about log2(cap / MIN_OUTPUT) + 2 times.
        loop {
            mem(jpdf_mem::checkpoint())?;
            let rest = input.get(in_pos..).unwrap_or(&[]);
            let (status, read, written) = decompress(&mut state, rest, &mut out, out_pos, flags);
            in_pos = in_pos.saturating_add(read);
            out_pos = out_pos.saturating_add(written);
            let status = if status == TINFLStatus::HasMoreOutput && out.len() >= cap {
                let rest = input.get(in_pos..).unwrap_or(&[]);
                status_past_cap(&state, rest, &out, out_pos, flags)?
            } else {
                status
            };
            let status = match status {
                TINFLStatus::Done => DecodeStatus::Complete,
                TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress => {
                    if out_pos == 0 {
                        return Err(BackendError::Truncated);
                    }
                    DecodeStatus::Truncated
                }
                TINFLStatus::HasMoreOutput => {
                    // The decoder has more to write than `out` holds.
                    if out.len() >= cap {
                        return Err(BackendError::LimitExceeded("output"));
                    }
                    grow_zeroed(&mut out, cap)?;
                    continue;
                }
                TINFLStatus::Failed => return Err(BackendError::Malformed("invalid flate data")),
                // Not returned while `TINFL_FLAG_IGNORE_ADLER32` is set.
                TINFLStatus::Adler32Mismatch => {
                    return Err(BackendError::Malformed("flate Adler-32 mismatch"));
                }
                TINFLStatus::BadParam => {
                    return Err(BackendError::InvalidArgument(
                        "flate decompressor parameters",
                    ));
                }
            };
            out.truncate(out_pos);
            return Ok(Decoded {
                value: out,
                status,
                usage: DecodeUsage::default(),
            });
        }
    }
}

/// The deflate window (RFC 1951 §3.2.1): the farthest a back-reference reaches.
const WINDOW: usize = 32_768;

/// At the cap, what the decoder would report with room to spare: a clone of its state runs on
/// a ring copy of the last [`WINDOW`] decoded bytes (miniz_oxide's wrapping mode), with the
/// rest of the input. If it writes anything, the stream has output past the cap
/// (`HasMoreOutput`); if not, its status stands (`FailedCannotMakeProgress` for a stored block
/// cut short, `Done` for a stream that ends exactly at the cap). The ring is a constant 32 KiB,
/// charged through `jpdf-mem` and dropped before the call returns; `out` is not changed.
fn status_past_cap(
    state: &DecompressorOxide,
    rest: &[u8],
    out: &[u8],
    out_pos: usize,
    flags: u32,
) -> Result<TINFLStatus, BackendError> {
    let mut ring = mem(jpdf_mem::try_filled(0u8, WINDOW))?;
    let start = out_pos.saturating_sub(WINDOW);
    for (i, &b) in out.get(start..out_pos).unwrap_or(&[]).iter().enumerate() {
        if let Some(slot) = ring.get_mut(start.saturating_add(i) % WINDOW) {
            *slot = b;
        }
    }
    let mut probe = state.clone();
    let wrapping = flags & !inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let (status, _, written) = decompress(&mut probe, rest, &mut ring, out_pos % WINDOW, wrapping);
    Ok(if written > 0 {
        TINFLStatus::HasMoreOutput
    } else {
        status
    })
}

/// Zeros used to fill new room in the inflate buffer (no allocation: the room is reserved).
const ZEROS: [u8; MIN_OUTPUT] = [0; MIN_OUTPUT];

/// Grows `out` (full, below `cap`) to the next length, zero-filled. The capacity grows to
/// exactly that length through `jpdf_mem::try_reserve_exact`, a reallocation of `out` itself:
/// no second buffer is built and copied, so the adapter never holds two output buffers
/// (specs/core/memory-budget.md: a stage keeps the buffers it holds at once within the cap).
fn grow_zeroed(out: &mut Vec<u8>, cap: usize) -> Result<(), BackendError> {
    let next = grown_len(out.len(), out.len().saturating_add(1), cap);
    mem(jpdf_mem::try_reserve_exact(
        out,
        next.saturating_sub(out.len()),
    ))?;
    while out.len() < next {
        let fill = ZEROS
            .get(..next.saturating_sub(out.len()).min(MIN_OUTPUT))
            .unwrap_or(&[]);
        // Within the reserved capacity: no allocation.
        mem(jpdf_mem::try_extend_from_slice(out, fill))?;
    }
    Ok(())
}

/// Appends `chunk` to `out`, growing it through `jpdf-mem` to at most `cap` bytes of capacity.
fn push_capped(out: &mut Vec<u8>, chunk: &[u8], cap: usize) -> Result<(), BackendError> {
    let needed = out
        .len()
        .checked_add(chunk.len())
        .filter(|&n| n <= cap)
        .ok_or(BackendError::LimitExceeded("output"))?;
    if needed > out.capacity() {
        // An exact reallocation of `out` itself, so the capacity never passes `cap` (std's
        // amortized growth could double past it) and no second buffer is built.
        let next = grown_len(out.capacity(), needed, cap);
        mem(jpdf_mem::try_reserve_exact(
            out,
            next.saturating_sub(out.len()),
        ))?;
    }
    mem(jpdf_mem::try_extend_from_slice(out, chunk))
}

impl Deflate for MinizFlate {
    fn deflate(
        &self,
        input: &[u8],
        format: FlateFormat,
        level: CompressionLevel,
        limits: &DecodeLimits,
    ) -> Result<Vec<u8>, BackendError> {
        let cap = limits.max_output_bytes;
        // zlib's level numbers: 1 fastest, 6 its default, 9 smallest output (miniz_oxide's 10
        // is a slower non-zlib mode).
        let level = match level {
            CompressionLevel::Fastest => 1,
            CompressionLevel::Default => 6,
            CompressionLevel::Best => 9,
        };
        // A positive window size asks for the zlib header and Adler-32 trailer, a negative
        // one for a bare deflate stream; strategy 0 is the default.
        let window_bits = match format {
            FlateFormat::Zlib => 15,
            FlateFormat::Raw => -15,
        };
        let flags = create_comp_flags_from_zip_params(level, window_bits, 0);
        let _held = mem(jpdf_mem::admit(DEFLATE_HEAP_BYTES))?;
        let mut compressor = mem(jpdf_mem::try_box(CompressorOxide::new(flags)))?;
        let mut out = mem(jpdf_mem::try_with_capacity(first_len(input.len() / 2, cap)))?;
        let mut refused = None;
        // One call with `Finish` compresses all of `input`: the callback receives every
        // compressed chunk, and returning `false` from it stops the compressor.
        let (status, read) = compress_to_output(
            &mut compressor,
            input,
            TDEFLFlush::Finish,
            |chunk| match push_capped(&mut out, chunk, cap) {
                Ok(()) => true,
                Err(e) => {
                    refused = Some(e);
                    false
                }
            },
        );
        if let Some(e) = refused {
            return Err(e);
        }
        match status {
            TDEFLStatus::Done if read == input.len() => Ok(out),
            TDEFLStatus::BadParam => {
                Err(BackendError::InvalidArgument("flate compressor parameters"))
            }
            // `Okay` (or `Done` short of the input) would mean `Finish` stopped early, and
            // `PutBufFailed` without a refusal can't come from this callback.
            _ => Err(BackendError::InvalidArgument(
                "flate compressor stopped early",
            )),
        }
    }
}

#[cfg(test)]
mod tests;
