use super::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

const WINDOW: Duration = Duration::from_millis(20);

#[test]
fn calibrate_picks_tsc_exactly_when_the_cpu_allows_it() {
    let c = TscClock::calibrate(WINDOW);
    if TscFeatures::detect().usable() {
        assert_eq!(c.source(), ClockSource::Tsc);
        assert!(c.is_tsc_available());
        assert!(c.calibration().span_ns() >= WINDOW.as_nanos() as u64);
    } else {
        assert_eq!(c.source(), ClockSource::Monotonic);
        assert!(!c.is_tsc_available());
    }
    assert_eq!(c.mode(), ReadMode::Lfence);
    assert_eq!(c.features(), TscFeatures::detect());
}

#[test]
fn calibrated_frequency_agrees_with_cpuid_when_enumerated() {
    let c = TscClock::calibrate(WINDOW);
    let f = c.features();
    if c.source() != ClockSource::Tsc || f.cpuid_hz == 0 {
        return;
    }
    // A hypervisor or a crystal off nominal can move it; 0.5 percent catches
    // a wrong unit or a wrong leaf without flaking on either.
    let diff = c.calibration().hz().abs_diff(f.cpuid_hz) as f64 / f.cpuid_hz as f64;
    assert!(
        diff < 0.005,
        "measured {} Hz, CPUID says {}",
        c.calibration().hz(),
        f.cpuid_hz
    );
}

#[test]
fn elapsed_agrees_with_instant_within_the_bound() {
    // The reference check: time one sleep with both clocks.
    let c = TscClock::calibrate(WINDOW);
    for _ in 0..5 {
        let i0 = Instant::now();
        let t0 = c.now_ticks();
        std::thread::sleep(Duration::from_millis(30));
        let t1 = c.now_ticks();
        let ref_ns = i0.elapsed().as_nanos() as u64;
        let ns = c.elapsed_nanos(t0, t1);
        // Bound, plus two reference steps and the gap between the paired
        // reads, which a preemption can widen.
        let slack =
            c.calibration().error_bound_nanos(ref_ns) + 2 * reference_resolution_ns() + 50_000;
        assert!(
            ns.abs_diff(ref_ns) <= slack,
            "tsc {ns} ns, instant {ref_ns} ns, slack {slack}"
        );
    }
}

#[test]
fn every_mode_moves_forward() {
    for mode in [ReadMode::Plain, ReadMode::Lfence, ReadMode::Rdtscp] {
        let c = TscClock::calibrate_with(mode, Duration::from_millis(2));
        let mut last = c.now_ticks();
        for _ in 0..10_000 {
            let t = c.now_ticks();
            assert!(t >= last, "{} went back", mode.as_str());
            last = t;
        }
    }
}

#[test]
fn rdtscp_mode_survives_when_supported() {
    let c = TscClock::calibrate_with(ReadMode::Rdtscp, Duration::from_millis(2));
    if c.is_tsc_available() {
        let want = if c.features().has_rdtscp {
            ReadMode::Rdtscp
        } else {
            ReadMode::Lfence
        };
        assert_eq!(c.mode(), want);
    }
}

#[test]
fn rdtscp_falls_back_to_lfence_without_the_instruction() {
    let no_rdtscp = TscFeatures {
        has_tsc: true,
        invariant: true,
        ..TscFeatures::none()
    };
    assert_eq!(
        effective_mode(ReadMode::Rdtscp, &no_rdtscp),
        ReadMode::Lfence
    );
    assert_eq!(effective_mode(ReadMode::Plain, &no_rdtscp), ReadMode::Plain);
    let with = TscFeatures {
        has_rdtscp: true,
        ..no_rdtscp
    };
    assert_eq!(effective_mode(ReadMode::Rdtscp, &with), ReadMode::Rdtscp);
}

#[test]
fn monotonic_clock_is_nanoseconds_from_instant() {
    let c = TscClock::monotonic();
    assert_eq!(c.source(), ClockSource::Monotonic);
    assert!(!c.is_tsc_available());
    assert_eq!(c.calibration(), Calibration::identity());
    let a = c.now_ticks();
    std::thread::sleep(Duration::from_millis(5));
    let b = c.now_ticks();
    assert!(c.elapsed_nanos(a, b) >= 5_000_000);
    assert_eq!(c.ticks_to_nanos(1_234), 1_234);
}

#[test]
fn elapsed_is_zero_when_end_precedes_start() {
    let c = TscClock::calibrate(Duration::from_millis(2));
    assert_eq!(c.elapsed_nanos(1_000, 10), 0);
    assert_eq!(c.elapsed_nanos(5, 5), 0);
}

#[test]
fn now_nanos_counts_from_construction() {
    let c = TscClock::calibrate(Duration::from_millis(2));
    let a = c.now_nanos();
    std::thread::sleep(Duration::from_millis(5));
    let b = c.now_nanos();
    assert!(b >= a + 4_000_000, "{a} then {b}");
}

#[test]
fn from_calibration_skips_the_wait() {
    let cal = Calibration::from_frequency(3_000_000_000, 50).unwrap();
    match TscClock::from_calibration(cal, ReadMode::Plain) {
        Some(c) => {
            assert_eq!(c.source(), ClockSource::Tsc);
            assert_eq!(c.calibration(), cal);
            assert_eq!(c.mode(), ReadMode::Plain);
            assert!(c.now_nanos() < 1_000_000_000);
        }
        None => assert!(!TscFeatures::detect().usable()),
    }
}

#[test]
fn fallback_keeps_requested_mode_and_identity() {
    let c = TscClock::fallback(ReadMode::Plain, TscFeatures::none());
    assert_eq!(c.source(), ClockSource::Monotonic);
    assert_eq!(c.mode(), ReadMode::Plain);
    assert_eq!(c.features(), TscFeatures::none());
}

#[test]
fn ticks_are_ordered_across_threads() {
    // A read on one core published with release and observed with acquire
    // on another must not be later than the observer's own read. This is the
    // cross-core sync property; a host with skewed counters fails it.
    let c = TscClock::calibrate(Duration::from_millis(2));
    let slot = Arc::new(AtomicU64::new(0));
    let writer = {
        let slot = Arc::clone(&slot);
        std::thread::spawn(move || {
            for _ in 0..20_000 {
                slot.store(c.now_ticks(), Ordering::Release);
            }
        })
    };
    let mut checked = 0;
    while !writer.is_finished() || checked == 0 {
        let seen = slot.load(Ordering::Acquire);
        let mine = c.now_ticks();
        if seen != 0 {
            assert!(mine >= seen, "observer read {mine} before writer's {seen}");
            checked += 1;
        }
    }
    writer.join().unwrap();
}

#[test]
fn reference_resolution_is_positive_and_sane() {
    let r = reference_resolution_ns();
    assert!((1..=1_000_000).contains(&r), "{r} ns");
}

#[test]
fn source_and_mode_names_are_stable() {
    assert_eq!(ClockSource::Tsc.as_str(), "tsc");
    assert_eq!(ClockSource::Monotonic.as_str(), "monotonic");
    assert_eq!(ClockSource::NanoTime.as_str(), "nano_time");
    assert_eq!(ReadMode::Plain.as_str(), "plain");
    assert_eq!(ReadMode::Lfence.as_str(), "lfence");
    assert_eq!(ReadMode::Rdtscp.as_str(), "rdtscp");
}
