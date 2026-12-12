//! `DocState`: every value a read of an `XrefDocument` can write, behind an undo log with commit
//! points (ADR 0045 points 3 to 5; docs/PRINCIPLES.md P30; specs/core/doc-state.md). This module
//! holds every `Cell` and `RefCell` of the reader but the value cache's
//! ([`crate::value_cache`], outside the undo log, ADR 0046 point 9 (c)) and `FileBytes`': the
//! lexing budget's counters, the spans, the non-evictable retained charges, the missed-entry
//! flag, the object-stream load flag, and the decode budget's counter (ADR 0049 point 2), a
//! public type that jpdf-filters charges through `DecodeBudget::charge`, held in the lexing
//! budget and restored with the other counters. Their fields are private here, and every write that a
//! restore must undo goes through a method of this module that logs it first.

use std::cell::{Cell, Ref, RefCell, RefMut};
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::Limits;
use crate::cancel::Cancel;
use crate::error::SyntaxError;
use crate::mem;
use crate::object::{Dict, ObjRef, Object};
use crate::objstm::Table;
use crate::page_walk::PageWalk;
use crate::recovery::{Tolerance, Tolerances};
use crate::scan::ScanState;
use crate::value_cache::ValueCache;

/// Bytes lexed so far in one job (ADR 0046 point 2), against `Limits::lex_budget`. Every byte the lexer
/// steps over is charged, including look-ahead that is later re-read, so lexing fails while
/// scanning rather than after. The exception is a whitespace-and-comment run the reference
/// look-ahead rewound over: the lexer remembers the last two such runs and jumps over a run
/// again without charging it a second time (`Lexer::skipped`). Objects and xref sections may
/// overlap in hostile files (an object hidden inside another's string, a trailer whose `/Prev`
/// points into its own string); without a budget, resolving them rescans the same bytes
/// quadratically. The overlap check bounds the re-parsing, and each job's own budget bounds the
/// job.
///
/// It also counts objects produced across all parses of the job: non-overlapping objects
/// can still be cheap to write and expensive to build (`[]` is 2 bytes), so time is bounded by
/// objects as well as bytes.
///
/// Its counters are the job's tally ([`Tally`]), and `DocState` counters (ADR 0045 point 4): a
/// restore puts them back to their values at the commit point ([`DocState::restore`]), and
/// [`DocState::begin`] sets them to zero.
///
/// Its checks are the job's budget checkpoints, so each also reads the job's cancel signal (ADR
/// 0046 point 7; specs/core/cancel.md). The signal is not part of the tally: no restore or
/// `begin` changes it, only [`LexBudget::set_cancel`].
#[derive(Debug)]
pub(crate) struct LexBudget {
    tally: Tally,
    max: usize,
    max_objects: usize,
    cancel: Cancel,
    /// The document's one decode budget (ADR 0049 point 2), beside the tally's counters: a
    /// restore puts it back with them, and it checks the same cancel signal. Not part of the
    /// tally until #1242: `begin` leaves it as it is.
    decode: DecodeBudget,
    /// The productions being built, innermost last (ADR 0046 point 4; specs/core/resolve-cache.md
    /// item 2): each tally write appends its event to the innermost one. Empty outside every
    /// production (the chain read, the rebuild scan, a resolve's own bookkeeping). Not part of
    /// the tally or of `DocState`'s undo: every frame is popped by the read that pushed it,
    /// whatever its result, so none is left when a restore runs.
    frames: RefCell<Vec<Frame>>,
    /// The span events the outer read in progress appended so far, in order, its dependencies'
    /// and its replays' included (ADR 0046 point 6; specs/core/resolve-cache.md item 5): the
    /// outer read checks them against the sections and the tally's spans when it ends. A read
    /// that fails takes back the ones it appended, so the list is empty outside every outer
    /// read. Not part of the tally or of `DocState`'s undo, for the same reason as `frames`.
    unchecked: RefCell<Vec<(usize, usize)>>,
}

/// One event of a job's trace that a production appends to its record (ADR 0046 point 3), as a
/// tally write. Consecutive events of one kind are merged where no check's outcome, and no
/// first failing check, can change ([`Frame::append`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Event {
    /// Bytes lexed, not checked yet.
    Lexed(usize),
    /// Bytes lexed, then the lexing check ([`LexBudget::check`]).
    Checked(usize),
    /// Objects built, each checked as it is ([`LexBudget::charge_object`]).
    Objects(usize),
    /// Tolerance kinds noted.
    Noted(Tolerances),
    /// A snapshot of the tolerance kinds ([`LexBudget::mark`]); the record's marks are numbered
    /// from 0 in order.
    Mark,
    /// The kinds put back to the mark of this number ([`LexBudget::take_back`]).
    TakeBack(u32),
    /// An object's byte span, `start..end`. Checked by no production: the outer read that
    /// appended it checks it when it ends (ADR 0046 point 6; [`LexBudget::span`]).
    Span(usize, usize),
    /// A value read through `read(key)` ([`crate::XrefDocument`]'s value path): an object or an
    /// object stream's table.
    Read(Key),
    /// An in-use entry found not holding its object (the rebuild trigger).
    Missed,
}

/// What `read(key)` reads (ADR 0046 point 4): an object, or the offset table of the object
/// stream with this object number (specs/core/resolve-cache.md item 1). Both kinds share one
/// cache, one admitted set and one retained total.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Key {
    Object(ObjRef),
    Table(u32),
}

impl From<ObjRef> for Key {
    fn from(r: ObjRef) -> Self {
        Self::Object(r)
    }
}

