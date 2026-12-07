//! Cross-reference streams: their dictionary at a section offset and their entries. ISO 32000-2
//! §7.5.8. Spec: specs/core/xref.md.

use crate::Limits;
use crate::error::{SyntaxError, malformed};
use crate::lexer::{Parser, Token};
use crate::mem;
use crate::object::{Dict, Object};
use crate::stream;
use crate::xref::Entry;

/// The widest field `/W` may give, in bytes: a field is read into a `u64`.
pub(crate) const MAX_FIELD_WIDTH: usize = 8;

/// The error of a cross-reference stream with a `/Filter`, until #1024 decodes it through the
/// filter pipeline.
pub(crate) const FILTERED: SyntaxError =
    SyntaxError::Unsupported("filtered cross-reference streams");

/// After the integer at a section offset: the dictionary of `G obj << … /Type /XRef … >>`, the
/// start of a cross-reference stream (ISO 32000-2 §7.5.8.2), with the parser standing after it.
/// Anything else at a `startxref`, `/Prev` or `/XRefStm` offset is not a cross-reference stream
/// (#78), and that includes bytes that fail to lex or parse there: a malformed look-ahead is
/// `None`. A limit error is returned as it is.
pub(crate) fn stream_dict(p: &mut Parser<'_, '_>) -> Result<Option<Dict>, SyntaxError> {
    let found = (|| {
        match (p.lexer.next_token()?, p.lexer.next_token()?) {
            (Some(Token::Integer(_)), Some(Token::Keyword(b"obj"))) => {}
            _ => return Ok(None),
        }
        Ok(match p.parse_object()? {
            Object::Dict(d) if d.get(b"Type").and_then(Object::as_name) == Some(&b"XRef"[..]) => {
                Some(d)
            }
            _ => None,
        })
    })();
    match found {
        Err(SyntaxError::Malformed { .. }) => Ok(None),
        other => other,
    }
}

/// Reads the rest of the cross-reference stream at `offset`, whose dictionary `dict` the parser
/// stands after: the `stream` keyword, the body (§7.3.8; a `/Length` that is a reference is
/// `Unsupported`, since §7.5.8.2 makes every value of this dictionary direct), then its entries,
/// appended to `entries` in file order. Returns the offset just past `endstream`.
pub(crate) fn read_body_and_entries(
    p: &mut Parser<'_, '_>,
    data: &[u8],
    offset: usize,
    dict: &Dict,
    limits: &Limits,
    entries: &mut Vec<Entry>,
    total_entries: &mut usize,
) -> Result<usize, SyntaxError> {
    if !p.lexer.eat_keyword(b"stream")? {
        p.lexer.check_budget()?;
        return Err(malformed("cross-reference stream without data", offset));
    }
    // §7.5.8.2 makes every value here direct; how the engines read an indirect `/Length` is not
    // measured yet (#1027), so it is refused, as every stream section was before #575.
    let mut indirect = false;
    let length = || {
        stream::length_of(dict, |_| {
            indirect = true;
            Ok(stream::Length::Unusable)
        })
    };
    let body = stream::read_body(&mut p.lexer, data, length)?;
    // Every byte lexed up to here was checked (the lexer checks before it answers); the data
    // itself is not lexed: it is read below at constant work per entry, and every record read
    // in the document, a failed `/XRefStm`'s included, counts against `max_xref_entries`.
    p.lexer.check_budget()?;
    if indirect {
        return Err(SyntaxError::Unsupported(
            "indirect /Length of a cross-reference stream",
        ));
    }
    let end = p.lexer.pos();
    match dict.get(b"Filter") {
        None => {}
        Some(Object::Array(filters)) if filters.is_empty() => {}
        Some(_) => return Err(FILTERED),
    }
    let raw = data.get(body).unwrap_or_default();
    read_entries(
        raw,
        dict,
        offset,
        data.len(),
        limits,
        entries,
        total_entries,
    )?;
    Ok(end)
}

