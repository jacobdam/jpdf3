//! The decoders that need no backend: ASCIIHexDecode (ISO 32000-2 §7.4.2), ASCII85Decode
//! (§7.4.3) and RunLengthDecode (§7.4.5). Spec: specs/core/filters.md, item 3.
//!
//! Each decoder runs twice over the same input with the same code: once into [`Count`], which
//! only counts the output and stops at the cap, then into [`Fill`], which writes into a buffer of
//! exactly the counted length. So the output never grows and is never larger than the count
//! that was checked against the limits before it was allocated.

use jpdf_syntax::{Tolerance, Tolerances};

use crate::error::{FilterError, malformed};

/// Where a decoder's output goes.
pub(crate) trait Sink {
    /// Appends `bytes`.
    fn put(&mut self, bytes: &[u8]) -> Result<(), FilterError>;
    /// Appends `n` copies of `byte`.
    fn repeat(&mut self, byte: u8, n: usize) -> Result<(), FilterError>;
}

/// The error a [`Count`] returns when the output would pass its cap; the pipeline replaces it
/// with the limit that set the cap.
pub(crate) const OVER_CAP: FilterError = FilterError::LimitExceeded("decoded bytes");

/// Counts the output without keeping it, failing with [`OVER_CAP`] as soon as it would pass
/// `cap` (so a bomb stops after reading at most the bytes that reach the cap).
#[derive(Debug)]
pub(crate) struct Count {
    pub(crate) n: usize,
    pub(crate) cap: usize,
}

impl Count {
    pub(crate) fn add(&mut self, k: usize) -> Result<(), FilterError> {
        match self.n.checked_add(k).filter(|n| *n <= self.cap) {
            Some(n) => {
                self.n = n;
                Ok(())
            }
            None => Err(OVER_CAP),
        }
    }
}

impl Sink for Count {
    fn put(&mut self, bytes: &[u8]) -> Result<(), FilterError> {
        self.add(bytes.len())
    }

    fn repeat(&mut self, _: u8, n: usize) -> Result<(), FilterError> {
        self.add(n)
    }
}

/// Writes into a buffer sized by a [`Count`] pass over the same input.
#[derive(Debug)]
pub(crate) struct Fill<'b> {
    pub(crate) buf: &'b mut [u8],
    pub(crate) pos: usize,
}

impl Fill<'_> {
    fn next(&mut self, k: usize) -> Result<&mut [u8], FilterError> {
        let end = self.pos.checked_add(k).ok_or(OVER_CAP)?;
        let out = self.buf.get_mut(self.pos..end).ok_or(OVER_CAP)?;
        self.pos = end;
        Ok(out)
    }
}

impl Sink for Fill<'_> {
    fn put(&mut self, bytes: &[u8]) -> Result<(), FilterError> {
        self.next(bytes.len())?.copy_from_slice(bytes);
        Ok(())
    }

    fn repeat(&mut self, byte: u8, n: usize) -> Result<(), FilterError> {
        self.next(n)?.fill(byte);
        Ok(())
    }
}

/// White space (ISO 32000-2 Table 1), which both ASCII filters ignore.
fn is_white(b: u8) -> bool {
    matches!(b, 0 | b'\t' | b'\n' | 0x0c | b'\r' | b' ')
}

/// ASCIIHexDecode (§7.4.2): pairs of hexadecimal digits (either case), white space ignored,
/// `>` ends the data (what follows it is not read). An odd final digit is followed by an
/// implied 0. Any other byte is `Malformed`.
///
/// No `>` is `Malformed`, except where qpdf and mutool agree (#985's engine table): when
/// `lenient` (no stage of the chain has a parameter dictionary: qpdf decodes no chain whose
/// ASCIIHexDecode stage has one), the
/// input ends after a whole number of pairs and holds no NUL (which qpdf refuses and mutool
/// skips), it is read to its end with `FilterEodMissing`.
pub(crate) fn ascii_hex(
    input: &[u8],
    lenient: bool,
    sink: &mut dyn Sink,
) -> Result<Tolerances, FilterError> {
    let mut high: Option<u8> = None;
    let mut nul = false;
    for (at, &b) in input.iter().enumerate() {
        let digit = match b {
            b'0'..=b'9' => b.wrapping_sub(b'0'),
            b'a'..=b'f' => b.wrapping_sub(b'a' - 10),
            b'A'..=b'F' => b.wrapping_sub(b'A' - 10),
            b'>' => {
                if let Some(h) = high {
                    sink.put(&[h << 4])?;
                }
                return Ok(Tolerances::NONE);
            }
            _ if is_white(b) => {
                nul |= b == 0;
                continue;
            }
            _ => return Err(malformed("ASCIIHexDecode: not a hexadecimal digit", at)),
        };
        match high.take() {
            Some(h) => sink.put(&[h << 4 | digit])?,
            None => high = Some(digit),
        }
    }
    if lenient && high.is_none() && !nul {
        return Ok(Tolerances::NONE.with(Tolerance::FilterEodMissing));
    }
    Err(malformed("ASCIIHexDecode: no > at the end", input.len()))
}

