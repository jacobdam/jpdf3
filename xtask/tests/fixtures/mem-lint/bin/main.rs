//! The binary target of the `cargo xtask mem-lint` fixture (specs/tooling/mem-lint.md): the
//! same calls, compiled as the binary's own module, so a gate that skips binaries fails.
#![forbid(unsafe_code)]
#[path = "../calls.rs"]
mod calls;

fn main() {
    let _ = calls::allowed(&[], "", 0);
}
