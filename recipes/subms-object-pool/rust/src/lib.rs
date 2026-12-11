//! Bounded lock-free object pool over preallocated slots.
//!
//! Every value is built once, at construction. `acquire` pops a slot index
//! off a Treiber stack whose head word carries a generation tag, so the
//! compare-and-swap cannot be fooled by a slot that left and came back
//! (the ABA problem). The handle it returns dereferences to the value and
//! puts the slot back when it drops. An empty pool returns `None`; nothing
//! on any path allocates after construction.
//!
//! ```
//! use subms_object_pool::ObjectPool;
//!
//! let pool = ObjectPool::new(4, || [0u8; 64]);
//! let mut msg = pool.acquire().expect("pool has room");
//! msg[0] = 0x42;
//! assert_eq!(msg.index(), 0);
//! drop(msg); // slot 0 is free again
//! assert_eq!(pool.acquire().unwrap()[0], 0x42); // and comes back as it was left
//! ```
//!
//! Features: `cache` (a per-thread magazine in front of the shared list),
//! `stats` (counters on shared-list traffic and contention).
//!
//! <https://www.submillisecond.com/cookbook/recipes/subms-object-pool>

mod pool;

pub mod features;

#[cfg(feature = "harness")]
pub mod recipe;

pub use pool::{MAX_CAPACITY, ObjectPool, OwnedPooled, Pooled, TryAcquire};

#[cfg(feature = "cache")]
pub use features::cache::PoolCache;
#[cfg(feature = "stats")]
pub use features::stats::PoolStats;

#[cfg(test)]
#[path = "sample_app_tests.rs"]
mod sample_app_tests;
