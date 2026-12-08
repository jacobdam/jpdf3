//! jpdf-mem — the one fallible charging path for runtime-sized allocations (ADR 0017 §2,
//! docs/PRINCIPLES.md P8; specs/core/memory-charging.md).
//!
//! Every helper admits its request (one at a time, under a lock) against the soft cap
//! `S = H − SOFT_CAP_MARGIN` of an installed [`Gauge`] (the counted bytes plus live
//! reservations plus the request), then allocates, through std's fallible API where one
//! exists. With no gauge installed every soft-cap check passes; a size that overflows (`usize`,
//! or a layout past `isize::MAX`) is still `MemError::Overflow`, and std's `try_reserve` can
//! still refuse.
#![forbid(unsafe_code)]

use std::alloc::Layout;
use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::hash::{BuildHasher, Hash};
use std::mem::size_of;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};

/// The bytes between the soft cap `S` and the hard cap `H` (128 MiB, ADR 0017 §2): room for
/// allocations that don't pass through this crate, so the allocator's own refusal at `H` is
/// reached only by a bug.
pub const SOFT_CAP_MARGIN: usize = 134_217_728;

/// The process's memory counter (ADR 0017 §2). `jpdf-alloc` implements it (task 7); tests
/// implement a fake one. In `admit` (and so in every helper) both methods run while the meter's
/// admission lock is held, so a gauge must not call back into a meter (`admit` or any helper
/// would deadlock); `check`, `checkpoint` and `soft_cap` call the gauge without the lock.
pub trait Gauge: Sync {
    /// Bytes the global allocator has handed out and not taken back.
    fn counted(&self) -> usize;
    /// The hard cap `H`, in bytes.
    fn hard_cap(&self) -> usize;
}

/// A refused charge. Callers map every variant to their own `LimitExceeded("memory")`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemError {
    /// The counted bytes plus reservations plus `requested` would pass the soft cap.
    SoftCap {
        /// The bytes the refused check asked for.
        requested: usize,
    },
    /// std's fallible allocation refused (capacity overflow or the allocator returned null).
    Alloc,
    /// A size in bytes, or the reserved total, overflowed `usize`.
    Overflow,
}

impl fmt::Display for MemError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SoftCap { requested } => {
                write!(f, "memory: soft cap reached ({requested} bytes requested)")
            }
            Self::Alloc => f.write_str("memory: allocation refused"),
            Self::Overflow => f.write_str("memory: size overflow"),
        }
    }
}

impl std::error::Error for MemError {}

/// A second [`install`] (or [`Meter::install`]): the first gauge stays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AlreadyInstalled;

impl fmt::Display for AlreadyInstalled {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("memory gauge already installed")
    }
}

impl std::error::Error for AlreadyInstalled {}

/// Bytes held for code that allocates on its own (ADR 0017 §2, `admit`), released on drop.
#[must_use = "a reservation is released as soon as it is dropped"]
#[derive(Debug)]
pub struct Reservation<'m> {
    reserved: &'m AtomicUsize,
    bytes: usize,
}

impl Reservation<'_> {
    /// The bytes this reservation holds.
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

impl Drop for Reservation<'_> {
    fn drop(&mut self) {
        // The total is an exact sum of live reservations (`admit` refuses an overflow), so it
        // is at least `bytes`; saturating keeps a bug from wrapping it.
        let bytes = self.bytes;
        let _ = self
            .reserved
            .try_update(Ordering::SeqCst, Ordering::SeqCst, |r| {
                Some(r.saturating_sub(bytes))
            });
    }
}

/// An installed gauge (at most one) and the total of live reservations. The free functions
/// use one global meter; tests and later front ends make their own.
pub struct Meter<'g> {
    gauge: OnceLock<&'g dyn Gauge>,
    reserved: AtomicUsize,
    /// Serializes admissions: the gauge read, the check and the reservation are one step
    /// against every other `admit` (spec item 3).
    admitting: Mutex<()>,
    /// Admissions that found the lock taken and waited for it; tests read it to know that a
    /// thread is blocked on the lock (`admits_never_pass_on_the_same_room`).
    #[cfg(test)]
    waited: AtomicUsize,
}

