//! The chunk store alone (`jpdf_syntax::FileBytes`, ADR 0045 task 2, specs/core/file-bytes.md).
//! Each input is read through the `jpdf_testgen::store_from_fuzz_bytes` template (a declared
//! length, then supplies and reads), and every answer is checked against a model of the store:
//! the declared length and its chunk count, the set of chunks held and which of them were
//! supplied with flipped bytes.
//! - `new`: `LimitExceeded("file size")` exactly when the length is over `max_file_size` or
//!   doesn't fit `usize` (the second half only on a host whose `usize` is narrower than 64 bits;
//!   the fuzz hosts are 64-bit).
//! - `supply`: the first refusal in the order index, length, held, else `Ok`; a refusal
//!   changes nothing (a chunk supplied again keeps its first bytes).
//! - `read`: `None` for a range out of the length or reversed, an empty borrow for an empty
//!   range, `NeedData` naming exactly the missing chunks of the range in ascending order, else
//!   the bytes supplied, borrowed exactly when the range lies in one chunk.
//!
//! Spec: specs/tooling/fuzz.md.
#![no_main]
#![forbid(unsafe_code)]

use std::collections::BTreeMap;

use jpdf_syntax::{CHUNK, FileBytes, FileSlice, Limits, SupplyError, SyntaxError};
use jpdf_testgen::{StoreOp, store_byte, store_from_fuzz_bytes};
use libfuzzer_sys::fuzz_target;

/// The byte the model expects at `offset` of a chunk supplied flipped or not.
fn expected(offset: usize, flipped: bool) -> u8 {
    store_byte(offset) ^ if flipped { 0xff } else { 0 }
}

/// The global allocator at the fuzz cap, 1024 MiB (ADR 0017 §1): an allocation past it is
/// refused, which aborts, a crash libFuzzer saves. `init` makes it `jpdf-mem`'s gauge, as
/// jpdf-cli does, so the engine's own charges refuse at the soft cap first.
#[global_allocator]
static ALLOC: jpdf_alloc::CappedAlloc = jpdf_alloc::CappedAlloc::new(jpdf_alloc::FUZZ_CAP);

fuzz_target!(init: jpdf_mem::install(&ALLOC).expect("the only install"), |data: &[u8]| {
    let limits = Limits::default();
    let case = store_from_fuzz_bytes(data, CHUNK, limits.max_file_size);
    let fits = usize::try_from(case.declared)
        .ok()
        .filter(|n| *n <= limits.max_file_size);
    let (len, mut store) = match (fits, FileBytes::new(case.declared, &limits)) {
        (Some(len), Ok(store)) => (len, store),
        (None, Err(SyntaxError::LimitExceeded("file size"))) => return,
        (fits, other) => panic!("new({}) with fits {fits:?}: {other:?}", case.declared),
    };
    let count = len.div_ceil(CHUNK);
    assert_eq!(
        (store.len(), store.is_empty(), store.chunk_count()),
        (len, len == 0, count)
    );
    // Chunk index → supplied flipped.
    let mut held: BTreeMap<usize, bool> = BTreeMap::new();

    for op in case.ops {
        match op {
            StoreOp::Supply {
                index,
                len: n,
                flipped,
            } => {
                let span = (index < count).then(|| index * CHUNK..len.min(index * CHUNK + CHUNK));
                assert_eq!(store.chunk_span(index), span, "span of {index}");
                let from = index.wrapping_mul(CHUNK);
                let bytes: Vec<u8> = (0..n)
                    .map(|i| expected(from.wrapping_add(i), flipped))
                    .collect();
                let want = match &span {
                    None => Err(SupplyError::ChunkIndex { index, count }),
                    Some(s) if s.len() != n => Err(SupplyError::ChunkLength {
                        expected: s.len(),
                        got: n,
                    }),
                    Some(_) if held.contains_key(&index) => Err(SupplyError::NoProgress),
                    Some(_) => Ok(()),
                };
                assert_eq!(store.supply(index, &bytes), want, "supply {index} of {n}");
                if want.is_ok() {
                    held.insert(index, flipped);
                }
                assert_eq!(store.is_held(index), held.contains_key(&index));
            }
            StoreOp::Read { start, end } => {
                let got = store.read(start..end);
                if start > end || end > len {
                    assert_eq!(got, Ok(None), "read {start}..{end} of {len}");
                    continue;
                }
                if start == end {
                    assert_eq!(got, Ok(Some(FileSlice::Borrowed(&[]))), "empty {start}");
                    continue;
                }
                let (first, last) = (start / CHUNK, (end - 1) / CHUNK);
                let missing: Vec<usize> = (first..=last)
                    .filter(|i| !held.contains_key(i))
                    .collect();
                match got {
                    Err(SyntaxError::NeedData(set)) => {
                        assert_eq!(set.as_slice(), missing, "need of {start}..{end}");
                    }
                    Ok(Some(slice)) => {
                        assert!(missing.is_empty(), "read {start}..{end} past {missing:?}");
                        assert_eq!(
                            matches!(slice, FileSlice::Borrowed(_)),
                            first == last,
                            "borrowed {start}..{end}"
                        );
                        assert_eq!(slice.len(), end - start);
                        for (offset, byte) in (start..end).zip(slice.iter()) {
                            let flipped = held.get(&(offset / CHUNK)).copied().unwrap_or(false);
                            assert_eq!(*byte, expected(offset, flipped), "byte {offset}");
                        }
                    }
                    other => panic!("read {start}..{end}: {other:?}"),
                }
            }
        }
    }
});
