//! A per-thread magazine of free slots in front of the shared list.
//!
//! The shape is Bonwick and Adams' magazine layer (USENIX 2001) and the
//! front-end cache in tcmalloc: a small private stack the owning thread pops
//! and pushes with no atomics, refilled from and spilled to the shared list
//! half a magazine at a time, in one compare-and-swap each way. Moving half
//! leaves the magazine mid-way after every exchange, so a thread that
//! alternates acquire and release at the boundary does not trade on every
//! call.

use std::ptr;

use crate::pool::{ObjectPool, Pooled};

/// A thread's private stash of free slot indices from one pool.
///
/// Handles it hands out are ordinary [`Pooled`] handles. Give one back with
/// [`PoolCache::release`] to keep the slot in the magazine; drop it anywhere,
/// on any thread, and it goes to the shared list as usual.
///
/// Slots in a magazine are invisible to every other thread. Size the pool for
/// `threads * magazine_size` stranded slots on top of the working set, or a
/// thread can see the pool exhausted while another sits on free slots.
#[derive(Debug)]
pub struct PoolCache<'p, T> {
    pool: &'p ObjectPool<T>,
    magazine: Vec<u32>,
    size: usize,
}

impl<'p, T> PoolCache<'p, T> {
    /// A cache holding up to `magazine_size` free slots. The magazine is
    /// allocated here and never grows.
    ///
    /// # Panics
    ///
    /// If `magazine_size` is below 2.
    pub fn new(pool: &'p ObjectPool<T>, magazine_size: usize) -> Self {
        assert!(
            magazine_size >= 2,
            "magazine_size must be at least 2, got {magazine_size}"
        );
        Self {
            pool,
            magazine: Vec::with_capacity(magazine_size),
            size: magazine_size,
        }
    }

    /// Take a slot from the magazine, refilling half a magazine from the
    /// shared list when it is empty. `None` when both are empty.
    #[inline]
    pub fn acquire(&mut self) -> Option<Pooled<'p, T>> {
        if self.magazine.is_empty() && self.pool.pop_chain(self.size / 2, &mut self.magazine) == 0 {
            return None;
        }
        self.magazine
            .pop()
            .map(|i| Pooled::from_index(self.pool, i))
    }

    /// Keep the slot in the magazine, spilling the older half to the shared
    /// list first if the magazine is full.
    ///
    /// # Panics
    ///
    /// If the handle came from a different pool.
    #[inline]
    pub fn release(&mut self, pooled: Pooled<'p, T>) {
        assert!(
            ptr::eq(pooled.pool(), self.pool),
            "PoolCache::release: handle belongs to a different pool"
        );
        if self.magazine.len() == self.size {
            // The bottom of the stack holds the slots released longest ago,
            // the ones least likely to still be in this core's cache.
            let spill = self.size - self.size / 2;
            self.pool.push_chain(&self.magazine[..spill]);
            self.magazine.drain(..spill);
        }
        self.magazine.push(pooled.into_index());
    }

    /// Return every cached slot to the shared list in one swap.
    pub fn flush(&mut self) {
        self.pool.push_chain(&self.magazine);
        self.magazine.clear();
    }

    /// Free slots held in the magazine now.
    pub fn cached(&self) -> usize {
        self.magazine.len()
    }

    /// The most free slots the magazine holds.
    pub fn magazine_size(&self) -> usize {
        self.size
    }
}

impl<T> Drop for PoolCache<'_, T> {
    fn drop(&mut self) {
        self.flush();
    }
}

#[cfg(test)]
#[path = "cache_tests.rs"]
mod tests;