impl fmt::Debug for Meter<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Meter")
            .field("gauge_installed", &self.gauge.get().is_some())
            .field("reserved", &self.reserved())
            .finish()
    }
}

impl Default for Meter<'_> {
    fn default() -> Self {
        Self::new()
    }
}

fn bytes_of<T>(n: usize) -> Result<usize, MemError> {
    n.checked_mul(size_of::<T>()).ok_or(MemError::Overflow)
}

/// std's smallest non-zero `Vec` capacity, so a push loop grows as std's would.
fn min_non_zero_cap<T>() -> usize {
    match size_of::<T>() {
        1 => 8,
        s if s <= 1024 => 4,
        _ => 1,
    }
}

/// `layouts` one after the other as `repr(C)` places them, padded to the largest alignment.
fn c_layout(layouts: &[Layout]) -> Result<Layout, MemError> {
    let mut whole = Layout::new::<()>();
    for &l in layouts {
        whole = whole.extend(l).map_err(|_| MemError::Overflow)?.0;
    }
    Ok(whole.pad_to_align())
}

/// One internal B-tree node (an admission estimate, specs/core/memory-charging.md item 5):
/// std's leaf fields (the parent pointer, `parent_idx` and `len` as `u16`, 11 keys, 11 values)
/// and then 12 edges, laid out in that order as `repr(C)` would. std's leaf has no fixed field
/// order, so its real size can differ.
fn btree_node_bytes<K, V>() -> Result<usize, MemError> {
    let leaf = c_layout(&[
        Layout::new::<usize>(),
        Layout::new::<u16>(),
        Layout::new::<u16>(),
        Layout::new::<[K; 11]>(),
        Layout::new::<[V; 11]>(),
    ])?;
    Ok(c_layout(&[leaf, Layout::new::<[usize; 12]>()])?.size())
}

/// `Arc::new`'s allocation: the strong and weak counts, then `T`, padded as `repr(C)` places
/// them (std's `ArcInner` is `repr(C)` in that order).
fn arc_bytes<T>() -> Result<usize, MemError> {
    Ok(c_layout(&[Layout::new::<[usize; 2]>(), Layout::new::<T>()])?.size())
}

impl<'g> Meter<'g> {
    /// A meter with no gauge and nothing reserved.
    pub const fn new() -> Self {
        Self {
            gauge: OnceLock::new(),
            reserved: AtomicUsize::new(0),
            admitting: Mutex::new(()),
            #[cfg(test)]
            waited: AtomicUsize::new(0),
        }
    }

    /// Installs the gauge; the first call wins.
    pub fn install(&self, gauge: &'g dyn Gauge) -> Result<(), AlreadyInstalled> {
        self.gauge.set(gauge).map_err(|_| AlreadyInstalled)
    }

    /// The total of live reservations, in bytes.
    pub fn reserved(&self) -> usize {
        self.reserved.load(Ordering::SeqCst)
    }

    /// `S = H − SOFT_CAP_MARGIN` (0 when `H` is smaller), or `None` with no gauge.
    pub fn soft_cap(&self) -> Option<usize> {
        self.gauge
            .get()
            .map(|g| g.hard_cap().saturating_sub(SOFT_CAP_MARGIN))
    }

    fn fits(&self, reserved: usize, request: usize) -> bool {
        match self.gauge.get() {
            None => true,
            Some(g) => {
                let soft = g.hard_cap().saturating_sub(SOFT_CAP_MARGIN);
                g.counted().saturating_add(reserved).saturating_add(request) <= soft
            }
        }
    }

    /// Passes when `counted + reserved + request ≤ S` (the sum saturates).
    pub fn check(&self, request: usize) -> Result<(), MemError> {
        if self.fits(self.reserved(), request) {
            Ok(())
        } else {
            Err(MemError::SoftCap { requested: request })
        }
    }

