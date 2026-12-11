//! The clock: a counter source, a read mode, and the calibration that turns
//! its ticks into nanoseconds.

use std::time::{Duration, Instant};

use crate::calibration::{Calibration, ClockSample};
use crate::raw::TscFeatures;

/// Where a clock's ticks come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClockSource {
    /// The x86 time-stamp counter, calibrated against the monotonic clock.
    Tsc,
    /// `std::time::Instant`, one tick per nanosecond. The fallback when the
    /// counter is missing, not invariant, or failed calibration.
    Monotonic,
    /// `System.nanoTime`. Only the Java port reports it; listed here so the
    /// two enums map one to one.
    NanoTime,
}

impl ClockSource {
    /// Stable snake_case name, identical on both ports.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Tsc => "tsc",
            Self::Monotonic => "monotonic",
            Self::NanoTime => "nano_time",
        }
    }
}

/// Which instruction sequence reads the counter. Only meaningful when the
/// source is [`ClockSource::Tsc`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReadMode {
    /// `RDTSC` alone. Cheapest; may be reordered around the code it times.
    Plain,
    /// `LFENCE; RDTSC`. Waits for earlier instructions; the start read.
    Lfence,
    /// `RDTSCP; LFENCE`. Waits for earlier instructions and holds later ones;
    /// the end read. Falls back to `Lfence` on a CPU without `RDTSCP`.
    Rdtscp,
}

impl ReadMode {
    /// Stable snake_case name, identical on both ports.
    pub const fn as_str(&self) -> &'static str {
        match self {
            Self::Plain => "plain",
            Self::Lfence => "lfence",
            Self::Rdtscp => "rdtscp",
        }
    }
}

/// Reads taken per calibration sample; the narrowest bracket wins. A
/// preemption or an interrupt lands in one of them, rarely in all.
const SAMPLE_TRIES: usize = 32;

/// A calibrated clock. Cheap to copy; read it from any thread.
#[derive(Clone, Copy, Debug)]
pub struct TscClock {
    source: ClockSource,
    mode: ReadMode,
    calibration: Calibration,
    features: TscFeatures,
    epoch: Instant,
    epoch_ticks: u64,
}

impl TscClock {
    /// Calibrate with [`ReadMode::Lfence`] over `window`. Blocks for
    /// `window`; 10 to 100 ms gives an error bound in the low ppm on Linux.
    pub fn calibrate(window: Duration) -> Self {
        Self::calibrate_with(ReadMode::Lfence, window)
    }

    /// Calibrate the counter against `Instant` over `window`, reading with
    /// `mode`. Falls back to [`TscClock::monotonic`] when the counter is
    /// missing or not invariant, or when the samples are refused.
    pub fn calibrate_with(mode: ReadMode, window: Duration) -> Self {
        let features = TscFeatures::detect();
        if !features.usable() {
            return Self::fallback(mode, features);
        }
        let mode = effective_mode(mode, &features);
        let epoch = Instant::now();
        let resolution = reference_resolution_ns();
        let start = sample(mode, epoch);
        std::thread::sleep(window);
        let end = sample(mode, epoch);
        match Calibration::from_samples(start, end, resolution) {
            Ok(calibration) => Self {
                source: ClockSource::Tsc,
                mode,
                calibration,
                features,
                epoch,
                epoch_ticks: start.ticks_before,
            },
            Err(_) => Self::fallback(mode, features),
        }
    }

    /// A counter clock from a calibration you already hold, with no wait.
    /// `None` when the counter cannot back a clock on this machine.
    pub fn from_calibration(calibration: Calibration, mode: ReadMode) -> Option<Self> {
        let features = TscFeatures::detect();
        if !features.usable() {
            return None;
        }
        let mode = effective_mode(mode, &features);
        Some(Self {
            source: ClockSource::Tsc,
            mode,
            calibration,
            features,
            epoch: Instant::now(),
            epoch_ticks: read(ClockSource::Tsc, mode, Instant::now()),
        })
    }

    /// The fallback clock, `Instant` in nanosecond ticks, whatever the CPU has.
    pub fn monotonic() -> Self {
        Self::fallback(ReadMode::Lfence, TscFeatures::detect())
    }

