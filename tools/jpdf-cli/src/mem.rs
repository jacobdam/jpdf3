//! jpdf-cli's charging path for its input-sized allocations: the argument list and the file
//! buffer go through these wrappers over `jpdf-mem` (ADR 0017 §2, task 5; docs/PRINCIPLES.md
//! P8; specs/core/runtime-memory.md item 4). A refused charge, whatever its `MemError`
//! variant, is the failure `limit exceeded: memory`, exit 2.

use jpdf_mem::{MemError, Meter};

use crate::Failure;

/// The message of every refused charge (ADR 0017 §2): `jpdf-cli: limit exceeded: memory`.
pub(crate) const MEMORY: &str = "limit exceeded: memory";

fn refused(_: MemError) -> Failure {
    Failure::usage(MEMORY)
}

/// The process's meter (`jpdf_mem::global()`).
#[cfg(not(test))]
fn meter() -> &'static Meter<'static> {
    jpdf_mem::global()
}

/// Unit tests get one meter per test thread, so a fake gauge installed by one test (once per
/// meter) never sees another test's reservations (specs/core/runtime-memory.md, Tests). Every
/// charging wrapper is the same in both builds.
#[cfg(test)]
pub(crate) fn meter() -> &'static Meter<'static> {
    thread_local! {
        static METER: &'static Meter<'static> = Box::leak(Box::new(Meter::new()));
    }
    METER.with(|m| *m)
}

/// The memory checkpoint of every loop over input that allocates (P8).
pub(crate) fn checkpoint() -> Result<(), Failure> {
    meter().checkpoint().map_err(refused)
}

pub(crate) fn with_capacity<T>(n: usize) -> Result<Vec<T>, Failure> {
    meter().try_with_capacity(n).map_err(refused)
}

pub(crate) fn extend_from_slice<T: Copy>(v: &mut Vec<T>, s: &[T]) -> Result<(), Failure> {
    meter().try_extend_from_slice(v, s).map_err(refused)
}

pub(crate) fn collect<T, I: IntoIterator<Item = T>>(iter: I) -> Result<Vec<T>, Failure> {
    meter().try_collect(iter).map_err(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mem_error_is_the_memory_failure() {
        for e in [
            MemError::SoftCap { requested: 7 },
            MemError::Alloc,
            MemError::Overflow,
        ] {
            let f = refused(e);
            assert_eq!((f.code, f.message.as_str()), (2, MEMORY), "{e:?}");
        }
    }
}