    /// A check of 0 bytes, for loops over input that allocate (P8).
    pub fn checkpoint(&self) -> Result<(), MemError> {
        self.check(0)
    }

    /// Checks `bytes` and reserves them until the reservation drops. Admissions run one at a
    /// time (a lock over the gauge read, the check and the reservation), so two admits never
    /// pass on the same room; an allocation outside this crate between the read and the
    /// reservation is not seen (spec item 3).
    pub fn admit(&self, bytes: usize) -> Result<Reservation<'_>, MemError> {
        let _one_at_a_time = self.lock_admission();
        // Under the lock only releases change the total (they lower it), so a lost swap
        // retries with the lower value. The total is loaded before `fits` reads the gauge, and
        // a helper allocates before it releases: a release seen as missing here was preceded
        // by an allocation the gauge read already counts, so no bytes are seen in neither.
        let mut current = self.reserved();
        loop {
            let next = current.checked_add(bytes).ok_or(MemError::Overflow)?;
            if !self.fits(current, bytes) {
                return Err(MemError::SoftCap { requested: bytes });
            }
            match self.reserved.compare_exchange_weak(
                current,
                next,
                Ordering::SeqCst,
                Ordering::SeqCst,
            ) {
                Ok(_) => {
                    return Ok(Reservation {
                        reserved: &self.reserved,
                        bytes,
                    });
                }
                Err(actual) => current = actual,
            }
        }
    }

    /// Takes the admission lock, waiting for it if another admission holds it. A poisoned lock
    /// guards no data (`()`), so it is taken as it is.
    fn lock_admission(&self) -> MutexGuard<'_, ()> {
        match self.admitting.try_lock() {
            Ok(held) => held,
            Err(TryLockError::Poisoned(p)) => p.into_inner(),
            Err(TryLockError::WouldBlock) => {
                #[cfg(test)]
                self.waited.fetch_add(1, Ordering::SeqCst);
                self.admitting
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
            }
        }
    }

    /// Grows `v`'s capacity to `new_cap` if it is smaller, admitting the growth in bytes.
    fn grow_to<T>(&self, v: &mut Vec<T>, new_cap: usize) -> Result<(), MemError> {
        let growth = match new_cap.checked_sub(v.capacity()) {
            Some(g) if g > 0 => g,
            _ => return Ok(()),
        };
        let _held = self.admit(bytes_of::<T>(growth)?)?;
        let additional = new_cap.checked_sub(v.len()).ok_or(MemError::Overflow)?;
        v.try_reserve_exact(additional).map_err(|_| MemError::Alloc)
    }

    /// A vector with room for exactly `n` elements.
    pub fn try_with_capacity<T>(&self, n: usize) -> Result<Vec<T>, MemError> {
        let mut v = Vec::new();
        self.grow_to(&mut v, n)?;
        Ok(v)
    }

    /// Room for `additional` more elements, grown as std's `reserve` grows (amortized).
    pub fn try_reserve<T>(&self, v: &mut Vec<T>, additional: usize) -> Result<(), MemError> {
        let required = v.len().checked_add(additional).ok_or(MemError::Overflow)?;
        if required <= v.capacity() {
            return Ok(());
        }
        let new_cap = required
            .max(v.capacity().saturating_mul(2))
            .max(min_non_zero_cap::<T>());
        self.grow_to(v, new_cap)
    }

    /// Room for exactly `additional` more elements: the capacity grows to `len + additional`
    /// when it is smaller (no amortized doubling), so a caller can keep a capacity bound. The
    /// vector grows by std's reallocation of its own buffer (a moving one briefly holds both,
    /// as for [`Meter::try_reserve`]), not by a second buffer the caller fills.
    pub fn try_reserve_exact<T>(&self, v: &mut Vec<T>, additional: usize) -> Result<(), MemError> {
        let required = v.len().checked_add(additional).ok_or(MemError::Overflow)?;
        self.grow_to(v, required)
    }

    /// Pushes `x` after making room for it.
    pub fn try_push<T>(&self, v: &mut Vec<T>, x: T) -> Result<(), MemError> {
        self.try_reserve(v, 1)?;
        v.push(x);
        Ok(())
    }

    /// Appends `s` after making room for it. `T: Copy`, copied without calling `Clone`, so no
    /// element owns memory the check didn't see.
    pub fn try_extend_from_slice<T: Copy>(&self, v: &mut Vec<T>, s: &[T]) -> Result<(), MemError> {
        self.try_reserve(v, s.len())?;
        // `copied`, not `extend_from_slice`: a `Copy` type may still have a custom `Clone`,
        // which `extend_from_slice` would call.
        v.extend(s.iter().copied());
        Ok(())
    }

    /// `n` copies of `x` (the fallible `vec![x; n]`).
    pub fn try_filled<T: Copy>(&self, x: T, n: usize) -> Result<Vec<T>, MemError> {
        let mut v = self.try_with_capacity(n)?;
        // `resize_with` copies `x`; `resize` would call a custom `Clone`.
        v.resize_with(n, || x);
        Ok(v)
    }

    /// Collects into a vector: room for the iterator's lower size bound, then one `try_push`
    /// per item.
    pub fn try_collect<T, I: IntoIterator<Item = T>>(&self, iter: I) -> Result<Vec<T>, MemError> {
        let iter = iter.into_iter();
        let mut v = self.try_with_capacity(iter.size_hint().0)?;
        for x in iter {
            self.try_push(&mut v, x)?;
        }
        Ok(v)
    }

    /// Boxes `x` after admitting `size_of::<T>()` (std has no stable fallible `Box`).
    pub fn try_box<T>(&self, x: T) -> Result<Box<T>, MemError> {
        let _held = self.admit(size_of::<T>())?;
        Ok(Box::new(x))
    }

    /// `Arc::new(x)` after admitting its two counts and `T`, with `T`'s alignment padding (no
    /// stable fallible `Arc`).
    pub fn try_arc<T>(&self, x: T) -> Result<Arc<T>, MemError> {
        let _held = self.admit(arc_bytes::<T>()?)?;
        Ok(Arc::new(x))
    }

    /// `map.insert(k, v)` after admitting an estimate of one internal node (no fallible B-tree
    /// API).
    pub fn try_btree_insert<K: Ord, V>(
        &self,
        map: &mut BTreeMap<K, V>,
        k: K,
        v: V,
    ) -> Result<Option<V>, MemError> {
        let _held = self.admit(btree_node_bytes::<K, V>()?)?;
        Ok(map.insert(k, v))
    }

    /// Room for `additional` more entries. When the map must grow, admits an estimate of the
    /// new table (saturating): `buckets × (size_of::<(K, V)>() + 1)`, `buckets` the next power
    /// of two of `2 × (len + additional)`, at least 4.
    pub fn try_hash_reserve<K: Eq + Hash, V, S: BuildHasher>(
        &self,
        map: &mut HashMap<K, V, S>,
        additional: usize,
    ) -> Result<(), MemError> {
        let required = map
            .len()
            .checked_add(additional)
            .ok_or(MemError::Overflow)?;
        if required <= map.capacity() {
            return Ok(());
        }
        let buckets = required
            .saturating_mul(2)
            .checked_next_power_of_two()
            .unwrap_or(usize::MAX)
            .max(4);
        let slot = size_of::<(K, V)>().saturating_add(1);
        let _held = self.admit(buckets.saturating_mul(slot))?;
        map.try_reserve(additional).map_err(|_| MemError::Alloc)
    }

    /// `map.insert(k, v)` after `try_hash_reserve(map, 1)`.
    pub fn try_hash_insert<K: Eq + Hash, V, S: BuildHasher>(
        &self,
        map: &mut HashMap<K, V, S>,
        k: K,
        v: V,
    ) -> Result<Option<V>, MemError> {
        self.try_hash_reserve(map, 1)?;
        Ok(map.insert(k, v))
    }
}

