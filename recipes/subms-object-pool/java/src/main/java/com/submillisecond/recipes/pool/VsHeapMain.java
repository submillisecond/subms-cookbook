package com.submillisecond.recipes.pool;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.CyclicBarrier;

import com.submillisecond.perf.SubMsTimer;

/**
 * The pool against {@code new} on the same box, same workload; the Java mirror of
 * {@code rust/examples/vs_heap.rs}.
 *
 * <p>Each thread keeps a window of 64 messages in flight. One timed op takes a new message and
 * gives back the oldest: {@code new long[n]} and dropping the reference for the heap, acquire and
 * release for the pool, and the same through a 32-slot {@link PoolCache} per thread. Run at 64 bytes and 4 KiB of payload, on one thread and on four. On the
 * heap side the allocation is a TLAB bump and the cost arrives later as collector work, so the
 * tail is where the two differ; run it with the collector you deploy.
 */
public final class VsHeapMain {
    private static final int OPS = 200_000;
    private static final int WARM = 20_000;
    private static final int WINDOW = 64;
    private static final int MAGAZINE = 32;

    private static volatile long sink;

    private VsHeapMain() {}

    public static void main(String[] args) throws Exception {
        for (int threads : new int[] {1, 4}) {
            report("heap   64 B  x" + threads, heap(8, threads));
            report("pool   64 B  x" + threads, pool(8, threads));
            report("cache  64 B  x" + threads, cached(8, threads));
            report("heap   4 KiB x" + threads, heap(512, threads));
            report("pool   4 KiB x" + threads, pool(512, threads));
            report("cache  4 KiB x" + threads, cached(512, threads));
        }
    }

    private static long pct(long[] sorted, double p) {
        return sorted[Math.min((int) (sorted.length * p), sorted.length - 1)];
    }

    private static void report(String label, long[] all) {
        Arrays.sort(all);
        System.out.printf("%-28s n=%7d p50=%6dns p99=%6dns p99.9=%7dns max=%9dns%n",
            label, all.length, pct(all, 0.50), pct(all, 0.99), pct(all, 0.999), all[all.length - 1]);
    }

    private interface Worker {
        long[] run();
    }

    private static long[] parallel(int threads, Worker w) throws Exception {
        CyclicBarrier start = new CyclicBarrier(threads);
        List<long[]> out = new ArrayList<>();
        List<Thread> ts = new ArrayList<>();
        for (int k = 0; k < threads; k++) {
            out.add(null);
            final int slot = k;
            Thread t = new Thread(() -> {
                try {
                    start.await();
                } catch (Exception e) {
                    throw new IllegalStateException(e);
                }
                out.set(slot, w.run());
            });
            ts.add(t);
            t.start();
        }
        for (Thread t : ts) t.join();
        return out.stream().flatMapToLong(Arrays::stream).toArray();
    }

    private static long[] heap(int words, int threads) throws Exception {
        return parallel(threads, () -> {
            long[][] window = new long[WINDOW][];
            long[] samples = new long[OPS];
            for (int i = 0; i < WARM + OPS; i++) {
                long t0 = SubMsTimer.nanosNow();
                long[] m = new long[words];
                m[0] = i;
                window[i % WINDOW] = m;
                long ns = SubMsTimer.nanosNow() - t0;
                if (i >= WARM) samples[i - WARM] = ns;
            }
            sink = window[0][0];
            return samples;
        });
    }

    private static long[] pool(int words, int threads) throws Exception {
        ObjectPool<long[]> pool = new ObjectPool<>(threads * (WINDOW + 1), () -> new long[words]);
        return parallel(threads, () -> {
            long[] window = new long[WINDOW];
            Arrays.fill(window, -1L);
            long[] samples = new long[OPS];
            for (int i = 0; i < WARM + OPS; i++) {
                long t0 = SubMsTimer.nanosNow();
                long t = pool.acquire();
                pool.get(t)[0] = i;
                long old = window[i % WINDOW];
                if (old >= 0) pool.release(old);
                window[i % WINDOW] = t;
                long ns = SubMsTimer.nanosNow() - t0;
                if (i >= WARM) samples[i - WARM] = ns;
            }
            for (long t : window) pool.release(t);
            return samples;
        });
    }
    private static long[] cached(int words, int threads) throws Exception {
        ObjectPool<long[]> pool = new ObjectPool<>(threads * (WINDOW + 1 + MAGAZINE), () -> new long[words]);
        return parallel(threads, () -> {
            PoolCache cache = new PoolCache(pool, MAGAZINE);
            long[] window = new long[WINDOW];
            Arrays.fill(window, -1L);
            long[] samples = new long[OPS];
            for (int i = 0; i < WARM + OPS; i++) {
                long t0 = SubMsTimer.nanosNow();
                long t = cache.acquire();
                pool.get(t)[0] = i;
                long old = window[i % WINDOW];
                if (old >= 0) cache.release(old);
                window[i % WINDOW] = t;
                long ns = SubMsTimer.nanosNow() - t0;
                if (i >= WARM) samples[i - WARM] = ns;
            }
            for (long t : window) cache.release(t);
            cache.close();
            return samples;
        });
    }
}
