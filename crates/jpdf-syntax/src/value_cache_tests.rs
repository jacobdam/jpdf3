//! Eviction in recency order and the caches out of the undo log (ADR 0046 task 2 part 3, #1239;
//! specs/core/resolve-cache.md items 3 and 8, Tests): the retained cap's boundary rows of the
//! ADR's Verification, a value too large to admit, a hit whose dependency evicts it (R4.5), the
//! recency list, and a restore that leaves the cache. A child of `xref`, so it reads the state.

use std::sync::Arc;

use super::XrefDocument;
use super::read_key_tests::compressed_file;
use super::tests::with_xref;
use crate::doc_state::{Cached, Key, Operation, Record, Value};
use crate::doc_state_tests::{file, obj};
use crate::object::Object;
use crate::value_cache::ValueCache;
use crate::{Limits, SyntaxError};

const WARM: Operation = Operation::new(2);
const JOB: Operation = Operation::new(3);

fn limits(max: u64) -> Limits {
    Limits {
        max_retained_bytes_per_document: max,
        ..Limits::default()
    }
}

/// Objects 1 to 3 small dictionaries, 4 an array larger than 1 to 3 together.
fn four() -> Vec<u8> {
    let big = [&b"["[..], &b"7 ".repeat(40), b"]"].concat();
    file(
        &[b"<< /A 1 >>", b"<< /B 22 >>", b"<< /C 333 >>", &big],
        None,
    )
}

/// The retained cost of the entry of each object of `data` (1 to `n`), each read alone.
fn costs(data: &[u8], n: u32) -> Vec<u64> {
    (1..=n)
        .map(|k| {
            let doc = XrefDocument::parse(data, &Limits::default(), crate::nd()).expect("opens");
            doc.resolve(obj(k)).expect("resolves");
            doc.state.cached(obj(k)).expect("cached").cost()
        })
        .collect()
}

/// A document of `data` under `max` with `kept` non-evictable bytes retained at the open, after
/// the job `WARM` read `warm`, in that order.
fn warmed(data: &[u8], max: u64, kept: u64, warm: &[u32]) -> XrefDocument {
    let mut doc = XrefDocument::parse(data, &limits(max), crate::nd()).expect("opens");
    doc.retain(kept).expect("the kept bytes fit");
    doc.begin(WARM).unwrap();
    for n in warm {
        doc.resolve(obj(*n)).expect("resolves");
    }
    doc.end();
    doc
}

/// The job's tally after reading `reads`: bytes lexed, objects built.
fn job(doc: &mut XrefDocument, reads: &[u32]) -> (Vec<Arc<Object>>, (usize, usize)) {
    doc.begin(JOB).unwrap();
    let values = reads
        .iter()
        .map(|n| doc.resolve(obj(*n)).unwrap())
        .collect();
    let s = doc.state.budget();
    (values, (s.used(), s.objects()))
}

fn keys(nums: &[u32]) -> Vec<Key> {
    nums.iter().map(|n| Key::from(obj(*n))).collect()
}

/// ADR 0046 Verification, the `max_retained_bytes_per_document` rows. Earlier jobs cached 2, 1
/// and 3 (in that order); the job reads 3 (admitted: its replay) and then 4. With the cap at
/// the non-evictable charges, 3's cost and 4's, 4 is admitted and every value the job hasn't
/// admitted is evicted; with room for one more of them, only the least recently used (2, read
/// first, not the lowest key) goes; one byte less than the first row and 4 is not admitted and
/// nothing is evicted; a cap that holds every value evicts nothing, and one byte less evicts
/// only the least recently used (2). Each row, with no kept bytes and with some, gives the job
/// the tally and values of a fresh replica.
#[test]
fn the_retained_cap_admits_at_its_boundary_and_evicts_least_recently_used_first() {
    let data = four();
    let c = costs(&data, 4);
    assert!(c[3] > c[0] + c[1] + c[2], "{c:?}");
    for kept in [0, 100] {
        let at = kept + c[2] + c[3];
        // (cap, admitted 4, cached afterwards, evictable afterwards)
        let all = kept + c[0] + c[1] + c[2] + c[3];
        let rows: [(u64, bool, &[u32], &[u32]); 5] = [
            (at, true, &[3, 4], &[]),
            (at + c[0], true, &[1, 3, 4], &[1]),
            (at - 1, false, &[1, 2, 3], &[2, 1]),
            (
                kept + c[0] + c[1] + c[2] + c[3],
                true,
                &[1, 2, 3, 4],
                &[2, 1],
            ),
            (all - 1, true, &[1, 3, 4], &[1]),
        ];
        for (max, admitted, cached, evictable) in rows {
            let mut doc = warmed(&data, max, kept, &[2, 1, 3]);
            let warm = job(&mut doc, &[3, 4]);
            assert_eq!(doc.state.is_admitted(obj(4)), admitted, "{max}");
            let held: Vec<u32> = (1..=4).filter(|n| doc.state.is_cached(obj(*n))).collect();
            assert_eq!(held, cached, "{max}");
            assert_eq!(doc.state.evictable(), keys(evictable), "{max}");
            assert!(doc.retained_bytes() <= max, "{max}");
            let mut fresh = warmed(&data, max, kept, &[]);
            assert_eq!(job(&mut fresh, &[3, 4]), warm, "{max}: as a fresh replica");
        }
    }
}