static GLOBAL: Meter<'static> = Meter::new();

/// The process's meter, which the free functions use.
pub fn global() -> &'static Meter<'static> {
    &GLOBAL
}

/// Installs the process's gauge once (ADR 0017 §2); a second call changes nothing.
pub fn install(gauge: &'static dyn Gauge) -> Result<(), AlreadyInstalled> {
    GLOBAL.install(gauge)
}

/// [`Meter::check`] on the global meter.
pub fn check(request: usize) -> Result<(), MemError> {
    GLOBAL.check(request)
}

/// [`Meter::checkpoint`] on the global meter.
pub fn checkpoint() -> Result<(), MemError> {
    GLOBAL.checkpoint()
}

/// [`Meter::admit`] on the global meter.
pub fn admit(bytes: usize) -> Result<Reservation<'static>, MemError> {
    GLOBAL.admit(bytes)
}

/// [`Meter::try_with_capacity`] on the global meter.
pub fn try_with_capacity<T>(n: usize) -> Result<Vec<T>, MemError> {
    GLOBAL.try_with_capacity(n)
}

/// [`Meter::try_reserve`] on the global meter.
pub fn try_reserve<T>(v: &mut Vec<T>, additional: usize) -> Result<(), MemError> {
    GLOBAL.try_reserve(v, additional)
}