/// A value `read(key)` gives: an object for [`Key::Object`], a table for [`Key::Table`].
#[derive(Debug, Clone)]
pub(crate) enum Value {
    Object(Arc<Object>),
    Table(Arc<Table>),
}

/// The events of one production, in order (ADR 0046 point 4). Built only by
/// [`LexBudget::end_frame`], so a cached value's record is always the one its production made.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Record(Box<[Event]>);

impl Record {
    pub(crate) fn events(&self) -> &[Event] {
        &self.0
    }

    /// Bytes its buffer holds as a heap allocation: none when empty.
    pub(crate) fn heap_len(&self) -> usize {
        self.0.len().saturating_mul(size_of::<Event>())
    }

    /// A record made of `events` (tests: a record whose events no production makes today,
    /// such as a value read).
    #[cfg(test)]
    pub(crate) fn of(events: &[Event]) -> Self {
        Self(events.to_vec().into_boxed_slice())
    }
}

/// A production in progress: its events, or `None` for a replay's frame, which keeps nothing
/// (a hit's events go to the tally, not to the record of the production that reads it).
#[derive(Debug)]
struct Frame {
    events: Option<Vec<Event>>,
    /// Bytes lexed since the last event, not checked yet: kept here, not as an event, until the
    /// next event or the end of the production.
    pending: usize,
    /// The kinds this frame recorded since it began or since its last take-back: noting one of
    /// them again changes nothing a replay can see, so it is not recorded again.
    noted: Tolerances,
    marks: u32,
    /// A refused charge for the events' buffer: the production then fails with it.
    refused: Option<SyntaxError>,
}

impl Frame {
    /// Appends `e`, merged where that changes no outcome, so each call that adds to the buffer
    /// adds an event of the record (no event is taken out again):
    /// - bytes lexed add up in `pending` until the next event;
    /// - a check takes the pending bytes, and joins the check just before them: both compare a
    ///   count that only grows with one limit, so the later passes only if the earlier does, and
    ///   the first that fails gives the same error (a check with no bytes since the last check
    ///   compares the same count, so it adds nothing);
    /// - objects add up (each is checked, and the count only grows), and noted kinds join;
    /// - kinds the frame recorded since it began or since its last take-back are not recorded
    ///   again: the tally holds them until a take-back, and a take-back only goes back to one of
    ///   this frame's marks, after which they are recorded anew (a lexer that notes a kind per
    ///   byte of a name would otherwise write an event per byte);
    /// - any other event first writes the pending bytes as [`Event::Lexed`].
    fn append(&mut self, e: Event) {
        match e {
            Event::Lexed(n) => {
                self.pending = self.pending.saturating_add(n);
                return;
            }
            Event::Noted(kinds) if self.noted.union(kinds) == self.noted => return,
            Event::Noted(kinds) => self.noted = self.noted.union(kinds),
            Event::TakeBack(_) => self.noted = Tolerances::NONE,
            _ => {}
        }
        let Some(events) = &mut self.events else {
            return;
        };
        let pending = std::mem::take(&mut self.pending);
        let e = match (events.last_mut(), e) {
            (Some(Event::Checked(c)), Event::Checked(0)) => {
                *c = c.saturating_add(pending);
                return;
            }
            (_, Event::Checked(0)) => Event::Checked(pending),
            (Some(Event::Objects(a)), Event::Objects(b)) if pending == 0 => {
                *a = a.saturating_add(b);
                return;
            }
            (Some(Event::Noted(a)), Event::Noted(b)) if pending == 0 => {
                *a = a.union(b);
                return;
            }
            (_, e) => {
                if pending > 0 {
                    self.add(Event::Lexed(pending));
                }
                e
            }
        };
        self.add(e);
    }

    /// Adds `e` to the buffer; a refused charge drops the buffer and is kept.
    fn add(&mut self, e: Event) {
        let Some(events) = &mut self.events else {
            return;
        };
        if let Err(refused) = mem::push(events, e) {
            self.events = None;
            self.refused = Some(refused);
        }
    }
}

/// The tolerance kinds and the number of admissions at a mark ([`LexBudget::mark`]), and its
/// number in its record.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Mark {
    kinds: Tolerances,
    admissions: usize,
    number: u32,
}

/// The per-job counters and tolerance kinds of the job in progress (ADR 0046 points 3 and 9
/// (b); specs/core/job-tally.md), and the values it admitted (point 5;
/// specs/core/resolve-cache.md item 3), and the spans its outer reads checked (point 6; item
/// 5). Zero when the budget is built, at the start of the read
/// that opens the document (its first job's start), and at every later [`DocState::begin`] of
/// another job; commit points don't reset it. Outside any job (no operation begun since the
/// last `end`) it keeps counting from where the last job left it, as the per-document budget
/// did.
#[derive(Debug)]
struct Tally {
    /// Bytes lexed, against `Limits::lex_budget`.
    used: Cell<usize>,
    /// Objects built, against `Limits::max_objects_per_job`.
    objects: Cell<usize>,
    /// Tolerance kinds the lexer and the resolves applied (specs/core/recovery.md). Kept here
    /// because every parse of the job shares the budget; it is a report, not part of the
    /// document's view.
    noted: Cell<Tolerances>,
    /// The values the job admitted: each is cached, and a later read of it in the job is free.
    admitted: RefCell<BTreeMap<Key, ()>>,
    /// The same values with their costs, in the order they were admitted, so a take-back puts
    /// the admissions back to a mark or a read's start ([`LexBudget::take_back_admissions`]).
    order: RefCell<Vec<(Key, u64)>>,
    /// Their retained costs, added up.
    admitted_total: Cell<u64>,
    /// Byte spans (start → end) of the objects the job's outer reads parsed or replayed and
    /// checked (ADR 0046 point 6): objects in a well-formed file never overlap (ISO 32000-2
    /// §7.3.10, §7.5.3); hostile files overlap them so that many references re-parse the same
    /// expensive bytes. Rejecting overlap within a job keeps its object parsing to about one
    /// pass over the file. Logged as `DocState`'s maps are.
    spans: RefCell<BTreeMap<usize, usize>>,
}

