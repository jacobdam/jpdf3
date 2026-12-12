//! `DocState` and its undo log (ADR 0045 task 3, #1155; specs/core/doc-state.md, Tests): a
//! restore after each kind of write puts the state back to the last commit point, and the
//! operation methods (`begin`, `end`, `cancel`, `commit`) set that point.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};

use crate::doc_state::{Cached, DocState, Key, LexBudget, Operation, Record, Value};
use crate::object::{ObjRef, Object};
use crate::objstm_tests::{USUAL, objstm};
use crate::recovery::{Recovery, Tolerance};
use crate::{Limits, SyntaxError, XrefDocument};

const OPEN: Operation = Operation::new(1);
const PAGE: Operation = Operation::new(2);
const MEMORY: SyntaxError = SyntaxError::LimitExceeded("memory");

pub(crate) fn obj(num: u32) -> ObjRef {
    ObjRef { num, generation: 0 }
}

/// A file with objects 1.. (`bodies`) in one classic xref section, `/Root 1 0 R`. With `miss`,
/// the table lists object 2's offset for that object, so its read misses (the used-entry
/// trigger).
pub(crate) fn file(bodies: &[&[u8]], miss: Option<u32>) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (num, body) in (1..).zip(bodies) {
        offsets.push(out.len());
        out.extend(format!("{num} 0 obj\n").as_bytes());
        out.extend(*body);
        out.extend(b"\nendobj\n");
    }
    if let Some(n) = miss {
        let wrong = offsets.get(1).copied().unwrap_or(0);
        let at = usize::try_from(n).unwrap_or(0).saturating_sub(1);
        if let Some(o) = offsets.get_mut(at) {
            *o = wrong;
        }
    }
    let xref_at = out.len();
    let size = offsets.len().saturating_add(1);
    out.extend(format!("xref\n0 {size}\n0000000000 65535 f\r\n").as_bytes());
    for o in &offsets {
        out.extend(format!("{o:010} 00000 n\r\n").as_bytes());
    }
    out.extend(
        format!("trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n")
            .as_bytes(),
    );
    out
}

/// Objects 1 to 4: the catalog, a dictionary naming 1, an array, a name with a stray `#` (the
/// `NameEscape` tolerance).
pub(crate) fn four() -> Vec<u8> {
    file(
        &[
            b"<< /Type /Catalog >>",
            b"<< /Up 1 0 R >>",
            b"[1 2 3]",
            b"/A#zz",
        ],
        None,
    )
}

/// Everything a restore puts back that a test can see from outside `DocState`.
#[derive(Debug, PartialEq)]
pub(crate) struct Seen {
    pub(crate) used: usize,
    pub(crate) objects: usize,
    pub(crate) recovery: Recovery,
    /// The non-evictable retained charges, restored (the cache's own costs are not: ADR 0046
    /// point 9 (c)).
    pub(crate) kept: u64,
    /// The job's admitted total and its number of admissions.
    pub(crate) admitted: (u64, usize),
    pub(crate) spans: BTreeMap<usize, usize>,
    pub(crate) missed: bool,
    pub(crate) loading_objstm: bool,
}

pub(crate) fn seen(doc: &XrefDocument) -> Seen {
    let s = doc.state();
    Seen {
        used: s.budget().used(),
        objects: s.budget().objects(),
        recovery: doc.recovery(),
        kept: s.kept(),
        admitted: (s.admitted_total(), s.budget().admissions()),
        spans: s.spans().clone(),
        missed: s.missed(),
        loading_objstm: s.loading_objstm(),
    }
}

/// The cache entry of object stream 1's offset table in `doc`, read by resolving its object 4.
fn table_of(doc: &XrefDocument) -> Arc<Cached> {
    doc.resolve(obj(4)).expect("resolves");
    doc.state().cached(Key::Table(1)).expect("cached")
}

fn parse(data: &[u8]) -> XrefDocument {
    XrefDocument::parse(data, &Limits::default(), crate::nd()).expect("opens")
}

