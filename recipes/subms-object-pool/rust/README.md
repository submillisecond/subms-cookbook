# subms-object-pool (Rust)

A bounded lock-free pool of preallocated objects.

## Shape

`ObjectPool::new(capacity, init)` builds every value up front. `acquire()` returns `Option<Pooled<'_, T>>`, a handle that dereferences to the value and puts the slot back when it drops; `acquire_owned()` on an `Arc<ObjectPool<T>>` returns a handle with no borrow, for values that cross threads. `None` means every slot is out, and the caller decides what to do about it.

## Implementation notes

- Free slots form a Treiber stack of `u32` indices threaded through the slots. The head is one `AtomicU64`: the top index in the low bits and a tag in the rest, bumped on every successful swap. A 1,024-slot pool gets a 53-bit tag.
- Pop is an acquire CAS, push a release CAS. Reading the top slot's `next` races with its owner by design; the tag makes the swap fail if the read was stale.
- The head sits alone on a 128-byte line. Each slot keeps `next` beside its value so a pop touches one line.
- Features: `cache` (`PoolCache`, a per-thread magazine refilled and spilled half at a time in one CAS), `stats` (`ObjectPool::with_stats`, counters on shared-list traffic).

## Quality bar

- Reference impl: a `Vec` used as a stack, matched step for step under a 20,000-step random sequence. The writeup compares the API with `sharded-slab`'s lock-free `Pool` and crossbeam's bounded `ArrayQueue`; neither is a dependency. Multi-threaded stress tests on a four-slot pool fail on every run when the tag is removed.
- Sub-ms claim under: `acquire` and `release` p99 < 1 ms with four threads on one 1,024-slot pool of 64-byte messages, on a 2-core pair.
- Not claimed: fairness or a bound on retries under contention; values reset on release; a pool that grows.

## Bench numbers

Filled in once the bench is run on the canonical hardware. The cookbook page carries the measured values - never invented.

## Consumed by

Nothing yet.
