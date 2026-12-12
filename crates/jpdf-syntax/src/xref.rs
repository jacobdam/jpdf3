//! Cross-reference tables, cross-reference streams and trailers. ISO 32000-2 §7.5.4–§7.5.6,
//! §7.5.8 (the streams' entries are read in `xref_stream.rs`). Spec: specs/core/xref.md.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::Limits;
use crate::cancel::Cancel;
use crate::doc_state::{Cached, DocState, Event, Key, Operation, Record, Value};
use crate::encrypted::{Decryptor, EncryptedDocument};
use crate::error::{SyntaxError, malformed};
use crate::file_bytes::{FileBytes, FileSlice, SupplyError};
use crate::input::Input;
use crate::lexer::{LexBudget, ParseError, Parser, Token, is_whitespace};
use crate::mem;
use crate::object::{Dict, ObjRef, Object, Stream};
use crate::objstm;
use crate::page_walk::PageWalk;
use crate::recovery::{RebuildCause, Recovery, Tolerance, Tolerances};
use crate::scan;
use crate::stream;
use crate::xref_stream;

/// How far from the end of the file `startxref` is searched for. ISO 32000-2 §7.5.5 puts it
/// in the last lines; real files often carry trailing junk, so read leniently.
const STARTXREF_WINDOW: usize = 64 * 1024;

/// One xref entry (ISO 32000-2 §7.5.4, §7.5.8.3), packed into 12 bytes (`kind` fits in the
/// padding) so the default 2^21 entries take 24 MiB.
/// Offsets fit in `u32` because files are far below 4 GiB (`Limits::max_file_size`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Entry {
    num: u32,
    /// The byte offset of an in-use entry; the object stream's number of a compressed one.
    offset: u32,
    /// The generation of an in-use entry; the index in its object stream of a compressed one.
    generation: u16,
    kind: Kind,
}

/// What an [`Entry`] says about its object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Free (a table's `f`, a stream's type 0), or a stream entry of an unknown type, which
    /// §7.5.8.3 reads as a reference to the null object.
    Free,
    /// In use at `offset`: inside the file, or at or past its end (`u32::MAX` for an offset
    /// past `u32`), where a resolve finds no object (specs/core/rebuild.md item 1).
    InUse,
    /// A stream's type 2 entry: object `generation` of the object stream `offset` (§7.5.8.3),
    /// read through `objstm.rs` (§7.5.7).
    Compressed,
    /// A type 2 entry whose index doesn't fit in 16 bits: `Unsupported("object stream index
    /// past 65535")` when resolved, never a failed open.
    CompressedWide,
}

impl Entry {
    pub(crate) fn free(num: u32) -> Self {
        Self::with(num, 0, 0, Kind::Free)
    }

    pub(crate) fn in_use(num: u32, offset: u32, generation: u16) -> Self {
        Self::with(num, offset, generation, Kind::InUse)
    }

    /// Object `index` of the object stream numbered `stream`.
    pub(crate) fn compressed(num: u32, stream: u32, index: u64) -> Self {
        match u16::try_from(index) {
            Ok(i) => Self::with(num, stream, i, Kind::Compressed),
            Err(_) => Self::with(num, stream, 0, Kind::CompressedWide),
        }
    }

    fn with(num: u32, offset: u32, generation: u16, kind: Kind) -> Self {
        Self {
            num,
            offset,
            generation,
            kind,
        }
    }

    /// The object number.
    pub(crate) const fn num(&self) -> u32 {
        self.num
    }

    /// The byte offset of an in-use entry.
    pub(crate) const fn offset(&self) -> u32 {
        self.offset
    }

    /// The generation of an in-use entry.
    pub(crate) const fn generation(&self) -> u16 {
        self.generation
    }

    /// Whether the entry names an object (in use or compressed), for `/Size`'s check.
    fn names_an_object(&self) -> bool {
        matches!(
            self.kind,
            Kind::InUse | Kind::Compressed | Kind::CompressedWide
        )
    }
}

/// The trailer `d`'s `/Root`, as `Dict::get` reads it (P22: a repeated key's last entry), is a
/// reference: ADR 0022 point 5's condition for the newest trailer to decide when it has no
/// `/Encrypt` value, read the same way by the chain read and the rebuild scan
/// (specs/core/rebuild.md item 5). A reference to object 0 is none: an object number is a
/// positive integer (ISO 32000-2 §7.3.10), and pdfinfo reads `/Root 0 0 R` as no `/Root`,
/// reading an older trailer's `/Encrypt` (#871). A reference to a missing object or with a
/// generation its object doesn't have is one: the chain read decides before its table is
/// complete, and no engine reads such a file as encrypted unless the newest trailer has its own
/// `/Encrypt` value (tests/engines/encrypt_trailers.tsv, the `zero`, `missing` and `gen` rows).
pub(crate) fn root_is_ref(d: &Dict) -> bool {
    matches!(d.get(b"Root"), Some(Object::Ref(r)) if r.num > 0)
}

/// Sorts `entries` by number and keeps the first of each number: the stable sort keeps their
/// order among equal numbers and `dedup` keeps the first. The stable sort allocates its own
/// scratch buffer of at most `len` entries, so that bound is admitted for the length of the
/// sort (specs/core/syntax-memory.md item 4).
pub(crate) fn newest_per_number(entries: &mut Vec<Entry>) -> Result<(), SyntaxError> {
    let scratch = entries
        .len()
        .checked_mul(size_of::<Entry>())
        .ok_or(mem::MEMORY)?;
    let held = mem::admit(scratch)?;
    entries.sort_by_key(|e| e.num);
    drop(held);
    entries.dedup_by_key(|e| e.num);
    Ok(())
}

/// Where [`XrefDocument::locate`] finds an object.
enum Location {
    /// At this byte offset of the file.
    At(usize),
    /// In an object stream (a type 2 entry): object `index` of the object stream numbered
    /// `stream`; no index when it doesn't fit in 16 bits ([`Kind::CompressedWide`]).
    Compressed { stream: u32, index: Option<u16> },
    /// Nowhere: a free or missing object, or a generation that doesn't match, is null
    /// (ISO 32000-2 §7.3.10).
    Null,
}

/// A file whose cross-reference information has been read. It owns the file's bytes, in a
/// [`FileBytes`] store, and reads them only through it (ADR 0045 point 1).
/// `Debug` prints the file's bytes and the objects read: it is for plain documents and tests.
#[derive(Debug)]
pub struct XrefDocument {
    bytes: FileBytes,
    limits: Limits,
    /// Sorted by object number, one entry per number (the newest).
    entries: Vec<Entry>,
    trailer: Dict,
    /// Tolerance kinds applied while the cross-reference was read; the lexer and the resolves
    /// note theirs in `budget`.
    tolerances: Tolerances,
    /// Why the rebuild replaced the file's cross-reference, when it did (ADR 0021 point 2).
    rebuilt: Option<RebuildCause>,
    /// Every value a read writes, behind its undo log (ADR 0045 point 4; specs/core/doc-state.md).
    state: DocState,
    /// The handler an encrypted document was given ([`EncryptedDocument::attach`]): every
    /// object this document parses goes through it before it is cached (ADR 0022 point 7).
    decryptor: Option<Box<dyn Decryptor>>,
    /// Whether the chain read selected an `/Encrypt` value: a compressed object is then
    /// `Unsupported` ([`objstm::ENCRYPTED`]), handler or not.
    encrypted: bool,
}

/// A read of the file that ended in an error before it built a document (the chain read, the
/// rebuild scan), with the store it read: [`XrefDocument::parse_keeping`] and
/// [`XrefDocument::rebuild_used_entry_keeping`] give it back so that the engine can supply the
/// chunks a [`SyntaxError::NeedData`] names and read again (ADR 0045 points 3 and 11;
/// specs/core/supply-loop.md item 2).
#[derive(Debug)]
pub struct ReadFailure {
    /// The read's error.
    pub error: SyntaxError,
    /// The store the read read, with every chunk it held.
    pub bytes: FileBytes,
}

impl ReadFailure {
    fn new(error: SyntaxError, bytes: FileBytes) -> Self {
        Self { error, bytes }
    }

    /// The error alone; the store is dropped.
    pub fn into_error(self) -> SyntaxError {
        self.error
    }
}

/// What [`XrefDocument::open`] found: a document to read, or an encrypted one that reads
/// nothing but its encryption dictionary until a handler is attached (ADR 0022 Enforcement 1).
#[derive(Debug)]
pub enum Opened {
    Plain(XrefDocument),
    Encrypted(EncryptedDocument),
}

/// The `/Encrypt` entry the chain read selected (ADR 0022 point 5), with what
/// [`EncryptedDocument`] needs from its trailer.
#[derive(Debug)]
pub(crate) struct EncryptEntry {
    /// The entry's value, moved out of its trailer: not null, and the trailer's only `/Encrypt`
    /// key.
    pub(crate) value: Object,
    /// Where that trailer's section starts, for the errors about the value.
    pub(crate) offset: usize,
    /// The first `/ID` string of that trailer, if it has one.
    pub(crate) id: Option<Vec<u8>>,
}

/// What the chain read found: the entries (one per number, the newest), the trailer entries
/// kept, the tolerances it applied, the sections' spans and, with `Mode::Select`, the selected
/// `/Encrypt` entry.
struct Chain {
    entries: Vec<Entry>,
    trailer: Dict,
    seen: Tolerances,
    spans: BTreeMap<usize, usize>,
    selected: Option<EncryptEntry>,
}

/// The chain read alone, without the rebuild a `Malformed` answer starts (tests of the chain
/// read's own exit paths and budget checks), and the cause it set. `select`: as `open` reads
/// it, else as `parse`.
#[cfg(test)]
pub(crate) fn chain_only(
    data: &[u8],
    limits: &Limits,
    select: bool,
) -> (Result<(), SyntaxError>, RebuildCause) {
    let budget = LexBudget::new(data.len(), limits);
    let mode = if select { Mode::Select } else { Mode::Refuse };
    let mut cause = RebuildCause::NoStartxref;
    let got = XrefDocument::read_chain(data.into(), limits, mode, &budget, &mut cause, &mut false)
        .map(|_| ());
    (got, cause)
}

/// The chain read alone, as `parse` reads it, with a budget that checks `cancel` (tests that
/// count the checks the chain read makes before a rebuild starts).
#[cfg(test)]
pub(crate) fn chain_with_cancel(data: &[u8], limits: &Limits, cancel: Cancel) {
    let mut budget = LexBudget::new(data.len(), limits);
    budget.set_cancel(cancel);
    let mut cause = RebuildCause::NoStartxref;
    let _ = XrefDocument::read_chain(
        data.into(),
        limits,
        Mode::Refuse,
        &budget,
        &mut cause,
        &mut false,
    );
}

/// The bytes and objects the chain read alone charged to a fresh budget before it answered,
/// as `parse` reads it.
#[cfg(test)]
pub(crate) fn chain_charges(data: &[u8], limits: &Limits) -> (usize, usize) {
    let budget = LexBudget::new(data.len(), limits);
    let mut cause = RebuildCause::NoStartxref;
    let _ = XrefDocument::read_chain(
        data.into(),
        limits,
        Mode::Refuse,
        &budget,
        &mut cause,
        &mut false,
    );
    (budget.used(), budget.objects())
}

/// How far [`XrefDocument::read`] goes once it finds an `/Encrypt` value.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Refuse at once, as `parse` always has (`Unsupported("encrypted documents")`).
    Refuse,
    /// Read the rest of the chain and return the entry ([`XrefDocument::open`]).
    Select,
}

impl XrefDocument {
    /// Reads `startxref`, then every cross-reference section reachable through `/Prev`; when that
    /// chain read is `Malformed`, rebuilds the view by one scan of the file instead
    /// (specs/core/rebuild.md). An encrypted document is `Unsupported("encrypted documents")`,
    /// as soon as the trailer that selects its `/Encrypt` has been read: [`XrefDocument::open`]
    /// is the reader that returns it.
    ///
    /// The bytes are copied into a [`FileBytes`] store with every chunk supplied
    /// ([`FileBytes::whole`]); [`XrefDocument::parse_bytes`] takes a store.
    pub fn parse(data: &[u8], limits: &Limits) -> Result<Self, SyntaxError> {
        Self::parse_bytes(FileBytes::whole(data, limits)?, limits)
    }

    /// [`XrefDocument::parse`] of the file `bytes` holds.
    pub fn parse_bytes(bytes: FileBytes, limits: &Limits) -> Result<Self, SyntaxError> {
        Self::parse_bytes_with_cancel(bytes, limits, Cancel::never())
    }

    /// [`XrefDocument::parse_bytes`] as a job that checks `cancel` at every budget checkpoint
    /// (ADR 0046 point 7; specs/core/cancel.md): a set signal is `Cancelled`, and no reader is
    /// returned. The reader returned keeps checking `cancel` until [`Self::set_cancel`].
    pub fn parse_bytes_with_cancel(
        bytes: FileBytes,
        limits: &Limits,
        cancel: Cancel,
    ) -> Result<Self, SyntaxError> {
        Self::parse_keeping(bytes, limits, cancel).map_err(ReadFailure::into_error)
    }

    /// [`XrefDocument::parse_bytes_with_cancel`] that gives the store back with its error, so
    /// the engine's supply loop can supply the chunks a `NeedData` names and run the open again
    /// (ADR 0045 points 3 and 11; specs/core/supply-loop.md item 2). Every error comes with the
    /// store, unchanged but for the chunks it held.
    pub fn parse_keeping(
        bytes: FileBytes,
        limits: &Limits,
        cancel: Cancel,
    ) -> Result<Self, ReadFailure> {
        Self::read(bytes, limits, Mode::Refuse, cancel).map(|(doc, _)| doc)
    }

    /// Reads the file as [`XrefDocument::parse`] does, but returns an encrypted document as
    /// [`Opened::Encrypted`]: its `/Encrypt` and first `/ID` element selected by ADR 0022 point
    /// 5 (specs/core/security-handler.md, Encrypted open).
    pub fn open(data: &[u8], limits: &Limits) -> Result<Opened, SyntaxError> {
        Self::open_bytes(FileBytes::whole(data, limits)?, limits)
    }

    /// [`XrefDocument::open`] of the file `bytes` holds.
    pub fn open_bytes(bytes: FileBytes, limits: &Limits) -> Result<Opened, SyntaxError> {
        match Self::read(bytes, limits, Mode::Select, Cancel::never())
            .map_err(ReadFailure::into_error)?
        {
            (doc, None) => Ok(Opened::Plain(doc)),
            (doc, Some(entry)) => EncryptedDocument::new(doc, entry).map(Opened::Encrypted),
        }
    }

    /// The read of `parse` and `open`: the chain read, or the rebuild when the chain read is
    /// `Malformed` (ADR 0021 point 2; specs/core/rebuild.md item 1). With `Mode::Select`, also
    /// the selected `/Encrypt` entry; a rebuilt document never has one (the scan refuses
    /// `/Encrypt`, point 3).
    fn read(
        bytes: FileBytes,
        limits: &Limits,
        mode: Mode,
        cancel: Cancel,
    ) -> Result<(Self, Option<EncryptEntry>), ReadFailure> {
        if bytes.len() > limits.max_file_size {
            return Err(ReadFailure::new(
                SyntaxError::LimitExceeded("file size"),
                bytes,
            ));
        }
        let data = Input::from(&bytes);
        let mut budget = LexBudget::new(data.len(), limits);
        budget.set_cancel(cancel);
        // The step of the chain read under way: the cause of a `Malformed` error from it.
        let mut cause = RebuildCause::NoStartxref;
        let mut selected = false;
        let chain = match Self::read_chain(data, limits, mode, &budget, &mut cause, &mut selected) {
            Ok(chain) => chain,
            // `open` read on past a selected `/Encrypt` value, which `parse` refuses as soon as it
            // is read: a `Malformed` older section after it is refused the same way, not
            // rebuilt, so the selected value is never dropped (the scan may not see its trailer).
            Err(SyntaxError::Malformed { .. }) if selected => {
                return Err(ReadFailure::new(
                    SyntaxError::Unsupported("encrypted documents"),
                    bytes,
                ));
            }
            // A limit or unsupported error is final (ADR 0021 point 3).
            Err(e @ SyntaxError::Malformed { .. }) => {
                return Self::rebuild(bytes, limits, budget, cause, e).map(|doc| (doc, None));
            }
            Err(e) => return Err(ReadFailure::new(e, bytes)),
        };
        let doc = Self {
            bytes,
            limits: limits.clone(),
            entries: chain.entries,
            trailer: chain.trailer,
            // What the chain read's lexer and stream reads noted (a name escape, a repeated key,
            // a cross-reference stream's body) goes with the view, so a new job keeps it.
            tolerances: chain.seen.union(budget.noted()),
            rebuilt: None,
            state: DocState::new(budget, chain.spans, None),
            decryptor: None,
            encrypted: chain.selected.is_some(),
        };
        Ok((doc, chain.selected))
    }

    /// The rebuild (ADR 0021 points 2 and 4; specs/core/rebuild.md items 5 and 6): the scan's
    /// view replaces the whole cross-reference, drawing on the lexing budget and the object
    /// count the chain read spent. The chain read's table, spans and tolerances were dropped
    /// with its `Err`, so one table is alive at a time. With no `/Root` found, `error`, the
    /// chain read's, is returned. The tolerances the chain read's and the scan's lexers noted
    /// are dropped too: only what the rebuilt view's resolves note counts, with the scan's own
    /// reading of its trailers' `/Encrypt`.
    fn rebuild(
        bytes: FileBytes,
        limits: &Limits,
        budget: LexBudget,
        cause: RebuildCause,
        error: SyntaxError,
    ) -> Result<Self, ReadFailure> {
        match Self::rebuilt_by_scan(bytes, limits, budget, cause, None)? {
            Ok(doc) => Ok(doc),
            Err(bytes) => Err(ReadFailure::new(error, bytes)),
        }
    }

    /// The scan's view with `cause` set ([`Self::rebuild`]), or the store back when the scan
    /// finds no root. `op` is the operation in progress, which goes on in the new view with its state
    /// as a commit point (ADR 0045 point 6: the decision to rebuild is one). The scan runs over
    /// that state, which holds its continuation and makes its commit points
    /// (specs/core/rebuild.md item 7); the scan's end is one more, after the kinds its lexer
    /// noted are dropped.
    fn rebuilt_by_scan(
        bytes: FileBytes,
        limits: &Limits,
        budget: LexBudget,
        cause: RebuildCause,
        op: Option<Operation>,
    ) -> Result<Result<Self, FileBytes>, ReadFailure> {
        let state = DocState::new(budget, BTreeMap::new(), op);
        scan::ScanState::start(&state, limits);
        let view = match scan::scan(Input::from(&bytes), limits, &state) {
            Ok(Some(view)) => view,
            Ok(None) => return Ok(Err(bytes)),
            Err(e) => return Err(ReadFailure::new(e, bytes)),
        };
        state.budget().restore(Tolerances::NONE);
        state.commit();
        Ok(Ok(Self {
            bytes,
            limits: limits.clone(),
            entries: view.entries,
            trailer: view.trailer,
            tolerances: view.tolerances,
            rebuilt: Some(cause),
            state,
            decryptor: None,
            encrypted: false,
        }))
    }

