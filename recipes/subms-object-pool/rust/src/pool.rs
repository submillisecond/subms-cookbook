//! The shared pool: preallocated slots, the free list threaded through them,
//! and the handles that put a slot back when they drop.

use std::cell::UnsafeCell;
use std::fmt;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

#[cfg(feature = "stats")]
use crate::features::stats::{PoolCounters, PoolStats};

/// Largest capacity a pool accepts. The same bound holds on the Java port,
/// where a slot array is indexed by `int`.
pub const MAX_CAPACITY: usize = 1 << 30;

struct Slot<T> {
    value: UnsafeCell<T>,
    // Lives beside the value: the thread that pops a slot reads `next` and
    // then writes the value, so both land on the line it just pulled in.
    next: AtomicU32,
}

/// Keeps the free-list head off every line a slot or a neighbouring
/// allocation lives on. 128 bytes covers the adjacent-line prefetcher on
/// x86 and the 128-byte lines on Apple silicon.
#[repr(align(128))]
pub(crate) struct Padded<T>(pub(crate) T);

/// A bounded pool of `capacity` values built once, up front.
///
/// Free slots form a Treiber stack of slot indices. The head is one 64-bit
/// word holding the top index in its low bits and a tag in the rest; every
/// successful push or pop bumps the tag, so a compare-and-swap against a head
/// read before someone else popped and pushed the same index fails. That is
/// the ABA defence, and it needs no double-width CAS because an index is far
/// narrower than a pointer.
///
/// `acquire` returns `None` when every slot is out. Nothing allocates after
/// construction, on any path.
pub struct ObjectPool<T> {
    head: Padded<AtomicU64>,
    slots: Box<[Slot<T>]>,
    index_bits: u32,
    mask: u64,
    #[cfg(feature = "stats")]
    stats: Option<Box<Padded<PoolCounters>>>,
}

// A value is only ever reached through the one handle that popped its slot,
// so sharing the pool moves `T` between threads and never shares it.
unsafe impl<T: Send> Send for ObjectPool<T> {}
unsafe impl<T: Send> Sync for ObjectPool<T> {}

/// Outcome of a single acquire attempt. See [`ObjectPool::try_acquire_once`].
#[derive(Debug)]
pub enum TryAcquire<'a, T> {
    /// A slot was taken.
    Acquired(Pooled<'a, T>),
    /// Every slot is out.
    Exhausted,
    /// Another thread moved the head between the read and the swap.
    Contended,
}

impl<T> ObjectPool<T> {
    /// Build `capacity` values with `init` and put every slot on the free
    /// list. Slot 0 is handed out first.
    ///
    /// # Panics
    ///
    /// If `capacity` is zero or above [`MAX_CAPACITY`].
    pub fn new(capacity: usize, init: impl FnMut() -> T) -> Self {
        assert!(
            (1..=MAX_CAPACITY).contains(&capacity),
            "pool capacity must be 1..={MAX_CAPACITY}, got {capacity}"
        );
        let index_bits = usize::BITS - capacity.leading_zeros();
        let mask = (1u64 << index_bits) - 1;
        let mut init = init;
        let slots = (0..capacity)
            .map(|i| Slot {
                value: UnsafeCell::new(init()),
                next: AtomicU32::new(if i + 1 < capacity {
                    (i + 1) as u32
                } else {
                    mask as u32
                }),
            })
            .collect();
        Self {
            head: Padded(AtomicU64::new(0)),
            slots,
            index_bits,
            mask,
            #[cfg(feature = "stats")]
            stats: None,
        }
    }

    /// As [`ObjectPool::new`], with counters on shared-list traffic.
    #[cfg(feature = "stats")]
    pub fn with_stats(capacity: usize, init: impl FnMut() -> T) -> Self {
        let mut pool = Self::new(capacity, init);
        pool.stats = Some(Box::new(Padded(PoolCounters::default())));
        pool
    }

    /// A snapshot of the counters, or `None` for a pool built without them.
    #[cfg(feature = "stats")]
    pub fn stats(&self) -> Option<PoolStats> {
        self.stats.as_ref().map(|c| c.0.snapshot())
    }

    /// Number of slots, fixed at construction.
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    /// Bits of the head word given to the ABA tag. Smaller pools get more:
    /// 53 for a 1,024-slot pool, 33 at [`MAX_CAPACITY`].
    pub fn tag_bits(&self) -> u32 {
        64 - self.index_bits
    }

    /// True when the free list is empty at the moment of the read.
    pub fn is_exhausted(&self) -> bool {
        self.head.0.load(Ordering::Acquire) & self.mask == self.mask
    }

