use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, mpsc};
use std::thread;

use super::*;

fn drain<T>(pool: &ObjectPool<T>) -> Vec<Pooled<'_, T>> {
    let mut out = Vec::new();
    while let Some(p) = pool.acquire() {
        out.push(p);
        // A corrupted free list can cycle; fail here instead of filling memory.
        assert!(
            out.len() <= pool.capacity(),
            "free list handed out more slots than exist"
        );
    }
    out
}

#[test]
fn hands_out_slots_in_order_and_reuses_last_released_first() {
    let pool = ObjectPool::new(4, || 0u64);
    let all = drain(&pool);
    assert_eq!(
        all.iter().map(Pooled::index).collect::<Vec<_>>(),
        [0, 1, 2, 3]
    );
    drop(all);
    // Dropped front to back, so slot 3 went on last and comes off first.
    let again = drain(&pool);
    assert_eq!(
        again.iter().map(Pooled::index).collect::<Vec<_>>(),
        [3, 2, 1, 0]
    );
}

#[test]
fn exhaustion_returns_none_and_a_release_recovers_it() {
    let pool = ObjectPool::new(2, || 0u8);
    let a = pool.acquire().unwrap();
    let b = pool.acquire().unwrap();
    assert!(pool.is_exhausted());
    assert!(pool.acquire().is_none());
    assert!(matches!(pool.try_acquire_once(), TryAcquire::Exhausted));
    drop(a);
    assert!(!pool.is_exhausted());
    assert_eq!(pool.acquire().unwrap().index(), 0);
    drop(b);
}

#[test]
fn single_slot_pool_cycles() {
    let pool = ObjectPool::new(1, || 7i32);
    for round in 0..1_000 {
        let mut p = pool.acquire().unwrap();
        assert_eq!(*p, 7 + round);
        *p += 1;
        assert!(pool.acquire().is_none());
    }
}

#[test]
#[should_panic(expected = "pool capacity must be")]
fn zero_capacity_panics() {
    let _ = ObjectPool::new(0, || 0u8);
}

#[test]
#[should_panic(expected = "pool capacity must be")]
fn capacity_above_max_panics() {
    let _ = ObjectPool::new(MAX_CAPACITY + 1, || 0u8);
}

#[test]
fn tag_takes_every_bit_the_index_does_not() {
    assert_eq!(ObjectPool::new(1, || ()).tag_bits(), 63);
    assert_eq!(ObjectPool::new(1_023, || ()).tag_bits(), 54);
    assert_eq!(ObjectPool::new(1_024, || ()).tag_bits(), 53);
    assert_eq!(ObjectPool::new(1 << 20, || ()).tag_bits(), 43);
    // Building MAX_CAPACITY would cost 4 GiB of next links; the arithmetic
    // is the same expression.
    assert_eq!(64 - (usize::BITS - MAX_CAPACITY.leading_zeros()), 33);
}

#[test]
fn values_come_back_as_the_last_holder_left_them() {
    let pool = ObjectPool::new(1, Vec::<u32>::new);
    pool.acquire().unwrap().extend([1, 2, 3]);
    let mut p = pool.acquire().unwrap();
    assert_eq!(*p, [1, 2, 3]);
    let cap = p.capacity();
    p.clear();
    drop(p);
    assert_eq!(pool.acquire().unwrap().capacity(), cap);
}

#[test]
fn try_acquire_once_acquires_on_a_quiet_pool() {
    let pool = ObjectPool::new(3, || 0u8);
    match pool.try_acquire_once() {
        TryAcquire::Acquired(p) => assert_eq!(p.index(), 0),
        other => panic!("expected Acquired, got {other:?}"),
    }
}

/// The ABA interleaving from Treiber's stack, driven by hand. A reads the
/// head (slot 0, next 1) and stalls. B pops 0, pops 1 and pushes 0 back. The
/// head names slot 0 again, so an untagged CAS would succeed and install
/// slot 1, which B still holds. The tag makes A's swap fail.
#[test]
fn aba_interleaving_is_rejected_by_the_tag() {
    let pool = ObjectPool::new(3, || 0u32);
    let stale = pool.head_word();
    let stale_next = pool.next_of(0);
    assert_eq!((stale & pool.mask, stale_next), (0, 1));

    let b0 = pool.acquire().unwrap();
    let b1 = pool.acquire().unwrap();
    drop(b0);
    let now = pool.head_word();
    assert_eq!(
        now & pool.mask,
        stale & pool.mask,
        "the same slot is on top again"
    );
    assert_ne!(now, stale, "and the tag moved");

    assert_eq!(pool.pop_from_stale(stale, stale_next), None);
    // The list is intact: 0 then 2, while B keeps 1.
    let rest = drain(&pool);
    assert_eq!(rest.iter().map(Pooled::index).collect::<Vec<_>>(), [0, 2]);
    assert_eq!(b1.index(), 1);
}

/// Validates against the reference free list: a `Vec` used as a stack, which
/// is what the lock-free list must equal when one thread drives it. A
/// deterministic LCG picks acquire or release for 20,000 steps.
#[test]
fn matches_a_vec_stack_reference_step_for_step() {
    let cap = 16;
    let pool = ObjectPool::new(cap, || 0usize);
    let mut reference: Vec<usize> = (0..cap).rev().collect();
    let mut held: Vec<Pooled<'_, usize>> = Vec::new();
    let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
    for _ in 0..20_000 {
        x = x
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        if (x >> 33) % 2 == 0 {
            let got = pool.acquire().map(|p| {
                let i = p.index();
                held.push(p);
                i
            });
            assert_eq!(got, reference.pop());
        } else if !held.is_empty() {
            let k = (x >> 40) as usize % held.len();
            let p = held.swap_remove(k);
            reference.push(p.index());
            drop(p);
        }
    }
}

