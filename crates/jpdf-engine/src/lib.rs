//! jpdf-engine — see PLAN.md §2.3.
//!
//! The facade every front end (CLI, bindings) goes through. The engine never touches the file
//! system: callers hand in bytes.
#![forbid(unsafe_code)]
// Input-derived arithmetic is checked; overflow panics in every profile (#77).
#![deny(clippy::arithmetic_side_effects)]

use std::fmt;

use jpdf_cos::CosError;
use jpdf_syntax::{ReadFailure, SyntaxError, XrefDocument};

pub use jpdf_syntax::{Cancel, CancelSignal};

pub use jpdf_syntax::{
    CHUNK, ChunkSet, FileBytes, Limits, RebuildCause, Recovery, SupplyError, Tolerance, Tolerances,
};

/// Typed engine errors. Every failure on hostile input ends up here; nothing panics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineError {
    /// Invalid or corrupt input. `offset` is a byte position when known.
    Malformed {
        what: &'static str,
        offset: Option<usize>,
    },
    /// A `Limits` bound was hit.
    LimitExceeded(&'static str),
    /// Valid input that needs a feature this build lacks.
    Unsupported(&'static str),
    /// The job's cancel signal was set (ADR 0046 point 7; specs/core/cancel.md). Not a result
    /// about the input: the same call again, as a new job, gives the uncancelled one.
    Cancelled,
    /// The open needs these chunks of the file, which the store doesn't hold (ADR 0045 point 11;
    /// specs/core/supply-loop.md item 5). [`Document::open`] returns it for a store missing a
    /// chunk; [`Opening::run`] returns [`Step::NeedData`] instead, with the store kept.
    NeedData(ChunkSet),
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed {
                what,
                offset: Some(o),
            } => write!(f, "malformed PDF: {what} at byte {o}"),
            Self::Malformed { what, offset: None } => write!(f, "malformed PDF: {what}"),
            Self::LimitExceeded(which) => write!(f, "limit exceeded: {which}"),
            Self::Unsupported(what) => write!(f, "not implemented: {what}"),
            Self::Cancelled => write!(f, "cancelled"),
            Self::NeedData(chunks) => match chunks.as_slice() {
                [only] => write!(f, "needs 1 more chunk of the file, chunk {only}"),
                [first, ..] => write!(
                    f,
                    "needs {} more chunks of the file, from chunk {first}",
                    chunks.as_slice().len()
                ),
                [] => write!(f, "needs more chunks of the file"),
            },
        }
    }
}

impl std::error::Error for EngineError {}

impl From<SyntaxError> for EngineError {
    fn from(e: SyntaxError) -> Self {
        match e {
            SyntaxError::Malformed { what, offset } => Self::Malformed {
                what,
                offset: Some(offset),
            },
            SyntaxError::LimitExceeded(w) => Self::LimitExceeded(w),
            SyntaxError::Unsupported(w) => Self::Unsupported(w),
            // The supply loop (`Opening::run`) takes `NeedData` before this conversion; a
            // conversion that meets it passes it on (ADR 0045 point 11).
            SyntaxError::NeedData(chunks) => Self::NeedData(chunks),
            SyntaxError::Cancelled => Self::Cancelled,
        }
    }
}

impl From<CosError> for EngineError {
    fn from(e: CosError) -> Self {
        match e {
            CosError::Syntax(s) => s.into(),
            CosError::Malformed(what) => Self::Malformed { what, offset: None },
            CosError::LimitExceeded(w) => Self::LimitExceeded(w),
            CosError::Unsupported(w) => Self::Unsupported(w),
        }
    }
}

/// A document can move to the thread that runs it (ADR 0046 point 10; Enforcement 1): both the
/// reader and the engine's document are `Send`. Neither needs `Sync`.
const _: () = {
    const fn assert_send<T: Send>() {}
    assert_send::<XrefDocument>();
    assert_send::<Document>();
};

/// An opened document.
#[derive(Debug)]
pub struct Document {
    page_count: usize,
    /// What the open recovered from, fixed when `open` returns.
    recovery: Recovery,
    /// The clamped limits from `open`. Later operations on this document use these, so a
    /// caller can't hand in looser limits after opening (specs/core/limits-ceiling.md).
    limits: Limits,
    /// The chunks the open asked for (specs/core/supply-loop.md item 4).
    read_log: ReadLog,
}

/// The chunks of the file an open asked for, each once, in the order first asked: J-RD-26's
/// engine read log (specs/core/supply-loop.md item 4). A store that held every chunk the open
/// read leaves it empty.
#[derive(Debug, Default)]
struct ReadLog {
    /// Chunk indices, in the order first named by a `NeedData`.
    order: Vec<usize>,
    /// One bit per chunk of the file, set once its index is in `order`: so `order` holds each
    /// chunk once and never grows past the chunk count. Empty until the first `NeedData`.
    seen: Vec<u64>,
}