impl Tally {
    const fn zero() -> Self {
        Self {
            used: Cell::new(0),
            objects: Cell::new(0),
            noted: Cell::new(Tolerances::NONE),
            admitted: RefCell::new(BTreeMap::new()),
            order: RefCell::new(Vec::new()),
            admitted_total: Cell::new(0),
            spans: RefCell::new(BTreeMap::new()),
        }
    }
}

impl LexBudget {
    pub(crate) fn new(data_len: usize, limits: &Limits) -> Self {
        Self {
            tally: Tally::zero(),
            max: limits.lex_budget(data_len),
            max_objects: limits.max_objects_per_job,
            cancel: Cancel::never(),
            decode: DecodeBudget::new(limits),
            frames: RefCell::new(Vec::new()),
            unchecked: RefCell::new(Vec::new()),
        }
    }

    /// Whether a production or a replay is in progress: a `read(key)` made now is not an outer
    /// read (ADR 0046 point 6).
    pub(crate) fn in_production(&self) -> bool {
        !self.frames.borrow().is_empty()
    }

    /// Appends the span event `start..end` (ADR 0046 point 3): to the innermost production's
    /// record, and to the spans the outer read in progress checks when it ends
    /// ([`Self::take_unchecked`]). A refused charge for either is returned.
    pub(crate) fn span(&self, start: usize, end: usize) -> Result<(), SyntaxError> {
        self.record(Event::Span(start, end));
        self.refused()?;
        mem::push(&mut self.unchecked.borrow_mut(), (start, end))
    }

    /// Span events appended so far in the outer read in progress.
    pub(crate) fn unchecked(&self) -> usize {
        self.unchecked.borrow().len()
    }

    /// Takes back the span events after the first `since`: a read that fails.
    pub(crate) fn truncate_unchecked(&self, since: usize) {
        self.unchecked.borrow_mut().truncate(since);
    }

    /// The outer read's span events, in order, leaving none.
    pub(crate) fn take_unchecked(&self) -> Vec<(usize, usize)> {
        std::mem::take(&mut self.unchecked.borrow_mut())
    }

    /// The signal every later check reads, the decode budget's included.
    pub(crate) fn set_cancel(&mut self, cancel: Cancel) {
        self.decode.set_cancel(cancel.clone());
        self.cancel = cancel;
    }

    /// The document's decode budget, which every decode through the seam charges.
    pub(crate) fn decode(&self) -> &DecodeBudget {
        &self.decode
    }

    /// Appends `e` to the innermost production, if any. A refused charge for the event is kept
    /// in the frame and returned by the next check ([`Self::refused`]).
    pub(crate) fn record(&self, e: Event) {
        if let Some(frame) = self.frames.borrow_mut().last_mut() {
            frame.append(e);
        }
    }

    /// The refused charge for an event of the innermost production, if any: every check returns
    /// it first, so a refusal ends the production at its next check (the lexer checks after
    /// every charge), with no further allocation.
    pub(crate) fn refused(&self) -> Result<(), SyntaxError> {
        match self.frames.borrow().last().and_then(|f| f.refused.clone()) {
            Some(refused) => Err(refused),
            None => Ok(()),
        }
    }

    /// Starts a production: the events from now on, until [`Self::end_frame`], are its record.
    /// With `keep` unset, a replay's frame: its events are dropped.
    pub(crate) fn begin_frame(&self, keep: bool) -> Result<(), SyntaxError> {
        let frame = Frame {
            events: keep.then(Vec::new),
            pending: 0,
            noted: Tolerances::NONE,
            marks: 0,
            refused: None,
        };
        mem::push(&mut self.frames.borrow_mut(), frame)
    }

    /// Ends the innermost production and gives its record: the events, and the bytes lexed
    /// after the last of them as [`Event::Lexed`], in a buffer of their own length, charged
    /// through `jpdf-mem`; or the refusal of a charge for them.
    pub(crate) fn end_frame(&self) -> Result<Record, SyntaxError> {
        let Some(frame) = self.frames.borrow_mut().pop() else {
            return Ok(Record::default());
        };
        if let Some(refused) = frame.refused {
            return Err(refused);
        }
        // A replay's frame keeps nothing, its pending bytes included.
        let Some(events) = frame.events else {
            return Ok(Record::default());
        };
        let tail = (frame.pending > 0).then_some(Event::Lexed(frame.pending));
        let len = events.len().saturating_add(usize::from(tail.is_some()));
        if len == 0 {
            return Ok(Record::default());
        }
        let mut exact = mem::with_capacity(len)?;
        mem::extend_from_slice(&mut exact, &events)?;
        if let Some(tail) = tail {
            mem::push(&mut exact, tail)?;
        }
        Ok(Record(exact.into_boxed_slice()))
    }

    /// Ends the innermost production with no record: it failed, so nothing is copied or charged.
    pub(crate) fn drop_frame(&self) {
        self.frames.borrow_mut().pop();
    }

    /// Productions in progress (tests: every read ends the ones it began).
    #[cfg(test)]
    pub(crate) fn frames(&self) -> usize {
        self.frames.borrow().len()
    }

    pub(crate) fn note(&self, kind: Tolerance) {
        self.note_all(Tolerances::NONE.with(kind));
    }

