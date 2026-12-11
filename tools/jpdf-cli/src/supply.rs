//! `info`'s side of the engine's supply loop (ADR 0045 point 11 and task 9, part 2 of 2, #1260;
//! specs/cli/jpdf-cli.md, Reading FILE): the CLI declares the file's length, runs the open on an
//! empty store and answers each `NeedData` by reading the named chunks' byte ranges from the
//! file, plus a read-ahead that at least doubles the chunks held, so the reruns are bounded.
//! Until the open can resume (ADR 0045 tasks 11 and 12), the read-ahead's floor is the whole
//! file: the first answer supplies every chunk ([`READ_AHEAD_FLOOR`]).

use std::fmt;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use jpdf_engine::SupplyError;
use jpdf_engine::{CHUNK, Document, EngineError, FileBytes, Limits, Opening, Step};

use crate::{Failure, mem, usage};

/// The text of a read that met the end of the file before the end of a chunk the declared
/// length holds: the file got shorter after its size was read.
pub(crate) const SHRANK: &str = "the file shrank while it was read";

/// The fewest chunks the store holds after the first answer: every chunk of the file. ADR 0045
/// point 11 lets a small file be supplied whole; supplying every file whole, up to
/// `max_file_size`, is an interim choice past that (specs/cli/jpdf-cli.md, Reading FILE step
/// 4). Each run starts the open over until ADR 0045 tasks
/// 11 and 12 (#1161, #1162) give it commit points, and a rerun after the open has parsed large
/// objects costs their time again and, under libmalloc, OS memory: #1260 measured a 64 MiB
/// floor on the limits harness at 500 MiB past the 2 GiB ceiling (specs/cli/jpdf-cli.md,
/// Reading FILE step 4). So an open of a non-empty file runs twice (the first run stops at
/// once, at the `startxref` window) and costs what reading the file whole cost. The doubling above the
/// floor is tested at lower floors, for when the open can resume.
pub(crate) const READ_AHEAD_FLOOR: usize = usize::MAX;

/// Opens the document of the `len`-byte file `source` (`path` names it in messages): an empty
/// store of the declared length, the open run on it, and each `NeedData` answered by
/// [`answer`] before the next run. `len` comes from the opened file's metadata, already checked
/// against `limits.max_file_size`; the engine checks it again.
pub(crate) fn open(
    path: &Path,
    source: &mut (impl Read + Seek),
    len: usize,
    limits: &Limits,
) -> Result<Document, Failure> {
    open_counting(path, source, len, limits, READ_AHEAD_FLOOR).map(|(doc, _)| doc)
}

/// [`open`] with the read-ahead floor `floor` (in chunks; tests lower it to see the doubling
/// on small files), and the number of answers it gave (runs minus one).
pub(crate) fn open_counting(
    path: &Path,
    source: &mut (impl Read + Seek),
    len: usize,
    limits: &Limits,
    floor: usize,
) -> Result<(Document, usize), Failure> {
    let declared = u64::try_from(len).unwrap_or(u64::MAX);
    let store = FileBytes::new(declared, limits).map_err(EngineError::from)?;
    let mut opening = Opening::new(store, limits)?;
    // One chunk's bytes, read from the file and copied into the store by its supply.
    let mut buf = [0u8; CHUNK];
    let mut held = 0usize;
    let mut answers = 0usize;
    loop {
        match opening.run()? {
            Step::Opened(doc) => return Ok((doc, answers)),
            Step::NeedData {
                opening: next,
                chunks,
            } => {
                opening = next;
                let ahead = Ahead { held, floor };
                held = answer(
                    path,
                    source,
                    &mut opening,
                    chunks.as_slice(),
                    ahead,
                    &mut buf,
                )?;
                answers = answers.saturating_add(1);
            }
        }
    }
}

/// What an answer's read-ahead starts from: the chunks held before it and the floor.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ahead {
    pub(crate) held: usize,
    pub(crate) floor: usize,
}

/// Supplies every chunk `named` (a `NeedData`'s chunks, ascending), then reads ahead: the chunks not held after the last
/// one named, ascending, then those from chunk 0, until this answer has supplied
/// `max(named, held, floor - held)` chunks or none is left. So each answer at least doubles
/// the chunks held and brings them to at least the floor (or holds them all), and an open
/// takes at most `1 + ceil(log2(ceil(chunk count / floor)))` answers for a positive floor: 1
/// when the file has at most `floor` chunks, none for an empty file (its open reads no chunk)
/// (specs/cli/jpdf-cli.md, Reading FILE step 4). The number of chunks held
/// after it is returned.
pub(crate) fn answer(
    path: &Path,
    source: &mut (impl Read + Seek),
    opening: &mut Opening,
    named: &[usize],
    ahead: Ahead,
    buf: &mut [u8; CHUNK],
) -> Result<usize, Failure> {
    let Ahead { held, floor } = ahead;
    let want = named.len().max(held).max(floor.saturating_sub(held));
    let mut supplied = 0usize;
    for &index in named {
        supply(path, source, opening, index, buf)?;
        supplied = supplied.saturating_add(1);
    }
    // Every named index is below the chunk count, so `after` is at most the count.
    let after = named.last().map_or(0, |&last| last.saturating_add(1));
    let count = opening.chunk_count();
    for index in (after..count).chain(0..after) {
        if supplied >= want {
            break;
        }
        if !opening.is_held(index) {
            supply(path, source, opening, index, buf)?;
            supplied = supplied.saturating_add(1);
        }
    }
    Ok(held.saturating_add(supplied))
}

/// Reads chunk `index`'s byte range from `source` into `buf` and supplies it. Each call is a
/// memory checkpoint (the supply's copy is charged, P8). A read that ends early is
/// [`SHRANK`]; any other I/O error, and a supply the store refuses for anything but memory
/// (none can happen: the span is the store's own and the chunk not held), is `cannot read`;
/// a refused charge is the memory failure.
fn supply(
    path: &Path,
    source: &mut (impl Read + Seek),
    opening: &mut Opening,
    index: usize,
    buf: &mut [u8; CHUNK],
) -> Result<(), Failure> {
    mem::checkpoint()?;
    let cannot = |e: &dyn fmt::Display| usage!("cannot read {path:?}: {e}");
    let past = || SupplyError::ChunkIndex {
        index,
        count: opening.chunk_count(),
    };
    let span = opening.chunk_span(index).ok_or_else(|| cannot(&past()))?;
    // A span is at most `CHUNK` bytes long.
    let bytes = buf.get_mut(..span.len()).ok_or_else(|| cannot(&past()))?;
    let start = u64::try_from(span.start).map_err(|_| cannot(&past()))?;
    source
        .seek(SeekFrom::Start(start))
        .map_err(|e| cannot(&e))?;
    source.read_exact(bytes).map_err(|e| match e.kind() {
        io::ErrorKind::UnexpectedEof => cannot(&SHRANK),
        _ => cannot(&e),
    })?;
    opening.supply(index, bytes).map_err(|e| match e {
        SupplyError::Memory => Failure::usage(mem::MEMORY),
        e => cannot(&e),
    })
}

#[cfg(test)]
#[path = "supply_tests.rs"]
mod tests;
