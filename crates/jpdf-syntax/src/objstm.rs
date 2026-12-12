//! Object streams (ISO 32000-2 §7.5.7): the offset table of an object stream and the bytes of
//! each compressed object in it. Part 1 of #576 reads unfiltered object streams; #1037 decodes
//! the filtered ones with the decoder #1024 brings. Spec: specs/core/xref.md, Object streams.

use std::ops::Range;

use crate::error::{SyntaxError, malformed};
use crate::input::Input;
use crate::lexer::{LexBudget, Parser, Token};
use crate::object::{Object, Stream};
use crate::xref::{CACHE_ENTRY_OVERHEAD, alloc_bytes};
use crate::{Limits, Tolerance, mem};

/// The error of a compressed object whose object stream has a `/Filter`, until #1037.
pub(crate) const FILTERED: SyntaxError = SyntaxError::Unsupported("filtered object streams");

/// The error of a compressed object in an encrypted document: its object stream's data is
/// encrypted (§7.6.2), so it needs the decoding step of #1037.
pub(crate) const ENCRYPTED: SyntaxError =
    SyntaxError::Unsupported("compressed objects in an encrypted document");

/// The error of a type 2 entry whose index doesn't fit in 16 bits (`Entry` keeps the index in
/// its 16-bit generation field).
pub(crate) const WIDE: SyntaxError = SyntaxError::Unsupported("object stream index past 65535");

/// The offset table of one object stream, read once and cached within the retained-bytes limit.
#[derive(Debug)]
pub(crate) struct Table {
    /// Where the object stream object starts in the file, for the errors about its table.
    at: usize,
    /// Per index: the object number and the absolute offset in the file of its object, the
    /// offsets strictly increasing.
    pairs: Vec<(u32, u32)>,
    /// The end of the stream's data in the file.
    end: usize,
    /// Where the object stream object ends in the file (after its body), for its span.
    object_end: usize,
}

impl Table {
    /// Reads the table of `stream`, the object stream object at `at` (ending at `object_end`) in
    /// `data`, the file: its
    /// dictionary (no filter, `/N` and `/First`; a `/Type` other than `/ObjStm` noted), then its
    /// `/N` pairs of integers. Every byte lexed is checked against the lexing budget before any
    /// answer.
    pub(crate) fn read(
        data: Input<'_>,
        stream: &Stream,
        (at, object_end): (usize, usize),
        limits: &Limits,
        budget: &LexBudget,
    ) -> Result<Self, SyntaxError> {
        let dict = &stream.dict;
        // A repeated key read here is noted in `budget`, so a resolve that fails takes it back.
        // ISO 32000-2 §7.5.7 Table 16 requires `/Type /ObjStm`; qpdf, mutool and pdfinfo read
        // the stream whatever `/Type` holds, absent included (#1038; the engine table
        // tests/engines/objstm_type.tsv), so any other value is read alike and noted.
        if budget.get(dict, b"Type").and_then(Object::as_name) != Some(b"ObjStm") {
            budget.note(Tolerance::ObjStmType);
        }
        match budget.get(dict, b"Filter") {
            None => {}
            Some(Object::Array(filters)) if filters.is_empty() => {}
            Some(_) => return Err(FILTERED),
        }
        let count = |key: &[u8]| {
            budget
                .get(dict, key)
                .and_then(Object::as_integer)
                .and_then(|v| usize::try_from(v).ok())
        };
        let n = count(b"N").ok_or_else(|| malformed("invalid /N in object stream", at))?;
        let first = count(b"First")
            .filter(|f| *f <= stream.data.len())
            .ok_or_else(|| malformed("invalid /First in object stream", at))?;
        // The pairs lie in the data before `/First`: the lexer sees nothing past it.
        let table_end = stream
            .data
            .start
            .checked_add(first)
            .filter(|e| *e <= stream.data.end)
            .ok_or_else(|| malformed("invalid /First in object stream", at))?;
        let head = data
            .prefix(table_end)
            .ok_or_else(|| malformed("invalid /First in object stream", at))?;
        let mut p = Parser::new(head, stream.data.start, limits, budget);
        let read = read_pairs(&mut p, n, first, stream, at);
        let pairs = answer(&p, read)?;
        Ok(Self {
            at,
            pairs,
            end: stream.data.end,
            object_end,
        })
    }

    /// The object stream object's span in the file: where it starts and where it ends.
    pub(crate) fn span(&self) -> (usize, usize) {
        (self.at, self.object_end)
    }

