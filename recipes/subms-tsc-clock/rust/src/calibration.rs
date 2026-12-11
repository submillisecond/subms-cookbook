//! Ticks-to-nanoseconds as a 32.32 fixed-point multiplier, and the error
//! bound that says how far to trust it.
//!
//! Everything here is integer arithmetic plus one `f64` ratio whose operation
//! order the Java port repeats, so both ports produce the same numbers for the
//! same samples. The JSON from [`Calibration::to_json`] is the contract.

use core::fmt;

/// Fixed-point shift for [`Calibration::mult`]: `ns = ticks * mult >> SHIFT`.
pub const SHIFT: u32 = 32;

/// Lowest frequency accepted, 1 MHz. Below it the counter is not worth reading.
pub const MIN_HZ: u64 = 1_000_000;
/// Highest frequency accepted, 100 GHz. Above it the inputs are wrong.
pub const MAX_HZ: u64 = 100_000_000_000;
/// Largest error bound accepted, 100 percent.
pub const MAX_ERROR_PPM: u64 = 1_000_000;

const NS_PER_S: u64 = 1_000_000_000;

/// One reading of the reference clock bracketed by two counter reads.
///
/// The true counter value at the reference instant lies somewhere in
/// `[ticks_before, ticks_after]`; the width of that bracket is part of the
/// error bound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockSample {
    /// Counter read immediately before the reference clock.
    pub ticks_before: u64,
    /// Reference clock in nanoseconds.
    pub reference_ns: u64,
    /// Counter read immediately after the reference clock.
    pub ticks_after: u64,
}

impl ClockSample {
    fn mid(&self) -> u64 {
        self.ticks_before + (self.ticks_after - self.ticks_before) / 2
    }

    fn half_width(&self) -> u64 {
        (self.ticks_after - self.ticks_before).div_ceil(2)
    }
}

/// Why a calibration was refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CalibrationError {
    /// A sample's `ticks_after` is below its `ticks_before`.
    BracketInverted,
    /// The reference clock did not advance between the two samples.
    EmptySpan,
    /// The counter did not advance between the two samples.
    TicksWentBackwards,
    /// The implied frequency is outside `[MIN_HZ, MAX_HZ]`.
    FrequencyOutOfRange,
    /// The error bound is above [`MAX_ERROR_PPM`].
    TooUncertain,
}

impl CalibrationError {
    /// Stable snake_case name, identical on both ports.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::BracketInverted => "bracket_inverted",
            Self::EmptySpan => "empty_span",
            Self::TicksWentBackwards => "ticks_went_backwards",
            Self::FrequencyOutOfRange => "frequency_out_of_range",
            Self::TooUncertain => "too_uncertain",
        }
    }
}

impl fmt::Display for CalibrationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::error::Error for CalibrationError {}

/// A counter frequency and the multiplier that turns ticks into nanoseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Calibration {
    hz: u64,
    mult: u64,
    error_ppm: u64,
    span_ns: u64,
}

impl Calibration {
    /// A 1 GHz counter: one tick is one nanosecond. What a nanosecond
    /// clock such as the monotonic fallback is described by.
    pub const fn identity() -> Self {
        Self {
            hz: NS_PER_S,
            mult: 1 << SHIFT,
            error_ppm: 0,
            span_ns: 0,
        }
    }

    /// From a frequency someone else measured or enumerated (CPUID 15H, a
    /// value persisted from an earlier run), with the error bound you assign it.
    pub fn from_frequency(hz: u64, error_ppm: u64) -> Result<Self, CalibrationError> {
        if !(MIN_HZ..=MAX_HZ).contains(&hz) {
            return Err(CalibrationError::FrequencyOutOfRange);
        }
        if error_ppm > MAX_ERROR_PPM {
            return Err(CalibrationError::TooUncertain);
        }
        // 1e9 << 32 is 4.29e18 and fits in a u64, so no widening here.
        let mult = ((NS_PER_S << SHIFT) + hz / 2) / hz;
        Ok(Self {
            hz,
            mult,
            error_ppm,
            span_ns: 0,
        })
    }