/// The entries of a cross-reference stream whose decoded data is `raw` (§7.5.8.2, §7.5.8.3),
/// appended to `entries`. `file_len` is the file's length: a type 1 offset at or past it reads
/// as free, as in a table ([`crate::Tolerance::OffsetPastEnd`]). Each `/Index` subsection's count
/// is added to `total_entries` against `max_xref_entries` once its records are found in the
/// data, before they are read.
pub(crate) fn read_entries(
    raw: &[u8],
    dict: &Dict,
    offset: usize,
    file_len: usize,
    limits: &Limits,
    entries: &mut Vec<Entry>,
    total_entries: &mut usize,
) -> Result<(), SyntaxError> {
    let bad_index = || malformed("invalid /Index in cross-reference stream", offset);
    let w = widths(dict, offset)?;
    let record = w.iter().sum::<usize>();
    // §7.5.8.2: `/Index` defaults to `[0 Size]`.
    let default;
    let pairs: &[Object] = match dict.get(b"Index") {
        None => {
            let size = match dict.get(b"Size") {
                Some(Object::Integer(s)) if *s >= 0 => *s,
                _ => return Err(malformed("cross-reference stream without /Size", offset)),
            };
            default = [Object::Integer(0), Object::Integer(size)];
            &default
        }
        Some(Object::Array(a)) if a.len() % 2 == 0 => a,
        Some(_) => return Err(bad_index()),
    };
    let mut cursor: usize = 0;
    // An even length, checked above: no element is left over.
    for [start, count] in pairs.as_chunks::<2>().0 {
        let start = start
            .as_integer()
            .and_then(|s| u32::try_from(s).ok())
            .ok_or_else(bad_index)?;
        let count = count
            .as_integer()
            .and_then(|c| usize::try_from(c).ok())
            .ok_or_else(bad_index)?;
        // The records must be in the data before their count is charged, so a count only ever
        // stands for records the data holds (R3.1 of PR #1026), read or, after an entry that
        // fails partway, left unread (S4.1): at most the data's length, `/W`'s second width
        // being at least 1.
        count
            .checked_mul(record)
            .and_then(|n| cursor.checked_add(n))
            .filter(|end| *end <= raw.len())
            .ok_or_else(|| malformed("cross-reference stream data too short", offset))?;
        *total_entries = total_entries
            .checked_add(count)
            .filter(|t| *t <= limits.max_xref_entries)
            .ok_or(SyntaxError::LimitExceeded("cross-reference entries"))?;
        let mut num = start;
        for i in 0..count {
            let at = cursor;
            cursor = cursor.saturating_add(record);
            let rec = raw.get(at..cursor).unwrap_or_default();
            mem::push(entries, entry(num, rec, w, file_len, offset)?)?;
            if i.saturating_add(1) < count {
                num = num
                    .checked_add(1)
                    .ok_or_else(|| malformed("object number out of range", offset))?;
            }
        }
    }
    if cursor != raw.len() {
        // Longer data than the entries take: qpdf warns and reads on; a tolerance needs its
        // engine table first (P14, #1025).
        return Err(malformed("cross-reference stream data too long", offset));
    }
    Ok(())
}

/// `/W`: exactly three integers from 0 to [`MAX_FIELD_WIDTH`], the second not 0 (§7.5.8.2: a
/// field of width 0 takes its default, and the second field has none).
fn widths(dict: &Dict, offset: usize) -> Result<[usize; 3], SyntaxError> {
    let bad = || malformed("invalid /W in cross-reference stream", offset);
    let Some(Object::Array(items)) = dict.get(b"W") else {
        return Err(bad());
    };
    let [a, b, c] = items.as_slice() else {
        return Err(bad());
    };
    let mut w = [0; 3];
    for (slot, item) in w.iter_mut().zip([a, b, c]) {
        *slot = item
            .as_integer()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= MAX_FIELD_WIDTH)
            .ok_or_else(bad)?;
    }
    if w[1] == 0 {
        return Err(bad());
    }
    Ok(w)
}

/// One entry of object `num` from its record `rec` of `w` field widths (§7.5.8.3, Table 18).
fn entry(
    num: u32,
    rec: &[u8],
    w: [usize; 3],
    file_len: usize,
    offset: usize,
) -> Result<Entry, SyntaxError> {
    let (f1, rest) = rec.split_at_checked(w[0]).unwrap_or_default();
    let (f2, f3) = rest.split_at_checked(w[1]).unwrap_or_default();
    // A type field of width 0 defaults to type 1.
    let kind = if w[0] == 0 { 1 } else { field(f1) };
    let bad = || malformed("invalid cross-reference stream entry", offset);
    Ok(match kind {
        0 => Entry::free(num),
        1 => {
            // The generation defaults to 0.
            let generation = u16::try_from(field(f3)).map_err(|_| bad())?;
            match u32::try_from(field(f2)) {
                Ok(o) if usize::try_from(o).is_ok_and(|o| o < file_len) => {
                    Entry::in_use(num, o, generation)
                }
                _ => Entry::past_end(num, generation),
            }
        }
        2 => {
            // The index has no default, and the stream's number is an object number.
            if w[2] == 0 {
                return Err(bad());
            }
            let stream = u32::try_from(field(f2)).map_err(|_| bad())?;
            Entry::compressed(num, stream, field(f3))
        }
        // §7.5.8.3: any other type is a reference to the null object.
        _ => Entry::free(num),
    })
}

/// A big-endian field of at most [`MAX_FIELD_WIDTH`] bytes; an empty field is 0.
fn field(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0u64, |v, b| v.wrapping_shl(8) | u64::from(*b))
}
