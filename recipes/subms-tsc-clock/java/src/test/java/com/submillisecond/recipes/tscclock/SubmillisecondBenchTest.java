package com.submillisecond.recipes.tscclock;

import static org.junit.jupiter.api.Assertions.assertEquals;

import java.util.List;

import org.junit.jupiter.api.Test;

import com.submillisecond.perf.SubMsBench;
import com.submillisecond.perf.SubMsBenchParams;
import com.submillisecond.perf.SubMsPerfHarness;

/**
 * The p99 gate CI actually runs. SubmillisecondBench is a main(), so surefire
 * never executes it.
 */
final class SubmillisecondBenchTest {

    private static final long ONE_MS_NS = 1_000_000L;

    @Test
    void subMillisecondBench() {
        SubMsBenchParams params = new SubMsBenchParams(100_000, 1_000, 0L);
        SubMsPerfHarness h = SubMsBench.runBench(new TscClockRecipe(), params);
        SubMsBench.assertP99Under(h, List.of(
            new SubMsBench.Assertion("now_ticks", ONE_MS_NS),
            new SubMsBench.Assertion("ticks_to_nanos", ONE_MS_NS),
            new SubMsBench.Assertion("now_nanos", ONE_MS_NS)));
        assertEquals("nano_time", h.meta().get("clock_source"));
    }
}
