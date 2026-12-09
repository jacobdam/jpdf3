//! `FileBytes` (ADR 0045 task 1; specs/core/file-bytes.md, Tests): the declared length, the
//! supply checks and their order, and what `read` returns for every kind of range.

use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use jpdf_mem::{Gauge, SOFT_CAP_MARGIN};

use super::*;

/// The file's byte at offset `i`: 251 is prime, so no two chunks hold the same bytes.
fn byte(i: usize) -> u8 {
    u8::try_from(i % 251).unwrap_or(0)
}

fn file(len: usize) -> Vec<u8> {
    (0..len).map(byte).collect()
}

fn store(len: usize) -> FileBytes {
    FileBytes::new(len as u64, &Limits::default()).expect("within the default file size")
}

/// Supplies chunk `index` of `data`.
fn give(s: &mut FileBytes, data: &[u8], index: usize) -> Result<(), SupplyError> {
    let span = s.chunk_span(index).expect("chunk in range");
    s.supply(index, &data[span])
}

/// A store over `data` holding the chunks `held`.
fn holding(data: &[u8], held: &[usize]) -> FileBytes {
    let mut s = store(data.len());
    for &i in held {
        give(&mut s, data, i).expect("supplied");
    }
    s
}

fn held(s: &FileBytes) -> Vec<usize> {
    s.chunks.keys().copied().collect()
}

fn need(chunks: &[usize]) -> SyntaxError {
    SyntaxError::NeedData(ChunkSet(Arc::new(chunks.to_vec())))
}

const K: usize = CHUNK;

#[test]
fn declared_length_at_max_file_size_is_taken_one_more_is_refused() {
    let limits = |max_file_size| Limits {
        max_file_size,
        ..Limits::default()
    };
    let at = FileBytes::new(1000, &limits(1000)).expect("at the limit");
    assert_eq!(at.len(), 1000);
    assert_eq!(
        FileBytes::new(1001, &limits(1000)).map(|s| s.len()),
        Err(SyntaxError::LimitExceeded("file size"))
    );
    assert_eq!(
        FileBytes::new(u64::MAX, &limits(usize::MAX)).map(|s| s.len()),
        if usize::try_from(u64::MAX).is_ok() {
            Ok(usize::MAX)
        } else {
            Err(SyntaxError::LimitExceeded("file size"))
        }
    );
}

#[test]
fn chunk_count_is_the_declared_length_over_chunk_rounded_up() {
    for (len, count) in [(0, 0), (1, 1), (K - 1, 1), (K, 1), (K + 1, 2), (3 * K, 3)] {
        let s = store(len);
        assert_eq!((s.chunk_count(), s.is_empty()), (count, len == 0), "{len}");
    }
}

#[test]
fn chunk_spans_end_at_the_declared_length() {
    let s = store(2 * K + 5);
    assert_eq!(s.chunk_span(0), Some(0..K));
    assert_eq!(s.chunk_span(1), Some(K..2 * K));
    assert_eq!(s.chunk_span(2), Some(2 * K..2 * K + 5));
    for past in [3, 65_536, usize::MAX / K + 1, usize::MAX] {
        assert_eq!(s.chunk_span(past), None, "{past}");
    }
    assert_eq!(store(2 * K).chunk_span(1), Some(K..2 * K));
}

#[test]
fn supply_takes_the_last_index_and_refuses_the_count_and_overflowing_indices() {
    let data = file(2 * K + 5);
    let mut s = store(data.len());
    assert_eq!(give(&mut s, &data, 2), Ok(()));
    // 65,536 × CHUNK overflows a 32-bit usize; usize::MAX / CHUNK + 1 overflows any usize.
    for index in [3, 4, 65_536, usize::MAX / K + 1, usize::MAX] {
        assert_eq!(
            s.supply(index, &data[..5]),
            Err(SupplyError::ChunkIndex { index, count: 3 }),
            "{index}"
        );
    }
    assert_eq!(held(&s), [2]);
    let mut empty = store(0);
    assert_eq!(
        empty.supply(0, &[]),
        Err(SupplyError::ChunkIndex { index: 0, count: 0 })
    );
}

#[test]
fn supply_takes_exactly_the_chunk_length_and_refuses_one_byte_more_or_less() {
    let data = file(2 * K + 5);
    let long = file(K + 1);
    let cases = [
        (0, &long[..K - 1], K),
        (0, &long[..K + 1], K),
        (2, &long[..4], 5),
        (2, &long[..6], 5),
        (2, &long[..0], 5),
    ];
    let mut s = store(data.len());
    for (index, bytes, expected) in cases {
        assert_eq!(
            s.supply(index, bytes),
            Err(SupplyError::ChunkLength {
                expected,
                got: bytes.len()
            }),
            "{index} {}",
            bytes.len()
        );
    }
    assert_eq!(held(&s), [0usize; 0]);
    assert_eq!(give(&mut s, &data, 0), Ok(()));
    assert_eq!(give(&mut s, &data, 2), Ok(()));
    assert_eq!(held(&s), [0, 2]);
    // A length that is a whole number of chunks: the last chunk is a full CHUNK.
    let whole = file(2 * K);
    let mut s = store(whole.len());
    assert_eq!(
        s.supply(1, &whole[K..2 * K - 1]),
        Err(SupplyError::ChunkLength {
            expected: K,
            got: K - 1
        })
    );
    assert_eq!(give(&mut s, &whole, 1), Ok(()));
}