/// Each kind of write a resolve makes to `DocState` (bytes lexed, objects built, a span, an
/// admission, a noted tolerance, the missed-entry flag) is undone by a restore, which leaves the
/// operation in progress; the rerun then makes the same writes as the first run. The values the
/// run cached stay cached, unadmitted (ADR 0046 point 9 (c)), so the rerun replays them: it
/// charges the job what the first run charged, and allocates no more than it.
#[test]
fn a_restore_undoes_each_kind_of_write_and_the_rerun_charges_the_same() {
    let data = file(
        &[b"<< /Type /Catalog >>", b"[1 2 3]", b"/A#zz", b"null"],
        Some(4),
    );
    let mut doc = parse(&data);
    doc.begin(OPEN).unwrap();
    let start = seen(&doc);
    let run = |doc: &XrefDocument| {
        let before = crate::mem::charges();
        let got: Vec<_> = (1..=4).map(|n| doc.resolve(obj(n))).collect();
        assert!(got[..3].iter().all(Result::is_ok), "{got:?}");
        assert!(matches!(got[3], Err(SyntaxError::Malformed { .. })));
        (seen(doc), crate::mem::charges() - before)
    };
    let (first, first_charges) = run(&doc);
    // Every kind changed.
    assert!(first.used > start.used && first.objects > start.objects);
    assert_eq!(
        first.recovery.tolerances().with(Tolerance::NameEscape),
        first.recovery.tolerances()
    );
    assert_ne!(first.recovery, start.recovery);
    assert_eq!((start.admitted.1, first.admitted.1), (0, 3));
    assert_eq!(first.admitted.0, doc.retained_bytes());
    assert_eq!(first.spans.len(), start.spans.len() + 3);
    assert!(!start.missed && first.missed);
    doc.restore().unwrap();
    assert_eq!(seen(&doc), start);
    assert_eq!(doc.state().log_len(), 0);
    let cached = [obj(1), obj(2), obj(3)].map(Key::from);
    assert_eq!(doc.state().evictable(), cached, "kept, in admission order");
    assert_eq!(doc.retained_bytes(), first.admitted.0);
    // Still in progress: the rerun's writes are logged and restored again.
    let (again, charges) = run(&doc);
    assert_eq!(again, first);
    assert!(charges <= first_charges, "{charges} > {first_charges}");
    doc.restore().unwrap();
    assert_eq!(seen(&doc), start);
}

/// `retain` (the encrypted open's charge) is a counter write: restored with the others.
#[test]
fn a_restore_undoes_a_retained_charge() {
    let data = four();
    let mut doc = parse(&data);
    doc.begin(OPEN).unwrap();
    doc.retain(40).unwrap();
    assert_eq!(doc.retained_bytes(), 40);
    doc.restore().unwrap();
    assert_eq!(doc.retained_bytes(), 0);
}

/// The object-stream table a compressed resolve caches and admits, with the object and the
/// object stream's span: a restore takes back both admissions and the span, and leaves both
/// values cached, evictable (ADR 0046 point 9 (c)).
#[test]
fn a_restore_takes_back_an_object_stream_tables_admission() {
    let (dict, body) = objstm(&USUAL);
    let data = crate::objstm_tests::file(&dict, &body, "null", &[(4, 1, 0), (5, 1, 1), (6, 1, 2)]);
    let mut doc = parse(&data);
    doc.begin(OPEN).unwrap();
    let start = seen(&doc);
    assert_eq!(doc.objstm_cost(1), None);
    doc.resolve(obj(5)).unwrap();
    assert!(doc.objstm_cost(1).is_some());
    assert_eq!(
        doc.state().log_len(),
        3,
        "the object's admission, the table's admission, the stream's span"
    );
    doc.restore().unwrap();
    assert!(doc.objstm_cost(1).is_some());
    assert_eq!(doc.state().evictable(), [Key::Table(1), Key::from(obj(5))]);
    assert_eq!(seen(&doc), start);
}

/// A span written again at the same start (an object re-read) gets its commit-point end back,
/// not removed: the log keeps the value the key held then. The spans are the job's (ADR 0046
/// point 6), so the span is written after `begin`, then committed.
#[test]
fn a_restore_puts_back_a_value_held_at_the_commit_point() {
    let mut state = state();
    state.begin(OPEN).unwrap();
    state.insert_span(10, 20).unwrap();
    state.commit();
    assert_eq!(state.insert_span(10, 30).unwrap(), Some(20));
    state.insert_span(10, 40).unwrap();
    assert_eq!(state.log_len(), 1);
    state.restore().unwrap();
    assert_eq!(state.spans().get(&10), Some(&20));
    assert_eq!(state.spans().len(), 1);
}

