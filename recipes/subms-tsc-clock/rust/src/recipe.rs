//! `SubMsRecipe` impl. Behind the `harness` feature.
//!
//! Each sample is one call timed by the harness's own `Instant` pair, so the
//! per-call p99 includes that timer's cost (about 20 ns on Linux, a 100 ns
//! step on Windows). The amortised cost of a read, which the timer cannot
//! resolve, goes in the meta as `amortized_now_ticks_ns`.

use std::hint::black_box;
use std::time::{Duration, Instant};

use subms::{SubMsBenchParams, SubMsPerfHarness, SubMsRecipe, SubMsStageKind, SubMsTimer};

use crate::{TscClock, reference_resolution_ns};

/// Stages: `now_ticks`, `ticks_to_nanos`, `now_nanos`.
pub struct TscClockRecipe;

const AMORTIZE_READS: u64 = 1_000_000;

impl SubMsRecipe for TscClockRecipe {
    fn name(&self) -> &str {
        "tsc-clock"
    }

    fn run(&self, h: &mut SubMsPerfHarness, params: &SubMsBenchParams) {
        let entries = params.entries;
        let clock = TscClock::calibrate(Duration::from_millis(20));
        let mut sink = 0u64;
        for _ in 0..params.warmup {
            sink = sink.wrapping_add(clock.now_ticks());
        }

        let s = h
            .stage("now_ticks", entries)
            .with_kind(SubMsStageKind::HotPath);
        for _ in 0..entries {
            let t0 = SubMsTimer::tick();
            let t = clock.now_ticks();
            s.record(t0.elapsed_ns());
            sink = sink.wrapping_add(t);
        }

        let s = h
            .stage("ticks_to_nanos", entries)
            .with_kind(SubMsStageKind::HotPath);
        for i in 0..entries as u64 {
            let ticks = black_box(i * 4_099 + 17);
            let t0 = SubMsTimer::tick();
            let ns = clock.ticks_to_nanos(ticks);
            s.record(t0.elapsed_ns());
            sink = sink.wrapping_add(ns);
        }

        let s = h
            .stage("now_nanos", entries)
            .with_kind(SubMsStageKind::HotPath);
        for _ in 0..entries {
            let t0 = SubMsTimer::tick();
            let ns = clock.now_nanos();
            s.record(t0.elapsed_ns());
            sink = sink.wrapping_add(ns);
        }

        let start = Instant::now();
        for _ in 0..AMORTIZE_READS {
            sink = sink.wrapping_add(clock.now_ticks());
        }
        let amortized = start.elapsed().as_nanos() as f64 / AMORTIZE_READS as f64;
        black_box(sink);

        let cal = clock.calibration();
        h.add_meta("clock_source", clock.source().as_str());
        h.add_meta("read_mode", clock.mode().as_str());
        h.add_meta("calibration_hz", &cal.hz().to_string());
        h.add_meta("calibration_error_ppm", &cal.error_ppm().to_string());
        h.add_meta(
            "reference_resolution_ns",
            &reference_resolution_ns().to_string(),
        );
        h.add_meta("amortized_now_ticks_ns", &format!("{amortized:.2}"));
    }
}