    pub(crate) fn note_all(&self, kinds: Tolerances) {
        self.tally.noted.set(self.tally.noted.get().union(kinds));
        self.record(Event::Noted(kinds));
    }

    /// [`Dict::get`] for a read that reports: notes [`Tolerance::RepeatedKey`] when `key` has
    /// more than one entry in `dict`, so a resolve that fails takes it back.
    pub(crate) fn get<'d>(&self, dict: &'d Dict, key: &[u8]) -> Option<&'d Object> {
        let found = dict.lookup(key);
        if found.repeated {
            self.note(Tolerance::RepeatedKey);
        }
        found.value
    }

    pub(crate) fn noted(&self) -> Tolerances {
        self.tally.noted.get()
    }

    /// Sets the noted kinds back to `kinds`, recording nothing: the kinds a read that fails
    /// noted are taken back by the read, outside its production, and the chain read and the
    /// rebuild scan record nothing.
    pub(crate) fn restore(&self, kinds: Tolerances) {
        self.tally.noted.set(kinds);
    }

    /// A mark inside a production: the kinds noted now, for [`Self::take_back`], recorded as
    /// [`Event::Mark`]; a refused charge for it is returned at once.
    pub(crate) fn mark(&self) -> Result<Mark, SyntaxError> {
        let number = self.frames.borrow_mut().last_mut().map_or(0, |f| {
            let n = f.marks;
            f.marks = n.saturating_add(1);
            n
        });
        self.record(Event::Mark);
        self.refused()?;
        Ok(Mark {
            kinds: self.noted(),
            admissions: self.admissions(),
            number,
        })
    }

    /// Puts the noted kinds and the job's admissions back to `mark`, recorded as
    /// [`Event::TakeBack`]: a value the taken-back read admitted is read again in full by a
    /// later read of the job, which notes its kinds again.
    pub(crate) fn take_back(&self, mark: Mark, release: impl FnMut(Key)) {
        self.tally.noted.set(mark.kinds);
        self.take_back_admissions(mark.admissions, release);
        self.record(Event::TakeBack(mark.number));
    }

    /// Values the job admitted so far.
    pub(crate) fn admissions(&self) -> usize {
        self.tally.order.borrow().len()
    }

    /// Takes back every admission after the first `since`, with its cost (a take-back to a mark,
    /// or a read that fails; ADR 0046 point 5): those values stay cached, and a later read of
    /// one in the job replays its record. Each key was logged when it was admitted, after the
    /// commit point (no read spans one), so nothing more is logged. `release` gets each key
    /// taken back, in admission order ([`DocState::take_back_admissions`]).
    fn take_back_admissions(&self, since: usize, mut release: impl FnMut(Key)) {
        let mut order = self.tally.order.borrow_mut();
        let mut admitted = self.tally.admitted.borrow_mut();
        let since = since.min(order.len());
        for (key, cost) in order.drain(since..) {
            admitted.remove(&key);
            let total = &self.tally.admitted_total;
            total.set(total.get().saturating_sub(cost));
            release(key);
        }
    }

    /// Charges one object built, then checks the object count and the cancel signal, in that
    /// order: a count over the limit is `LimitExceeded` even with the signal set.
    pub(crate) fn charge_object(&self) -> Result<(), SyntaxError> {
        self.charge_objects(1)
    }

    /// Charges `n` objects built, as `n` calls of [`Self::charge_object`] would (a replay of
    /// merged [`Event::Objects`]): the count only grows, so the last check fails if any does,
    /// with the same error.
    pub(crate) fn charge_objects(&self, n: usize) -> Result<(), SyntaxError> {
        let total = self.tally.objects.get().saturating_add(n);
        self.tally.objects.set(total);
        self.record(Event::Objects(n));
        self.refused()?;
        if total > self.max_objects {
            return Err(SyntaxError::LimitExceeded("objects per job"));
        }
        self.cancel.check()
    }

    /// Bytes lexed so far (tests: proves whether an object was re-parsed).
    #[cfg(test)]
    pub(crate) fn used(&self) -> usize {
        self.tally.used.get()
    }

    /// Objects built so far (tests: the rebuild keeps the chain read's count).
    #[cfg(test)]
    pub(crate) fn objects(&self) -> usize {
        self.tally.objects.get()
    }

    pub(crate) fn charge_one(&self) {
        self.charge(1);
    }

    pub(crate) fn charge(&self, n: usize) {
        self.tally.used.set(self.tally.used.get().saturating_add(n));
        self.record(Event::Lexed(n));
    }

    /// Bytes that may still be charged before `check` fails.
    pub(crate) fn remaining(&self) -> usize {
        self.max.saturating_sub(self.tally.used.get())
    }

    /// The lexing budget, then the cancel signal, then the memory checkpoint (P8): every loop
    /// over input bytes or tokens runs this check, so it is also each input loop's
    /// `checkpoint()` and its cancel check (ADR 0046 point 7). The first that fails decides the
    /// error: a spent budget is `LimitExceeded` even with the signal set.
    pub(crate) fn check(&self) -> Result<(), SyntaxError> {
        self.record(Event::Checked(0));
        self.refused()?;
        if self.tally.used.get() > self.max {
            return Err(SyntaxError::LimitExceeded("bytes lexed per job"));
        }
        self.cancel.check()?;
        mem::checkpoint()
    }
}

