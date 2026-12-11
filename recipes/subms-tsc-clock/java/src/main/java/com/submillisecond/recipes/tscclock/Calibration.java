package com.submillisecond.recipes.tscclock;

import java.math.BigInteger;
import java.util.Objects;

/**
 * A counter frequency and the 32.32 fixed-point multiplier that turns its
 * ticks into nanoseconds, with an error bound in ppm.
 *
 * <p>Same arithmetic as the Rust crate, operation for operation, so the same
 * samples produce the same {@link #toJson()}. Tick and nanosecond values are
 * unsigned 64-bit on the Rust side; here they are {@code long} and stay below
 * 2^63, which a TSC reaches after about 70 years at 4 GHz. The 128-bit steps
 * that run once per calibration use {@link BigInteger}; the conversions on the
 * hot path use {@link Math#unsignedMultiplyHigh}.
 */
public final class Calibration {

    /** Fixed-point shift for {@link #mult()}: {@code ns = ticks * mult >> SHIFT}. */
    public static final int SHIFT = 32;
    /** Lowest frequency accepted, 1 MHz. */
    public static final long MIN_HZ = 1_000_000L;
    /** Highest frequency accepted, 100 GHz. */
    public static final long MAX_HZ = 100_000_000_000L;
    /** Largest error bound accepted, 100 percent. */
    public static final long MAX_ERROR_PPM = 1_000_000L;

    private static final long NS_PER_S = 1_000_000_000L;
    private static final BigInteger BIG_NS_PER_S = BigInteger.valueOf(NS_PER_S);
    private static final BigInteger BIG_PPM = BigInteger.valueOf(1_000_000L);
    private static final BigInteger BIG_I64_MAX = BigInteger.valueOf(Long.MAX_VALUE);
    // Largest hz for which a sub-second remainder times hz cannot overflow.
    private static final long SPLIT_SAFE_HZ = (Long.MAX_VALUE - NS_PER_S / 2) / (NS_PER_S - 1);
    private static final Calibration IDENTITY = new Calibration(NS_PER_S, 1L << SHIFT, 0L, 0L);

    private final long hz;
    private final long mult;
    private final long errorPpm;
    private final long spanNs;

    private Calibration(long hz, long mult, long errorPpm, long spanNs) {
        this.hz = hz;
        this.mult = mult;
        this.errorPpm = errorPpm;
        this.spanNs = spanNs;
    }

    /** A 1 GHz counter: one tick is one nanosecond. Describes {@code System.nanoTime}. */
    public static Calibration identity() {
        return IDENTITY;
    }

    /**
     * From a frequency measured or enumerated elsewhere, with the error bound
     * you assign it.
     *
     * @throws CalibrationException {@code FREQUENCY_OUT_OF_RANGE} or {@code TOO_UNCERTAIN}
     */
    public static Calibration fromFrequency(long hz, long errorPpm) throws CalibrationException {
        if (hz < MIN_HZ || hz > MAX_HZ) {
            throw new CalibrationException(CalibrationError.FREQUENCY_OUT_OF_RANGE);
        }
        if (errorPpm < 0 || errorPpm > MAX_ERROR_PPM) {
            throw new CalibrationException(CalibrationError.TOO_UNCERTAIN);
        }
        long mult = ((NS_PER_S << SHIFT) + hz / 2) / hz;
        return new Calibration(hz, mult, errorPpm, 0L);
    }

    /**
     * From two bracketed samples of a reference clock taken some time apart.
     * The error bound is the two half bracket widths over the tick span plus
     * the reference step over the nanosecond span.
     *
     * @param referenceResolutionNs the reference clock's step in nanoseconds
     * @throws CalibrationException when the samples cannot give a calibration
     */
    public static Calibration fromSamples(ClockSample start, ClockSample end, long referenceResolutionNs)
            throws CalibrationException {
        Objects.requireNonNull(start, "start");
        Objects.requireNonNull(end, "end");
        if (start.ticksAfter() < start.ticksBefore() || end.ticksAfter() < end.ticksBefore()) {
            throw new CalibrationException(CalibrationError.BRACKET_INVERTED);
        }
        if (end.referenceNs() <= start.referenceNs()) {
            throw new CalibrationException(CalibrationError.EMPTY_SPAN);
        }
        long m0 = start.mid();
        long m1 = end.mid();
        if (m1 <= m0) {
            throw new CalibrationException(CalibrationError.TICKS_WENT_BACKWARDS);
        }
        long dt = m1 - m0;
        long dn = end.referenceNs() - start.referenceNs();
        BigInteger bdt = BigInteger.valueOf(dt);
        BigInteger bdn = BigInteger.valueOf(dn);

        BigInteger bhz = bdt.multiply(BIG_NS_PER_S).add(bdn.shiftRight(1)).divide(bdn);
        if (bhz.compareTo(BigInteger.valueOf(MIN_HZ)) < 0 || bhz.compareTo(BigInteger.valueOf(MAX_HZ)) > 0) {
            throw new CalibrationException(CalibrationError.FREQUENCY_OUT_OF_RANGE);
        }
        long m = bdn.shiftLeft(SHIFT).add(bdt.shiftRight(1)).divide(bdt).longValueExact();

        long half = start.halfWidth() + end.halfWidth();
        double rel = (double) half / (double) dt + (double) referenceResolutionNs / (double) dn;
        double ppm = Math.ceil(rel * 1e6);
        if (ppm > (double) MAX_ERROR_PPM) {
            throw new CalibrationException(CalibrationError.TOO_UNCERTAIN);
        }
        return new Calibration(bhz.longValueExact(), m, (long) ppm, dn);
    }

