//! `DocState`: every value a read of an `XrefDocument` can write, behind an undo log with commit
//! points (ADR 0045 points 3 to 5; docs/PRINCIPLES.md P30; specs/core/doc-state.md). This module
//! holds every `Cell` and `RefCell` of the reader: the lexing budget's counters, the spans, the
//! object cache, the object-stream tables, `retained`, the missed-entry flag and the
//! object-stream load flag, and the decode budget's counter (ADR 0049 point 2), a public type
//! that jpdf-filters charges through `DecodeBudget::charge`, held in the lexing budget and
//! restored with the other counters. Their fields are private here, and every write that a
//! restore must undo goes through a method of this module that logs it first.

use std::cell::{Cell, Ref, RefCell};
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::Limits;
use crate::cancel::Cancel;
use crate::error::SyntaxError;
use crate::mem;
use crate::object::{Dict, ObjRef, Object};
use crate::objstm::Table;
use crate::recovery::{Tolerance, Tolerances};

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
}

/// The per-job counters and tolerance kinds of the job in progress (ADR 0046 points 3 and 9
/// (b); specs/core/job-tally.md). Zero when the budget is built, at the start of the read that
/// opens the document (its first job's start), and at every later [`DocState::begin`] of
/// another job; commit points don't reset it. Outside any job (no operation begun since the last `end`) it keeps counting
/// from where the last job left it, as the per-document budget did.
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
}

