package com.submillisecond.recipes.pool;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.CyclicBarrier;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

import org.junit.jupiter.api.Test;

final class ObjectPoolTest {

    private static long[] drain(ObjectPool<?> pool) {
        List<Long> out = new ArrayList<>();
        long t;
        while ((t = pool.acquire()) != ObjectPool.EXHAUSTED) {
            out.add(t);
            // A corrupted free list can cycle; fail here instead of filling the heap.
            assertTrue(out.size() <= pool.capacity(), "free list handed out more slots than exist");
        }
        return out.stream().mapToLong(Long::longValue).toArray();
    }

    private static int[] indices(long[] tickets) {
        return Arrays.stream(tickets).mapToInt(ObjectPool::index).toArray();
    }

    @Test
    void handsOutSlotsInOrderAndReusesLastReleasedFirst() {
        ObjectPool<long[]> pool = new ObjectPool<>(4, () -> new long[1]);
        long[] all = drain(pool);
        assertArrayEquals(new int[] {0, 1, 2, 3}, indices(all));
        for (long t : all) pool.release(t);
        assertArrayEquals(new int[] {3, 2, 1, 0}, indices(drain(pool)));
    }

    @Test
    void exhaustionReturnsTheSentinelAndAReleaseRecoversIt() {
        ObjectPool<Object> pool = new ObjectPool<>(2, Object::new);
        long a = pool.acquire();
        long b = pool.acquire();
        assertTrue(pool.isExhausted());
        assertEquals(ObjectPool.EXHAUSTED, pool.acquire());
        assertEquals(ObjectPool.EXHAUSTED, pool.tryAcquireOnce());
        pool.release(a);
        assertFalse(pool.isExhausted());
        assertEquals(0, ObjectPool.index(pool.acquire()));
        pool.release(b);
    }

    @Test
    void singleSlotPoolCyclesAndKeepsItsObject() {
        ObjectPool<int[]> pool = new ObjectPool<>(1, () -> new int[] {7});
        for (int round = 0; round < 1_000; round++) {
            long t = pool.acquire();
            int[] v = pool.get(t);
            assertEquals(7 + round, v[0]);
            v[0]++;
            assertEquals(ObjectPool.EXHAUSTED, pool.acquire());
            pool.release(t);
        }
    }

    @Test
    void capacityOutOfRangeIsRefused() {
        assertThrows(IllegalArgumentException.class, () -> new ObjectPool<>(0, Object::new));
        assertThrows(IllegalArgumentException.class, () -> new ObjectPool<>(ObjectPool.MAX_CAPACITY + 1, Object::new));
    }

    @Test
    void tagTakesEveryBitTheIndexDoesNot() {
        assertEquals(63, new ObjectPool<>(1, Object::new).tagBits());
        assertEquals(54, new ObjectPool<>(1_023, Object::new).tagBits());
        assertEquals(53, new ObjectPool<>(1_024, Object::new).tagBits());
        assertEquals(43, new ObjectPool<>(1 << 20, () -> null).tagBits());
    }

    @Test
    void objectsComeBackAsTheLastHolderLeftThem() {
        ObjectPool<StringBuilder> pool = new ObjectPool<>(1, StringBuilder::new);
        long t = pool.acquire();
        StringBuilder sb = pool.get(t);
        sb.append("abc");
        pool.release(t);
        long u = pool.acquire();
        assertSame(sb, pool.get(u));
        assertEquals("abc", pool.get(u).toString());
    }

    @Test
    void ticketsCarryAGenerationThatMovesOnEveryRelease() {
        ObjectPool<Object> pool = new ObjectPool<>(1, Object::new);
        for (int gen = 0; gen < 5; gen++) {
            long t = pool.acquire();
            assertEquals(0, ObjectPool.index(t));
            assertEquals(gen, ObjectPool.generation(t));
            pool.release(t);
        }
    }

