//! Amortised cost of each read sequence, which a per-call timer cannot
//! resolve. Seven runs of 20 M reads each; prints the median run.
//! `cargo run --release --example read_cost`

use std::hint::black_box;
use std::time::{Duration, Instant};

use subms_tsc_clock::{ReadMode, TscClock, TscFeatures};

const READS: u32 = 20_000_000;
const RUNS: usize = 7;

fn median_ns(mut f: impl FnMut() -> u64) -> f64 {
    let mut runs: Vec<f64> = (0..RUNS)
        .map(|_| {
            let start = Instant::now();
            let mut sink = 0u64;
            for _ in 0..READS {
                sink = sink.wrapping_add(f());
            }
            black_box(sink);
            start.elapsed().as_nanos() as f64 / READS as f64
        })
        .collect();
    runs.sort_by(|a, b| a.total_cmp(b));
    runs[RUNS / 2]
}

fn main() {
    let f = TscFeatures::detect();
    println!(
        "invariant {} rdtscp {} hypervisor {}",
        f.invariant, f.has_rdtscp, f.hypervisor
    );
    #[cfg(target_arch = "x86_64")]
    {
        use subms_tsc_clock::raw;
        println!("{:<24}{:>8.2} ns", "rdtsc", median_ns(raw::read_tsc));
        println!(
            "{:<24}{:>8.2} ns",
            "lfence; rdtsc",
            median_ns(raw::read_tsc_lfence)
        );
        if f.has_rdtscp {
            println!(
                "{:<24}{:>8.2} ns",
                "rdtscp; lfence",
                median_ns(|| raw::read_tscp().0)
            );
        }
    }
    for mode in [ReadMode::Plain, ReadMode::Lfence, ReadMode::Rdtscp] {
        let c = TscClock::calibrate_with(mode, Duration::from_millis(20));
        let label = format!("now_ticks ({})", c.mode().as_str());
        println!("{label:<24}{:>8.2} ns", median_ns(|| c.now_ticks()));
    }
    let c = TscClock::calibrate(Duration::from_millis(20));
    println!("{:<24}{:>8.2} ns", "now_nanos", median_ns(|| c.now_nanos()));
    let origin = Instant::now();
    println!(
        "{:<24}{:>8.2} ns",
        "Instant::now",
        median_ns(|| origin.elapsed().as_nanos() as u64)
    );
}
