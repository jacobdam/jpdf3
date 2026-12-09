//! The `syntax_file_bytes` fuzz template: fuzz bytes read as a declared file length and a list
//! of supplies and reads on `jpdf_syntax::FileBytes` (ADR 0045 task 2, specs/tooling/fuzz.md).
//! Every number is built from an anchor the store cares about (a chunk boundary, the declared
//! length, the chunk count, the top of `usize`) plus a small offset, so the fuzzer reaches each
//! boundary in a few mutations. The crate has no dependencies, so the caller passes the chunk
//! size and the length limit.

/// Header bytes before the operations: the length mode, then eight value bytes.
pub const STORE_HEADER_LEN: usize = 9;
/// Bytes per operation.
pub const STORE_OP_LEN: usize = 5;
/// Operations read per input; later bytes are ignored. Each supply's bytes are at most a chunk
/// plus 256 and only accepted ones (one chunk each) are held, so a case holds and compares a
/// few MiB at most.
pub const MAX_STORE_OPS: usize = 32;

/// One operation on the store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreOp {
    /// Supply `len` bytes as chunk `index`: [`store_byte`] of each offset from `index × chunk`
    /// (wrapping), each XORed with 0xFF when `flipped`.
    Supply {
        index: usize,
        len: usize,
        flipped: bool,
    },
    /// Read `start..end`.
    Read { start: usize, end: usize },
}

/// One case of the `syntax_file_bytes` fuzz target.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoreCase {
    /// The length passed to `FileBytes::new`.
    pub declared: u64,
    /// At most [`MAX_STORE_OPS`] operations, in input order.
    pub ops: Vec<StoreOp>,
}

/// The byte at `offset` of every file the template supplies: a multiplicative hash of the
/// offset, so a byte read from the wrong place differs from the expected one at almost every
/// offset.
pub fn store_byte(offset: usize) -> u8 {
    let [top, ..] = u64::try_from(offset)
        .unwrap_or(u64::MAX)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .to_be_bytes();
    top
}

/// Reads `data` as a [`StoreCase`] for a store of `chunk`-byte chunks (0 reads as 1) and a
/// length limit of `max_len`. A short input reads as if padded with zero bytes.
///
/// - Header: byte 0 selects how bytes 1–8 (`v0`…`v7`) give the declared length, by its value
///   modulo 4: 0, `(v0 mod 8) × chunk + (v1 v2 big-endian) mod chunk`; 1, `max_len − 2 +
///   (v0 mod 5)`; 2, `v0 × chunk + v1` with `v1` read as an `i8`; 3, `v0…v7` as a big-endian
///   `u64`. Sums saturate.
/// - Then [`STORE_OP_LEN`]-byte operations `[k, a, b, c, d]`, at most [`MAX_STORE_OPS`].
///   - `k` even: a supply, flipped when bit 1 of `k` is set. Its index by `a mod 4`: 0, `b`;
///     1, the chunk count plus `b` read as an `i8`; 2, `usize::MAX − b`; 3, `1 << (b mod 64)`
///     (0 when that shift is too wide for `usize`). Its length by `c mod 4`, from the chunk's
///     length (`chunk` for an index at or past the count): 0, that length; 1, that length minus
///     `d + 1`; 2, plus `d + 1`; 3, `d`.
///   - `k` odd: a read from `pos(a, b)` to `pos(c, d)`. `pos(m, v)` is an anchor by `m >> 6`
///     (0, `v × chunk`; 1, the declared length minus `v × chunk`; 2, `v`; 3, `usize::MAX − v`)
///     plus `(m mod 64) − 32`.
pub fn store_from_fuzz_bytes(data: &[u8], chunk: usize, max_len: usize) -> StoreCase {
    let chunk = chunk.max(1);
    let mut header = [0u8; STORE_HEADER_LEN];
    for (dst, src) in header.iter_mut().zip(data) {
        *dst = *src;
    }
    let [mode, v @ ..] = header;
    let [v0, v1, v2, ..] = v;
    let chunk64 = u64::try_from(chunk).unwrap_or(u64::MAX);
    let max64 = u64::try_from(max_len).unwrap_or(u64::MAX);
    let declared = match mode % 4 {
        0 => u64::from(v0 % 8).saturating_mul(chunk64).saturating_add(
            u64::from(u16::from_be_bytes([v1, v2]))
                .checked_rem(chunk64)
                .unwrap_or(0),
        ),
        1 => max64.saturating_sub(2).saturating_add(u64::from(v0 % 5)),
        2 => u64::from(v0)
            .saturating_mul(chunk64)
            .saturating_add_signed(i64::from(i8::from_be_bytes([v1]))),
        _ => u64::from_be_bytes(v),
    };
    let len = usize::try_from(declared).unwrap_or(usize::MAX);
    let count = len.div_ceil(chunk);
    let pos = |m: u8, v: u8| {
        let v = usize::from(v);
        let anchor = match m >> 6 {
            0 => v.saturating_mul(chunk),
            1 => len.saturating_sub(v.saturating_mul(chunk)),
            2 => v,
            _ => usize::MAX.saturating_sub(v),
        };
        anchor.saturating_add_signed(isize::from(m % 64).saturating_sub(32))
    };
    let ops = data
        .get(STORE_HEADER_LEN..)
        .unwrap_or(&[])
        .chunks(STORE_OP_LEN)
        .take(MAX_STORE_OPS)
        .map(|bytes| {
            let mut op = [0u8; STORE_OP_LEN];
            for (dst, src) in op.iter_mut().zip(bytes) {
                *dst = *src;
            }
            let [k, a, b, c, d] = op;
            if k % 2 == 1 {
                return StoreOp::Read {
                    start: pos(a, b),
                    end: pos(c, d),
                };
            }
            let index = match a % 4 {
                0 => usize::from(b),
                1 => count.saturating_add_signed(isize::from(i8::from_be_bytes([b]))),
                2 => usize::MAX.saturating_sub(usize::from(b)),
                _ => 1usize.checked_shl(u32::from(b % 64)).unwrap_or(0),
            };
            let exact = if index < count {
                let start = index.saturating_mul(chunk);
                chunk.min(len.saturating_sub(start))
            } else {
                chunk
            };
            let step = usize::from(d) + 1;
            let len = match c % 4 {
                0 => exact,
                1 => exact.saturating_sub(step),
                2 => exact.saturating_add(step),
                _ => usize::from(d),
            };
            StoreOp::Supply {
                index,
                len,
                flipped: k & 2 != 0,
            }
        })
        .collect();
    StoreCase { declared, ops }
}

