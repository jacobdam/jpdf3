//! The global allocator's counter and cap (ADR 0017 §1): the only hand-written `unsafe` in jpdf
//! (CONSTITUTION 3). PROTECTED: only the owner changes this file, and the judge accepts `unsafe`
//! here only in the forms ops/judge/policy.py lists. Every method passes its own arguments to the
//! same method of `std::alloc::System`. The counting around it must never panic (a global
//! allocator that unwinds is undefined behavior), so it uses only atomics and checked,
//! saturating or wrapping arithmetic.
#![allow(unsafe_code)]

use std::alloc::{GlobalAlloc, Layout, System};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Counts the bytes Rust's global allocator hands out (`Layout::size`, so not the C allocator's
/// own overhead) and refuses, by returning null, a request that would take the count past its
/// cap (ADR 0017 §1). Installed with `#[global_allocator]`.
#[derive(Debug)]
pub struct CappedAlloc {
    cap: AtomicUsize,
    used: AtomicUsize,
    peak: AtomicUsize,
}

impl CappedAlloc {
    /// An allocator that hands out at most `cap` bytes at a time: the hard cap `H`.
    pub const fn new(cap: usize) -> Self {
        Self {
            cap: AtomicUsize::new(cap),
            used: AtomicUsize::new(0),
            peak: AtomicUsize::new(0),
        }
    }

    /// Lowers the cap to `bytes` if that is lower; a higher value leaves it as it is, so the cap
    /// never goes up (ADR 0017 §1: a front end may lower it, never raise it).
    pub fn lower_cap(&self, bytes: usize) {
        self.cap.fetch_min(bytes, Relaxed);
    }

    /// The cap in bytes.
    pub fn cap(&self) -> usize {
        self.cap.load(Relaxed)
    }

    /// The bytes handed out and not freed yet.
    pub fn used(&self) -> usize {
        self.used.load(Relaxed)
    }

    /// The highest value `used` has had.
    pub fn peak(&self) -> usize {
        self.peak.load(Relaxed)
    }

    /// Adds `bytes` to the count, or returns false (and adds nothing) when the sum would pass
    /// the cap or overflow. Zero bytes always pass: a shrinking `realloc` charges nothing, even
    /// when a lowered cap is below the count.
    fn charge(&self, bytes: usize) -> bool {
        if bytes == 0 {
            return true;
        }
        let cap = self.cap.load(Relaxed);
        let fits = |used: usize| used.checked_add(bytes).filter(|&sum| sum <= cap);
        match self.used.try_update(Relaxed, Relaxed, fits) {
            Ok(before) => {
                // `fits` accepted `before + bytes`, so it can't wrap.
                self.peak.fetch_max(before.wrapping_add(bytes), Relaxed);
                true
            }
            Err(_) => false,
        }
    }

    /// Subtracts `bytes` that an earlier `charge` added.
    fn release(&self, bytes: usize) {
        self.used.fetch_sub(bytes, Relaxed);
    }
}

// SAFETY: every method passes its caller's arguments unchanged to the same method of `System`,
// so it meets `GlobalAlloc`'s contract whenever its caller meets it. A refusal returns null
// without calling `System`, which the contract allows for any request (for `realloc`, the old
// block stays valid and owned by the caller).
unsafe impl GlobalAlloc for CappedAlloc {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        if !self.charge(layout.size()) {
            return null_mut();
        }
        // SAFETY: the caller's `alloc` contract (a non-zero size) is passed on unchanged.
        let ptr = unsafe { System.alloc(layout) };
        if ptr.is_null() {
            self.release(layout.size());
        }
        ptr
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        if !self.charge(layout.size()) {
            return null_mut();
        }
        // SAFETY: as in `alloc`.
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if ptr.is_null() {
            self.release(layout.size());
        }
        ptr
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller passes a block this allocator handed out (so `System` did), with the
        // layout it was allocated with.
        unsafe { System.dealloc(ptr, layout) };
        self.release(layout.size());
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let old_size = layout.size();
        let grow = new_size.saturating_sub(old_size);
        if !self.charge(grow) {
            return null_mut();
        }
        // SAFETY: the caller's `realloc` contract is passed on unchanged.
        let new_ptr = unsafe { System.realloc(ptr, layout, new_size) };
        if new_ptr.is_null() {
            self.release(grow);
        } else {
            self.release(old_size.saturating_sub(new_size));
        }
        new_ptr
    }
}