    @Test
    void doubleReleaseAndStaleReadsThrowAndLeaveTheListIntact() {
        ObjectPool<Object> pool = new ObjectPool<>(2, Object::new);
        long t = pool.acquire();
        pool.release(t);
        assertThrows(IllegalStateException.class, () -> pool.release(t));
        assertThrows(IllegalStateException.class, () -> pool.get(t));
        long u = pool.acquire();
        assertEquals(ObjectPool.index(t), ObjectPool.index(u));
        assertThrows(IllegalStateException.class, () -> pool.release(t), "old ticket, same slot, new holder");
        assertEquals(2, drain(pool).length + 1);
        assertThrows(IllegalArgumentException.class, () -> pool.release(ObjectPool.EXHAUSTED));
        assertThrows(IllegalArgumentException.class, () -> pool.get(7L));
    }

    @Test
    void tryAcquireOnceAcquiresOnAQuietPool() {
        ObjectPool<Object> pool = new ObjectPool<>(3, Object::new);
        long t = pool.tryAcquireOnce();
        assertEquals(0, ObjectPool.index(t));
        assertTrue(t >= 0);
    }

    /**
     * The ABA interleaving from Treiber's stack, driven by hand. A reads the head (slot 0, next 1)
     * and stalls. B takes 0, takes 1 and gives 0 back. The head names slot 0 again, so an untagged
     * CAS would succeed and install slot 1, which B still holds. The tag makes A's swap fail.
     */
    @Test
    void abaInterleavingIsRejectedByTheTag() {
        ObjectPool<Object> pool = new ObjectPool<>(3, Object::new);
        long stale = pool.headWord();
        int staleNext = pool.nextOf(0);
        assertEquals(0, stale & pool.indexMask());
        assertEquals(1, staleNext);

        long b0 = pool.acquire();
        long b1 = pool.acquire();
        pool.release(b0);
        long now = pool.headWord();
        assertEquals(stale & pool.indexMask(), now & pool.indexMask(), "the same slot is on top again");
        assertNotEquals(stale, now, "and the tag moved");

        assertFalse(pool.popFromStale(stale, staleNext));
        assertArrayEquals(new int[] {0, 2}, indices(drain(pool)));
        assertEquals(1, ObjectPool.index(b1));
    }

    /**
     * Validates against the reference free list: an {@link ArrayDeque} used as a stack, which is
     * what the lock-free list must equal when one thread drives it.
     */
    @Test
    void matchesAnArrayDequeReferenceStepForStep() {
        int cap = 16;
        ObjectPool<Object> pool = new ObjectPool<>(cap, Object::new);
        ArrayDeque<Integer> reference = new ArrayDeque<>();
        for (int i = cap - 1; i >= 0; i--) reference.push(i);
        List<Long> held = new ArrayList<>();
        long x = 0x9E37_79B9_7F4A_7C15L;
        for (int step = 0; step < 20_000; step++) {
            x = x * 6_364_136_223_846_793_005L + 1_442_695_040_888_963_407L;
            if (((x >>> 33) & 1) == 0) {
                long t = pool.acquire();
                Integer expect = reference.poll();
                if (expect == null) {
                    assertEquals(ObjectPool.EXHAUSTED, t);
                } else {
                    assertEquals(expect.intValue(), ObjectPool.index(t));
                    held.add(t);
                }
            } else if (!held.isEmpty()) {
                int k = (int) Long.remainderUnsigned(x >>> 40, held.size());
                long t = held.remove(k);
                reference.push(ObjectPool.index(t));
                pool.release(t);
            }
        }
    }

    static final class Guarded {
        final AtomicInteger busy = new AtomicInteger();
        long owner = -1;
    }

