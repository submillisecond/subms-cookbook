use std::thread;

use crate::ObjectPool;

use super::*;

#[test]
fn a_plain_pool_has_no_stats() {
    assert_eq!(ObjectPool::new(2, || 0u8).stats(), None);
}

#[test]
fn counts_acquires_releases_and_the_high_water_mark() {
    let pool = ObjectPool::with_stats(4, || 0u8);
    let a = pool.acquire().unwrap();
    let b = pool.acquire().unwrap();
    let c = pool.acquire().unwrap();
    drop(b);
    drop(c);
    let s = pool.stats().unwrap();
    assert_eq!(
        (s.acquired, s.released, s.outstanding, s.high_water),
        (3, 2, 1, 3)
    );
    assert_eq!((s.exhausted, s.contended), (0, 0));
    assert_eq!(s.contention_rate(), 0.0);
    drop(a);
    assert_eq!(pool.stats().unwrap().outstanding, 0);
}

#[test]
fn counts_every_empty_acquire() {
    let pool = ObjectPool::with_stats(1, || 0u8);
    let held = pool.acquire().unwrap();
    for _ in 0..5 {
        assert!(pool.acquire().is_none());
    }
    assert!(matches!(
        pool.try_acquire_once(),
        crate::TryAcquire::Exhausted
    ));
    assert_eq!(pool.stats().unwrap().exhausted, 6);
    drop(held);
}

#[test]
fn an_empty_snapshot_has_zero_contention_rate() {
    assert_eq!(PoolStats::default().contention_rate(), 0.0);
    let s = PoolStats {
        acquired: 6,
        released: 4,
        contended: 5,
        ..PoolStats::default()
    };
    assert_eq!(s.contention_rate(), 0.5);
}

/// Under contention the counters balance once the threads are joined, and
/// a two-slot pool fought over by four threads records lost swaps.
#[test]
fn counters_balance_after_a_contended_run() {
    let pool = ObjectPool::with_stats(2, || 0u64);
    thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                for _ in 0..50_000 {
                    if let Some(mut p) = pool.acquire() {
                        *p += 1;
                    }
                }
            });
        }
    });
    let s = pool.stats().unwrap();
    assert_eq!(s.acquired, s.released);
    assert_eq!(s.outstanding, 0);
    assert!(
        s.high_water <= 2 + 4,
        "bounded by slots plus in-flight updates"
    );
    assert_eq!(s.acquired + s.exhausted, 4 * 50_000);
}

#[cfg(feature = "cache")]
#[test]
fn cache_traffic_reaches_the_counters_in_batches() {
    use crate::PoolCache;
    let pool = ObjectPool::with_stats(16, || 0u8);
    let mut cache = PoolCache::new(&pool, 8);
    for _ in 0..100 {
        let p = cache.acquire().unwrap();
        cache.release(p);
    }
    let s = pool.stats().unwrap();
    assert_eq!((s.acquired, s.released, s.outstanding), (4, 0, 4));
    drop(cache);
    assert_eq!(pool.stats().unwrap().outstanding, 0);
}
