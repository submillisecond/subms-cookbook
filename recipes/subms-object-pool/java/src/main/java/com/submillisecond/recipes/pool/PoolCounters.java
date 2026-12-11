package com.submillisecond.recipes.pool;

import java.util.concurrent.atomic.AtomicLong;

/**
 * Counters on shared free-list traffic, behind {@link ObjectPool#withStats}. They count what reaches
 * the shared list, so slots parked in a {@link PoolCache} show as outstanding and a cache hit
 * counts nothing. Under contention these are a second hot spot beside the head, which is the price
 * of turning them on.
 */
final class PoolCounters {
    private final AtomicLong acquired = new AtomicLong();
    private final AtomicLong released = new AtomicLong();
    private final AtomicLong exhausted = new AtomicLong();
    private final AtomicLong contended = new AtomicLong();
    // Can dip below zero for an instant when a release on another thread lands before the
    // acquirer's increment.
    private final AtomicLong outstanding = new AtomicLong();
    private final AtomicLong highWater = new AtomicLong();

    void acquired(long n) {
        acquired.getAndAdd(n);
        long out = outstanding.addAndGet(n);
        highWater.accumulateAndGet(out, Math::max);
    }

    void released(long n) {
        released.getAndAdd(n);
        outstanding.addAndGet(-n);
    }

    void exhausted() {
        exhausted.getAndIncrement();
    }

    void contended() {
        contended.getAndIncrement();
    }

    PoolStats snapshot() {
        return new PoolStats(
            acquired.get(),
            released.get(),
            exhausted.get(),
            contended.get(),
            Math.max(0, outstanding.get()),
            Math.max(0, highWater.get()));
    }
}