/// [`Meter::try_reserve_exact`] on the global meter.
pub fn try_reserve_exact<T>(v: &mut Vec<T>, additional: usize) -> Result<(), MemError> {
    GLOBAL.try_reserve_exact(v, additional)
}

/// [`Meter::try_push`] on the global meter.
pub fn try_push<T>(v: &mut Vec<T>, x: T) -> Result<(), MemError> {
    GLOBAL.try_push(v, x)
}

/// [`Meter::try_extend_from_slice`] on the global meter.
pub fn try_extend_from_slice<T: Copy>(v: &mut Vec<T>, s: &[T]) -> Result<(), MemError> {
    GLOBAL.try_extend_from_slice(v, s)
}

/// [`Meter::try_filled`] on the global meter.
pub fn try_filled<T: Copy>(x: T, n: usize) -> Result<Vec<T>, MemError> {
    GLOBAL.try_filled(x, n)
}

/// [`Meter::try_collect`] on the global meter.
pub fn try_collect<T, I: IntoIterator<Item = T>>(iter: I) -> Result<Vec<T>, MemError> {
    GLOBAL.try_collect(iter)
}

/// [`Meter::try_box`] on the global meter.
pub fn try_box<T>(x: T) -> Result<Box<T>, MemError> {
    GLOBAL.try_box(x)
}

/// [`Meter::try_arc`] on the global meter.
pub fn try_arc<T>(x: T) -> Result<Arc<T>, MemError> {
    GLOBAL.try_arc(x)
}

/// [`Meter::try_btree_insert`] on the global meter.
pub fn try_btree_insert<K: Ord, V>(
    map: &mut BTreeMap<K, V>,
    k: K,
    v: V,
) -> Result<Option<V>, MemError> {
    GLOBAL.try_btree_insert(map, k, v)
}

/// [`Meter::try_hash_reserve`] on the global meter.
pub fn try_hash_reserve<K: Eq + Hash, V, S: BuildHasher>(
    map: &mut HashMap<K, V, S>,
    additional: usize,
) -> Result<(), MemError> {
    GLOBAL.try_hash_reserve(map, additional)
}

/// [`Meter::try_hash_insert`] on the global meter.
pub fn try_hash_insert<K: Eq + Hash, V, S: BuildHasher>(
    map: &mut HashMap<K, V, S>,
    k: K,
    v: V,
) -> Result<Option<V>, MemError> {
    GLOBAL.try_hash_insert(map, k, v)
}

#[cfg(test)]
mod tests;
