package com.submillisecond.recipes.pool;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.List;

import org.junit.jupiter.api.Test;

final class PoolStatsTest {

    @Test
    void countsAcquiresReleasesAndTheHighWaterMark() {
        ObjectPool<Object> pool = ObjectPool.withStats(4, Object::new);
        long a = pool.acquire();
        long b = pool.acquire();
        long c = pool.acquire();
        pool.release(b);
        pool.release(c);
        PoolStats s = pool.stats();
        assertEquals(new PoolStats(3, 2, 0, 0, 1, 3), s);
        assertEquals(0.0, s.contentionRate());
        pool.release(a);
        assertEquals(0, pool.stats().outstanding());
    }

    @Test
    void countsEveryEmptyAcquire() {
        ObjectPool<Object> pool = ObjectPool.withStats(1, Object::new);
        long held = pool.acquire();
        for (int i = 0; i < 5; i++) assertEquals(ObjectPool.EXHAUSTED, pool.acquire());
        assertEquals(ObjectPool.EXHAUSTED, pool.tryAcquireOnce());
        assertEquals(6, pool.stats().exhausted());
        pool.release(held);
    }

    @Test
    void contentionRateIsFailedSwapsPerSlotMoved() {
        assertEquals(0.0, new PoolStats(0, 0, 0, 0, 0, 0).contentionRate());
        assertEquals(0.5, new PoolStats(6, 4, 0, 5, 0, 0).contentionRate());
    }

    @Test
    void countersBalanceAfterAContendedRun() throws Exception {
        ObjectPool<long[]> pool = ObjectPool.withStats(2, () -> new long[1]);
        List<Thread> ts = new ArrayList<>();
        for (int w = 0; w < 4; w++) {
            Thread th = new Thread(() -> {
                for (int i = 0; i < 50_000; i++) {
                    long t = pool.acquire();
                    if (t != ObjectPool.EXHAUSTED) {
                        pool.get(t)[0]++;
                        pool.release(t);
                    }
                }
            });
            ts.add(th);
            th.start();
        }
        for (Thread th : ts) th.join();
        PoolStats s = pool.stats();
        assertEquals(s.acquired(), s.released());
        assertEquals(0, s.outstanding());
        assertTrue(s.highWater() <= 2 + 4, "bounded by slots plus in-flight updates");
        assertEquals(4L * 50_000, s.acquired() + s.exhausted());
    }

    @Test
    void cacheTrafficReachesTheCountersInBatches() {
        ObjectPool<Object> pool = ObjectPool.withStats(16, Object::new);
        PoolCache cache = new PoolCache(pool, 8);
        for (int i = 0; i < 100; i++) cache.release(cache.acquire());
        PoolStats s = pool.stats();
        assertEquals(4, s.acquired());
        assertEquals(0, s.released());
        assertEquals(4, s.outstanding());
        cache.close();
        assertEquals(0, pool.stats().outstanding());
    }
}
