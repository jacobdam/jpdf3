//! jpdf-traits' one charging path: every runtime-sized allocation of the crate's runtime
//! modules goes through these wrappers over `jpdf-mem` (ADR 0017 §2, task 5;
//! docs/PRINCIPLES.md P8; specs/core/runtime-memory.md). A refused charge, whatever its
//! `MemError` variant, is `BackendError::LimitExceeded("memory")`.

use jpdf_mem::{MemError, Meter};

use crate::error::BackendError;

/// The error every refused charge maps to (ADR 0017 §2).
pub(crate) const MEMORY: BackendError = BackendError::LimitExceeded("memory");

fn refused(_: MemError) -> BackendError {
    MEMORY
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

/// Calls of the charging wrappers below (every one but `checkpoint`) in this test thread, so a
/// test can pin which operations charge. Not compiled outside tests.
#[cfg(test)]
pub(crate) fn charges() -> usize {
    CHARGES.with(std::cell::Cell::get)
}

#[cfg(test)]
thread_local! {
    static CHARGES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

fn charged() {
    #[cfg(test)]
    CHARGES.with(|c| c.set(c.get().saturating_add(1)));
}

/// The memory checkpoint of every loop over input that allocates (P8): fails once the counted
/// and reserved bytes alone pass the soft cap.
pub(crate) fn checkpoint() -> Result<(), BackendError> {
    meter().checkpoint().map_err(refused)
}

pub(crate) fn push<T>(v: &mut Vec<T>, x: T) -> Result<(), BackendError> {
    charged();
    meter().try_push(v, x).map_err(refused)
}

pub(crate) fn with_capacity<T>(n: usize) -> Result<Vec<T>, BackendError> {
    charged();
    meter().try_with_capacity(n).map_err(refused)
}

pub(crate) fn extend_from_slice<T: Copy>(v: &mut Vec<T>, s: &[T]) -> Result<(), BackendError> {
    charged();
    meter().try_extend_from_slice(v, s).map_err(refused)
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
            assert_eq!(refused(e), BackendError::LimitExceeded("memory"), "{e:?}");
        }
        assert_eq!(MEMORY.to_string(), "limit exceeded: memory");
    }
}
