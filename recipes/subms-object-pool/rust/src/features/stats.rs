//! Counters on shared free-list traffic.
//!
//! They count what reaches the shared list, so slots parked in a `PoolCache`
//! magazine show as outstanding, and a cache hit counts nothing. Every
//! counter is a relaxed atomic on one line beside the pool; under contention
//! that line is a second hot spot next to the head, which is the price of
//! turning them on.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

#[derive(Default)]
pub(crate) struct PoolCounters {
    acquired: AtomicU64,
    released: AtomicU64,
    exhausted: AtomicU64,
    contended: AtomicU64,
    // Signed: a release on another thread can land before the acquirer's
    // increment, and the count dips below zero for that instant.
    outstanding: AtomicI64,
    high_water: AtomicI64,
}

impl PoolCounters {
    #[inline]
    pub(crate) fn acquired(&self, n: u64) {
        self.acquired.fetch_add(n, Ordering::Relaxed);
        let out = self.outstanding.fetch_add(n as i64, Ordering::Relaxed) + n as i64;
        self.high_water.fetch_max(out, Ordering::Relaxed);
    }

    #[inline]
    pub(crate) fn released(&self, n: u64) {
        self.released.fetch_add(n, Ordering::Relaxed);
        self.outstanding.fetch_sub(n as i64, Ordering::Relaxed);
    }

    #[inline]
    pub(crate) fn exhausted(&self) {
        self.exhausted.fetch_add(1, Ordering::Relaxed);
    }

    #[inline]
    pub(crate) fn contended(&self) {
        self.contended.fetch_add(1, Ordering::Relaxed);
    }

    pub(crate) fn snapshot(&self) -> PoolStats {
        PoolStats {
            acquired: self.acquired.load(Ordering::Relaxed),
            released: self.released.load(Ordering::Relaxed),
            exhausted: self.exhausted.load(Ordering::Relaxed),
            contended: self.contended.load(Ordering::Relaxed),
            outstanding: self.outstanding.load(Ordering::Relaxed).max(0) as u64,
            high_water: self.high_water.load(Ordering::Relaxed).max(0) as u64,
        }
    }
}

/// A point-in-time read of a pool's counters. Each field is read on its own,
/// so under live traffic the fields can disagree by the operations in flight.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PoolStats {
    /// Slots taken off the shared free list.
    pub acquired: u64,
    /// Slots put back on it.
    pub released: u64,
    /// Acquire attempts that found it empty.
    pub exhausted: u64,
    /// Compare-and-swap attempts on the head that lost to another thread.
    pub contended: u64,
    /// Slots off the shared list now, including any parked in a cache.
    pub outstanding: u64,
    /// The most slots ever off the shared list at once.
    pub high_water: u64,
}

impl PoolStats {
    /// Failed swaps per slot moved through the shared list. Near zero on a
    /// quiet pool;
    /// a value that climbs with thread count is the case for the `cache`
    /// feature.
    pub fn contention_rate(&self) -> f64 {
        let ops = self.acquired + self.released;
        if ops == 0 {
            0.0
        } else {
            self.contended as f64 / ops as f64
        }
    }
}

#[cfg(test)]
#[path = "stats_tests.rs"]
mod tests;
