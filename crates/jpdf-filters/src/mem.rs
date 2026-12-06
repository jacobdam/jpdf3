//! jpdf-filters' one charging path: every runtime-sized allocation of the crate's non-test code
//! goes through this wrapper over `jpdf-mem` (ADR 0017 §2; docs/PRINCIPLES.md P8;
//! specs/core/filters.md, Limits). A refused charge, whatever its `MemError` variant, is
//! `FilterError::LimitExceeded("memory")`.

use jpdf_mem::{MemError, Meter};

use crate::error::FilterError;

/// The error every refused charge maps to (ADR 0017 §2).
pub(crate) const MEMORY: FilterError = FilterError::LimitExceeded("memory");

fn refused(_: MemError) -> FilterError {
    MEMORY
}

/// The process's meter (`jpdf_mem::global()`).
#[cfg(not(test))]
fn meter() -> &'static Meter<'static> {
    jpdf_mem::global()
}

/// Unit tests get one meter per test thread, so a fake gauge installed by one test (once per
/// meter) never sees another test's reservations. The wrapper is the same in both builds.
#[cfg(test)]
pub(crate) fn meter() -> &'static Meter<'static> {
    thread_local! {
        static METER: &'static Meter<'static> = Box::leak(Box::new(Meter::new()));
    }
    METER.with(|m| *m)
}

/// `n` zero bytes in a buffer of exactly that capacity: a stage's output, sized by its counting
/// pass before it is allocated, so it never grows.
pub(crate) fn zeroed(n: usize) -> Result<Vec<u8>, FilterError> {
    meter().try_filled(0, n).map_err(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mem_error_is_the_memory_limit() {
        for e in [
            MemError::SoftCap { requested: 7 },
            MemError::Alloc,
            MemError::Overflow,
        ] {
            assert_eq!(refused(e), FilterError::LimitExceeded("memory"), "{e:?}");
        }
        assert_eq!(MEMORY.to_string(), "limit exceeded: memory");
    }
}