impl ReadLog {
    /// Adds the chunks of `chunks` not logged yet, in order. `count` is the file's chunk count,
    /// which every index of `chunks` is below (the store names only chunks of its file). Both
    /// buffers are charged through `jpdf-mem`; a refused charge is `LimitExceeded("memory")`.
    fn note(&mut self, chunks: &ChunkSet, count: usize) -> Result<(), EngineError> {
        let refused = |_| EngineError::LimitExceeded("memory");
        if self.seen.is_empty() {
            self.seen = jpdf_mem::try_filled(0u64, count.div_ceil(64)).map_err(refused)?;
            // One slot per chunk, reserved once: each chunk is pushed at most once, so the pushes
            // below never grow it.
            self.order = jpdf_mem::try_with_capacity(count).map_err(refused)?;
        }
        for &index in chunks.as_slice() {
            let (word, bit) = (index / 64, 1u64 << (index % 64));
            let Some(w) = self.seen.get_mut(word) else {
                // Past the chunk count: the store never names such a chunk.
                continue;
            };
            if *w & bit == 0 {
                jpdf_mem::try_push(&mut self.order, index).map_err(refused)?;
                *w |= bit;
            }
        }
        Ok(())
    }
}

/// What one run of an [`Opening`] ended with, other than an error.
#[derive(Debug)]
pub enum Step {
    /// The open finished: the document.
    Opened(Document),
    /// The run read a chunk the store doesn't hold (ADR 0045 point 11). The host supplies the
    /// chunks named ([`Opening::supply`]) and runs the open again ([`Opening::run`]), or drops
    /// it, which cancels the open (point 5).
    NeedData {
        /// The open, with its store and everything supplied to it so far.
        opening: Opening,
        /// The chunks the run needed and the store didn't hold: at least one, ascending.
        chunks: ChunkSet,
    },
}

/// An open in progress: the store, the clamped limits, the cancel signal and the read log
/// (ADR 0045 points 3, 9 and 11; specs/core/supply-loop.md). The host declares the file's
/// length ([`FileBytes::new`]), runs the open, and answers each [`Step::NeedData`] by supplying
/// the chunks named. Each run starts the open over on the store: the open has no commit point
/// before its end until ADR 0045 tasks 11 and 12 make the rebuild scan and the page tree walk
/// resumable, so its last commit point is its start (point 6).
#[derive(Debug)]
pub struct Opening {
    bytes: FileBytes,
    limits: Limits,
    cancel: Cancel,
    log: ReadLog,
}

impl Opening {
    /// An open of the file `bytes` holds, which may be none of it yet. `limits` are clamped to
    /// [`Limits::default`] first (CONSTITUTION 5), and the store's declared length is checked
    /// against the clamped `max_file_size`: `LimitExceeded("file size")`.
    pub fn new(bytes: FileBytes, limits: &Limits) -> Result<Self, EngineError> {
        Self::with_cancel(bytes, limits, Cancel::never())
    }

    /// [`Opening::new`] as a job that checks `cancel` at every budget checkpoint of every run
    /// (ADR 0046 point 7; specs/core/cancel.md): a set signal ends the run with
    /// [`EngineError::Cancelled`], and the store goes with the open.
    pub fn with_cancel(
        bytes: FileBytes,
        limits: &Limits,
        cancel: Cancel,
    ) -> Result<Self, EngineError> {
        let limits = limits.clamped_to(&Limits::default());
        if bytes.len() > limits.max_file_size {
            return Err(EngineError::LimitExceeded("file size"));
        }
        Ok(Self {
            bytes,
            limits,
            cancel,
            log: ReadLog::default(),
        })
    }

    /// Supplies chunk `index` of the file ([`FileBytes::supply`]: its checks, in its order, and
    /// its errors; a refused supply changes nothing).
    pub fn supply(&mut self, index: usize, bytes: &[u8]) -> Result<(), SupplyError> {
        self.bytes.supply(index, bytes)
    }

    /// The byte range of chunk `index`, which the host reads to supply it; `None` at or past
    /// the chunk count ([`FileBytes::chunk_span`]).
    pub fn chunk_span(&self, index: usize) -> Option<std::ops::Range<usize>> {
        self.bytes.chunk_span(index)
    }

    /// The number of chunks of the file, `ceil(declared length / CHUNK)`
    /// ([`FileBytes::chunk_count`]).
    pub fn chunk_count(&self) -> usize {
        self.bytes.chunk_count()
    }

