//! Sample app: a tour of `subms-object-pool`, base API first, then each
//! optional feature. Run the base with `cargo run --example sample_app`; add
//! `--all-features` to see the feature sections.
//!
//! Domain: an order gateway. A decoder thread takes an order message from the
//! pool, fills it from the wire and hands it to a risk thread, which checks it
//! and lets it go. No order is allocated after start-up.

use std::sync::Arc;
use std::sync::mpsc::sync_channel;
use std::thread;

use subms_object_pool::{ObjectPool, OwnedPooled};

#[derive(Clone, Copy, Debug, Default)]
struct Order {
    id: u64,
    price_ticks: i64,
    qty: u32,
    side: u8,
}

fn main() {
    let pool = Arc::new(ObjectPool::new(64, Order::default));
    decoder_to_risk(&pool);
    exhaustion_hands_control_back(&pool);

    #[cfg(feature = "cache")]
    cache_keeps_round_trips_local();

    #[cfg(feature = "stats")]
    stats_on_the_shared_list();
}

fn decoder_to_risk(pool: &Arc<ObjectPool<Order>>) {
    println!("== base: decoder thread to risk thread through a 64-slot pool ==");
    let orders = 100_000u64;
    let (tx, rx) = sync_channel::<OwnedPooled<Order>>(32);

    let decoder = {
        let pool = Arc::clone(pool);
        thread::spawn(move || {
            let mut waits = 0u64;
            for id in 0..orders {
                let mut msg = loop {
                    if let Some(m) = pool.acquire_owned() {
                        break m;
                    }
                    waits += 1;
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
            waits
        })
    };

    let mut notional = 0i64;
    let mut seen = 0u64;
    for msg in rx {
        assert_eq!(
            msg.id, seen,
            "one decoder, one channel: order ids arrive in sequence"
        );
        notional += msg.price_ticks * i64::from(msg.qty) * if msg.side == 0 { 1 } else { -1 };
        seen += 1;
    }
    // How often the decoder found the pool empty depends on scheduling, so it
    // is read and not printed.
    let _waits = decoder.join().unwrap();

    println!("  orders checked: {seen}");
    println!("  net notional in ticks: {notional}");
    println!("  order slots built at start-up: {}", pool.capacity());
    println!(
        "  every slot home afterwards: {}",
        !pool.is_exhausted() && drained(pool) == 64
    );
}

fn drained(pool: &ObjectPool<Order>) -> usize {
    let held: Vec<_> = std::iter::from_fn(|| pool.acquire()).collect();
    held.len()
}

fn exhaustion_hands_control_back(pool: &Arc<ObjectPool<Order>>) {
    println!("== base: a stalled consumer exhausts the pool ==");
    let stuck: Vec<_> = std::iter::from_fn(|| pool.acquire()).collect();
    let next = pool.acquire();
    println!("  slots held by the stalled consumer: {}", stuck.len());
    println!(
        "  next acquire: {}",
        if next.is_none() {
            "None, so reject the order upstream"
        } else {
            "Some"
        }
    );
    drop(stuck);
    println!(
        "  after the consumer catches up: {}",
        if pool.acquire().is_some() {
            "Some"
        } else {
            "None"
        }
    );
}

#[cfg(feature = "cache")]
fn cache_keeps_round_trips_local() {
    use subms_object_pool::PoolCache;

    println!("== cache: a per-thread magazine in front of the shared list ==");
    let pool = ObjectPool::new(256, Order::default);
    let mut cache = PoolCache::new(&pool, 16);
    for id in 0..10_000u64 {
        let mut msg = cache.acquire().unwrap();
        msg.id = id;
        cache.release(msg);
    }
    println!(
        "  round trips: 10000, slots parked in the magazine: {}",
        cache.cached()
    );
    let shared: Vec<_> = std::iter::from_fn(|| pool.acquire()).collect();
    println!("  slots still on the shared list: {}", shared.len());
    drop(shared);
    drop(cache);
    println!("  after the cache drops: {}", drained(&pool));
}

#[cfg(feature = "stats")]
fn stats_on_the_shared_list() {
    println!("== stats: counters on the shared list ==");
    let pool = ObjectPool::with_stats(4, Order::default);
    let burst: Vec<_> = std::iter::from_fn(|| pool.acquire()).collect();
    let refused = (0..3).filter(|_| pool.acquire().is_none()).count();
    drop(burst);
    let s = pool.stats().unwrap();
    println!("  refused while full: {refused}");
    println!(
        "  acquired {}, released {}, exhausted {}, outstanding {}, high water {}",
        s.acquired, s.released, s.exhausted, s.outstanding, s.high_water
    );
}
