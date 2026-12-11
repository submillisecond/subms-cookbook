package com.submillisecond.recipes.pool;

import java.util.concurrent.CyclicBarrier;

import com.submillisecond.perf.SubMsBenchParams;
import com.submillisecond.perf.SubMsPerfHarness;
import com.submillisecond.perf.SubMsRecipe;
import com.submillisecond.perf.SubMsStageKind;
import com.submillisecond.perf.SubMsTimer;

/**
 * Stages: {@code acquire}, {@code release}. Four threads share one 1,024-slot pool of 64-byte
 * messages; each takes a message, writes it, and gives it back, so every call is a
 * compare-and-swap on the one shared head.
 */
public final class ObjectPoolRecipe implements SubMsRecipe {
    public static final int THREADS = 4;
    public static final int CAPACITY = 1_024;

    private static volatile long sink;

    @Override
    public String name() {
        return "object-pool";
    }

    @Override
    public void run(SubMsPerfHarness h, SubMsBenchParams params) {
        int perThread = params.entries() / THREADS;
        int warmup = params.warmup();
        ObjectPool<long[]> pool = new ObjectPool<>(CAPACITY, () -> new long[8]);

        for (int i = 0; i < warmup; i++) {
            long t = pool.acquire();
            pool.get(t)[0] = i;
            sink = pool.get(t)[0];
            pool.release(t);
        }

        long[][] acq = new long[THREADS][perThread];
        long[][] rel = new long[THREADS][perThread];
        CyclicBarrier start = new CyclicBarrier(THREADS);
        Thread[] workers = new Thread[THREADS];
        for (int w = 0; w < THREADS; w++) {
            final int tid = w;
            workers[w] = new Thread(() -> {
                try {
                    start.await();
                } catch (Exception e) {
                    throw new IllegalStateException(e);
                }
                long[] a = acq[tid];
                long[] r = rel[tid];
                for (int i = 0; i < perThread; i++) {
                    long t0 = SubMsTimer.nanosNow();
                    long ticket = pool.acquire();
                    a[i] = SubMsTimer.nanosNow() - t0;
                    long[] m = pool.get(ticket);
                    m[0] = ((long) tid << 32) | i;
                    m[7] = i;
                    sink = m[0];
                    t0 = SubMsTimer.nanosNow();
                    pool.release(ticket);
                    r[i] = SubMsTimer.nanosNow() - t0;
                }
            }, "pool-worker-" + w);
            workers[w].start();
        }
        for (Thread t : workers) {
            try {
                t.join();
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                throw new IllegalStateException(e);
            }
        }

        int total = perThread * THREADS;
        SubMsPerfHarness.Stage sa = h.stage("acquire", total).withKind(SubMsStageKind.HOT_PATH);
        for (long[] a : acq) {
            for (long ns : a) sa.record(ns);
        }
        SubMsPerfHarness.Stage sr = h.stage("release", total).withKind(SubMsStageKind.HOT_PATH);
        for (long[] r : rel) {
            for (long ns : r) sr.record(ns);
        }
        h.meta("threads", Integer.toString(THREADS));
        h.meta("capacity", Integer.toString(CAPACITY));
        h.meta("message_bytes", "64");
    }
}
