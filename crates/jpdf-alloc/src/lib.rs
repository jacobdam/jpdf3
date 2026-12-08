//! `jpdf-alloc`: the counting and capping global allocator (ADR 0017 §1, P8). Its
//! `GlobalAlloc` impl is in `sys.rs`, CONSTITUTION 3's allocator exception and a protected file.
//! Everything else (the hard caps `H` and `FUZZ_CAP`, and the `jpdf_mem::Gauge` impl) is in `safe.rs` and its
//! modules, which forbid `unsafe_code`, as every other Rust file of the crate does
//! (ops/judge/policy.py). Spec: specs/core/allocator.md.
#![deny(unsafe_code)]

mod safe;
mod sys;

pub use sys::CappedAlloc;

// ops/judge/policy.py wants `pub use sys::CappedAlloc;` first: this comment keeps rustfmt from
// sorting the lines below above it.
pub use safe::{FUZZ_CAP, HARD_CAP, MIB};
