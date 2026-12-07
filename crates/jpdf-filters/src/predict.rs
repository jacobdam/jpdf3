//! The parameters of LZWDecode and FlateDecode (ISO 32000-2 §7.4.4.3, Table 8) and the
//! predictor stage they share (§7.4.4.4). Spec: specs/core/filters.md, items 3 and 4.

use jpdf_syntax::{Dict, Object};

use crate::ascii::Count;
use crate::chain::entry;
use crate::error::{FilterError, malformed};

/// A predictor's algorithm family (Table 8, `/Predictor`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// 2: TIFF Predictor 2, each sample less the sample `/Colors` before it in its row.
    Tiff,
    /// 10 to 15: PNG, the algorithm chosen per row by the row's first byte (§7.4.4.4).
    Png,
}

/// A predictor and the row layout it works on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Predictor {
    pub(crate) kind: Kind,
    pub(crate) colors: u64,
    pub(crate) bits: u32,
    pub(crate) columns: u64,
}

/// LZWDecode's or FlateDecode's parameters (Table 8).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Parms {
    /// `/EarlyChange` (LZWDecode only): 1, the default, or 0.
    pub(crate) early_change: bool,
    /// `/Predictor` 1 (the default) is `None`.
    pub(crate) predictor: Option<Predictor>,
}

/// An integer entry of the parameter dictionary, `None` when absent or null (§7.3.7).
fn int(d: Option<&Dict>, key: &[u8], what: &'static str) -> Result<Option<i64>, FilterError> {
    match d.and_then(|d| entry(d, key)) {
        None => Ok(None),
        Some(Object::Integer(i)) => Ok(Some(*i)),
        Some(Object::Ref(_)) => Err(FilterError::Unsupported("indirect /DecodeParms entry")),
        Some(_) => Err(malformed(what, 0)),
    }
}

/// Reads Table 8's entries from a stage's parameter dictionary (`None`: every default).
/// Every entry is checked, whether or not the predictor uses it:
/// - `/Predictor`: 1, 2 or 10 to 15 (default 1).
/// - `/Colors`: 1 or more (default 1). `/Columns`: 1 or more (default 1).
/// - `/BitsPerComponent`: 1, 2, 4, 8 or 16 (default 8).
/// - `/EarlyChange`: 0 or 1 (default 1).
///
/// Each must be an integer; another type is `Malformed`, a reference `Unsupported`.
pub(crate) fn parms(d: Option<&Dict>) -> Result<Parms, FilterError> {
    let not_int = "/DecodeParms entry is not an integer";
    let kind = match int(d, b"Predictor", not_int)?.unwrap_or(1) {
        1 => None,
        2 => Some(Kind::Tiff),
        10..=15 => Some(Kind::Png),
        _ => return Err(malformed("/Predictor is not 1, 2 or 10 to 15", 0)),
    };
    let at_least_one = |key: &[u8], what| -> Result<u64, FilterError> {
        match int(d, key, not_int)? {
            None => Ok(1),
            Some(v) => u64::try_from(v)
                .ok()
                .filter(|v| *v >= 1)
                .ok_or(malformed(what, 0)),
        }
    };
    let colors = at_least_one(b"Colors", "/Colors is below 1")?;
    let columns = at_least_one(b"Columns", "/Columns is below 1")?;
    let bits = match int(d, b"BitsPerComponent", not_int)?.unwrap_or(8) {
        b @ (1 | 2 | 4 | 8 | 16) => u32::try_from(b).unwrap_or(8),
        _ => {
            return Err(malformed("/BitsPerComponent is not 1, 2, 4, 8 or 16", 0));
        }
    };
    let early_change = match int(d, b"EarlyChange", not_int)?.unwrap_or(1) {
        0 => false,
        1 => true,
        _ => return Err(malformed("/EarlyChange is not 0 or 1", 0)),
    };
    Ok(Parms {
        early_change,
        predictor: kind.map(|kind| Predictor {
            kind,
            colors,
            bits,
            columns,
        }),
    })
}

impl Predictor {
    /// Bits per sample group: `/Colors` × `/BitsPerComponent` (`None` past `u64`).
    fn group_bits(&self) -> Option<u64> {
        self.colors.checked_mul(u64::from(self.bits))
    }

