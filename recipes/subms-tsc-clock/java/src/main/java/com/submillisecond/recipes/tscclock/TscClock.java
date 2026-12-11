package com.submillisecond.recipes.tscclock;

import java.time.Duration;
import java.util.Objects;
import java.util.Optional;

/**
 * The Java side of the Rust {@code TscClock}, with the same methods. Ticks come
 * from {@code System.nanoTime}, one per nanosecond, and {@link #source()}
 * reports {@link ClockSource#NANO_TIME} on every clock this class builds.
 *
 * <p>The JDK has no way to execute {@code RDTSC}: reaching it would take JNI
 * or the Foreign Function API plus a native library, which the recipe's
 * zero-runtime-dependency rule rules out. On Linux {@code nanoTime} is
 * {@code clock_gettime(CLOCK_MONOTONIC)}, which the vDSO serves from the
 * counter when the kernel's clocksource is {@code tsc}, so the hardware is the
 * same and the cost is the system call's. On Windows it is
 * {@code QueryPerformanceCounter}, which steps in 100 ns increments on current
 * releases; {@link #referenceResolutionNanos()} measures the step.
 */
public final class TscClock {

    private final ReadMode mode;
    private final long epochTicks;

    private TscClock(ReadMode mode) {
        this.mode = mode;
        this.epochTicks = System.nanoTime();
    }

    /** Equivalent to {@code calibrateWith(ReadMode.LFENCE, window)}. */
    public static TscClock calibrate(Duration window) {
        return calibrateWith(ReadMode.LFENCE, window);
    }

    /**
     * Returns a {@code nanoTime} clock at once. There is no counter to
     * calibrate on the JVM, so the window is validated and not waited out.
     */
    public static TscClock calibrateWith(ReadMode mode, Duration window) {
        Objects.requireNonNull(mode, "mode");
        Objects.requireNonNull(window, "window");
        if (window.isNegative()) {
            throw new IllegalArgumentException("window must not be negative");
        }
        return new TscClock(mode);
    }

    /**
     * Always empty: a counter clock needs counter reads, which the JVM cannot
     * make. Use {@link Calibration#ticksToNanos(long)} directly to convert
     * ticks stamped by native code.
     */
    public static Optional<TscClock> fromCalibration(Calibration calibration, ReadMode mode) {
        Objects.requireNonNull(calibration, "calibration");
        Objects.requireNonNull(mode, "mode");
        return Optional.empty();
    }

    /** The fallback clock. On the JVM that is every clock: {@code nanoTime}. */
    public static TscClock monotonic() {
        return new TscClock(ReadMode.LFENCE);
    }

    /** Always {@link ClockSource#NANO_TIME}. */
    public ClockSource source() {
        return ClockSource.NANO_TIME;
    }

    /** Always {@code false}: no Java clock reads the counter. */
    public boolean isTscAvailable() {
        return false;
    }

    /** The mode asked for. It has no effect on a {@code nanoTime} clock. */
    public ReadMode mode() {
        return mode;
    }

    /** {@link Calibration#identity()}: one tick per nanosecond. */
    public Calibration calibration() {
        return Calibration.identity();
    }

    /** {@link TscFeatures#none()}: the JVM cannot read CPUID. */
    public TscFeatures features() {
        return TscFeatures.none();
    }

    /** A raw tick: {@code System.nanoTime()}. */
    public long nowTicks() {
        return System.nanoTime();
    }

    /** Ticks to nanoseconds with this clock's calibration. */
    public long ticksToNanos(long ticks) {
        return Calibration.identity().ticksToNanos(ticks);
    }

    /**
     * Nanoseconds from {@code start} to {@code end}, 0 when {@code end} is
     * earlier. Compared by difference, since {@code nanoTime} may be negative.
     */
    public long elapsedNanos(long start, long end) {
        long d = end - start;
        return d <= 0 ? 0L : Calibration.identity().ticksToNanos(d);
    }

    /** Nanoseconds since the clock was built. */
    public long nowNanos() {
        return elapsedNanos(epochTicks, nowTicks());
    }

    /**
     * The smallest non-zero step {@code nanoTime} shows over a burst of reads:
     * 100 on Windows, small single digits on Linux.
     */
    public static long referenceResolutionNanos() {
        long origin = System.nanoTime();
        long prev = 0L;
        long step = Long.MAX_VALUE;
        for (int i = 0; i < 10_000; i++) {
            long now = System.nanoTime() - origin;
            if (now > prev) {
                step = Math.min(step, now - prev);
                prev = now;
            }
        }
        return step == Long.MAX_VALUE ? 1L : step;
    }
}
