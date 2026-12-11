package com.submillisecond.recipes.tscclock;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import org.junit.jupiter.api.Test;

/** Same vectors and the same expected numbers as the Rust calibration_tests.rs. */
final class CalibrationTest {

    private static ClockSample s(long before, long ns, long after) {
        return new ClockSample(before, ns, after);
    }

    /** 3 GHz over one second, 10-tick brackets, a 1 ns reference. */
    private static Calibration linuxLike() throws CalibrationException {
        return Calibration.fromSamples(
            s(1_000, 1_000, 1_010), s(3_000_001_000L, 1_000_001_000L, 3_000_001_010L), 1);
    }

    /** 4.1856 GHz over 20 ms, 40-tick brackets, a 100 ns reference (Windows QPC). */
    private static Calibration windowsLike() throws CalibrationException {
        return Calibration.fromSamples(s(500, 0, 540), s(83_712_500L, 20_000_000L, 83_712_540L), 100);
    }

    private static CalibrationError refused(ClockSample a, ClockSample b, long res) {
        return assertThrows(CalibrationException.class, () -> Calibration.fromSamples(a, b, res)).error();
    }

    @Test
    void fromSamplesRecoversFrequencyAndMultiplier() throws Exception {
        Calibration c = linuxLike();
        assertEquals(3_000_000_000L, c.hz());
        assertEquals(1_431_655_765L, c.mult());
        assertEquals(1_000_000_000L, c.spanNs());
    }

    @Test
    void errorBoundCountsBracketsAndReferenceStep() throws Exception {
        assertEquals(1L, linuxLike().errorPpm());
        Calibration w = windowsLike();
        assertEquals(4_185_600_000L, w.hz());
        assertEquals(6L, w.errorPpm());
    }

    @Test
    void longerWindowShrinksTheBound() throws Exception {
        Calibration shortWin = Calibration.fromSamples(s(0, 0, 40), s(41_856_000L, 10_000_000L, 41_856_040L), 100);
        Calibration longWin = Calibration.fromSamples(
            s(0, 0, 40), s(4_185_600_000L, 1_000_000_000L, 4_185_600_040L), 100);
        assertEquals(11L, shortWin.errorPpm());
        assertEquals(1L, longWin.errorPpm());
    }

    @Test
    void ticksToNanosIsFloorOfFixedPoint() throws Exception {
        Calibration c = linuxLike();
        assertEquals(0L, c.ticksToNanos(0));
        assertEquals(0L, c.ticksToNanos(3));
        assertEquals(1L, c.ticksToNanos(4));
        assertEquals(999_999_999L, c.ticksToNanos(3_000_000_000L));
        assertEquals(9_999L, c.ticksToNanos(30_000));
    }

    @Test
    void nanosToTicksRoundsToNearest() throws Exception {
        Calibration c = linuxLike();
        assertEquals(3_000_000_000L, c.nanosToTicks(1_000_000_000L));
        assertEquals(3L, c.nanosToTicks(1));
        Calibration w = windowsLike();
        assertEquals(4L, w.nanosToTicks(1));
        assertEquals(42L, w.nanosToTicks(10));
    }

    @Test
    void roundTripStaysWithinFixedPointError() throws Exception {
        Calibration w = windowsLike();
        for (long ns : new long[] {1, 999, 1_000_000, 123_456_789, 86_400_000_000_000L}) {
            long back = w.ticksToNanos(w.nanosToTicks(ns));
            assertTrue(Math.abs(back - ns) <= 1 + ns / 1_000_000_000L, ns + " came back as " + back);
        }
    }

    @Test
    void errorBoundNanosRoundsUp() throws Exception {
        Calibration w = windowsLike();
        assertEquals(6L, w.errorBoundNanos(1_000_000));
        assertEquals(1L, w.errorBoundNanos(1));
        assertEquals(0L, w.errorBoundNanos(0));
        assertEquals(0L, Calibration.identity().errorBoundNanos(1_000_000));
    }

    @Test
    void identityIsOneTickPerNanosecond() {
        Calibration c = Calibration.identity();
        assertEquals(1_000_000_000L, c.hz());
        assertEquals(1L << 32, c.mult());
        assertEquals(0L, c.errorPpm());
        assertEquals(0L, c.spanNs());
        for (long t : new long[] {0, 1, 7, 1_000_000_007L}) {
            assertEquals(t, c.ticksToNanos(t));
            assertEquals(t, c.nanosToTicks(t));
        }
    }

    @Test
    void fromFrequencyMatchesFromSamples() throws Exception {
        Calibration f = Calibration.fromFrequency(3_000_000_000L, 1);
        Calibration m = linuxLike();
        assertEquals(m.hz(), f.hz());
        assertEquals(m.mult(), f.mult());
        assertEquals(m.errorPpm(), f.errorPpm());
        assertEquals(0L, f.spanNs());
    }

    @Test
    void fromFrequencyRejectsOutOfRange() throws Exception {
        assertEquals(CalibrationError.FREQUENCY_OUT_OF_RANGE, assertThrows(CalibrationException.class,
            () -> Calibration.fromFrequency(Calibration.MIN_HZ - 1, 0)).error());
        assertEquals(CalibrationError.FREQUENCY_OUT_OF_RANGE, assertThrows(CalibrationException.class,
            () -> Calibration.fromFrequency(Calibration.MAX_HZ + 1, 0)).error());
        assertEquals(CalibrationError.TOO_UNCERTAIN, assertThrows(CalibrationException.class,
            () -> Calibration.fromFrequency(3_000_000_000L, Calibration.MAX_ERROR_PPM + 1)).error());
        assertEquals(CalibrationError.TOO_UNCERTAIN, assertThrows(CalibrationException.class,
            () -> Calibration.fromFrequency(3_000_000_000L, -1)).error());
        Calibration.fromFrequency(Calibration.MIN_HZ, 0);
        Calibration.fromFrequency(Calibration.MAX_HZ, Calibration.MAX_ERROR_PPM);
    }