/// A key inserted and taken back, however often, stays one log entry that keeps no value (a
/// failed read takes its span back out); a restore leaves it absent. A compressed `/Length`
/// reads its object stream's table through `read(key)`, which caches and admits it as the value
/// it is, while the length's own read records no span.
#[test]
fn a_key_written_many_times_is_one_entry() {
    let (dict, body) = objstm(&[(4, "3"), (5, "(x)")]);
    let stream = "<< /Length 4 0 R >>\nstream\nabc\nendstream";
    let data = crate::objstm_tests::file(&dict, &body, stream, &[(4, 1, 0), (5, 1, 1)]);
    let mut doc = parse(&data);
    doc.begin(OPEN).unwrap();
    doc.resolve(obj(2)).unwrap();
    assert!(doc.state().is_admitted(Key::Table(1)));
    // Object 2's span and admission, and the table's admission (the cache is not logged).
    let entries = doc.state().log_len();
    assert_eq!(entries, 3);
    assert!(!doc.state().spans().contains_key(&7));
    for _ in 0..3 {
        assert_eq!(doc.state().insert_span(7, 8).unwrap(), None);
        doc.state().take_back_span(7);
    }
    assert_eq!(doc.state().log_len(), entries + 1);
    doc.state().insert_span(7, 8).unwrap();
    doc.restore().unwrap();
    assert!(!doc.state().spans().contains_key(&7) && !doc.state().is_admitted(Key::Table(1)));
    assert!(doc.state().is_cached(Key::Table(1)));
}

/// The object-stream load flag is a counter: restored to its commit-point value.
#[test]
fn a_restore_undoes_the_load_flag() {
    let mut state = state();
    state.begin(OPEN).unwrap();
    assert!(!state.replace_loading_objstm(true));
    state.restore().unwrap();
    assert!(!state.loading_objstm());
}

/// A commit point keeps the writes before it: a restore goes back to it, not to `begin`.
#[test]
fn a_commit_point_keeps_the_writes_before_it() {
    let data = four();
    let mut doc = parse(&data);
    doc.begin(OPEN).unwrap();
    doc.resolve(obj(2)).unwrap();
    doc.commit();
    assert_eq!(doc.state().log_len(), 0);
    let committed = seen(&doc);
    doc.resolve(obj(3)).unwrap();
    doc.resolve(obj(4)).unwrap();
    doc.restore().unwrap();
    assert_eq!(seen(&doc), committed);
    assert_eq!(committed.admitted.1, 1);
}

/// `end` keeps every write and empties the log; a restore after it changes nothing.
#[test]
fn end_keeps_the_writes() {
    let data = four();
    let mut doc = parse(&data);
    doc.begin(OPEN).unwrap();
    doc.resolve(obj(3)).unwrap();
    doc.end();
    assert_eq!(doc.state().log_len(), 0);
    let ended = seen(&doc);
    doc.restore().unwrap();
    doc.resolve(obj(4)).unwrap();
    assert_eq!(doc.state().log_len(), 0, "no operation: nothing logged");
    let after = seen(&doc);
    doc.restore().unwrap();
    assert_eq!(seen(&doc), after);
    assert_ne!(after, ended);
}

/// `cancel` restores and ends: later writes are not logged.
#[test]
fn cancel_restores_and_ends() {
    let data = four();
    let mut doc = parse(&data);
    // `begin` sets the tally to zero (ADR 0046 point 9 (b)), so the commit point is the state
    // after it, not the parse's.
    doc.begin(PAGE).unwrap();
    let start = seen(&doc);
    doc.resolve(obj(3)).unwrap();
    doc.cancel().unwrap();
    assert_eq!(seen(&doc), start);
    doc.resolve(obj(3)).unwrap();
    assert_eq!(doc.state().log_len(), 0);
}

/// `begin` with the operation in progress is its rerun (nothing changes); with another one in
/// progress, that one is cancelled first.
#[test]
fn begin_reruns_the_same_operation_and_cancels_another() {
    let data = four();
    let mut doc = parse(&data);
    // `begin` sets the tally to zero (ADR 0046 point 9 (b)), so the commit point is the state
    // after it, not the parse's.
    doc.begin(PAGE).unwrap();
    let start = seen(&doc);
    doc.resolve(obj(3)).unwrap();
    let written = seen(&doc);
    doc.begin(PAGE).unwrap();
    assert_eq!(seen(&doc), written);
    assert_eq!(
        doc.state().log_len(),
        2,
        "the span and the admission stay logged (the cache is not logged)"
    );
    doc.restore().unwrap();
    assert_eq!(seen(&doc), start);
    doc.resolve(obj(3)).unwrap();
    doc.begin(OPEN).unwrap();
    assert_eq!(seen(&doc), start, "PAGE cancelled");
    doc.resolve(obj(2)).unwrap();
    doc.restore().unwrap();
    assert_eq!(seen(&doc), start, "OPEN began at the cancelled state");
}

