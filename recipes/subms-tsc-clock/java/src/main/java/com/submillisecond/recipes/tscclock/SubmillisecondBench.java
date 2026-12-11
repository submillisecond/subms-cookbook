package com.submillisecond.recipes.tscclock;

import java.util.List;

import com.submillisecond.perf.SubMsBench;
import com.submillisecond.perf.SubMsBenchParams;
import com.submillisecond.perf.SubMsPerfHarness;

public final class SubmillisecondBench {
    private static final long ONE_MS_NS = 1_000_000L;
    public static void main(String[] args) {
        SubMsBenchParams params = new SubMsBenchParams(100_000, 1_000, 0L);
        SubMsPerfHarness h = SubMsBench.runBench(new TscClockRecipe(), params);
        SubMsBench.assertP99Under(h, List.of(
            new SubMsBench.Assertion("now_ticks", ONE_MS_NS),
            new SubMsBench.Assertion("ticks_to_nanos", ONE_MS_NS),
            new SubMsBench.Assertion("now_nanos", ONE_MS_NS)));
        System.out.println("OK (now_ticks + ticks_to_nanos + now_nanos p99 under 1 ms)");
    }
}
