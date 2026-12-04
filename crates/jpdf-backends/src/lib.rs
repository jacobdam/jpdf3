//! jpdf-backends — see PLAN.md §2.3 and §3: the default implementations of the
//! `jpdf-traits` backend traits, one Cargo feature per adapter. Each adapter passes its trait's
//! `jpdf_traits::conformance` suite in its own tests.
#![forbid(unsafe_code)]

#[cfg(feature = "own-crypto")]
mod crypto;
#[cfg(feature = "miniz-oxide")]
mod flate;

#[cfg(feature = "own-crypto")]
pub use crypto::OwnCrypto;

#[cfg(feature = "miniz-oxide")]
pub use flate::MinizFlate;