/// What is left of the decode budget, `Limits::max_decoded_bytes_per_job` (ADR 0046 point 2;
/// ADR 0049 point 2): every stage's output is charged here before it is allocated (a time bound
/// across many small bombs, not a memory bound). A document holds one, in its state beside the
/// lexing budget's counters, from the chain read on; a restore puts it back to its operation's
/// last commit point with the other counters (ADR 0045 point 4). Until #1242 it is per
/// document: a later job's decodes see an earlier job's charges.
///
/// Neither `Copy` nor `Clone`: a copy charged in place of the original would lose the charge.
///
/// It also holds the job's cancel signal (ADR 0046 point 7; specs/core/cancel.md), which it
/// reports through [`Self::is_cancelled`]: the decoder's checkpoint at each stage (jpdf-filters'
/// `checkpoint`, before the stage reads its cap from the budget) reads it first and, when it
/// is set, ends the decode with nothing charged for that stage.
#[derive(Debug)]
pub struct DecodeBudget {
    remaining: Cell<u64>,
    cancel: Cancel,
}

impl DecodeBudget {
    /// A full budget under `limits`, with no cancel signal (jpdf-filters' own tests and fuzz
    /// target; a document builds its one budget itself).
    pub fn new(limits: &Limits) -> Self {
        Self::with_cancel(limits, Cancel::never())
    }

    /// A full budget under `limits` that checks `cancel` at every stage's checkpoint.
    pub fn with_cancel(limits: &Limits, cancel: Cancel) -> Self {
        Self {
            remaining: Cell::new(limits.max_decoded_bytes_per_job),
            cancel,
        }
    }

    /// Bytes the stages may still produce.
    pub fn remaining(&self) -> u64 {
        self.remaining.get()
    }

    /// Whether the cancel signal is set: a stage's checkpoint, before it reads its cap.
    pub fn is_cancelled(&self) -> bool {
        self.cancel.is_set()
    }

    /// Charges `n` bytes a stage produced, or, for a stage that failed, the bound on what it
    /// produced before failing (specs/core/filters.md, Limits, Per document). Callers keep `n`
    /// within the stage's cap, which is at most [`Self::remaining`]; a larger `n` leaves 0.
    pub fn charge(&self, n: usize) {
        let n = u64::try_from(n).unwrap_or(u64::MAX);
        self.remaining.set(self.remaining.get().saturating_sub(n));
    }

    /// Sets what is left back to `remaining`: a restore to a commit point.
    fn set_remaining(&self, remaining: u64) {
        self.remaining.set(remaining);
    }

    /// The signal every later checkpoint reads.
    fn set_cancel(&mut self, cancel: Cancel) {
        self.cancel = cancel;
    }
}

/// One operation of the engine on a document (ADR 0045 point 3): an `open`, a page's content
/// read, a `resolve` the host asks for. The engine chooses the number; two operations are the
/// same when their numbers are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Operation(u64);

impl Operation {
    pub const fn new(id: u64) -> Self {
        Self(id)
    }
}

/// The counters of `DocState`: every value a restore sets back as a whole, recorded once per
/// commit point (ADR 0045 point 4: a counter written per byte or token adds nothing to the log).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Counters {
    used: usize,
    objects: usize,
    noted: Tolerances,
    kept: u64,
    admitted_total: u64,
    admissions: usize,
    missed: bool,
    loading_objstm: bool,
    /// What the decode budget has left (ADR 0049 point 2).
    decode: u64,
}

/// A cached value with the record of its production (ADR 0046 point 4) and its retained cost,
/// the value's and the record's (point 5). The cache stores nothing else: a value can't be
/// cached without its record.
#[derive(Debug)]
pub(crate) struct Cached {
    value: Value,
    record: Record,
    cost: u64,
}

impl Cached {
    pub(crate) fn new(value: Value, record: Record, cost: u64) -> Self {
        Self {
            value,
            record,
            cost,
        }
    }

    pub(crate) fn value(&self) -> &Value {
        &self.value
    }

    pub(crate) fn record(&self) -> &Record {
        &self.record
    }

    pub(crate) fn cost(&self) -> u64 {
        self.cost
    }
}

/// What a map key of `DocState` held at the commit point, recorded at the key's first write
/// after it: `None` when it held nothing (restore removes the key), else the value (restore puts
/// it back). One entry per distinct key, however often it is written.
#[derive(Debug)]
struct UndoLog {
    spans: BTreeMap<usize, Option<usize>>,
    admitted: BTreeMap<Key, Option<()>>,
}

impl UndoLog {
    const EMPTY: Self = Self {
        spans: BTreeMap::new(),
        admitted: BTreeMap::new(),
    };

    #[cfg(test)]
    fn len(&self) -> usize {
        self.spans.len().saturating_add(self.admitted.len())
    }
}

