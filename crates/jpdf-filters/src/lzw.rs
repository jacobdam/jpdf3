//! LZWDecode (ISO 32000-2 §7.4.4.2). Spec: specs/core/filters.md, item 3.
//!
//! Like the other decoders it runs twice into a [`Sink`]: a counting pass, then a filling pass.
//! The code table is a fixed array (no allocation): each entry is its prefix code, its last
//! byte and its length, and a code's string is rebuilt backwards into a fixed buffer.

use crate::ascii::Sink;
use crate::error::{FilterError, malformed};

/// The clear-table code (§7.4.4.2).
const CLEAR: u16 = 256;
/// The end-of-data code.
const EOD: u16 = 257;
/// The first code the table assigns after a clear.
const FIRST: u16 = 258;
/// One past the last entry: "entry 4095 is the last entry of the LZW table".
const TABLE: u16 = 4096;
/// The longest string an entry holds: each entry from 258 on is one byte longer than an earlier
/// one, so at most `TABLE - FIRST + 1` bytes.
const LONGEST: usize = 4096;

/// The code width for the next code read, with `next` entries defined (§7.4.4.2; Table 8):
/// 9 bits, then 10 from the code after entry 511 is created, 11 after 1023, 12 after 2047, and
/// never more. `/EarlyChange 1` (the default) moves each change one code earlier.
///
/// The decoder creates an entry one code later than the encoder (an entry needs the first byte
/// of the code after it), so with `/EarlyChange 1` the 10-bit codes start once the decoder has
/// 511 entries, and with 0 once it has 512.
pub(crate) fn width(next: u16, early_change: bool) -> u32 {
    let n = next.saturating_add(u16::from(early_change));
    match n {
        0..512 => 9,
        512..1024 => 10,
        1024..2048 => 11,
        _ => 12,
    }
}

/// Reads codes of a given width, high-order bit first (§7.4.4.2).
struct Bits<'a> {
    input: &'a [u8],
    /// The next byte to load.
    at: usize,
    /// Loaded bits not yet read, in the low `held` bits.
    acc: u32,
    held: u32,
}

impl Bits<'_> {
    /// The next `width`-bit code (9 to 12), or `None` when fewer than `width` bits are left.
    fn read(&mut self, width: u32) -> Option<u16> {
        while self.held < width {
            let &b = self.input.get(self.at)?;
            self.at = self.at.saturating_add(1);
            // `held` < 12 here, so the accumulator keeps at most 19 bits.
            self.acc = self.acc.wrapping_shl(8) | u32::from(b);
            self.held = self.held.wrapping_add(8);
        }
        self.held = self.held.wrapping_sub(width);
        let code = self.acc.wrapping_shr(self.held) & 0xfff;
        self.acc &= (1u32.wrapping_shl(self.held)).wrapping_sub(1);
        u16::try_from(code).ok()
    }

    /// The offset of the byte holding the next unread bit.
    fn offset(&self) -> usize {
        self.at
            .saturating_sub(usize::try_from(self.held.div_ceil(8)).unwrap_or(0))
    }
}

/// The code table: entries 0 to 255 are the single bytes, 256 and 257 are the control codes,
/// 258 to 4095 are added as the data is read.
struct Table {
    prefix: [u16; TABLE as usize],
    last: [u8; TABLE as usize],
    len: [u16; TABLE as usize],
    next: u16,
}

impl Table {
    fn new() -> Self {
        let mut t = Self {
            prefix: [0; TABLE as usize],
            last: [0; TABLE as usize],
            len: [0; TABLE as usize],
            next: FIRST,
        };
        for (code, (last, len)) in t
            .last
            .iter_mut()
            .zip(t.len.iter_mut())
            .enumerate()
            .take(256)
        {
            *last = u8::try_from(code).unwrap_or(0);
            *len = 1;
        }
        t
    }

    /// Writes the string of the defined `code` into the front of `buf`; returns its length.
    fn string(&self, code: u16, buf: &mut [u8; LONGEST]) -> usize {
        let len = usize::from(self.len.get(usize::from(code)).copied().unwrap_or(0));
        let mut k = usize::from(code);
        for slot in buf.iter_mut().take(len).rev() {
            *slot = self.last.get(k).copied().unwrap_or(0);
            k = usize::from(self.prefix.get(k).copied().unwrap_or(0));
        }
        len
    }

    /// Adds the entry `prefix` + `byte` (the caller checked the table has room).
    fn add(&mut self, prefix: u16, byte: u8) {
        let at = usize::from(self.next);
        let len = self
            .len
            .get(usize::from(prefix))
            .copied()
            .unwrap_or(0)
            .saturating_add(1);
        if let (Some(p), Some(l), Some(n)) = (
            self.prefix.get_mut(at),
            self.last.get_mut(at),
            self.len.get_mut(at),
        ) {
            (*p, *l, *n) = (prefix, byte, len);
        }
        self.next = self.next.saturating_add(1);
    }
}

/// LZWDecode (§7.4.4.2): codes of 9 to 12 bits ([`width`]), high-order bit first. 256 clears
/// the table, 257 ends the data (what follows it is not read). A code below the next free
/// entry outputs its string; the code equal to it (the string of the code before, then that
/// string's first byte) is valid only after another code. Each code read after another adds
/// one entry: the previous code's string and the first byte of this code's.
///
/// `Malformed`: a code past the table (above the next free entry, or equal to it with no code
/// before it since the start or a clear), a code that would add an entry to a full table
/// (4096 entries) instead of a clear, or no 257 before the input ends (including a last code cut
/// short). Offsets are those of the byte holding the code's first bit.
pub(crate) fn lzw(
    input: &[u8],
    early_change: bool,
    sink: &mut dyn Sink,
) -> Result<(), FilterError> {
    let mut bits = Bits {
        input,
        at: 0,
        acc: 0,
        held: 0,
    };
    let mut table = Table::new();
    let mut buf = [0u8; LONGEST];
    let mut prev: Option<u16> = None;
    loop {
        let at = bits.offset();
        let code = bits.read(width(table.next, early_change)).ok_or(malformed(
            "LZWDecode: no EOD code (257) at the end",
            input.len(),
        ))?;
        let len = match (code, prev) {
            (CLEAR, _) => {
                table.next = FIRST;
                prev = None;
                continue;
            }
            (EOD, _) => return Ok(()),
            (c, _) if c < table.next => table.string(c, &mut buf),
            (c, Some(p)) if c == table.next => {
                let n = table.string(p, &mut buf);
                let first = buf.first().copied().unwrap_or(0);
                if let Some(slot) = buf.get_mut(n) {
                    *slot = first;
                }
                n.saturating_add(1)
            }
            _ => return Err(malformed("LZWDecode: code past the table", at)),
        };
        let string = buf.get(..len).unwrap_or_default();
        if let Some(p) = prev {
            if table.next >= TABLE {
                return Err(malformed("LZWDecode: table full without a clear code", at));
            }
            table.add(p, string.first().copied().unwrap_or(0));
        }
        sink.put(string)?;
        prev = Some(code);
    }
}