/// Without an operation in progress nothing is logged and nothing more is charged, so reads
/// charge as before ADR 0045 task 3; with one, each distinct key adds one charge.
#[test]
fn only_an_operation_logs_and_charges_its_log() {
    let data = four();
    let charges = |op: bool| {
        let mut doc = parse(&data);
        if op {
            doc.begin(OPEN).unwrap();
        }
        let before = crate::mem::charges();
        for n in [2, 3, 2, 3] {
            doc.resolve(obj(n)).unwrap();
        }
        doc.restore().unwrap();
        (crate::mem::charges() - before, doc.state().log_len())
    };
    let (plain, plain_log) = charges(false);
    assert_eq!(plain_log, 0);
    let (logged, _) = charges(true);
    // Objects 2 and 3: a span and an admission each (the cache is not logged).
    assert_eq!(logged, plain + 4);
}

/// A gauge that refuses exactly its `refuse`-th read (0-based), as `mem_tests`'s `Fake` does.
struct RefuseOne {
    reads: AtomicUsize,
    refuse: AtomicUsize,
}

impl Gauge for RefuseOne {
    fn counted(&self) -> usize {
        if self.reads.fetch_add(1, SeqCst) == self.refuse.load(SeqCst) {
            usize::MAX
        } else {
            0
        }
    }

    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN.saturating_add(usize::MAX / 2)
    }
}

fn refusing() -> &'static RefuseOne {
    let gauge: &'static RefuseOne = Box::leak(Box::new(RefuseOne {
        reads: AtomicUsize::new(0),
        refuse: AtomicUsize::new(usize::MAX),
    }));
    crate::mem::meter()
        .install(gauge)
        .expect("one gauge per test thread");
    gauge
}

fn refuse(gauge: &RefuseOne, k: usize) {
    gauge.reads.store(0, SeqCst);
    gauge.refuse.store(k, SeqCst);
}

fn state() -> DocState {
    DocState::new(
        LexBudget::new(100, &Limits::default()),
        BTreeMap::new(),
        None,
    )
}

/// The log entry is charged before the write: refused, the write is refused and nothing
/// changes (read 0); the map's own charge refused after the entry (read 1) writes nothing
/// either, and a restore leaves the map as it was. The value cache is not logged (ADR 0046
/// point 9 (c)): its one charge, the map's, refused caches nothing for an object or a table
/// and logs nothing.
#[test]
fn a_refused_log_charge_refuses_the_write() {
    let gauge = refusing();
    let value = null_entry();
    let table = || {
        let (dict, body) = objstm(&USUAL);
        let data = crate::objstm_tests::file(&dict, &body, "null", &[(4, 1, 0)]);
        let doc = parse(&data);
        table_of(&doc)
    };
    let t = table();
    for k in [0, 1] {
        let mut s = state();
        s.begin(OPEN).unwrap();
        refuse(gauge, k);
        assert_eq!(s.insert_span(1, 2), Err(MEMORY), "{k}");
        refuse(gauge, 0);
        assert_eq!(
            s.cache_admitted(Key::from(obj(1)), &value, u64::MAX),
            Err(MEMORY)
        );
        refuse(gauge, 0);
        let refused = s.cache_admitted(Key::Table(1), &t, u64::MAX);
        assert_eq!(refused, Err(MEMORY));
        refuse(gauge, usize::MAX);
        let none = |s: &DocState| {
            s.spans().is_empty() && !s.is_cached(obj(1)) && !s.is_cached(Key::Table(1))
        };
        assert!(none(&s));
        assert_eq!(s.log_len(), k);
        s.restore().unwrap();
        assert!(none(&s));
        // No operation: the map's charge is the first read.
        s.end();
        refuse(gauge, 0);
        assert_eq!(s.insert_span(1, 2), Err(MEMORY));
        refuse(gauge, usize::MAX);
        assert_eq!(s.insert_span(1, 2), Ok(None));
    }
}

/// Attaching a handler empties the caches and ends the operation in progress, so no restore
/// reaches back past the clear.
#[test]
fn clearing_the_caches_ends_the_operation() {
    let mut state = state();
    state.begin(OPEN).unwrap();
    state.admit(obj(1), 0).unwrap();
    state
        .cache_admitted(Key::from(obj(1)), &null_entry(), u64::MAX)
        .unwrap();
    state.keep(7, u64::MAX);
    state.clear_caches();
    assert_eq!(
        (state.cache_len(), state.retained(), state.log_len()),
        (0, 0, 0)
    );
    assert!(!state.is_admitted(obj(1)));
    state.admit(obj(2), 0).unwrap();
    state
        .cache_admitted(Key::from(obj(2)), &null_entry(), u64::MAX)
        .unwrap();
    state.restore().unwrap();
    assert!(state.is_cached(obj(2)) && state.is_admitted(obj(2)));
}