#[test]
fn a_held_chunk_is_no_progress_and_the_store_keeps_its_bytes() {
    let data = file(K + 5);
    let mut s = holding(&data, &[1]);
    assert_eq!(give(&mut s, &data, 1), Err(SupplyError::NoProgress));
    assert_eq!(s.supply(1, b"xxxxx"), Err(SupplyError::NoProgress));
    assert_eq!(held(&s), [1]);
    assert_eq!(
        s.read(K..K + 5).map(|b| b.map(|b| b.to_vec())),
        Ok(Some(data[K..].to_vec()))
    );
}

/// The checks run in the order index, length, held: each refusal names the first that fails.
#[test]
fn supply_checks_the_index_then_the_length_then_whether_it_is_held() {
    let data = file(K + 5);
    let mut s = holding(&data, &[1]);
    assert_eq!(
        s.supply(2, b"x"),
        Err(SupplyError::ChunkIndex { index: 2, count: 2 })
    );
    assert_eq!(
        s.supply(1, b"x"),
        Err(SupplyError::ChunkLength {
            expected: 5,
            got: 1
        })
    );
    assert_eq!(s.supply(1, b"xxxxx"), Err(SupplyError::NoProgress));
}

#[test]
fn a_range_outside_the_declared_length_is_none_and_asks_for_nothing() {
    let s = store(2 * K);
    let cases = [
        0..2 * K + 1,
        2 * K..2 * K + 1,
        2 * K + 1..2 * K + 1,
        Range { start: 5, end: 4 },
        usize::MAX..usize::MAX,
    ];
    for r in cases {
        assert_eq!(s.read(r.clone()), Ok(None), "{r:?}");
    }
}

#[test]
fn an_empty_range_within_the_length_needs_no_chunk() {
    let s = store(2 * K);
    for at in [0, K, 2 * K] {
        assert_eq!(s.read(at..at), Ok(Some(FileSlice::Borrowed(&[]))), "{at}");
    }
    assert_eq!(store(0).read(0..0), Ok(Some(FileSlice::Borrowed(&[]))));
}

/// `NeedData` names the missing chunks the range touches, ascending, and none outside it.
#[test]
fn need_data_names_only_the_missing_chunks_of_the_range() {
    let data = file(3 * K + 5);
    let none = holding(&data, &[]);
    let middle = holding(&data, &[1]);
    let cases: [(&FileBytes, Range<usize>, &[usize]); 9] = [
        (&none, 0..1, &[0]),
        (&none, 0..K, &[0]),
        (&none, K - 1..K, &[0]),
        (&none, K..K + 1, &[1]),
        (&none, K - 1..K + 1, &[0, 1]),
        (&none, 1..3 * K + 5, &[0, 1, 2, 3]),
        (&none, 3 * K + 4..3 * K + 5, &[3]),
        (&middle, K - 1..2 * K + 1, &[0, 2]),
        (&middle, 2 * K - 1..2 * K + 1, &[2]),
    ];
    for (s, r, chunks) in cases {
        assert_eq!(
            s.read(r.clone()),
            Err(need(chunks)),
            "{r:?} held {:?}",
            held(s)
        );
    }
}

#[test]
fn a_range_in_one_chunk_is_borrowed_and_across_chunks_is_copied() {
    let data = file(3 * K + 5);
    let s = holding(&data, &[0, 1, 2, 3]);
    let cases = [
        (0..1, false),
        (0..K, false),
        (K..2 * K, false),
        (K + 3..K + 9, false),
        (3 * K..3 * K + 5, false),
        (K - 1..K + 1, true),
        (0..3 * K + 5, true),
        (2 * K - 2..3 * K + 1, true),
    ];
    for (r, copied) in cases {
        let got = s.read(r.clone()).expect("held").expect("in range");
        assert_eq!(matches!(got, FileSlice::Copied(_)), copied, "{r:?}");
        assert_eq!(&*got, &data[r.clone()], "{r:?}");
    }
}

#[test]
fn a_read_after_the_missing_chunks_are_supplied_returns_the_bytes() {
    let data = file(2 * K + 5);
    let mut s = store(data.len());
    let r = K - 3..2 * K + 2;
    let Err(SyntaxError::NeedData(set)) = s.read(r.clone()) else {
        panic!("needs chunks");
    };
    assert_eq!(set.as_slice(), [0, 1, 2]);
    for &i in set.as_slice() {
        give(&mut s, &data, i).expect("supplied");
    }
    assert_eq!(
        s.read(r.clone()).map(|b| b.map(|b| b.to_vec())),
        Ok(Some(data[r].to_vec()))
    );
}