/// A value too large to admit beside what the job admitted (object 4 after 1) is read in full
/// at each read of it in the job, so two reads charge it twice, on a fresh replica and on one
/// where an earlier job cached it: the job's first admission evicts it there.
#[test]
fn a_value_too_large_to_admit_read_twice_charges_twice() {
    let data = four();
    let c = costs(&data, 4);
    let max = c[0] + c[3] - 1;
    let mut fresh = warmed(&data, max, 0, &[]);
    let (_, once) = job(&mut fresh, &[1, 4]);
    let mut fresh = warmed(&data, max, 0, &[]);
    let (_, first) = job(&mut fresh, &[1]);
    let mut fresh = warmed(&data, max, 0, &[]);
    let (values, twice) = job(&mut fresh, &[1, 4, 4]);
    assert!(!fresh.state.is_cached(obj(4)));
    assert_eq!(twice.0 - once.0, once.0 - first.0, "4 lexed again in full");
    assert_eq!(twice.1 - once.1, once.1 - first.1, "4 built again");
    let mut warm = warmed(&data, max, 0, &[4]);
    assert!(warm.state.is_cached(obj(4)));
    assert_eq!(job(&mut warm, &[1, 4, 4]), (values, twice));
    assert!(!warm.state.is_cached(obj(4)) && !warm.state.is_admitted(obj(4)));
}

/// #1060's R4.5: object 4 (in object stream 1) cached by an earlier job whose table didn't fit
/// (that job admitted object 2 first) is read in a job on its own: its hit replays the table's
/// value-read event, which produces the table again, and admitting the table evicts 2 and then
/// 4's own entry. The read holds the entry it replays, so it gives the same `Arc`, and the
/// job's tally and value are a fresh replica's; 4 doesn't fit beside the table and is neither
/// admitted nor cached again.
#[test]
fn a_hit_whose_table_produced_again_evicts_its_entry() {
    // A table of 40 pairs, so it costs more than object 4's entry.
    let objects: Vec<(u32, &str)> = (4..44)
        .map(|n| (n, if n == 4 { "1" } else { "null" }))
        .collect();
    // Object 2's cost must lie between 4's and the table's: the first padding that puts it there.
    let pick = (1..200).find_map(|k| {
        let data = compressed_file(&objects, "", &format!("[{}]", "9 ".repeat(k)));
        let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
        doc.resolve(obj(4)).unwrap();
        doc.resolve(obj(2)).unwrap();
        let cost = |k: Key| doc.state.cached(k).expect("cached").cost();
        let (four, two, table) = (
            cost(obj(4).into()),
            cost(obj(2).into()),
            cost(Key::Table(1)),
        );
        (four <= two && two < table).then_some((data, four, two, table))
    });
    let (data, four, two, table) = pick.expect("a padding between the two costs");
    let max = table + four - 1;
    assert!(two + four <= max && max < two + table);
    let mut doc = warmed(&data, max, 0, &[2, 4]);
    assert!(doc.state.is_cached(obj(4)) && !doc.state.is_cached(Key::Table(1)));
    let Some(Value::Object(entry)) = doc.state.cached(obj(4)).map(|e| e.value().clone()) else {
        panic!("4 is cached as an object");
    };
    let warm = job(&mut doc, &[4]);
    assert!(Arc::ptr_eq(&warm.0[0], &entry), "the held entry's value");
    assert!(!doc.state.is_cached(obj(4)) && !doc.state.is_cached(obj(2)));
    assert!(doc.state.is_admitted(Key::Table(1)) && !doc.state.is_admitted(obj(4)));
    let mut fresh = warmed(&data, max, 0, &[]);
    assert_eq!(job(&mut fresh, &[4]), warm);
}

