use super::*;

// The Java port's CalibrationTest pins the same vectors to the same numbers.

fn s(before: u64, ns: u64, after: u64) -> ClockSample {
    ClockSample {
        ticks_before: before,
        reference_ns: ns,
        ticks_after: after,
    }
}

/// 3 GHz over one second, 10-tick brackets, a 1 ns reference.
fn linux_like() -> Calibration {
    Calibration::from_samples(
        s(1_000, 1_000, 1_010),
        s(3_000_001_000, 1_000_001_000, 3_000_001_010),
        1,
    )
    .unwrap()
}

/// 4.1856 GHz (CPUID 15H on the dev box) over 20 ms, 40-tick brackets, a
/// 100 ns reference, which is what Windows QPC gives.
fn windows_like() -> Calibration {
    Calibration::from_samples(s(500, 0, 540), s(83_712_500, 20_000_000, 83_712_540), 100).unwrap()
}

#[test]
fn from_samples_recovers_frequency_and_multiplier() {
    let c = linux_like();
    assert_eq!(c.hz(), 3_000_000_000);
    // round(1e9 * 2^32 / 3e9) = round(1431655765.33)
    assert_eq!(c.mult(), 1_431_655_765);
    assert_eq!(c.span_ns(), 1_000_000_000);
}

#[test]
fn error_bound_counts_brackets_and_reference_step() {
    // 10 / 3e9 + 1 / 1e9 = 4.3e-9, which rounds up to 1 ppm.
    assert_eq!(linux_like().error_ppm(), 1);
    // 40 / 83,712,000 + 100 / 2e7 = 5.48e-6, so 6 ppm: the 100 ns step
    // dominates a 20 ms window.
    let w = windows_like();
    assert_eq!(w.hz(), 4_185_600_000);
    assert_eq!(w.error_ppm(), 6);
}

#[test]
fn longer_window_shrinks_the_bound() {
    let short =
        Calibration::from_samples(s(0, 0, 40), s(41_856_000, 10_000_000, 41_856_040), 100).unwrap();
    let long = Calibration::from_samples(
        s(0, 0, 40),
        s(4_185_600_000, 1_000_000_000, 4_185_600_040),
        100,
    )
    .unwrap();
    assert_eq!(short.error_ppm(), 11);
    assert_eq!(long.error_ppm(), 1);
}

#[test]
fn ticks_to_nanos_is_floor_of_fixed_point() {
    let c = linux_like();
    assert_eq!(c.ticks_to_nanos(0), 0);
    assert_eq!(c.ticks_to_nanos(3), 0, "0.9999 ns floors to 0");
    assert_eq!(c.ticks_to_nanos(4), 1);
    assert_eq!(c.ticks_to_nanos(3_000_000_000), 999_999_999);
    assert_eq!(c.ticks_to_nanos(30_000), 9_999);
}

#[test]
fn nanos_to_ticks_rounds_to_nearest() {
    let c = linux_like();
    assert_eq!(c.nanos_to_ticks(1_000_000_000), 3_000_000_000);
    assert_eq!(c.nanos_to_ticks(1), 3);
    let w = windows_like();
    assert_eq!(w.nanos_to_ticks(1), 4, "4.1856 rounds to 4");
    assert_eq!(w.nanos_to_ticks(10), 42, "41.856 rounds to 42");
}

#[test]
fn round_trip_stays_within_fixed_point_error() {
    // One tick of rounding, plus the 32.32 multiplier's own rounding, which
    // at 4.2 GHz is 0.0005 ppm: 42 us over a day.
    let w = windows_like();
    for ns in [1u64, 999, 1_000_000, 123_456_789, 86_400_000_000_000] {
        let back = w.ticks_to_nanos(w.nanos_to_ticks(ns));
        assert!(
            back.abs_diff(ns) <= 1 + ns / 1_000_000_000,
            "{ns} came back as {back}"
        );
    }
}

#[test]
fn error_bound_nanos_rounds_up() {
    let w = windows_like();
    assert_eq!(w.error_bound_nanos(1_000_000), 6);
    assert_eq!(w.error_bound_nanos(1), 1);
    assert_eq!(w.error_bound_nanos(0), 0);
    assert_eq!(Calibration::identity().error_bound_nanos(1_000_000), 0);
}

