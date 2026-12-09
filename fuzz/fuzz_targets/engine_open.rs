//! Arbitrary bytes into `Document::open_vec`, the path behind `jpdf-cli info` (its store's
//! chunks are views of the one buffer, `FileBytes::from_vec`).
//! Spec: specs/tooling/fuzz.md. Seeds: `cargo xtask fuzz` writes them from jpdf-testgen.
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
    // Any result is fine; a panic, abort, timeout or > 2 GiB RSS is the bug.
    let _ = Document::open_vec(data.to_vec(), &Limits::default());
});
