use std::sync::Arc;
use std::sync::mpsc::sync_channel;
use std::thread;

use super::*;

#[derive(Clone, Copy, Debug, Default)]
struct Order {
    id: u64,
    price_ticks: i64,
    qty: u32,
    side: u8,
}

#[test]
fn base_decoder_to_risk_checks_every_order_and_returns_every_slot() {
    let pool = Arc::new(ObjectPool::new(64, Order::default));
    let orders = 100_000u64;
    let (tx, rx) = sync_channel::<OwnedPooled<Order>>(32);
    let decoder = {
        let pool = Arc::clone(&pool);
        thread::spawn(move || {
            for id in 0..orders {
                let mut msg = loop {
                    if let Some(m) = pool.acquire_owned() {
                        break m;
                    }
                    thread::yield_now();
                };
                *msg = Order {
                    id,
                    price_ticks: 10_000 + (id % 50) as i64,
                    qty: 1 + (id % 9) as u32,
                    side: (id % 2) as u8,
                };
                tx.send(msg).unwrap();
            }
        })
    };
    let mut notional = 0i64;
    let mut next_id = 0u64;
    for msg in rx {
        assert_eq!(msg.id, next_id);
        notional += msg.price_ticks * i64::from(msg.qty) * if msg.side == 0 { 1 } else { -1 };
        next_id += 1;
    }
    decoder.join().unwrap();
    assert_eq!(next_id, orders);
    let expected: i64 = (0..orders)
        .map(|id| {
            (10_000 + (id % 50) as i64) * (1 + (id % 9) as i64) * if id % 2 == 0 { 1 } else { -1 }
        })
        .sum();
    assert_eq!(notional, expected);
    let held: Vec<_> = std::iter::from_fn(|| pool.acquire()).collect();
    assert_eq!(held.len(), 64);
}

#[test]
fn base_exhaustion_hands_control_back() {
    let pool = ObjectPool::new(64, Order::default);
    let stuck: Vec<_> = std::iter::from_fn(|| pool.acquire()).collect();
    assert_eq!(stuck.len(), 64);
    assert!(pool.acquire().is_none());
    drop(stuck);
    assert!(pool.acquire().is_some());
}

#[cfg(feature = "cache")]
#[test]
fn cache_section_parks_half_a_magazine() {
    let pool = ObjectPool::new(256, Order::default);
    let mut cache = PoolCache::new(&pool, 16);
    for id in 0..10_000u64 {
        let mut msg = cache.acquire().unwrap();
        msg.id = id;
        cache.release(msg);
    }
    assert_eq!(cache.cached(), 8);
    let shared: Vec<_> = std::iter::from_fn(|| pool.acquire()).collect();
    assert_eq!(shared.len(), 248);
    drop(shared);
    drop(cache);
    let all: Vec<_> = std::iter::from_fn(|| pool.acquire()).collect();
    assert_eq!(all.len(), 256);
}

#[cfg(feature = "stats")]
#[test]
fn stats_section_counts_a_burst() {
    let pool = ObjectPool::with_stats(4, Order::default);
    let burst: Vec<_> = std::iter::from_fn(|| pool.acquire()).collect();
    let refused = (0..3).filter(|_| pool.acquire().is_none()).count();
    drop(burst);
    let s = pool.stats().unwrap();
    assert_eq!(refused, 3);
    // The burst's own fifth call found the pool empty too.
    assert_eq!(
        (
            s.acquired,
            s.released,
            s.exhausted,
            s.outstanding,
            s.high_water
        ),
        (4, 4, 4, 0, 4)
    );
}
