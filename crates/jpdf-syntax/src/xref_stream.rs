//! Cross-reference streams: their dictionary at a section offset and their entries. ISO 32000-2
//! §7.5.8. Spec: specs/core/xref.md.

use std::ops::Range;

use crate::Limits;
use crate::decode::{StreamDecoder, StreamKind};
use crate::error::{SyntaxError, malformed};
use crate::file_bytes::FileSlice;
use crate::input::Input;
use crate::lexer::{LexBudget, Parser, Token};
use crate::mem;
use crate::object::{Dict, Object};
use crate::recovery::Tolerance;
use crate::stream;
use crate::xref::Entry;

/// The widest field `/W` may give, in bytes: a field is read into a `u64`.
pub(crate) const MAX_FIELD_WIDTH: usize = 8;

/// The error [`crate::NoDecoder`] gives a cross-reference stream with a `/Filter`: the reader's
/// answer before the decoder seam (ADR 0049 point 3).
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
            (Some(Token::Integer(_)), Some(Token::Keyword(k))) if k.is(b"obj") => {}
            _ => return Ok(None),
        }
        Ok(match p.parse_object()? {
            Object::Dict(d)
                if p.lexer.budget().get(&d, b"Type").and_then(Object::as_name)
                    == Some(&b"XRef"[..]) =>
            {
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
///
/// Data with a `/Filter` (not null, not an empty array) is read whole and decoded by `decoder`
/// (ADR 0049 point 1) under `limits` and the document's decode budget, and its entries are read
/// from the decoded bytes. The decoder's error is returned as it is (point 6): a `Malformed`
/// one is the section's, a limit is final, and the caller of an `/XRefStm` read decides which
/// it ignores. Its charges stay in the budget whatever the read's result.
pub(crate) fn read_body_and_entries(
    p: &mut Parser<'_, '_>,
    offset: usize,
    dict: &Dict,
    limits: &Limits,
    decoder: &dyn StreamDecoder,
    entries: &mut Vec<Entry>,
    total_entries: &mut usize,
) -> Result<usize, SyntaxError> {
    if !p.lexer.eat_keyword(b"stream")? {
        p.lexer.check_budget()?;
        return Err(malformed("cross-reference stream without data", offset));
    }
    let budget = p.lexer.budget();
    // §7.5.8.2 makes every value here direct; how the engines read an indirect `/Length` is not
    // measured yet (#1027), so it is refused, as every stream section was before #575.
    let mut indirect = false;
    let length = || {
        stream::length_of(dict, budget, |_| {
            indirect = true;
            Ok(stream::Length::Unusable)
        })
    };
    let body = stream::read_body(&mut p.lexer, length)?;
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
    let filtered = match budget.get(dict, b"Filter") {
        None => false,
        Some(Object::Array(filters)) => !filters.is_empty(),
        Some(_) => true,
    };
    let data = p.lexer.input();
    if !filtered {
        let length_spans = matches!(budget.get(dict, b"Length"),
            Some(Object::Integer(n)) if usize::try_from(*n).ok() == Some(body.len()));
        let raw = Data {
            bytes: data,
            body,
            length_spans,
        };
        read_entries(raw, dict, offset, limits, budget, entries, total_entries)?;
        return Ok(end);
    }
    // A decoder that decodes nothing (`NoDecoder`) answers here, after the framing above and
    // before the data is read whole.
    if let Some(e) = decoder.refusal(StreamKind::XrefStream) {
        return Err(e);
    }
    // Read whole before the decode starts, so a missing chunk is `NeedData` before any charge
    // (ADR 0045, Requirements on future callers 2): a rerun charges no decode twice.
    let raw = data
        .read(body)?
        .ok_or_else(|| malformed("cross-reference stream data too short", offset))?;
    let decoded = decoder.decode(
        StreamKind::XrefStream,
        dict,
        &raw,
        offset,
        limits,
        budget.decode(),
    )?;
    drop(raw);
    let decoded_data = Data {
        bytes: Input::from(&decoded),
        body: 0..decoded.len(),
        length_spans: false,
    };
    read_entries(
        decoded_data,
        dict,
        offset,
        limits,
        budget,
        entries,
        total_entries,
    )?;
    Ok(end)
}

/// The data a cross-reference stream's records are read from: the stream's body in the file,
/// or its decoded bytes.
pub(crate) struct Data<'a> {
    /// The bytes that hold the data.
    pub(crate) bytes: Input<'a>,
    /// Where the data is in `bytes`.
    pub(crate) body: Range<usize>,
    /// Whether the data is the file's body whose `/Length` is an integer equal to its length:
    /// the one shape whose bytes after the records are read as `XrefStreamDataLong` (#1025).
    /// Never for decoded data, whose length no engine table measured.
    pub(crate) length_spans: bool,
}

/// The entries of a cross-reference stream whose decoded data is `raw` (§7.5.8.2, §7.5.8.3),
/// appended to `entries`. Each record is read alone, so no read
/// copies more than one record (ADR 0045 point 8). A type 1 offset at or past the end of the file stays in use, as in a
/// table (past `u32`, kept as `u32::MAX`; specs/core/rebuild.md item 1). Each `/Index`
/// subsection's count is added to `total_entries` against `max_xref_entries` once its records
/// are found in the data, before they are read. A repeated `/W`, `/Index` or `/Size` key read
/// here is noted in `budget`.
pub(crate) fn read_entries(
    raw: Data<'_>,
    dict: &Dict,
    offset: usize,
    limits: &Limits,
    budget: &LexBudget,
    entries: &mut Vec<Entry>,
    total_entries: &mut usize,
) -> Result<(), SyntaxError> {
    let bad_index = || malformed("invalid /Index in cross-reference stream", offset);
    let w = widths(dict, offset, budget)?;
    let record = w.iter().sum::<usize>();
    // §7.5.8.2: `/Index` defaults to `[0 Size]`.
    let default;
    let pairs: &[Object] = match budget.get(dict, b"Index") {
        None => {
            let size = match budget.get(dict, b"Size") {
                Some(Object::Integer(s)) if *s >= 0 => *s,
                _ => return Err(malformed("cross-reference stream without /Size", offset)),
            };
            default = [Object::Integer(0), Object::Integer(size)];
            &default
        }
        Some(Object::Array(a)) if a.len() % 2 == 0 => a,
        Some(_) => return Err(bad_index()),
    };
    let Data {
        bytes: data,
        body,
        length_spans,
    } = raw;
    let mut cursor = body.start;
    // Whether there is a subsection and each lists an entry: with a `/Length` that spans the
    // data, the one shape whose bytes left over are not read (#1025).
    let mut every_counted = !pairs.is_empty();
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
        every_counted &= count > 0;
        // The records must be in the data before their count is charged, so a count only ever
        // stands for records the data holds (R3.1 of PR #1026), read or, after a subsection that
        // fails partway (a bad entry or an object number past u32), left unread (S4.1, R5.1):
        // at most the data's length, `/W`'s second width being at least 1.
        count
            .checked_mul(record)
            .and_then(|n| cursor.checked_add(n))
            .filter(|end| *end <= body.end)
            .ok_or_else(|| malformed("cross-reference stream data too short", offset))?;
        *total_entries = total_entries
            .checked_add(count)
            .filter(|t| *t <= limits.max_xref_entries)
            .ok_or(SyntaxError::LimitExceeded("cross-reference entries"))?;
        let mut num = start;
        for i in 0..count {
            let at = cursor;
            cursor = cursor.saturating_add(record);
            let rec = data.read(at..cursor)?.unwrap_or(FileSlice::Borrowed(&[]));
            mem::push(entries, entry(num, &rec, w, offset)?)?;
            if i.saturating_add(1) < count {
                num = num
                    .checked_add(1)
                    .ok_or_else(|| malformed("object number out of range", offset))?;
            }
        }
    }
    if cursor != body.end {
        // Bytes after the last subsection's records: where every subsection lists an entry,
        // qpdf (with a warning) and mutool read the records `/Index` names and nothing after,
        // whatever the bytes are and however many; with a subsection of count 0 or none, qpdf
        // reconstructs and mutool reads the records, so it stays malformed (P14; #1025,
        // crates/jpdf-cos/tests/engines/xref_stream_long.tsv). The table measured unfiltered
        // data that a `/Length` spans (step 2 of `stream::read_body`) alone; data that the
        // `endstream` search found (`StreamLengthRecovered`: a `/Length` missing, not an
        // integer, negative, past the end of the file or not followed by `endstream`) and
        // decoded data (ADR 0049) are unmeasured, so they stay malformed too, as before #1025.
        if !every_counted || !length_spans {
            return Err(malformed("cross-reference stream data too long", offset));
        }
        budget.note(Tolerance::XrefStreamDataLong);
    }
    Ok(())
}

/// `/W`: exactly three integers from 0 to [`MAX_FIELD_WIDTH`], the second not 0 (§7.5.8.2: a
/// field of width 0 takes its default, and the second field has none).
fn widths(dict: &Dict, offset: usize, budget: &LexBudget) -> Result<[usize; 3], SyntaxError> {
    let bad = || malformed("invalid /W in cross-reference stream", offset);
    let Some(Object::Array(items)) = budget.get(dict, b"W") else {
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
fn entry(num: u32, rec: &[u8], w: [usize; 3], offset: usize) -> Result<Entry, SyntaxError> {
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
            Entry::in_use(
                num,
                u32::try_from(field(f2)).unwrap_or(u32::MAX),
                generation,
            )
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
