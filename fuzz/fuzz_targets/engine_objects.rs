//! Fuzzed object bodies inside a file whose xref table is always correct
//! (`jpdf_testgen::from_fuzz_chunks`), so even an empty corpus reaches object parsing and the
//! page tree instead of failing at `startxref`. Spec: specs/tooling/fuzz.md.
#![no_main]
#![forbid(unsafe_code)]

use jpdf_engine::{Document, Limits};
use libfuzzer_sys::fuzz_target;

/// The global allocator at the fuzz cap, 1024 MiB (ADR 0017 §1): an allocation past it is
/// refused, which aborts, a crash libFuzzer saves. `init` makes it `jpdf-mem`'s gauge, as
/// jpdf-cli does, so the engine's own charges refuse at the soft cap first.
#[global_allocator]
static ALLOC: jpdf_alloc::CappedAlloc = jpdf_alloc::CappedAlloc::new(jpdf_alloc::FUZZ_CAP);

fuzz_target!(init: jpdf_mem::install(&ALLOC).expect("the only install"), |data: &[u8]| {
    let file = jpdf_testgen::from_fuzz_chunks(data);
    let _ = Document::open_slice(&file, &Limits::default());
});