    /// The chain read: `startxref`, then every cross-reference section reachable through
    /// `/Prev`. Before each step it sets `cause` to the [`RebuildCause`] a `Malformed` error
    /// from that step is (specs/core/rebuild.md item 1). It sets `selected_value` once it has
    /// selected an `/Encrypt` value (`Mode::Select`).
    fn read_chain(
        data: Input<'_>,
        limits: &Limits,
        mode: Mode,
        budget: &LexBudget,
        cause: &mut RebuildCause,
        selected_value: &mut bool,
    ) -> Result<Chain, SyntaxError> {
        let (mut offset, startxref_intact) = find_startxref(data, limits, budget, cause)?;
        let mut seen = Tolerances::NONE;
        if !startxref_intact {
            seen = seen.with(Tolerance::StartxrefLayout);
        }
        let mut entries: Vec<Entry> = Vec::new();
        let mut spans: BTreeMap<usize, usize> = BTreeMap::new();
        let mut trailer = TrailerParts::default();
        // Offsets of the sections read so far (a map with unit values: `jpdf-mem` charges map
        // inserts, specs/core/syntax-memory.md).
        let mut visited: HashMap<usize, ()> = HashMap::new();
        let mut total_entries: usize = 0;
        // Offsets of the `/XRefStm` values tried so far, each with what it gave: each offset is
        // tried once, and each stream read counts as a section against `max_xref_sections`,
        // with the `/Prev` chain's, until its own trailer's `/Prev` reaches it (`Tried::Read`).
        let mut stm_tried: HashMap<usize, Tried> = HashMap::new();
        let mut stm_read: usize = 0;
        // Set once the newest trailer has made the document unencrypted, to the tolerance kind
        // an older trailer's `/Encrypt` value then sets: `EncryptNullOverOlder` for an
        // `/Encrypt` key whose last entry is null there, `EncryptAbsentOverOlder` for no
        // `/Encrypt` key there.
        let mut encrypt_decided: Option<Tolerance> = None;
        // Whether the newest trailer's `/Root` (as `Dict::get` reads it) is a reference; set
        // when the first section is read.
        let mut newest_root_is_ref: Option<bool> = None;
        // `Mode::Select`: the selected `/Encrypt` entry.
        let mut selected: Option<EncryptEntry> = None;
        let src = Source {
            data,
            limits,
            budget,
        };
        // Whether `offset` is a `/Prev 0` (ADR 0021 point 2, row 6).
        let mut prev_zero = false;
        // Where each `startxref` or `/Prev` section read so far starts its first token
        // (`Section::start`): what a `/Prev 0` at a header is checked against.
        let mut starts: HashMap<usize, ()> = HashMap::new();
        let over_sections = |visited: &HashMap<usize, ()>, stm_read: usize| {
            visited.len().saturating_add(stm_read) > limits.max_xref_sections
        };
        loop {
            // A `/Prev 0` back to a section read at offset 0 (a file without a header) is a
            // loop like any other.
            if mem::hash_insert(&mut visited, offset, ())?.is_some() {
                *cause = RebuildCause::PrevLoop;
                return Err(malformed("/Prev loop in cross-reference chain", offset));
            }
            // A `/Prev` to the stream its own trailer's `/XRefStm` read (#1028) reaches that
            // section: it is read from what that read kept, as qpdf and mutool read it, its
            // dictionary a trailer (tests/engines/prev_xrefstm.tsv), and it moves from the
            // `/XRefStm` count to the chain's, so it counts once and its records are not read
            // again.
            let kept = match stm_tried.get_mut(&offset) {
                Some(Tried::Read(kept)) => kept.take(),
                _ => None,
            };
            if kept.is_some() {
                stm_read = stm_read.saturating_sub(1);
            }
            // A `/Prev 0` counts as a section only once offset 0 is found to hold one (below).
            if !prev_zero && over_sections(&visited, stm_read) {
                return Err(SyntaxError::LimitExceeded("cross-reference sections"));
            }
            // Sections, like objects, never overlap in a well-formed file; hostile files stack
            // many sections over one expensive trailer body.
            if overlaps(&spans, offset, None) {
                *cause = RebuildCause::SectionsOverlap;
                return Err(malformed("cross-reference sections overlap", offset));
            }
            // `/Prev 0` where offset 0 holds no section (the file header is there, the usual
            // case) is read as no `/Prev`: the chain ends at the section that has it (ADR 0021
            // point 2, row 6, as qpdf and pdfinfo read it; mutool rebuilds). Offset 0 gets the
            // test every `startxref` and `/Prev` offset gets, white space and comments before
            // the token included (`OffsetBeforeToken`, so a header followed by an older table
            // reaches that table, as on main): it holds no section when there is neither `xref`
            // nor a cross-reference stream's dictionary there (the `NoSectionAtOffset` cause),
            // and nothing was added to the entries, spans or the entry count. It holds no new
            // section either when the token past the white space and comments at offset 0 starts
            // a section this chain already read (a file whose only table follows its header),
            // compared by where each section's token starts, not by the offset that reached it
            // (`startxref 8` at the header's line break, R2.1 of PR #1219): that is the section
            // with this `/Prev 0`, or a newer one, not an older one. What the
            // look-ahead's lexer noted there (a name escape, a repeated `/Type`) is taken back,
            // since nothing there is read; the bytes lexed and the objects parsed stay charged.
            // Where offset 0 reaches a section not read yet (a file without a header, or a
            // header and then the original table), `/Prev 0` is followed like any `/Prev`, and a
            // section there that fails to parse is `BadSection`.
            let read_there = if prev_zero && starts_before_token(data, 0)? {
                let start = Parser::new(data, 0, limits, budget).lexer.token_start()?;
                !starts.contains_key(&start)
            } else {
                true
            };
            let noted = budget.noted();
            let read = if !read_there {
                None
            } else if let Some(section) = kept {
                Some(section)
            } else {
                match parse_section(
                    src,
                    offset,
                    Want::Section,
                    &mut entries,
                    &mut total_entries,
                    &mut seen,
                    cause,
                ) {
                    Err(SyntaxError::Malformed { .. })
                        if prev_zero && *cause == RebuildCause::NoSectionAtOffset =>
                    {
                        None
                    }
                    other => Some(other?),
                }
            };
            let Some(section) = read else {
                budget.restore(noted);
                seen = seen.with(Tolerance::PrevZero);
                break;
            };
            if prev_zero && over_sections(&visited, stm_read) {
                return Err(SyntaxError::LimitExceeded("cross-reference sections"));
            }
            // A stream section's span starts at its header, where its own entry points, so a
            // resolve of the stream's object doesn't overlap it (S1.2 of PR #1498); a table's at
            // the offset, as before. A stream reached again by another offset before the same
            // header overlaps it, as a table reached so does.
            let key = if section.table { offset } else { section.start };
            let again = !section.table && key != offset && starts.contains_key(&key);
            mem::hash_insert(&mut starts, section.start, ())?;
            let (mut section_trailer, end) = (section.trailer, section.end);
            if again || overlaps(&spans, key, Some(end)) {
                *cause = RebuildCause::SectionsOverlap;
                return Err(malformed("cross-reference sections overlap", offset));
            }
            mem::btree_insert(&mut spans, key, end)?;
            // ISO 32000-2 §7.5.8.4: a hybrid file's table section leaves out what only readers
            // of cross-reference streams can read (objects in object streams), on purpose; a
            // reader of streams looks in the table, then in the stream at `/XRefStm`, then
            // through `/Prev`. Its entries go right after the table's, so after the sort below a
            // table entry wins over the stream's for the same number, a free one included, as
            // qpdf and mutool read it (specs/core/xref.md, Hybrid files). A stream's own
            // `/XRefStm` means nothing and is not read.
            if section.table {
                let read = match section_trailer.get_noting(b"XRefStm", &mut seen) {
                    None => true,
                    Some(Object::Integer(at)) => match usize::try_from(*at) {
                        // An offset an earlier table named was tried then: a stream read has its
                        // entries in already, ahead of this older table's, and one that failed
                        // fails again, so neither is read again (R1.4, R2.1 of PR #1026).
                        Ok(at) if stm_tried.contains_key(&at) => {
                            matches!(stm_tried.get(&at), Some(Tried::Read(_)))
                        }
                        Ok(at) => {
                            let tried = match read_xref_stm(
                                src,
                                at,
                                &mut spans,
                                &mut entries,
                                &mut total_entries,
                                &mut seen,
                            )? {
                                // Kept only when this trailer's `/Prev` names the same
                                // offset (#1028): the next step takes it, so at most one is
                                // held. A `/Prev` from another trailer reads it again.
                                Some(section) => {
                                    let next = matches!(
                                        section_trailer.get(b"Prev"),
                                        Some(Object::Integer(p)) if usize::try_from(*p) == Ok(at)
                                    );
                                    Tried::Read(next.then_some(section))
                                }
                                None => Tried::Ignored,
                            };
                            let read = matches!(tried, Tried::Read(_));
                            mem::hash_insert(&mut stm_tried, at, tried)?;
                            // Counted once read, so an ignored `/XRefStm` counts nothing (R1.1
                            // of PR #1026); at most one stream is read past the limit, and its
                            // records are within `max_xref_entries`, which every record read,
                            // failed streams' included, counts against.
                            if read {
                                stm_read = stm_read.saturating_add(1);
                                if visited.len().saturating_add(stm_read) > limits.max_xref_sections
                                {
                                    return Err(SyntaxError::LimitExceeded(
                                        "cross-reference sections",
                                    ));
                                }
                            }
                            read
                        }
                        Err(_) => false,
                    },
                    Some(_) => false,
                };
                if !read {
                    seen = seen.with(Tolerance::XRefStmIgnored);
                }
            }
            // The newest trailer decides (ADR 0022 point 5; #861, and the owner's ruling on #869,
            // option 1). Each entry is the one `Dict::get` reads (P22: a repeated key's last
            // entry, none when that is null; #739). An `/Encrypt` value there is unsupported
            // (`parse`) or selected (`open`). With no `/Encrypt` value there (no key, or a null
            // last entry), when that trailer's `/Root` is a reference, the document is
            // unencrypted and older trailers' `/Encrypt` are not read, as qpdf, mutool and
            // pdfinfo read it (tests/engines/encrypt_trailers.tsv). Both are lenient reads
            // (CONSTITUTION 17): an update trailer repeats the previous one's entries (§7.5.6),
            // and by §7.3.7 a null is no entry. Without that `/Root` the newest trailer decides
            // nothing, and the newest older trailer with an `/Encrypt` key is read as before
            // #869: a null there is no entry, a value there is refused (below). The rebuild scan
            // reads the same `/Root` (`root_is_ref`). A repeated `/Root` there is noted by
            // `fill_from`, a repeated `/Encrypt` here (`RepeatedKey`).
            let root_ok = *newest_root_is_ref.get_or_insert_with(|| root_is_ref(&section_trailer));
            // `open` reads on past a selected value: older trailers' `/Encrypt` are then not
            // looked at, and only their entries and `/ID` are read.
            let mut selects_here = false;
            if selected.is_none() && encrypt_decided.is_none() {
                if section_trailer.get_noting(b"Encrypt", &mut seen).is_some() {
                    if mode == Mode::Refuse {
                        return Err(SyntaxError::Unsupported("encrypted documents"));
                    }
                    if !trailer.newest {
                        // Reached only when the newest trailer has no `/Encrypt` value and its
                        // `/Root` is not a reference (tests/engines/encrypt_trailers.tsv). Mostly
                        // the engines split there (qpdf and mutool find no `/Root`, pdfinfo reads
                        // the older `/Encrypt`), and a refusal is no tolerance (P14, ADR 0025);
                        // where all three open it, the refusal is the gate's: for a direct
                        // catalog dictionary (the table's `dict` rows that read `u u u`),
                        // because that `/Root` is not a reference.
                        return Err(SyntaxError::Unsupported(
                            "/Encrypt only in an older trailer",
                        ));
                    }
                    selects_here = true;
                } else if root_ok {
                    // Only the newest trailer gets here with `root_ok`: with that `/Root` it
                    // selects or refuses a value, or decides here. An older trailer without a
                    // value gets here only without it, and decides nothing. An `/Encrypt` key
                    // with no value is a null last entry.
                    let keyed = section_trailer.0.iter().any(|(k, _)| k == b"Encrypt");
                    encrypt_decided = Some(if keyed {
                        Tolerance::EncryptNullOverOlder
                    } else {
                        Tolerance::EncryptAbsentOverOlder
                    });
                }
            } else if let Some(kind) = encrypt_decided
                && section_trailer.get_noting(b"Encrypt", &mut seen).is_some()
            {
                // The newest trailer's reading left this older value unread.
                seen = seen.with(kind);
            }
            if selects_here {
                *selected_value = true;
                let value = take_value(&mut section_trailer, b"Encrypt");
                selected = Some(EncryptEntry {
                    value,
                    offset,
                    id: take_first_id(&mut section_trailer, &mut seen),
                });
            }
            // Match by reference: cloning first would deep-copy a hostile /Prev (a huge array)
            // only to reject it. A bad `/Prev` is a section that fails to parse.
            *cause = RebuildCause::BadSection;
            let prev = match section_trailer.get_noting(b"Prev", &mut seen) {
                None => None,
                Some(Object::Integer(p)) => Some(
                    usize::try_from(*p).map_err(|_| malformed("negative /Prev offset", offset))?,
                ),
                Some(_) => return Err(malformed("/Prev is not an integer", offset)),
            };
            trailer.fill_from(section_trailer)?;
            trailer.newest = false;
            match prev {
                None => break,
                Some(p) => {
                    offset = p;
                    prev_zero = p == 0;
                }
            }
        }
        if trailer.fallback {
            seen = seen.with(Tolerance::TrailerEntryFallback);
        }
        if trailer.repeated {
            seen = seen.with(Tolerance::RepeatedKey);
        }
        let size = trailer.size.as_ref().and_then(|(_, v)| v.as_integer());
        if size.is_none() {
            seen = seen.with(Tolerance::SizeMissing);
        }
        let trailer = trailer.into_dict()?;
        // ISO 32000-2 §7.5.6: sections were read newest first, so the newest entry wins.
        newest_per_number(&mut entries)?;
        let top_in_use = entries
            .iter()
            .rev()
            .find(|e| e.names_an_object())
            .map(|e| i64::from(e.num));
        if let (Some(size), Some(top)) = (size, top_in_use)
            && top >= size
        {
            seen = seen.with(Tolerance::SizeTooSmall);
        }
        Ok(Chain {
            entries,
            trailer,
            seen,
            spans,
            selected,
        })
    }

    /// Charges `cost` bytes, kept for as long as this document, to
    /// `Limits::max_retained_bytes_per_document` (the encrypted open's dictionary, `/ID` and
    /// exempt set, ADR 0017 requirement 5): past it, `LimitExceeded("retained bytes")`.
    /// It is checked beside the job's admitted values, as an admission is (ADR 0046 point 5):
    /// values the job hasn't admitted are evicted, least recently used first, to make room.
    pub(crate) fn retain(&self, cost: u64) -> Result<(), SyntaxError> {
        if !self.fits_job(cost) {
            return Err(SyntaxError::LimitExceeded("retained bytes"));
        }
        self.state
            .keep(cost, self.limits.max_retained_bytes_per_document);
        Ok(())
    }

    /// Whether the job admitted `r` (ADR 0046 point 5): cached, charged, and not evicted until
    /// the job releases it.
    pub(crate) fn is_admitted(&self, r: ObjRef) -> bool {
        self.state.is_admitted(r)
    }

    /// Whether `r` is cached (tests).
    #[cfg(test)]
    pub(crate) fn is_cached(&self, r: ObjRef) -> bool {
        self.state.is_cached(r)
    }

    /// The document's state (tests, crates/jpdf-syntax/src/doc_state_tests.rs).
    #[cfg(test)]
    pub(crate) fn state(&self) -> &DocState {
        &self.state
    }

    /// Bytes lexed so far, for the encrypted open's tests.
    #[cfg(test)]
    pub(crate) fn lexed(&self) -> usize {
        self.state.budget().used()
    }

    /// Makes every later parse go through `decryptor`. The cache is emptied, so an object
    /// resolved before (the encryption dictionary and what it references, read undecrypted)
    /// is parsed again and given to it too; the byte spans stay, since the objects are the same.
    pub(crate) fn set_decryptor(&mut self, decryptor: Box<dyn Decryptor>) {
        self.state.clear_caches();
        self.decryptor = Some(decryptor);
    }

    /// Begins operation `op` (ADR 0045 point 3; specs/core/doc-state.md item 3): from now on
    /// every write of a read is logged, and the state now is the operation's first commit
    /// point. `op` again, while it is in progress, is its rerun and changes nothing; another
    /// operation in progress is cancelled first ([`Self::cancel`]), and its refused restore, if
    /// any, is returned once `op` has begun.
    pub fn begin(&mut self, op: Operation) -> Result<(), SyntaxError> {
        self.state.begin(op)
    }

    /// Ends the operation in progress, keeping every write it made (a run that returned
    /// something other than `NeedData`). Without one, nothing happens.
    pub fn end(&mut self) {
        self.state.end();
    }

    /// Puts the document's state back to the last commit point of the operation in progress
    /// and ends it (ADR 0045 point 5). Without one, nothing happens.
    pub fn cancel(&mut self) -> Result<(), SyntaxError> {
        self.state.cancel()
    }

    /// The cancel signal every later budget checkpoint of this reader reads (ADR 0046 point 7;
    /// specs/core/cancel.md), the next job's: a check that finds it set returns `Cancelled`, and
    /// the caller then runs [`Self::cancel`]. [`Cancel::never`] removes it. No restore, `begin`
    /// or rebuild changes it.
    pub fn set_cancel(&mut self, cancel: Cancel) {
        self.state.set_cancel(cancel);
    }

    /// A commit point of the operation in progress (ADR 0045 point 6), for a resumable reader:
    /// a later [`Self::restore`] goes back to the state now. Without one, nothing happens.
    pub fn commit(&self) {
        self.state.commit();
    }

    /// What `read` answers from the page tree walk's continuation (ADR 0045 point 6;
    /// specs/core/page-walk.md): `None` when no walk is in progress. `read` must not call this
    /// document's other page walk methods.
    pub fn page_walk<R>(&self, read: impl FnOnce(Option<&PageWalk>) -> R) -> R {
        self.state.page_walk(read)
    }

    /// A commit point of the page tree walk: `write` changes its continuation, then the
    /// document commits ([`Self::commit`]). A `write` that fails must leave the continuation as
    /// it found it; nothing commits then. This is the continuation's only write but
    /// [`Self::drop_page_walk`], so a restore never needs to change it. `write` must not call
    /// this document's other methods.
    pub fn commit_page_walk<E>(
        &self,
        write: impl FnOnce(&mut Option<PageWalk>) -> Result<(), E>,
    ) -> Result<(), E> {
        self.state.commit_page_walk(write)
    }

    /// Takes the page tree walk's continuation out once the walk answers something final (an
    /// error other than `NeedData`), with no commit point. [`Self::end`] and [`Self::cancel`]
    /// take it out too.
    pub fn drop_page_walk(&self) {
        self.state.drop_page_walk();
    }

    /// Puts the document's state back to the last commit point of the operation in progress,
    /// which stays in progress (a run that ended in `NeedData`, ADR 0045 point 4). Without one,
    /// nothing happens.
    pub fn restore(&self) -> Result<(), SyntaxError> {
        self.state.restore()
    }

    /// The trailer entries the engine uses (`/Root` as a reference, `/Size` as an integer):
    /// `/Root` from the newest trailer only (ADR 0039 point 3), `/Size` from the newest trailer
    /// in the `/Prev` chain that has a usable one.
    pub fn trailer(&self) -> &Dict {
        &self.trailer
    }

    /// What this reader recovered from (ADR 0021 point 6; specs/core/recovery.md): the
    /// rebuild's cause when the scan's view replaced the file's cross-reference
    /// (specs/core/rebuild.md), the tolerances applied while the cross-reference was read, and
    /// those the resolves of the job in progress applied, or of the last job when none is (a
    /// resolve that fails adds none). A new job starts with none (ADR 0046 point 6): the
    /// report of a whole `open` is read before the job ends, as `jpdf_engine::Document::open`
    /// does.
    pub fn recovery(&self) -> Recovery {
        Recovery::new(
            self.rebuilt,
            self.tolerances.union(self.state.budget().noted()),
        )
    }

    /// Whether a read on the file's own cross-reference found an in-use entry that doesn't hold
    /// its object: no `N G obj` with the entry's number and generation at its offset, an offset
    /// at or past the end of the file included, or an offset inside an object read before
    /// (specs/core/rebuild.md item 1). Always `false` on a rebuilt view, so the rebuild runs at
    /// most once.
    pub fn missed_entry(&self) -> bool {
        self.rebuilt.is_none() && self.state.missed()
    }

    /// The rebuild started by an entry the open used (ADR 0021 point 2's second trigger;
    /// specs/core/rebuild.md item 1), for `jpdf_engine::Document::open` once its walk has ended
    /// `Ok` or `Malformed` with [`Self::missed_entry`] set. This view's table, cache and spans
    /// are dropped before the scan runs (one table alive at a time), and the scan draws on the
    /// lexing budget and the object count spent so far, as the chain read's rebuild does. With
    /// no root found it answers `None`: the caller answers what it read without the rebuild
    /// (specs/core/rebuild.md item 1). A view with no missed entry, or one already rebuilt, is
    /// returned as it is; an encrypted one is `Unsupported("encrypted documents")`, since the
    /// scan's view would drop its `/Encrypt`.
    pub fn rebuild_used_entry(self) -> Result<Option<Self>, SyntaxError> {
        self.rebuild_used_entry_keeping()
            .map(Result::ok)
            .map_err(ReadFailure::into_error)
    }

    /// [`Self::rebuild_used_entry`] that gives the store back: with its error, and in place of
    /// `None` when the scan finds no root, so the engine's supply loop can supply the chunks a
    /// `NeedData` names and run the open again (specs/core/supply-loop.md item 2).
    pub fn rebuild_used_entry_keeping(self) -> Result<Result<Self, FileBytes>, ReadFailure> {
        if !self.missed_entry() {
            return Ok(Ok(self));
        }
        if self.encrypted || self.decryptor.is_some() {
            return Err(ReadFailure::new(
                SyntaxError::Unsupported("encrypted documents"),
                self.bytes,
            ));
        }
        // `this` goes out of scope at the end of the block: every field not moved out (the
        // table, the trailer, the cache, the spans, the object streams) is dropped there.
        let (bytes, limits, (budget, op)) = {
            let this = self;
            let Self {
                bytes,
                limits,
                state,
                ..
            } = this;
            (bytes, limits, state.rebuilt())
        };
        Self::rebuilt_by_scan(bytes, &limits, budget, RebuildCause::UsedEntry, op)
    }

