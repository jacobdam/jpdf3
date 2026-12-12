//! The file's bytes as a store of fixed-size chunks the host supplies (ADR 0045 points 1, 2, 8
//! and 9, task 1; docs/PRINCIPLES.md P30; specs/core/file-bytes.md).
//!
//! The host declares the file's length once and supplies chunks of exactly [`CHUNK`] bytes (the
//! last one shorter). A read of a range that holds a chunk not supplied yet returns
//! [`SyntaxError::NeedData`] with the missing chunks of that range. The reader reads through it
//! (task 4, specs/core/reader-input.md); task 5 passes `NeedData` on, task 10 adds the resident
//! cap, pins and eviction, and task 13 the per-chunk digests.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::{Deref, Range};
use std::sync::Arc;

use jpdf_traits::Limits;

use crate::error::SyntaxError;
use crate::mem;

/// The size of every chunk but the last (ADR 0045 point 1).
pub const CHUNK: usize = 64 * 1024;

/// The chunks a read needs and the store doesn't hold: at least one, in ascending order, each
/// once (ADR 0045 points 2 and 9). Cloning it shares the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkSet(Arc<Vec<usize>>);

impl ChunkSet {
    /// The chunk indices, ascending.
    pub fn as_slice(&self) -> &[usize] {
        &self.0
    }
}

/// Bytes a read returns: a borrow of the one chunk that holds the range, or a copy charged
/// through `jpdf-mem` when the range crosses a chunk boundary (ADR 0045 point 8).
#[derive(Debug, PartialEq, Eq)]
pub enum FileSlice<'a> {
    /// The range lies in one chunk (or is empty).
    Borrowed(&'a [u8]),
    /// The range crosses at least one chunk boundary.
    Copied(Vec<u8>),
}

impl Deref for FileSlice<'_> {
    type Target = [u8];

    fn deref(&self) -> &[u8] {
        match self {
            Self::Borrowed(b) => b,
            Self::Copied(v) => v,
        }
    }
}

/// Why [`FileBytes::supply`] refused a chunk. A refused supply leaves the store unchanged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SupplyError {
    /// The index is at or past the chunk count, `ceil(declared length / CHUNK)`.
    ChunkIndex { index: usize, count: usize },
    /// The bytes are not exactly the chunk's length: `CHUNK`, or the remainder for the last one.
    ChunkLength { expected: usize, got: usize },
    /// The chunk is already held, so the supply adds nothing (ADR 0045 point 9).
    NoProgress,
    /// Charging the chunk's copy through `jpdf-mem` was refused.
    Memory,
}

impl fmt::Display for SupplyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::ChunkIndex { index, count } => {
                write!(f, "chunk {index} is past the file's {count} chunks")
            }
            Self::ChunkLength { expected, got } => {
                write!(f, "chunk of {got} bytes where {expected} are expected")
            }
            Self::NoProgress => write!(f, "chunk already supplied"),
            Self::Memory => write!(f, "limit exceeded: memory"),
        }
    }
}

impl std::error::Error for SupplyError {}

/// The file's declared length and the chunks supplied so far (ADR 0045 point 1).
///
/// Reads take `&self` and [`supply`](Self::supply) takes `&mut self`, so no chunk can change
/// while a read borrows it.
#[derive(Debug)]
pub struct FileBytes {
    len: usize,
    count: usize,
    chunks: BTreeMap<usize, Chunk>,
}

/// A held chunk's bytes: `buf[start..start + its length]`. A supplied chunk has a buffer of its
/// own (`start` 0); the chunks of a file given whole ([`FileBytes::from_vec`]) share that one
/// buffer, so it is not copied.
struct Chunk {
    buf: Arc<Vec<u8>>,
    start: usize,
}

/// The chunk's start in its buffer and the buffer's length, not the bytes: the chunks of a
/// `from_vec` store share one buffer, which would print once per chunk.
impl fmt::Debug for Chunk {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Chunk")
            .field("start", &self.start)
            .field("buffer_len", &self.buf.len())
            .finish()
    }
}

