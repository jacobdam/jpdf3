//! Stream bodies: from the `stream` keyword to `endstream`. ISO 32000-2 §7.3.8.
//! Spec: specs/core/streams.md.

use std::ops::Range;

use crate::error::SyntaxError;
use crate::input::Input;
use crate::lexer::{LexBudget, Lexer, ParseError, Resume};
use crate::object::{Dict, Object};

const ENDSTREAM: &[u8] = b"endstream";

/// The error of a stream with no `endstream` after its data: the rebuild scan reads it to know
/// that no later stream can end either (specs/core/rebuild.md item 4).
pub(crate) const NO_ENDSTREAM: &str = "stream without endstream";

/// What a stream's `/Length` entry gives, once an indirect value is resolved.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Length {
    /// An integer (negative and huge values included; [`read_body`] checks them).
    Value(i64),
    /// Missing, not an integer, or an indirect reference that doesn't resolve to one.
    Unusable,
}

/// The `/Length` of `dict`: direct, or through `indirect` for a reference (§7.3.8.2 allows an
/// indirect object). `indirect` returns `Length::Unusable` for a reference whose value isn't
/// an integer. A repeated `/Length` key is noted in `budget` ([`LexBudget::get`]).
pub(crate) fn length_of(
    dict: &Dict,
    budget: &LexBudget,
    indirect: impl FnOnce(crate::ObjRef) -> Result<Length, SyntaxError>,
) -> Result<Length, SyntaxError> {
    match budget.get(dict, b"Length") {
        Some(Object::Integer(n)) => Ok(Length::Value(*n)),
        Some(Object::Ref(r)) => indirect(*r),
        _ => Ok(Length::Unusable),
    }
}

/// Reads a stream body. `lexer` stands just after the `stream` keyword; on success the lexer
/// stands just after `endstream`, and the result is the raw data's byte range in `data`.
/// `length` gives the `/Length` ([`length_of`]); it is called only once the end-of-line
/// marker is found.
///
/// 1. The end-of-line marker after `stream` is skipped (`Lexer::skip_stream_eol`); with none,
///    the object is `Malformed` (reference engines read it two ways).
/// 2. A usable `/Length` is trusted when the data it spans ends inside the file and is followed,
///    after white space, by the bytes `endstream` (§7.3.8.1).
/// 3. Otherwise (missing, not an integer, negative, past the end of the file, or not followed
///    by `endstream`), the data runs to the first `endstream` after its start, minus one
///    end-of-line marker before it (CRLF, LF or CR). The search is charged to the document's
///    lexing budget, which bounds it. No `endstream` before the end of the file is `Malformed`.
pub(crate) fn read_body(
    lexer: &mut Lexer<'_, '_>,
    length: impl FnOnce() -> Result<Length, SyntaxError>,
) -> Result<Range<usize>, SyntaxError> {
    Ok(read_body_within(lexer, length, None)?)
}

/// [`read_body`] with at most `gap` bytes of white space between the data a usable `/Length`
/// spans and `endstream` (step 2), for the rebuild scan (specs/core/rebuild.md item 4): its
/// check at the length's end then reads at most `gap` + 9 bytes, all charged, also when
/// `endstream` is not there, so the checks of all streams together are linear in the file.
/// More white space than `gap` falls to step 3's search. `None`: any white space, as
/// `read_body`.
///
/// A malformed body carries rule 6 of ADR 0040's resume point, the first byte after `stream`
/// that this rule did not accept: where the end-of-line marker is missing (after the spaces
/// step 1 stepped over), or the data's first byte when no `endstream` follows it.
pub(crate) fn read_body_within(
    lexer: &mut Lexer<'_, '_>,
    length: impl FnOnce() -> Result<Length, SyntaxError>,
    gap: Option<usize>,
) -> Result<Range<usize>, ParseError> {
    if !lexer.skip_stream_eol()? {
        let at = lexer.pos();
        return Err(ParseError::Malformed {
            what: "no end-of-line marker after stream",
            offset: at,
            resume: Resume::stream_body(at),
        });
    }
    let start = lexer.pos();
    // Read only now, so a stream with no marker is refused before its length object is read.
    if let Length::Value(n) = length()?
        && let Some(end) = usize::try_from(n)
            .ok()
            .and_then(|n| start.checked_add(n))
            .filter(|end| *end <= lexer.input().len())
    {
        lexer.seek(end);
        match gap {
            None => lexer.skip_whitespace()?,
            Some(gap) => lexer.skip_whitespace_at_most(gap)?,
        }
        if lexer.eat_literal(ENDSTREAM)? {
            return Ok(start..end);
        }
        if gap.is_some() {
            // `eat_literal` charges nothing when the bytes differ; the scan charges what it
            // compared.
            lexer.charge_read(ENDSTREAM.len())?;
        }
        lexer.seek(start);
    }
    let Some(keyword) = lexer.find(ENDSTREAM)? else {
        return Err(ParseError::Malformed {
            what: NO_ENDSTREAM,
            offset: start,
            resume: Resume::stream_body(start),
        });
    };
    Ok(start..strip_eol(lexer.input(), start, keyword)?)
}

/// The rebuild scan's refusal of a stream after an earlier one had no `endstream`
/// (specs/core/rebuild.md item 4): no `endstream` can follow, so the body is not searched.
/// `lexer` stands just after the `stream` keyword, as for [`read_body_within`]; rule 6's point
/// is that position, where this rule stopped, read here so the caller passes no offset.
pub(crate) fn refused(lexer: &Lexer<'_, '_>) -> ParseError {
    let at = lexer.pos();
    ParseError::Malformed {
        what: NO_ENDSTREAM,
        offset: at,
        resume: Resume::stream_body(at),
    }
}

/// The end of data that runs from `start` to `keyword`, without one end-of-line marker before
/// `keyword` (§7.3.8.1: the marker before `endstream` is not data).
fn strip_eol(data: Input<'_>, start: usize, keyword: usize) -> Result<usize, SyntaxError> {
    // The at most 2 bytes of the data before `keyword`, which `Lexer::find` just read.
    let from = keyword.saturating_sub(2).max(start).min(keyword);
    let Some(before) = data.read(from..keyword)? else {
        return Ok(keyword);
    };
    Ok(match &*before {
        b"\r\n" => from,
        [.., b'\n' | b'\r'] => keyword.saturating_sub(1),
        _ => keyword,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strip_eol_removes_one_marker_inside_the_data_only() {
        // (data, start, keyword offset, expected end)
        let cases: &[(&[u8], usize, usize)] = &[
            (b"ab\r\nendstream", 0, 2),
            (b"ab\nendstream", 0, 2),
            (b"ab\rendstream", 0, 2),
            (b"ab\n\nendstream", 0, 3),
            (b"ab\n\r\nendstream", 0, 3),
            (b"abendstream", 0, 2),
            // The marker is only stripped inside the data: empty data stays empty.
            (b"\nendstream", 1, 1),
            (b"\r\nendstream", 2, 2),
            (b"\r\nendstream", 1, 1),
        ];
        for (data, start, want) in cases {
            let keyword = data.len() - ENDSTREAM.len();
            assert_eq!(
                strip_eol(Input::from(*data), *start, keyword),
                Ok(*want),
                "{:?}",
                String::from_utf8_lossy(data)
            );
        }
    }
}