    /// Bytes charged against `Limits::max_retained_bytes_per_document`: the value cache's
    /// costs, the values the job in progress admitted and those it may evict, and the
    /// non-evictable charges (`retain`). A restore leaves the cache's part as it is (ADR 0046
    /// point 9 (c)).
    pub fn retained_bytes(&self) -> u64 {
        self.state.retained()
    }

    /// The retained costs of the values the job in progress admitted (ADR 0046 point 5): part
    /// of the tally, so a restore puts it back to the commit point and `begin` of another job
    /// sets it to 0.
    pub fn admitted_bytes(&self) -> u64 {
        self.state.admitted_total()
    }

    /// The retained cost of the cache entry of object stream `stream`'s offset table
    /// ([`entry_cost`]), if it is cached (tests).
    #[cfg(test)]
    pub(crate) fn objstm_cost(&self, stream: u32) -> Option<u64> {
        self.state.cached(Key::Table(stream)).map(|e| e.cost())
    }

    /// What `r`'s cache entry costs beyond its value's [`retained_cost`]: the entry's `Arc` and
    /// its record (tests; 0 when `r` isn't cached).
    #[cfg(test)]
    pub(crate) fn entry_extra(&self, r: ObjRef) -> u64 {
        self.state
            .cached(r)
            .map_or(0, |e| e.cost().saturating_sub(value_cost(e.value())))
    }

    /// Objects built so far, against `max_objects_per_job` (tests).
    #[cfg(test)]
    pub(crate) fn objects_built(&self) -> usize {
        self.state.budget().objects()
    }

    /// Bytes charged to the lexing budget so far, and the spans held: the sections' and the
    /// tally's (tests). A token read
    /// that charges no byte (such as a lexer error at the first byte) leaves both unchanged.
    #[cfg(test)]
    pub(crate) fn read_state(&self) -> (usize, usize) {
        let spans = self.state.spans().len();
        (
            self.state.budget().used(),
            spans.saturating_add(self.state.sections().len()),
        )
    }

    /// Resolves an indirect reference. ISO 32000-2 §7.3.10: a reference to a free or missing
    /// object is the null object.
    ///
    /// The value is shared: resolving the same reference again returns the cached object without
    /// re-parsing it, as long as it fit in the retained-bytes budget. Its charges to the job are
    /// the same whatever the cache holds (ADR 0046 point 4; specs/core/resolve-cache.md).
    ///
    /// A chunk it needs that the store doesn't hold is `NeedData`, after which the document's
    /// state is back at the last commit point of the operation in progress (ADR 0045 point 4;
    /// without one, nothing is put back).
    pub fn resolve(&self, r: ObjRef) -> Result<Arc<Object>, SyntaxError> {
        self.stopped(self.read_object(r))
    }

    /// [`Self::read_key`] for the object `r`.
    fn read_object(&self, r: ObjRef) -> Result<Arc<Object>, SyntaxError> {
        match self.read_key(Key::Object(r))? {
            Value::Object(value) => Ok(value),
            // An object's key is never produced as a table (`Self::produce`).
            Value::Table(_) => Err(malformed("object read as an object stream table", 0)),
        }
    }

    /// [`Self::read_key`] for the offset table of the object stream numbered `stream`.
    fn read_table(&self, stream: u32) -> Result<Arc<objstm::Table>, SyntaxError> {
        match self.read_key(Key::Table(stream))? {
            Value::Table(table) => Ok(table),
            // A table's key is never produced as an object (`Self::produce`).
            Value::Object(_) => Err(malformed("object stream table read as an object", 0)),
        }
    }

    /// `read(key)` (ADR 0046 point 4; specs/core/resolve-cache.md item 1), the one path of every
    /// read of an object or an object stream's table, without the restore after `NeedData`. It
    /// appends the value-read event to the production that reads `key`, if any, then: a value
    /// the job admitted is returned as it is; a cached one replays its record
    /// ([`Self::replay`]), then is admitted if it fits ([`Self::admit`]); any other is produced
    /// with its record and cached and admitted if it fits ([`Self::remember`]). A read that
    /// fails takes back the kinds it noted and admits nothing; a value it cached or looked up
    /// stays cached, evictable.
    ///
    /// The read holds the entry it replays (ADR 0046 point 4): when a dependency produced again
    /// during the replay evicts it (#1060's R4.5), the entry, charged through `jpdf-mem` when it
    /// was made, stays alive until the read ends, and its admission caches it again.
    fn read_key(&self, key: Key) -> Result<Value, SyntaxError> {
        let budget = self.state.budget();
        let outer = !budget.in_production();
        budget.record(Event::Read(key));
        budget.refused()?;
        let hit = self.state.lookup(key);
        if let Some(entry) = &hit
            && self.state.is_admitted(key)
        {
            return Ok(entry.value().clone());
        }
        if outer {
            self.check_start(key)?;
        }
        let noted = budget.noted();
        let admissions = budget.admissions();
        let unchecked = budget.unchecked();
        let got = match hit {
            Some(entry) => self.replay(entry.record()).and_then(|()| {
                self.admit(key, &entry)?;
                Ok(entry.value().clone())
            }),
            None => self.produce(key),
        };
        let got = match got {
            Ok(value) if outer => self.check_spans().map(|()| value),
            got => got,
        };
        if got.is_err() {
            budget.restore(noted);
            self.state.take_back_admissions(admissions);
            budget.truncate_unchecked(unchecked);
        }
        got
    }

    /// The overlap check of an outer read of an object, before its production or replay: where
    /// its one span event would start (an in-use object's offset; a compressed object's object
    /// stream offset, when its production would get that far) inside a span the sections or the
    /// tally hold is `Malformed("indirect objects overlap")` at once, and a missed entry
    /// ([`Self::check_spans`]). An object's production appends exactly that one span event (its
    /// dependencies, object-stream tables and an inline `/Length`, append none), so when the
    /// production succeeds the check after it fails there too; when it would fail first (a
    /// header that doesn't match, a limit), the overlap is the answer instead, as the header
    /// check gave it before #1240. Checking first keeps the job from parsing those bytes again,
    /// so the objects a job parses stay about one pass over the file (a file hiding each page
    /// inside the previous one's string, `jpdf-engine`'s
    /// `objects_nested_in_strings_are_rejected_as_overlapping`; an object stream hidden in a
    /// string, `objstm_tests::an_object_stream_inside_a_checked_span_is_refused_before_its_read`).
    /// It reads only the tally and what `open` fixed, outside every production (ADR 0046 point 6).
    fn check_start(&self, key: Key) -> Result<(), SyntaxError> {
        let Key::Object(r) = key else {
            return Ok(());
        };
        let offset = match self.locate(r) {
            Location::At(offset) => offset,
            // `Self::compressed` refuses these before it reads the object stream.
            Location::Compressed { stream, index } if !self.encrypted && index.is_some() => {
                let s = ObjRef {
                    num: stream,
                    generation: 0,
                };
                match self.locate(s) {
                    Location::At(at) => at,
                    _ => return Ok(()),
                }
            }
            _ => return Ok(()),
        };
        if starts_inside(self.state.sections(), offset)
            || starts_inside(&self.state.spans(), offset)
        {
            self.state.set_missed(true);
            return Err(malformed("indirect objects overlap", offset));
        }
        Ok(())
    }

    /// The overlap check of an outer read (ADR 0046 point 6; specs/core/resolve-cache.md item
    /// 5), when its production or replay has ended: each span event it appended, in order, is
    /// checked against the spans of the sections and trailers `open` read and the tally's spans,
    /// then added to the tally's. A span at the start of one already there is the same object
    /// read again: it passes and adds nothing. An overlap is `Malformed("indirect objects
    /// overlap")` at the span's start, and the spans this check added are taken back (the read
    /// takes back the rest of what it wrote, [`Self::read_key`]). A span that starts inside an
    /// earlier one is an entry not holding its object (specs/core/rebuild.md item 1): the view
    /// keeps that it missed an entry, as a header read there did before ADR 0046.
    fn check_spans(&self) -> Result<(), SyntaxError> {
        let spans = self.state.budget().take_unchecked();
        let mut added: Vec<usize> = Vec::new();
        let mut checked = Ok(());
        for &(start, end) in &spans {
            let tally = self.state.spans();
            let sections = self.state.sections();
            if overlaps(sections, start, Some(end)) || overlaps(&tally, start, Some(end)) {
                if starts_inside(sections, start) || starts_inside(&tally, start) {
                    self.state.set_missed(true);
                }
                checked = Err(malformed("indirect objects overlap", start));
                break;
            }
            if tally.contains_key(&start) || sections.contains_key(&start) {
                continue;
            }
            drop(tally);
            // Its slot first, so a span added is always taken back on failure.
            if let Err(e) = mem::push(&mut added, start) {
                checked = Err(e);
                break;
            }
            if let Err(e) = self.state.insert_span(start, end) {
                added.pop();
                checked = Err(e);
                break;
            }
        }
        if checked.is_err() {
            for &start in &added {
                self.state.take_back_span(start);
            }
        }
        checked
    }

    /// The production of the object `r`: parsed where its entry puts it.
    fn produce_object(&self, r: ObjRef) -> Result<Value, SyntaxError> {
        let value = match self.locate(r) {
            Location::At(offset) => self.parse_at(r, offset)?,
            Location::Compressed { stream, index } => self.compressed(r, stream, index, true)?,
            Location::Null => mem::arc(Object::Null)?,
        };
        Ok(Value::Object(value))
    }

    /// Produces `key` with its record (a miss of [`Self::read_key`]), then caches it if it
    /// fits. An object is parsed where its entry puts it; a table is read from its object
    /// stream ([`Self::objstm_table`]). A failure leaves no record and caches nothing; the read
    /// takes back the span events it appended ([`Self::read_key`]).
    fn produce(&self, key: Key) -> Result<Value, SyntaxError> {
        if let Key::Object(r) = key
            && let Location::Null = self.locate(r)
        {
            return mem::arc(Object::Null).map(Value::Object);
        }
        let budget = self.state.budget();
        budget.begin_frame(true)?;
        let made = match key {
            Key::Object(r) => self.produce_object(r),
            Key::Table(stream) => self.objstm_table(stream).map(Value::Table),
        };
        // A production that fails keeps no record: its frame is dropped, with nothing copied.
        let value = made.inspect_err(|_| budget.drop_frame())?;
        budget
            .end_frame()
            .and_then(|record| self.remember(key, &value, record))?;
        Ok(value)
    }

    /// Appends `record`'s events to the job's tally, each check made at its event as the
    /// production made it (ADR 0046 point 4), so a hit charges what its miss charges and ends in
    /// the `LimitExceeded` its miss would. The events go to no production's record (a hit's
    /// reader keeps only its value-read event). A value-read event reads its value through
    /// [`Self::read_key`]; a `Malformed` or `Unsupported` there is what the production caught, so
    /// the replay goes on.
    ///
    /// A span event is appended as the production appended it ([`LexBudget::span`]), for the
    /// outer read to check when it ends (ADR 0046 point 6): a restore takes the tally's spans
    /// back but leaves the cache (ADR 0046 point 9 (c)), so a rerun that finds the value cached
    /// checks its span again, as the first run did.
    fn replay(&self, record: &Record) -> Result<(), SyntaxError> {
        let budget = self.state.budget();
        budget.begin_frame(false)?;
        let got = self.replay_events(record.events());
        let ended = budget.end_frame();
        got.and(ended.map(drop))
    }

    fn replay_events(&self, events: &[Event]) -> Result<(), SyntaxError> {
        let budget = self.state.budget();
        let mut marks: Vec<(Tolerances, usize)> = Vec::new();
        for event in events {
            match *event {
                Event::Lexed(n) => budget.charge(n),
                Event::Checked(n) => {
                    budget.charge(n);
                    budget.check()?;
                }
                Event::Objects(n) => budget.charge_objects(n)?,
                Event::Noted(kinds) => budget.note_all(kinds),
                Event::Mark => mem::push(&mut marks, (budget.noted(), budget.admissions()))?,
                Event::TakeBack(number) => {
                    if let Some(&(kinds, admissions)) =
                        usize::try_from(number).ok().and_then(|i| marks.get(i))
                    {
                        budget.restore(kinds);
                        self.state.take_back_admissions(admissions);
                    }
                }
                Event::Span(start, end) => budget.span(start, end)?,
                Event::Read(dep) => match self.read_key(dep) {
                    Ok(_) | Err(SyntaxError::Malformed { .. } | SyntaxError::Unsupported(_)) => {}
                    Err(e) => return Err(e),
                },
                Event::Missed => self.state.set_missed(true),
            }
        }
        Ok(())
    }

    /// Whether a value of retained cost `cost` fits the job's rule (ADR 0046 point 5): beside
    /// the non-evictable charges and the values the job admitted, under
    /// `Limits::max_retained_bytes_per_document`. It reads the tally, not the cache.
    fn fits_job(&self, cost: u64) -> bool {
        self.state
            .kept()
            .saturating_add(self.state.admitted_total())
            .saturating_add(cost)
            <= self.limits.max_retained_bytes_per_document
    }

    /// [`Self::resolve`] for a read that only feeds the recovery report (specs/core/recovery.md
    /// item 4): an entry it finds not holding its object, its own or one it reads on the way
    /// (an indirect `/Length`), is not kept as a missed entry, so a report read never starts
    /// the rebuild (specs/core/rebuild.md item 1). A miss recorded before it stays.
    pub fn resolve_for_report(&self, r: ObjRef) -> Result<Arc<Object>, SyntaxError> {
        let before = self.state.missed();
        let got = self.read_object(r);
        self.state.set_missed(before);
        // After the flag, so a run ending in `NeedData` leaves the flag as the commit point had it.
        self.stopped(got)
    }

    /// `got`, with the document's state put back to the operation's last commit point when it is
    /// `NeedData` (ADR 0045 point 4): the run that returns it ends there, and its rerun repeats
    /// the work since that point and charges it once. Every public read returns through this, so
    /// no `NeedData` leaves the reader with a write of its run kept. A restore whose charge is
    /// refused (specs/core/doc-state.md item 5) is the answer instead.
    fn stopped<T>(&self, got: Result<T, SyntaxError>) -> Result<T, SyntaxError> {
        if let Err(SyntaxError::NeedData(_)) = &got {
            self.state.restore()?;
        }
        got
    }

    /// The store this document reads, given back when the document is dropped
    /// (specs/core/supply-loop.md item 2): the engine supplies the chunks a `NeedData` named and
    /// reads the file again from it.
    pub fn into_bytes(self) -> FileBytes {
        self.bytes
    }

    /// Supplies chunk `index` of the file (ADR 0045 point 8; [`FileBytes::supply`], whose checks
    /// and errors it has), so that the run of the operation in progress can be rerun after
    /// `NeedData`. It changes no other state of the document.
    pub fn supply(&mut self, index: usize, bytes: &[u8]) -> Result<(), SupplyError> {
        self.bytes.supply(index, bytes)
    }

