//! The library target of the `cargo xtask mem-lint` fixture (specs/tooling/mem-lint.md).
#![forbid(unsafe_code)]
#[path = "../calls.rs"]
mod calls;
pub use calls::*;
