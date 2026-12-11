//! Feature classification bench. Each feature's acquire + release round trip
//! is swept across three pool capacities, `classify_feature` decides the
//! category from the shape of that sweep, and the decision plus a single-op
//! `p99ByStage` is merge-written into `.subms/features/rust.json`.
//!
//! Capacity is the sweep axis: 4,096 / 32,768 / 262,144 slots of 64 bytes is
//! 256 KiB to 16 MiB of payload, out of L2 and on most boxes out of L3. Half
//! the slots are held for the whole measurement so the free list sits at
//! half depth. Acquire and release are O(1) by construction, so a flat curve
//! is the expected answer; the sweep guards against a feature whose
//! bookkeeping walks the pool.
//!
//! A sample is `ITEMS_PER_SAMPLE` round trips folded together, because one
//! round trip is a few nanoseconds and a coarse platform clock would decide
//! the category by tick rounding. `p99ByStage` times one call, the way every
//! other recipe's manifest does.
//!
//! Single-threaded on purpose: contention is a property of the thread count
//! and the box, and the multi-threaded number is the recipe's own `acquire` /
//! `release` capture.
//!
//! These p99 figures describe THIS machine. They are published only when the
//! manifest is stamped `p99_source: fleet`.
//!
//! Run:
//!   cargo run --release --example perf_features --features "harness cache stats"

use std::collections::BTreeMap;
use std::hint::black_box;
use std::io::{self, Write};
use std::path::PathBuf;

use subms::{
    SubMsFeatureManifest, SubMsP99Source, SubMsPerfHarness, SubMsStage, classify_feature, summarize,
};
use subms_object_pool::{ObjectPool, PoolCache, Pooled};

type Message = [u64; 8];

const SIZES: [usize; 3] = [4_096, 32_768, 262_144];
const CANON: usize = SIZES[SIZES.len() - 1];
const ITEMS_PER_SAMPLE: usize = 1_024;
const SAMPLES: usize = 256;
const SWEEP_REPEATS: usize = 5;
const OPS: usize = 50_000;
const MAGAZINE: usize = 32;
/// Time-boxed so the first sweep point does not carry the process's
/// first-touch page faults for all three.
const WARM_NANOS: u64 = 300_000_000;
const WARM_MAX_SAMPLES: usize = 5_000;

fn stat(h: &SubMsPerfHarness, median: bool) -> u64 {
    summarize(h)
        .stages
        .iter()
        .find(|s| s.name == "op")
        .map_or(0, |s| if median { s.p50_ns } else { s.p99_ns })
}

fn batched(mut op: impl FnMut(usize)) -> u64 {
    let mut i = 0usize;
    let start = std::time::Instant::now();
    for _ in 0..WARM_MAX_SAMPLES {
        for _ in 0..ITEMS_PER_SAMPLE {
            op(i);
            i += 1;
        }
        if start.elapsed().as_nanos() as u64 >= WARM_NANOS {
            break;
        }
    }
    let mut h = SubMsPerfHarness::new("object-pool-feature", "rust");
    let st = h.stage("op", SAMPLES);
    for _ in 0..SAMPLES {
        st.time(|| {
            for _ in 0..ITEMS_PER_SAMPLE {
                op(i);
                i += 1;
            }
        });
    }
    stat(&h, true)
}

fn single(mut body: impl FnMut(&mut SubMsStage, usize)) -> u64 {
    let mut warm = SubMsPerfHarness::new("object-pool-feature", "rust");
    {
        let st = warm.stage("op", OPS);
        for i in 0..OPS {
            body(&mut *st, i);
        }
    }
    let mut h = SubMsPerfHarness::new("object-pool-feature", "rust");
    {
        let st = h.stage("op", OPS);
        for i in 0..OPS {
            body(&mut *st, i);
        }
    }
    stat(&h, false)
}

