//! The bytes a reader reads (ADR 0045 task 4; specs/core/reader-input.md): the document's
//! [`FileBytes`], or a byte slice a test or a caller passes, cut to a length. Every reader in
//! this crate reads the file through one `Input`: the lexer one chunk at a time, the byte-level
//! checks (the `startxref` window, a table record, the rebuild's look-back) by range. A read
//! that needs a chunk the store doesn't hold returns [`SyntaxError::NeedData`]; no reader
//! names a `&[u8]` of the whole file.

use std::ops::Range;

use crate::error::SyntaxError;
use crate::file_bytes::{CHUNK, ChunkSet, FileBytes, FileSlice};

/// Where the bytes come from.
#[derive(Debug, Clone, Copy)]
enum Source<'a> {
    /// A whole buffer in memory (tests, and callers that hold the bytes already).
    Slice(&'a [u8]),
    /// The document's chunk store.
    File(&'a FileBytes),
}

/// A source cut to its first `len` bytes. Offsets are the source's own: a prefix keeps them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Input<'a> {
    source: Source<'a>,
    len: usize,
}

impl<'a> From<&'a [u8]> for Input<'a> {
    fn from(data: &'a [u8]) -> Self {
        Self {
            source: Source::Slice(data),
            len: data.len(),
        }
    }
}

impl<'a, const N: usize> From<&'a [u8; N]> for Input<'a> {
    fn from(data: &'a [u8; N]) -> Self {
        Self::from(data.as_slice())
    }
}

impl<'a> From<&'a Vec<u8>> for Input<'a> {
    fn from(data: &'a Vec<u8>) -> Self {
        Self::from(data.as_slice())
    }
}

impl<'a> From<&'a FileBytes> for Input<'a> {
    fn from(bytes: &'a FileBytes) -> Self {
        Self {
            source: Source::File(bytes),
            len: bytes.len(),
        }
    }
}

impl<'a> Input<'a> {
    /// The number of bytes a reader may read: offsets `0..len`.
    pub(crate) fn len(self) -> usize {
        self.len
    }

    /// The first `end` bytes, at the same offsets; `None` when `end` is past the length.
    pub(crate) fn prefix(self, end: usize) -> Option<Self> {
        (end <= self.len).then_some(Self { len: end, ..self })
    }

    /// The bytes of `range`: `Ok(None)` when the range is not within the length (or its start
    /// is past its end), as `<[u8]>::get` answers, with no chunk asked for; otherwise
    /// [`FileBytes::read`]'s answer (a borrow within one chunk, a charged copy across chunks,
    /// or `NeedData` for the missing chunks of the range).
    pub(crate) fn read(self, range: Range<usize>) -> Result<Option<FileSlice<'a>>, SyntaxError> {
        if range.start > range.end || range.end > self.len {
            return Ok(None);
        }
        match self.source {
            Source::Slice(data) => Ok(data.get(range).map(FileSlice::Borrowed)),
            Source::File(bytes) => bytes.read(range),
        }
    }

    /// The byte at `at`: `Ok(None)` at or past the length, `NeedData` when its chunk isn't
    /// held.
    pub(crate) fn byte(self, at: usize) -> Result<Option<u8>, SyntaxError> {
        Ok(self
            .held(at)?
            .and_then(|(start, run)| run.get(at.checked_sub(start)?).copied()))
    }

    /// The chunks a `NeedData` for `need` names when the rebuild scan returns it: `need` and
    /// the chunks not held among `count` from its first on ([`FileBytes::forward`]). A slice
    /// holds every byte, so nothing is added to what it never asks for.
    pub(crate) fn forward(self, need: &ChunkSet, count: usize) -> Result<ChunkSet, SyntaxError> {
        match self.source {
            Source::Slice(_) => Ok(need.clone()),
            Source::File(bytes) => bytes.forward(need, count),
        }
    }

    /// The bytes around `at` that one borrow can give, with the offset of their first byte:
    /// the whole slice, or the held chunk that contains `at`, each cut to the length. `Ok(None)`
    /// at or past the length; `NeedData` (naming that one chunk) when it isn't held. The lexer
    /// keeps this run and reads from it until its position leaves it.
    pub(crate) fn held(self, at: usize) -> Result<Option<(usize, &'a [u8])>, SyntaxError> {
        if at >= self.len {
            return Ok(None);
        }
        match self.source {
            Source::Slice(data) => Ok(data.get(..self.len).map(|run| (0, run))),
            Source::File(bytes) => {
                // `at < len ≤ bytes.len()`, so the chunk exists and its start is at most `at`.
                let first = at.checked_div(CHUNK).unwrap_or_default();
                let Some(span) = bytes.chunk_span(first) else {
                    return Ok(None);
                };
                let span = span.start..span.end.min(self.len);
                Ok(match bytes.read(span.clone())? {
                    Some(FileSlice::Borrowed(run)) => Some((span.start, run)),
                    // A span within one chunk is never copied.
                    Some(FileSlice::Copied(_)) | None => None,
                })
            }
        }
    }
}

#[cfg(test)]
#[path = "input_tests.rs"]
mod tests;
