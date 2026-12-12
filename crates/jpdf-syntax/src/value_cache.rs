//! The value cache: objects and object-stream tables with their records, one retained total and
//! one recency order (ADR 0046 points 4, 5 and 9 (c); specs/core/resolve-cache.md items 3 and
//! 8). It is not part of `DocState`'s undo log: a result doesn't depend on what it holds, so a
//! restore after `NeedData` and a cancel leave it as it is, removing no cached value and putting
//! back no evicted one. It is the one module beside `doc_state.rs` and `file_bytes.rs` whose
//! state is interior-mutable (specs/tooling/reader-lint.md item 5).
//!
//! **Pinned and evictable.** A value the running job admitted is pinned: never evicted until
//! the job releases it (a take-back, a restore, the next job's `begin`). Every other cached
//! value is evictable and sits in the recency list, least recently used at its head. The list
//! is linked through the map's own slots, so linking, unlinking and moving an entry allocate
//! nothing and can't fail.
//!
//! **Recency.** An evictable value moves to the list's tail when a read looks it up, and a
//! released value joins the tail when it is released (a job's admitted values in their
//! admission order at the next `begin`). A pinned value's reads don't move it: it is not in
//! the list.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::sync::Arc;

use crate::doc_state::{Cached, Key};
use crate::error::SyntaxError;
use crate::mem;
use crate::xref::size_u64;

/// What a map slot holds beyond the entry's pointer, which `CACHE_ENTRY_OVERHEAD` counts with
/// the key: the recency links and the flag, in a B-tree node at least 5/11 full, so 11/5 of
/// their bytes (specs/core/resolve-cache.md item 2; 32 bytes, so 70, on a 64-bit layout).
pub(crate) fn slot_links_cost() -> u64 {
    let links = size_of::<Slot>().saturating_sub(size_of::<Arc<Cached>>());
    size_u64(links).saturating_mul(11) / 5
}

/// One cached value: its entry, and its links in the recency list while it is evictable.
#[derive(Debug)]
struct Slot {
    entry: Arc<Cached>,
    /// In the recency list: the value is evictable (not admitted in the running job).
    linked: bool,
    prev: Option<Key>,
    next: Option<Key>,
}

#[derive(Debug, Default)]
pub(crate) struct ValueCache {
    slots: RefCell<BTreeMap<Key, Slot>>,
    /// The least recently used evictable value.
    head: Cell<Option<Key>>,
    /// The most recently used evictable value.
    tail: Cell<Option<Key>>,
    /// The costs of every cached value ([`Cached::cost`]), pinned or not, added up.
    total: Cell<u64>,
    /// The costs of the evictable values (those in the list), added up.
    evictable_total: Cell<u64>,
}

impl ValueCache {
    /// The entry cached as `key`, if any, with no change of recency (a peek).
    #[cfg(test)]
    pub(crate) fn get(&self, key: Key) -> Option<Arc<Cached>> {
        self.slots.borrow().get(&key).map(|s| Arc::clone(&s.entry))
    }

    /// The entry cached as `key`, if any; an evictable one becomes the most recently used.
    pub(crate) fn lookup(&self, key: Key) -> Option<Arc<Cached>> {
        let mut slots = self.slots.borrow_mut();
        let entry = Arc::clone(&slots.get(&key)?.entry);
        if slots.get(&key).is_some_and(|s| s.linked) {
            self.unlink(&mut slots, key);
            self.link_tail(&mut slots, key);
        }
        Some(entry)
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, key: Key) -> bool {
        self.slots.borrow().contains_key(&key)
    }

    /// The costs of every cached value, added up.
    pub(crate) fn total(&self) -> u64 {
        self.total.get()
    }

    /// `key`, admitted in the running job, is pinned: out of the recency list, so no eviction
    /// removes it until it is released. Nothing happens when it isn't cached.
    pub(crate) fn pin(&self, key: Key) {
        let mut slots = self.slots.borrow_mut();
        if slots.get(&key).is_some_and(|s| s.linked) {
            self.unlink(&mut slots, key);
        }
    }

    /// `key` is no longer admitted in the running job: evictable again, as the most recently
    /// used value. Nothing happens when it isn't cached or is evictable already.
    pub(crate) fn release(&self, key: Key) {
        let mut slots = self.slots.borrow_mut();
        if slots.get(&key).is_some_and(|s| !s.linked) {
            self.link_tail(&mut slots, key);
        }
    }

