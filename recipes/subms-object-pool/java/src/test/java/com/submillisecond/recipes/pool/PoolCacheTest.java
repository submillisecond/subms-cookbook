package com.submillisecond.recipes.pool;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

import org.junit.jupiter.api.Test;

final class PoolCacheTest {

    private static long[] take(ObjectPool<?> pool, int n) {
        long[] out = new long[n];
        for (int k = 0; k < n; k++) {
            out[k] = pool.acquire();
            assertTrue(out[k] >= 0);
        }
        return out;
    }

    @Test
    void refillsHalfAMagazineInOneGo() {
        ObjectPool<Object> pool = new ObjectPool<>(16, Object::new);
        PoolCache cache = new PoolCache(pool, 8);
        long first = cache.acquire();
        assertEquals(3, cache.cached());
        assertEquals(3, ObjectPool.index(first), "LIFO out of the magazine");
        long[] rest = take(pool, 12);
        assertEquals(4, ObjectPool.index(rest[0]), "the shared list moved past the batch");
        assertEquals(ObjectPool.EXHAUSTED, pool.acquire());
        assertEquals(8, cache.magazineSize());
    }

    @Test
    void releaseKeepsTheSlotLocalUntilTheMagazineFills() {
        ObjectPool<Object> pool = new ObjectPool<>(8, Object::new);
        PoolCache cache = new PoolCache(pool, 4);
        long[] held = take(pool, 8);
        assertTrue(pool.isExhausted());
        for (long t : held) {
            cache.release(t);
            assertTrue(cache.cached() <= 4);
        }
        assertEquals(4, cache.cached());
        take(pool, 4);
        assertEquals(ObjectPool.EXHAUSTED, pool.acquire());
    }

    @Test
    void spillSendsTheOlderHalf() {
        ObjectPool<Object> pool = new ObjectPool<>(6, Object::new);
        PoolCache cache = new PoolCache(pool, 4);
        long[] held = take(pool, 6);
        for (int k = 0; k < 4; k++) cache.release(held[k]);
        cache.release(held[4]);
        // Slots 0 and 1 were released first, so they spill; 2, 3 and 4 stay.
        assertEquals(3, cache.cached());
        assertEquals(0, ObjectPool.index(pool.acquire()));
        assertEquals(1, ObjectPool.index(pool.acquire()));
        assertEquals(ObjectPool.EXHAUSTED, pool.acquire());
        assertEquals(4, ObjectPool.index(cache.acquire()));
    }

    @Test
    void roundTripsHitTheMagazineOnly() {
        ObjectPool<long[]> pool = ObjectPool.withStats(4, () -> new long[1]);
        PoolCache cache = new PoolCache(pool, 4);
        for (int i = 0; i < 1_000; i++) {
            long t = cache.acquire();
            pool.get(t)[0]++;
            cache.release(t);
        }
        assertEquals(2, cache.cached());
        PoolStats s = pool.stats();
        assertEquals(2, s.acquired());
        assertEquals(0, s.released());
    }

    @Test
    void exhaustionIsReportedWhenMagazineAndListAreBothEmpty() {
        ObjectPool<Object> pool = new ObjectPool<>(2, Object::new);
        PoolCache cache = new PoolCache(pool, 2);
        long a = cache.acquire();
        long b = cache.acquire();
        assertEquals(ObjectPool.EXHAUSTED, cache.acquire());
        pool.release(a);
        assertEquals(ObjectPool.index(a), ObjectPool.index(cache.acquire()));
        assertTrue(b >= 0);
    }

    @Test
    void closeAndFlushReturnEveryCachedSlot() {
        ObjectPool<Object> pool = new ObjectPool<>(6, Object::new);
        try (PoolCache cache = new PoolCache(pool, 6)) {
            long[] held = new long[6];
            for (int k = 0; k < 6; k++) held[k] = cache.acquire();
            for (long t : held) cache.release(t);
            assertEquals(6, cache.cached());
            assertTrue(pool.isExhausted());
            cache.flush();
            assertEquals(0, cache.cached());
            assertFalse(pool.isExhausted());
            cache.release(cache.acquire());
        }
        assertEquals(6, take(pool, 6).length);
        assertEquals(ObjectPool.EXHAUSTED, pool.acquire());
    }

    @Test
    void doubleReleaseThroughTheCacheThrows() {
        ObjectPool<Object> pool = new ObjectPool<>(4, Object::new);
        PoolCache cache = new PoolCache(pool, 4);
        long t = cache.acquire();
        cache.release(t);
        assertThrows(IllegalStateException.class, () -> cache.release(t));
        assertThrows(IllegalStateException.class, () -> pool.release(t));
        assertThrows(IllegalArgumentException.class, () -> new PoolCache(pool, 1));
    }

    /**
     * Six threads behind their own caches, on a pool barely bigger than six magazines, with every
     * seventh slot released straight to the shared list instead.
     */
    @Test
    void stressCachesAndTheSharedListAgree() throws Exception {
        int threads = 6;
        ObjectPool<AtomicInteger> pool = new ObjectPool<>(threads * 8 + 4, AtomicInteger::new);
        AtomicReference<Throwable> failure = new AtomicReference<>();
        List<Thread> ts = new ArrayList<>();
        for (int w = 0; w < threads; w++) {
            Thread th = new Thread(() -> {
                try (PoolCache cache = new PoolCache(pool, 8)) {
                    for (int i = 0; i < 100_000; i++) {
                        long t;
                        while ((t = cache.acquire()) == ObjectPool.EXHAUSTED) Thread.onSpinWait();
                        AtomicInteger busy = pool.get(t);
                        if (busy.getAndSet(1) != 0) throw new AssertionError("slot " + ObjectPool.index(t) + " shared");
                        busy.set(0);
                        if (i % 7 == 0) pool.release(t);
                        else cache.release(t);
                    }
                } catch (Throwable e) {
                    failure.compareAndSet(null, e);
                }
            });
            ts.add(th);
            th.start();
        }
        for (Thread th : ts) th.join();
        assertNull(failure.get());
        long[] all = take(pool, threads * 8 + 4);
        int[] idx = Arrays.stream(all).mapToInt(ObjectPool::index).sorted().toArray();
        int[] expect = new int[threads * 8 + 4];
        Arrays.setAll(expect, k -> k);
        assertArrayEquals(expect, idx);
        assertEquals(ObjectPool.EXHAUSTED, pool.acquire());
    }
}