/// Interleaved repeats, lowest taken: interference only ever adds time, and
/// measuring one size to completion would alias clock drift onto the size
/// axis.
fn sweep(label: &str, mut at: impl FnMut(usize) -> u64) -> Vec<(usize, u64)> {
    let mut runs = vec![Vec::with_capacity(SWEEP_REPEATS); SIZES.len()];
    for _ in 0..SWEEP_REPEATS {
        for (k, &n) in SIZES.iter().enumerate() {
            runs[k].push(at(n));
        }
    }
    let rows: Vec<(usize, u64)> = SIZES
        .iter()
        .enumerate()
        .map(|(k, &n)| (n, runs[k].iter().copied().min().unwrap_or(0)))
        .collect();
    eprintln!("sweep {label}: {rows:?} repeats {runs:?}");
    rows
}

fn half_held(pool: &ObjectPool<Message>) -> Vec<Pooled<'_, Message>> {
    (0..pool.capacity() / 2)
        .map(|_| pool.acquire().unwrap())
        .collect()
}

fn main() -> io::Result<()> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(".subms")
        .join("features")
        .join("rust.json");
    let existing = std::fs::read_to_string(&path).unwrap_or_default();
    let mut manifest = SubMsFeatureManifest::load_str("rust", &existing);
    let (source, instance) = SubMsP99Source::from_env();
    manifest.set_p99_source(source, instance.as_deref());

    let base_sweep = sweep("base/acquire+release", |n| {
        let pool = ObjectPool::new(n, Message::default);
        let _held = half_held(&pool);
        batched(|i| {
            let mut m = pool.acquire().unwrap();
            m[0] = i as u64;
            black_box(&*m);
        })
    });
    let base_p50 = base_sweep
        .iter()
        .find(|(n, _)| *n == CANON)
        .map_or(0, |(_, v)| *v);
    eprintln!("base acquire+release p50 per {ITEMS_PER_SAMPLE}-op sample: {base_p50}ns");

    // ---------- cache: per-thread magazine in front of the shared list ----------
    {
        let sw = sweep("cache/acquire+release", |n| {
            let pool = ObjectPool::new(n, Message::default);
            let _held = half_held(&pool);
            let mut cache = PoolCache::new(&pool, MAGAZINE);
            batched(|i| {
                let mut m = cache.acquire().unwrap();
                m[0] = i as u64;
                black_box(&*m);
                cache.release(m);
            })
        });
        let (cat, reason) = classify_feature(&sw, Some(base_p50), None);

        let pool = ObjectPool::new(CANON, Message::default);
        let _held = half_held(&pool);
        let mut cache = PoolCache::new(&pool, MAGAZINE);
        let mut p99 = BTreeMap::new();
        p99.insert(
            "acquire".to_string(),
            single(|st, _| {
                let m = st.time(|| cache.acquire());
                cache.release(m.unwrap());
            }),
        );
        p99.insert(
            "release".to_string(),
            single(|st, _| {
                let m = cache.acquire().unwrap();
                st.time(|| cache.release(m));
            }),
        );
        manifest.set_feature("cache", cat, &p99, &reason);
    }

    // ---------- stats: relaxed counters on shared-list traffic ----------
    {
        let sw = sweep("stats/acquire+release", |n| {
            let pool = ObjectPool::with_stats(n, Message::default);
            let _held = half_held(&pool);
            batched(|i| {
                let mut m = pool.acquire().unwrap();
                m[0] = i as u64;
                black_box(&*m);
            })
        });
        let (cat, reason) = classify_feature(&sw, Some(base_p50), None);

        let pool = ObjectPool::with_stats(CANON, Message::default);
        let _held = half_held(&pool);
        let mut p99 = BTreeMap::new();
        p99.insert(
            "acquire".to_string(),
            single(|st, _| {
                let m = st.time(|| pool.acquire());
                drop(m);
            }),
        );
        p99.insert(
            "release".to_string(),
            single(|st, _| {
                let m = pool.acquire();
                st.time(|| drop(m));
            }),
        );
        p99.insert(
            "snapshot".to_string(),
            single(|st, _| {
                st.time(|| black_box(pool.stats()));
            }),
        );
        manifest.set_feature("stats", cat, &p99, &reason);
    }

    std::fs::create_dir_all(path.parent().unwrap())?;
    std::fs::write(&path, manifest.to_json())?;
    io::stdout().write_all(manifest.to_json().as_bytes())?;
    Ok(())
}