    /// From two bracketed samples of the reference clock taken some time
    /// apart. `reference_resolution_ns` is the reference clock's step: on
    /// Linux `CLOCK_MONOTONIC` that is 1, on Windows QPC it is 100.
    ///
    /// The error bound is the sum of two relative errors: the two half
    /// bracket widths over the tick span, and the reference step over the
    /// nanosecond span. Rounding in `mult` adds under 0.02 ppm across the
    /// accepted frequency range and is left out.
    pub fn from_samples(
        start: ClockSample,
        end: ClockSample,
        reference_resolution_ns: u64,
    ) -> Result<Self, CalibrationError> {
        if start.ticks_after < start.ticks_before || end.ticks_after < end.ticks_before {
            return Err(CalibrationError::BracketInverted);
        }
        if end.reference_ns <= start.reference_ns {
            return Err(CalibrationError::EmptySpan);
        }
        let (m0, m1) = (start.mid(), end.mid());
        if m1 <= m0 {
            return Err(CalibrationError::TicksWentBackwards);
        }
        let dt = m1 - m0;
        let dn = end.reference_ns - start.reference_ns;

        let hz = (dt as u128 * NS_PER_S as u128 + dn as u128 / 2) / dn as u128;
        if hz < MIN_HZ as u128 || hz > MAX_HZ as u128 {
            return Err(CalibrationError::FrequencyOutOfRange);
        }
        let mult = (((dn as u128) << SHIFT) + dt as u128 / 2) / dt as u128;

        let half = start.half_width() + end.half_width();
        let rel = half as f64 / dt as f64 + reference_resolution_ns as f64 / dn as f64;
        let ppm = (rel * 1e6).ceil();
        if ppm > MAX_ERROR_PPM as f64 {
            return Err(CalibrationError::TooUncertain);
        }
        Ok(Self {
            hz: hz as u64,
            mult: mult as u64,
            error_ppm: ppm as u64,
            span_ns: dn,
        })
    }

    /// Counter frequency in Hz, rounded to the nearest Hz.
    pub const fn hz(&self) -> u64 {
        self.hz
    }

    /// Nanoseconds per tick in 32.32 fixed point.
    pub const fn mult(&self) -> u64 {
        self.mult
    }

    /// Relative error bound in parts per million, rounded up.
    pub const fn error_ppm(&self) -> u64 {
        self.error_ppm
    }

    /// Length of the calibration window in nanoseconds; 0 when the frequency
    /// was supplied.
    pub const fn span_ns(&self) -> u64 {
        self.span_ns
    }

    /// Ticks to nanoseconds, saturating at `i64::MAX` (292 years) so the
    /// result fits a Java `long` too.
    #[inline]
    pub const fn ticks_to_nanos(&self, ticks: u64) -> u64 {
        let ns = (ticks as u128 * self.mult as u128) >> SHIFT;
        if ns > i64::MAX as u128 {
            i64::MAX as u64
        } else {
            ns as u64
        }
    }

    /// Nanoseconds to ticks, rounded to the nearest tick and saturating at
    /// `i64::MAX`. For turning a timeout into a deadline on the counter.
    pub const fn nanos_to_ticks(&self, nanos: u64) -> u64 {
        let t = (nanos as u128 * self.hz as u128 + NS_PER_S as u128 / 2) / NS_PER_S as u128;
        if t > i64::MAX as u128 {
            i64::MAX as u64
        } else {
            t as u64
        }
    }

    /// Worst-case error, in nanoseconds rounded up, of an interval of
    /// `interval_ns` measured with this calibration.
    pub const fn error_bound_nanos(&self, interval_ns: u64) -> u64 {
        let e = (interval_ns as u128 * self.error_ppm as u128).div_ceil(1_000_000);
        if e > i64::MAX as u128 {
            i64::MAX as u64
        } else {
            e as u64
        }
    }

    /// The JSON contract, byte-identical to the Java port's `toJson()`.
    pub fn to_json(&self) -> String {
        format!(
            "{{\"hz\":{},\"mult\":{},\"shift\":{},\"error_ppm\":{},\"span_ns\":{}}}",
            self.hz, self.mult, SHIFT, self.error_ppm, self.span_ns
        )
    }
}

#[cfg(test)]
#[path = "calibration_tests.rs"]
mod tests;
