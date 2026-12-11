package com.submillisecond.recipes.tscclock;

import java.io.PrintStream;
import java.time.Duration;

/**
 * Sample app: an order's path through a gateway, stamped in ticks. The
 * offline section prints the same lines as the Rust sample app; the live
 * section shows what a Java clock reports about itself.
 */
public final class SampleApp {

    static final String[] HOP_NAMES = {"wire_in", "decoded", "risk_checked", "order_out"};
    static final long[] HOP_TICKS = {9_000_000_000L, 9_000_001_350L, 9_000_002_910L, 9_000_004_200L};

    static volatile long blackhole;

    private SampleApp() {}

    public static void main(String[] args) throws CalibrationException {
        offlineCapture(System.out);
        liveHops(System.out);
    }

    /**
     * A capture a native feed handler stamped in raw ticks, with its
     * frequency recorded beside it. This is the part of the recipe Java does
     * in full: converting the ticks needs only the calibration.
     */
    static void offlineCapture(PrintStream out) throws CalibrationException {
        out.println("== offline: a capture stamped in ticks ==");
        Calibration cal = Calibration.fromFrequency(3_000_000_000L, 2L);
        out.println("calibration " + cal.toJson());
        for (int i = 0; i + 1 < HOP_TICKS.length; i++) {
            long ticks = HOP_TICKS[i + 1] - HOP_TICKS[i];
            out.printf("%12s -> %-12s %6d ticks %6d ns%n",
                HOP_NAMES[i], HOP_NAMES[i + 1], ticks, cal.ticksToNanos(ticks));
        }
        long total = HOP_TICKS[3] - HOP_TICKS[0];
        long ns = cal.ticksToNanos(total);
        out.printf("wire to wire %d ticks %d ns, +/- %d ns%n", total, ns, cal.errorBoundNanos(ns));
    }

    static void liveHops(PrintStream out) {
        out.println("== live: this machine ==");
        TscClock clock = TscClock.calibrate(Duration.ofMillis(50));
        TscFeatures f = clock.features();
        out.printf("source %s mode %s invariant %b hypervisor %b cpuid_hz %d%n",
            clock.source().asStr(), clock.mode().asStr(), f.invariant(), f.hypervisor(), f.cpuidHz());
        out.println("calibration " + clock.calibration().toJson());
        out.println("nano_time step " + TscClock.referenceResolutionNanos() + " ns");

        long[] stamps = new long[4];
        long[] book = new long[64];
        stamps[0] = clock.nowTicks();
        for (int i = 0; i < book.length; i++) {
            book[i] = 10_000L + i;
        }
        stamps[1] = clock.nowTicks();
        long notional = 0;
        for (long level : book) {
            notional += level;
        }
        stamps[2] = clock.nowTicks();
        long folded = Long.rotateLeft(notional, 7);
        stamps[3] = clock.nowTicks();
        String[] names = {"decode", "risk", "encode"};
        for (int i = 0; i < names.length; i++) {
            out.printf("%8s %8d ns%n", names[i], clock.elapsedNanos(stamps[i], stamps[i + 1]));
        }
        blackhole = folded;
    }
}