    /**
     * Eight threads on a four-slot pool: the head is fought over on almost every call and slots
     * recycle constantly, which is what ABA needs. A slot handed to two threads at once trips the
     * busy flag or the owner stamp.
     */
    @Test
    void stressNeverHandsOneSlotToTwoThreads() throws Exception {
        int threads = 8;
        int rounds = 100_000;
        ObjectPool<Guarded> pool = new ObjectPool<>(4, Guarded::new);
        CyclicBarrier start = new CyclicBarrier(threads);
        AtomicReference<Throwable> failure = new AtomicReference<>();
        List<Thread> ts = new ArrayList<>();
        for (int w = 0; w < threads; w++) {
            final long me = w;
            Thread th = new Thread(() -> {
                try {
                    start.await();
                    for (int r = 0; r < rounds; r++) {
                        long t;
                        while ((t = pool.acquire()) == ObjectPool.EXHAUSTED) Thread.onSpinWait();
                        Guarded g = pool.get(t);
                        if (g.busy.getAndSet(1) != 0) throw new AssertionError("slot " + ObjectPool.index(t) + " shared");
                        g.owner = me;
                        Thread.onSpinWait();
                        if (g.owner != me) throw new AssertionError("slot " + ObjectPool.index(t) + " overwritten");
                        g.busy.set(0);
                        pool.release(t);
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
        int[] idx = indices(drain(pool));
        Arrays.sort(idx);
        assertArrayEquals(new int[] {0, 1, 2, 3}, idx, "every slot back exactly once");
    }

    @Test
    void stressTryAcquireOnceLosesNothing() throws Exception {
        ObjectPool<long[]> pool = new ObjectPool<>(3, () -> new long[1]);
        AtomicInteger contended = new AtomicInteger();
        List<Thread> ts = new ArrayList<>();
        for (int w = 0; w < 6; w++) {
            Thread th = new Thread(() -> {
                int got = 0;
                while (got < 50_000) {
                    long t = pool.tryAcquireOnce();
                    if (t == ObjectPool.CONTENDED) {
                        contended.incrementAndGet();
                    } else if (t != ObjectPool.EXHAUSTED) {
                        pool.get(t)[0]++;
                        pool.release(t);
                        got++;
                    }
                }
            });
            ts.add(th);
            th.start();
        }
        for (Thread th : ts) th.join();
        long[] all = drain(pool);
        assertEquals(3, all.length);
        long sum = 0;
        for (long t : all) sum += pool.get(t)[0];
        assertEquals(6L * 50_000, sum);
        assertTrue(contended.get() >= 0);
    }

    @Test
    void ticketsCrossAQueueAndComeHome() throws Exception {
        ObjectPool<long[]> pool = new ObjectPool<>(8, () -> new long[8]);
        ArrayBlockingQueue<Long> wire = new ArrayBlockingQueue<>(4);
        Thread producer = new Thread(() -> {
            try {
                for (long seq = 0; seq < 10_000; seq++) {
                    long t;
                    while ((t = pool.acquire()) == ObjectPool.EXHAUSTED) Thread.yield();
                    long[] m = pool.get(t);
                    m[0] = seq;
                    m[7] = ~seq;
                    wire.put(t);
                }
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        });
        producer.start();
        for (long expect = 0; expect < 10_000; expect++) {
            long t = wire.take();
            long[] m = pool.get(t);
            assertEquals(expect, m[0]);
            assertEquals(~expect, m[7]);
            pool.release(t);
        }
        producer.join();
        assertEquals(8, drain(pool).length);
    }

    @Test
    void objectsAreBuiltOnceAndToStringShowsTheShape() {
        AtomicInteger built = new AtomicInteger();
        ObjectPool<Object> pool = new ObjectPool<>(5, () -> {
            built.incrementAndGet();
            return new Object();
        });
        for (int i = 0; i < 100; i++) pool.release(pool.acquire());
        assertEquals(5, built.get());
        assertNull(pool.stats());
        assertEquals("ObjectPool{capacity=5, tagBits=61, exhausted=false}", pool.toString());
    }
}
