//! `jpdf-alloc`: the counting and capping global allocator (ADR 0017 §1, P8). Its
//! `GlobalAlloc` impl is in `sys.rs`, CONSTITUTION 3's allocator exception and a protected file.
//! Everything else is in `safe.rs` and its modules, which forbid `unsafe_code`, as every other
//! Rust file of the crate does (ops/judge/policy.py).
#![deny(unsafe_code)]

mod safe;
mod sys;

pub use sys::CappedAlloc;