/// Every value of an `XrefDocument` that a read writes (ADR 0045 point 4). Outside an operation
/// ([`Self::begin`] to [`Self::end`]) writes are not logged and nothing can be restored, as
/// before ADR 0045; inside one, [`Self::restore`] puts every value back to the operation's last
/// commit point: its `begin`, or the last [`Self::commit`] in it.
#[derive(Debug)]
pub(crate) struct DocState {
    budget: LexBudget,
    /// Byte spans (start → end) of the cross-reference sections and trailers `open` read, fixed
    /// when the view is built (empty for a rebuilt view): every outer read's spans are checked
    /// against them as against the tally's (ADR 0046 point 6).
    sections: BTreeMap<usize, usize>,
    /// Values read so far, objects and object streams' tables, each with its record, so a
    /// shared object (a resource dictionary every page points to) is parsed once instead of once
    /// per reference (specs/core/resolve-cache.md). Beside `kept` it holds at most
    /// `Limits::max_retained_bytes_per_document` by [`Cached::cost`], evicting values the
    /// running job hasn't admitted, least recently used first. Not in the undo log (ADR 0046
    /// point 9 (c)): no restore changes what it holds; the values it pins are the tally's
    /// admitted ones, and a restore releases those it takes back.
    cache: ValueCache,
    /// The retained charges no eviction can free (ADR 0046 point 5's non-evictable charges):
    /// what the encrypted open retains ([`crate::XrefDocument`]'s `retain`), until a handler is
    /// attached.
    kept: Cell<u64>,
    /// Whether a read found an in-use entry not holding its object: the used-entry trigger of
    /// the rebuild (ADR 0021 point 2).
    missed: Cell<bool>,
    /// Set while an object stream is read for its table: its `/Length` may not be in an object
    /// stream (§7.5.7).
    loading_objstm: Cell<bool>,
    /// The operation in progress, if any.
    op: Option<Operation>,
    /// The counters at the operation's last commit point.
    at: Cell<Counters>,
    /// The map keys written since that commit point, with what each held then.
    log: RefCell<UndoLog>,
    /// The rebuild scan's continuation while it runs (ADR 0045 point 6): written only at the
    /// scan's commit points, each right before its [`Self::commit`], so no restore changes it
    /// and the undo log needs no entry for it ([`crate::scan::ScanState`]).
    scan: RefCell<Option<ScanState>>,
    /// The page tree walk's continuation while it runs (ADR 0045 point 6): changed only by
    /// [`Self::commit_page_walk`], each write followed by its [`Self::commit`], so no restore
    /// changes it and the undo log needs no entry for it (an answer takes it out that way too);
    /// taken out with no commit point after a final error ([`Self::drop_page_walk`]), which no
    /// rerun follows, and when the operation ends ([`Self::end`]).
    walk: RefCell<Option<PageWalk>>,
}

/// Records, once per key, what `map` holds at `key` before its first write since the commit
/// point. The entry is charged through `jpdf-mem`; a refused charge writes nothing.
fn log_first<K: Ord + Copy, V: Clone>(
    log: &mut BTreeMap<K, Option<V>>,
    map: &BTreeMap<K, V>,
    key: K,
) -> Result<(), SyntaxError> {
    if !log.contains_key(&key) {
        mem::btree_insert(log, key, map.get(&key).cloned())?;
    }
    Ok(())
}

/// Puts every key of `log` back in `map` as it was at the commit point. A key that held nothing
/// is removed; a key still present gets its old value in place. A key removed since the commit
/// point is inserted again, charged: no write of this module's callers removes such a key today
/// (every removal takes back an insert of the same call into an absent key), so this charge is
/// never made; when it is refused the rest is still restored and the first refusal returned.
fn undo<K: Ord, V>(
    map: &mut BTreeMap<K, V>,
    log: BTreeMap<K, Option<V>>,
) -> Result<(), SyntaxError> {
    let mut result = Ok(());
    for (key, old) in log {
        match old {
            None => {
                map.remove(&key);
            }
            Some(value) => {
                if let Some(slot) = map.get_mut(&key) {
                    *slot = value;
                } else if let Err(e) = mem::btree_insert(map, key, value) {
                    result = result.and(Err(e));
                }
            }
        }
    }
    result
}

impl DocState {
    /// A document's state as its view is built: the budget the chain read or the scan charged,
    /// the spans of the sections it read, nothing cached, and the operation `op` in progress (a
    /// view built during one, [`Self::rebuilt`]), whose commit point is this state.
    pub(crate) fn new(
        budget: LexBudget,
        sections: BTreeMap<usize, usize>,
        op: Option<Operation>,
    ) -> Self {
        let state = Self {
            budget,
            sections,
            cache: ValueCache::default(),
            kept: Cell::new(0),
            missed: Cell::new(false),
            loading_objstm: Cell::new(false),
            op,
            at: Cell::new(Counters {
                used: 0,
                objects: 0,
                noted: Tolerances::NONE,
                kept: 0,
                admitted_total: 0,
                admissions: 0,
                missed: false,
                loading_objstm: false,
                decode: 0,
            }),
            log: RefCell::new(UndoLog::EMPTY),
            scan: RefCell::new(None),
            walk: RefCell::new(None),
        };
        state.at.set(state.counters());
        state
    }

    /// What a new view built from this state keeps (the rebuild, ADR 0045 point 6): the budget
    /// with every charge made so far and the kinds noted, and the operation in progress.
    /// Everything else is dropped, the job's admitted values with the cache and the tally's
    /// spans (ADR 0046 point 5).
    pub(crate) fn rebuilt(mut self) -> (LexBudget, Option<Operation>) {
        self.budget.tally.spans.get_mut().clear();
        self.budget.tally.admitted.get_mut().clear();
        self.budget.tally.order.get_mut().clear();
        self.budget.tally.admitted_total.set(0);
        (self.budget, self.op)
    }

    fn counters(&self) -> Counters {
        Counters {
            used: self.budget.tally.used.get(),
            objects: self.budget.tally.objects.get(),
            noted: self.budget.tally.noted.get(),
            kept: self.kept.get(),
            admitted_total: self.budget.tally.admitted_total.get(),
            admissions: self.budget.admissions(),
            missed: self.missed.get(),
            loading_objstm: self.loading_objstm.get(),
            decode: self.budget.decode.remaining(),
        }
    }

    fn set_counters(&self, c: Counters) {
        self.budget.tally.used.set(c.used);
        self.budget.tally.objects.set(c.objects);
        self.budget.tally.noted.set(c.noted);
        self.budget.tally.admitted_total.set(c.admitted_total);
        // Every admission after the commit point is after it in the order too (no take-back
        // reaches back past a read's start), and the log puts the set back. Each value taken
        // out stays cached, evictable again.
        self.release_since(c.admissions);
        self.kept.set(c.kept);
        self.missed.set(c.missed);
        self.loading_objstm.set(c.loading_objstm);
        self.budget.decode.set_remaining(c.decode);
    }