    /// The row layout: input bytes per row (PNG rows start with their algorithm byte) and
    /// output bytes per row (`/Columns` sample groups rounded up to a whole byte, §7.4.4.4).
    /// `None` when a row passes `usize`: no input is that long.
    fn layout(&self) -> Option<(usize, usize)> {
        let row = self.group_bits()?.checked_mul(self.columns)?.div_ceil(8);
        let input_row = match self.kind {
            Kind::Tiff => row,
            Kind::Png => row.checked_add(1)?,
        };
        Some((usize::try_from(input_row).ok()?, usize::try_from(row).ok()?))
    }

    /// The counting pass: checks `input`'s rows and counts the output into `count`, which
    /// stops at its cap row by row. `Malformed`: a PNG row whose algorithm byte is above 4
    /// (offset of that byte), or a last row cut short (offset of its first byte). A row longer
    /// than the whole input is a last row cut short, so its size never reaches an allocation.
    pub(crate) fn count(&self, input: &[u8], count: &mut Count) -> Result<(), FilterError> {
        let Some((input_row, row)) = self.layout().filter(|(i, _)| *i > 0) else {
            return match input.is_empty() {
                true => Ok(()),
                false => Err(cut_short(0)),
            };
        };
        let mut rows = input.chunks_exact(input_row);
        for (r, bytes) in rows.by_ref().enumerate() {
            if self.kind == Kind::Png && bytes.first().is_some_and(|t| *t > 4) {
                return Err(malformed(
                    "PNG predictor: row algorithm byte above 4",
                    r.saturating_mul(input_row),
                ));
            }
            count.add(row)?;
        }
        match rows.remainder().len() {
            0 => Ok(()),
            n => Err(cut_short(input.len().saturating_sub(n))),
        }
    }

    /// The filling pass over `input`, already checked by [`Predictor::count`], into `out`, of
    /// exactly the counted length.
    pub(crate) fn fill(&self, input: &[u8], out: &mut [u8]) -> Result<(), FilterError> {
        let Some((input_row, row)) = self.layout().filter(|(i, _)| *i > 0) else {
            return Ok(());
        };
        let rows = input.chunks_exact(input_row).zip(out.chunks_exact_mut(row));
        match self.kind {
            Kind::Png => {
                // §7.4.4.4 with the PNG specification's filter types: the byte distance to the
                // left neighbor is the bytes of one sample group, at least 1.
                let group = self.group_bits().unwrap_or(8).div_ceil(8).max(1);
                let bpp = usize::try_from(group).unwrap_or(usize::MAX);
                let mut prev: &[u8] = &[];
                for (src, dst) in rows {
                    let (&tag, src) = src.split_first().ok_or(MISMATCH)?;
                    png_row(tag, src, prev, dst, bpp)?;
                    prev = dst;
                }
            }
            Kind::Tiff => {
                for (src, dst) in rows {
                    dst.copy_from_slice(src);
                    self.tiff_row(dst);
                }
            }
        }
        Ok(())
    }

    /// TIFF Predictor 2 on one row, in place: each sample from the `/Colors`-th on adds the
    /// sample `/Colors` before it, modulo 2^`/BitsPerComponent`. Bits after the last sample
    /// (the row's padding to a whole byte) are set to zero, as qpdf and mutool set them.
    fn tiff_row(&self, row: &mut [u8]) {
        let samples = self.colors.saturating_mul(self.columns);
        let colors = self.colors;
        let mut k = colors;
        while k < samples {
            let left = sample(row, k.wrapping_sub(colors), self.bits);
            let here = sample(row, k, self.bits);
            set_sample(row, k, self.bits, here.wrapping_add(left));
            k = k.saturating_add(1);
        }
        // Only the last byte holds padding: the row is the samples rounded up to a byte.
        let used = u32::try_from(samples.saturating_mul(u64::from(self.bits)) % 8).unwrap_or(0);
        if let (Some(last), 1..) = (row.last_mut(), used) {
            *last &= !(u8::MAX.wrapping_shr(used));
        }
    }
}

/// The count and fill passes disagreed (they read the same rows, so this never happens).
const MISMATCH: FilterError = FilterError::Malformed {
    what: "predictor: row layout changed between passes",
    offset: 0,
};