    /// The raw (still encoded) data of a stream this document returned: the bytes of the file
    /// in `stream.data`, borrowed from the chunk that holds them or copied, charged through
    /// `jpdf-mem`, when they cross chunks (ADR 0045 Enforcement 1). A stream from another
    /// document gives whatever bytes of this file lie in that range (empty when it is out of
    /// bounds), never a panic. A chunk of the range that isn't held is `NeedData`; a refused
    /// copy is `LimitExceeded("memory")`.
    /// After `NeedData` the state is put back as [`Self::resolve`] puts it.
    pub fn stream_data(&self, stream: &Stream) -> Result<FileSlice<'_>, SyntaxError> {
        let got = self.input().read(stream.data.clone());
        Ok(self.stopped(got)?.unwrap_or(FileSlice::Borrowed(&[])))
    }

    /// The file's bytes, as every reader of this document reads them.
    fn input(&self) -> Input<'_> {
        Input::from(&self.bytes)
    }

    /// Where `r`'s entry puts it: at its offset when it is in use with `r`'s generation, in an
    /// object stream when it is a type 2 entry and `r`'s generation is 0 (§7.5.7: a compressed
    /// object's generation is 0). Otherwise `r` is the null object (ISO 32000-2 §7.3.10: a
    /// reference to a free or missing object).
    fn locate(&self, r: ObjRef) -> Location {
        let Some(entry) = self
            .entries
            .binary_search_by_key(&r.num, |e| e.num)
            .ok()
            .and_then(|i| self.entries.get(i))
        else {
            return Location::Null;
        };
        match entry.kind {
            Kind::InUse if entry.generation == r.generation => {
                Location::At(usize::try_from(entry.offset).unwrap_or(usize::MAX))
            }
            Kind::Compressed if r.generation == 0 => Location::Compressed {
                stream: entry.offset,
                index: Some(entry.generation),
            },
            Kind::CompressedWide if r.generation == 0 => Location::Compressed {
                stream: entry.offset,
                index: None,
            },
            _ => Location::Null,
        }
    }

    /// Whether `r` is a compressed object (a type 2 entry, matched as [`Self::locate`] does).
    pub(crate) fn is_compressed(&self, r: ObjRef) -> bool {
        matches!(self.locate(r), Location::Compressed { .. })
    }

    /// Reads the `N G obj` header of `r` at `offset`, the offset of `r`'s in-use entry; the
    /// returned parser stands before the object's value. When the entry doesn't hold its object
    /// (a header that doesn't match or fails to lex, an offset at or past the end of the file),
    /// the view keeps that it missed an entry ([`Self::missed_entry`]; specs/core/rebuild.md
    /// item 1); a limit is not a miss. An offset inside an object read before is found by the
    /// outer read's overlap check ([`Self::check_spans`]), not here: a production branches only
    /// on what the bytes decide (ADR 0046 point 4).
    fn open_object(&self, r: ObjRef, offset: usize) -> Result<Parser<'_, '_>, SyntaxError> {
        let header = (|| {
            let mut p = Parser::new(self.input(), offset, &self.limits, self.state.budget());
            let header = (
                p.lexer.next_token()?,
                p.lexer.next_token()?,
                p.lexer.next_token()?,
            );
            match header {
                (Some(Token::Integer(n)), Some(Token::Integer(g)), Some(Token::Keyword(k)))
                    if k.is(b"obj") && n == i64::from(r.num) && g == i64::from(r.generation) =>
                {
                    Ok(p)
                }
                _ => Err(malformed("object header does not match xref", offset)),
            }
        })();
        let p = match header {
            Ok(p) => p,
            Err(e @ SyntaxError::Malformed { .. }) => {
                self.state.set_missed(true);
                self.state.budget().record(Event::Missed);
                return Err(e);
            }
            Err(e) => return Err(e),
        };
        if starts_before_token(self.input(), offset)? {
            self.state.budget().note(Tolerance::OffsetBeforeToken);
        }
        Ok(p)
    }

    /// The object `r` whose entry gives `offset`: its header, its value (and a stream's body),
    /// then the span event.
    fn parse_at(&self, r: ObjRef, offset: usize) -> Result<Arc<Object>, SyntaxError> {
        let mut p = self.open_object(r, offset)?;
        // `endobj` is not required: the value, and the body of a stream, is all we need.
        let mut value = match p.parse_object()? {
            // ISO 32000-2 §7.3.8.1: a dictionary followed by `stream` is a stream object.
            Object::Dict(dict) if p.lexer.eat_keyword(b"stream")? => {
                let length = || {
                    stream::length_of(&dict, self.state.budget(), |l| self.indirect_length(l, r))
                };
                let data = stream::read_body(&mut p.lexer, length)?;
                Object::Stream(mem::boxed(Stream { dict, data })?)
            }
            value => value,
        };
        let end = p.lexer.pos();
        // ADR 0022 point 7: the handler decides what in it is decrypted, and decrypts it.
        if let Some(decryptor) = &self.decryptor {
            decryptor.decrypt_object(r, &mut value)?;
        }
        let value = mem::arc(value)?;
        self.state.budget().span(offset, end)?;
        Ok(value)
    }

    /// The value of the indirect `/Length` `l` of the stream object `stream` (ISO 32000-2
    /// §7.3.8.2). Only an integer is usable. The object's value is parsed without looking for
    /// a stream body after it, so reading a length never reads another stream, and a length
    /// that is the stream itself, or a stream whose length leads back to it, can't recurse
    /// (specs/core/streams.md item 6). The value goes through the handler, as every parsed
    /// object does (ADR 0022 point 7), and is neither recorded nor cached: the stream's resolve
    /// may still fail, and a failed resolve leaves no span and no cache entry for its own key or
    /// its length (specs/core/syntax-memory.md item 5; a compressed length's object-stream table
    /// is a value of its own and stays cached); a later resolve of `l` parses it again. It is
    /// parsed whether or not a resolve cached it, so its events are in the stream's record
    /// whatever the cache held (specs/core/resolve-cache.md item 5). A
    /// `Malformed` object is unusable, so the stream's length is recovered, and what its read
    /// noted is taken back (a mark and a take-back in the record); a limit, and any other
    /// handler error, is final.
    fn indirect_length(&self, l: ObjRef, stream: ObjRef) -> Result<stream::Length, SyntaxError> {
        let unusable = Ok(stream::Length::Unusable);
        if l == stream {
            return unusable;
        }
        // §7.5.7: an object stream's `/Length` is not in an object stream, whether a resolve
        // cached it or not.
        if self.state.loading_objstm() && self.is_compressed(l) {
            return Err(malformed(
                "object stream /Length in an object stream",
                self.offset_of(stream),
            ));
        }
        let offset = match self.locate(l) {
            Location::At(offset) => offset,
            // A compressed length is read as the object is, and is not cached (#1449); its
            // object stream's table is read through `read(key)` and is cached as the value it
            // is. An error reading it is the stream's error, not a length to recover. A value
            // that is not an integer is unusable, and what its read noted (and the admissions
            // it made) is taken back, as for an in-use one.
            Location::Compressed { stream: s, index } => {
                let mark = self.state.budget().mark()?;
                let value = self.compressed(l, s, index, false)?;
                return Ok(match value.as_integer() {
                    Some(n) => stream::Length::Value(n),
                    None => {
                        self.state.take_back(mark);
                        stream::Length::Unusable
                    }
                });
            }
            Location::Null => return unusable,
        };
        let mark = self.state.budget().mark()?;
        let read = self.open_object(l, offset).and_then(|mut p| {
            let mut value = p.parse_object()?;
            if let Some(decryptor) = &self.decryptor {
                decryptor.decrypt_object(l, &mut value)?;
            }
            Ok(value)
        });
        let length = match read {
            Ok(Object::Integer(n)) => Ok(stream::Length::Value(n)),
            Ok(_) => Ok(stream::Length::Unusable),
            Err(e) => Err(e),
        };
        match length {
            Ok(stream::Length::Value(n)) => Ok(stream::Length::Value(n)),
            Ok(stream::Length::Unusable) | Err(SyntaxError::Malformed { .. }) => {
                self.state.take_back(mark);
                Ok(stream::Length::Unusable)
            }
            Err(e) => Err(e),
        }
    }

    /// The compressed object `r`, object `index` of the object stream numbered `stream` (§7.5.7).
    /// The object stream's table is a value of its own, read through [`Self::read_table`], so
    /// the production that reads `r` records it as a value-read event and a hit replays the
    /// table's record (or produces the table again when it isn't cached). With `record` set (a
    /// resolve of `r`), the object stream's span is appended as a span event, as a resolve
    /// appends its object's, for the outer read to check ([`Self::check_spans`]), so an overlap
    /// of the object stream and a type 1 object is found whichever is read first in a job: the
    /// later of the two reads is malformed. The span event is the production's, not the
    /// table's: a read that then fails takes it back ([`Self::read_key`]), so a failed resolve
    /// leaves no span (specs/core/syntax-memory.md item 5), while the table it read stays cached
    /// as the value it is. With `record` unset (a `/Length`; like an in-use `/Length`, it
    /// appends no span), nothing is appended.
    fn compressed(
        &self,
        r: ObjRef,
        stream: u32,
        index: Option<u16>,
        record: bool,
    ) -> Result<Arc<Object>, SyntaxError> {
        if self.encrypted {
            return Err(objstm::ENCRYPTED);
        }
        let index = index.ok_or(objstm::WIDE)?;
        let table = self.read_table(stream)?;
        let slot = table.slot(index, r.num)?;
        let value = mem::arc(objstm::parse(
            self.input(),
            slot,
            &self.limits,
            self.state.budget(),
        )?)?;
        if record {
            let (at, end) = table.span();
            self.state.budget().span(at, end)?;
        }
        Ok(value)
    }

    /// Reads the offset table of the object stream numbered `stream` (the production of
    /// [`Key::Table`]). The stream is the object `stream 0 R` at a type 1 entry (§7.5.7: an
    /// object stream's generation is 0), read by [`Self::objstm_body`]; one at a type 2 entry is
    /// an object stream in an object stream, and a free or missing one is not there. It records
    /// no span: each compressed object's resolve records the object stream's
    /// ([`Self::compressed`]).
    fn objstm_table(&self, stream: u32) -> Result<Arc<objstm::Table>, SyntaxError> {
        let s = ObjRef {
            num: stream,
            generation: 0,
        };
        // The entry has no place in the file for these two errors: offset 0.
        let at = match self.locate(s) {
            Location::At(at) => at,
            Location::Compressed { .. } => {
                return Err(malformed("object stream in an object stream", 0));
            }
            Location::Null => return Err(malformed("object stream not found", 0)),
        };
        let (body, end) = self.objstm_body(s, at)?;
        mem::arc(objstm::Table::read(
            self.input(),
            &body,
            (at, end),
            &self.limits,
            self.state.budget(),
        )?)
    }

    /// The object stream `s` at `at` and where it ends, read for its table whether or not a
    /// resolve cached it, so the `/Length` rule holds whatever was resolved before: its header,
    /// its dictionary and its body, with its `/Length` read as any stream's except that one in an
    /// object stream is malformed (§7.5.7). It checks no span (ADR 0046 point 4), is not cached
    /// and goes through no handler (a compressed object of an encrypted document is refused
    /// first); [`Self::compressed`] appends its span event for a resolve.
    fn objstm_body(&self, s: ObjRef, at: usize) -> Result<(Stream, usize), SyntaxError> {
        let not_stream = || malformed("object stream is not a stream", at);
        let mut p = self.open_object(s, at)?;
        let Object::Dict(dict) = p.parse_object()? else {
            return Err(not_stream());
        };
        if !p.lexer.eat_keyword(b"stream")? {
            return Err(not_stream());
        }
        let was = self.state.replace_loading_objstm(true);
        let length =
            || stream::length_of(&dict, self.state.budget(), |l| self.indirect_length(l, s));
        let data = stream::read_body(&mut p.lexer, length);
        self.state.replace_loading_objstm(was);
        let data = data?;
        let end = p.lexer.pos();
        Ok((Stream { dict, data }, end))
    }

    /// Where the in-use object `r` starts in the file, for an error about it (0 if it is not
    /// in use).
    fn offset_of(&self, r: ObjRef) -> usize {
        match self.locate(r) {
            Location::At(at) => at,
            _ => 0,
        }
    }

    /// Caches `value` with its `record` as `key` and admits it in the job when its cost
    /// ([`entry_cost`]) fits the job's rule ([`Self::fits_job`]), evicting what the job hasn't
    /// admitted to make room ([`Self::admit`]); otherwise caches nothing, so each later read of
    /// it in the job produces it again. A refused charge for the entry or the admission is the
    /// memory limit, and nothing is cached or admitted.
    fn remember(&self, key: Key, value: &Value, record: Record) -> Result<(), SyntaxError> {
        let cost = entry_cost(value, &record);
        if !self.fits_job(cost) {
            return Ok(());
        }
        let entry = mem::arc(Cached::new(value.clone(), record, cost))?;
        self.admit(key, &entry)
    }

    /// Admits `key` in the job when its entry's cost fits the job's rule ([`Self::fits_job`]),
    /// and caches the entry if it isn't (a miss, or a hit whose entry was evicted during its
    /// replay), evicting values the job hasn't admitted, least recently used first, until it
    /// fits (ADR 0046 point 5). A value that doesn't fit is neither admitted nor cached. A
    /// refused charge admits and caches nothing.
    fn admit(&self, key: Key, entry: &Arc<Cached>) -> Result<(), SyntaxError> {
        let cost = entry.cost();
        if !self.fits_job(cost) {
            return Ok(());
        }
        let admissions = self.state.budget().admissions();
        self.state.admit(key, cost)?;
        let max = self.limits.max_retained_bytes_per_document;
        let cached = self.state.cache_admitted(key, entry, max);
        // `Ok(false)` is unreachable by `fits_job` (`ValueCache::insert_pinned`); if reached,
        // the value is neither admitted nor cached, as one that doesn't fit.
        if !matches!(cached, Ok(true)) {
            self.state.take_back_admissions(admissions);
        }
        cached.map(drop)
    }
}

/// The retained cost of a cache entry holding `value` and its `record` (ADR 0046 point 5;
/// specs/core/resolve-cache.md item 2): the value's ([`value_cost`]), the entry's own `Arc`
/// allocation (two counters and a [`Cached`]), the recency links of its map slot
/// ([`crate::value_cache::slot_links_cost`]), and the record's buffer, none when it is empty.
pub(crate) fn entry_cost(value: &Value, record: &Record) -> u64 {
    let entry = alloc_bytes(size_u64(size_of::<Cached>()).saturating_add(16))
        .saturating_add(crate::value_cache::slot_links_cost());
    let events = match record.heap_len() {
        0 => 0,
        n => alloc_bytes(size_u64(n)),
    };
    value_cost(value)
        .saturating_add(entry)
        .saturating_add(events)
}

/// What a cached value keeps alive besides its entry and record: an object's
/// [`retained_cost`], or a table's ([`objstm::Table::retained_cost`]).
pub(crate) fn value_cost(value: &Value) -> u64 {
    match value {
        Value::Object(o) => retained_cost(o),
        Value::Table(t) => t.retained_cost(),
    }
}

/// Fixed cost of one cache entry in the map: the key and the `Arc` pointer (16 bytes) in a
/// B-tree node at least 5/11 full, plus internal nodes and the node's allocator header (about
/// 54 bytes; specs/core/resolve-cache.md).
pub(crate) const CACHE_ENTRY_OVERHEAD: u64 = 64;

/// Bytes the allocator really holds for a heap allocation of `n` bytes. This is glibc's
/// malloc on 64-bit Linux, where the judge runs: an 8-byte header, rounded up to 16, at least
/// 32 bytes. A 1-byte name costs 32, not 1 (specs/core/memory-budget.md, #109).
pub(crate) fn alloc_bytes(n: u64) -> u64 {
    if n == 0 {
        return 0;
    }
    n.saturating_add(8 + 15).max(32 + 15) & !15
}

/// Bytes a cached object keeps alive: the entry overhead, the `Arc` allocation holding the
/// root `Object` and its two counters, and every heap allocation below it, by capacity, as
/// allocator chunks.
pub(crate) fn retained_cost(o: &Object) -> u64 {
    let arc = size_u64(size_of::<Object>()).saturating_add(16);
    CACHE_ENTRY_OVERHEAD
        .saturating_add(alloc_bytes(arc))
        .saturating_add(heap_bytes(o))
}

/// Heap bytes owned by `o`, not counting `o` itself. Recursion depth is the object's nesting
/// depth, which the parser that built it already bounded by `Limits::max_nesting_depth` with
/// larger stack frames than this one.
fn heap_bytes(o: &Object) -> u64 {
    match o {
        Object::String(s) | Object::Name(s) => alloc_bytes(size_u64(s.capacity())),
        Object::Array(items) => items.iter().fold(
            alloc_bytes(size_u64(items.capacity()).saturating_mul(size_u64(size_of::<Object>()))),
            |sum, item| sum.saturating_add(heap_bytes(item)),
        ),
        Object::Dict(d) => dict_heap_bytes(d),
        Object::Stream(s) => {
            alloc_bytes(size_u64(size_of::<Stream>())).saturating_add(dict_heap_bytes(&s.dict))
        }
        Object::Null | Object::Bool(_) | Object::Integer(_) | Object::Real(_) | Object::Ref(_) => 0,
    }
}

/// Heap bytes owned by a dictionary: its entry buffer, keys and values. The data of a stream
/// is a range of the file, not owned.
fn dict_heap_bytes(d: &Dict) -> u64 {
    d.0.iter().fold(
        alloc_bytes(
            size_u64(d.0.capacity()).saturating_mul(size_u64(size_of::<(Vec<u8>, Object)>())),
        ),
        |sum, (k, v)| {
            sum.saturating_add(alloc_bytes(size_u64(k.capacity())))
                .saturating_add(heap_bytes(v))
        },
    )
}

pub(crate) fn size_u64(n: usize) -> u64 {
    u64::try_from(n).unwrap_or(u64::MAX)
}

/// Whether a range starting at `start` (ending at `end`, once known) overlaps a recorded span.
/// A range with the same start as a recorded one is the same object re-read: not an overlap.
fn overlaps(spans: &BTreeMap<usize, usize>, start: usize, end: Option<usize>) -> bool {
    if spans.contains_key(&start) {
        return false;
    }
    let inside_earlier = starts_inside(spans, start);
    let covers_later = end.is_some_and(|end| {
        spans
            .range(start.saturating_add(1)..)
            .next()
            .is_some_and(|(s, _)| *s < end)
    });
    inside_earlier || covers_later
}

/// Whether `start` lies inside a recorded span that starts before it.
fn starts_inside(spans: &BTreeMap<usize, usize>, start: usize) -> bool {
    spans
        .range(..start)
        .next_back()
        .is_some_and(|(_, e)| *e > start)
}

/// A trailer entry kept: its key, in an exact buffer, and its value.
type Kept = Option<(Vec<u8>, Object)>;

/// The trailer entries the engine reads (ISO 32000-2 §7.5.5, Table 15), so a hostile trailer full
/// of junk does not stay in memory while the rest of the document is parsed.
pub(crate) struct TrailerParts {
    root: Kept,
    size: Kept,
    /// Whether the next trailer given to `fill_from` is the newest of the chain.
    newest: bool,
    /// Whether a kept entry is not the newest trailer's own (P22: the one `Dict::get` reads
    /// there) ([`Tolerance::TrailerEntryFallback`]).
    fallback: bool,
    /// Whether a trailer read for a missing entry had more than one entry for that key
    /// ([`Tolerance::RepeatedKey`]).
    repeated: bool,
}

impl Default for TrailerParts {
    fn default() -> Self {
        Self {
            root: None,
            size: None,
            newest: true,
            fallback: false,
            repeated: false,
        }
    }
}

impl TrailerParts {
    /// Takes from `trailer` each entry still missing. Sections are read newest first. `/Root`
    /// comes from the newest trailer only (ADR 0039 point 3: qpdf and mutool find no `/Root` in
    /// an update trailer without one, so the older trailer's is not read). `/Size` comes from
    /// the newest trailer that has a usable one: §7.5.6 says an update's trailer should repeat
    /// the earlier entries, and every engine reads an older `/Size` (#78).
    /// A trailer's entry for a key is the one `Dict::get` reads (P22: the last, and none when
    /// that is null); it is usable when `/Root` is a reference and `/Size` an integer. So at
    /// most 2 entries are kept, each key in an exact buffer: a
    /// charged copy of its bytes, and the parsed trailer is dropped. A trailer is read for a
    /// key while that entry is missing (for `/Root`, the newest trailer only): then two or more
    /// entries for it there set `repeated`, whatever their values.
    pub(crate) fn fill_from(&mut self, mut trailer: Dict) -> Result<(), SyntaxError> {
        let from_older = !self.newest;
        let is_ref = |v: &Object| matches!(v, Object::Ref(_));
        let is_int = |v: &Object| matches!(v, Object::Integer(_));
        for (key, read, slot, usable) in [
            // An older trailer's `/Root` is never read (ADR 0039 point 3).
            (
                &b"Root"[..],
                self.newest,
                &mut self.root,
                is_ref as fn(&Object) -> bool,
            ),
            (b"Size", true, &mut self.size, is_int),
        ] {
            if !read || slot.is_some() {
                continue;
            }
            let found = trailer.lookup(key);
            self.repeated |= found.repeated;
            if !found.value.is_some_and(usable) {
                continue;
            }
            self.fallback |= from_older;
            let mut exact = mem::with_capacity(key.len())?;
            mem::extend_from_slice(&mut exact, key)?;
            *slot = Some((exact, take_value(&mut trailer, key)));
        }
        Ok(())
    }

    /// `/Root` then `/Size`, in an exact buffer.
    fn into_dict(self) -> Result<Dict, SyntaxError> {
        let n = usize::from(self.root.is_some()).saturating_add(usize::from(self.size.is_some()));
        let mut kept: Vec<(Vec<u8>, Object)> = mem::with_capacity(n)?;
        for entry in self.root.into_iter().chain(self.size) {
            mem::push(&mut kept, entry)?;
        }
        Ok(Dict(kept))
    }
}

/// Moves out the value `Dict::get` reads for `key` (its last entry; null in its place), or
/// null with no entry or a null last entry (P22).
fn take_value(trailer: &mut Dict, key: &[u8]) -> Object {
    trailer
        .0
        .iter_mut()
        .rev()
        .find(|(k, _)| k == key)
        .map_or(Object::Null, |(_, v)| std::mem::replace(v, Object::Null))
}

/// Moves out the first element of the trailer's `/ID` (§14.4) when `Dict::get` reads an array
/// whose first element is a string; anything else is no `/ID` (ADR 0022 point 5). A repeated
/// `/ID` key is noted in `seen`.
fn take_first_id(trailer: &mut Dict, seen: &mut Tolerances) -> Option<Vec<u8>> {
    match trailer.get_noting(b"ID", seen) {
        Some(Object::Array(items)) if matches!(items.first(), Some(Object::String(_))) => {}
        _ => return None,
    }
    match take_value(trailer, b"ID") {
        Object::Array(items) => match items.into_iter().next() {
            Some(Object::String(id)) => Some(id),
            _ => None,
        },
        _ => None,
    }
}

/// Whether the byte at `offset` is white space or starts a comment: the token an offset points to
/// comes later ([`Tolerance::OffsetBeforeToken`]).
fn starts_before_token(data: Input<'_>, offset: usize) -> Result<bool, SyntaxError> {
    Ok(data
        .byte(offset)?
        .is_some_and(|b| is_whitespace(b) || b == b'%'))
}

/// ISO 32000-2 §7.5.5: the file's last three lines are `startxref`, the offset and `%%EOF`.
/// Whether the bytes from the keyword at `at` are laid out so: an end-of-line marker (or the
/// start of the file) before the keyword, one between each line, the offset in decimal digits,
/// and at most one after `%%EOF`. `line_start`: whether the keyword starts the file or follows
/// a CR or LF; `from_keyword`: the file's bytes from the keyword to its end, which are in the
/// window `find_startxref` searched.
fn startxref_intact(line_start: bool, from_keyword: &[u8]) -> bool {
    fn eol(b: &[u8]) -> Option<&[u8]> {
        b.strip_prefix(b"\r\n")
            .or_else(|| b.strip_prefix(b"\r"))
            .or_else(|| b.strip_prefix(b"\n"))
    }
    let rest = from_keyword.strip_prefix(b"startxref").and_then(eol);
    let Some(rest) = rest else {
        return false;
    };
    let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
    let rest = rest
        .get(digits..)
        .filter(|_| digits > 0)
        .and_then(eol)
        .and_then(|b| b.strip_prefix(b"%%EOF"));
    line_start && rest.is_some_and(|b| b.is_empty() || eol(b).is_some_and(<[u8]>::is_empty))
}

/// ISO 32000-2 §7.5.5: the last `startxref` keyword and the byte offset after it, and whether
/// the last lines are laid out as §7.5.5 says ([`startxref_intact`]).
fn find_startxref(
    data: Input<'_>,
    limits: &Limits,
    budget: &LexBudget,
    cause: &mut RebuildCause,
) -> Result<(usize, bool), SyntaxError> {
    *cause = RebuildCause::NoStartxref;
    const KEY: &[u8] = b"startxref";
    let from = data.len().saturating_sub(STARTXREF_WINDOW);
    let tail = data
        .read(from..data.len())?
        .unwrap_or(FileSlice::Borrowed(&[]));
    let found = tail.windows(KEY.len()).rposition(|w| w == KEY);
    let (Some(at), Some(from_keyword)) = (
        found.and_then(|i| i.checked_add(from)),
        found.and_then(|i| tail.get(i..)),
    ) else {
        return Err(malformed("startxref not found", data.len()));
    };
    let line_start = match at.checked_sub(1) {
        None => true,
        Some(i) => matches!(data.byte(i)?, Some(b'\r' | b'\n')),
    };
    let intact = startxref_intact(line_start, from_keyword);
    // ADR 0021 point 2: an offset that is not a number, or past the end, holds no section.
    *cause = RebuildCause::NoSectionAtOffset;
    let mut p = Parser::new(data, at.saturating_add(KEY.len()), limits, budget);
    let offset = match p.lexer.next_token()? {
        Some(Token::Integer(o)) => usize::try_from(o).ok(),
        _ => None,
    };
    match offset {
        Some(o) if o < data.len() => Ok((o, intact)),
        _ => Err(malformed("invalid startxref offset", at)),
    }
}

/// The file and what bounds reading it, shared by every section read.
#[derive(Clone, Copy)]
struct Source<'d, 'b> {
    data: Input<'d>,
    limits: &'b Limits,
    budget: &'b LexBudget,
}