    @Test
    void fromSamplesRejectsBadInput() {
        ClockSample ok = s(100, 0, 110);
        assertEquals(CalibrationError.BRACKET_INVERTED, refused(s(110, 0, 100), s(9_000, 1_000, 9_010), 1));
        assertEquals(CalibrationError.BRACKET_INVERTED, refused(ok, s(9_000, 1_000, 8_990), 1));
        assertEquals(CalibrationError.EMPTY_SPAN, refused(ok, s(9_000, 0, 9_010), 1));
        assertEquals(CalibrationError.TICKS_WENT_BACKWARDS, refused(ok, s(90, 1_000, 100), 1));
        assertEquals(CalibrationError.FREQUENCY_OUT_OF_RANGE, refused(ok, s(110, 1_000_000_000L, 120), 1));
        assertEquals(CalibrationError.TOO_UNCERTAIN, refused(s(0, 0, 2_000), s(2_000, 1_000, 4_000), 1));
    }

    @Test
    void conversionsSaturateAtLongMax() throws Exception {
        Calibration c = linuxLike();
        Calibration slow = Calibration.fromFrequency(Calibration.MIN_HZ, Calibration.MAX_ERROR_PPM);
        long u64Max = -1L;
        assertEquals(Long.MAX_VALUE, slow.ticksToNanos(u64Max));
        assertEquals(Long.MAX_VALUE, c.nanosToTicks(u64Max));
        assertEquals(Long.MAX_VALUE, c.nanosToTicks(Long.MAX_VALUE));
        assertEquals(Long.MAX_VALUE, slow.errorBoundNanos(u64Max));
        assertEquals(Long.MAX_VALUE, Calibration.identity().ticksToNanos(Long.MAX_VALUE));
    }

    @Test
    void fastAndSlowPathsAgreeWithExactArithmetic() throws Exception {
        java.math.BigInteger ns1 = java.math.BigInteger.valueOf(1_000_000_000L);
        for (Calibration c : new Calibration[] {windowsLike(), linuxLike(),
                Calibration.fromFrequency(Calibration.MAX_HZ, 1)}) {
            long edgeSecs = (Long.MAX_VALUE - c.hz()) / c.hz();
            long[] probes = {0, 1, 999_999_999L, 2_300_000_000L, 86_400_000_000_000L,
                edgeSecs * 1_000_000_000L + 999_999_999L, Long.MAX_VALUE};
            for (long ns : probes) {
                if (ns < 0) {
                    continue;
                }
                java.math.BigInteger exact = java.math.BigInteger.valueOf(ns)
                    .multiply(java.math.BigInteger.valueOf(c.hz()))
                    .add(java.math.BigInteger.valueOf(500_000_000L)).divide(ns1);
                long want = exact.bitLength() > 63 ? Long.MAX_VALUE : exact.longValue();
                assertEquals(want, c.nanosToTicks(ns), c.hz() + " Hz, " + ns + " ns");
            }
        }
        Calibration w = windowsLike();
        long e = (Long.MAX_VALUE - 999_999L) / w.errorPpm();
        assertEquals((e * 6 + 999_999) / 1_000_000, w.errorBoundNanos(e));
        assertTrue(w.errorBoundNanos(e + 1) >= w.errorBoundNanos(e));
    }

    @Test
    void jsonContractIsStable() throws Exception {
        assertEquals("{\"hz\":3000000000,\"mult\":1431655765,\"shift\":32,\"error_ppm\":1,\"span_ns\":1000000000}",
            linuxLike().toJson());
        assertEquals("{\"hz\":1000000000,\"mult\":4294967296,\"shift\":32,\"error_ppm\":0,\"span_ns\":0}",
            Calibration.identity().toJson());
        assertEquals(Calibration.identity().toJson(), Calibration.identity().toString());
    }

    @Test
    void equalityIsByValue() throws Exception {
        Calibration a = Calibration.fromFrequency(3_000_000_000L, 1);
        Calibration b = Calibration.fromFrequency(3_000_000_000L, 1);
        assertEquals(a, b);
        assertEquals(a.hashCode(), b.hashCode());
        assertTrue(!a.equals(linuxLike()), "span differs");
        assertTrue(!a.equals("x"));
    }

    @Test
    void errorNamesAreStable() {
        String[][] all = {
            {"BRACKET_INVERTED", "bracket_inverted"},
            {"EMPTY_SPAN", "empty_span"},
            {"TICKS_WENT_BACKWARDS", "ticks_went_backwards"},
            {"FREQUENCY_OUT_OF_RANGE", "frequency_out_of_range"},
            {"TOO_UNCERTAIN", "too_uncertain"},
        };
        for (String[] row : all) {
            CalibrationError e = CalibrationError.valueOf(row[0]);
            assertEquals(row[1], e.asStr());
            assertEquals(row[1], new CalibrationException(e).getMessage());
        }
    }
}