fn cut_short(at: usize) -> FilterError {
    malformed("predictor: last row cut short", at)
}

/// The `bits`-bit sample number `k` of `row` (high-order bits first; 16-bit samples are
/// big-endian). Out of the row: 0.
fn sample(row: &[u8], k: u64, bits: u32) -> u16 {
    let bit = k.saturating_mul(u64::from(bits));
    let Ok(byte) = usize::try_from(bit / 8) else {
        return 0;
    };
    let get = |i: usize| row.get(i).copied().unwrap_or(0);
    match bits {
        16 => u16::from_be_bytes([get(byte), get(byte.saturating_add(1))]),
        8 => u16::from(get(byte)),
        _ => {
            let shift = 8u32
                .wrapping_sub(bits)
                .wrapping_sub(u32::try_from(bit % 8).unwrap_or(0));
            u16::from(get(byte).wrapping_shr(shift) & mask(bits))
        }
    }
}

/// Sets sample `k` to `value` modulo 2^`bits`.
fn set_sample(row: &mut [u8], k: u64, bits: u32, value: u16) {
    let bit = k.saturating_mul(u64::from(bits));
    let Ok(byte) = usize::try_from(bit / 8) else {
        return;
    };
    match bits {
        16 => {
            let [hi, lo] = value.to_be_bytes();
            if let Some(b) = row.get_mut(byte) {
                *b = hi;
            }
            if let Some(b) = row.get_mut(byte.saturating_add(1)) {
                *b = lo;
            }
        }
        _ => {
            let shift = 8u32
                .wrapping_sub(bits)
                .wrapping_sub(u32::try_from(bit % 8).unwrap_or(0));
            let m = mask(bits).wrapping_shl(shift);
            let v = u8::try_from(value & u16::from(mask(bits)))
                .unwrap_or(0)
                .wrapping_shl(shift);
            if let Some(b) = row.get_mut(byte) {
                *b = (*b & !m) | v;
            }
        }
    }
}

/// The low `bits` bits set (`bits` is 1, 2, 4 or 8).
fn mask(bits: u32) -> u8 {
    u8::try_from(1u16.wrapping_shl(bits).wrapping_sub(1)).unwrap_or(u8::MAX)
}

/// One PNG row (filter types 0 None, 1 Sub, 2 Up, 3 Average, 4 Paeth): `dst[i]` is `src[i]`
/// plus the prediction from the byte `bpp` to the left (a), the byte above (b) and the byte
/// above that one (c), each 0 outside the image, modulo 256.
fn png_row(
    tag: u8,
    src: &[u8],
    prev: &[u8],
    dst: &mut [u8],
    bpp: usize,
) -> Result<(), FilterError> {
    for (i, &x) in src.iter().enumerate() {
        let left = i.checked_sub(bpp);
        let a = left.and_then(|j| dst.get(j)).copied().unwrap_or(0);
        let b = prev.get(i).copied().unwrap_or(0);
        let c = left.and_then(|j| prev.get(j)).copied().unwrap_or(0);
        let p = match tag {
            0 => 0,
            1 => a,
            2 => b,
            3 => u8::try_from(u16::from(a).wrapping_add(u16::from(b)) / 2).unwrap_or(0),
            4 => paeth(a, b, c),
            _ => return Err(MISMATCH),
        };
        let slot = dst.get_mut(i).ok_or(MISMATCH)?;
        *slot = x.wrapping_add(p);
    }
    Ok(())
}

/// The Paeth predictor: of a, b and c, the one nearest a + b − c, ties in that order.
pub(crate) fn paeth(a: u8, b: u8, c: u8) -> u8 {
    let p = i16::from(a)
        .wrapping_add(i16::from(b))
        .wrapping_sub(i16::from(c));
    let pa = p.wrapping_sub(i16::from(a)).unsigned_abs();
    let pb = p.wrapping_sub(i16::from(b)).unsigned_abs();
    let pc = p.wrapping_sub(i16::from(c)).unsigned_abs();
    if pa <= pb && pa <= pc {
        a
    } else if pb <= pc {
        b
    } else {
        c
    }
}