/// Reads the cross-reference stream at a hybrid file's `/XRefStm` offset `at` (§7.5.8.4) and
/// appends its entries, after the table's; its dictionary is not read as a trailer here, and is
/// returned with the section, which the same trailer's `/Prev` to `at` reads (#1028). Returns
/// the section read, or `None`. A stream that can't be read (an offset that holds none, a
/// section it overlaps, a malformed stream, a filtered one until #1024) leaves `entries`,
/// `spans` and the lexer's noted tolerances as they were and is `None`: the table is read
/// alone ([`Tolerance::XRefStmIgnored`]). The records it counted stay in `total_entries`, so
/// `max_xref_entries` bounds every record read, a failed stream's included (R2.1 of PR #1026).
/// A limit, `NeedData` and `Cancelled` are returned as they are. A stream whose chunks aren't
/// held yet (`NeedData`, ADR 0045 point 2) is not a stream that can't be read, so it is never
/// `XRefStmIgnored`. A stream read at an offset before its object adds `OffsetBeforeToken` to
/// `seen` (#1027); one that can't be read adds nothing.
fn read_xref_stm(
    src: Source<'_, '_>,
    at: usize,
    spans: &mut BTreeMap<usize, usize>,
    entries: &mut Vec<Entry>,
    total_entries: &mut usize,
    seen: &mut Tolerances,
) -> Result<Option<Section>, SyntaxError> {
    if at >= src.data.len() || overlaps(spans, at, None) {
        return Ok(None);
    }
    let (kept, noted) = (entries.len(), src.budget.noted());
    // The one layout tolerance a stream section notes, kept only if it is read.
    let mut here = Tolerances::NONE;
    // An `/XRefStm` that can't be read starts no rebuild (`false` below), so its cause is unused.
    let mut cause = RebuildCause::NoSectionAtOffset;
    let read = parse_section(
        src,
        at,
        Want::Stream,
        entries,
        total_entries,
        &mut here,
        &mut cause,
    )
    .and_then(|section| {
        // Its span starts at its header, as a stream section's at `/Prev` (S1.2 of PR #1498).
        let key = section.start;
        let again = key != at && spans.contains_key(&key);
        if again || overlaps(spans, key, Some(section.end)) {
            return Err(malformed("cross-reference sections overlap", at));
        }
        Ok(section)
    });
    let section = match read {
        Ok(section) => section,
        // Only a stream that can't be read is ignored: a limit, missing bytes and a cancel are
        // returned as they are (ADR 0049 point 6; specs/core/cancel.md item 4).
        Err(
            e @ (SyntaxError::LimitExceeded(_) | SyntaxError::NeedData(_) | SyntaxError::Cancelled),
        ) => {
            return Err(e);
        }
        Err(SyntaxError::Malformed { .. } | SyntaxError::Unsupported(_)) => {
            entries.truncate(kept);
            src.budget.restore(noted);
            return Ok(None);
        }
    };
    mem::btree_insert(spans, section.start, section.end)?;
    *seen = seen.union(here);
    Ok(Some(section))
}

/// What a hybrid file's `/XRefStm` offset gave when tried.
enum Tried {
    /// No readable stream there (`XRefStmIgnored`).
    Ignored,
    /// A stream read there, with its section when the same trailer's `/Prev` names the offset,
    /// until that `/Prev` step takes it (#1028).
    Read(Option<Section>),
}

/// What [`parse_section`] accepts at its offset.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Want {
    /// A table or a stream: a `startxref` or `/Prev` offset.
    Section,
    /// A cross-reference stream only: a hybrid file's `/XRefStm` offset (§7.5.8.4).
    Stream,
}

/// A section [`parse_section`] read.
struct Section {
    /// The trailer dictionary, or the stream's dictionary (§7.5.8.2: it is the trailer).
    trailer: Dict,
    /// The offset just past the trailer or past `endstream`.
    end: usize,
    /// Whether it was a table (§7.5.4) rather than a stream (§7.5.8).
    table: bool,
    /// Where its first token starts: its offset, or past the white space and comments before
    /// `xref` (`OffsetBeforeToken`).
    start: usize,
}

/// ISO 32000-2 §7.5.4: `xref`, subsections `start count` + entries, then `trailer << … >>`; or
/// §7.5.8: a cross-reference stream (`N G obj << /Type /XRef … >> stream … endstream`), whose
/// dictionary is the trailer. Entries are appended to `entries` in file order (deduplicated by
/// the caller); the layout tolerances a table meets go in `seen`. `cause` is the
/// [`RebuildCause`] a `Malformed` error is (specs/core/rebuild.md item 1): `NoSectionAtOffset`
/// until the offset holds the `xref` keyword or a cross-reference stream's dictionary, then
/// `BadSection`.
fn parse_section(
    src: Source<'_, '_>,
    offset: usize,
    want: Want,
    entries: &mut Vec<Entry>,
    total_entries: &mut usize,
    seen: &mut Tolerances,
    cause: &mut RebuildCause,
) -> Result<Section, SyntaxError> {
    let Source {
        data,
        limits,
        budget,
    } = src;
    *cause = RebuildCause::NoSectionAtOffset;
    let mut start = offset;
    let mut p = Parser::new(data, offset, limits, budget);
    // Table 1 white space at the offset is stepped over first, each byte charged as
    // `next_token` would charge it, so that a stream section can tell it from a comment
    // (#1027): where its token starts, and whether a comment comes first. The byte looked at
    // there is the one `next_token` lexes next.
    p.lexer.skip_whitespace()?;
    let token_at = p.lexer.pos();
    let first = data.byte(token_at)?;
    let comment = first == Some(b'%');
    let signed = matches!(first, Some(b'+' | b'-'));
    // Bytes that don't lex at a section offset are not a section either (#78): only a limit
    // error is returned as it is.
    let first = match p.lexer.next_token() {
        Err(ParseError::Malformed { .. }) => None,
        other => other?,
    };
    match first {
        Some(Token::Keyword(k)) if k.is(b"xref") && want == Want::Section => {
            *cause = RebuildCause::BadSection;
            // The keyword is the 4 bytes before the lexer's position.
            start = p.lexer.pos().saturating_sub(4);
            if starts_before_token(data, offset)? {
                *seen = seen.with(Tolerance::OffsetBeforeToken);
            }
        }
        not_xref => {
            let (header, dict) = match not_xref {
                Some(Token::Integer(n)) => (n, xref_stream::stream_dict(&mut p)?),
                _ => (0, None),
            };
            // Since #556 `next_token` checks the lexing budget before it returns a token or a
            // malformed error, so every byte read here was checked; this check before any answer
            // stays as a guard (S2.1, S3.1), so a spent budget is always a limit error. No test
            // observes it: no input reaches it with the budget spent (audit 0008 AC.3, #776). A
            // limit error that the look-ahead already returned (nesting depth, string bytes)
            // comes back unchanged (S5.1).
            p.lexer.check_budget()?;
            let Some(dict) = dict else {
                return Err(match want {
                    Want::Section => malformed("expected 'xref'", offset),
                    Want::Stream => malformed("expected a cross-reference stream", offset),
                });
            };
            *cause = RebuildCause::BadSection;
            // An offset before the `N G obj` header (P14, #1027;
            // tests/engines/xref_stream_offsets.tsv): qpdf, mutool and pdfinfo step over Table 1
            // white space there at all three offset kinds (`OffsetBeforeToken`), but mutool
            // repairs the file where a comment comes first, which qpdf steps over: an offset at
            // a comment holds no stream section (`NoSectionAtOffset`, so a `/Prev 0` at a file
            // header before a stream is read as no `/Prev`, `PrevZero`, S1.4 of PR #1498; at
            // `/XRefStm`, `XRefStmIgnored`).
            if comment {
                *cause = RebuildCause::NoSectionAtOffset;
                return Err(malformed(
                    "comment before a cross-reference stream's object",
                    offset,
                ));
            }
            if token_at > offset {
                *seen = seen.with(Tolerance::OffsetBeforeToken);
                start = token_at;
            }
            let kept = entries.len();
            let end = xref_stream::read_body_and_entries(
                &mut p,
                offset,
                want == Want::Stream,
                &dict,
                limits,
                entries,
                total_entries,
            )?;
            // Every row the engines read past white space is a stream whose own records list
            // its header's number in use; where the number is another (`  15 0 obj` over a
            // stream of objects 0 to 5) they split or both repair (R1.1 of PR #1498), so past
            // white space that number must be listed; and its header has no sign, which they
            // split on too (` +5 0 obj`, S1.5). At the offset itself the number is read as
            // before, unchecked (#1499).
            let listed = || {
                entries.get(kept..).is_some_and(|new| {
                    new.iter()
                        .any(|e| i64::from(e.num) == header && e.kind == Kind::InUse)
                })
            };
            if token_at > offset && (signed || !listed()) {
                return Err(malformed(
                    "cross-reference stream past white space without its own unsigned number",
                    offset,
                ));
            }
            return Ok(Section {
                trailer: dict,
                end,
                table: false,
                start,
            });
        }
    }
    loop {
        let at = p.lexer.pos();
        let start = match p.lexer.next_token()? {
            Some(Token::Keyword(k)) if k.is(b"trailer") => break,
            Some(Token::Integer(s)) => {
                u32::try_from(s).map_err(|_| malformed("invalid subsection start", at))?
            }
            _ => return Err(malformed("expected xref subsection or 'trailer'", at)),
        };
        let count = match p.lexer.next_token()? {
            Some(Token::Integer(c)) => {
                usize::try_from(c).map_err(|_| malformed("invalid subsection count", at))?
            }
            _ => return Err(malformed("expected xref subsection count", at)),
        };
        // ADR 0021 point 3: the count is a claim, not a size. Each entry counts against
        // `max_xref_entries` once it is read (below), so a count alone never hits the limit; a
        // count larger than the entries that follow fails at the first missing one, `Malformed`
        // (`BadSection`, row 11), and a table that really holds more entries than the limit is
        // `LimitExceeded` at the first entry past it. Nothing is reserved from the count.
        let mut num = start;
        // The end of the previous entry's keyword, for the record layout check.
        let mut previous: Option<usize> = None;
        for i in 0..count {
            let at = p.lexer.pos();
            let entry = (
                p.lexer.next_token()?,
                p.lexer.next_token()?,
                p.lexer.next_token()?,
            );
            let parsed = match entry {
                (Some(Token::Integer(o)), Some(Token::Integer(g)), Some(Token::Keyword(k))) => {
                    match (u32::try_from(o), u16::try_from(g), k.bytes()) {
                        // An offset at or past the end of the file stays in use: a resolve of it
                        // finds no object, which starts the rebuild during the open and is
                        // `Malformed` after it (ADR 0021 points 2, 5 and 7; #999).
                        (Ok(offset), Ok(generation), Some(b"n")) => {
                            Some(Entry::in_use(num, offset, generation))
                        }
                        // An offset past `u32` is past the end of any accepted file: kept as
                        // `u32::MAX`, which is past it too.
                        (Err(_), Ok(generation), Some(b"n")) if o > 0 => {
                            Some(Entry::in_use(num, u32::MAX, generation))
                        }
                        (_, Ok(_), Some(b"f")) => Some(Entry::free(num)),
                        _ => None,
                    }
                }
                _ => None,
            };
            let Some(parsed) = parsed else {
                return Err(malformed("invalid xref entry", at));
            };
            let end = p.lexer.pos();
            if !entry_is_record(data, end, previous)? {
                *seen = seen.with(Tolerance::XrefEntryLayout);
            }
            previous = Some(end);
            *total_entries = total_entries
                .checked_add(1)
                .filter(|t| *t <= limits.max_xref_entries)
                .ok_or(SyntaxError::LimitExceeded("cross-reference entries"))?;
            mem::push(entries, parsed)?;
            if i.saturating_add(1) < count {
                num = num
                    .checked_add(1)
                    .ok_or_else(|| malformed("object number out of range", at))?;
            }
        }
    }
    let at = p.lexer.pos();
    match p.parse_object()? {
        Object::Dict(trailer) => Ok(Section {
            trailer,
            end: p.lexer.pos(),
            table: true,
            start,
        }),
        _ => Err(malformed("trailer is not a dictionary", at)),
    }
}