impl FileBytes {
    /// An empty store for a file of `declared` bytes. A length over `limits.max_file_size`, or
    /// one that doesn't fit `usize`, is `LimitExceeded("file size")` (ADR 0045 point 10). The
    /// engine passes its clamped limits.
    pub fn new(declared: u64, limits: &Limits) -> Result<Self, SyntaxError> {
        let too_big = SyntaxError::LimitExceeded("file size");
        let len = usize::try_from(declared).map_err(|_| too_big.clone())?;
        if len > limits.max_file_size {
            return Err(too_big);
        }
        Ok(Self {
            len,
            count: len.div_ceil(CHUNK),
            chunks: BTreeMap::new(),
        })
    }

    /// A store for `data` with every chunk supplied (ADR 0045 point 11: a file may be supplied
    /// whole at open). Each chunk is copied once, charged through `jpdf-mem`; the caller may
    /// drop `data` afterwards. A length over `limits.max_file_size` is `LimitExceeded("file
    /// size")`, a refused charge `LimitExceeded("memory")`.
    pub fn whole(data: &[u8], limits: &Limits) -> Result<Self, SyntaxError> {
        let mut bytes = Self::new(u64::try_from(data.len()).unwrap_or(u64::MAX), limits)?;
        for (index, chunk) in data.chunks(CHUNK).enumerate() {
            // Each chunk has its own index and length and is supplied once, so only the charge
            // can be refused.
            bytes.supply(index, chunk).map_err(|_| mem::MEMORY)?;
        }
        Ok(bytes)
    }

    /// A store that takes `data`, the whole file, without copying it: every chunk is held, each
    /// a view of `data` (ADR 0045 point 11). The charges are the shared buffer's `Arc` and one
    /// map entry per chunk. A length over `limits.max_file_size` is `LimitExceeded("file
    /// size")`, a refused charge `LimitExceeded("memory")`.
    pub fn from_vec(data: Vec<u8>, limits: &Limits) -> Result<Self, SyntaxError> {
        let mut bytes = Self::new(u64::try_from(data.len()).unwrap_or(u64::MAX), limits)?;
        let buf = mem::arc(data)?;
        for index in 0..bytes.count {
            // An input loop that allocates (P8).
            mem::checkpoint()?;
            // index < count, so its span exists.
            let start = bytes.chunk_span(index).map_or(0, |span| span.start);
            let chunk = Chunk {
                buf: Arc::clone(&buf),
                start,
            };
            mem::btree_insert(&mut bytes.chunks, index, chunk)?;
        }
        Ok(bytes)
    }

    /// The declared length.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Whether the declared length is 0.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The number of chunks, `ceil(declared length / CHUNK)`.
    pub fn chunk_count(&self) -> usize {
        self.count
    }

    /// Whether chunk `index` is held.
    pub fn is_held(&self, index: usize) -> bool {
        self.chunks.contains_key(&index)
    }

    /// The chunks a `NeedData` of the rebuild scan names (ADR 0045 point 8, its batch, without
    /// the cap term ADR 0052 task 2 adds): every chunk of `need`, and every chunk not held
    /// among the `count` chunks from `need`'s first on, below the chunk count; ascending, each
    /// once, none held (point 9). `count` bounds the chunks added, not those `need` names: a
    /// read over more chunks names them all.
    pub(crate) fn forward(&self, need: &ChunkSet, count: usize) -> Result<ChunkSet, SyntaxError> {
        let Some(&first) = need.as_slice().first() else {
            return Ok(need.clone());
        };
        let end = first.saturating_add(count).min(self.count);
        let ahead = (first..end).filter(|i| !self.is_held(*i));
        let mut names = mem::with_capacity(need.as_slice().len().saturating_add(count))?;
        // Both lists are ascending, so a merge keeps the order and drops repeats.
        let mut asked = need.as_slice().iter().copied().peekable();
        let mut ahead = ahead.peekable();
        loop {
            let next = match (asked.peek().copied(), ahead.peek().copied()) {
                (Some(a), Some(b)) if a == b => {
                    ahead.next();
                    asked.next()
                }
                (Some(a), Some(b)) if a < b => asked.next(),
                (Some(_) | None, Some(_)) => ahead.next(),
                (Some(_), None) => asked.next(),
                (None, None) => break,
            };
            if let Some(index) = next {
                mem::push(&mut names, index)?;
            }
        }
        Ok(ChunkSet(mem::arc(names)?))
    }

