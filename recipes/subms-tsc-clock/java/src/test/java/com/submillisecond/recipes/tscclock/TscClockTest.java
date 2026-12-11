package com.submillisecond.recipes.tscclock;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.time.Duration;
import java.util.concurrent.atomic.AtomicLong;

import org.junit.jupiter.api.Test;

final class TscClockTest {

    private static final Duration WINDOW = Duration.ofMillis(20);

    @Test
    void everyClockReportsNanoTime() {
        for (TscClock c : new TscClock[] {
                TscClock.calibrate(WINDOW), TscClock.calibrateWith(ReadMode.RDTSCP, WINDOW), TscClock.monotonic()}) {
            assertEquals(ClockSource.NANO_TIME, c.source());
            assertFalse(c.isTscAvailable());
            assertEquals(Calibration.identity(), c.calibration());
            assertEquals(TscFeatures.none(), c.features());
        }
    }

    @Test
    void calibrateDoesNotWaitOutTheWindow() {
        long t0 = System.nanoTime();
        TscClock.calibrate(Duration.ofSeconds(10));
        assertTrue(System.nanoTime() - t0 < 1_000_000_000L, "nothing to calibrate on the JVM");
    }

    @Test
    void calibrateKeepsTheRequestedMode() {
        assertEquals(ReadMode.LFENCE, TscClock.calibrate(WINDOW).mode());
        assertEquals(ReadMode.PLAIN, TscClock.calibrateWith(ReadMode.PLAIN, WINDOW).mode());
        assertEquals(ReadMode.LFENCE, TscClock.monotonic().mode());
    }

    @Test
    void calibrateRejectsBadArguments() {
        assertThrows(NullPointerException.class, () -> TscClock.calibrate(null));
        assertThrows(NullPointerException.class, () -> TscClock.calibrateWith(null, WINDOW));
        assertThrows(IllegalArgumentException.class, () -> TscClock.calibrate(Duration.ofMillis(-1)));
    }

    @Test
    void fromCalibrationIsAlwaysEmpty() throws Exception {
        Calibration cal = Calibration.fromFrequency(3_000_000_000L, 50);
        assertTrue(TscClock.fromCalibration(cal, ReadMode.PLAIN).isEmpty());
        assertThrows(NullPointerException.class, () -> TscClock.fromCalibration(null, ReadMode.PLAIN));
        assertThrows(NullPointerException.class, () -> TscClock.fromCalibration(cal, null));
    }

    @Test
    void elapsedAgreesWithNanoTime() throws Exception {
        TscClock c = TscClock.calibrate(WINDOW);
        long r0 = System.nanoTime();
        long t0 = c.nowTicks();
        Thread.sleep(30);
        long t1 = c.nowTicks();
        long ref = System.nanoTime() - r0;
        long ns = c.elapsedNanos(t0, t1);
        assertTrue(ns >= 30_000_000L, ns + " ns");
        assertTrue(Math.abs(ref - ns) <= 2 * TscClock.referenceResolutionNanos() + 50_000, ref + " vs " + ns);
    }

    @Test
    void ticksMoveForward() {
        TscClock c = TscClock.calibrate(WINDOW);
        long last = c.nowTicks();
        for (int i = 0; i < 10_000; i++) {
            long t = c.nowTicks();
            assertTrue(t - last >= 0, "went back");
            last = t;
        }
    }

    @Test
    void elapsedIsZeroWhenEndPrecedesStart() {
        TscClock c = TscClock.monotonic();
        assertEquals(0L, c.elapsedNanos(1_000, 10));
        assertEquals(0L, c.elapsedNanos(5, 5));
        assertEquals(10L, c.elapsedNanos(-5, 5), "nanoTime may be negative");
        assertEquals(1_234L, c.ticksToNanos(1_234));
    }

    @Test
    void nowNanosCountsFromConstruction() throws Exception {
        TscClock c = TscClock.calibrate(WINDOW);
        long a = c.nowNanos();
        Thread.sleep(5);
        long b = c.nowNanos();
        assertTrue(b >= a + 4_000_000L, a + " then " + b);
    }

    @Test
    void ticksAreOrderedAcrossThreads() throws Exception {
        TscClock c = TscClock.calibrate(WINDOW);
        AtomicLong slot = new AtomicLong(Long.MIN_VALUE);
        Thread writer = new Thread(() -> {
            for (int i = 0; i < 20_000; i++) {
                slot.setRelease(c.nowTicks());
            }
        });
        writer.start();
        int checked = 0;
        while (writer.isAlive() || checked == 0) {
            long seen = slot.getAcquire();
            long mine = c.nowTicks();
            if (seen != Long.MIN_VALUE) {
                assertTrue(mine - seen >= 0, "observer " + mine + " before writer " + seen);
                checked++;
            }
        }
        writer.join();
    }

    @Test
    void referenceResolutionIsPositiveAndSane() {
        long r = TscClock.referenceResolutionNanos();
        assertTrue(r >= 1 && r <= 1_000_000L, r + " ns");
    }

    @Test
    void identityCalibrationIsShared() {
        assertSame(Calibration.identity(), TscClock.monotonic().calibration());
    }
}