    /// Caches `entry` as `key`, pinned (the job just admitted it), evicting evictable values,
    /// least recently used first, until the total with it is at most `room`; a value cached
    /// already stays as it is. `Ok(false)` when evicting every evictable value leaves too
    /// little room, with nothing evicted: the caller's admission rule makes that unreachable
    /// (`XrefDocument::fits_job`: the pinned values' costs are the job's admitted total, so with
    /// no evictable value left the total is that, and the rule kept room beside it). A refused
    /// charge for the map's entry caches nothing and evicts nothing.
    pub(crate) fn insert_pinned(
        &self,
        key: Key,
        entry: &Arc<Cached>,
        room: u64,
    ) -> Result<bool, SyntaxError> {
        let mut slots = self.slots.borrow_mut();
        if slots.contains_key(&key) {
            return Ok(true);
        }
        let cost = entry.cost();
        let pinned = self.total.get().saturating_sub(self.evictable_total.get());
        if pinned.saturating_add(cost) > room {
            return Ok(false);
        }
        let slot = Slot {
            entry: Arc::clone(entry),
            linked: false,
            prev: None,
            next: None,
        };
        mem::btree_insert(&mut slots, key, slot)?;
        self.evict(&mut slots, room.saturating_sub(cost));
        self.total.set(self.total.get().saturating_add(cost));
        Ok(true)
    }

    /// Evicts evictable values, least recently used first, until the total is at most `room`
    /// or none is left: room for a non-evictable charge made beside the cache
    /// (`XrefDocument::retain`).
    pub(crate) fn evict_to(&self, room: u64) {
        self.evict(&mut self.slots.borrow_mut(), room);
    }

    fn evict(&self, slots: &mut BTreeMap<Key, Slot>, room: u64) {
        while self.total.get() > room {
            let Some(victim) = self.head.get() else {
                return;
            };
            self.unlink(slots, victim);
            // A head the map doesn't hold would never move: stop rather than spin (no write
            // makes the list and the map disagree).
            let Some(gone) = slots.remove(&victim) else {
                return;
            };
            self.total
                .set(self.total.get().saturating_sub(gone.entry.cost()));
        }
    }

    /// Empties the cache.
    pub(crate) fn clear(&mut self) {
        self.slots.get_mut().clear();
        self.head.set(None);
        self.tail.set(None);
        self.total.set(0);
        self.evictable_total.set(0);
    }

    /// Takes `key` out of the recency list (it must be in it).
    fn unlink(&self, slots: &mut BTreeMap<Key, Slot>, key: Key) {
        let Some(slot) = slots.get_mut(&key) else {
            return;
        };
        let (prev, next) = (slot.prev.take(), slot.next.take());
        slot.linked = false;
        let cost = slot.entry.cost();
        self.evictable_total
            .set(self.evictable_total.get().saturating_sub(cost));
        match prev.and_then(|p| slots.get_mut(&p)) {
            Some(p) => p.next = next,
            None => self.head.set(next),
        }
        match next.and_then(|n| slots.get_mut(&n)) {
            Some(n) => n.prev = prev,
            None => self.tail.set(prev),
        }
    }

    /// Puts `key` (not in the list) at the list's tail.
    fn link_tail(&self, slots: &mut BTreeMap<Key, Slot>, key: Key) {
        let old = self.tail.get();
        let Some(slot) = slots.get_mut(&key) else {
            return;
        };
        slot.linked = true;
        slot.prev = old;
        slot.next = None;
        let cost = slot.entry.cost();
        self.evictable_total
            .set(self.evictable_total.get().saturating_add(cost));
        match old.and_then(|t| slots.get_mut(&t)) {
            Some(t) => t.next = Some(key),
            None => self.head.set(Some(key)),
        }
        self.tail.set(Some(key));
    }

    /// The evictable values, least recently used first (tests).
    #[cfg(test)]
    pub(crate) fn evictable(&self) -> Vec<Key> {
        let slots = self.slots.borrow();
        let mut keys = Vec::new();
        let mut at = self.head.get();
        while let Some(key) = at {
            keys.push(key);
            at = slots.get(&key).and_then(|s| s.next);
        }
        keys
    }

    /// Values cached (tests).
    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        self.slots.borrow().len()
    }
}
