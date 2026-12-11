//! The pool against the global allocator on the same box, same workload.
//!
//! Each thread keeps a window of 64 messages in flight, the way a pipeline
//! stage holds what it has not yet handed on. One timed op takes a new
//! message and gives back the oldest: `alloc` + `dealloc` for the heap,
//! acquire + drop for the pool, and the same through a 32-slot `PoolCache`
//! per thread. Run at 64 bytes and 4 KiB, on one thread and on four.
//!
//! ```sh
//! cargo run --release --example vs_heap --features harness
//! ```
//!
//! Prints one line per case. These are numbers for the box it runs on; the
//! allocator is whatever the platform links (glibc malloc on Linux, the
//! Windows heap on Windows), and that choice moves the heap column more than
//! anything in this recipe.

use std::alloc::{Layout, alloc, dealloc};
use std::collections::VecDeque;
use std::hint::black_box;
use std::sync::Barrier;
use std::thread;

use subms::SubMsTimer;
use subms_object_pool::{ObjectPool, PoolCache};

const OPS: usize = 200_000;
const WARM: usize = 20_000;
const WINDOW: usize = 64;
const MAGAZINE: usize = 32;

fn pct(sorted: &[u64], p: f64) -> u64 {
    sorted[((sorted.len() as f64 * p) as usize).min(sorted.len() - 1)]
}

fn report(case: &str, mut all: Vec<u64>) {
    all.sort_unstable();
    println!(
        "{case:<28} n={:>7} p50={:>6}ns p99={:>6}ns p99.9={:>7}ns max={:>9}ns",
        all.len(),
        pct(&all, 0.50),
        pct(&all, 0.99),
        pct(&all, 0.999),
        all[all.len() - 1]
    );
}

fn heap<const N: usize>(threads: usize) -> Vec<u64> {
    // Raw alloc and dealloc: the allocator's own cost, with no zeroing a
    // `Box::new([0; N])` would add and the pool does not pay.
    let layout = Layout::new::<[u64; N]>();
    let start = Barrier::new(threads);
    thread::scope(|s| {
        let ws: Vec<_> = (0..threads)
            .map(|_| {
                let start = &start;
                s.spawn(move || {
                    let mut window: VecDeque<*mut u64> = VecDeque::with_capacity(WINDOW + 1);
                    let mut out = Vec::with_capacity(OPS);
                    start.wait();
                    for i in 0..WARM + OPS {
                        let t0 = SubMsTimer::tick();
                        let m = unsafe { alloc(layout) } as *mut u64;
                        assert!(!m.is_null());
                        unsafe { m.write(i as u64) };
                        black_box(m);
                        window.push_back(m);
                        if window.len() > WINDOW {
                            let old = window.pop_front().unwrap();
                            unsafe { dealloc(old as *mut u8, layout) };
                        }
                        let ns = t0.elapsed_ns();
                        if i >= WARM {
                            out.push(ns);
                        }
                    }
                    for m in window {
                        unsafe { dealloc(m as *mut u8, layout) };
                    }
                    out
                })
            })
            .collect();
        ws.into_iter().flat_map(|w| w.join().unwrap()).collect()
    })
}

fn pool<const N: usize>(threads: usize) -> Vec<u64> {
    let pool = ObjectPool::new(threads * (WINDOW + 1), || [0u64; N]);
    let start = Barrier::new(threads);
    thread::scope(|s| {
        let ws: Vec<_> = (0..threads)
            .map(|_| {
                let (pool, start) = (&pool, &start);
                s.spawn(move || {
                    let mut window = VecDeque::with_capacity(WINDOW + 1);
                    let mut out = Vec::with_capacity(OPS);
                    start.wait();
                    for i in 0..WARM + OPS {
                        let t0 = SubMsTimer::tick();
                        let mut m = pool.acquire().expect("sized for the window");
                        m[0] = i as u64;
                        black_box(&*m);
                        window.push_back(m);
                        if window.len() > WINDOW {
                            drop(window.pop_front());
                        }
                        let ns = t0.elapsed_ns();
                        if i >= WARM {
                            out.push(ns);
                        }
                    }
                    out
                })
            })
            .collect();
        ws.into_iter().flat_map(|w| w.join().unwrap()).collect()
    })
}

fn cached<const N: usize>(threads: usize) -> Vec<u64> {
    let pool = ObjectPool::new(threads * (WINDOW + 1 + MAGAZINE), || [0u64; N]);
    let start = Barrier::new(threads);
    thread::scope(|s| {
        let ws: Vec<_> = (0..threads)
            .map(|_| {
                let (pool, start) = (&pool, &start);
                s.spawn(move || {
                    let mut cache = PoolCache::new(pool, MAGAZINE);
                    let mut window = VecDeque::with_capacity(WINDOW + 1);
                    let mut out = Vec::with_capacity(OPS);
                    start.wait();
                    for i in 0..WARM + OPS {
                        let t0 = SubMsTimer::tick();
                        let mut m = cache.acquire().expect("sized for window and magazine");
                        m[0] = i as u64;
                        black_box(&*m);
                        window.push_back(m);
                        if window.len() > WINDOW {
                            cache.release(window.pop_front().unwrap());
                        }
                        let ns = t0.elapsed_ns();
                        if i >= WARM {
                            out.push(ns);
                        }
                    }
                    for m in window.drain(..) {
                        cache.release(m);
                    }
                    out
                })
            })
            .collect();
        ws.into_iter().flat_map(|w| w.join().unwrap()).collect()
    })
}

fn main() {
    for threads in [1, 4] {
        report(&format!("heap   64 B  x{threads}"), heap::<8>(threads));
        report(&format!("pool   64 B  x{threads}"), pool::<8>(threads));
        report(&format!("cache  64 B  x{threads}"), cached::<8>(threads));
        report(&format!("heap   4 KiB x{threads}"), heap::<512>(threads));
        report(&format!("pool   4 KiB x{threads}"), pool::<512>(threads));
        report(&format!("cache  4 KiB x{threads}"), cached::<512>(threads));
    }
}
