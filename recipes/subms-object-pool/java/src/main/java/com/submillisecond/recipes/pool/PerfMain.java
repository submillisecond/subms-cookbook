package com.submillisecond.recipes.pool;

import java.io.IOException;

import com.submillisecond.perf.SubMsBench;
import com.submillisecond.perf.SubMsBenchParams;
import com.submillisecond.perf.SubMsPerfHarness;

public final class PerfMain {
    public static void main(String[] args) throws IOException {
        SubMsBenchParams params = SubMsBenchParams.fromStdin();
        SubMsPerfHarness h = SubMsBench.runBench(new ObjectPoolRecipe(), params);
        h.meta("subms.recipe.slug", "subms-object-pool");
        h.meta("subms.recipe.category", "memory");
        h.writeJson(System.out);
    }
}
