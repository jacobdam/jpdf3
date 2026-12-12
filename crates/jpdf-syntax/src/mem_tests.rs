//! The memory charging path of jpdf-syntax under a fake gauge (ADR 0017 task 4; #513;
//! specs/core/syntax-memory.md, Tests). Each test installs its own gauge in its thread's meter
//! (`crate::mem::meter`), so the soft-cap boundary is exact and no other test's reservation is
//! seen.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};

use crate::doc_state::{Event, Record};
use crate::lexer::{LexBudget, Parser};
use crate::{FileBytes, Limits, ObjRef, Object, Opened, SyntaxError, XrefDocument};

const MEMORY: SyntaxError = SyntaxError::LimitExceeded("memory");

/// A gauge whose soft cap is `room` bytes and that counts nothing, except at its
/// `refuse_only`-th read and from its `refuse_from`-th read on (0-based): there it reports every
/// byte of the address space as counted, so that check fails. `reads` counts the calls of
/// `counted`, one per check (a helper's admission, a checkpoint).
struct Fake {
    room: AtomicUsize,
    reads: AtomicUsize,
    refuse_from: AtomicUsize,
    refuse_only: AtomicUsize,
}

impl Gauge for Fake {
    fn counted(&self) -> usize {
        let n = self.reads.fetch_add(1, SeqCst);
        if n >= self.refuse_from.load(SeqCst) || n == self.refuse_only.load(SeqCst) {
            usize::MAX
        } else {
            0
        }
    }

    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN.saturating_add(self.room.load(SeqCst))
    }
}

impl Fake {
    /// Room `room`, nothing refused, reads reset.
    fn set_room(&self, room: usize) {
        self.room.store(room, SeqCst);
        self.refuse_from.store(usize::MAX, SeqCst);
        self.refuse_only.store(usize::MAX, SeqCst);
        self.reads.store(0, SeqCst);
    }

    /// Unlimited room, refusing from read `k`, reads reset.
    fn refuse_from(&self, k: usize) {
        self.room.store(usize::MAX, SeqCst);
        self.refuse_from.store(k, SeqCst);
        self.refuse_only.store(usize::MAX, SeqCst);
        self.reads.store(0, SeqCst);
    }

    /// Unlimited room, refusing read `k` only, reads reset.
    fn refuse_only(&self, k: usize) {
        self.room.store(usize::MAX, SeqCst);
        self.refuse_from.store(usize::MAX, SeqCst);
        self.refuse_only.store(k, SeqCst);
        self.reads.store(0, SeqCst);
    }

    fn reads(&self) -> usize {
        self.reads.load(SeqCst)
    }
}

/// Installs a fresh fake gauge in this test thread's meter.
fn fake() -> &'static Fake {
    let gauge: &'static Fake = Box::leak(Box::new(Fake {
        room: AtomicUsize::new(usize::MAX),
        reads: AtomicUsize::new(0),
        refuse_from: AtomicUsize::new(usize::MAX),
        refuse_only: AtomicUsize::new(usize::MAX),
    }));
    crate::mem::meter()
        .install(gauge)
        .expect("one gauge per test thread");
    gauge
}

fn obj(num: u32) -> ObjRef {
    ObjRef { num, generation: 0 }
}