#[test]
fn identity_is_one_tick_per_nanosecond() {
    let c = Calibration::identity();
    assert_eq!(
        (c.hz(), c.mult(), c.error_ppm(), c.span_ns()),
        (1_000_000_000, 1 << 32, 0, 0)
    );
    for t in [0u64, 1, 7, 1_000_000_007] {
        assert_eq!(c.ticks_to_nanos(t), t);
        assert_eq!(c.nanos_to_ticks(t), t);
    }
}

#[test]
fn from_frequency_matches_from_samples() {
    let f = Calibration::from_frequency(3_000_000_000, 1).unwrap();
    let m = linux_like();
    assert_eq!(
        (f.hz(), f.mult(), f.error_ppm()),
        (m.hz(), m.mult(), m.error_ppm())
    );
    assert_eq!(f.span_ns(), 0);
}

#[test]
fn from_frequency_rejects_out_of_range() {
    assert_eq!(
        Calibration::from_frequency(MIN_HZ - 1, 0),
        Err(CalibrationError::FrequencyOutOfRange)
    );
    assert_eq!(
        Calibration::from_frequency(MAX_HZ + 1, 0),
        Err(CalibrationError::FrequencyOutOfRange)
    );
    assert_eq!(
        Calibration::from_frequency(3_000_000_000, MAX_ERROR_PPM + 1),
        Err(CalibrationError::TooUncertain)
    );
    assert!(Calibration::from_frequency(MIN_HZ, 0).is_ok());
    assert!(Calibration::from_frequency(MAX_HZ, MAX_ERROR_PPM).is_ok());
}

#[test]
fn from_samples_rejects_bad_input() {
    let ok = s(100, 0, 110);
    assert_eq!(
        Calibration::from_samples(s(110, 0, 100), s(9_000, 1_000, 9_010), 1),
        Err(CalibrationError::BracketInverted)
    );
    assert_eq!(
        Calibration::from_samples(ok, s(9_000, 1_000, 8_990), 1),
        Err(CalibrationError::BracketInverted)
    );
    assert_eq!(
        Calibration::from_samples(ok, s(9_000, 0, 9_010), 1),
        Err(CalibrationError::EmptySpan)
    );
    assert_eq!(
        Calibration::from_samples(ok, s(90, 1_000, 100), 1),
        Err(CalibrationError::TicksWentBackwards)
    );
    // 10 ticks in 1 s is 10 Hz.
    assert_eq!(
        Calibration::from_samples(ok, s(110, 1_000_000_000, 120), 1),
        Err(CalibrationError::FrequencyOutOfRange)
    );
    // Brackets as wide as the span: the bound passes 100 percent.
    assert_eq!(
        Calibration::from_samples(s(0, 0, 2_000), s(2_000, 1_000, 4_000), 1),
        Err(CalibrationError::TooUncertain)
    );
}

#[test]
fn conversions_saturate_at_i64_max() {
    let c = linux_like();
    let slow = Calibration::from_frequency(MIN_HZ, MAX_ERROR_PPM).unwrap();
    assert_eq!(slow.ticks_to_nanos(u64::MAX), i64::MAX as u64);
    assert_eq!(c.nanos_to_ticks(u64::MAX), i64::MAX as u64);
    assert_eq!(slow.error_bound_nanos(u64::MAX), i64::MAX as u64);
    assert_eq!(
        Calibration::identity().ticks_to_nanos(i64::MAX as u64),
        i64::MAX as u64
    );
}

#[test]
fn json_contract_is_stable() {
    assert_eq!(
        linux_like().to_json(),
        r#"{"hz":3000000000,"mult":1431655765,"shift":32,"error_ppm":1,"span_ns":1000000000}"#
    );
    assert_eq!(
        Calibration::identity().to_json(),
        r#"{"hz":1000000000,"mult":4294967296,"shift":32,"error_ppm":0,"span_ns":0}"#
    );
}

#[test]
fn error_names_are_stable() {
    let all = [
        (CalibrationError::BracketInverted, "bracket_inverted"),
        (CalibrationError::EmptySpan, "empty_span"),
        (CalibrationError::TicksWentBackwards, "ticks_went_backwards"),
        (
            CalibrationError::FrequencyOutOfRange,
            "frequency_out_of_range",
        ),
        (CalibrationError::TooUncertain, "too_uncertain"),
    ];
    for (e, name) in all {
        assert_eq!(e.as_str(), name);
        assert_eq!(e.to_string(), name);
    }
    let boxed: Box<dyn std::error::Error> = Box::new(CalibrationError::EmptySpan);
    assert_eq!(boxed.to_string(), "empty_span");
}