    /// Whether the store holds chunk `index` ([`FileBytes::is_held`]): a host that reads ahead
    /// supplies only chunks not held, since a held one is refused with `NoProgress`.
    pub fn is_held(&self, index: usize) -> bool {
        self.bytes.is_held(index)
    }

    /// The chunks the open has asked for so far, each once, in the order first asked.
    pub fn read_log(&self) -> &[usize] {
        &self.log.order
    }

    /// Runs the open from its start on the chunks held now (specs/core/supply-loop.md item 3).
    /// A run that reads a chunk the store doesn't hold ends in [`Step::NeedData`], with the
    /// chunks added to the read log; any other error ends the open, and the store goes with it.
    pub fn run(self) -> Result<Step, EngineError> {
        let Self {
            bytes,
            limits,
            cancel,
            mut log,
        } = self;
        match open_store(bytes, &limits, cancel.clone()) {
            Ok((page_count, recovery)) => Ok(Step::Opened(Document {
                page_count,
                recovery,
                limits,
                read_log: log,
            })),
            Err(Stop::NeedData(chunks, bytes)) => {
                log.note(&chunks, bytes.chunk_count())?;
                Ok(Step::NeedData {
                    opening: Self {
                        bytes,
                        limits,
                        cancel,
                        log,
                    },
                    chunks,
                })
            }
            Err(Stop::Failed(e)) => Err(e),
        }
    }

    /// One run, with a `NeedData` as the error [`EngineError::NeedData`] (the store dropped).
    fn run_once(self) -> Result<Document, EngineError> {
        match self.run()? {
            Step::Opened(doc) => Ok(doc),
            Step::NeedData { chunks, .. } => Err(EngineError::NeedData(chunks)),
        }
    }
}

/// How a run of the open stopped short of a document.
enum Stop {
    /// A read needed these chunks; the store comes back for the rerun.
    NeedData(ChunkSet, FileBytes),
    /// Any other error: the open's answer.
    Failed(EngineError),
}

impl From<ReadFailure> for Stop {
    fn from(f: ReadFailure) -> Self {
        match f.error {
            SyntaxError::NeedData(chunks) => Self::NeedData(chunks, f.bytes),
            e => Self::Failed(e.into()),
        }
    }
}

/// The page tree walk of `xref`, with a `NeedData` taken out of it as a [`Stop`] that gives
/// `xref`'s store back.
fn walk(xref: XrefDocument, limits: &Limits) -> Result<(XrefDocument, Walk), Stop> {
    match jpdf_cos::flat_page_tree(&xref, limits) {
        Err(CosError::Syntax(SyntaxError::NeedData(chunks))) => {
            Err(Stop::NeedData(chunks, xref.into_bytes()))
        }
        walk => Ok((xref, walk)),
    }
}

/// What the page tree walk answers.
type Walk = Result<(usize, Tolerances), CosError>;

/// The open of the file `bytes` holds, under limits already clamped: its page count and what it
/// recovered from.
fn open_store(
    bytes: FileBytes,
    limits: &Limits,
    cancel: Cancel,
) -> Result<(usize, Recovery), Stop> {
    // One job (ADR 0046 points 1 and 2; specs/core/job-tally.md item 4): the reader's tally is
    // zero when `parse_keeping` builds it and no operation is begun on it, so the chain read, the
    // walk and the used-entry rebuild with its second walk charge one tally against the per-job
    // limits, and the open's total work keeps the bound one budget gave it. No operation is
    // begun, so no write is logged: a run that ends in `NeedData` leaves no reader, and the rerun
    // reads the store again from the open's start, its only commit point (specs/core/
    // supply-loop.md item 3; task 10, #1160, counts the undo log in P8).
    // The reader checks `cancel` at every budget checkpoint of the read, both walks and the
    // scan (the used-entry rebuild keeps the budget and its signal).
    // No decoder yet: a filtered cross-reference stream is `Unsupported`, as before the seam,
    // until ADR 0049 task 3 builds the backend and attaches jpdf-filters' decoder here.
    // Boxed through jpdf-mem (P8; specs/tooling/mem-lint.md): `NoDecoder` is zero-sized, so the
    // charge is 0 bytes, but a refusal is `LimitExceeded("memory")` like every other charge.
    let decoder = jpdf_mem::try_box(jpdf_syntax::NoDecoder)
        .map_err(|_| Stop::Failed(EngineError::LimitExceeded("memory")))?;
    let xref = XrefDocument::parse_keeping(bytes, limits, cancel, decoder)?;
    let (xref, walk) = walk(xref, limits)?;
    // ADR 0021 point 2's second trigger (specs/core/rebuild.md item 1): an entry the walk
    // used didn't hold its object. Once the walk has ended `Ok` or `Malformed` (a limit or
    // an unsupported feature is final, point 3), the view is dropped, rebuilt by the scan,
    // and walked again. A rebuilt view never misses, so this runs at most once, and never
    // after `open` returns (point 5). When the scan finds no root, or when the first walk
    // ended `Ok` and the walk of the rebuilt view ends `Malformed`, the open answers what
    // the first walk did, as without the rebuild (point 4: a file that can't be repaired
    // reads as it did). A limit or an unsupported feature in the second walk is final.
    let first = xref.recovery();
    let (recovery, walk) = match walk {
        Ok(_) | Err(CosError::Malformed(_) | CosError::Syntax(SyntaxError::Malformed { .. }))
            if xref.missed_entry() =>
        {
            match xref.rebuild_used_entry_keeping()? {
                Ok(rebuilt) => {
                    let (rebuilt, again) = self::walk(rebuilt, limits)?;
                    match (&walk, &again) {
                        (
                            Ok(_),
                            Err(
                                CosError::Malformed(_)
                                | CosError::Syntax(SyntaxError::Malformed { .. }),
                            ),
                        ) => (first, walk),
                        _ => (rebuilt.recovery(), again),
                    }
                }
                // No root found: the store goes, the open answers the first walk.
                Err(_) => (first, walk),
            }
        }
        walk => (first, walk),
    };
    let (page_count, walked) = walk.map_err(|e| Stop::Failed(e.into()))?;
    Ok((page_count, recovery.adding(walked)))
}