    /// Begins operation `op` (ADR 0045 point 3), a job (ADR 0046 point 1). The same operation
    /// again is its rerun: nothing changes. Another operation in progress is cancelled first
    /// ([`Self::cancel`]). Then the tally is set to zero (ADR 0046 point 9 (b)), and the state
    /// now is the new operation's first commit point.
    pub(crate) fn begin(&mut self, op: Operation) -> Result<(), SyntaxError> {
        if self.op == Some(op) {
            return Ok(());
        }
        let cancelled = self.cancel();
        self.release_since(0);
        self.budget.tally = Tally::zero();
        self.op = Some(op);
        self.commit();
        cancelled
    }

    /// Ends the operation in progress, keeping every write: the log is emptied. Without one,
    /// nothing happens.
    pub(crate) fn end(&mut self) {
        self.op = None;
        *self.log.get_mut() = UndoLog::EMPTY;
        *self.walk.get_mut() = None;
    }

    /// Puts the state back to the last commit point of the operation in progress and ends it
    /// (ADR 0045 point 5). Without one, nothing happens.
    pub(crate) fn cancel(&mut self) -> Result<(), SyntaxError> {
        let restored = self.restore();
        self.end();
        restored
    }

    /// A commit point of the operation in progress (ADR 0045 point 6): the state now is what a
    /// later restore goes back to, and the log is emptied. Without one, nothing happens.
    pub(crate) fn commit(&self) {
        if self.op.is_none() {
            return;
        }
        self.at.set(self.counters());
        *self.log.borrow_mut() = UndoLog::EMPTY;
    }

    /// Puts every value back to the last commit point of the operation in progress (ADR 0045
    /// point 4), which stays in progress, and empties the log. Without one, nothing happens. A
    /// refused charge ([`undo`]) is `LimitExceeded("memory")`.
    pub(crate) fn restore(&self) -> Result<(), SyntaxError> {
        if self.op.is_none() {
            return Ok(());
        }
        self.set_counters(self.at.get());
        let log = std::mem::replace(&mut *self.log.borrow_mut(), UndoLog::EMPTY);
        let spans = undo(&mut self.budget.tally.spans.borrow_mut(), log.spans);
        let admitted = undo(&mut self.budget.tally.admitted.borrow_mut(), log.admitted);
        spans.and(admitted)
    }

