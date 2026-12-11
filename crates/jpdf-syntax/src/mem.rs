//! jpdf-syntax's one charging path: every runtime-sized allocation of the crate's non-test code
//! goes through these wrappers over `jpdf-mem` (ADR 0017 §2, task 4; docs/PRINCIPLES.md P8;
//! specs/core/syntax-memory.md). A refused charge, whatever its `MemError` variant, is
//! `SyntaxError::LimitExceeded("memory")`.

use std::collections::{BTreeMap, HashMap};
use std::hash::{BuildHasher, Hash};
use std::sync::Arc;

use jpdf_mem::{MemError, Meter, Reservation};

use crate::error::SyntaxError;

/// The error every refused charge maps to (ADR 0017 §2).
pub(crate) const MEMORY: SyntaxError = SyntaxError::LimitExceeded("memory");

fn refused(_: MemError) -> SyntaxError {
    MEMORY
}

/// The process's meter (`jpdf_mem::global()`).
#[cfg(not(test))]
fn meter() -> &'static Meter<'static> {
    jpdf_mem::global()
}

/// Unit tests get one meter per test thread, so a fake gauge installed by one test (once per
/// meter, `jpdf-mem` item 1) never sees another test's reservations
/// (specs/core/syntax-memory.md, Tests). Every charging wrapper is the same in both builds.
#[cfg(test)]
pub(crate) fn meter() -> &'static Meter<'static> {
    thread_local! {
        static METER: &'static Meter<'static> = Box::leak(Box::new(Meter::new()));
    }
    METER.with(|m| *m)
}

/// Calls of the charging wrappers below (every one but `checkpoint`) in this test thread, so a
/// test can pin which operations charge (specs/core/syntax-memory.md, Tests). Not compiled
/// outside tests.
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

/// The memory checkpoint of every input loop (P8): fails once the counted and reserved bytes
/// alone pass the soft cap.
pub(crate) fn checkpoint() -> Result<(), SyntaxError> {
    meter().checkpoint().map_err(refused)
}

pub(crate) fn push<T>(v: &mut Vec<T>, x: T) -> Result<(), SyntaxError> {
    charged();
    meter().try_push(v, x).map_err(refused)
}

pub(crate) fn with_capacity<T>(n: usize) -> Result<Vec<T>, SyntaxError> {
    charged();
    meter().try_with_capacity(n).map_err(refused)
}

pub(crate) fn extend_from_slice<T: Copy>(v: &mut Vec<T>, s: &[T]) -> Result<(), SyntaxError> {
    charged();
    meter().try_extend_from_slice(v, s).map_err(refused)
}

/// Appends `s` with `v` grown as one `push` per element would grow it: by doubling its capacity
/// (from the smallest non-zero one), each step admitted, until `s` fits. So the buffer ends at
/// the capacity the pushes would reach, never past it: `extend_from_slice` grows to
/// `max(len + s.len(), 2 × capacity)`, which a span that doesn't start at a power of two puts off
/// the doubling sequence (#1456: a 32 MiB − 4096 string then held more than its 32 MiB buffer).
pub(crate) fn extend_as_pushed<T: Copy>(v: &mut Vec<T>, s: &[T]) -> Result<(), SyntaxError> {
    charged();
    let m = meter();
    loop {
        let spare = v.capacity().saturating_sub(v.len());
        if spare >= s.len() {
            break;
        }
        // One more than the spare room: the capacity doubles, as a push into a full buffer's.
        m.try_reserve(v, spare.saturating_add(1)).map_err(refused)?;
    }
    m.try_extend_from_slice(v, s).map_err(refused)
}

pub(crate) fn boxed<T>(x: T) -> Result<Box<T>, SyntaxError> {
    charged();
    meter().try_box(x).map_err(refused)
}

pub(crate) fn arc<T>(x: T) -> Result<Arc<T>, SyntaxError> {
    charged();
    meter().try_arc(x).map_err(refused)
}

pub(crate) fn btree_insert<K: Ord, V>(
    map: &mut BTreeMap<K, V>,
    k: K,
    v: V,
) -> Result<Option<V>, SyntaxError> {
    charged();
    meter().try_btree_insert(map, k, v).map_err(refused)
}

pub(crate) fn hash_insert<K: Eq + Hash, V, S: BuildHasher>(
    map: &mut HashMap<K, V, S>,
    k: K,
    v: V,
) -> Result<Option<V>, SyntaxError> {
    charged();
    meter().try_hash_insert(map, k, v).map_err(refused)
}

/// Room for std code that allocates on its own (the stable sort's scratch buffer), held until
/// the reservation drops.
pub(crate) fn admit(bytes: usize) -> Result<Reservation<'static>, SyntaxError> {
    charged();
    meter().admit(bytes).map_err(refused)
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
            assert_eq!(refused(e), SyntaxError::LimitExceeded("memory"), "{e:?}");
        }
        assert_eq!(MEMORY.to_string(), "limit exceeded: memory");
    }
}
