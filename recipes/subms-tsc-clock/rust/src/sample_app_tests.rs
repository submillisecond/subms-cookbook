//! Pins what `sample_app` prints in its offline section, which the Java
//! port prints byte for byte, and the live section's stamping pattern.

use super::*;
use std::time::Duration;

const HOPS: [u64; 4] = [9_000_000_000, 9_000_001_350, 9_000_002_910, 9_000_004_200];

#[test]
fn offline_capture_converts_to_fixed_numbers() {
    let cal = Calibration::from_frequency(3_000_000_000, 2).unwrap();
    assert_eq!(
        cal.to_json(),
        r#"{"hz":3000000000,"mult":1431655765,"shift":32,"error_ppm":2,"span_ns":0}"#
    );
    let hops: Vec<u64> = HOPS
        .windows(2)
        .map(|w| cal.ticks_to_nanos(w[1] - w[0]))
        .collect();
    // 450, 520 and 430 ns exactly; the multiplier sits a hair under 1/3 ns
    // per tick, so each floors one below.
    assert_eq!(hops, [449, 519, 429]);
    let total = cal.ticks_to_nanos(HOPS[3] - HOPS[0]);
    assert_eq!(total, 1_399);
    assert_eq!(cal.error_bound_nanos(total), 1);
}

#[test]
fn live_stamps_convert_in_order() {
    let clock = TscClock::calibrate(Duration::from_millis(5));
    let mut stamps = [0u64; 3];
    for s in stamps.iter_mut() {
        *s = clock.now_ticks();
        std::hint::black_box((0..1_000u64).sum::<u64>());
    }
    assert!(stamps.windows(2).all(|w| w[1] >= w[0]));
    let total = clock.elapsed_nanos(stamps[0], stamps[2]);
    let parts =
        clock.elapsed_nanos(stamps[0], stamps[1]) + clock.elapsed_nanos(stamps[1], stamps[2]);
    // Flooring each part can lose at most a nanosecond per part.
    assert!(total.abs_diff(parts) <= 1, "{total} vs {parts}");
    assert!(total < 100_000_000);
}