    /// Take a slot, retrying while other threads win the race for the head.
    /// Returns `None` once the pool is empty; the caller decides whether to
    /// shed, wait or fall back.
    #[inline]
    pub fn acquire(&self) -> Option<Pooled<'_, T>> {
        self.pop().map(|index| Pooled::new(self, index))
    }

    /// One compare-and-swap, whatever happens. For a caller that bounds its
    /// own retry loop or wants to see contention.
    pub fn try_acquire_once(&self) -> TryAcquire<'_, T> {
        let head = self.head.0.load(Ordering::Acquire);
        let index = head & self.mask;
        if index == self.mask {
            self.on_exhausted();
            return TryAcquire::Exhausted;
        }
        let next = self.slots[index as usize].next.load(Ordering::Relaxed);
        match self.head.0.compare_exchange(
            head,
            self.retag(head, u64::from(next)),
            Ordering::Acquire,
            Ordering::Relaxed,
        ) {
            Ok(_) => {
                self.on_acquired(1);
                TryAcquire::Acquired(Pooled::new(self, index as u32))
            }
            Err(_) => {
                self.on_contended();
                TryAcquire::Contended
            }
        }
    }

    /// As [`ObjectPool::acquire`], with a handle that owns a reference to the
    /// pool, for a value that has to outlive the borrow: sent down a channel,
    /// parked in a map, released by a thread the pool was never lent to.
    pub fn acquire_owned(self: &Arc<Self>) -> Option<OwnedPooled<T>> {
        self.pop().map(|index| OwnedPooled {
            pool: Arc::clone(self),
            index,
            _not_auto: PhantomData,
        })
    }

    #[inline]
    fn retag(&self, head: u64, index: u64) -> u64 {
        ((head >> self.index_bits).wrapping_add(1) << self.index_bits) | index
    }

    #[inline]
    fn pop(&self) -> Option<u32> {
        let mut head = self.head.0.load(Ordering::Acquire);
        loop {
            let index = head & self.mask;
            if index == self.mask {
                self.on_exhausted();
                return None;
            }
            // Racy by design: if the slot was popped since `head` was read, a
            // stale `next` is harmless because the tag makes the swap fail.
            let next = self.slots[index as usize].next.load(Ordering::Relaxed);
            match self.head.0.compare_exchange_weak(
                head,
                self.retag(head, u64::from(next)),
                Ordering::Acquire,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    self.on_acquired(1);
                    return Some(index as u32);
                }
                Err(now) => {
                    self.on_contended();
                    head = now;
                }
            }
        }
    }

    /// Pop up to `max` slots in one swap, appending their indices to `out`.
    /// Walking below the head is safe for the same reason a single pop is: a
    /// free slot's `next` only changes after the slot leaves the list, and
    /// leaving moves the tag.
    #[cfg_attr(not(feature = "cache"), allow(dead_code))]
    pub(crate) fn pop_chain(&self, max: usize, out: &mut Vec<u32>) -> usize {
        let start = out.len();
        let mut head = self.head.0.load(Ordering::Acquire);
        loop {
            out.truncate(start);
            let mut index = head & self.mask;
            if index == self.mask {
                self.on_exhausted();
                return 0;
            }
            while out.len() - start < max && index != self.mask {
                out.push(index as u32);
                index = u64::from(self.slots[index as usize].next.load(Ordering::Relaxed));
            }
            match self.head.0.compare_exchange_weak(
                head,
                self.retag(head, index),
                Ordering::Acquire,
                Ordering::Acquire,
            ) {
                Ok(_) => {
                    let n = out.len() - start;
                    self.on_acquired(n as u64);
                    return n;
                }
                Err(now) => {
                    self.on_contended();
                    head = now;
                }
            }
        }
    }

    /// Push slots the caller owns. The chain is linked privately first, so
    /// the whole run costs one successful swap.
    pub(crate) fn push_chain(&self, indices: &[u32]) {
        let Some((&first, rest)) = indices.split_first() else {
            return;
        };
        let mut last = first;
        for &i in rest {
            self.slots[last as usize].next.store(i, Ordering::Relaxed);
            last = i;
        }
        let mut head = self.head.0.load(Ordering::Relaxed);
        loop {
            self.slots[last as usize]
                .next
                .store((head & self.mask) as u32, Ordering::Relaxed);
            match self.head.0.compare_exchange_weak(
                head,
                self.retag(head, u64::from(first)),
                Ordering::Release,
                Ordering::Relaxed,
            ) {
                Ok(_) => {
                    self.on_released(indices.len() as u64);
                    return;
                }
                Err(now) => {
                    self.on_contended();
                    head = now;
                }
            }
        }
    }

    #[inline]
    fn release(&self, index: u32) {
        self.push_chain(&[index]);
    }

    /// Dereferencing the pointer is sound only for the one handle that holds
    /// `index`.
    #[inline]
    fn value(&self, index: u32) -> *mut T {
        self.slots[index as usize].value.get()
    }

    #[cfg(test)]
    pub(crate) fn head_word(&self) -> u64 {
        self.head.0.load(Ordering::Acquire)
    }

    /// One pop attempt against a head word the caller read earlier: the
    /// stalled thread in the ABA interleaving.
    #[cfg(test)]
    pub(crate) fn pop_from_stale(&self, head: u64, stale_next: u32) -> Option<u32> {
        self.head
            .0
            .compare_exchange(
                head,
                self.retag(head, u64::from(stale_next)),
                Ordering::Acquire,
                Ordering::Relaxed,
            )
            .ok()
            .map(|_| (head & self.mask) as u32)
    }

    #[cfg(test)]
    pub(crate) fn next_of(&self, index: u32) -> u32 {
        self.slots[index as usize].next.load(Ordering::Relaxed)
    }

    #[cfg_attr(not(feature = "stats"), allow(unused_variables))]
    #[inline(always)]
    fn on_acquired(&self, n: u64) {
        #[cfg(feature = "stats")]
        if let Some(c) = &self.stats {
            c.0.acquired(n);
        }
    }

    #[cfg_attr(not(feature = "stats"), allow(unused_variables))]
    #[inline(always)]
    fn on_released(&self, n: u64) {
        #[cfg(feature = "stats")]
        if let Some(c) = &self.stats {
            c.0.released(n);
        }
    }

    #[inline(always)]
    fn on_exhausted(&self) {
        #[cfg(feature = "stats")]
        if let Some(c) = &self.stats {
            c.0.exhausted();
        }
    }

    #[inline(always)]
    fn on_contended(&self) {
        #[cfg(feature = "stats")]
        if let Some(c) = &self.stats {
            c.0.contended();
        }
    }
}

