//! jpdf-backends — see PLAN.md §2.3 and §3: the default implementations of the
//! `jpdf-traits` backend traits, one Cargo feature per adapter. Each adapter passes its trait's
//! `jpdf_traits::conformance` suite in its own tests.
#![forbid(unsafe_code)]

#[cfg(feature = "miniz-oxide")]
mod flate;

#[cfg(feature = "miniz-oxide")]
pub use flate::MinizFlate;