struct Guarded {
    busy: AtomicU32,
    owner: u64,
}

/// Eight threads on a four-slot pool, so the head is fought over on almost
/// every call and slots recycle constantly: the conditions ABA needs. Each
/// holder marks its slot busy and stamps it; a slot handed to two threads at
/// once trips either check.
#[test]
fn stress_never_hands_one_slot_to_two_threads() {
    let threads = 8;
    let rounds = 100_000;
    let pool = ObjectPool::new(4, || Guarded {
        busy: AtomicU32::new(0),
        owner: u64::MAX,
    });
    let start = Barrier::new(threads);
    thread::scope(|s| {
        for t in 0..threads as u64 {
            let (pool, start) = (&pool, &start);
            s.spawn(move || {
                start.wait();
                for _ in 0..rounds {
                    let mut g = loop {
                        if let Some(g) = pool.acquire() {
                            break g;
                        }
                        std::hint::spin_loop();
                    };
                    assert_eq!(
                        g.busy.swap(1, Ordering::AcqRel),
                        0,
                        "slot {} shared",
                        g.index()
                    );
                    g.owner = t;
                    std::hint::spin_loop();
                    assert_eq!(g.owner, t);
                    g.busy.store(0, Ordering::Release);
                }
            });
        }
    });
    let all = drain(&pool);
    let mut idx: Vec<_> = all.iter().map(Pooled::index).collect();
    idx.sort_unstable();
    assert_eq!(idx, [0, 1, 2, 3], "every slot back exactly once");
}

/// The same contest through the single-attempt API, which must never lose a
/// slot when it reports `Contended`.
#[test]
fn stress_try_acquire_once_loses_nothing() {
    let pool = ObjectPool::new(3, || 0u64);
    thread::scope(|s| {
        for _ in 0..6 {
            s.spawn(|| {
                let mut got = 0;
                while got < 50_000 {
                    match pool.try_acquire_once() {
                        TryAcquire::Acquired(mut p) => {
                            *p += 1;
                            got += 1;
                        }
                        TryAcquire::Exhausted | TryAcquire::Contended => std::hint::spin_loop(),
                    }
                }
            });
        }
    });
    let all = drain(&pool);
    assert_eq!(all.len(), 3);
    assert_eq!(all.iter().map(|p| **p).sum::<u64>(), 6 * 50_000);
}

#[test]
fn owned_handles_cross_a_channel_and_come_home() {
    let pool = Arc::new(ObjectPool::new(8, || [0u64; 8]));
    let (tx, rx) = mpsc::sync_channel::<OwnedPooled<[u64; 8]>>(4);
    let producer = {
        let pool = Arc::clone(&pool);
        thread::spawn(move || {
            for seq in 0..10_000u64 {
                let mut msg = loop {
                    if let Some(m) = pool.acquire_owned() {
                        break m;
                    }
                    thread::yield_now();
                };
                msg[0] = seq;
                msg[7] = !seq;
                tx.send(msg).unwrap();
            }
        })
    };
    let mut expect = 0u64;
    for msg in rx {
        assert_eq!((msg[0], msg[7]), (expect, !expect));
        expect += 1;
    }
    producer.join().unwrap();
    assert_eq!(expect, 10_000);
    assert_eq!(drain(&pool).len(), 8);
}

#[test]
fn values_are_built_once_and_dropped_with_the_pool() {
    struct Counted(Arc<AtomicUsize>);
    impl Drop for Counted {
        fn drop(&mut self) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }
    let drops = Arc::new(AtomicUsize::new(0));
    let built = AtomicUsize::new(0);
    let pool = ObjectPool::new(5, || {
        built.fetch_add(1, Ordering::Relaxed);
        Counted(Arc::clone(&drops))
    });
    for _ in 0..100 {
        drop(pool.acquire());
    }
    assert_eq!(built.load(Ordering::Relaxed), 5);
    assert_eq!(drops.load(Ordering::Relaxed), 0);
    drop(pool);
    assert_eq!(drops.load(Ordering::Relaxed), 5);
}

#[test]
fn handles_are_send_and_debug_prints_the_shape() {
    fn assert_send<S: Send>() {}
    fn assert_sync<S: Sync>() {}
    assert_send::<Pooled<'static, Vec<u8>>>();
    assert_send::<OwnedPooled<Vec<u8>>>();
    assert_sync::<ObjectPool<std::cell::Cell<u8>>>();

    let pool = Arc::new(ObjectPool::new(2, || 9u8));
    let p = pool.acquire().unwrap();
    assert_eq!(format!("{p:?}"), "Pooled { index: 0, value: 9 }");
    let o = pool.acquire_owned().unwrap();
    assert_eq!(o.index(), 1);
    assert_eq!(format!("{o:?}"), "OwnedPooled { index: 1, value: 9 }");
    assert_eq!(
        format!("{pool:?}"),
        "ObjectPool { capacity: 2, tag_bits: 62, exhausted: true }"
    );
    let msg = format!("{:?}", pool.try_acquire_once());
    assert_eq!(msg, "Exhausted");
}