impl<T> fmt::Debug for ObjectPool<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ObjectPool")
            .field("capacity", &self.capacity())
            .field("tag_bits", &self.tag_bits())
            .field("exhausted", &self.is_exhausted())
            .finish()
    }
}

/// A slot on loan from an [`ObjectPool`]. Dereferences to the value; dropping
/// it puts the slot back on the free list.
///
/// The value comes back as the last holder left it. Reset what matters on
/// acquire.
pub struct Pooled<'a, T> {
    pool: &'a ObjectPool<T>,
    index: u32,
    _not_auto: PhantomData<*mut T>,
}

unsafe impl<T: Send> Send for Pooled<'_, T> {}
unsafe impl<T: Send + Sync> Sync for Pooled<'_, T> {}

impl<'a, T> Pooled<'a, T> {
    #[inline]
    fn new(pool: &'a ObjectPool<T>, index: u32) -> Self {
        Self {
            pool,
            index,
            _not_auto: PhantomData,
        }
    }

    /// The slot index, stable for the life of the pool. Useful as a compact
    /// key when the handle itself cannot travel.
    pub fn index(&self) -> usize {
        self.index as usize
    }

    #[cfg_attr(not(feature = "cache"), allow(dead_code))]
    pub(crate) fn pool(&self) -> &'a ObjectPool<T> {
        self.pool
    }

    /// Give up the handle without releasing the slot.
    #[cfg_attr(not(feature = "cache"), allow(dead_code))]
    pub(crate) fn into_index(self) -> u32 {
        ManuallyDrop::new(self).index
    }

    #[cfg_attr(not(feature = "cache"), allow(dead_code))]
    pub(crate) fn from_index(pool: &'a ObjectPool<T>, index: u32) -> Self {
        Self::new(pool, index)
    }
}

impl<T> Deref for Pooled<'_, T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        unsafe { &*self.pool.value(self.index) }
    }
}

impl<T> DerefMut for Pooled<'_, T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.pool.value(self.index) }
    }
}

impl<T> Drop for Pooled<'_, T> {
    #[inline]
    fn drop(&mut self) {
        self.pool.release(self.index);
    }
}

impl<T: fmt::Debug> fmt::Debug for Pooled<'_, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Pooled")
            .field("index", &self.index)
            .field("value", &**self)
            .finish()
    }
}

/// A slot on loan from an `Arc<ObjectPool>`. Same contract as [`Pooled`],
/// with no borrow to outlive.
pub struct OwnedPooled<T> {
    pool: Arc<ObjectPool<T>>,
    index: u32,
    _not_auto: PhantomData<*mut T>,
}

unsafe impl<T: Send> Send for OwnedPooled<T> {}
unsafe impl<T: Send + Sync> Sync for OwnedPooled<T> {}

impl<T> OwnedPooled<T> {
    /// The slot index, stable for the life of the pool.
    pub fn index(&self) -> usize {
        self.index as usize
    }
}

impl<T> Deref for OwnedPooled<T> {
    type Target = T;
    #[inline]
    fn deref(&self) -> &T {
        unsafe { &*self.pool.value(self.index) }
    }
}

impl<T> DerefMut for OwnedPooled<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.pool.value(self.index) }
    }
}

impl<T> Drop for OwnedPooled<T> {
    #[inline]
    fn drop(&mut self) {
        self.pool.release(self.index);
    }
}

impl<T: fmt::Debug> fmt::Debug for OwnedPooled<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("OwnedPooled")
            .field("index", &self.index)
            .field("value", &**self)
            .finish()
    }
}

#[cfg(test)]
#[path = "pool_tests.rs"]
mod tests;