/// ASCII85Decode (§7.4.3): groups of five characters `!` to `u` give four bytes, base 85 with
/// the first character most significant; `z` in place of a whole group gives four zero bytes;
/// white space is ignored; `~>` ends the data (what follows it is not read). A final partial
/// group of n characters (2 to 4) is padded with `u` and gives n − 1 bytes. `Malformed`: any
/// other byte, `z` inside a group, a group (or padded final group) above 2³² − 1, a final group
/// of one character, `~` not followed at once by `>`, or no `~>`.
pub(crate) fn ascii85(input: &[u8], sink: &mut dyn Sink) -> Result<Tolerances, FilterError> {
    let mut group = [0u8; 5];
    let mut n = 0usize;
    let mut bytes = input.iter().enumerate();
    while let Some((at, &b)) = bytes.next() {
        match b {
            b'!'..=b'u' => {
                if let Some(slot) = group.get_mut(n) {
                    *slot = b.wrapping_sub(b'!');
                }
                n = n.saturating_add(1);
                if n == 5 {
                    sink.put(&group_value(&group, at)?)?;
                    n = 0;
                }
            }
            b'z' if n == 0 => sink.repeat(0, 4)?,
            b'z' => return Err(malformed("ASCII85Decode: z inside a group", at)),
            b'~' => {
                if !matches!(bytes.next(), Some((_, b'>'))) {
                    return Err(malformed("ASCII85Decode: ~ not followed by >", at));
                }
                return match n {
                    0 => Ok(Tolerances::NONE),
                    1 => Err(malformed("ASCII85Decode: final group of one character", at)),
                    _ => {
                        for slot in group.iter_mut().skip(n) {
                            *slot = b'u' - b'!';
                        }
                        let value = group_value(&group, at)?;
                        sink.put(value.get(..n.saturating_sub(1)).unwrap_or_default())?;
                        Ok(Tolerances::NONE)
                    }
                };
            }
            _ if is_white(b) => {}
            _ => return Err(malformed("ASCII85Decode: not a base-85 character", at)),
        }
    }
    Err(malformed("ASCII85Decode: no ~> at the end", input.len()))
}

/// The four bytes of a group of five base-85 digits (each 0 to 84), most significant first.
fn group_value(group: &[u8; 5], at: usize) -> Result<[u8; 4], FilterError> {
    let mut value: u64 = 0;
    for &d in group {
        // At most 85⁵ − 1 < 2³³, so neither step can overflow a u64.
        value = value.saturating_mul(85).saturating_add(u64::from(d));
    }
    u32::try_from(value)
        .map(u32::to_be_bytes)
        .map_err(|_| malformed("ASCII85Decode: group above 2^32 - 1", at))
}

/// RunLengthDecode (§7.4.5): a length byte L, then for L in 0 to 127 the next L + 1 bytes
/// literally, for L in 129 to 255 the next byte 257 − L times; L = 128 ends the data (what
/// follows it is not read). A run cut short by the end of the input, or no 128, is
/// `Malformed` (no tolerance yet: #1324).
pub(crate) fn run_length(input: &[u8], sink: &mut dyn Sink) -> Result<Tolerances, FilterError> {
    let mut at = 0usize;
    while let Some(&len) = input.get(at) {
        let body = at.saturating_add(1);
        match len {
            0..=127 => {
                let end = body.saturating_add(usize::from(len)).saturating_add(1);
                let run = input
                    .get(body..end)
                    .ok_or(malformed("RunLengthDecode: literal run cut short", at))?;
                sink.put(run)?;
                at = end;
            }
            128 => return Ok(Tolerances::NONE),
            _ => {
                let &byte = input
                    .get(body)
                    .ok_or(malformed("RunLengthDecode: repeat run cut short", at))?;
                sink.repeat(byte, 257usize.saturating_sub(usize::from(len)))?;
                at = body.saturating_add(1);
            }
        }
    }
    Err(malformed("RunLengthDecode: no 128 at the end", input.len()))
}
