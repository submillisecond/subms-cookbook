//! A calibrated x86 time-stamp counter clock. Read the counter in about
//! 7 ns with `RDTSC` (10 ns fenced), subtract two reads, and convert the
//! difference to nanoseconds with a 32.32 fixed-point multiplier measured
//! against the monotonic clock, which comes with an error bound in ppm.
//!
//! The counter is a clock only when CPUID 80000007H EDX bit 8 (invariant
//! TSC) is set. Without it, on a target that is not `x86_64`, or when the
//! calibration samples are refused, [`TscClock`] runs on `std::time::Instant`
//! and says so through [`TscClock::source`].
//!
//! ```
//! use std::time::Duration;
//! use subms_tsc_clock::{ClockSource, TscClock};
//!
//! let clock = TscClock::calibrate(Duration::from_millis(10));
//! let t0 = clock.now_ticks();
//! let t1 = clock.now_ticks();
//! let ns = clock.elapsed_nanos(t0, t1);
//! assert!(ns < 1_000_000);
//! assert!(matches!(clock.source(), ClockSource::Tsc | ClockSource::Monotonic));
//! ```
//!
//! Full writeup, design notes and measured benchmarks:
//! <https://www.submillisecond.com/cookbook/recipes/subms-tsc-clock>

pub mod calibration;
pub mod clock;
pub mod raw;

#[cfg(feature = "harness")]
pub mod recipe;

pub use calibration::{Calibration, CalibrationError, ClockSample, SHIFT};
pub use clock::{ClockSource, ReadMode, TscClock, reference_resolution_ns};
pub use raw::{TscFeatures, tsc_hz_from_leaf15};

#[cfg(test)]
#[path = "sample_app_tests.rs"]
mod sample_app_tests;