/// A restore leaves the cache as it is (ADR 0046 point 9 (c)), so a rerun finds cached what the
/// stopped run read; the restore took its span out of the tally, so the rerun's result is a
/// fresh run's. Object 2 lies inside object 1's string: read 2, restore, then read 1 and 2: 2's
/// offset lies inside 1's span, so its outer read is refused before its replay (#1240), as the
/// fresh read of 1 then 2 is. The failed read leaves 2 cached and evictable, and its lookup made
/// it the most recently used: after 3, which the stopped run read after it.
#[test]
fn a_rerun_after_a_restore_reads_as_a_fresh_run() {
    let mut out = b"%PDF-1.7\n".to_vec();
    let one = out.len();
    out.extend(b"1 0 obj\n(");
    let two = out.len();
    out.extend(b"2 0 obj\n<< /A 1 >>\nendobj\n");
    out.extend(b")\nendobj\n");
    let three = out.len();
    out.extend(b"3 0 obj\n(c)\nendobj\n");
    let data = with_xref(out, &[one, two, three]);
    let overlap = Err(SyntaxError::Malformed {
        what: "indirect objects overlap",
        offset: two,
    });
    let mut fresh = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("parses");
    fresh.begin(JOB).unwrap();
    assert!(fresh.resolve(obj(1)).is_ok());
    assert_eq!(fresh.resolve(obj(2)).map(|_| ()), overlap);
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("parses");
    doc.begin(JOB).unwrap();
    assert!(doc.resolve(obj(2)).is_ok());
    assert!(doc.resolve(obj(3)).is_ok());
    doc.restore().unwrap();
    assert!(doc.state.is_cached(obj(2)) && !doc.state.is_admitted(obj(2)));
    assert_eq!(doc.state.evictable(), keys(&[2, 3]));
    assert!(doc.resolve(obj(1)).is_ok());
    assert_eq!(doc.resolve(obj(2)).map(|_| ()), overlap);
    assert_eq!(doc.state.evictable(), keys(&[3, 2]));
    let spans = |d: &XrefDocument| d.state.spans().clone();
    assert_eq!(spans(&doc), spans(&fresh));
}

/// `retain` (the encrypted open's charge) is checked beside the job's admitted values and evicts
/// values the job hasn't admitted, least recently used first, to make room; past the admitted
/// values it is the limit.
#[test]
fn a_kept_charge_evicts_least_recently_used_first() {
    let data = four();
    let c = costs(&data, 3);
    let max = c[0] + c[1] + c[2];
    let mut doc = warmed(&data, max, 0, &[2, 1, 3]);
    doc.begin(JOB).unwrap();
    doc.retain(c[1]).unwrap();
    assert_eq!(doc.state.evictable(), keys(&[1, 3]));
    assert_eq!(doc.retained_bytes(), max);
    let mut doc = warmed(&data, max, 0, &[]);
    doc.begin(JOB).unwrap();
    doc.resolve(obj(1)).unwrap();
    assert_eq!(
        doc.retain(max - c[0] + 1),
        Err(SyntaxError::LimitExceeded("retained bytes"))
    );
    assert_eq!(doc.retain(max - c[0]), Ok(()));
}

fn entry(cost: u64) -> Arc<Cached> {
    Arc::new(Cached::new(
        Value::Object(Arc::new(Object::Null)),
        Record::default(),
        cost,
    ))
}

fn k(n: u32) -> Key {
    Key::from(obj(n))
}

/// The recency list: a pinned value is out of it, a released one joins its tail, a lookup moves
/// an evictable value to the tail and leaves a pinned one out, and an insertion evicts from the
/// head until it fits, never a pinned value. With too little room beside the pinned values it
/// caches and evicts nothing.
#[test]
fn the_recency_list_evicts_from_its_head_and_never_a_pinned_value() {
    let c = ValueCache::default();
    for n in 1..=4 {
        assert_eq!(c.insert_pinned(k(n), &entry(10), 100), Ok(true));
    }
    assert_eq!((c.evictable(), c.total()), (vec![], 40));
    for n in [3, 1, 4, 2] {
        c.release(k(n));
    }
    assert_eq!(c.evictable(), [k(3), k(1), k(4), k(2)]);
    assert!(c.lookup(k(1)).is_some());
    assert_eq!(c.evictable(), [k(3), k(4), k(2), k(1)]);
    c.pin(k(4));
    assert!(c.lookup(k(4)).is_some());
    assert_eq!(c.evictable(), [k(3), k(2), k(1)]);
    // Room for 5 beside 40: 3 and 2 go, 4 (pinned) stays.
    assert_eq!(c.insert_pinned(k(5), &entry(15), 35), Ok(true));
    assert_eq!((c.evictable(), c.total(), c.len()), (vec![k(1)], 35, 3));
    // Pinned 4 and 5 hold 25: 11 more doesn't fit in 35, and nothing is evicted.
    assert_eq!(c.insert_pinned(k(6), &entry(11), 35), Ok(false));
    assert_eq!((c.evictable(), c.total(), c.len()), (vec![k(1)], 35, 3));
    // A value cached already stays as it is.
    assert_eq!(c.insert_pinned(k(5), &entry(99), 0), Ok(true));
    assert_eq!(c.total(), 35);
    c.evict_to(0);
    assert_eq!((c.evictable(), c.total(), c.len()), (vec![], 25, 2));
    // Releasing what isn't cached, or is evictable already, changes nothing.
    c.release(k(9));
    c.release(k(5));
    c.release(k(5));
    assert_eq!(c.evictable(), [k(5)]);
}

