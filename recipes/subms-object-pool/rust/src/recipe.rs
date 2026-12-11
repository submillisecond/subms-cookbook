//! `SubMsRecipe` impl. Behind the `harness` feature.

use std::hint::black_box;
use std::sync::Barrier;
use std::thread;

use subms::{SubMsBenchParams, SubMsPerfHarness, SubMsRecipe, SubMsStageKind, SubMsTimer};

use crate::ObjectPool;

pub const THREADS: usize = 4;
pub const CAPACITY: usize = 1_024;

/// A 64-byte message, one cache line.
pub type Message = [u64; 8];

/// Stages: `acquire`, `release`. Four threads share one 1,024-slot pool of
/// 64-byte messages; each takes a message, writes it, and gives it back, so
/// every call is a compare-and-swap on the one shared head.
pub struct ObjectPoolRecipe;

impl SubMsRecipe for ObjectPoolRecipe {
    fn name(&self) -> &str {
        "object-pool"
    }

    fn run(&self, h: &mut SubMsPerfHarness, params: &SubMsBenchParams) {
        let per_thread = params.entries / THREADS;
        let warmup = params.warmup;
        let pool = ObjectPool::new(CAPACITY, Message::default);

        for i in 0..warmup as u64 {
            let mut m = pool.acquire().expect("warm pool");
            m[0] = i;
            black_box(&*m);
        }

        let start = Barrier::new(THREADS);
        let samples: Vec<(Vec<u64>, Vec<u64>)> = thread::scope(|s| {
            let workers: Vec<_> = (0..THREADS as u64)
                .map(|tid| {
                    let (pool, start) = (&pool, &start);
                    s.spawn(move || {
                        let mut acq = Vec::with_capacity(per_thread);
                        let mut rel = Vec::with_capacity(per_thread);
                        start.wait();
                        for i in 0..per_thread as u64 {
                            let t0 = SubMsTimer::tick();
                            let m = pool.acquire();
                            acq.push(t0.elapsed_ns());
                            let mut m = m.expect("4 threads never hold 1,024 slots");
                            m[0] = (tid << 32) | i;
                            m[7] = i;
                            black_box(&*m);
                            let t0 = SubMsTimer::tick();
                            drop(m);
                            rel.push(t0.elapsed_ns());
                        }
                        (acq, rel)
                    })
                })
                .collect();
            workers
                .into_iter()
                .map(|w| w.join().expect("worker"))
                .collect()
        });

        let total = per_thread * THREADS;
        let s = h.stage("acquire", total).with_kind(SubMsStageKind::HotPath);
        for (acq, _) in &samples {
            for ns in acq {
                s.record(*ns);
            }
        }
        let s = h.stage("release", total).with_kind(SubMsStageKind::HotPath);
        for (_, rel) in &samples {
            for ns in rel {
                s.record(*ns);
            }
        }
        h.add_meta("threads", &THREADS.to_string());
        h.add_meta("capacity", &CAPACITY.to_string());
        h.add_meta("message_bytes", "64");
    }
}
