//! Sample app: stamping an order's path through a gateway with the counter.
//! Run with `cargo run --release --example sample_app`.
//!
//! * offline  - convert a capture a feed handler stamped in raw ticks; the
//!   output is fixed and the Java port prints the same lines
//! * live     - calibrate on this machine, then stamp hops on the hot path
//!   and convert in the reporting step, off the path being timed

use std::hint::black_box;
use std::time::Duration;

use subms_tsc_clock::{Calibration, ReadMode, TscClock};

const HOPS: [(&str, u64); 4] = [
    ("wire_in", 9_000_000_000),
    ("decoded", 9_000_001_350),
    ("risk_checked", 9_000_002_910),
    ("order_out", 9_000_004_200),
];

fn main() {
    offline_capture();
    live_hops();
}

/// A capture stamped elsewhere in raw ticks, with the frequency recorded
/// beside it. Converting it needs only the calibration, so this part runs
/// the same on any machine and on the JVM.
fn offline_capture() {
    println!("== offline: a capture stamped in ticks ==");
    let cal = Calibration::from_frequency(3_000_000_000, 2).expect("valid frequency");
    println!("calibration {}", cal.to_json());
    for w in HOPS.windows(2) {
        let (from, t0) = w[0];
        let (to, t1) = w[1];
        let ns = cal.ticks_to_nanos(t1 - t0);
        println!("{from:>12} -> {to:<12} {:>6} ticks {ns:>6} ns", t1 - t0);
    }
    let total = HOPS[3].1 - HOPS[0].1;
    let ns = cal.ticks_to_nanos(total);
    println!(
        "wire to wire {total} ticks {ns} ns, +/- {} ns",
        cal.error_bound_nanos(ns)
    );
}

/// Stamp with `LFENCE; RDTSC` at the start and `RDTSCP; LFENCE` at the end,
/// keep raw ticks in a fixed array, and convert after the work is done.
fn live_hops() {
    println!("== live: this machine ==");
    let clock = TscClock::calibrate(Duration::from_millis(50));
    let cal = clock.calibration();
    let f = clock.features();
    println!(
        "source {} mode {} invariant {} hypervisor {} cpuid_hz {}",
        clock.source().as_str(),
        clock.mode().as_str(),
        f.invariant,
        f.hypervisor,
        f.cpuid_hz
    );
    println!("calibration {}", cal.to_json());

    // Raw counter values are absolute, so a second clock with another read
    // mode can stamp into the same timeline. A fallback clock cannot.
    let end = match clock.is_tsc_available() {
        true => TscClock::from_calibration(cal, ReadMode::Rdtscp).unwrap_or(clock),
        false => clock,
    };
    let mut stamps = [0u64; 4];
    let mut book = [0u64; 64];
    stamps[0] = clock.now_ticks();
    for (i, level) in book.iter_mut().enumerate() {
        *level = black_box(10_000 + i as u64);
    }
    stamps[1] = clock.now_ticks();
    let notional: u64 = black_box(book.iter().sum());
    stamps[2] = clock.now_ticks();
    black_box(notional.rotate_left(7));
    stamps[3] = end.now_ticks();

    for (i, name) in ["decode", "risk", "encode"].iter().enumerate() {
        println!(
            "{name:>8} {:>8} ns",
            clock.elapsed_nanos(stamps[i], stamps[i + 1])
        );
    }
}
