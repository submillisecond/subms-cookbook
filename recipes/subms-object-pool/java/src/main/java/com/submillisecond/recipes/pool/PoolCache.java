package com.submillisecond.recipes.pool;

/**
 * A thread's private stash of free slots from one pool, in front of the shared list.
 *
 * <p>The shape is Bonwick and Adams' magazine layer (USENIX 2001) and the front-end cache in
 * tcmalloc: a small private stack the owning thread pops and pushes with no shared-line traffic,
 * refilled from and spilled to the shared list half a magazine at a time, in one compare-and-swap
 * each way. Moving half leaves the magazine mid-way after every exchange, so a thread that
 * alternates acquire and release at the boundary does not trade on every call.
 *
 * <p>Tickets it issues are ordinary pool tickets. Give one back with {@link #release(long)} to keep
 * the slot here, or with {@link ObjectPool#release(long)} from any thread to send it to the shared
 * list. Both check the generation, so a double release throws either way.
 *
 * <p>One cache per thread; it is not thread-safe. Slots in a magazine are invisible to every other
 * thread, so size the pool for {@code threads * magazineSize} stranded slots on top of the working
 * set. {@link #close()} returns them.
 */
public final class PoolCache implements AutoCloseable {
    private final ObjectPool<?> pool;
    private final int[] magazine;
    private int count;

    /**
     * A cache holding up to {@code magazineSize} free slots. The magazine is allocated here and
     * never grows.
     *
     * @throws IllegalArgumentException if {@code magazineSize} is below 2
     */
    public PoolCache(ObjectPool<?> pool, int magazineSize) {
        if (magazineSize < 2) {
            throw new IllegalArgumentException("magazineSize must be at least 2, got " + magazineSize);
        }
        this.pool = pool;
        this.magazine = new int[magazineSize];
    }

    /**
     * Take a slot from the magazine, refilling half a magazine from the shared list when it is
     * empty.
     *
     * @return a ticket, or {@link ObjectPool#EXHAUSTED} when magazine and list are both empty
     */
    public long acquire() {
        if (count == 0) {
            count = pool.popChain(magazine, magazine.length / 2);
            if (count == 0) {
                return ObjectPool.EXHAUSTED;
            }
        }
        return pool.claim(magazine[--count]);
    }

    /**
     * Keep the slot in the magazine, spilling the older half to the shared list first if the
     * magazine is full.
     *
     * @throws IllegalStateException on a second release of the same ticket
     */
    public void release(long ticket) {
        int i = pool.retire(ticket);
        if (count == magazine.length) {
            // The bottom of the stack holds the slots released longest ago, the ones least likely
            // to still be in this core's cache.
            int spill = magazine.length - magazine.length / 2;
            pool.pushChain(magazine, 0, spill);
            System.arraycopy(magazine, spill, magazine, 0, count - spill);
            count -= spill;
        }
        magazine[count++] = i;
    }

    /** Return every cached slot to the shared list in one swap. */
    public void flush() {
        pool.pushChain(magazine, 0, count);
        count = 0;
    }

    /** Free slots held in the magazine now. */
    public int cached() {
        return count;
    }

    /** The most free slots the magazine holds. */
    public int magazineSize() {
        return magazine.length;
    }

    /** Flushes. */
    @Override
    public void close() {
        flush();
    }
}
