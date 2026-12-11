package com.submillisecond.recipes.pool;

import java.util.concurrent.ArrayBlockingQueue;

/**
 * Sample app: a tour of subms-object-pool, base API first, then each optional feature. Prints the
 * same lines as the Rust sample app.
 *
 * <p>Domain: an order gateway. A decoder thread takes an order message from the pool, fills it
 * from the wire and hands it to a risk thread, which checks it and lets it go. No order is
 * allocated after start-up.
 */
public final class SampleApp {

    /** An order message, mutable because it is reused. */
    static final class Order {
        long id;
        long priceTicks;
        int qty;
        int side;
    }

    private SampleApp() {}

    public static void main(String[] args) throws InterruptedException {
        ObjectPool<Order> pool = new ObjectPool<>(64, Order::new);
        decoderToRisk(pool);
        exhaustionHandsControlBack(pool);
        cacheKeepsRoundTripsLocal();
        statsOnTheSharedList();
    }

    static long decoderToRisk(ObjectPool<Order> pool) throws InterruptedException {
        System.out.println("== base: decoder thread to risk thread through a 64-slot pool ==");
        long orders = 100_000;
        // The queue boxes each ticket; a primitive ring would carry it with no allocation. The
        // orders themselves are never allocated after start-up.
        ArrayBlockingQueue<Long> wire = new ArrayBlockingQueue<>(32);
        Thread decoder = new Thread(() -> {
            try {
                for (long id = 0; id < orders; id++) {
                    long t;
                    while ((t = pool.acquire()) == ObjectPool.EXHAUSTED) {
                        Thread.onSpinWait();
                    }
                    Order o = pool.get(t);
                    o.id = id;
                    o.priceTicks = 10_000 + id % 50;
                    o.qty = 1 + (int) (id % 9);
                    o.side = (int) (id % 2);
                    wire.put(t);
                }
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        }, "decoder");
        decoder.start();

        long notional = 0;
        for (long seen = 0; seen < orders; seen++) {
            long t = wire.take();
            Order o = pool.get(t);
            if (o.id != seen) {
                throw new IllegalStateException("one decoder, one queue: order ids arrive in sequence");
            }
            notional += o.priceTicks * o.qty * (o.side == 0 ? 1 : -1);
            pool.release(t);
        }
        decoder.join();

        System.out.println("  orders checked: " + orders);
        System.out.println("  net notional in ticks: " + notional);
        System.out.println("  order slots built at start-up: " + pool.capacity());
        System.out.println("  every slot home afterwards: " + (!pool.isExhausted() && drained(pool) == 64));
        return notional;
    }

    static int drained(ObjectPool<?> pool) {
        long[] held = new long[pool.capacity() + 1];
        int n = 0;
        long t;
        while ((t = pool.acquire()) != ObjectPool.EXHAUSTED) {
            held[n++] = t;
        }
        for (int k = 0; k < n; k++) {
            pool.release(held[k]);
        }
        return n;
    }

    static void exhaustionHandsControlBack(ObjectPool<Order> pool) {
        System.out.println("== base: a stalled consumer exhausts the pool ==");
        long[] stuck = new long[pool.capacity()];
        int n = 0;
        long t;
        while ((t = pool.acquire()) != ObjectPool.EXHAUSTED) {
            stuck[n++] = t;
        }
        long next = pool.acquire();
        System.out.println("  slots held by the stalled consumer: " + n);
        System.out.println("  next acquire: "
            + (next == ObjectPool.EXHAUSTED ? "None, so reject the order upstream" : "Some"));
        for (int k = 0; k < n; k++) {
            pool.release(stuck[k]);
        }
        long after = pool.acquire();
        System.out.println("  after the consumer catches up: " + (after == ObjectPool.EXHAUSTED ? "None" : "Some"));
        pool.release(after);
    }

    static void cacheKeepsRoundTripsLocal() {
        System.out.println("== cache: a per-thread magazine in front of the shared list ==");
        ObjectPool<Order> pool = new ObjectPool<>(256, Order::new);
        try (PoolCache cache = new PoolCache(pool, 16)) {
            for (long id = 0; id < 10_000; id++) {
                long t = cache.acquire();
                pool.get(t).id = id;
                cache.release(t);
            }
            System.out.println("  round trips: 10000, slots parked in the magazine: " + cache.cached());
            System.out.println("  slots still on the shared list: " + drained(pool));
        }
        System.out.println("  after the cache drops: " + drained(pool));
    }

    static void statsOnTheSharedList() {
        System.out.println("== stats: counters on the shared list ==");
        ObjectPool<Order> pool = ObjectPool.withStats(4, Order::new);
        long[] burst = new long[4];
        int n = 0;
        long t;
        while ((t = pool.acquire()) != ObjectPool.EXHAUSTED) {
            burst[n++] = t;
        }
        int refused = 0;
        for (int k = 0; k < 3; k++) {
            if (pool.acquire() == ObjectPool.EXHAUSTED) refused++;
        }
        for (int k = 0; k < n; k++) {
            pool.release(burst[k]);
        }
        PoolStats s = pool.stats();
        System.out.println("  refused while full: " + refused);
        System.out.println("  acquired " + s.acquired() + ", released " + s.released() + ", exhausted "
            + s.exhausted() + ", outstanding " + s.outstanding() + ", high water " + s.highWater());
    }
}