/// ISO 32000-2 §7.5.4: whether the entry whose keyword ends at `end` is a 20-byte record:
/// a 10-digit offset, a space, a 5-digit generation, a space, the keyword and a 2-byte
/// end-of-line (`SP CR`, `SP LF` or `CR LF`), right after the previous entry's record (whose
/// keyword ended at `previous`) or, for a subsection's first entry, after an end-of-line marker.
/// It reads the 18 bytes before `end` (the entry's tokens, when it is a record), the 2 after it
/// and, for a first entry, the byte before those 18: constant work per entry, not charged to
/// the lexing budget.
fn entry_is_record(
    data: Input<'_>,
    end: usize,
    previous: Option<usize>,
) -> Result<bool, SyntaxError> {
    let Some(start) = end.checked_sub(18) else {
        return Ok(false);
    };
    // One read of every byte looked at: from the byte before the record (a first entry) to
    // the 2 after the keyword, cut at the end of the file.
    let low = if previous.is_none() {
        start.saturating_sub(1)
    } else {
        start
    };
    let high = end.saturating_add(2).min(data.len());
    let Some(read) = data.read(low..high)? else {
        return Ok(false);
    };
    let get = |range: std::ops::Range<usize>| {
        read.get(range.start.checked_sub(low)?..range.end.checked_sub(low)?)
    };
    let fields = get(start..end).is_some_and(|r| {
        r.iter().enumerate().all(|(i, b)| match i {
            10 | 16 => *b == b' ',
            17 => true,
            _ => b.is_ascii_digit(),
        })
    });
    let eol = matches!(
        get(end..end.saturating_add(2)),
        Some(b" \r" | b" \n" | b"\r\n")
    );
    let placed = match previous {
        Some(p) => p.checked_add(2) == Some(start),
        None => start
            .checked_sub(1)
            .and_then(|i| get(i..start))
            .is_some_and(|b| matches!(b, b"\r" | b"\n")),
    };
    Ok(fields && eol && placed)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// #971: `startxref_intact` over each part of its layout (§7.5.5): the keyword, an end of
    /// line, at least one digit (a line with none is not intact), an end of line, `%%EOF`, then
    /// nothing or one end of line; and the keyword at a line start.
    #[test]
    fn the_startxref_layout_needs_every_part() {
        let cases: [(&[u8], bool); 13] = [
            (b"startxref\n\n%%EOF\n", false),
            (b"startxref\n12%%EOF\n", false),
            (b"startxref\n0\n%%EOF", true),
            (b"startxref\r\n123\r\n%%EOF\r\n", true),
            (b"startxref\r12\r%%EOF\r", true),
            (b"startxref\n12\n%%EOF\n", true),
            (b"startxref 12\n%%EOF\n", false),
            (b"startxref\n12 \n%%EOF\n", false),
            (b"startxref\n12\n%%EOF\nx", false),
            (b"startxref\n12\n%%EOF\n\n", false),
            (b"startxref\n12\n%%EOFx", false),
            (b"startxref\n12\n%%EO", false),
            (b"startxre\n12\n%%EOF", false),
        ];
        for (tail, intact) in cases {
            let shown = String::from_utf8_lossy(tail);
            assert_eq!(startxref_intact(true, tail), intact, "{shown}");
            assert!(
                !startxref_intact(false, tail),
                "not at a line start: {shown}"
            );
        }
    }

    #[test]
    fn startxref_must_point_inside_the_file() {
        let l = Limits::default();
        let b = LexBudget::new(0, &l);
        // Each answer with the rebuild cause it leaves set (specs/core/rebuild.md item 1).
        let find = |data: &[u8]| {
            let mut cause = RebuildCause::UsedEntry;
            (find_startxref(data.into(), &l, &b, &mut cause), cause)
        };
        let past = find(b"startxref\n999\n%%EOF");
        assert!(past.0.is_err());
        assert_eq!(past.1, RebuildCause::NoSectionAtOffset);
        let negative = find(b"startxref\n-1\n%%EOF");
        assert!(negative.0.is_err());
        assert_eq!(negative.1, RebuildCause::NoSectionAtOffset);
        let none = find(b"nothing here");
        assert!(none.0.is_err());
        assert_eq!(none.1, RebuildCause::NoStartxref);
        assert_eq!(find(b"xref startxref 0 %%EOF").0, Ok((0, false)));
        assert_eq!(find(b"xref\nstartxref\n0\n%%EOF").0, Ok((0, true)));
    }

    /// ADR 0021 point 3 and row 11 (#1141): a subsection count is a claim, not a size. A count
    /// past `max_xref_entries` with no entries behind it is damage: the first missing entry is
    /// `Malformed` (the `trailer` keyword read as an entry, where the count ends), a
    /// `BadSection` that starts the rebuild, which finds no object in this file and so answers
    /// the chain read's error. Nothing is reserved from the count. Before #1141 both counts were
    /// `LimitExceeded` at the count; `2097153` is one past the default limit.
    #[test]
    fn huge_subsection_count_is_damage_not_a_limit() {
        let l = Limits::default();
        for count in ["99999999999", "2097153"] {
            let data = format!("xref\n0 {count}\ntrailer\n<<>>\nstartxref\n0\n%%EOF");
            let bad = malformed("invalid xref entry", count.len().saturating_add(7));
            assert_eq!(
                XrefDocument::parse(data.as_bytes(), &l).map(|_| ()),
                Err(bad.clone()),
                "{count}"
            );
            assert_eq!(
                chain_only(data.as_bytes(), &l, false),
                (Err(bad), RebuildCause::BadSection),
                "{count}"
            );
        }
    }

    /// #1027 (R1.3 of PR #1498): the white space stepped over before a stream section's header
    /// is charged to the lexing budget, one unit per byte. With a budget of exactly `n` units
    /// (`lex_budget_factor` 1, no slack), the least that reads the section at its header, `n +
    /// k` reads it after `k` spaces and `n + k - 1` is the budget's limit error.
    #[test]
    fn white_space_before_a_stream_section_is_charged() {
        let l = Limits {
            lex_budget_factor: 1,
            lex_budget_slack: 0,
            ..Limits::default()
        };
        let read = |want: Want, spaces: usize, units: usize| {
            let lead = " ".repeat(spaces);
            let at = u8::try_from(spaces).unwrap_or(u8::MAX);
            let mut data = format!("{lead}1 0 obj\n<< /Type /XRef /Size 2 /W [1 1 0] /Length 4 >>")
                .into_bytes();
            data.extend(b"\nstream\n\x00\x00\x01");
            data.push(at);
            data.extend(b"\nendstream\nendobj\n");
            let budget = LexBudget::new(units, &l);
            let src = Source {
                data: data.as_slice().into(),
                limits: &l,
                budget: &budget,
            };
            let (mut entries, mut total) = (Vec::new(), 0);
            let (mut seen, mut cause) = (Tolerances::NONE, RebuildCause::NoStartxref);
            parse_section(
                src,
                0,
                want,
                &mut entries,
                &mut total,
                &mut seen,
                &mut cause,
            )
            .map(|_| seen)
        };
        // As a `startxref` or `/Prev` section and as a hybrid file's `/XRefStm` stream
        // (`Want::Stream`; S1.6 of PR #1498). This checks `parse_section` only: that
        // `read_xref_stm` passes the limit error on rather than ignoring the stream is pinned
        // through the open by `white_space_at_xrefstm_is_charged_through_the_open` (R2.2, S3.4).
        for (i, want) in [Want::Section, Want::Stream].into_iter().enumerate() {
            let least = (0..1000)
                .find(|u| read(want, 0, *u).is_ok())
                .unwrap_or(1000);
            assert!(least < 1000);
            assert_eq!(read(want, 0, least), Ok(Tolerances::NONE));
            let early = Tolerances::NONE.with(Tolerance::OffsetBeforeToken);
            for k in [1, 7] {
                assert_eq!(read(want, k, least + k), Ok(early), "{i} {k}");
                let spent = read(want, k, least + k - 1);
                assert!(
                    matches!(spent, Err(SyntaxError::LimitExceeded(_))),
                    "{i} {k}: {spent:?}"
                );
            }
        }
    }

    /// The default entry limit (2^21 since #146) at its exact boundary, counted as entries are
    /// read (ADR 0021 point 3, #1141): `parse_section` with the document's count seeded below
    /// 2^21, the way the sections read before it leave it. The entry that reaches the limit is
    /// read and kept; the next is refused, after it is read and before it is kept, in the same
    /// subsection or the next. A count alone never hits the limit: at a full counter a
    /// subsection claiming 99 999 999 entries with none behind it is `Malformed` at the first
    /// missing one, and an empty subsection reads.
    #[test]
    fn default_entry_limit_is_exact() {
        let l = Limits::default();
        assert_eq!(l.max_xref_entries, 2_097_152);
        let max = l.max_xref_entries;
        let read = |seed: usize, table: &str| {
            let data = format!("xref\n{table}trailer\n<< >>\n");
            let budget = LexBudget::new(data.len(), &l);
            let src = Source {
                data: data.as_bytes().into(),
                limits: &l,
                budget: &budget,
            };
            let (mut entries, mut total) = (Vec::new(), seed);
            let (mut seen, mut cause) = (Tolerances::NONE, RebuildCause::NoStartxref);
            let got = parse_section(
                src,
                0,
                Want::Section,
                &mut entries,
                &mut total,
                &mut seen,
                &mut cause,
            )
            .map(|_| ());
            (got, entries.len(), total)
        };
        let limit = Err(SyntaxError::LimitExceeded("cross-reference entries"));
        let one = "0 1\n0000000000 65535 f\r\n";
        let two = "0 2\n0000000000 65535 f\r\n0000000009 00000 n\r\n";
        let split = "0 1\n0000000000 65535 f\r\n5 1\n0000000009 00000 n\r\n";
        assert_eq!(read(max.saturating_sub(1), one), (Ok(()), 1, max));
        assert_eq!(read(max.saturating_sub(2), two), (Ok(()), 2, max));
        assert_eq!(read(max.saturating_sub(1), two), (limit.clone(), 1, max));
        assert_eq!(read(max.saturating_sub(1), split), (limit, 1, max));
        assert_eq!(
            read(max, "0 99999999\n"),
            (Err(malformed("invalid xref entry", 15)), 0, max)
        );
        assert_eq!(read(max, "0 0\n"), (Ok(()), 0, max));
    }

    /// A trailer with 10 000 duplicate `/Root` and `/Size` keys keeps 2 entries, in an exact
    /// buffer: each key's last entry (P22, #976; before it, the first usable one, `1 0 R` and
    /// `2`). A last entry that is not usable (a `/Root` that is not a reference, a `/Size` that
    /// is not an integer) is no entry, though earlier entries are usable. Both report the repeat
    /// (#1120).
    #[test]
    fn trailer_with_duplicate_keys_is_trimmed_to_two_entries() {
        let build = |last: &[u8]| {
            let mut body = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\n".to_vec();
            let xref_at = body.len();
            body.extend(
                b"xref\n0 2\n0000000000 65535 f\r\n0000000009 00000 n\r\ntrailer\n<< /Root 7 /Size (x)",
            );
            for _ in 0..10_000 {
                body.extend(b" /Root 1 0 R /Size 2 /Root 5 0 R /Size 9 /Junk 1");
            }
            body.extend(last);
            body.extend(format!(" >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
            body
        };
        let body = build(b"");
        let doc = XrefDocument::parse(&body, &Limits::default()).expect("parses");
        let t = &doc.trailer().0;
        assert_eq!(
            t,
            &vec![
                (b"Root".to_vec(), Object::Ref(obj(5))),
                (b"Size".to_vec(), Object::Integer(9)),
            ]
        );
        assert_eq!(t.capacity(), 2);
        assert!(t.iter().all(|(k, _)| k.capacity() == 4));
        assert_eq!(
            doc.recovery().tolerances(),
            Tolerances::of(&[Tolerance::RepeatedKey])
        );
        let body = build(b" /Root 7 /Size (x)");
        let doc = XrefDocument::parse(&body, &Limits::default()).expect("parses");
        assert_eq!(doc.trailer().0, Vec::new());
        assert_eq!(
            doc.recovery().tolerances(),
            Tolerances::of(&[Tolerance::SizeMissing, Tolerance::RepeatedKey])
        );
    }

    /// The default `max_objects_per_parse` (2^20, lowered by #109) at its exact boundary: an
    /// array and 2^20 - 1 integers (2^20 objects) parses, one integer more is refused.
    #[test]
    fn default_objects_per_parse_limit_is_exact() {
        let l = Limits::default();
        assert_eq!(l.max_objects_per_parse, 1 << 20);
        let array = |n: usize| [b"[".to_vec(), b"1 ".repeat(n), b"]".to_vec()].concat();
        let data = file(&[array((1 << 20) - 1), array(1 << 20)]);
        let doc = XrefDocument::parse(&data, &l).expect("parses");
        let at = doc.resolve(obj(1)).expect("2^20 objects parse");
        assert_eq!(at.as_array().map(<[Object]>::len), Some((1 << 20) - 1));
        drop(at);
        assert_eq!(
            doc.resolve(obj(2)).map(|_| ()),
            Err(SyntaxError::LimitExceeded("objects in one parse"))
        );
    }

    /// The lowered `max_objects_per_parse` still reaches `max_pages`: a `/Pages` dictionary
    /// whose `/Kids` holds 1 000 000 references parses under the default limits (each `n g R`
    /// counts as one object).
    #[test]
    fn flat_page_tree_at_max_pages_fits_one_parse() {
        let l = Limits::default();
        assert_eq!(l.max_pages, 1_000_000);
        let body = [
            b"<< /Type /Pages /Kids [".to_vec(),
            b"2 0 R ".repeat(l.max_pages),
            b"] /Count 1000000 >>".to_vec(),
        ]
        .concat();
        let data = file(&[body]);
        let doc = XrefDocument::parse(&data, &l).expect("parses");
        let pages = doc
            .resolve(obj(1))
            .expect("a flat page tree at max_pages parses");
        let kids = pages
            .as_dict()
            .and_then(|d| d.get(b"Kids"))
            .and_then(Object::as_array)
            .map(<[Object]>::len);
        assert_eq!(kids, Some(1_000_000));
    }

    /// The lowered default `max_string_bytes_per_parse` (32 MiB, #146) at its exact boundary:
    /// an object whose two strings decode to exactly 32 MiB parses, one byte more is refused.
    /// Two strings, so a check that looks at one token instead of the parse's total fails.
    #[test]
    fn default_string_bytes_limit_is_exact() {
        let l = Limits::default();
        assert_eq!(l.max_string_bytes_per_parse, 32 << 20);
        let half = 16 << 20;
        let pair = |second: usize| {
            [
                b"[(".to_vec(),
                b"a".repeat(half),
                b") <".to_vec(),
                b"62".repeat(second),
                b">]".to_vec(),
            ]
            .concat()
        };
        let data = file(&[pair(half), pair(half + 1)]);
        let doc = XrefDocument::parse(&data, &l).expect("parses");
        let at = doc.resolve(obj(1)).expect("32 MiB of string bytes parse");
        let lens: Option<Vec<usize>> = at.as_array().map(|a| {
            a.iter()
                .filter_map(|o| match o {
                    Object::String(s) => Some(s.len()),
                    _ => None,
                })
                .collect()
        });
        assert_eq!(lens, Some(vec![half, half]));
        drop(at);
        assert_eq!(
            doc.resolve(obj(2)).map(|_| ()),
            Err(SyntaxError::LimitExceeded("string bytes in one object"))
        );
    }

    #[test]
    fn xref_entries_stay_compact() {
        // Memory bound: the budget (crate::budget) multiplies this size; it is pinned there too.
        assert_eq!(std::mem::size_of::<Entry>(), 12);
    }

    /// `Arc` (not `Rc`) in the cache keeps the document `Send` (specs/core/resolve-cache.md).
    #[test]
    fn xref_document_is_send() {
        fn send<T: Send>() {}
        send::<XrefDocument>();
    }

    /// A classic file whose objects are numbered from 1 in order; the trailer's /Root is 1 0 R.
    fn file(objects: &[Vec<u8>]) -> Vec<u8> {
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for (num, body) in (1..).zip(objects) {
            offsets.push(out.len());
            out.extend(format!("{num} 0 obj\n").as_bytes());
            out.extend(body);
            out.extend(b"\nendobj\n");
        }
        with_xref(out, &offsets)
    }

    /// Appends an xref table (objects 1.. at `offsets`) and a trailer to `out`.
    pub(super) fn with_xref(mut out: Vec<u8>, offsets: &[usize]) -> Vec<u8> {
        let xref_at = out.len();
        let size = offsets.len().saturating_add(1);
        out.extend(format!("xref\n0 {size}\n0000000000 65535 f\r\n").as_bytes());
        for o in offsets {
            out.extend(format!("{o:010} 00000 n\r\n").as_bytes());
        }
        out.extend(
            format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n")
                .as_bytes(),
        );
        out
    }

    fn obj(num: u32) -> ObjRef {
        ObjRef { num, generation: 0 }
    }

    fn with_retained(max: u64) -> Limits {
        Limits {
            max_retained_bytes_per_document: max,
            ..Limits::default()
        }
    }

    /// Issue #107: one 2 MiB dictionary that every page would share. Eleven resolves
    /// cost 22 MiB of lexing without a cache, over the default budget of 4 × file + 1 MiB (about
    /// 9 MiB); with the cache the object is parsed once.
    #[test]
    fn shared_object_resolved_many_times_fits_the_default_budget() {
        let mut big = b"<< /Type /ExtGState /Junk (".to_vec();
        big.extend(vec![b'x'; 2 * 1024 * 1024]);
        big.extend(b") >>");
        let data = file(&[big]);
        let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
        let first = doc.resolve(obj(1)).expect("first resolve");
        let used = doc.state.budget().used();
        for _ in 0..10 {
            let again = doc.resolve(obj(1)).expect("cached resolve");
            assert!(Arc::ptr_eq(&first, &again));
        }
        assert_eq!(
            doc.state.budget().used(),
            used,
            "a cached resolve lexes nothing"
        );
        assert_eq!(
            doc.retained_bytes(),
            retained_cost(&first) + doc.entry_extra(obj(1))
        );

        // Control: with no room to cache, the same resolves re-parse the object and run out
        // of lexing budget, so the test above really exercises the re-parse path.
        let doc = XrefDocument::parse(&data, &with_retained(0)).expect("parses");
        let results: Vec<_> = (0..10).map(|_| doc.resolve(obj(1)).map(|_| ())).collect();
        // The budget (about 9 MiB) covers four 2 MiB parses; the fifth runs out.
        assert!(results[..4].iter().all(Result::is_ok), "{results:?}");
        assert_eq!(
            results[4],
            Err(SyntaxError::LimitExceeded("bytes lexed per job"))
        );
        assert_eq!(doc.retained_bytes(), 0);
    }

    /// The retained-bytes budget at the limit caches the object; one byte less does not, and the
    /// object is then re-parsed (and charged) on every resolve.
    #[test]
    fn retained_budget_boundary_for_one_object() {
        let data = file(&[b"<< /Type /Catalog /Pages 2 0 R /Name (abc) >>".to_vec()]);
        let cost = {
            let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
            let value = doc.resolve(obj(1)).expect("resolves");
            retained_cost(&value) + doc.entry_extra(obj(1))
        };
        let at = XrefDocument::parse(&data, &with_retained(cost)).expect("parses");
        let a = at.resolve(obj(1)).expect("resolves");
        let used = at.state.budget().used();
        let b = at.resolve(obj(1)).expect("resolves");
        assert!(Arc::ptr_eq(&a, &b));
        assert_eq!(at.state.budget().used(), used);
        assert_eq!(at.retained_bytes(), cost);

        let past = XrefDocument::parse(&data, &with_retained(cost - 1)).expect("parses");
        let a = past.resolve(obj(1)).expect("resolves");
        let used = past.state.budget().used();
        let b = past.resolve(obj(1)).expect("resolves");
        assert!(!Arc::ptr_eq(&a, &b));
        assert_eq!(a, b);
        assert!(
            past.state.budget().used() > used,
            "an uncached resolve re-parses"
        );
        assert_eq!(past.retained_bytes(), 0);
    }

    /// The same boundary at the default cap (128 MiB, #543): with the counter seeded so that the
    /// object brings the total to exactly `max_retained_bytes_per_document`, it is cached; seeded
    /// one byte higher, it is not.
    #[test]
    fn retained_budget_boundary_at_the_default_cap() {
        let limits = Limits::default();
        let cap = limits.max_retained_bytes_per_document;
        assert_eq!(cap, 128 << 20);
        let data = file(&[b"<< /Type /Catalog /Pages 2 0 R /Name (abc) >>".to_vec()]);
        let cost = {
            let doc = XrefDocument::parse(&data, &limits).expect("parses");
            retained_cost(&doc.resolve(obj(1)).expect("resolves")) + doc.entry_extra(obj(1))
        };
        let at = XrefDocument::parse(&data, &limits).expect("parses");
        at.state.keep(cap - cost, cap);
        let a = at.resolve(obj(1)).expect("resolves");
        assert!(Arc::ptr_eq(&a, &at.resolve(obj(1)).expect("resolves")));
        assert_eq!(at.retained_bytes(), cap);

        let past = XrefDocument::parse(&data, &limits).expect("parses");
        past.state.keep(cap - cost + 1, cap);
        let a = past.resolve(obj(1)).expect("resolves");
        assert!(!Arc::ptr_eq(&a, &past.resolve(obj(1)).expect("resolves")));
        assert_eq!(past.retained_bytes(), cap - cost + 1);
    }

    /// The budget is per document: costs add up across objects, and an object that doesn't fit
    /// leaves the cache unchanged (no eviction) while later, smaller objects may still fit.
    #[test]
    fn retained_budget_adds_up_across_objects() {
        let data = file(&[
            b"<< /A (first) >>".to_vec(),
            b"<< /B [1 2 3 4 5 6 7 8 9 10] /C (second, longer) >>".to_vec(),
            b"null".to_vec(),
        ]);
        let costs: Vec<u64> = {
            let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
            (1..=3)
                .map(|n| {
                    retained_cost(&doc.resolve(obj(n)).expect("resolves")) + doc.entry_extra(obj(n))
                })
                .collect()
        };
        let both = costs[0] + costs[1];
        let doc = XrefDocument::parse(&data, &with_retained(both)).expect("parses");
        doc.resolve(obj(1)).expect("resolves");
        doc.resolve(obj(2)).expect("resolves");
        assert_eq!(doc.retained_bytes(), both);
        assert_eq!(doc.state.cache_len(), 2);

        let doc = XrefDocument::parse(&data, &with_retained(both - 1)).expect("parses");
        doc.resolve(obj(1)).expect("resolves");
        doc.resolve(obj(2)).expect("resolves");
        assert_eq!(doc.retained_bytes(), costs[0]);
        assert_eq!(doc.state.cache_len(), 1);
        // Object 3 (`null`) is smaller than object 2, so it still fits after 2 was refused.
        let three = costs[0] + costs[2];
        assert!(three < both - 1);
        doc.resolve(obj(3)).expect("resolves");
        assert_eq!(doc.retained_bytes(), three);
        assert_eq!(doc.state.cache_len(), 2);
    }

    /// Free, missing and generation-mismatched references are null and not cached; a cached
    /// object is found only under its own generation.
    #[test]
    fn null_references_and_errors_are_not_cached() {
        let data = file(&[b"<< /A 1 >>".to_vec(), b"<< /B 2 >>".to_vec()]);
        let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
        let one = doc.resolve(obj(1)).expect("resolves");
        let cached = doc.retained_bytes();
        assert!(cached > 0);
        for r in [
            obj(0),
            obj(99),
            ObjRef {
                num: 1,
                generation: 1,
            },
        ] {
            assert_eq!(doc.resolve(r).as_deref(), Ok(&Object::Null), "{r:?}");
        }
        assert_eq!(doc.retained_bytes(), cached);
        assert_eq!(doc.state.cache_len(), 1);
        assert!(Arc::ptr_eq(&one, &doc.resolve(obj(1)).expect("cached")));

        // An object whose header doesn't match its xref entry fails every time; nothing is
        // cached for it.
        let mut bad = data.clone();
        let at = bad
            .windows(7)
            .position(|w| w == b"2 0 obj")
            .expect("object 2");
        bad[at] = b'3';
        let doc = XrefDocument::parse(&bad, &Limits::default()).expect("parses");
        for _ in 0..2 {
            assert!(matches!(
                doc.resolve(obj(2)),
                Err(SyntaxError::Malformed {
                    what: "object header does not match xref",
                    ..
                })
            ));
        }
        assert_eq!(doc.retained_bytes(), 0);
    }

    /// An object rejected by the outer read's overlap check (it covers an object read earlier
    /// in the job) stays cached and is not admitted (ADR 0046 point 6): resolving it again
    /// replays its record and fails the same way, never returning it unchecked.
    #[test]
    fn object_rejected_for_overlap_stays_cached_unadmitted() {
        let mut out = b"%PDF-1.7\n".to_vec();
        let one = out.len();
        out.extend(b"1 0 obj\n(");
        let two = out.len();
        out.extend(b"2 0 obj\n<< /A 1 >>\nendobj\n");
        out.extend(b")\nendobj\n");
        let data = with_xref(out, &[one, two]);
        let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
        assert_eq!(
            doc.resolve(obj(2)).as_deref(),
            Ok(&Object::Dict(Dict(vec![(
                b"A".to_vec(),
                Object::Integer(1)
            )])))
        );
        let cached = doc.retained_bytes();
        let mut lexed = Vec::new();
        for _ in 0..2 {
            let before = doc.read_state().0;
            assert_eq!(
                doc.resolve(obj(1)).map(|_| ()),
                Err(SyntaxError::Malformed {
                    what: "indirect objects overlap",
                    offset: one,
                })
            );
            lexed.push(doc.read_state().0 - before);
        }
        // Its production ended before the outer read's overlap check (ADR 0046 point 6), so
        // it is cached, and the failed read took its admission back: the second read replays
        // its record, charging what the first parse did, and fails the same way.
        assert!(doc.retained_bytes() > cached);
        assert_eq!(doc.state.cache_len(), 2);
        assert!(doc.state.is_cached(obj(1)) && !doc.state.is_admitted(obj(1)));
        assert!(lexed[0] > 0);
        assert_eq!(lexed[0], lexed[1]);
    }

    /// glibc chunk sizes: 8-byte header, 16-byte rounding, 32-byte minimum; no allocation is
    /// free. Literals, so a cheaper model shows up as a test change.
    #[test]
    fn alloc_bytes_follow_glibc_chunks() {
        let cases = [
            (0, 0),
            (1, 32),
            (24, 32),
            (25, 48),
            (40, 48),
            (41, 64),
            (100, 112),
        ];
        for (n, chunk) in cases {
            assert_eq!(alloc_bytes(n), chunk, "{n} bytes");
        }
        assert_eq!(alloc_bytes(u64::MAX), 0xFFFF_FFFF_FFFF_FFF0);
    }

    /// The cost is the entry overhead, the `Arc` chunk, and every heap allocation by capacity,
    /// as allocator chunks. All literals (64-bit: `Object` is 32 bytes, a dictionary slot 56).
    #[cfg(target_pointer_width = "64")]
    #[test]
    fn retained_cost_counts_every_allocation() {
        // 64 for the map entry + the 48-byte `Arc` allocation as a 64-byte chunk.
        let base = 128;
        assert_eq!(retained_cost(&Object::Integer(7)), base);
        assert_eq!(retained_cost(&Object::Null), base);
        let mut s = Vec::with_capacity(100);
        s.extend(b"abc");
        assert_eq!(retained_cost(&Object::String(s)), base + 112);
        // A 4-byte name is a minimum (32-byte) chunk.
        assert_eq!(retained_cost(&Object::Name(b"Type".to_vec())), base + 32);
        let mut items = Vec::with_capacity(3);
        items.push(Object::Integer(1));
        items.push(Object::Name(b"xy".to_vec()));
        // 3 slots (96 bytes, a 112-byte chunk) + the name (32).
        assert_eq!(retained_cost(&Object::Array(items)), base + 112 + 32);
        let dict = Object::Dict(Dict(vec![
            (
                b"K".to_vec(),
                Object::Array(vec![Object::String(b"zz".to_vec())]),
            ),
            (b"LL".to_vec(), Object::Ref(obj(1))),
        ]));
        // 2 slots (112 bytes, a 128-byte chunk), key K (32), a 1-slot array (32 bytes, a
        // 48-byte chunk), its string (32), key LL (32).
        assert_eq!(retained_cost(&dict), base + 128 + 32 + 48 + 32 + 32);
        // A stream: its box (a 24-byte dictionary and a 16-byte range, a 48-byte chunk) and the
        // same dictionary's buffers. The data is a range of the file, not owned.
        let Some(d) = dict.as_dict().cloned() else {
            panic!("a dictionary")
        };
        assert_eq!(size_of::<Stream>(), 40);
        let stream = Object::Stream(Box::new(Stream {
            dict: d,
            data: 0..1_000_000,
        }));
        assert_eq!(retained_cost(&stream), base + 48 + 128 + 32 + 48 + 32 + 32);

        // Spare capacity counts everywhere: the dictionary buffer, keys and names (the parser
        // grows them by pushing, so real ones usually have some).
        let mut key = Vec::with_capacity(40);
        key.push(b'K');
        let mut name = Vec::with_capacity(20);
        name.extend(b"Nm");
        let mut entries = Vec::with_capacity(5);
        entries.push((key, Object::Name(name)));
        // 5 slots (280 bytes, a 288-byte chunk), key (capacity 40, a 48-byte chunk; its length
        // 1 would be a 32-byte one), name (32).
        assert_eq!(
            retained_cost(&Object::Dict(Dict(entries))),
            base + 288 + 48 + 32
        );
        // Capacity 40 (a 48-byte chunk): capacities 1 to 24 all cost a 32-byte chunk, so a
        // smaller one could not tell capacity from length.
        let mut name = Vec::with_capacity(40);
        name.push(b'N');
        assert_eq!(retained_cost(&Object::Name(name)), base + 48);
    }

    /// specs/core/recovery.md: a resolve that fails takes back the tolerances it noted (a name
    /// escape, an offset before its header), so `recovery()` reports only reads that succeeded;
    /// a resolve that succeeds keeps them, and a cached one adds nothing.
    #[test]
    fn a_failed_resolve_reports_no_tolerance() {
        let mut out = b"%PDF-1.7\n".to_vec();
        let mut offsets = Vec::new();
        for (num, body) in [(1, "<< /X# 1 endobj"), (2, "<< /X# 1 >>"), (3, "[1 endobj")] {
            out.extend(b"\n");
            offsets.push(out.len() - 1);
            out.extend(format!("{num} 0 obj\n{body}\nendobj\n").as_bytes());
        }
        let data = with_xref(out, &offsets);
        let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
        let none = Recovery::with_tolerances(Tolerances::NONE);
        assert_eq!(doc.recovery(), none);
        for r in [obj(1), obj(3)] {
            assert!(doc.resolve(r).is_err());
            assert_eq!(doc.recovery(), none, "{r:?}");
        }
        doc.resolve(obj(2)).expect("resolves");
        let both = Tolerances::of(&[Tolerance::NameEscape, Tolerance::OffsetBeforeToken]);
        assert_eq!(doc.recovery(), Recovery::with_tolerances(both));
        assert!(doc.resolve(obj(3)).is_err());
        assert_eq!(doc.recovery(), Recovery::with_tolerances(both));
    }

    /// #575: a cross-reference stream's dictionary with no `stream` keyword after it is
    /// malformed (it was `Unsupported("cross-reference streams")` before streams were read).
    #[test]
    fn xref_stream_without_data_is_malformed() {
        let l = Limits::default();
        let data = b"1 0 obj\n<</Type/XRef>>\nendobj\nstartxref\n0\n%%EOF";
        assert_eq!(
            XrefDocument::parse(data, &l).map(|_| ()),
            Err(malformed("cross-reference stream without data", 0))
        );
    }

    /// #78: only `N G obj << /Type /XRef >>` at the `startxref` offset is a cross-reference
    /// stream, read as one since #575 (here cut short: no `endstream`). An integer that starts
    /// something else is malformed, at the offset.
    #[test]
    fn only_an_xref_stream_object_at_startxref_is_read_as_one() {
        let l = Limits::default();
        let at = |body: &[u8]| {
            let mut data = body.to_vec();
            data.extend(b"\nstartxref\n0\n%%EOF");
            // The chain read's answer: since #1032 a `Malformed` one starts the rebuild.
            chain_only(&data, &l, false).0
        };
        let stream = Err(malformed("stream without endstream", 52));
        let not_xref = Err(malformed("expected 'xref'", 0));
        assert_eq!(
            at(b"1 0 obj << /Size 3 /Type /XRef /W [1 2 1] >> stream"),
            stream
        );
        // P22 (#976): a repeated /Type is read by its last entry, in both orders (#976's issue,
        // S1.3 of PR #977): `/XRef` last is the stream, another name or a null last is not.
        assert_eq!(
            at(b"1 0 obj << /Size 3 /Type /Catalog /Type /XRef /W [1 2 1] >> stream"),
            Err(malformed("stream without endstream", 67))
        );
        assert_eq!(
            at(b"1 0 obj << /Size 3 /Type /XRef /Type /Catalog /W [1 2 1] >> stream"),
            not_xref
        );
        assert_eq!(
            at(b"1 0 obj << /Size 3 /Type /XRef /Type null /W [1 2 1] >> stream"),
            not_xref
        );
        assert_eq!(
            at(b"12 0 obj << /Type /Catalog /Pages 2 0 R >> endobj"),
            not_xref
        );
        assert_eq!(at(b"12 0 obj << /Type (XRef) >> endobj"), not_xref);
        assert_eq!(at(b"12 0 obj << /Kind /XRef >> endobj"), not_xref);
        assert_eq!(at(b"12 0 obj [/Type /XRef] endobj"), not_xref);
        assert_eq!(at(b"12 0 R"), not_xref);
        assert_eq!(at(b"12 /XRef obj << /Type /XRef >>"), not_xref);
        assert_eq!(at(b"12 junk"), not_xref);
        assert_eq!(at(b"12"), not_xref);
        assert_eq!(at(b"<< /Type /XRef >>"), not_xref);
        // Bytes that fail to lex or parse after the integer are not a section either (R1.1).
        assert_eq!(at(b"12 0 obj << /Type /XRef"), not_xref);
        assert_eq!(at(b"12 (abc"), not_xref);
        assert_eq!(at(b"12 0 obj << 5 /XRef >>"), not_xref);
        // A limit hit during the look-ahead stays a limit error.
        let tight = Limits {
            max_nesting_depth: 2,
            ..Limits::default()
        };
        let mut deep = b"12 0 obj << /Type /XRef /A [[[1]]] >>".to_vec();
        deep.extend(b"\nstartxref\n0\n%%EOF");
        assert_eq!(
            XrefDocument::parse(&deep, &tight).map(|_| ()),
            Err(SyntaxError::LimitExceeded("nesting depth"))
        );
        // ... and so does one hit while reading the tokens after the integer (S2.4), and one hit
        // on the first token.
        let tight = Limits {
            max_string_bytes_per_parse: 3,
            ..Limits::default()
        };
        for body in [&b"12 (abcd)"[..], b"(abcd)", b"12 0 (abcd)"] {
            let mut data = body.to_vec();
            data.extend(b"\nstartxref\n0\n%%EOF");
            assert_eq!(
                XrefDocument::parse(&data, &tight).map(|_| ()),
                Err(SyntaxError::LimitExceeded("string bytes in one object"))
            );
        }
        assert_eq!(at(b"(abc"), not_xref);
    }

    /// S2.1, S3.1: the lexing budget covers the whole look-ahead, its last token included, on
    /// every outcome: the stream, a header mismatch, a dictionary that fails to parse, a first
    /// token that fails to lex and a keyword. Each file lexes `n` bytes up to the answer: a
    /// budget of `n - 1` fails with the limit, `n` gives the answer.
    #[test]
    fn section_offset_look_ahead_is_inside_the_lexing_budget() {
        // Since #575 the stream is read on: the token after its dictionary is lexed too.
        let stream = malformed("cross-reference stream without data", 0);
        let not_xref = malformed("expected 'xref'", 0);
        for (body, n, answer) in [
            (&b"12 0 obj << /Type /XRef >>"[..], 35, &stream),
            (b"12 0 >>", 9, &not_xref),
            (b"12 0 obj << /Type >>", 22, &not_xref),
            (b"12 0 obj 7", 22, &not_xref),
            (b"junk", 6, &not_xref),
            // A first token that fails to lex (a lone `>`), and one after the integer (R4.1).
            (b">", 3, &not_xref),
            (b"12 0 >", 8, &not_xref),
        ] {
            let mut data = body.to_vec();
            data.extend(b"\nstartxref\n0\n%%EOF");
            let with_slack = |slack| {
                let l = Limits {
                    lex_budget_factor: 0,
                    lex_budget_slack: slack,
                    ..Limits::default()
                };
                // The chain read's own budget checks: since #1032 a `Malformed` answer starts
                // the rebuild, which charges more.
                chain_only(&data, &l, false).0
            };
            let name = String::from_utf8_lossy(body);
            assert_eq!(
                with_slack(n - 1),
                Err(SyntaxError::LimitExceeded("bytes lexed per job")),
                "{name}"
            );
            assert_eq!(with_slack(n), Err(answer.clone()), "{name}");
        }
        // The parser's nesting-depth error comes back unchanged, not mapped to `expected 'xref'`
        // or to the budget's error (S5.1): with a budget of exactly the 12 bytes up to `[`, depth
        // 0 refuses the array. With the default depth, the same slack is the budget's error at
        // the next byte. (Before #556 the budget was 11, one byte under, since `[` was answered
        // with the budget spent; now the lexer refuses that token first.)
        let mut data = b"12 0 obj [".to_vec();
        data.extend(b"\nstartxref\n0\n%%EOF");
        for (depth, limit) in [
            (0, "nesting depth"),
            (Limits::default().max_nesting_depth, "bytes lexed per job"),
        ] {
            let l = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: 12,
                max_nesting_depth: depth,
                ..Limits::default()
            };
            let got = XrefDocument::parse(&data, &l).map(|_| ());
            assert_eq!(got, Err(SyntaxError::LimitExceeded(limit)), "depth {depth}");
        }
        // Two limits spent at once (S1.4): `/AB` with 1 byte of room and a 13-byte budget charges
        // the `B` (14 bytes) before the name's room check fails, and the room's error comes back
        // unchanged, not the budget's; with the default room the same budget is the budget's.
        // `/ABC` and `(ABC)` stop in the scan loop's room check, before the last byte (S2.3,
        // S3.4); a `name` starting with `(` is written as is, the others get a `/`.
        for (name, room, limit) in [
            ("AB", 1, "string bytes in one object"),
            ("ABC", 1, "string bytes in one object"),
            ("(ABC)", 1, "string bytes in one object"),
            ("(A\\101C)", 1, "string bytes in one object"),
            (
                "AB",
                Limits::default().max_string_bytes_per_parse,
                "bytes lexed per job",
            ),
        ] {
            let token = if name.starts_with('(') {
                name.to_string()
            } else {
                format!("/{name}")
            };
            let data_ab = format!("12 0 obj {token}\nstartxref\n0\n%%EOF").into_bytes();
            let l = Limits {
                lex_budget_factor: 0,
                lex_budget_slack: 13,
                max_string_bytes_per_parse: room,
                ..Limits::default()
            };
            let got = XrefDocument::parse(&data_ab, &l).map(|_| ());
            assert_eq!(
                got,
                Err(SyntaxError::LimitExceeded(limit)),
                "{token} room {room}"
            );
        }
        // One byte under, the lexer refuses the `[` token itself, before the depth check (#556).
        let l = Limits {
            lex_budget_factor: 0,
            lex_budget_slack: 11,
            max_nesting_depth: 0,
            ..Limits::default()
        };
        assert_eq!(
            XrefDocument::parse(&data, &l).map(|_| ()),
            Err(SyntaxError::LimitExceeded("bytes lexed per job"))
        );
    }

    /// The same test for a `/Prev` offset: the newest section parses, and the error names the
    /// older one's offset.
    #[test]
    fn only_an_xref_stream_object_at_prev_is_read_as_one() {
        let l = Limits::default();
        for (body, expected) in [
            // Read as a stream since #575: with no `stream` keyword, malformed at the offset.
            (
                &b"1 0 obj << /Type /XRef /Size 1 >> endobj\n"[..],
                malformed("cross-reference stream without data", 0),
            ),
            (
                &b"1 0 obj << /Type /Catalog >> endobj\n"[..],
                malformed("expected 'xref'", 9),
            ),
            // Bytes that fail to lex, first token or after the integer, at a non-zero offset.
            (&b"(abc\n"[..], malformed("expected 'xref'", 9)),
            (&b"12 (abc\n"[..], malformed("expected 'xref'", 9)),
            // Whitespace first: the answer names the section offset, not the token's (S4.4).
            (&b"  (abc\n"[..], malformed("expected 'xref'", 9)),
            // #558 (S2.2, S3.1): a lone null /Type is no entry, so not a cross-reference
            // stream; P22 (#976): nor is a repeated /Type whose last entry is null or another
            // name. (A null before /XRef is the stream: below.)
            (
                &b"1 0 obj << /Type null /Size 1 >> stream\n"[..],
                malformed("expected 'xref'", 9),
            ),
            (
                &b"1 0 obj << /Type /XRef /Type null /Size 1 >> stream\n"[..],
                malformed("expected 'xref'", 9),
            ),
            (
                &b"1 0 obj << /Type /XRef /Type /Catalog /Size 1 >> stream\n"[..],
                malformed("expected 'xref'", 9),
            ),
        ] {
            // At two offsets (R3.4): after the header, and after a padding comment; a malformed
            // answer names the offset `/Prev` gives.
            for prefix in [&b"%PDF-1.7\n"[..], b"%PDF-1.7\n% padding\n"] {
                let mut data = prefix.to_vec();
                data.extend(body);
                let xref_at = data.len();
                data.extend(b"xref\n0 1\n0000000000 65535 f\r\n");
                let prev = prefix.len();
                data.extend(
                    format!("trailer\n<< /Size 1 /Prev {prev} >>\nstartxref\n{xref_at}\n%%EOF")
                        .as_bytes(),
                );
                let expected = match &expected {
                    SyntaxError::Malformed { what, .. } => malformed(what, prev),
                    other => other.clone(),
                };
                // The chain read's answer: since #1032 a `Malformed` one starts the rebuild.
                assert_eq!(chain_only(&data, &l, false).0, Err(expected));
            }
        }
        // P22 (#976): a repeated /Type whose last entry is /XRef is read as a cross-reference
        // stream (before #976, `/Type null /Type /XRef` was `expected 'xref'`): with no
        // `endstream`, the stream's own error at its data.
        for (first, data_at) in [("null", 61), ("/Catalog", 65), ("/XRef", 62)] {
            let mut data = b"%PDF-1.7\n".to_vec();
            data.extend(
                format!("1 0 obj << /Type {first} /Type /XRef /Size 1 >> stream\n").as_bytes(),
            );
            let xref_at = data.len();
            data.extend(b"xref\n0 1\n0000000000 65535 f\r\n");
            data.extend(
                format!("trailer\n<< /Size 1 /Prev 9 >>\nstartxref\n{xref_at}\n%%EOF").as_bytes(),
            );
            assert_eq!(
                XrefDocument::parse(&data, &l).map(|_| ()),
                Err(malformed("stream without endstream", data_at)),
                "{first}"
            );
        }
    }

    /// Object 1, then an old section with `old` as its trailer and a newer section with `new`
    /// (which gets `/Prev`), as in an incremental update (ISO 32000-2 §7.5.6).
    fn updated(old: &str, new: &str) -> Vec<u8> {
        let mut data = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\n".to_vec();
        let first = data.len();
        data.extend(b"xref\n0 2\n0000000000 65535 f\r\n0000000009 00000 n\r\n");
        data.extend(format!("trailer\n<< {old} >>\n").as_bytes());
        let second = data.len();
        data.extend(b"xref\n0 1\n0000000000 65535 f\r\n");
        data.extend(
            format!("trailer\n<< {new} /Prev {first} >>\nstartxref\n{second}\n%%EOF\n").as_bytes(),
        );
        data
    }

    /// #78's `/Size` item: `/Size` comes from the newest trailer with a usable one; `/Root` comes
    /// from the newest trailer only (ADR 0039 point 3, which reverses #78's `/Root` item: before
    /// it, an update without a `/Root` reference took the older one, and this test was
    /// `update_trailer_takes_missing_entries_from_older_trailers`). Kept in an exact buffer,
    /// `/Root` then `/Size`.
    #[test]
    fn update_trailer_takes_only_size_from_older_trailers() {
        let root = |n| (b"Root".to_vec(), Object::Ref(obj(n)));
        let size = |n| (b"Size".to_vec(), Object::Integer(n));
        let cases = [
            // The audit's case: the update omits /Root, and the older one is not read.
            ("/Size 2 /Root 1 0 R", "/Size 4", vec![size(4)]),
            // It omits /Size; the newer /Root wins and /Size comes from the older trailer.
            ("/Size 2 /Root 1 0 R", "/Root 5 0 R", vec![root(5), size(2)]),
            // A newer /Root that isn't a reference (an integer, null, a direct dictionary) is no
            // /Root; a newer /Size that isn't an integer counts as missing.
            ("/Root 1 0 R /Size 2", "/Root 7 /Size (x)", vec![size(2)]),
            ("/Root 1 0 R /Size 2", "/Root null", vec![size(2)]),
            (
                "/Root 1 0 R /Size 2",
                "/Root << /Pages 2 0 R >>",
                vec![size(2)],
            ),
            // The newest trailer's first unusable /Root before a usable one: the usable one.
            (
                "/Root 1 0 R /Size 2",
                "/Root 7 /Root 5 0 R",
                vec![root(5), size(2)],
            ),
            // Nothing omitted: the newest of both, the old trailer ignored.
            (
                "/Size 2 /Root 1 0 R",
                "/Size 9 /Root 3 0 R",
                vec![root(3), size(9)],
            ),
            // No trailer has /Root: only /Size is kept.
            ("/Size 2 /Root (x)", "/Size 3", vec![size(3)]),
        ];
        for (old, new, expected) in cases {
            let data = updated(old, new);
            let doc = XrefDocument::parse(&data, &Limits::default()).expect("parses");
            let t = &doc.trailer().0;
            assert_eq!(t, &expected, "{old} | {new}");
            assert_eq!(t.capacity(), expected.len(), "{old} | {new}");
            assert!(t.iter().all(|(k, _)| k.capacity() == 4), "{old} | {new}");
        }
    }

    /// A chain of classic sections with one (free) entry each, oldest first; each later one
    /// gets `/Prev` to the one before, and `startxref` points at the newest.
    fn chain(trailers: &[&str]) -> Vec<u8> {
        let mut data = b"%PDF-1.7\n".to_vec();
        let mut prev: Option<usize> = None;
        for t in trailers {
            let at = data.len();
            data.extend(b"xref\n0 1\n0000000000 65535 f\r\n");
            let p = prev.map(|p| format!(" /Prev {p}")).unwrap_or_default();
            data.extend(format!("trailer\n<< {t}{p} >>\n").as_bytes());
            prev = Some(at);
        }
        let newest = prev.unwrap_or_default();
        data.extend(format!("startxref\n{newest}\n%%EOF\n").as_bytes());
        data
    }

    /// #559 item 7: `max_xref_entries` counts the entries of every section in the `/Prev` chain
    /// together. `updated` writes 2 entries in the old section and 1 in the new one: a limit of
    /// 3 parses, 2 is refused, though each section alone fits it.
    #[test]
    fn xref_entry_limit_counts_every_section() {
        let data = updated("/Size 2 /Root 1 0 R", "/Size 2");
        let at = |max_xref_entries| {
            let limits = Limits {
                max_xref_entries,
                ..Limits::default()
            };
            XrefDocument::parse(&data, &limits).map(|_| ())
        };
        assert_eq!(at(3), Ok(()));
        assert_eq!(
            at(2),
            Err(SyntaxError::LimitExceeded("cross-reference entries"))
        );
        // Past the first hop too: `n` sections of one entry each fit a limit of `n`, not `n - 1`.
        for n in 3..=6 {
            let data = chain(&vec!["/Size 1"; n]);
            let at = |max_xref_entries| {
                let limits = Limits {
                    max_xref_entries,
                    ..Limits::default()
                };
                XrefDocument::parse(&data, &limits).map(|_| ())
            };
            assert_eq!(at(n), Ok(()), "{n} sections");
            assert_eq!(
                at(n - 1),
                Err(SyntaxError::LimitExceeded("cross-reference entries")),
                "{n} sections"
            );
        }
        // An empty `0 0` subsection resets nothing (#750, S3.9 of PR #749): at the end of the
        // newer section, after its 1 entry, or at the start of the older one, after the newer
        // section's entry, 3 entries in all still exceed a limit of 2.
        for (old_empty, new_empty) in [("0 0\n", ""), ("", "0 0\n")] {
            let mut data = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\n".to_vec();
            let first = data.len();
            data.extend(format!("xref\n{old_empty}0 2\n").as_bytes());
            data.extend(b"0000000000 65535 f\r\n0000000009 00000 n\r\n");
            data.extend(b"trailer\n<< /Size 2 /Root 1 0 R >>\n");
            let second = data.len();
            data.extend(format!("xref\n0 1\n0000000000 65535 f\r\n{new_empty}").as_bytes());
            data.extend(
                format!("trailer\n<< /Size 2 /Prev {first} >>\nstartxref\n{second}\n%%EOF\n")
                    .as_bytes(),
            );
            let at = |max_xref_entries| {
                let limits = Limits {
                    max_xref_entries,
                    ..Limits::default()
                };
                XrefDocument::parse(&data, &limits).map(|_| ())
            };
            assert_eq!(at(3), Ok(()), "{old_empty:?} {new_empty:?}");
            assert_eq!(
                at(2),
                Err(SyntaxError::LimitExceeded("cross-reference entries")),
                "{old_empty:?} {new_empty:?}"
            );
        }
    }

    /// #559 item 10: a `/Prev` that is not a non-negative integer is malformed at the section
    /// that holds it (ISO 32000-2 §7.5.5), never read as the end of the chain. `/Prev null` is
    /// not among the cases: §7.3.7 makes it no entry (#558), and #558's tests pin that it opens.
    #[test]
    fn prev_that_is_not_an_offset_is_malformed() {
        let with_prev = |prev: &str| {
            let mut data = b"%PDF-1.7\n".to_vec();
            let xref_at = data.len();
            data.extend(b"xref\n0 1\n0000000000 65535 f\r\n");
            data.extend(
                format!("trailer\n<< /Size 1 /Prev {prev} >>\nstartxref\n{xref_at}\n%%EOF\n")
                    .as_bytes(),
            );
            (data, xref_at)
        };
        for prev in ["(9)", "9.0", "/N", "[9]", "<<>>", "true", "false", "1 0 R"] {
            let (data, at) = with_prev(prev);
            assert_eq!(
                XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
                Err(malformed("/Prev is not an integer", at)),
                "{prev}"
            );
        }
        let (data, at) = with_prev("-1");
        assert_eq!(
            XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
            Err(malformed("negative /Prev offset", at))
        );
        // In an older trailer too, at that older section's offset, 9, after the header (#750,
        // S3.10 of PR #749).
        let data = chain(&["/Size 1 /Prev false", "/Size 1"]);
        assert_eq!(
            XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
            Err(malformed("/Prev is not an integer", 9))
        );
    }

    /// ADR 0021 point 2, row 6 (#1141, #558 item 2): `/Prev 0` where offset 0 holds no section
    /// (the file header, or an object that is not a cross-reference stream) is read as no
    /// `/Prev`, `PrevZero`. It counts as no section against `max_xref_sections`, and what the
    /// look-ahead's lexer noted at offset 0 (a name escape, a repeated `/Type`) is taken back.
    /// Another offset that holds no section is the chain read's `NoSectionAtOffset`, as before.
    /// An encrypted document whose trailer has it opens as encrypted (before #1141 its
    /// `Malformed` older section was refused, `Unsupported`), and `parse` still refuses it at
    /// its `/Encrypt`.
    #[test]
    fn prev_zero_at_no_section_is_no_prev() {
        let l = Limits::default();
        let sections = |max_xref_sections| Limits {
            max_xref_sections,
            ..Limits::default()
        };
        let opened = |data: &[u8], limits: &Limits| {
            XrefDocument::parse(data, limits).map(|d| (d.recovery(), d.entries.len()))
        };
        let prev_zero = Recovery::with_tolerances(Tolerances::of(&[Tolerance::PrevZero]));
        let one = chain(&["/Size 1 /Prev 0"]);
        let two = chain(&["/Size 1 /Prev 0", "/Size 1"]);
        assert_eq!(opened(&one, &l), Ok((prev_zero, 1)));
        assert_eq!(opened(&two, &l), Ok((prev_zero, 1)));
        assert_eq!(opened(&one, &sections(1)), Ok((prev_zero, 1)));
        assert_eq!(opened(&two, &sections(2)), Ok((prev_zero, 1)));
        assert_eq!(
            opened(&two, &sections(1)),
            Err(SyntaxError::LimitExceeded("cross-reference sections"))
        );
        let at_one = chain(&["/Size 1 /Prev 1"]);
        assert_eq!(
            chain_only(&at_one, &l, false),
            (
                Err(malformed("expected 'xref'", 1)),
                RebuildCause::NoSectionAtOffset
            )
        );
        // The only table right after the header, reached before its token (`startxref 8`, the
        // header's line break; or a blank line and `startxref 9`): the token past the header
        // starts that section, read already, so `/Prev 0` ends the chain (R2.1 of PR #1219).
        // The same through an update whose `/Prev` points at the white space before it.
        let before = Recovery::with_tolerances(Tolerances::of(&[
            Tolerance::OffsetBeforeToken,
            Tolerance::PrevZero,
        ]));
        let at_eol = String::from_utf8_lossy(&one).replace("startxref\n9\n", "startxref\n8\n");
        assert_eq!(opened(at_eol.as_bytes(), &l), Ok((before, 1)));
        let blank = format!(
            "%PDF-1.7\n{}",
            String::from_utf8_lossy(&one).trim_start_matches("%PDF-1.7")
        );
        assert_eq!(opened(blank.as_bytes(), &l), Ok((before, 1)));
        let update = String::from_utf8_lossy(&two).replacen("/Prev 9", "/Prev 8", 1);
        assert_eq!(opened(update.as_bytes(), &l), Ok((before, 1)));
        // An object at offset 0 that is not a cross-reference stream.
        let mut odd = b"1 0 obj\n<< /Type /X /Type /X /A#zz 1 >>\nendobj\n".to_vec();
        let at = odd.len();
        odd.extend(
            format!(
                "xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 1 /Prev 0 >>\nstartxref\n{at}\n%%EOF\n"
            )
            .as_bytes(),
        );
        assert_eq!(opened(&odd, &l), Ok((prev_zero, 1)));
        // Encrypted.
        let encrypted = chain(&["/Size 1 /Encrypt 9 0 R /Prev 0"]);
        assert_eq!(chain_only(&encrypted, &l, true).0, Ok(()));
        assert_eq!(
            opened(&encrypted, &l),
            Err(SyntaxError::Unsupported("encrypted documents"))
        );
    }

    /// The near misses of `prev_zero_at_no_section_is_no_prev` (ADR 0021 point 2, #1141): in a
    /// file without a header, offset 0 holds a section, and `/Prev 0` is followed like any
    /// `/Prev`, as before #1141. The update's `/Prev 0` reads the section at offset 0, whose
    /// entry gives object 1, and counts it against `max_xref_sections`; a section there that
    /// fails to parse is `BadSection`; and the section at offset 0 naming itself is a loop, as is
    /// `startxref 0` at a header followed by `/Prev 0`. A header followed by an older table not
    /// read yet is followed too, past the header (`OffsetBeforeToken`, R1.1 of PR #1219).
    #[test]
    fn prev_zero_at_a_section_is_followed() {
        let l = Limits::default();
        let head = "xref\n0 2\n0000000000 65535 f\r\n";
        let tail = " 00000 n\r\ntrailer\n<< /Size 2 >>\n";
        let obj_at = head.len().saturating_add(10).saturating_add(tail.len());
        let mut bare = format!("{head}{obj_at:010}{tail}1 0 obj\n(old)\nendobj\n").into_bytes();
        let update = bare.len();
        bare.extend(
            format!(
                "xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 2 /Prev 0 >>\nstartxref\n{update}\n%%EOF\n"
            )
            .as_bytes(),
        );
        let doc = XrefDocument::parse(&bare, &l).expect("parses");
        assert_eq!(doc.recovery(), Recovery::default());
        assert_eq!(
            doc.resolve(obj(1)).map(|o| (*o).clone()),
            Ok(Object::String(b"old".to_vec()))
        );
        let sections = |max_xref_sections| Limits {
            max_xref_sections,
            ..Limits::default()
        };
        assert!(XrefDocument::parse(&bare, &sections(2)).is_ok());
        assert_eq!(
            XrefDocument::parse(&bare, &sections(1)).map(|_| ()),
            Err(SyntaxError::LimitExceeded("cross-reference sections"))
        );
        let broken = String::from_utf8_lossy(&bare).replacen("65535 f", "65535 x", 1);
        assert_eq!(
            chain_only(broken.as_bytes(), &l, false),
            (
                Err(malformed("invalid xref entry", 8)),
                RebuildCause::BadSection
            )
        );
        let looped = b"xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 1 /Prev 0 >>\nstartxref\n0\n%%EOF\n";
        assert_eq!(
            chain_only(looped, &l, false),
            (
                Err(malformed("/Prev loop in cross-reference chain", 0)),
                RebuildCause::PrevLoop
            )
        );
        // A header, then the older table: offset 0 reaches it past the header
        // (`OffsetBeforeToken`), and it is not read yet, so it is followed (R1.1 of PR #1219).
        let mut after_header = b"%PDF-1.7\nxref\n0 2\n0000000000 65535 f\r\n".to_vec();
        let obj_at = after_header.len().saturating_add(20).saturating_add(22);
        after_header.extend(format!("{obj_at:010} 00000 n\r\ntrailer\n<< /Size 2 >>\n").as_bytes());
        assert_eq!(after_header.len(), obj_at);
        after_header.extend(b"1 0 obj\n(old)\nendobj\n");
        let update = after_header.len();
        after_header.extend(
            format!(
                "xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 2 /Prev 0 >>\nstartxref\n{update}\n%%EOF\n"
            )
            .as_bytes(),
        );
        let doc = XrefDocument::parse(&after_header, &l).expect("parses");
        assert_eq!(
            doc.recovery(),
            Recovery::with_tolerances(Tolerances::of(&[Tolerance::OffsetBeforeToken]))
        );
        assert_eq!(
            doc.resolve(obj(1)).map(|o| (*o).clone()),
            Ok(Object::String(b"old".to_vec()))
        );
        // `startxref 0` at a header: the section after it is read at offset 0
        // (`OffsetBeforeToken`), so its `/Prev 0` names it again.
        let one = chain(&["/Size 1 /Prev 0"]);
        let at_header = String::from_utf8_lossy(&one).replace("startxref\n9\n", "startxref\n0\n");
        assert_eq!(
            chain_only(at_header.as_bytes(), &l, false),
            (
                Err(malformed("/Prev loop in cross-reference chain", 0)),
                RebuildCause::PrevLoop
            )
        );
    }

    /// #559 item 15, #861, #869: the newest trailer of the `/Prev` chain decides. A non-null
    /// `/Encrypt` value there is unsupported; no `/Encrypt` key or a null (last) `/Encrypt` entry
    /// there, when its `/Root` is a reference as `Dict::get` reads it (P22: a duplicate key's
    /// last entry, #976), makes the document
    /// unencrypted, and older trailers' `/Encrypt` are not read; without that `/Root` it decides
    /// nothing and an older value is unsupported (specs/cli/jpdf-cli.md, ADR 0022 point 5). The
    /// entry is checked once its section has parsed and passed the overlap check, so an error
    /// met first (a limit, a malformed or overlapping section) is the answer instead.
    #[test]
    fn newest_trailer_with_encrypt_decides() {
        let encrypted = Err(SyntaxError::Unsupported("encrypted documents"));
        for (old, new) in [
            ("/Size 2 /Root 1 0 R /Encrypt 9 0 R", "/Size 2"),
            ("/Size 2 /Root 1 0 R", "/Size 2 /Encrypt 9 0 R"),
            (
                "/Size 2 /Root 1 0 R /Encrypt null",
                "/Size 2 /Encrypt 9 0 R",
            ),
        ] {
            let data = updated(old, new);
            assert_eq!(
                XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
                encrypted,
                "{old} | {new}"
            );
        }
        let data = updated("/Size 2 /Root 1 0 R", "/Size 2");
        assert!(XrefDocument::parse(&data, &Limits::default()).is_ok());
        // #869: no key in an update trailer with one /Root reference decides (the nearest
        // miss, that trailer without /Root, is the first row above).
        let data = updated("/Size 2 /Root 1 0 R /Encrypt 9 0 R", "/Size 2 /Root 1 0 R");
        assert!(XrefDocument::parse(&data, &Limits::default()).is_ok());
        let data = updated(
            "/Size 2 /Root 1 0 R /Encrypt 9 0 R",
            "/Size 2 /Root 1 0 R /Encrypt null",
        );
        assert!(XrefDocument::parse(&data, &Limits::default()).is_ok());
        // A null or no key in a trailer whose own /Root is absent, null, not a reference, a
        // reference to object 0 (#871), or a duplicate key whose last entry is null decides
        // nothing, so the older /Encrypt is refused. A duplicate /Root whose last entry is a
        // reference decides, as one reference does (P22, #976; before it, any duplicate /Root key
        // decided nothing, R2.1 of PR #870), and so does a reference the table can't resolve.
        let roots = [
            ("", false),
            ("/Root 0 0 R", false),
            ("/Root 1 0 R /Root 0 0 R", false),
            ("/Root 0 0 R /Root 1 0 R", true),
            ("/Root 99 0 R", true),
            ("/Root 1 1 R", true),
            ("/Root null", false),
            ("/Root (x)", false),
            ("/Root 1", false),
            ("/Root 1 0 R /Root null", false),
            ("/Root 1 0 R /Root 1", false),
            ("/Root null /Root 1 0 R", true),
            ("/Root 1 0 R /Root 1 0 R", true),
            ("/Root (x) /Root 1 0 R", true),
        ];
        for (root, decides) in roots {
            for encrypt in ["/Encrypt null", "", "/Encrypt 9 0 R /Encrypt null"] {
                let data = updated(
                    "/Size 2 /Root 1 0 R /Encrypt 9 0 R",
                    &format!("/Size 2 {root} {encrypt}"),
                );
                let want = if decides { Ok(()) } else { encrypted.clone() };
                assert_eq!(
                    XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
                    want,
                    "{root} {encrypt}"
                );
            }
        }
        // Three-section chains, oldest first, one row per shape of each trailer's /Encrypt:
        // absent (`-`), a lone null (`N`), a reference (`E`), a duplicate key (`NN`: null twice,
        // with `/Root 1 0 R`; `EN`: a reference, then null, without `/Root`), another key's null
        // (`X`: `/EncryptX null`, `Y`: `/X null`), absent with `/Root 1 0 R` (`R`). `ok` or `enc`
        // is the answer. A duplicate reads as its last entry (P22, #976), so `NN` decides as `N`
        // does (`E,-,NN` and `N,-,NN` were `enc` before #976) and `EN` is no value.
        let shape = |s: &str| match s {
            "-" => "/Size 1",
            "N" => "/Size 1 /Root 1 0 R /Encrypt null",
            "E" => "/Size 1 /Encrypt 9 0 R",
            "NN" => "/Size 1 /Root 1 0 R /Encrypt null /Encrypt null",
            "EN" => "/Size 1 /Encrypt 9 0 R /Encrypt null",
            "X" => "/Size 1 /EncryptX null",
            "R" => "/Size 1 /Root 1 0 R",
            _ => "/Size 1 /X null",
        };
        let rows = "E,-,- enc  -,E,- enc  -,-,E enc  E,-,N ok  E,N,- enc  N,-,- ok  E,N,E enc \
                    N,E,- enc  N,-,E enc  E,E,N ok  -,-,N ok  N,N,N ok  E,-,NN ok  E,-,EN enc \
                    N,-,NN ok  E,NN,- enc  E,EN,- enc  EN,-,- ok  E,-,X enc  E,-,Y enc  -,-,X ok  -,-,Y ok  E,N,N ok  N,N,- ok \
                    E,N,R ok  N,E,R ok  E,E,R ok  E,-,R ok  -,E,R ok  EN,-,R ok  E,R,- enc \
                    E,R,N ok";
        let mut rows = rows.split_whitespace();
        while let (Some(trailers), Some(answer)) = (rows.next(), rows.next()) {
            let trailers: Vec<&str> = trailers.split(',').map(shape).collect();
            let data = chain(&trailers);
            let got = XrefDocument::parse(&data, &Limits::default()).map(|_| ());
            let want = if answer == "ok" {
                Ok(())
            } else {
                encrypted.clone()
            };
            assert_eq!(got, want, "{trailers:?}");
        }
        // After a deciding newest trailer (a lone /Encrypt null, or no /Encrypt key since #869;
        // S1.3 of PR #1043), an older trailer with /Encrypt is still parsed and checked: its
        // malformed /Prev is the chain read's answer. Since #1032 that starts the rebuild, whose
        // scan lets only a lone null decide (specs/core/rebuild.md item 5): with it, the file has
        // no object 1 for its `/Root`, so the chain read's error is returned; without it, the
        // older `/Encrypt` refuses the file.
        for (enc, rebuilt) in [
            ("/Encrypt null", malformed("/Prev is not an integer", 9)),
            ("", SyntaxError::Unsupported("encrypted documents")),
        ] {
            let newest = format!("/Size 1 /Root 1 0 R {enc}");
            let data = chain(&["/Size 1 /Encrypt 9 0 R /Prev (x)", &newest]);
            assert_eq!(
                chain_only(&data, &Limits::default(), false),
                (
                    Err(malformed("/Prev is not an integer", 9)),
                    RebuildCause::BadSection
                ),
                "{enc}"
            );
            assert_eq!(
                XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
                Err(rebuilt),
                "{enc}"
            );
            // And the chain limits still count it (S1.4): two one-entry sections parse at a
            // limit of 2 sections and 2 entries, and each limit at 1 is refused.
            let data = chain(&["/Size 1 /Encrypt 9 0 R", &newest]);
            let with = |sections, entries| {
                let limits = Limits {
                    max_xref_sections: sections,
                    max_xref_entries: entries,
                    ..Limits::default()
                };
                XrefDocument::parse(&data, &limits).map(|_| ())
            };
            assert_eq!(with(2, 2), Ok(()), "{enc}");
            assert_eq!(
                with(1, 2),
                Err(SyntaxError::LimitExceeded("cross-reference sections")),
                "{enc}"
            );
            assert_eq!(
                with(2, 1),
                Err(SyntaxError::LimitExceeded("cross-reference entries")),
                "{enc}"
            );
        }
        let data = chain(&["/Size 1", "/Size 1", "/Size 1"]);
        assert!(XrefDocument::parse(&data, &Limits::default()).is_ok());
        // The overlap check comes first: an older trailer with `/Encrypt` whose string encloses
        // the newer section is the chain read's overlap error at the older section, not
        // unsupported. Since #1032 that starts the rebuild, whose scan finds only the older
        // trailer (the newer one is in its string) and refuses its `/Encrypt`
        // (specs/core/rebuild.md item 5).
        let mut data = b"%PDF-1.7\n".to_vec();
        let old = data.len();
        data.extend(b"xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 1 /Encrypt 9 0 R /X (\n");
        let new = data.len();
        data.extend(b"xref\n0 1\n0000000000 65535 f\r\n");
        data.extend(format!("trailer\n<< /Size 1 /Prev {old} >>\n) >>\n").as_bytes());
        data.extend(format!("startxref\n{new}\n%%EOF\n").as_bytes());
        let overlap = (
            Err(malformed("cross-reference sections overlap", old)),
            RebuildCause::SectionsOverlap,
        );
        assert_eq!(chain_only(&data, &Limits::default(), false), overlap);
        assert_eq!(
            XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
            Err(SyntaxError::Unsupported("encrypted documents"))
        );
        // And after a deciding newer trailer (S2.6; no key: S1.3 of PR #1043).
        for enc in ["/Encrypt null ", ""] {
            let mut data = b"%PDF-1.7\n".to_vec();
            data.extend(
                b"xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 1 /Encrypt 9 0 R /X (\n",
            );
            let new = data.len();
            data.extend(b"xref\n0 1\n0000000000 65535 f\r\ntrailer\n<< /Size 1 /Root 1 0 R ");
            data.extend(format!("{enc}/Prev {old} >>\n) >>\n").as_bytes());
            data.extend(format!("startxref\n{new}\n%%EOF\n").as_bytes());
            assert_eq!(
                chain_only(&data, &Limits::default(), false),
                overlap,
                "{enc}"
            );
            assert_eq!(
                XrefDocument::parse(&data, &Limits::default()).map(|_| ()),
                Err(SyntaxError::Unsupported("encrypted documents")),
                "{enc}"
            );
        }
    }

    /// #999 (ADR 0021 point 7, which removes #78's reading as free): an in-use entry whose
    /// offset is at or past the end of the file stays in use, with no tolerance; its resolve
    /// finds no object, which is the view's missed entry, as is a header that doesn't match one
    /// byte before the end. An offset past `u32` is kept as `u32::MAX`. With no root in the
    /// file, the rebuild it starts answers `None`.
    #[test]
    fn offset_at_end_of_file_stays_in_use() {
        let l = Limits::default();
        let with_entry = |offset: usize| {
            let mut data = b"%PDF-1.7\n".to_vec();
            let xref_at = data.len();
            data.extend(b"xref\n0 2\n0000000000 65535 f\r\n");
            // The file length doesn't depend on the offset's value: it is written in 10 digits.
            data.extend(format!("{offset:010} 00000 n\r\n").as_bytes());
            data.extend(
                format!("trailer\n<< /Size 2 >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
            );
            data
        };
        let len = with_entry(0).len();
        let max = usize::try_from(u32::MAX).expect("fits");
        for (offset, at) in [
            (len, len),
            (len + 1, len + 1),
            (max, max),
            (9_999_999_999, max),
            (len - 1, len - 1),
        ] {
            let data = with_entry(offset);
            let doc = XrefDocument::parse(&data, &l).expect("parses");
            assert!(!doc.missed_entry(), "{offset}");
            let miss = malformed("object header does not match xref", at);
            assert_eq!(doc.resolve(obj(1)), Err(miss), "{offset}");
            assert!(doc.missed_entry(), "{offset}");
            assert!(doc.recovery().is_intact(), "{offset}");
            assert!(matches!(doc.rebuild_used_entry(), Ok(None)), "{offset}");
        }
    }

    /// A rebuilt view never starts a second rebuild (at most once, ADR 0021 point 4): with its
    /// miss flag set, `missed_entry` is `false` and `rebuild_used_entry` returns it as it is.
    #[test]
    fn a_rebuilt_view_is_never_rebuilt() {
        let mut data = b"%PDF-1.7\n1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n".to_vec();
        data.extend(b"trailer\n<< /Root 1 0 R >>\n%%EOF\n");
        let doc = XrefDocument::parse(&data, &Limits::default()).expect("rebuilds");
        assert_eq!(doc.recovery().rebuild(), Some(RebuildCause::NoStartxref));
        doc.state.set_missed(true);
        assert!(!doc.missed_entry());
        let same = doc.rebuild_used_entry().expect("as it is").expect("a view");
        assert_eq!(same.recovery().rebuild(), Some(RebuildCause::NoStartxref));
    }
}

#[cfg(test)]
#[path = "read_key_tests.rs"]
mod read_key_tests;

#[cfg(test)]
#[path = "value_cache_tests.rs"]
mod value_cache_tests;

#[cfg(test)]
#[path = "overlap_tests.rs"]
mod overlap_tests;