    fn fallback(mode: ReadMode, features: TscFeatures) -> Self {
        Self {
            source: ClockSource::Monotonic,
            mode,
            calibration: Calibration::identity(),
            features,
            epoch: Instant::now(),
            epoch_ticks: 0,
        }
    }

    /// Where the ticks come from.
    pub const fn source(&self) -> ClockSource {
        self.source
    }

    /// True only when ticks are read from the counter.
    pub const fn is_tsc_available(&self) -> bool {
        matches!(self.source, ClockSource::Tsc)
    }

    /// The read sequence in use (after any `Rdtscp` to `Lfence` fallback).
    pub const fn mode(&self) -> ReadMode {
        self.mode
    }

    /// The ticks-to-nanoseconds conversion and its error bound.
    pub const fn calibration(&self) -> Calibration {
        self.calibration
    }

    /// The CPUID bits seen when the clock was built.
    pub const fn features(&self) -> TscFeatures {
        self.features
    }

    /// A raw tick. Subtract two and convert the difference; that keeps the
    /// conversion off the path being timed.
    #[inline(always)]
    pub fn now_ticks(&self) -> u64 {
        read(self.source, self.mode, self.epoch)
    }

    /// Ticks to nanoseconds with this clock's calibration.
    #[inline]
    pub const fn ticks_to_nanos(&self, ticks: u64) -> u64 {
        self.calibration.ticks_to_nanos(ticks)
    }

    /// Nanoseconds from `start` to `end`, 0 when `end` is earlier.
    #[inline]
    pub const fn elapsed_nanos(&self, start: u64, end: u64) -> u64 {
        self.calibration.ticks_to_nanos(end.saturating_sub(start))
    }

    /// Nanoseconds since the clock was built.
    #[inline]
    pub fn now_nanos(&self) -> u64 {
        self.elapsed_nanos(self.epoch_ticks, self.now_ticks())
    }
}

fn effective_mode(mode: ReadMode, features: &TscFeatures) -> ReadMode {
    if mode == ReadMode::Rdtscp && !features.has_rdtscp {
        ReadMode::Lfence
    } else {
        mode
    }
}

#[inline(always)]
#[cfg_attr(not(target_arch = "x86_64"), allow(unused_variables))]
fn read(source: ClockSource, mode: ReadMode, epoch: Instant) -> u64 {
    match source {
        #[cfg(target_arch = "x86_64")]
        ClockSource::Tsc => match mode {
            ReadMode::Plain => crate::raw::read_tsc(),
            ReadMode::Lfence => crate::raw::read_tsc_lfence(),
            ReadMode::Rdtscp => crate::raw::read_tscp().0,
        },
        _ => epoch.elapsed().as_nanos() as u64,
    }
}

fn sample(mode: ReadMode, epoch: Instant) -> ClockSample {
    let mut best = ClockSample {
        ticks_before: 0,
        reference_ns: 0,
        ticks_after: u64::MAX,
    };
    for _ in 0..SAMPLE_TRIES {
        let before = read(ClockSource::Tsc, mode, epoch);
        let ns = epoch.elapsed().as_nanos() as u64;
        let after = read(ClockSource::Tsc, mode, epoch);
        if after.wrapping_sub(before) < best.ticks_after.wrapping_sub(best.ticks_before) {
            best = ClockSample {
                ticks_before: before,
                reference_ns: ns,
                ticks_after: after,
            };
        }
    }
    best
}

/// The smallest non-zero step `Instant` shows over a burst of reads, in
/// nanoseconds. Feeds the error bound: 100 on Windows (QPC at 10 MHz), small
/// single digits or 1 on Linux.
pub fn reference_resolution_ns() -> u64 {
    let origin = Instant::now();
    let mut prev = 0u64;
    let mut step = u64::MAX;
    for _ in 0..10_000 {
        let now = origin.elapsed().as_nanos() as u64;
        if now > prev {
            step = step.min(now - prev);
            prev = now;
        }
    }
    if step == u64::MAX { 1 } else { step }
}

#[cfg(test)]
#[path = "clock_tests.rs"]
mod tests;