impl Document {
    /// Opens the document whose file `bytes` holds (ADR 0045 point 11: the host supplies the
    /// file's chunks; the engine never fetches): one run of an [`Opening`].
    ///
    /// `limits` can only tighten the defaults: every field is clamped to
    /// [`Limits::default`] first, because the value may come from Swift or JS
    /// (CONSTITUTION 5). A depth of 10^7, for example, would overflow the parser's stack. The
    /// store's declared length is checked against the clamped `max_file_size` again.
    ///
    /// A chunk the open needs that `bytes` doesn't hold is [`EngineError::NeedData`], and the
    /// store goes with the failed open; [`Opening::run`] keeps it for the supply.
    pub fn open(bytes: FileBytes, limits: &Limits) -> Result<Self, EngineError> {
        Opening::new(bytes, limits)?.run_once()
    }

    /// [`Document::open`] of a file held in `bytes`, copied into the document's store
    /// ([`FileBytes::whole`]); [`Document::open_vec`] takes them without a copy.
    pub fn open_slice(bytes: &[u8], limits: &Limits) -> Result<Self, EngineError> {
        let limits = limits.clamped_to(&Limits::default());
        if bytes.len() > limits.max_file_size {
            return Err(EngineError::LimitExceeded("file size"));
        }
        Opening::new(FileBytes::whole(bytes, &limits)?, &limits)?.run_once()
    }

    /// [`Document::open`] of a file read whole into `bytes`, which the document's store takes
    /// without copying ([`FileBytes::from_vec`]).
    pub fn open_vec(bytes: Vec<u8>, limits: &Limits) -> Result<Self, EngineError> {
        Self::open_vec_with_cancel(bytes, limits, Cancel::never())
    }

    /// [`Document::open_vec`] as a job that checks `cancel` at every budget checkpoint (ADR 0046
    /// point 7; specs/core/cancel.md). A set signal ends the open with
    /// [`EngineError::Cancelled`]; the open begins no operation (specs/core/job-tally.md item
    /// 5), so its cancel is dropping the reader it built, and no document is returned. Opening
    /// the same bytes again is a new job.
    pub fn open_vec_with_cancel(
        bytes: Vec<u8>,
        limits: &Limits,
        cancel: Cancel,
    ) -> Result<Self, EngineError> {
        let limits = limits.clamped_to(&Limits::default());
        if bytes.len() > limits.max_file_size {
            return Err(EngineError::LimitExceeded("file size"));
        }
        Opening::with_cancel(FileBytes::from_vec(bytes, &limits)?, &limits, cancel)?.run_once()
    }

    pub fn page_count(&self) -> usize {
        self.page_count
    }

    /// What the open recovered from (ADR 0021 point 6; specs/core/recovery.md): the rebuild's
    /// cause, when the scan's view replaced the file's cross-reference (specs/core/rebuild.md),
    /// and every tolerance the open applied, in each layer.
    pub fn recovery(&self) -> Recovery {
        self.recovery
    }

    /// The limits this document enforces: the caller's, clamped to the defaults.
    pub fn limits(&self) -> &Limits {
        &self.limits
    }

    /// The chunks the open asked for, each once, in the order first asked: J-RD-26's engine
    /// read log (specs/core/supply-loop.md item 4). Empty when the store held every chunk the
    /// open read.
    pub fn read_log(&self) -> &[usize] {
        &self.read_log.order
    }
}
