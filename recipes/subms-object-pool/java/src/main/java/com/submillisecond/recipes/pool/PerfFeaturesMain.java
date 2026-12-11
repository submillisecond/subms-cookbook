package com.submillisecond.recipes.pool;

import com.submillisecond.perf.SubMsBench;
import com.submillisecond.perf.SubMsFeatureManifest;
import com.submillisecond.perf.SubMsP99Source;
import com.submillisecond.perf.SubMsPerfHarness;
import com.submillisecond.perf.SubMsTimer;

import java.io.IOException;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.Arrays;
import java.util.LinkedHashMap;
import java.util.Map;
import java.util.function.IntToLongFunction;

/**
 * Feature classification bench, the Java mirror of {@code rust/examples/perf_features.rs}. Each
 * feature's acquire + release round trip is swept across three pool capacities (4,096 / 32,768 /
 * 262,144 slots, half held); {@link SubMsFeatureManifest#classify} decides the category from the
 * shape of that sweep and a single-op p99 per stage is merge-written into
 * {@code ../.subms/features/java.json}.
 *
 * <p>Single-threaded on purpose: contention is a property of the thread count and the box, and the
 * multi-threaded number is the recipe's own {@code acquire} / {@code release} capture.
 *
 * <pre>
 *   mvn -q dependency:build-classpath -Dmdep.outputFile=target/cp.txt
 *   java -Xms1g -Xmx1g -cp "target/classes;$(cat target/cp.txt)" \
 *       com.submillisecond.recipes.pool.PerfFeaturesMain
 * </pre>
 */
public final class PerfFeaturesMain {
    private static final int[] SIZES = {4_096, 32_768, 262_144};
    private static final int CANON = SIZES[SIZES.length - 1];
    private static final int ITEMS_PER_SAMPLE = 1_024;
    private static final int SAMPLES = 256;
    private static final int ROUNDS = 5;
    private static final int OPS = 50_000;
    private static final int MAGAZINE = 32;
    private static final long WARM_NANOS = 300_000_000L;
    private static final int WARM_MAX_SAMPLES = 5_000;

    private static volatile long sink;

    public static void main(String[] args) throws IOException {
        Path path = Paths.get("..", ".subms", "features", "java.json").toAbsolutePath().normalize();
        SubMsFeatureManifest manifest = SubMsFeatureManifest.load("java", path);
        manifest.setP99Source(SubMsP99Source.fromEnv(), SubMsP99Source.instanceFromEnv());

        long[][] baseSweep = sweep("base/acquire+release", n -> {
            ObjectPool<long[]> pool = new ObjectPool<>(n, () -> new long[8]);
            holdHalf(pool);
            return batched(i -> {
                long t = pool.acquire();
                pool.get(t)[0] = i;
                pool.release(t);
                return t;
            });
        });
        long baseP50 = baseSweep[SIZES.length - 1][1];
        System.err.println("base acquire+release p50 per " + ITEMS_PER_SAMPLE + "-op sample: " + baseP50 + "ns");

        cache(manifest, baseP50);
        stats(manifest, baseP50);

        manifest.save(path);
        System.out.print(manifest.toJson());
    }

    private static void holdHalf(ObjectPool<?> pool) {
        for (int k = 0; k < pool.capacity() / 2; k++) {
            pool.acquire();
        }
    }

    private static void cache(SubMsFeatureManifest manifest, long baseP50) {
        long[][] sw = sweep("cache/acquire+release", n -> {
            ObjectPool<long[]> pool = new ObjectPool<>(n, () -> new long[8]);
            holdHalf(pool);
            PoolCache cache = new PoolCache(pool, MAGAZINE);
            return batched(i -> {
                long t = cache.acquire();
                pool.get(t)[0] = i;
                cache.release(t);
                return t;
            });
        });
        SubMsFeatureManifest.Decision dec = SubMsFeatureManifest.classify(sw, baseP50, null);

        ObjectPool<long[]> pool = new ObjectPool<>(CANON, () -> new long[8]);
        holdHalf(pool);
        PoolCache cache = new PoolCache(pool, MAGAZINE);
        long[] held = new long[1];
        long acquire = single(i -> {
            long t0 = SubMsTimer.nanosNow();
            held[0] = cache.acquire();
            long ns = SubMsTimer.nanosNow() - t0;
            cache.release(held[0]);
            return ns;
        });
        long release = single(i -> {
            long t = cache.acquire();
            long t0 = SubMsTimer.nanosNow();
            cache.release(t);
            return SubMsTimer.nanosNow() - t0;
        });
        Map<String, Long> p99 = new LinkedHashMap<>();
        p99.put("acquire", acquire);
        p99.put("release", release);
        manifest.setFeature("cache", dec.category(), p99, dec.reason());
    }

