package com.submillisecond.recipes.tscclock;

import java.io.IOException;

import com.submillisecond.perf.SubMsBench;
import com.submillisecond.perf.SubMsBenchParams;
import com.submillisecond.perf.SubMsPerfHarness;

public final class PerfMain {
    public static void main(String[] args) throws IOException {
        SubMsBenchParams params = SubMsBenchParams.fromStdin();
        SubMsPerfHarness h = SubMsBench.runBench(new TscClockRecipe(), params);
        h.meta("subms.recipe.slug", "subms-tsc-clock");
        h.meta("subms.recipe.category", "timing");
        h.writeJson(System.out);
    }
}
