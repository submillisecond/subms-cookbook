use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;

use super::*;

#[test]
fn refills_half_a_magazine_in_one_go() {
    let pool = ObjectPool::new(16, || 0u32);
    let mut cache = PoolCache::new(&pool, 8);
    let first = cache.acquire().unwrap();
    // Four came off the shared list together; one was handed out.
    assert_eq!(cache.cached(), 3);
    assert_eq!(first.index(), 3, "LIFO out of the magazine");
    let rest: Vec<_> = (0..12).map(|_| pool.acquire().unwrap()).collect();
    assert_eq!(rest[0].index(), 4, "the shared list moved past the batch");
    assert!(pool.acquire().is_none());
    drop(first);
    assert_eq!(cache.magazine_size(), 8);
}

#[test]
fn release_keeps_the_slot_local_until_the_magazine_fills() {
    let pool = ObjectPool::new(8, || 0u32);
    let mut cache = PoolCache::new(&pool, 4);
    let held: Vec<_> = (0..8).map(|_| pool.acquire().unwrap()).collect();
    assert!(pool.is_exhausted());
    for p in held {
        cache.release(p);
        assert!(cache.cached() <= 4);
    }
    // Two spills of two, so the shared list holds four and the magazine four.
    assert_eq!(cache.cached(), 4);
    let shared: Vec<_> = (0..4).map(|_| pool.acquire().unwrap()).collect();
    assert!(pool.acquire().is_none());
    drop(shared);
}

#[test]
fn spill_sends_the_older_half() {
    let pool = ObjectPool::new(6, || 0u32);
    let mut cache = PoolCache::new(&pool, 4);
    let mut held: Vec<_> = (0..6).map(|_| pool.acquire().unwrap()).collect();
    let rest = held.split_off(5);
    for p in held {
        cache.release(p);
    }
    // Slots 0 and 1 were released first, so they spill; 2, 3 and 4 stay.
    assert_eq!(cache.cached(), 3);
    let a = pool.acquire().unwrap();
    let b = pool.acquire().unwrap();
    assert_eq!((a.index(), b.index()), (0, 1));
    assert!(pool.acquire().is_none());
    assert_eq!(cache.acquire().unwrap().index(), 4);
    drop(rest);
}

#[test]
fn round_trips_hit_the_magazine_only() {
    let pool = ObjectPool::new(4, || 0u32);
    let mut cache = PoolCache::new(&pool, 4);
    let p = cache.acquire().unwrap();
    cache.release(p);
    let before = pool.is_exhausted();
    for _ in 0..1_000 {
        let mut p = cache.acquire().unwrap();
        *p += 1;
        cache.release(p);
    }
    assert_eq!(pool.is_exhausted(), before);
    assert_eq!(cache.cached(), 2);
}

#[test]
fn exhaustion_is_reported_when_magazine_and_list_are_both_empty() {
    let pool = ObjectPool::new(2, || 0u8);
    let mut cache = PoolCache::new(&pool, 2);
    let a = cache.acquire().unwrap();
    let _b = cache.acquire().unwrap();
    assert!(cache.acquire().is_none());
    let freed = a.index();
    drop(a);
    assert_eq!(cache.acquire().unwrap().index(), freed);
}

#[test]
fn drop_and_flush_return_every_cached_slot() {
    let pool = ObjectPool::new(6, || 0u8);
    {
        let mut cache = PoolCache::new(&pool, 6);
        let held: Vec<_> = (0..6).map(|_| cache.acquire().unwrap()).collect();
        for p in held {
            cache.release(p);
        }
        assert_eq!(cache.cached(), 6);
        assert!(pool.is_exhausted());
        cache.flush();
        assert_eq!(cache.cached(), 0);
        assert!(!pool.is_exhausted());
        let p = cache.acquire().unwrap();
        cache.release(p);
    }
    let all: Vec<_> = (0..6).map(|_| pool.acquire().unwrap()).collect();
    assert_eq!(all.len(), 6);
    assert!(pool.acquire().is_none());
}

#[test]
#[should_panic(expected = "different pool")]
fn release_rejects_a_foreign_handle() {
    let a = ObjectPool::new(1, || 0u8);
    let b = ObjectPool::new(1, || 0u8);
    let mut cache = PoolCache::new(&a, 2);
    cache.release(b.acquire().unwrap());
}

#[test]
#[should_panic(expected = "magazine_size must be at least 2")]
fn magazine_of_one_is_refused() {
    let pool = ObjectPool::new(1, || 0u8);
    let _ = PoolCache::new(&pool, 1);
}

/// Six threads each behind their own cache, on a pool barely bigger than six
/// magazines, plus a handle that hops threads and is dropped on the shared
/// path. Every slot is held by one thread at a time and all come home.
#[test]
fn stress_caches_and_the_shared_list_agree() {
    let threads = 6;
    let pool = ObjectPool::new(threads * 8 + 4, || AtomicU32::new(0));
    thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                let mut cache = PoolCache::new(&pool, 8);
                for i in 0..100_000u32 {
                    let p = loop {
                        if let Some(p) = cache.acquire() {
                            break p;
                        }
                        std::hint::spin_loop();
                    };
                    assert_eq!(p.swap(1, Ordering::AcqRel), 0, "slot {} shared", p.index());
                    p.store(0, Ordering::Release);
                    if i % 7 == 0 {
                        drop(p);
                    } else {
                        cache.release(p);
                    }
                }
            });
        }
    });
    let held: Vec<_> = std::iter::from_fn(|| pool.acquire()).collect();
    let mut idx: Vec<_> = held.iter().map(Pooled::index).collect();
    idx.sort_unstable();
    assert_eq!(idx, (0..threads * 8 + 4).collect::<Vec<_>>());
}