/// The used-entry rebuild keeps the operation in progress, with the rebuilt view's state as a
/// commit point (ADR 0045 point 6): a restore after it goes back to the rebuilt view, not past
/// the decision.
#[test]
fn the_used_entry_rebuild_is_a_commit_point() {
    let data = file(&[b"<< /Type /Catalog >>", b"[1 2 3]", b"null"], Some(3));
    let mut doc = parse(&data);
    doc.begin(OPEN).unwrap();
    assert!(doc.resolve(obj(3)).is_err());
    assert!(doc.missed_entry());
    let rebuilt = doc.rebuild_used_entry().unwrap().expect("a root");
    assert!(rebuilt.recovery().rebuild().is_some());
    let decided = seen(&rebuilt);
    assert_eq!(rebuilt.state().log_len(), 0);
    rebuilt.resolve(obj(2)).unwrap();
    assert_ne!(seen(&rebuilt), decided);
    rebuilt.restore().unwrap();
    assert_eq!(seen(&rebuilt), decided);
}

/// A key the commit point held and a write removed (no reader does this today, spec item 5)
/// is inserted again by the restore, charged; refused, the rest is still restored and the
/// refusal returned, and a `begin` that cancels such an operation returns it after beginning.
#[test]
fn a_restore_inserts_a_removed_key_again() {
    let gauge = refusing();
    let removed = || {
        let mut s = state();
        s.begin(OPEN).unwrap();
        s.insert_span(10, 20).unwrap();
        s.commit();
        assert_eq!(s.insert_span(10, 30).unwrap(), Some(20));
        s.take_back_span(10);
        s.insert_span(50, 60).unwrap();
        s
    };
    let s = removed();
    let before = crate::mem::charges();
    s.restore().unwrap();
    assert_eq!(crate::mem::charges() - before, 1);
    assert_eq!(*s.spans(), BTreeMap::from([(10, 20)]));
    let s = removed();
    refuse(gauge, 0);
    assert_eq!(s.restore(), Err(MEMORY));
    refuse(gauge, usize::MAX);
    assert!(s.spans().is_empty(), "50 still taken out");
    let mut s = removed();
    refuse(gauge, 0);
    assert_eq!(s.begin(PAGE), Err(MEMORY));
    refuse(gauge, usize::MAX);
    s.insert_span(70, 80).unwrap();
    assert_eq!(s.log_len(), 1, "PAGE in progress");
}

/// `begin` makes the state at that moment the commit point, counters included: writes made
/// before it with no operation in progress, or between an `end` and the next `begin`, are kept
/// by a restore.
#[test]
fn begin_is_the_commit_point_after_earlier_writes() {
    let data = four();
    let mut doc = parse(&data);
    doc.resolve(obj(3)).unwrap();
    doc.retain(5).unwrap();
    doc.begin(PAGE).unwrap();
    let begun = seen(&doc);
    assert_eq!((begun.kept, begun.admitted), (5, (0, 0)));
    doc.resolve(obj(4)).unwrap();
    doc.retain(7).unwrap();
    doc.restore().unwrap();
    assert_eq!(seen(&doc), begun);
    // Between an `end` and the next `begin`.
    doc.resolve(obj(2)).unwrap();
    doc.end();
    doc.resolve(obj(4)).unwrap();
    doc.begin(OPEN).unwrap();
    let again = seen(&doc);
    assert_eq!((again.admitted, doc.state().cache_len()), ((0, 0), 3));
    doc.resolve(obj(1)).unwrap();
    doc.restore().unwrap();
    assert_eq!(seen(&doc), again);
    // A `begin` that cancels another operation: the cancelled state, with the writes before the
    // first operation, is the new commit point.
    doc.resolve(obj(1)).unwrap();
    doc.begin(PAGE).unwrap();
    assert_eq!(seen(&doc), again);
    doc.resolve(obj(1)).unwrap();
    doc.restore().unwrap();
    assert_eq!(seen(&doc), again);
}

/// A cache entry holding the null object with an empty record.
fn null_entry() -> Arc<Cached> {
    Arc::new(Cached::new(
        Value::Object(Arc::new(Object::Null)),
        Record::default(),
        0,
    ))
}