/// A file with objects 1.. (`bodies`) in one classic xref section, `/Root 1 0 R`.
fn file(bodies: &[&[u8]]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n".to_vec();
    let mut offsets = Vec::new();
    for (num, body) in (1..).zip(bodies) {
        offsets.push(out.len());
        out.extend(format!("{num} 0 obj\n").as_bytes());
        out.extend(*body);
        out.extend(b"\nendobj\n");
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

/// Opens `data` and resolves objects 1 to `n`.
fn open_and_resolve(data: &[u8], n: u32) -> Result<Vec<Arc<Object>>, SyntaxError> {
    let doc = XrefDocument::parse(data, &Limits::default(), crate::nd())?;
    (1..=n).map(|i| doc.resolve(obj(i))).collect()
}

/// [`open_and_resolve`] at soft-cap room `room`, with the file's bytes put in their store
/// first, at unlimited room: the store's chunks are the host's supply (ADR 0045 point 11), whose
/// charge `file_bytes_tests` checks, so the room measured is the reader's own.
fn open_and_resolve_in(
    gauge: &Fake,
    room: usize,
    data: &[u8],
    n: u32,
) -> Result<Vec<Arc<Object>>, SyntaxError> {
    gauge.set_room(usize::MAX);
    let bytes = FileBytes::whole(data, &Limits::default())?;
    gauge.set_room(room);
    let doc = XrefDocument::parse_bytes(bytes, &Limits::default(), crate::nd())?;
    (1..=n).map(|i| doc.resolve(obj(i))).collect()
}

/// The smallest soft-cap room in which `data` opens and resolves objects 1 to `n`, found by
/// bisection; every smaller room tried fails with the memory limit.
fn least_room(gauge: &Fake, data: &[u8], n: u32) -> usize {
    let (mut lo, mut hi) = (0usize, 1usize << 24);
    assert!(
        open_and_resolve_in(gauge, hi, data, n).is_ok(),
        "fits in 16 MiB"
    );
    while lo < hi {
        let mid = lo.saturating_add(hi.saturating_sub(lo) / 2);
        match open_and_resolve_in(gauge, mid, data, n) {
            Ok(_) => hi = mid,
            Err(e) => {
                assert_eq!(e, MEMORY, "room {mid}");
                lo = mid.saturating_add(1);
            }
        }
    }
    lo
}

/// At room `t` the file opens and resolves; at `t − 1` it fails with the memory limit.
fn assert_boundary(gauge: &Fake, data: &[u8], n: u32, t: usize, what: &str) {
    assert_eq!(least_room(gauge, data, n), t, "{what}");
    assert!(
        open_and_resolve_in(gauge, t, data, n).is_ok(),
        "{what}: at the room"
    );
    assert_eq!(
        open_and_resolve_in(gauge, t.saturating_sub(1), data, n).map(|_| ()),
        Err(MEMORY),
        "{what}: one byte less"
    );
}

/// A token of 5000 decoded bytes grows its buffer by doubling from std's minimum of 8 bytes,
/// so its largest admission is the growth from 4096 to 8192 bytes: 4096. Every other
/// admission of these files is smaller (a B-tree node is 280 bytes, the trailer's dictionary
/// 224), so the room the file needs is exactly that growth (specs/core/syntax-memory.md
/// items 1 and 5).
#[test]
fn a_decoded_token_needs_its_growth_exactly() {
    let gauge = fake();
    let x = b"x".repeat(5000);
    let cases: [(&str, Vec<u8>); 4] = [
        ("literal string", [&b"("[..], &x, b")"].concat()),
        (
            "escaped literal string",
            [&b"("[..], &b"\\n".repeat(5000), b")"].concat(),
        ),
        (
            "hexadecimal string",
            [&b"<"[..], &b"78".repeat(5000), b">"].concat(),
        ),
        ("name", [&b"/"[..], &x].concat()),
    ];
    for (what, body) in cases {
        assert_boundary(gauge, &file(&[&body]), 1, 4096, what);
    }
}

/// The containers grow the same way: an array of 200 objects (32 bytes each) last grows from
/// 128 to 256 items, admitting 128 × 32 = 4096 bytes; a dictionary of 100 entries (56 bytes
/// each) from 64 to 128, admitting 64 × 56 = 3584. The record the resolve keeps (a 24-byte
/// event per check and per object) is larger, so its exact copy is the room each file needs.
#[test]
fn a_container_needs_its_growth_exactly() {
    assert_eq!(size_of::<Object>(), 32, "the literals below assume it");
    assert_eq!(
        size_of::<(Vec<u8>, Object)>(),
        56,
        "the literals below assume it"
    );
    assert_eq!(size_of::<Event>(), 24, "the literals below assume it");
    let gauge = fake();
    let array = [&b"["[..], &b"1 ".repeat(200), b"]"].concat();
    let dict = [&b"<<"[..], &b"/k 1 ".repeat(100), b">>"].concat();
    // Since the resolve keeps its record (specs/core/resolve-cache.md item 2), the largest
    // admission is the record's exact copy: a check and an object per value, and the header's
    // check, the closing check and the span (404 and 204 events of 24 bytes).
    let record_len = |data: &[u8]| {
        gauge.set_room(usize::MAX);
        let doc = XrefDocument::parse(data, &Limits::default(), crate::nd()).unwrap();
        doc.resolve(obj(1)).unwrap();
        doc.state().cached(obj(1)).unwrap().record().events().len()
    };
    let (array, dict) = (file(&[&array]), file(&[&dict]));
    assert_eq!((record_len(&array), record_len(&dict)), (404, 204));
    assert_boundary(gauge, &array, 1, 404 * 24, "array");
    assert_boundary(gauge, &dict, 1, 204 * 24, "dictionary");
}

/// The stable sort of the xref entries admits its scratch bound, `len` entries of 12 bytes:
/// 1000 entries need exactly 12 000 bytes of room, more than the entry vector's own last
/// growth (512 × 12 = 6144).
#[test]
fn the_entry_sort_admits_its_scratch_bound_exactly() {
    let gauge = fake();
    let mut data = b"%PDF-1.7\n".to_vec();
    let xref_at = data.len();
    data.extend(b"xref\n0 1000\n");
    data.extend(b"0000000000 65535 f\r\n".repeat(1000));
    data.extend(format!("trailer\n<< /Size 1000 >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    assert_eq!(
        size_of::<crate::xref::Entry>(),
        12,
        "the literal assumes it"
    );
    assert_boundary(gauge, &data, 0, 12_000, "1000 xref entries");
}

/// Gauge reads while `data` opens and resolves objects 1 to `n`, nothing refused.
fn reads_for(gauge: &Fake, data: &[u8], n: u32) -> usize {
    gauge.set_room(usize::MAX);
    assert!(open_and_resolve(data, n).is_ok());
    gauge.reads()
}

/// Every input loop checkpoints (P8): adding `k` bytes (or `k` tokens) to one loop's input adds
/// at least `k` gauge reads, though its buffer grows only about log₂ k more times.
#[test]
fn every_input_loop_checkpoints() {
    let gauge = fake();
    let k: usize = 2000;
    type Body = fn(usize) -> Vec<u8>;
    let loops: [(&str, Body); 8] = [
        ("literal string", |n| {
            [&b"("[..], &b"x".repeat(n), b")"].concat()
        }),
        ("hexadecimal string", |n| {
            [&b"<"[..], &b"7".repeat(n), b">"].concat()
        }),
        ("name", |n| [&b"/"[..], &b"x".repeat(n)].concat()),
        ("whitespace", |n| {
            [&b"["[..], &b" ".repeat(n), b"]"].concat()
        }),
        ("regular run", |n| {
            [&b"["[..], &b"0".repeat(n), b"]"].concat()
        }),
        ("comment", |n| {
            [&b"[%"[..], &b"c".repeat(n), b"\n]"].concat()
        }),
        ("array items", |n| {
            [&b"["[..], &b"[]".repeat(n), b"]"].concat()
        }),
        ("dictionary entries", |n| {
            [&b"<<"[..], &b"/k[]".repeat(n), b">>"].concat()
        }),
    ];
    for (what, body) in loops {
        let short = reads_for(gauge, &file(&[&body(1)]), 1);
        let long = reads_for(gauge, &file(&[&body(k.saturating_add(1))]), 1);
        assert!(
            long.saturating_sub(short) >= k,
            "{what}: {short} reads, then {long} with {k} more"
        );
    }
    // The xref rows: each row is three tokens.
    let rows = |n: usize| {
        let mut data = b"%PDF-1.7\n".to_vec();
        data.extend(format!("xref\n0 {n}\n").as_bytes());
        data.extend(b"0000000000 65535 f\r\n".repeat(n));
        data.extend(b"trailer\n<< /Size 1 >>\nstartxref\n9\n%%EOF\n");
        data
    };
    let short = reads_for(gauge, &rows(1), 0);
    let long = reads_for(gauge, &rows(k.saturating_add(1)), 0);
    assert!(
        long.saturating_sub(short) >= k,
        "xref rows: {short}, {long}"
    );
    // The reference look-ahead steps over a generation token of at most 64 bytes (S4.3): 60
    // more zeros in `1 <generation> R` give at least 60 more reads.
    let reference = |n: usize| [&b"[1 "[..], &b"0".repeat(n), b" R]"].concat();
    let short = reads_for(gauge, &file(&[&reference(1)]), 1);
    let long = reads_for(gauge, &file(&[&reference(61)]), 1);
    assert!(
        long.saturating_sub(short) >= 60,
        "look-ahead: {short}, {long}"
    );
}

/// Two sections (`/Prev`), free and missing objects, a generation mismatch, strings with
/// escapes, hex strings, names, arrays, dictionaries and references: every charging site of
/// the crate.
fn every_site() -> (Vec<u8>, u32) {
    let first = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog /Pages 2 0 R /K [1 % c\n2.5 (a\\n\\101\\tbcde\\qb) <414> /N#20x] >>\nendobj\n".to_vec();
    let mut data = first.clone();
    let xref1 = data.len();
    data.extend(b"xref\n0 2\n0000000000 65535 f\r\n0000000009 00000 n\r\n");
    data.extend(b"trailer\n<< /Size 2 /Root 1 0 R /Junk [1 2 3] >>\n");
    let obj2 = data.len();
    data.extend(b"2 0 obj\n[<< /A true /B null >> [false] 1 0 R (x)]\nendobj\n");
    // Object 5 is a stream whose length is object 6 (#796: the `Box`, the length's read).
    let obj5 = data.len();
    data.extend(b"5 0 obj\n<< /Length 6 0 R >>\nstream\nabc\nendstream\nendobj\n");
    let obj6 = data.len();
    data.extend(b"6 0 obj\n3\nendobj\n");
    let xref2 = data.len();
    data.extend(b"xref\n0 1\n0000000000 65535 f\r\n2 5\n");
    data.extend(format!("{obj2:010} 00000 n\r\n").as_bytes());
    // Object 3 is free; object 4 has generation 7, so `4 0 R` is null.
    data.extend(b"0000000000 00001 f\r\n0000000009 00007 n\r\n");
    data.extend(format!("{obj5:010} 00000 n\r\n{obj6:010} 00000 n\r\n").as_bytes());
    data.extend(
        format!("trailer\n<< /Size 7 /Prev {xref1} >>\nstartxref\n{xref2}\n%%EOF\n").as_bytes(),
    );
    (data, 7)
}

/// A refusal of any one gauge read, from the first to the last, with every other read passing,
/// ends the open or the resolve that made it with the memory limit, never a panic or another
/// answer: so no check this file reaches (a helper's admission or a checkpoint) has its answer
/// ignored, even where a later check would refuse too. Refused at every read, the failed
/// resolve fails the same way again (nothing was cached); with the refusal lifted, the same
/// document resolves every object to what an unrestricted run gives and caches the same bytes.
#[test]
fn a_refusal_at_any_check_is_the_memory_limit() {
    let gauge = fake();
    let (data, n) = every_site();
    let total = reads_for(gauge, &data, n);
    gauge.set_room(usize::MAX);
    let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).unwrap();
    let want: Vec<Object> = (1..=n)
        .map(|i| (*doc.resolve(obj(i)).unwrap()).clone())
        .collect();
    let want_retained = doc.retained_bytes();
    assert!(matches!(want.first(), Some(Object::Dict(_))), "{want:?}");
    assert_eq!(want.get(2), Some(&Object::Null), "free");
    assert_eq!(want.get(3), Some(&Object::Null), "generation mismatch");
    assert!(total > 100, "{total} reads");
    for k in 0..total {
        gauge.refuse_only(k);
        let doc = match XrefDocument::parse(&data, &Limits::default(), crate::nd()) {
            Ok(doc) => doc,
            Err(e) => {
                assert_eq!(e, MEMORY, "refused read {k}, open");
                assert_eq!(
                    gauge.reads(),
                    k.saturating_add(1),
                    "the open ended at read {k}"
                );
                continue;
            }
        };
        let failed = (1..=n).find(|i| match doc.resolve(obj(*i)) {
            Ok(_) => false,
            Err(e) => {
                assert_eq!(e, MEMORY, "refused read {k}, resolve {i}");
                assert_eq!(
                    gauge.reads(),
                    k.saturating_add(1),
                    "the resolve ended at read {k}"
                );
                true
            }
        });
        let Some(i) = failed else {
            panic!("refused read {k} of {total}, yet nothing failed");
        };
        gauge.refuse_from(0);
        assert_eq!(doc.resolve(obj(i)).map(|_| ()), Err(MEMORY), "again, {k}");
        gauge.set_room(usize::MAX);
        let got: Vec<Object> = (1..=n)
            .map(|i| (*doc.resolve(obj(i)).unwrap()).clone())
            .collect();
        assert_eq!(got, want, "refused read {k}, then lifted");
        assert_eq!(doc.retained_bytes(), want_retained, "{k}");
    }
    gauge.refuse_from(total);
    assert!(open_and_resolve(&data, n).is_ok(), "no read refused");
}

/// With both the lexing budget and the memory spent at one check, the lexing budget's error is
/// returned and the gauge isn't read; one byte more of lexing budget and the memory error comes
/// from that same check.
#[test]
fn the_lexing_budget_is_checked_before_memory() {
    let gauge = fake();
    for (slack, want, reads) in [
        (0, SyntaxError::LimitExceeded("bytes lexed per job"), 1),
        (1, MEMORY, 2),
    ] {
        let limits = Limits {
            lex_budget_factor: 0,
            lex_budget_slack: slack,
            ..Limits::default()
        };
        // The first check (nothing lexed) reads the gauge once and passes; after one byte the
        // lexing budget of 0 is spent, and the gauge refuses from its second read.
        gauge.refuse_from(1);
        let budget = LexBudget::new(2, &limits);
        let got = Parser::new(b"  ", 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from);
        assert_eq!(got, Err(want), "slack {slack}");
        assert_eq!(gauge.reads(), reads, "slack {slack}");
    }
}

/// Charging-wrapper calls (`crate::mem::charges`) made by `f`.
fn charges_of<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = crate::mem::charges();
    let out = f();
    (out, crate::mem::charges().saturating_sub(before))
}

/// Every allocation site is a charge, counted per operation on small inputs (each count is
/// listed term by term), so a site that allocates outside `jpdf-mem` lowers a count and fails.
/// No gauge is needed: the wrappers are called whatever the meter answers.
#[test]
fn every_allocation_site_is_a_charge() {
    let data = file(&[b"<< /A (b) >>"]);
    let (doc, n) =
        charges_of(|| XrefDocument::parse(&data, &Limits::default(), crate::nd()).unwrap());
    // The store's one chunk (`FileBytes::whole`): sized, extended, its `Arc`, inserted; 1 section offset
    // (`visited`); 1 section token start (`starts`, #1141); 2 xref entries; the trailer
    // `<< /Size 2 /Root 1 0 R >>`: 4 + 4 name bytes and 2 entries; 1 section span; 2 kept
    // keys, each a sized copy and an extend; the kept trailer, sized and 2 pushes; the sort's
    // scratch.
    assert_eq!(
        n,
        4 + 1 + 1 + 2 + (4 + 4 + 2) + 1 + 2 * 2 + (1 + 2) + 1,
        "open"
    );
    // Name `A`, string `b`, 1 entry; the span event in the outer read's list of spans to
    // check; its `Arc`; its cache entry. Then its record (specs/core/resolve-cache.md item 2):
    // the production's frame, one charge per event (each adds one, none is taken out), the
    // exact copy (sized and extended), the entry's `Arc`, and the admission (its place in the
    // admission order, then the set). Then the outer read's overlap check (item 5): its list of
    // the spans it added, and the span in the tally.
    let (_, n) = charges_of(|| doc.resolve(obj(1)).unwrap());
    let record = doc.state().cached(obj(1)).unwrap().record().clone();
    assert_eq!(
        record,
        Record::of(&[
            Event::Checked(10),
            Event::Objects(1),
            Event::Checked(7),
            Event::Objects(1),
            Event::Checked(10),
            Event::Span(9, 29),
        ])
    );
    assert_eq!(
        n,
        6 + 1 + record.events().len() + 2 + 1 + (1 + 1) + 2,
        "resolve"
    );
    assert_eq!(charges_of(|| doc.resolve(obj(1)).unwrap()).1, 0, "cached");
    // A free object and a missing one: one `Arc` each.
    assert_eq!(charges_of(|| doc.resolve(obj(0)).unwrap()).1, 1, "free");
    assert_eq!(charges_of(|| doc.resolve(obj(9)).unwrap()).1, 1, "missing");
    let gen_data = file(&[b"null"]);
    let gen_doc = XrefDocument::parse(&gen_data, &Limits::default(), crate::nd()).unwrap();
    let other_gen = ObjRef {
        num: 1,
        generation: 1,
    };
    assert_eq!(
        charges_of(|| gen_doc.resolve(other_gen).unwrap()).1,
        1,
        "generation"
    );
    // One decoded byte is one push, on every path that produces one.
    let limits = Limits::default();
    for (src, pushes) in [
        (&b"(ab)"[..], 2),
        (b"(\\n\\101\\q)", 3),
        (b"(\\r\\t\\b\\f)", 4),
        (b"(a\r\nb)", 3),
        (b"((x))", 3),
        (b"<4142>", 2),
        (b"<414>", 2),
        (b"/A#20", 2),
        (b"[1 2 3]", 3),
        (b"<< /K 1 >>", 2),
    ] {
        let budget = LexBudget::new(src.len(), &limits);
        let (got, n) = charges_of(|| {
            Parser::new(src, 0, &limits, &budget)
                .parse_object()
                .map_err(SyntaxError::from)
        });
        assert!(got.is_ok(), "{got:?}");
        assert_eq!(n, pushes, "{}", String::from_utf8_lossy(src));
    }
    // The named escapes decode to their bytes (ISO 32000-2 §7.3.4.2, Table 3), one push each.
    let src = b"(\\n\\r\\t\\b\\f)";
    let budget = LexBudget::new(src.len(), &limits);
    assert_eq!(
        Parser::new(src, 0, &limits, &budget)
            .parse_object()
            .map_err(SyntaxError::from),
        Ok(Object::String(vec![b'\n', b'\r', b'\t', 0x08, 0x0C]))
    );
}

/// A refused resolve leaves no span behind (S1.2): object 2's entry points inside object 1's
/// string, so once object 1 is resolved, object 2 overlaps it. Refused at any read of object
/// 1's resolve, alone, and lifted, object 2 still resolves to `true`.
#[test]
fn a_refused_resolve_records_no_span() {
    let gauge = fake();
    let mut data = b"%PDF-1.7\n".to_vec();
    let one = data.len();
    data.extend(b"1 0 obj\n(");
    let two = data.len();
    data.extend(b"2 0 obj true)\nendobj\n");
    let xref_at = data.len();
    data.extend(b"xref\n0 3\n0000000000 65535 f\r\n");
    data.extend(format!("{one:010} 00000 n\r\n{two:010} 00000 n\r\n").as_bytes());
    data.extend(
        format!("trailer\n<< /Size 3 /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
    );
    gauge.set_room(usize::MAX);
    let fresh = XrefDocument::parse(&data, &Limits::default(), crate::nd()).unwrap();
    assert_eq!(fresh.resolve(obj(2)).as_deref(), Ok(&Object::Bool(true)));
    let control = XrefDocument::parse(&data, &Limits::default(), crate::nd()).unwrap();
    assert!(control.resolve(obj(1)).is_ok());
    assert!(
        matches!(control.resolve(obj(2)), Err(SyntaxError::Malformed { .. })),
        "control: after object 1, object 2 overlaps it"
    );
    let mut refused = 0;
    for k in 0.. {
        gauge.set_room(usize::MAX);
        let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).unwrap();
        gauge.refuse_only(k);
        if doc.resolve(obj(1)).is_ok() {
            break;
        }
        refused = k.saturating_add(1);
        gauge.set_room(usize::MAX);
        assert_eq!(
            doc.resolve(obj(2)).as_deref(),
            Ok(&Object::Bool(true)),
            "object 1 refused at its read {k}"
        );
    }
    assert!(refused > 10, "{refused} reads refused");
}

/// A retry can fail after parsing against a span recorded before its refused attempt
/// (specs/core/syntax-memory.md item 5; #765): object 2 is resolved first, then object 1's
/// resolve is refused at its first read, before its post-parse overlap check. With the refusal
/// lifted, the retry of object 1 lexes past object 2's start and fails as an overlap; the
/// control, with nothing refused, fails the same way on its first try.
#[test]
fn a_retry_overlaps_a_span_recorded_before_its_refused_attempt() {
    let gauge = fake();
    let mut data = b"%PDF-1.7\n".to_vec();
    let one = data.len();
    data.extend(b"1 0 obj\n(");
    let two = data.len();
    data.extend(b"2 0 obj true)\nendobj\n");
    let xref_at = data.len();
    data.extend(b"xref\n0 3\n0000000000 65535 f\r\n");
    data.extend(format!("{one:010} 00000 n\r\n{two:010} 00000 n\r\n").as_bytes());
    data.extend(
        format!("trailer\n<< /Size 3 /Root 1 0 R >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes(),
    );
    let overlap = |got: Result<Arc<Object>, SyntaxError>| match got {
        Err(SyntaxError::Malformed { what, offset }) => {
            assert_eq!((what, offset), ("indirect objects overlap", one));
        }
        other => panic!("expected the overlap, got {other:?}"),
    };
    gauge.set_room(usize::MAX);
    let control = XrefDocument::parse(&data, &Limits::default(), crate::nd()).unwrap();
    assert_eq!(control.resolve(obj(2)).as_deref(), Ok(&Object::Bool(true)));
    overlap(control.resolve(obj(1)));
    let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).unwrap();
    assert_eq!(doc.resolve(obj(2)).as_deref(), Ok(&Object::Bool(true)));
    gauge.refuse_only(0);
    assert_eq!(
        doc.resolve(obj(1)),
        Err(MEMORY),
        "object 1 refused at its first read"
    );
    assert_eq!(gauge.reads(), 1, "the refused attempt stops at that read");
    gauge.set_room(usize::MAX);
    overlap(doc.resolve(obj(1)));
}

/// Each push path of the parser, placed at the push that grows its buffer (the 9th decoded
/// byte, from a capacity of 8; the 5th item or entry, from 4), with each gauge read refused in
/// turn, alone: the parse fails with the memory limit and reads the gauge no more. So no path
/// swallows a refused growth (R2.2, S2.4).
#[test]
fn every_push_path_propagates_a_refusal_at_its_growth() {
    let gauge = fake();
    let limits = Limits::default();
    let sources: [&[u8]; 17] = [
        b"(xxxxxxxxy)",
        b"(xxxxxxxx(y))",
        b"((xxxxxxx))",
        b"(xxxxxxxx\r\ny)",
        b"(xxxxxxxx\\ny)",
        b"(xxxxxxxx\\ry)",
        b"(xxxxxxxx\\ty)",
        b"(xxxxxxxx\\by)",
        b"(xxxxxxxx\\fy)",
        b"(xxxxxxxx\\101y)",
        b"(xxxxxxxx\\qy)",
        b"<787878787878787879>",
        b"<78787878787878787>",
        b"/xxxxxxxxy",
        b"/xxxxxxxx#41",
        b"[1 2 3 4 5]",
        b"<< /a 1 /b 2 /c 3 /d 4 /e 5 >>",
    ];
    for src in sources {
        let what = String::from_utf8_lossy(src);
        let parse = || {
            let budget = LexBudget::new(src.len(), &limits);
            Parser::new(src, 0, &limits, &budget)
                .parse_object()
                .map_err(SyntaxError::from)
        };
        gauge.set_room(usize::MAX);
        assert!(parse().is_ok(), "{what}");
        let total = gauge.reads();
        for k in 0..total {
            gauge.refuse_only(k);
            assert_eq!(parse(), Err(MEMORY), "{what}: read {k} refused");
            assert_eq!(
                gauge.reads(),
                k.saturating_add(1),
                "{what}: ended at read {k}"
            );
        }
    }
}

/// `fill_from` reads each key as `Dict::get` does (P22, #976): no loop of its own over the
/// entries, so entries it doesn't keep cost no gauge read (before #976 it walked every entry,
/// checkpointing each, S1.3 and S2.2 of the PR that added it). It allocates only the two kept
/// keys' exact buffers, and each of their gauge reads, refused alone, ends the call there.
#[test]
fn the_trailer_parts_charge_only_the_kept_keys() {
    let gauge = fake();
    let junk = || crate::Dict(vec![(b"Junk".to_vec(), Object::Null); 3]);
    gauge.set_room(usize::MAX);
    assert_eq!(
        crate::xref::TrailerParts::default().fill_from(junk()),
        Ok(())
    );
    assert_eq!(gauge.reads(), 0);
    let kept = || {
        let mut d = junk();
        d.0.push((b"Root".to_vec(), Object::Ref(obj(1))));
        d.0.push((b"Size".to_vec(), Object::Integer(2)));
        d.0.push((b"Root".to_vec(), Object::Integer(7)));
        d
    };
    gauge.set_room(usize::MAX);
    assert_eq!(
        crate::xref::TrailerParts::default().fill_from(kept()),
        Ok(())
    );
    // The last `/Root` is not a reference, so only `/Size` is kept: its buffer's reads.
    let total = gauge.reads();
    assert!(total > 0);
    for k in 0..total {
        gauge.refuse_only(k);
        let got = crate::xref::TrailerParts::default().fill_from(kept());
        assert_eq!(got, Err(MEMORY), "read {k} refused");
        assert_eq!(gauge.reads(), k.saturating_add(1), "read {k} refused");
    }
    let both = || {
        let mut d = kept();
        d.0.push((b"Root".to_vec(), Object::Ref(obj(1))));
        d
    };
    gauge.set_room(usize::MAX);
    assert_eq!(
        crate::xref::TrailerParts::default().fill_from(both()),
        Ok(())
    );
    let two = gauge.reads();
    assert_eq!(two, total.saturating_mul(2), "two kept keys");
    // Each read of either kept key's buffer, `/Root`'s (the first ones) included, refused
    // alone, is the memory error ending there (S1.8 of PR #1121).
    for k in 0..two {
        gauge.refuse_only(k);
        let got = crate::xref::TrailerParts::default().fill_from(both());
        assert_eq!(got, Err(MEMORY), "two keys, read {k} refused");
        assert_eq!(
            gauge.reads(),
            k.saturating_add(1),
            "two keys, read {k} refused"
        );
    }
}

/// A resolve refused at its cache entry spent its object on `max_objects_per_job`, so the
/// retry pays again (S1.1, R2.3, S2.1): the open produces 2 objects (the trailer and its
/// `/Size`), the refused resolve 1, the retry 1 more. At a limit of 3 the retry is that limit's
/// error; at 4 it returns the value and caches it.
#[test]
fn a_retry_pays_the_per_document_budgets_again() {
    let gauge = fake();
    let mut data = b"%PDF-1.7\n1 0 obj true\nendobj\n".to_vec();
    let xref_at = data.len();
    data.extend(b"xref\n0 2\n0000000000 65535 f\r\n0000000009 00000 n\r\n");
    data.extend(format!("trailer\n<< /Size 2 >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    for (max, want) in [
        (3, Err(SyntaxError::LimitExceeded("objects per job"))),
        (4, Ok(Object::Bool(true))),
    ] {
        let limits = Limits {
            max_objects_per_job: max,
            ..Limits::default()
        };
        gauge.set_room(usize::MAX);
        let twin = XrefDocument::parse(&data, &limits, crate::nd()).unwrap();
        gauge.set_room(usize::MAX);
        assert_eq!(twin.resolve(obj(1)).as_deref(), Ok(&Object::Bool(true)));
        // The resolve's last two reads are its overlap check's (its list of the spans it
        // added, the span in the tally); the one before is its cache entry's admission.
        let last = gauge.reads().saturating_sub(3);
        let doc = XrefDocument::parse(&data, &limits, crate::nd()).unwrap();
        gauge.refuse_only(last);
        assert_eq!(doc.resolve(obj(1)).map(|_| ()), Err(MEMORY), "limit {max}");
        assert_eq!(doc.retained_bytes(), 0, "nothing cached, limit {max}");
        // The refused resolve's bytes stay charged too (S3.2): the lexing budget used is the
        // twin's after its successful resolve, while the object's span was taken back (only the
        // section's is left).
        assert_eq!(doc.read_state(), (twin.read_state().0, 1), "limit {max}");
        gauge.set_room(usize::MAX);
        let ok = want.is_ok();
        assert_eq!(
            doc.resolve(obj(1)).map(|v| (*v).clone()),
            want,
            "limit {max}"
        );
        assert_eq!(
            doc.retained_bytes() > 0,
            ok,
            "cached on the retry, limit {max}"
        );
    }
}

/// A resolve refused at its admission, after its production appended its span event, takes the
/// event back (specs/core/resolve-cache.md item 5): object 1 is a string holding object 2, so
/// after 1's refused resolve, 2 reads as on a fresh document, and 1 then overlaps it.
#[test]
fn a_refused_resolve_leaves_no_span_to_check() {
    let gauge = fake();
    let mut data = b"%PDF-1.7\n".to_vec();
    let one = data.len();
    data.extend(b"1 0 obj (x ");
    let two = data.len();
    data.extend(b"2 0 obj 3 endobj y)\nendobj\n");
    let xref_at = data.len();
    data.extend(b"xref\n0 3\n0000000000 65535 f\r\n");
    data.extend(format!("{one:010} 00000 n\r\n{two:010} 00000 n\r\n").as_bytes());
    data.extend(format!("trailer\n<< /Size 3 >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    gauge.set_room(usize::MAX);
    let twin = XrefDocument::parse(&data, &Limits::default(), crate::nd()).unwrap();
    gauge.set_room(usize::MAX);
    twin.resolve(obj(1)).unwrap();
    // As in `a_retry_pays_the_per_document_budgets_again`: the admission's read.
    let admission = gauge.reads().saturating_sub(3);
    let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).unwrap();
    gauge.refuse_only(admission);
    assert_eq!(doc.resolve(obj(1)).map(|_| ()), Err(MEMORY));
    gauge.set_room(usize::MAX);
    assert_eq!(doc.resolve(obj(2)).as_deref(), Ok(&Object::Integer(3)));
    assert_eq!(
        doc.resolve(obj(1)).map(|_| ()),
        Err(SyntaxError::Malformed {
            what: "indirect objects overlap",
            offset: one,
        })
    );
}

/// The refused resolve's lexed bytes count against the lexing budget at its exact boundary
/// (S4.2): with a budget of `lex_budget_slack` bytes, the open lexes 73 and each resolve of
/// `1 0 obj true` 12, so the open, the refused resolve and the retry need 97. At 97 the retry
/// passes; at 96 it is the lexing budget's error.
#[test]
fn a_retry_needs_the_refused_bytes_in_the_lexing_budget() {
    let gauge = fake();
    let mut data = b"%PDF-1.7\n1 0 obj true\nendobj\n".to_vec();
    let xref_at = data.len();
    data.extend(b"xref\n0 2\n0000000000 65535 f\r\n0000000009 00000 n\r\n");
    data.extend(format!("trailer\n<< /Size 2 >>\nstartxref\n{xref_at}\n%%EOF\n").as_bytes());
    for (slack, want) in [
        (97, Ok(Object::Bool(true))),
        (96, Err(SyntaxError::LimitExceeded("bytes lexed per job"))),
    ] {
        let limits = Limits {
            lex_budget_factor: 0,
            lex_budget_slack: slack,
            ..Limits::default()
        };
        gauge.set_room(usize::MAX);
        let twin = XrefDocument::parse(&data, &limits, crate::nd()).unwrap();
        let opened = twin.read_state().0;
        gauge.set_room(usize::MAX);
        assert!(twin.resolve(obj(1)).is_ok());
        let last = gauge.reads().saturating_sub(1);
        assert_eq!((opened, twin.read_state().0), (73, 85), "slack {slack}");
        let doc = XrefDocument::parse(&data, &limits, crate::nd()).unwrap();
        gauge.refuse_only(last);
        assert_eq!(
            doc.resolve(obj(1)).map(|_| ()),
            Err(MEMORY),
            "slack {slack}"
        );
        gauge.set_room(usize::MAX);
        assert_eq!(
            doc.resolve(obj(1)).map(|v| (*v).clone()),
            want,
            "slack {slack}"
        );
    }
}

/// The cross-reference stream read at a section offset (the probe, `xref_stream::stream_dict`,
/// then the body and the entries) passes a refused charge through as the memory limit, never
/// as "not a section" (S3.4) nor as a malformed stream: each gauge read refused in turn, alone,
/// ends the open there with the memory error; unrefused, the file opens (#575). The same for a
/// hybrid file's `/XRefStm` stream, never read as a stream to ignore.
#[test]
fn the_xref_stream_read_propagates_a_refusal() {
    let gauge = fake();
    // Object 1, then the stream (object 2, `/W [1 1 1]`): 0 free, 1 at 9, 2 at its offset.
    let mut stream = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\n".to_vec();
    let at = stream.len();
    let offset = u8::try_from(at).expect("small");
    stream.extend(b"2 0 obj\n<< /Type /XRef /Size 3 /W [1 1 1] /Root 1 0 R /Length 9 >>\nstream\n");
    stream.extend([0, 0, 255, 1, 9, 0, 1, offset, 0]);
    stream.extend(format!("\nendstream\nendobj\nstartxref\n{at}\n%%EOF\n").as_bytes());
    // The same stream as the `/XRefStm` of a table listing object 1 alone.
    let mut hybrid = stream[..stream.len() - format!("startxref\n{at}\n%%EOF\n").len()].to_vec();
    let table = hybrid.len();
    hybrid.extend(b"xref\n0 2\n0000000000 65535 f\r\n0000000009 00000 n\r\n");
    hybrid.extend(
        format!("trailer\n<< /Size 3 /Root 1 0 R /XRefStm {at} >>\nstartxref\n{table}\n%%EOF\n")
            .as_bytes(),
    );
    for data in [&stream, &hybrid] {
        gauge.set_room(usize::MAX);
        let doc = XrefDocument::parse(data, &Limits::default(), crate::nd()).expect("opens");
        assert!(doc.recovery().is_intact(), "the stream was read");
        drop(doc);
        let total = gauge.reads();
        assert!(total > 20, "{total} reads");
        for k in 0..total {
            gauge.refuse_only(k);
            assert_eq!(
                XrefDocument::parse(data, &Limits::default(), crate::nd()).map(|_| ()),
                Err(MEMORY),
                "read {k} refused"
            );
            assert_eq!(gauge.reads(), k.saturating_add(1), "ended at read {k}");
        }
    }
}

/// A filtered cross-reference stream whose data crosses a chunk boundary, read with a decoder
/// (ADR 0049 point 1; R1.2, S1.3 of PR #1383): the data's copy across the chunks is charged
/// through `jpdf-mem`, and every refused charge of the open, that copy's included, is the memory
/// limit, at a section offset and at an `/XRefStm`, never a stream to ignore. The copy is
/// charged before the decoder is called: each refusal up to the decode's leaves the decoder
/// uncalled.
#[test]
fn a_filtered_xref_stream_copy_propagates_a_refusal() {
    let gauge = fake();
    // The data crosses the first chunk boundary; in its twin it starts 10 bytes past it, in one
    // chunk, read by a borrow. Everything else of the two opens is alike, so the crossing one
    // makes exactly one more charge before the decode: the copy's.
    let crossing = filtered_copy_refusals(gauge, crate::CHUNK - 3);
    let within = filtered_copy_refusals(gauge, crate::CHUNK + 10);
    assert_eq!(crossing, within.map(|n| n + 1));
}

/// The open of [`a_filtered_xref_stream_copy_propagates_a_refusal`] whose stream data starts at
/// `data_at`, as a section and as an `/XRefStm`: each refusal is the memory limit, and the
/// number of reads before the decoder's call, for each.
fn filtered_copy_refusals(gauge: &Fake, data_at: usize) -> [usize; 2] {
    use crate::decode::tests::Fake as Decoder;
    let [section, hybrid] = filtered_files(data_at);
    [&section, &hybrid].map(|data| {
        gauge.set_room(usize::MAX);
        let decoder = Decoder::identity();
        let doc = XrefDocument::parse(data, &Limits::default(), decoder.boxed()).expect("opens");
        assert!(doc.recovery().is_intact(), "the stream was read");
        assert_eq!(decoder.calls().len(), 1);
        drop(doc);
        let total = gauge.reads();
        let mut called = Vec::new();
        for k in 0..total {
            gauge.refuse_only(k);
            let decoder = Decoder::identity();
            assert_eq!(
                XrefDocument::parse(data, &Limits::default(), decoder.boxed()).map(|_| ()),
                Err(MEMORY),
                "read {k} refused"
            );
            assert_eq!(gauge.reads(), k.saturating_add(1), "ended at read {k}");
            called.push(!decoder.calls().is_empty());
        }
        // The decoder is called once every read before it passed: the refusals before it, the
        // copy's included, leave it uncalled, and every later one comes after it.
        let first = called
            .iter()
            .position(|c| *c)
            .expect("a refusal after the decode");
        assert!(
            first > 0 && called[first..].iter().all(|c| *c),
            "{called:?}"
        );
        first
    })
}

/// The files of [`filtered_copy_refusals`]: the filtered stream (`/Filter /Fake`, data starting
/// at `data_at`) as the only section, and as the `/XRefStm` of a table listing object 1.
fn filtered_files(data_at: usize) -> [Vec<u8>; 2] {
    use crate::decode::tests::{FAKE, encode};
    let mut stream = b"%PDF-1.7\n1 0 obj\n<< /Type /Catalog >>\nendobj\n".to_vec();
    let dict = format!("<< /Type /XRef /Size 3 /W [1 4 1] /Root 1 0 R {FAKE} /Length 23 >>");
    let head = format!("2 0 obj\n{dict}\nstream\n");
    let fill = data_at
        .saturating_sub(head.len())
        .saturating_sub(stream.len())
        .saturating_sub(1);
    stream.push(b'%');
    stream.resize(stream.len().saturating_add(fill).saturating_sub(1), b'x');
    stream.push(b'\n');
    let at = stream.len();
    stream.extend(head.as_bytes());
    assert_eq!(stream.len(), data_at);
    let mut records = vec![0, 0, 0, 0, 0, 255, 1, 0, 0, 0, 9, 0, 1];
    records.extend(u32::try_from(at).expect("small").to_be_bytes());
    records.push(0);
    stream.extend(encode(FAKE, records));
    stream.extend(b"\nendstream\nendobj\n");
    let mut section = stream.clone();
    section.extend(format!("startxref\n{at}\n%%EOF\n").as_bytes());
    let mut hybrid = stream;
    let table = hybrid.len();
    hybrid.extend(b"xref\n0 2\n0000000000 65535 f\r\n0000000009 00000 n\r\n");
    hybrid.extend(
        format!("trailer\n<< /Size 3 /Root 1 0 R /XRefStm {at} >>\nstartxref\n{table}\n%%EOF\n")
            .as_bytes(),
    );
    [section, hybrid]
}

/// `NoDecoder` reads no filtered data whole (S1.1, S2.2 of PR #1383): with every chunk held, the
/// crossing file's open makes exactly the charges of its twin within one chunk (no copy), and
/// answers as before the seam: the section `Unsupported`, the `/XRefStm` ignored.
#[test]
fn no_decoder_copies_no_filtered_data() {
    let gauge = fake();
    let open = |data_at: usize| {
        filtered_files(data_at).map(|data| {
            gauge.set_room(usize::MAX);
            let got = XrefDocument::parse(&data, &Limits::default(), crate::nd())
                .map(|doc| doc.recovery().tolerances());
            (got, gauge.reads())
        })
    };
    let crossing = open(crate::CHUNK - 3);
    let within = open(crate::CHUNK + 10);
    let [section, hybrid] = &crossing;
    assert_eq!(section.0, Err(crate::xref_stream::FILTERED));
    let ignored = crate::Tolerances::NONE.with(crate::Tolerance::XRefStmIgnored);
    assert_eq!(hybrid.0, Ok(ignored));
    assert_eq!(crossing, within);
    // Data larger than the room a whole read needs (S3.2 of PR #1383): with every chunk in the
    // store and room for 2 × `CHUNK` bytes in one allocation, `NoDecoder` answers as before the
    // seam, and the reader, reading the data whole for the fake decoder, meets the memory limit.
    let room = crate::CHUNK.saturating_mul(2);
    for (data, want) in crate::decode::tests::starved_files()
        .iter()
        .zip([Err(crate::xref_stream::FILTERED), Ok(ignored)])
    {
        gauge.set_room(usize::MAX);
        let bytes = || crate::FileBytes::whole(data, &Limits::default()).expect("stored");
        let (no, fake) = (bytes(), bytes());
        gauge.set_room(room);
        let got = XrefDocument::parse_bytes(no, &Limits::default(), Box::new(crate::NoDecoder));
        assert_eq!(got.map(|doc| doc.recovery().tolerances()), want);
        let decoder = crate::decode::tests::Fake::identity().boxed();
        let got = XrefDocument::parse_bytes(fake, &Limits::default(), decoder).map(|_| ());
        assert_eq!(got, Err(MEMORY));
    }
}

/// #720: the encrypted open (`XrefDocument::open`: the chain read, the encryption dictionary's
/// resolve or its direct `Arc`, the set of its references) passes every refused charge through
/// as the memory limit: each gauge read refused in turn, alone, ends the open there with the
/// memory error. The reads beyond the same file's plain open (the key renamed) are pinned, so a
/// charge or checkpoint dropped from the new sites fails (S1.11 of PR #947).
#[test]
fn the_encrypted_open_propagates_a_refusal() {
    let gauge = fake();
    let open = |data: &[u8]| match XrefDocument::open(data, &Limits::default(), crate::nd()) {
        Ok(Opened::Encrypted(doc)) => Ok(doc.exempt().count()),
        Ok(Opened::Plain(_)) => Ok(0),
        Err(e) => Err(e),
    };
    let refs = "/CF << /StdCF 3 0 R >> /O [3 0 R 1 0 R]";
    let direct = format!("/Encrypt << /Filter /Standard {refs} >>");
    for (encrypt, exempt, extra) in [
        ("/Encrypt 2 0 R", 3, EXTRA_INDIRECT),
        (&direct, 2, EXTRA_DIRECT),
    ] {
        let with = |encrypt: &str| {
            let mut data = file(&[
                b"<< /Type /Catalog >>",
                format!("<< /Filter /Standard {refs} >>").as_bytes(),
                b"<< /CFM /V2 >>",
            ]);
            let at = data
                .windows(14)
                .position(|w| w == b"/Root 1 0 R >>")
                .expect("trailer");
            // Into the trailer, after every offset `file` wrote, so they all still hold.
            let text = format!("{encrypt} /ID [<01> <02>] ");
            data.splice(at..at, text.bytes());
            data
        };
        let data = with(encrypt);
        gauge.set_room(usize::MAX);
        assert_eq!(
            open(&with(&encrypt.replace("/Encrypt", "/EncryptX"))),
            Ok(0)
        );
        let plain = gauge.reads();
        gauge.set_room(usize::MAX);
        assert_eq!(open(&data), Ok(exempt), "{encrypt}");
        let total = gauge.reads();
        assert_eq!(total.saturating_sub(plain), extra, "{encrypt}");
        for k in 0..total {
            gauge.refuse_only(k);
            assert_eq!(open(&data), Err(MEMORY), "{encrypt}: read {k} refused");
            assert_eq!(
                gauge.reads(),
                k.saturating_add(1),
                "{encrypt}: ended at read {k}"
            );
        }
    }
}

/// The gauge reads the encrypted open adds to the plain open of the same file, as measured:
/// for the indirect dictionary its resolve (the lexing budget's checks, the token after the
/// value that tells a stream, the `Arc`, the span event, its record (the frame, the event buffer's
/// growth and its exact copy), the cache entry's `Arc`, the cache entry and its admission, in
/// the order and the set, and the overlap check's list and the span in the tally) and the
/// exempt set; for
/// the direct one its `Arc` and the exempt set (a checkpoint and an insert per reference).
/// Removing the direct `Arc`'s charge or the walk's checkpoint changes them.
const EXTRA_INDIRECT: usize = 149;
const EXTRA_DIRECT: usize = 6;

/// #576: a compressed resolve (the object stream's read, its offset table, the object
/// and its cache entry) passes every refused charge through as the memory limit: each gauge
/// read of the resolve refused in turn, alone, ends it there with the memory error, and leaves
/// no span recorded and nothing admitted (specs/core/syntax-memory.md item 5). The table, a
/// value of its own read through `read(key)`, stays cached when the refusal comes after its
/// entry (specs/core/resolve-cache.md item 1), and so does the object when the refusal is in
/// the outer read's overlap check, after the object's entry (item 5): the retained bytes are
/// the costs of the entries cached, none admitted. Each case occurs.
#[test]
fn the_compressed_resolve_propagates_a_refusal() {
    let gauge = fake();
    let (dict, body) = crate::objstm_tests::objstm(&crate::objstm_tests::USUAL);
    let data = crate::objstm_tests::file(&dict, &body, "null", &[(4, 1, 0)]);
    let four = ObjRef {
        num: 4,
        generation: 0,
    };
    gauge.set_room(usize::MAX);
    let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
    let opened = gauge.reads();
    let spans = doc.read_state().1;
    doc.resolve(four).expect("resolves");
    let total = gauge.reads();
    drop(doc);
    let mut kept = [false, false, false];
    assert!(
        total > opened.saturating_add(5),
        "{opened} then {total} reads"
    );
    for k in opened..total {
        gauge.refuse_only(k);
        let doc = XrefDocument::parse(&data, &Limits::default(), crate::nd()).expect("opens");
        assert_eq!(
            doc.resolve(four).map(|_| ()),
            Err(MEMORY),
            "read {k} refused"
        );
        assert_eq!(
            gauge.reads(),
            k.saturating_add(1),
            "ended at read {k} of {opened}..{total}"
        );
        let table = doc.objstm_cost(1);
        let object = doc.state().cached(four).map(|c| c.cost());
        assert_eq!(
            (doc.retained_bytes(), doc.read_state().1),
            (table.unwrap_or(0) + object.unwrap_or(0), spans),
            "read {k} refused"
        );
        assert!(
            !doc.state().is_admitted(four) && doc.state().admitted_total() == 0,
            "{k}"
        );
        // The object is cached exactly when the refusal is one of the overlap check's two
        // reads (its list of spans added, the span in the tally), the resolve's last two.
        assert_eq!(object.is_some(), k >= total.saturating_sub(2), "{k}");
        assert!(object.is_none() || table.is_some(), "{k}");
        kept[usize::from(table.is_some()) + usize::from(object.is_some())] = true;
    }
    assert_eq!(
        kept,
        [true, true, true],
        "refusals before the table's entry, after it, and in the overlap check"
    );
}