impl Tally {
    const fn zero() -> Self {
        Self {
            used: Cell::new(0),
            objects: Cell::new(0),
            noted: Cell::new(Tolerances::NONE),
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
        }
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

    pub(crate) fn note(&self, kind: Tolerance) {
        self.tally.noted.set(self.tally.noted.get().with(kind));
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

    /// Sets the noted kinds back to `kinds`: a resolve that fails takes back what it noted.
    pub(crate) fn restore(&self, kinds: Tolerances) {
        self.tally.noted.set(kinds);
    }

    /// Charges one object built, then checks the object count and the cancel signal, in that
    /// order: a count over the limit is `LimitExceeded` even with the signal set.
    pub(crate) fn charge_object(&self) -> Result<(), SyntaxError> {
        let n = self.tally.objects.get().saturating_add(1);
        self.tally.objects.set(n);
        if n > self.max_objects {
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
    retained: u64,
    missed: bool,
    loading_objstm: bool,
    /// What the decode budget has left (ADR 0049 point 2).
    decode: u64,
}

/// What a map key of `DocState` held at the commit point, recorded at the key's first write
/// after it: `None` when it held nothing (restore removes the key), else the value (restore puts
/// it back). One entry per distinct key, however often it is written.
#[derive(Debug)]
struct UndoLog {
    spans: BTreeMap<usize, Option<usize>>,
    cache: BTreeMap<ObjRef, Option<Arc<Object>>>,
    tables: BTreeMap<u32, Option<Arc<Table>>>,
}

impl UndoLog {
    const EMPTY: Self = Self {
        spans: BTreeMap::new(),
        cache: BTreeMap::new(),
        tables: BTreeMap::new(),
    };

    #[cfg(test)]
    fn len(&self) -> usize {
        self.spans
            .len()
            .saturating_add(self.cache.len())
            .saturating_add(self.tables.len())
    }
}

/// Every value of an `XrefDocument` that a read writes (ADR 0045 point 4). Outside an operation
/// ([`Self::begin`] to [`Self::end`]) writes are not logged and nothing can be restored, as
/// before ADR 0045; inside one, [`Self::restore`] puts every value back to the operation's last
/// commit point: its `begin`, or the last [`Self::commit`] in it.
#[derive(Debug)]
pub(crate) struct DocState {
    budget: LexBudget,
    /// Byte spans (start → end) of xref sections and indirect objects parsed so far. Objects in a well-formed
    /// file never overlap (ISO 32000-2 §7.3.10, §7.5.3); hostile files overlap them so that
    /// many references re-parse the same expensive bytes. Rejecting overlap keeps total object
    /// parsing to about one pass over the file.
    spans: RefCell<BTreeMap<usize, usize>>,
    /// Objects parsed so far, so a shared object (a resource dictionary every page points to)
    /// is parsed once instead of once per reference. Holds at most
    /// `Limits::max_retained_bytes_per_document` by `retained_cost`; an object that doesn't
    /// fit isn't cached and is re-parsed (and charged to the lexing budget) on every resolve.
    cache: RefCell<BTreeMap<ObjRef, Arc<Object>>>,
    /// The offset tables of the object streams read so far, by the stream's object number,
    /// charged to `retained` as the cache is ([`Table::retained_cost`]); a table that doesn't
    /// fit is read again on every compressed resolve.
    tables: RefCell<BTreeMap<u32, Arc<Table>>>,
    /// Bytes charged to `Limits::max_retained_bytes_per_document`: the cache, the tables and
    /// what the encrypted open retains.
    retained: Cell<u64>,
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
        spans: BTreeMap<usize, usize>,
        op: Option<Operation>,
    ) -> Self {
        let state = Self {
            budget,
            spans: RefCell::new(spans),
            cache: RefCell::new(BTreeMap::new()),
            tables: RefCell::new(BTreeMap::new()),
            retained: Cell::new(0),
            missed: Cell::new(false),
            loading_objstm: Cell::new(false),
            op,
            at: Cell::new(Counters {
                used: 0,
                objects: 0,
                noted: Tolerances::NONE,
                retained: 0,
                missed: false,
                loading_objstm: false,
                decode: 0,
            }),
            log: RefCell::new(UndoLog::EMPTY),
        };
        state.at.set(state.counters());
        state
    }

    /// What a new view built from this state keeps (the rebuild, ADR 0045 point 6): the budget
    /// with every charge made so far, and the operation in progress. Everything else is dropped.
    pub(crate) fn rebuilt(self) -> (LexBudget, Option<Operation>) {
        (self.budget, self.op)
    }

    fn counters(&self) -> Counters {
        Counters {
            used: self.budget.tally.used.get(),
            objects: self.budget.tally.objects.get(),
            noted: self.budget.tally.noted.get(),
            retained: self.retained.get(),
            missed: self.missed.get(),
            loading_objstm: self.loading_objstm.get(),
            decode: self.budget.decode.remaining(),
        }
    }

    fn set_counters(&self, c: Counters) {
        self.budget.tally.used.set(c.used);
        self.budget.tally.objects.set(c.objects);
        self.budget.tally.noted.set(c.noted);
        self.retained.set(c.retained);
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
        let spans = undo(&mut self.spans.borrow_mut(), log.spans);
        let cache = undo(&mut self.cache.borrow_mut(), log.cache);
        let tables = undo(&mut self.tables.borrow_mut(), log.tables);
        spans.and(cache).and(tables)
    }

    pub(crate) fn budget(&self) -> &LexBudget {
        &self.budget
    }

    /// The signal the budget's checks read from now on ([`LexBudget::set_cancel`]).
    pub(crate) fn set_cancel(&mut self, cancel: Cancel) {
        self.budget.set_cancel(cancel);
    }

    pub(crate) fn spans(&self) -> Ref<'_, BTreeMap<usize, usize>> {
        self.spans.borrow()
    }

    /// Records the span `start..end`, logged; the span the key held before, if any.
    pub(crate) fn insert_span(
        &self,
        start: usize,
        end: usize,
    ) -> Result<Option<usize>, SyntaxError> {
        let mut spans = self.spans.borrow_mut();
        if self.op.is_some() {
            log_first(&mut self.log.borrow_mut().spans, &spans, start)?;
        }
        mem::btree_insert(&mut spans, start, end)
    }

    /// Takes back the span at `start` that the same call's [`Self::insert_span`] added to an
    /// absent key, which logged the key first: nothing more is logged.
    pub(crate) fn take_back_span(&self, start: usize) {
        self.spans.borrow_mut().remove(&start);
    }

    pub(crate) fn cached(&self, r: ObjRef) -> Option<Arc<Object>> {
        self.cache.borrow().get(&r).map(Arc::clone)
    }

    pub(crate) fn is_cached(&self, r: ObjRef) -> bool {
        self.cache.borrow().contains_key(&r)
    }

    /// Caches `value` as `r`, logged.
    pub(crate) fn cache_object(&self, r: ObjRef, value: &Arc<Object>) -> Result<(), SyntaxError> {
        let mut cache = self.cache.borrow_mut();
        if self.op.is_some() {
            log_first(&mut self.log.borrow_mut().cache, &cache, r)?;
        }
        mem::btree_insert(&mut cache, r, Arc::clone(value)).map(|_| ())
    }

    pub(crate) fn table(&self, stream: u32) -> Option<Arc<Table>> {
        self.tables.borrow().get(&stream).map(Arc::clone)
    }

    /// Caches `table` as the offset table of object stream `stream`, logged.
    pub(crate) fn cache_table(&self, stream: u32, table: &Arc<Table>) -> Result<(), SyntaxError> {
        let mut tables = self.tables.borrow_mut();
        if self.op.is_some() {
            log_first(&mut self.log.borrow_mut().tables, &tables, stream)?;
        }
        mem::btree_insert(&mut tables, stream, Arc::clone(table)).map(|_| ())
    }

    /// Takes back the table of `stream` that the same call's [`Self::cache_table`] added to an
    /// absent key, which logged the key first: nothing more is logged.
    pub(crate) fn take_back_table(&self, stream: u32) {
        self.tables.borrow_mut().remove(&stream);
    }

    /// Empties the cache and the tables and sets `retained` to 0 (a handler attached, ADR 0022
    /// point 7). An operation in progress is ended first ([`Self::end`]), so the clear is never
    /// logged and no restore can reach back past it; the encrypted open, its one caller, has
    /// none in progress (an `EncryptedDocument` begins none).
    pub(crate) fn clear_caches(&mut self) {
        self.end();
        self.cache.get_mut().clear();
        self.tables.get_mut().clear();
        self.retained.set(0);
    }

    pub(crate) fn retained(&self) -> u64 {
        self.retained.get()
    }

    pub(crate) fn set_retained(&self, bytes: u64) {
        self.retained.set(bytes);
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
        self.cache.borrow().len()
    }

    /// Log entries held (tests: one per distinct key).
    #[cfg(test)]
    pub(crate) fn log_len(&self) -> usize {
        self.log.borrow().len()
    }
}