    /// The bytes of the object at `index`, which must be object `num`: from its offset to the
    /// next object's offset, or to the end of the data for the last one (§7.5.7: the objects
    /// follow each other at increasing offsets).
    pub(crate) fn slot(&self, index: u16, num: u32) -> Result<Range<usize>, SyntaxError> {
        let i = usize::from(index);
        let &(holds, start) = self
            .pairs
            .get(i)
            .ok_or_else(|| malformed("object stream index past /N", self.at))?;
        let start = usize::try_from(start).unwrap_or(usize::MAX);
        if holds != num {
            return Err(malformed("object stream does not hold the object", start));
        }
        let end = match self.pairs.get(i.saturating_add(1)) {
            Some(&(_, next)) => usize::try_from(next).unwrap_or(usize::MAX),
            None => self.end,
        };
        Ok(start..end)
    }

    /// Bytes this table keeps alive in the cache, counted as a cached object is: the entry, the
    /// `Arc` holding the table and its counters, and the pairs by capacity.
    pub(crate) fn retained_cost(&self) -> u64 {
        let size = |n: usize| u64::try_from(n).unwrap_or(u64::MAX);
        let pairs = size(self.pairs.capacity()).saturating_mul(size(size_of::<(u32, u32)>()));
        CACHE_ENTRY_OVERHEAD
            .saturating_add(alloc_bytes(size(size_of::<Self>()).saturating_add(16)))
            .saturating_add(alloc_bytes(pairs))
    }
}

/// The `n` pairs `number offset` at the parser's position: each a non-negative integer, the
/// number in `u32`, the offset relative to `/First` and inside the data, each offset past the
/// one before. The vector grows only as pairs are read, so a huge `/N` allocates nothing until
/// its integers are there.
fn read_pairs(
    p: &mut Parser<'_, '_>,
    n: usize,
    first: usize,
    stream: &Stream,
    at: usize,
) -> Result<Vec<(u32, u32)>, SyntaxError> {
    let bad = || malformed("invalid object stream offset table", at);
    let mut pairs = Vec::new();
    let mut last: Option<usize> = None;
    for _ in 0..n {
        let mut integer = || match p.lexer.next_token() {
            Ok(Some(Token::Integer(v))) => u64::try_from(v).map_err(|_| bad()),
            Ok(_) => Err(bad()),
            Err(e) => Err(e.into()),
        };
        let num = u32::try_from(integer()?).map_err(|_| bad())?;
        let offset = usize::try_from(integer()?).map_err(|_| bad())?;
        // An object needs at least one byte, so its offset is before the data's end.
        let start = first
            .checked_add(offset)
            .filter(|s| *s < stream.data.len())
            .and_then(|s| stream.data.start.checked_add(s))
            .ok_or_else(|| malformed("object stream offset past its data", at))?;
        if last.is_some_and(|l| start <= l) {
            return Err(malformed("object stream offsets not increasing", at));
        }
        last = Some(start);
        let start = u32::try_from(start).map_err(|_| bad())?;
        mem::push(&mut pairs, (num, start))?;
    }
    Ok(pairs)
}

/// Parses the compressed object whose bytes are `slot` of `data`, the file. The lexer sees
/// nothing past the slot, so no object reads into the next one, and the slot holds the one
/// value and nothing else: a token after it (a cut reference's generation, `stream` after a
/// dictionary, §7.5.7, other bytes) is malformed. Every byte lexed is checked against the
/// lexing budget before the answer.
pub(crate) fn parse(
    data: Input<'_>,
    slot: Range<usize>,
    limits: &Limits,
    budget: &LexBudget,
) -> Result<Object, SyntaxError> {
    let Some(bytes) = data.prefix(slot.end) else {
        return Err(malformed("object stream offset past its data", slot.start));
    };
    let mut p = Parser::new(bytes, slot.start, limits, budget);
    let value = p
        .parse_object()
        .map_err(SyntaxError::from)
        .and_then(|value| match p.lexer.next_token()? {
            None => Ok(value),
            Some(_) => Err(malformed(
                "object stream slot holds more than one value",
                slot.start,
            )),
        });
    answer(&p, value)
}

/// `read`, once every byte `p` lexed for it is checked against the lexing budget (P11: every
/// answer comes after that check). A refused memory charge is the answer as it is: the check
/// would read the gauge once more after the refusal. So is `NeedData` (ADR 0045 point 2), which
/// is no answer: a token's first byte can be charged before the read of the next one needs a
/// missing chunk (`<` as a chunk's last byte), and the rerun lexes and checks those bytes again.
fn answer<T>(p: &Parser<'_, '_>, read: Result<T, SyntaxError>) -> Result<T, SyntaxError> {
    match read {
        Err(e) if e == mem::MEMORY => Err(e),
        Err(e @ SyntaxError::NeedData(_)) => Err(e),
        read => {
            p.lexer.check_budget()?;
            read
        }
    }
}
