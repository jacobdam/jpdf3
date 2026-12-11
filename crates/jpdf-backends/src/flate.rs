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

/// The counting pass's window: deflate's largest distance (RFC 1951 §3.2.5: 32 768 bytes), a
/// power of two as miniz_oxide's wrapping mode needs. (The zlib header is parsed in the pass's
/// first, non-wrapping call, so miniz_oxide's check of its window against a wrapping buffer
/// doesn't run.)
pub(crate) const WINDOW: usize = 32 * 1024;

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
        // `HasMoreOutput` on a full buffer (it checks for room before input), so on a full
        // buffer `status_past_cap` decides. The Adler-32 is read but not compared: consensus
        // readers ignore a mismatch, and the bytes don't change (jpdf_traits::Inflate).
        let mut flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF
            | inflate_flags::TINFL_FLAG_IGNORE_ADLER32;
        if format == FlateFormat::Zlib {
            flags |= inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER;
        }
        // The output buffer never grows (specs/core/memory-budget.md, the requirement on
        // jpdf-filters): a first buffer from the input's length, and when the stream has more
        // output than it holds (below the cap), the buffer is dropped, a counting pass that
        // allocates nothing finds the output's exact length (or that it passes the cap), and
        // one buffer of that length is decoded into. Inflate is deterministic, so the second
        // decode writes exactly the counted bytes and ends with the counted status; at its own
        // length as the cap, a stream with more output would be `LimitExceeded("output")`.
        let first = first_len(input.len(), cap);
        if let Some(decoded) = fill(input, flags, first, cap)? {
            return Ok(decoded);
        }
        let len = count(input, flags, cap)?;
        fill(input, flags, len, len)?.ok_or(BackendError::LimitExceeded("output"))
    }
}

/// Decodes `input` into one buffer of exactly `len` zero bytes, never grown. `None` when the
/// stream has more output than `len` and `len` is below `cap`; at the cap, that is
/// `LimitExceeded("output")`. The result's capacity is `len`.
fn fill(
    input: &[u8],
    flags: u32,
    len: usize,
    cap: usize,
) -> Result<Option<Decoded<Vec<u8>>>, BackendError> {
    let mut out = mem(jpdf_mem::try_filled(0u8, len))?;
    // 10 504 bytes of state and tables (0.8.9, 64-bit), on the stack; `decompress`
    // allocates nothing. One call decodes until the stream ends, the input ends, the data
    // fails or the buffer is full.
    let mut state = DecompressorOxide::new();
    let (status, read, written) = decompress(&mut state, input, &mut out, 0, flags);
    let status = if status == TINFLStatus::HasMoreOutput {
        let rest = input.get(read..).unwrap_or(&[]);
        status_past_cap(&state, rest, flags)
    } else {
        status
    };
    let status = match status {
        TINFLStatus::Done => DecodeStatus::Complete,
        TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress => {
            if written == 0 {
                return Err(BackendError::Truncated);
            }
            DecodeStatus::Truncated
        }
        // The decoder has more to write than `out` holds.
        TINFLStatus::HasMoreOutput => {
            if len >= cap {
                return Err(BackendError::LimitExceeded("output"));
            }
            return Ok(None);
        }
        other => return Err(failure(other)),
    };
    out.truncate(written);
    Ok(Some(Decoded {
        value: out,
        status,
        usage: DecodeUsage::default(),
    }))
}

/// The counting pass: the exact length of `input`'s output, decoded into a [`WINDOW`]-byte
/// window on the stack and counted, not kept; `LimitExceeded("output")` as soon as the count
/// passes `cap`. It allocates nothing. The window is non-wrapping until it has been filled once,
/// so a distance past the start of the output is `Failed` there as in [`fill`]; after
/// [`WINDOW`] bytes no distance can reach past the start (deflate's largest is [`WINDOW`]), and
/// the window wraps (miniz_oxide's wrapping mode). So the count and the status are the ones a
/// non-wrapping buffer of any length would give. A stream that ends, is cut short or fails
/// returns at once; each pass that continues has filled the window to its end, so it wrote at
/// least one byte, and the loop runs at most `cap / WINDOW + 2` times.
fn count(input: &[u8], flags: u32, cap: usize) -> Result<usize, BackendError> {
    let mut window = [0u8; WINDOW];
    let mut state = DecompressorOxide::new();
    let mut flags = flags;
    let mut in_pos = 0usize;
    let mut out_pos = 0usize;
    let mut total = 0usize;
    loop {
        let rest = input.get(in_pos..).unwrap_or(&[]);
        let (status, read, written) = decompress(&mut state, rest, &mut window, out_pos, flags);
        in_pos = in_pos.saturating_add(read);
        out_pos = out_pos.saturating_add(written);
        total = total.saturating_add(written);
        if total > cap {
            return Err(BackendError::LimitExceeded("output"));
        }
        match status {
            TINFLStatus::HasMoreOutput if out_pos >= WINDOW => {
                out_pos = 0;
                flags &= !inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
            }
            TINFLStatus::Done
            | TINFLStatus::NeedsMoreInput
            | TINFLStatus::FailedCannotMakeProgress => return Ok(total),
            // `HasMoreOutput` with room left in the window is not returned by miniz_oxide
            // 0.8.9; defensive, so the loop can't spin.
            TINFLStatus::HasMoreOutput => {
                return Err(BackendError::Malformed("invalid flate data"));
            }
            other => return Err(failure(other)),
        }
    }
}

/// The error for a status that ends a decode with no result.
fn failure(status: TINFLStatus) -> BackendError {
    match status {
        // Not returned while `TINFL_FLAG_IGNORE_ADLER32` is set.
        TINFLStatus::Adler32Mismatch => BackendError::Malformed("flate Adler-32 mismatch"),
        TINFLStatus::BadParam => BackendError::InvalidArgument("flate decompressor parameters"),
        // `Failed`: a bad block type, code lengths, a distance too far back, a bad zlib header.
        _ => BackendError::Malformed("invalid flate data"),
    }
}

/// On a full buffer, whether the decoder really has output past it: a clone of its state runs,
/// with the rest of the input, on a one-byte output slot on the stack (miniz_oxide's wrapping
/// mode, a buffer of length 1). Any output the stream still holds shows up as a written byte: a
/// literal, or the next byte of a copy (miniz_oxide resumes a copy the full buffer cut off in
/// its copy state, which writes through the slot's mask whatever the distance). That is
/// `HasMoreOutput`; so is a `Failed` probe, defensively (no test input reaches it). Otherwise
/// its status stands:
/// `FailedCannotMakeProgress` for a stored block cut short (it checks for room before input,
/// so it reported `HasMoreOutput` on the full buffer), `Done` for a stream that ends exactly at
/// the buffer's end. No second output buffer exists and at most one byte is decoded past the
/// buffer (PR #724 S3.1). `out` is not changed.
fn status_past_cap(state: &DecompressorOxide, rest: &[u8], flags: u32) -> TINFLStatus {
    let mut slot = [0u8; 1];
    let mut probe = state.clone();
    let wrapping = flags & !inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF;
    let (status, _, written) = decompress(&mut probe, rest, &mut slot, 0, wrapping);
    if written > 0 || status == TINFLStatus::Failed {
        TINFLStatus::HasMoreOutput
    } else {
        status
    }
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