    /** Counter frequency in Hz, rounded to the nearest Hz. */
    public long hz() {
        return hz;
    }

    /** Nanoseconds per tick in 32.32 fixed point. */
    public long mult() {
        return mult;
    }

    /** Relative error bound in parts per million, rounded up. */
    public long errorPpm() {
        return errorPpm;
    }

    /** Length of the calibration window in nanoseconds; 0 when the frequency was supplied. */
    public long spanNs() {
        return spanNs;
    }

    /**
     * Ticks to nanoseconds, saturating at {@code Long.MAX_VALUE}. The tick
     * count is read as unsigned, as in the Rust port.
     */
    public long ticksToNanos(long ticks) {
        long hi = Math.unsignedMultiplyHigh(ticks, mult);
        if ((hi >>> (63 - SHIFT)) != 0) {
            return Long.MAX_VALUE;
        }
        return (hi << (64 - SHIFT)) | ((ticks * mult) >>> SHIFT);
    }

    /** Nanoseconds to ticks, rounded to the nearest tick and saturating at {@code Long.MAX_VALUE}. */
    public long nanosToTicks(long nanos) {
        // Whole seconds times hz is exact, so only the sub-second remainder
        // needs rounding; this matches the single 128-bit division in Rust.
        if (nanos >= 0 && hz <= SPLIT_SAFE_HZ) {
            long secs = nanos / NS_PER_S;
            if (secs <= (Long.MAX_VALUE - hz) / hz) {
                long rem = nanos % NS_PER_S;
                return secs * hz + (rem * hz + NS_PER_S / 2) / NS_PER_S;
            }
        }
        return saturate(unsigned(nanos).multiply(BigInteger.valueOf(hz))
            .add(BigInteger.valueOf(NS_PER_S / 2)).divide(BIG_NS_PER_S));
    }

    /** Worst-case error, in nanoseconds rounded up, of an interval measured with this calibration. */
    public long errorBoundNanos(long intervalNs) {
        if (errorPpm == 0) {
            return 0L;
        }
        if (intervalNs >= 0 && intervalNs <= (Long.MAX_VALUE - 999_999L) / errorPpm) {
            return (intervalNs * errorPpm + 999_999L) / 1_000_000L;
        }
        return saturate(unsigned(intervalNs).multiply(BigInteger.valueOf(errorPpm))
            .add(BigInteger.valueOf(999_999L)).divide(BIG_PPM));
    }

    /** The JSON contract, byte-identical to the Rust port's {@code to_json()}. */
    public String toJson() {
        return "{\"hz\":" + hz + ",\"mult\":" + mult + ",\"shift\":" + SHIFT
            + ",\"error_ppm\":" + errorPpm + ",\"span_ns\":" + spanNs + "}";
    }

    @Override
    public boolean equals(Object o) {
        return o instanceof Calibration c
            && hz == c.hz && mult == c.mult && errorPpm == c.errorPpm && spanNs == c.spanNs;
    }

    @Override
    public int hashCode() {
        return Objects.hash(hz, mult, errorPpm, spanNs);
    }

    @Override
    public String toString() {
        return toJson();
    }

    private static BigInteger unsigned(long v) {
        BigInteger b = BigInteger.valueOf(v);
        return v >= 0 ? b : b.add(BigInteger.ONE.shiftLeft(64));
    }

    private static long saturate(BigInteger v) {
        return v.compareTo(BIG_I64_MAX) > 0 ? Long.MAX_VALUE : v.longValue();
    }
}