/// A gauge that refuses every check from its `refuse_from`-th read on (0-based).
struct Refusing {
    reads: AtomicUsize,
    refuse_from: usize,
}

impl Gauge for Refusing {
    fn counted(&self) -> usize {
        if self.reads.fetch_add(1, SeqCst) >= self.refuse_from {
            usize::MAX
        } else {
            0
        }
    }

    fn hard_cap(&self) -> usize {
        SOFT_CAP_MARGIN.saturating_add(usize::MAX / 2)
    }
}

/// Installs a gauge in this test thread's meter refusing from read `k` on.
fn refuse_from(k: usize) -> &'static Refusing {
    let gauge: &'static Refusing = Box::leak(Box::new(Refusing {
        reads: AtomicUsize::new(0),
        refuse_from: k,
    }));
    mem::meter()
        .install(gauge)
        .expect("one gauge per test thread");
    gauge
}

#[test]
fn a_refused_charge_on_supply_is_memory_and_leaves_the_store_unchanged() {
    let data = file(K + 5);
    let mut s = holding(&data, &[0]);
    let gauge = refuse_from(0);
    assert_eq!(give(&mut s, &data, 1), Err(SupplyError::Memory));
    assert!(gauge.reads.load(SeqCst) >= 1, "the supply charged");
    assert_eq!(held(&s), [0]);
}

#[test]
fn a_refused_charge_on_read_is_the_memory_limit() {
    let data = file(2 * K);
    let all = holding(&data, &[0, 1]);
    let none = holding(&data, &[]);
    let gauge = refuse_from(0);
    let memory = Err(SyntaxError::LimitExceeded("memory"));
    // The cross-chunk copy and the list of missing chunks both charge.
    assert_eq!(all.read(K - 1..K + 1), memory);
    assert_eq!(none.read(0..1), memory);
    let reads = gauge.reads.load(SeqCst);
    assert!(reads >= 2, "both reads charged");
    // A read within one held chunk borrows and charges nothing.
    assert_eq!(all.read(0..K).map(|b| b.map(|b| b.len())), Ok(Some(K)));
    assert_eq!(gauge.reads.load(SeqCst), reads);
}

#[test]
fn display_texts() {
    let cases = [
        (
            SupplyError::ChunkIndex { index: 4, count: 3 }.to_string(),
            "chunk 4 is past the file's 3 chunks",
        ),
        (
            SupplyError::ChunkLength {
                expected: 5,
                got: 6,
            }
            .to_string(),
            "chunk of 6 bytes where 5 are expected",
        ),
        (
            SupplyError::NoProgress.to_string(),
            "chunk already supplied",
        ),
        (SupplyError::Memory.to_string(), "limit exceeded: memory"),
        (need(&[0, 2]).to_string(), "file bytes needed: 2 chunks"),
        (need(&[3]).to_string(), "file bytes needed: 1 chunk"),
    ];
    for (got, want) in cases {
        assert_eq!(got, want);
    }
}

/// A length within one CHUNK of `usize::MAX` (only an unclamped caller can declare it): the last
/// chunk's span ends at the length without overflow, the host can supply it, and the read that
/// named it then returns its bytes (R1.1).
#[test]
fn the_last_chunk_of_a_length_near_usize_max_has_a_span_and_can_be_supplied() {
    let limits = Limits {
        max_file_size: usize::MAX,
        ..Limits::default()
    };
    let mut s = FileBytes::new(usize::MAX as u64, &limits).expect("at the limit");
    let last = s.chunk_count() - 1;
    let start = last * K;
    let tail = usize::MAX - start;
    assert_eq!(s.chunk_span(last), Some(start..usize::MAX));
    assert_eq!(s.chunk_span(last + 1), None);
    let range = usize::MAX - 1..usize::MAX;
    assert_eq!(s.read(range.clone()), Err(need(&[last])));
    let bytes = vec![7u8; tail + 1];
    assert_eq!(
        s.supply(last, &bytes),
        Err(SupplyError::ChunkLength {
            expected: tail,
            got: tail + 1
        })
    );
    assert_eq!(s.supply(last, &bytes[..tail]), Ok(()));
    assert_eq!(
        s.read(range).map(|b| b.map(|b| b.to_vec())),
        Ok(Some(vec![7]))
    );
}

/// The copy is charged, then the map node is refused: the store is still unchanged (R1.3).
#[test]
fn a_refused_node_charge_after_the_copy_leaves_the_store_unchanged() {
    let data = file(K + 5);
    let mut s = holding(&data, &[0]);
    let gauge = refuse_from(1);
    assert_eq!(give(&mut s, &data, 1), Err(SupplyError::Memory));
    assert_eq!(gauge.reads.load(SeqCst), 2, "the copy, then the node");
    assert_eq!(held(&s), [0]);
}