/// A take-back, a restore and the next job's `begin` release the values they take out of the
/// admitted set, in admission order: those values stay cached, evictable, and the next
/// admission evicts them least recently used first.
#[test]
fn every_admission_taken_back_is_evictable_again() {
    let data = four();
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.begin(WARM).unwrap();
    doc.resolve(obj(1)).unwrap();
    doc.commit();
    let mark = doc.state.budget().mark().unwrap();
    doc.resolve(obj(2)).unwrap();
    doc.resolve(obj(3)).unwrap();
    doc.state.take_back(mark);
    assert_eq!(doc.state.evictable(), keys(&[2, 3]), "taken back to a mark");
    doc.resolve(obj(4)).unwrap();
    doc.resolve(obj(2)).unwrap();
    assert_eq!(doc.state.evictable(), keys(&[3]));
    doc.restore().unwrap();
    assert_eq!(doc.state.evictable(), keys(&[3, 4, 2]), "restored");
    doc.resolve(obj(3)).unwrap();
    doc.end();
    doc.begin(JOB).unwrap();
    assert_eq!(doc.state.evictable(), keys(&[4, 2, 1, 3]), "the next job");
    assert_eq!(doc.state.cache_len(), 4);
}

/// Item 2: a map slot's recency links and flag are part of each entry's cost: 32 bytes beyond
/// the entry's pointer on a 64-bit layout, 70 in a B-tree node at least 5/11 full.
#[test]
fn a_slots_links_are_part_of_its_cost() {
    if cfg!(target_pointer_width = "64") {
        assert_eq!(crate::value_cache::slot_links_cost(), 70);
    }
    let data = four();
    let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.resolve(obj(1)).unwrap();
    let entry = doc.state.cached(obj(1)).expect("cached");
    let record = match entry.record().heap_len() {
        0 => 0,
        n => super::alloc_bytes(super::size_u64(n)),
    };
    let arc = super::alloc_bytes(super::size_u64(size_of::<Cached>()) + 16);
    assert_eq!(
        entry.cost(),
        super::value_cost(entry.value()) + arc + crate::value_cache::slot_links_cost() + record
    );
}

/// R1.1 of PR #1476: a read that fails after admitting a dependency releases it. Object 7's
/// slot in object stream 1 holds object 4, so its compressed read admits the table and then
/// fails: the table stays cached and is evictable.
#[test]
fn a_failed_read_releases_the_dependency_it_admitted() {
    let (dict, body) = crate::objstm_tests::objstm(&crate::objstm_tests::USUAL);
    let data = crate::objstm_tests::file(&dict, &body, "null", &[(7, 1, 0), (4, 1, 0)]);
    let mut doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    doc.begin(JOB).unwrap();
    assert!(doc.resolve(obj(7)).is_err());
    assert!(!doc.state.is_admitted(Key::Table(1)));
    assert_eq!(doc.state.evictable(), [Key::Table(1)]);
}

/// R1.1 of PR #1476: a take-back to a mark releases what it takes back, in a production and in
/// a replay. Object 2's compressed `/Length` (object 4) is `/Foo`, so the length's read takes
/// back its table's admission (R2.1 of PR #1069): after object 2's read in a job, the table is
/// cached and evictable, on a fresh replica (the production's take-back) and on one where an
/// earlier job read object 2 (the replay's).
#[test]
fn a_take_back_to_a_mark_releases_in_a_production_and_a_replay() {
    let data = compressed_file(
        &[(4, "/Foo"), (5, "(x)")],
        "",
        "<< /Length 4 0 R >>\nstream\nabc\nendstream",
    );
    let max = Limits::default().max_retained_bytes_per_document;
    for warm in [&[][..], &[2]] {
        let mut doc = warmed(&data, max, 0, warm);
        job(&mut doc, &[2]);
        assert!(doc.state.is_admitted(obj(2)), "{warm:?}");
        assert!(!doc.state.is_admitted(Key::Table(1)), "{warm:?}");
        assert_eq!(doc.state.evictable(), [Key::Table(1)], "{warm:?}");
    }
}