    private static void stats(SubMsFeatureManifest manifest, long baseP50) {
        long[][] sw = sweep("stats/acquire+release", n -> {
            ObjectPool<long[]> pool = ObjectPool.withStats(n, () -> new long[8]);
            holdHalf(pool);
            return batched(i -> {
                long t = pool.acquire();
                pool.get(t)[0] = i;
                pool.release(t);
                return t;
            });
        });
        SubMsFeatureManifest.Decision dec = SubMsFeatureManifest.classify(sw, baseP50, null);

        ObjectPool<long[]> pool = ObjectPool.withStats(CANON, () -> new long[8]);
        holdHalf(pool);
        long acquire = single(i -> {
            long t0 = SubMsTimer.nanosNow();
            long t = pool.acquire();
            long ns = SubMsTimer.nanosNow() - t0;
            pool.release(t);
            return ns;
        });
        long release = single(i -> {
            long t = pool.acquire();
            long t0 = SubMsTimer.nanosNow();
            pool.release(t);
            return SubMsTimer.nanosNow() - t0;
        });
        long snapshot = single(i -> {
            long t0 = SubMsTimer.nanosNow();
            PoolStats s = pool.stats();
            long ns = SubMsTimer.nanosNow() - t0;
            sink = s.acquired();
            return ns;
        });
        Map<String, Long> p99 = new LinkedHashMap<>();
        p99.put("acquire", acquire);
        p99.put("release", release);
        p99.put("snapshot", snapshot);
        manifest.setFeature("stats", dec.category(), p99, dec.reason());
    }

    private static long[][] sweep(String label, IntToLongFunction at) {
        long[][] runs = new long[SIZES.length][ROUNDS];
        for (int r = 0; r < ROUNDS; r++) {
            for (int k = 0; k < SIZES.length; k++) {
                runs[k][r] = at.applyAsLong(SIZES[k]);
            }
        }
        long[][] rows = new long[SIZES.length][2];
        StringBuilder sb = new StringBuilder("sweep ").append(label).append(":");
        for (int k = 0; k < SIZES.length; k++) {
            long m = Arrays.stream(runs[k]).min().orElse(0);
            rows[k][0] = SIZES[k];
            rows[k][1] = m;
            sb.append(" (").append(SIZES[k]).append(", ").append(m).append(')');
        }
        sb.append(" raw ").append(Arrays.deepToString(runs));
        System.err.println(sb);
        return rows;
    }

    private static long batched(IntToLongFunction op) {
        int i = 0;
        long deadline = System.nanoTime() + WARM_NANOS;
        for (int s = 0; s < WARM_MAX_SAMPLES && System.nanoTime() < deadline; s++) {
            long acc = 0;
            for (int r = 0; r < ITEMS_PER_SAMPLE; r++) {
                acc += op.applyAsLong(i++);
            }
            sink = acc;
        }
        SubMsPerfHarness h = new SubMsPerfHarness("object-pool-feature", "java");
        SubMsPerfHarness.Stage st = h.stage("op", SAMPLES);
        for (int s = 0; s < SAMPLES; s++) {
            final int start = i;
            st.time(() -> {
                long acc = 0;
                for (int r = 0; r < ITEMS_PER_SAMPLE; r++) {
                    acc += op.applyAsLong(start + r);
                }
                sink = acc;
            });
            i += ITEMS_PER_SAMPLE;
        }
        return stat(h, true);
    }

    /** {@code op} times its own region and returns the nanoseconds, so setup stays outside. */
    private static long single(IntToLongFunction op) {
        for (int i = 0; i < OPS; i++) {
            sink = op.applyAsLong(i);
        }
        SubMsPerfHarness h = new SubMsPerfHarness("object-pool-feature", "java");
        SubMsPerfHarness.Stage st = h.stage("op", OPS);
        for (int i = 0; i < OPS; i++) {
            st.record(op.applyAsLong(i));
        }
        return stat(h, false);
    }

    private static long stat(SubMsPerfHarness h, boolean median) {
        return SubMsBench.summarize(h).stages().stream()
                .filter(s -> s.name().equals("op"))
                .findFirst()
                .map(s -> median ? s.p50Ns() : s.p99Ns())
                .orElse(0L);
    }
}
