//! The safe part of `jpdf-alloc`. Every Rust file of the crate but `lib.rs` and `sys.rs` starts
//! with the attribute below (ops/judge/policy.py).
#![forbid(unsafe_code)]

use jpdf_mem::Gauge;

use crate::CappedAlloc;

/// One MiB (2^20 bytes), the unit a front end lowers the cap in (`JPDF_MEM_CAP_MIB`).
pub const MIB: usize = 1_048_576;

/// The hard cap `H`: 1536 MiB (ADR 0017 §1). A binary that holds the engine installs
/// `CappedAlloc::new(HARD_CAP)` and may lower the cap, never raise it. The 512 MiB below the
/// judge's 2 GiB address-space limit is for what the counter doesn't see (the binary, thread
/// stacks, the C allocator's own overhead), which `cargo xtask limits` will measure (task 8).
pub const HARD_CAP: usize = 1_610_612_736;

/// The fuzz targets' hard cap: 1024 MiB (ADR 0017 §1). The judge fuzzes AddressSanitizer
/// builds under `-rss_limit_mb=2048`, and ASan's shadow memory, redzones and quarantine come on
/// top of the counted bytes, so at `HARD_CAP` libFuzzer could report an out-of-memory crash on
/// an input the cap handles. Every target in `fuzz/` installs `CappedAlloc::new(FUZZ_CAP)`
/// (specs/tooling/fuzz.md).
pub const FUZZ_CAP: usize = 1_073_741_824;

/// The process's memory gauge for `jpdf-mem` (ADR 0017 §2): the counted bytes are the
/// allocator's live bytes and the hard cap is its current cap, so `jpdf-mem`'s soft cap
/// `S = H − 128 MiB` follows a lowered cap. Both are single atomic loads: they never allocate
/// or call back into a meter (`jpdf_mem::Gauge`'s rule).
impl Gauge for CappedAlloc {
    fn counted(&self) -> usize {
        self.used()
    }

    fn hard_cap(&self) -> usize {
        self.cap()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hard_cap_is_1536_mib() {
        assert_eq!(Some(HARD_CAP), MIB.checked_mul(1536));
        assert_eq!(MIB, 1 << 20);
    }

    #[test]
    fn the_fuzz_cap_is_1024_mib() {
        assert_eq!(Some(FUZZ_CAP), MIB.checked_mul(1024));
    }
}