    /// The rebuild scan's continuation: `None` before the scan starts
    /// and after it ends.
    pub(crate) fn scan_state(&self) -> RefMut<'_, Option<ScanState>> {
        self.scan.borrow_mut()
    }

    /// What `read` answers from the page tree walk's continuation: `None` when no walk is in
    /// progress.
    pub(crate) fn page_walk<R>(&self, read: impl FnOnce(Option<&PageWalk>) -> R) -> R {
        read(self.walk.borrow().as_ref())
    }

    /// A commit point of the page tree walk (ADR 0045 point 6): `write` changes the
    /// continuation, then the state commits ([`Self::commit`]), so the continuation and every
    /// counter agree. A `write` that fails commits nothing; nothing here puts back what it
    /// changed, so it must leave the continuation as it found it (the walk's does: its only
    /// fallible step, the insert into `seen`, comes before its other changes).
    pub(crate) fn commit_page_walk<E>(
        &self,
        write: impl FnOnce(&mut Option<PageWalk>) -> Result<(), E>,
    ) -> Result<(), E> {
        write(&mut self.walk.borrow_mut())?;
        self.commit();
        Ok(())
    }

    /// Takes the page tree walk's continuation out, with no commit point: the walk answered
    /// something final, so no rerun resumes it.
    pub(crate) fn drop_page_walk(&self) {
        *self.walk.borrow_mut() = None;
    }

    pub(crate) fn budget(&self) -> &LexBudget {
        &self.budget
    }

    /// The signal the budget's checks read from now on ([`LexBudget::set_cancel`]).
    pub(crate) fn set_cancel(&mut self, cancel: Cancel) {
        self.budget.set_cancel(cancel);
    }

    /// The tally's spans: the objects the job's outer reads checked (ADR 0046 point 6).
    pub(crate) fn spans(&self) -> Ref<'_, BTreeMap<usize, usize>> {
        self.budget.tally.spans.borrow()
    }

    /// The spans of the sections and trailers `open` read.
    pub(crate) fn sections(&self) -> &BTreeMap<usize, usize> {
        &self.sections
    }

    /// Records the span `start..end` in the tally, logged; the span the key held before, if any.
    pub(crate) fn insert_span(
        &self,
        start: usize,
        end: usize,
    ) -> Result<Option<usize>, SyntaxError> {
        let mut spans = self.budget.tally.spans.borrow_mut();
        if self.op.is_some() {
            log_first(&mut self.log.borrow_mut().spans, &spans, start)?;
        }
        mem::btree_insert(&mut spans, start, end)
    }

    /// Takes back the span at `start` that the same call's [`Self::insert_span`] added to an
    /// absent key, which logged the key first: nothing more is logged.
    pub(crate) fn take_back_span(&self, start: usize) {
        self.budget.tally.spans.borrow_mut().remove(&start);
    }

    /// The entry cached as `key`, with no change of recency (a peek).
    #[cfg(test)]
    pub(crate) fn cached(&self, key: impl Into<Key>) -> Option<Arc<Cached>> {
        self.cache.get(key.into())
    }

    /// The entry cached as `key` for a read of it: an evictable one becomes the most recently
    /// used.
    pub(crate) fn lookup(&self, key: Key) -> Option<Arc<Cached>> {
        self.cache.lookup(key)
    }

    #[cfg(test)]
    pub(crate) fn is_cached(&self, key: impl Into<Key>) -> bool {
        self.cache.contains(key.into())
    }

    /// Caches `entry` as `key`, which the job admitted ([`Self::admit`]), evicting values it
    /// hasn't admitted, least recently used first, until the cache's costs with it fit in
    /// `max` beside the non-evictable charges ([`ValueCache::insert_pinned`]). Not logged.
    pub(crate) fn cache_admitted(
        &self,
        key: Key,
        entry: &Arc<Cached>,
        max: u64,
    ) -> Result<bool, SyntaxError> {
        self.cache
            .insert_pinned(key, entry, max.saturating_sub(self.kept.get()))
    }

    /// Whether the job admitted `key` (ADR 0046 point 5).
    pub(crate) fn is_admitted(&self, key: impl Into<Key>) -> bool {
        self.budget
            .tally
            .admitted
            .borrow()
            .contains_key(&key.into())
    }

    /// The retained costs of the values the job admitted, added up.
    pub(crate) fn admitted_total(&self) -> u64 {
        self.budget.tally.admitted_total.get()
    }

    /// Admits `key`, whose retained cost is `cost`, in the job: logged, added to the order and
    /// to the total. A refused charge admits nothing.
    pub(crate) fn admit(&self, key: impl Into<Key>, cost: u64) -> Result<(), SyntaxError> {
        let r = key.into();
        let tally = &self.budget.tally;
        let mut order = tally.order.borrow_mut();
        mem::push(&mut order, (r, cost))?;
        let mut admitted = tally.admitted.borrow_mut();
        let logged = match self.op {
            Some(_) => log_first(&mut self.log.borrow_mut().admitted, &admitted, r),
            None => Ok(()),
        };
        if let Err(e) = logged.and_then(|()| mem::btree_insert(&mut admitted, r, ()).map(drop)) {
            order.pop();
            return Err(e);
        }
        tally
            .admitted_total
            .set(tally.admitted_total.get().saturating_add(cost));
        self.cache.pin(r);
        Ok(())
    }

    /// Takes back every admission after the first `since` ([`LexBudget::take_back_admissions`]);
    /// each value stays cached, evictable again.
    pub(crate) fn take_back_admissions(&self, since: usize) {
        self.budget
            .take_back_admissions(since, |key| self.cache.release(key));
    }

    /// Puts the noted kinds and the job's admissions back to `mark` ([`LexBudget::take_back`]);
    /// each value taken back stays cached, evictable again.
    pub(crate) fn take_back(&self, mark: Mark) {
        self.budget.take_back(mark, |key| self.cache.release(key));
    }

    /// Takes the admission order back to its first `since` entries outside a read (a restore,
    /// the next job's `begin`), releasing each value taken out, in admission order.
    fn release_since(&self, since: usize) {
        let mut order = self.budget.tally.order.borrow_mut();
        let since = since.min(order.len());
        for (key, _) in order.drain(since..) {
            self.cache.release(key);
        }
    }

    /// Empties the cache (objects and tables) and the job's admitted values and sets `retained` and its
    /// kept part to 0 (a handler attached, ADR 0022 point 7). An operation in progress is ended
    /// first ([`Self::end`]), so the clear is never logged and no restore can reach back past
    /// it; the encrypted open, its one caller, has none in progress (an `EncryptedDocument`
    /// begins none).
    pub(crate) fn clear_caches(&mut self) {
        self.end();
        self.cache.clear();
        self.budget.tally.admitted.get_mut().clear();
        self.budget.tally.order.get_mut().clear();
        self.budget.tally.admitted_total.set(0);
        self.kept.set(0);
    }

    /// Bytes charged to `Limits::max_retained_bytes_per_document`: the cache's costs and the
    /// non-evictable charges.
    pub(crate) fn retained(&self) -> u64 {
        self.cache.total().saturating_add(self.kept.get())
    }

    pub(crate) fn kept(&self) -> u64 {
        self.kept.get()
    }

    /// Adds `cost` to the non-evictable charges, then evicts values the job hasn't admitted,
    /// least recently used first, until the cache fits beside them under `max`.
    pub(crate) fn keep(&self, cost: u64, max: u64) {
        let kept = self.kept.get().saturating_add(cost);
        self.kept.set(kept);
        self.cache.evict_to(max.saturating_sub(kept));
    }

    pub(crate) fn missed(&self) -> bool {
        self.missed.get()
    }

    pub(crate) fn set_missed(&self, missed: bool) {
        self.missed.set(missed);
    }

    pub(crate) fn loading_objstm(&self) -> bool {
        self.loading_objstm.get()
    }

    /// Sets the object-stream load flag; its value before.
    pub(crate) fn replace_loading_objstm(&self, loading: bool) -> bool {
        self.loading_objstm.replace(loading)
    }

    /// Objects cached (tests).
    #[cfg(test)]
    pub(crate) fn cache_len(&self) -> usize {
        self.cache.len()
    }

    /// The values the job hasn't admitted, least recently used first (tests).
    #[cfg(test)]
    pub(crate) fn evictable(&self) -> Vec<Key> {
        self.cache.evictable()
    }

    /// Log entries held (tests: one per distinct key).
    #[cfg(test)]
    pub(crate) fn log_len(&self) -> usize {
        self.log.borrow().len()
    }
}
