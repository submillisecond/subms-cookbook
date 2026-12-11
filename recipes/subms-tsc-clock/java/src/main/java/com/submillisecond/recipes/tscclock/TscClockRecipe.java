package com.submillisecond.recipes.tscclock;

import java.time.Duration;

import com.submillisecond.perf.SubMsBenchParams;
import com.submillisecond.perf.SubMsPerfHarness;
import com.submillisecond.perf.SubMsRecipe;
import com.submillisecond.perf.SubMsStageKind;
import com.submillisecond.perf.SubMsTimer;

/**
 * Stages: {@code now_ticks}, {@code ticks_to_nanos}, {@code now_nanos}, the
 * same names and meta keys as the Rust recipe. The source here is
 * {@code nanoTime}, so the numbers price {@code nanoTime} and the conversion
 * maths; {@code clock_source} in the meta says so.
 */
public final class TscClockRecipe implements SubMsRecipe {

    private static final int AMORTIZE_READS = 1_000_000;

    // Read results land here so the JIT cannot drop the calls being timed.
    static volatile long blackhole;

    @Override
    public String name() {
        return "tsc-clock";
    }

    @Override
    public void run(SubMsPerfHarness h, SubMsBenchParams params) {
        int entries = params.entries();
        TscClock clock = TscClock.calibrate(Duration.ofMillis(20));
        long sink = 0;
        for (int i = 0; i < params.warmup(); i++) {
            sink += clock.nowTicks();
        }

        SubMsPerfHarness.Stage s = h.stage("now_ticks", entries).withKind(SubMsStageKind.HOT_PATH);
        for (int i = 0; i < entries; i++) {
            long t0 = SubMsTimer.nanosNow();
            long t = clock.nowTicks();
            s.record(SubMsTimer.nanosNow() - t0);
            sink += t;
        }

        s = h.stage("ticks_to_nanos", entries).withKind(SubMsStageKind.HOT_PATH);
        for (int i = 0; i < entries; i++) {
            long ticks = i * 4_099L + 17;
            long t0 = SubMsTimer.nanosNow();
            long ns = clock.ticksToNanos(ticks);
            s.record(SubMsTimer.nanosNow() - t0);
            sink += ns;
        }

        s = h.stage("now_nanos", entries).withKind(SubMsStageKind.HOT_PATH);
        for (int i = 0; i < entries; i++) {
            long t0 = SubMsTimer.nanosNow();
            long ns = clock.nowNanos();
            s.record(SubMsTimer.nanosNow() - t0);
            sink += ns;
        }

        long start = System.nanoTime();
        for (int i = 0; i < AMORTIZE_READS; i++) {
            sink += clock.nowTicks();
        }
        double amortized = (System.nanoTime() - start) / (double) AMORTIZE_READS;

        Calibration cal = clock.calibration();
        h.meta("clock_source", clock.source().asStr());
        h.meta("read_mode", clock.mode().asStr());
        h.meta("calibration_hz", Long.toString(cal.hz()));
        h.meta("calibration_error_ppm", Long.toString(cal.errorPpm()));
        h.meta("reference_resolution_ns", Long.toString(TscClock.referenceResolutionNanos()));
        h.meta("amortized_now_ticks_ns", String.format(java.util.Locale.ROOT, "%.2f", amortized));
        blackhole = sink;
    }
}