/// A supply: index mode and value, length mode and value; `flipped` sets bit 1 of `k`.
fn supply(a: u8, b: u8, c: u8, d: u8, flipped: bool) -> [u8; STORE_OP_LEN] {
    [if flipped { 2 } else { 0 }, a, b, c, d]
}

/// A read from `pos(a, b)` to `pos(c, d)`.
fn read(a: u8, b: u8, c: u8, d: u8) -> [u8; STORE_OP_LEN] {
    [1, a, b, c, d]
}

/// `pos` mode bytes with no offset (32 is offset 0): from a chunk boundary, back from the
/// declared length, absolute, back from `usize::MAX`.
const AT_CHUNK: u8 = 32;
const FROM_END: u8 = 64 + 32;
const ABSOLUTE: u8 = 128 + 32;
const FROM_TOP: u8 = 192 + 32;

fn seed(header: [u8; STORE_HEADER_LEN], ops: &[[u8; STORE_OP_LEN]]) -> Vec<u8> {
    let mut bytes = header.to_vec();
    bytes.extend(ops.iter().flatten());
    bytes
}

/// Seeds for `syntax_file_bytes`: a file of three chunks and a remainder supplied whole and
/// read across a boundary and whole; a missing middle, filled flipped and then supplied again;
/// each supply refusal and the check order (index before length before held); the length one
/// past the limit; the limit itself, read whole while
/// empty; the largest `u64`; an empty file; and a length one short of two chunks.
pub fn store_seeds() -> Vec<(&'static str, Vec<u8>)> {
    let exact = |index: u8| supply(0, index, 0, 0, false);
    vec![
        (
            "three-chunks-and-rest.bin",
            seed(
                [0, 3, 0, 100, 0, 0, 0, 0, 0],
                &[
                    exact(0),
                    exact(1),
                    exact(2),
                    exact(3),
                    read(AT_CHUNK - 1, 1, AT_CHUNK + 1, 1),
                    read(AT_CHUNK, 0, FROM_END, 0),
                    read(FROM_END, 0, FROM_END + 1, 0),
                ],
            ),
        ),
        (
            "missing-middle.bin",
            seed(
                [0, 4, 0, 0, 0, 0, 0, 0, 0],
                &[
                    exact(0),
                    exact(3),
                    read(AT_CHUNK, 0, FROM_END, 0),
                    supply(0, 1, 0, 0, true),
                    read(AT_CHUNK, 1, AT_CHUNK, 2),
                    exact(1),
                    read(AT_CHUNK, 1, AT_CHUNK, 2),
                ],
            ),
        ),
        (
            "refusals.bin",
            seed(
                [0, 2, 0, 7, 0, 0, 0, 0, 0],
                &[
                    supply(1, 0, 0, 0, false),
                    supply(2, 0, 0, 0, false),
                    supply(3, 16, 0, 0, false),
                    supply(0, 0, 1, 0, false),
                    supply(0, 0, 2, 0, false),
                    supply(1, 0, 2, 0, false),
                    supply(1, 0xff, 0, 0, false),
                    supply(0, 2, 3, 0xff, false),
                    exact(2),
                ],
            ),
        ),
        (
            "one-past-the-limit.bin",
            seed([1, 3, 0, 0, 0, 0, 0, 0, 0], &[]),
        ),
        (
            "at-the-limit.bin",
            seed(
                [1, 2, 0, 0, 0, 0, 0, 0, 0],
                &[
                    read(AT_CHUNK, 0, FROM_END, 0),
                    supply(1, 0xff, 0, 0, false),
                    read(FROM_END - 1, 0, FROM_END, 0),
                    read(FROM_TOP, 0, FROM_TOP, 0),
                ],
            ),
        ),
        (
            "largest-u64.bin",
            seed([3, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff], &[]),
        ),
        (
            "empty-file.bin",
            seed(
                [0; STORE_HEADER_LEN],
                &[
                    exact(0),
                    read(ABSOLUTE, 0, ABSOLUTE, 0),
                    read(ABSOLUTE, 0, ABSOLUTE, 1),
                ],
            ),
        ),
        (
            "one-short-of-two-chunks.bin",
            seed(
                [2, 2, 0xff, 0, 0, 0, 0, 0, 0],
                &[
                    exact(1),
                    exact(0),
                    read(FROM_END, 0, AT_CHUNK, 1),
                    read(AT_CHUNK, 1, FROM_END, 0),
                ],
            ),
        ),
    ]
}

#[cfg(test)]
#[path = "store_tests.rs"]
mod tests;