    /// The byte range of chunk `index`, or `None` at or past the chunk count. The index is
    /// compared with the count before any offset is formed, so no `index × CHUNK` overflows.
    pub fn chunk_span(&self, index: usize) -> Option<Range<usize>> {
        if index >= self.count {
            return None;
        }
        // index < count = ceil(len / CHUNK), so index × CHUNK < len: the product doesn't
        // overflow and `len - start` is positive. The end is `start + min(CHUNK, len - start)`,
        // at most `len`, so it doesn't overflow either, even for a length within one CHUNK of
        // `usize::MAX`.
        let start = index.checked_mul(CHUNK)?;
        let end = start.checked_add(CHUNK.min(self.len.checked_sub(start)?))?;
        Some(start..end)
    }

    /// Adds chunk `index`. Checks, in this order, that the index is below the chunk count, that
    /// `bytes` is exactly the chunk's length and that the chunk is not held yet, then copies the
    /// bytes, charged through `jpdf-mem` (ADR 0045 points 8 and 9). Any refusal leaves the store
    /// unchanged.
    pub fn supply(&mut self, index: usize, bytes: &[u8]) -> Result<(), SupplyError> {
        let span = self.chunk_span(index).ok_or(SupplyError::ChunkIndex {
            index,
            count: self.count,
        })?;
        let expected = span.len();
        if bytes.len() != expected {
            return Err(SupplyError::ChunkLength {
                expected,
                got: bytes.len(),
            });
        }
        if self.is_held(index) {
            return Err(SupplyError::NoProgress);
        }
        let mut copy = mem::with_capacity(expected).map_err(|_| SupplyError::Memory)?;
        mem::extend_from_slice(&mut copy, bytes).map_err(|_| SupplyError::Memory)?;
        let chunk = Chunk {
            buf: mem::arc(copy).map_err(|_| SupplyError::Memory)?,
            start: 0,
        };
        mem::btree_insert(&mut self.chunks, index, chunk).map_err(|_| SupplyError::Memory)?;
        Ok(())
    }

    /// The bytes of `range` (ADR 0045 point 2).
    ///
    /// - `Ok(None)` when the range is not within the declared length or its start is past its
    ///   end, as `<[u8]>::get` answers; no chunk is asked for.
    /// - `Err(NeedData(set))` when a chunk the range touches is not held: `set` is every such
    ///   chunk of the range, and only those.
    /// - Otherwise the bytes: borrowed when the range lies in one chunk (an empty range borrows
    ///   nothing and needs no chunk), else copied into a buffer charged through `jpdf-mem`
    ///   (`LimitExceeded("memory")` when refused).
    pub fn read(&self, range: Range<usize>) -> Result<Option<FileSlice<'_>>, SyntaxError> {
        if range.start > range.end || range.end > self.len {
            return Ok(None);
        }
        if range.is_empty() {
            return Ok(Some(FileSlice::Borrowed(&[])));
        }
        let first = range.start / CHUNK;
        // range.end ≥ 1 here, since the range is non-empty.
        let last = range.end.saturating_sub(1) / CHUNK;
        let absent = (first..=last).filter(|i| !self.is_held(*i)).count();
        if absent > 0 {
            // One reservation for the whole list, so the loop below allocates nothing more.
            let mut missing = mem::with_capacity(absent)?;
            for index in (first..=last).filter(|i| !self.is_held(*i)) {
                mem::push(&mut missing, index)?;
            }
            return Err(SyntaxError::NeedData(ChunkSet(mem::arc(missing)?)));
        }
        if first == last {
            return Ok(Some(FileSlice::Borrowed(self.part(first, &range))));
        }
        let mut copy = mem::with_capacity(range.len())?;
        for index in first..=last {
            // Within the capacity reserved above, so no further allocation.
            mem::extend_from_slice(&mut copy, self.part(index, &range))?;
        }
        Ok(Some(FileSlice::Copied(copy)))
    }

    /// The part of held chunk `index` that lies in `range`; empty if the chunk is not held or
    /// misses the range (neither happens on `read`'s path, which checked both).
    fn part(&self, index: usize, range: &Range<usize>) -> &[u8] {
        let (Some(chunk), Some(span)) = (self.chunks.get(&index), self.chunk_span(index)) else {
            return &[];
        };
        let from = range.start.max(span.start).saturating_sub(span.start);
        let to = range.end.min(span.end).saturating_sub(span.start);
        chunk
            .buf
            .get(chunk.start.saturating_add(from)..chunk.start.saturating_add(to))
            .unwrap_or(&[])
    }
}

#[cfg(test)]
#[path = "file_bytes_tests.rs"]
mod tests;
