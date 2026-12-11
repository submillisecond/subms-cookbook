package com.submillisecond.recipes.pool;

import java.lang.invoke.MethodHandles;
import java.lang.invoke.VarHandle;
import java.util.function.Supplier;

/**
 * A bounded pool of {@code capacity} objects built once, up front.
 *
 * <p>Free slots form a Treiber stack of slot indices. The head is one {@code long} holding the top
 * index in its low bits and a tag in the rest; every successful push or pop bumps the tag, so a
 * compare-and-swap against a head read before another thread popped and pushed the same index
 * fails. That is the ABA defence. The garbage collector does not provide it here: it stops a
 * <em>node</em> being recycled while a thread still references it, and these are indices into an
 * array that never changes, recycled by design.
 *
 * <p>{@link #acquire()} returns a ticket: the slot index in the low 32 bits and the slot's
 * generation above it. {@link #get(long)} and {@link #release(long)} check the generation, so a
 * second release of the same ticket, or a read through a ticket that was already released,
 * throws {@link IllegalStateException} instead of corrupting the free list. An empty pool
 * returns {@link #EXHAUSTED}; the caller decides whether to shed, wait or fall back.
 *
 * <p>Nothing allocates after construction on any path.
 *
 * @param <T> the pooled object type
 */
public final class ObjectPool<T> extends PaddedHead {

    /** Returned by {@link #acquire()} and {@link #tryAcquireOnce()} when every slot is out. */
    public static final long EXHAUSTED = -1L;
    /** Returned by {@link #tryAcquireOnce()} when another thread moved the head first. */
    public static final long CONTENDED = -2L;
    /** Largest capacity a pool accepts. */
    public static final int MAX_CAPACITY = 1 << 30;

    private static final VarHandle INTS = MethodHandles.arrayElementVarHandle(int[].class);
    private static final int GEN_MASK = 0x7FFF_FFFF;

    private final Object[] values;
    private final int[] next;
    // Per slot: generation << 1 | in-use bit.
    private final int[] state;
    private final int indexBits;
    private final long mask;
    private final PoolCounters counters;

    /**
     * Build {@code capacity} objects with {@code init} and put every slot on the free list. Slot 0
     * is handed out first.
     *
     * @throws IllegalArgumentException if {@code capacity} is not in {@code 1..MAX_CAPACITY}
     */
    public ObjectPool(int capacity, Supplier<? extends T> init) {
        this(capacity, init, null);
    }

    private ObjectPool(int capacity, Supplier<? extends T> init, PoolCounters counters) {
        if (capacity < 1 || capacity > MAX_CAPACITY) {
            throw new IllegalArgumentException("pool capacity must be 1.." + MAX_CAPACITY + ", got " + capacity);
        }
        this.indexBits = 32 - Integer.numberOfLeadingZeros(capacity);
        this.mask = (1L << indexBits) - 1;
        this.values = new Object[capacity];
        this.next = new int[capacity];
        this.state = new int[capacity];
        for (int i = 0; i < capacity; i++) {
            values[i] = init.get();
            next[i] = i + 1 < capacity ? i + 1 : (int) mask;
        }
        this.counters = counters;
        HEAD.setRelease(this, 0L);
    }

    /** As {@link #ObjectPool(int, Supplier)}, with counters on shared-list traffic. */
    public static <T> ObjectPool<T> withStats(int capacity, Supplier<? extends T> init) {
        return new ObjectPool<>(capacity, init, new PoolCounters());
    }

    /** A snapshot of the counters, or {@code null} for a pool built without them. */
    public PoolStats stats() {
        return counters == null ? null : counters.snapshot();
    }

    /** Number of slots, fixed at construction. */
    public int capacity() {
        return values.length;
    }

    /** Bits of the head word given to the ABA tag: 53 for a 1,024-slot pool, 33 at {@link #MAX_CAPACITY}. */
    public int tagBits() {
        return 64 - indexBits;
    }

    /** True when the free list is empty at the moment of the read. */
    public boolean isExhausted() {
        return ((long) HEAD.getAcquire(this) & mask) == mask;
    }

    /** The slot index a ticket names. */
    public static int index(long ticket) {
        return (int) ticket;
    }

    /** The slot generation a ticket was issued at. */
    public static int generation(long ticket) {
        return (int) (ticket >>> 32);
    }

    /**
     * Take a slot, retrying while other threads win the race for the head.
     *
     * @return a ticket, or {@link #EXHAUSTED}
     */
    public long acquire() {
        int i = pop();
        return i < 0 ? EXHAUSTED : claim(i);
    }

    /**
     * One compare-and-swap, whatever happens. For a caller that bounds its own retry loop or wants
     * to see contention.
     *
     * @return a ticket, {@link #EXHAUSTED} or {@link #CONTENDED}
     */
    public long tryAcquireOnce() {
        long h = (long) HEAD.getAcquire(this);
        int i = (int) (h & mask);
        if (i == mask) {
            if (counters != null) counters.exhausted();
            return EXHAUSTED;
        }
        int nx = (int) INTS.getOpaque(next, i);
        if (HEAD.compareAndSet(this, h, retag(h, nx))) {
            if (counters != null) counters.acquired(1);
            return claim(i);
        }
        if (counters != null) counters.contended();
        return CONTENDED;
    }

    /**
     * The object a live ticket names.
     *
     * @throws IllegalStateException if the ticket was already released
     */
    @SuppressWarnings("unchecked")
    public T get(long ticket) {
        int i = checkedIndex(ticket);
        if ((int) INTS.getOpaque(state, i) != inUse(generation(ticket))) {
            throw new IllegalStateException("ticket " + Long.toHexString(ticket) + " is not live");
        }
        return (T) values[i];
    }

    /**
     * Put the slot back on the free list. The object comes back as the holder left it.
     *
     * @throws IllegalStateException on a second release of the same ticket
     */
    public void release(long ticket) {
        int i = retire(ticket);
        pushLinked(i, i, 1);
    }

    // ---- internals shared with PoolCache ----

    /** Mark a slot this thread just popped as in use and issue its ticket. */
    long claim(int i) {
        int gen = (int) INTS.getOpaque(state, i) >>> 1;
        INTS.setRelease(state, i, inUse(gen));
        return ((long) gen << 32) | i;
    }

    /** Validate a ticket and advance its slot's generation; returns the slot index. */
    int retire(long ticket) {
        int i = checkedIndex(ticket);
        int gen = generation(ticket);
        int freed = ((gen + 1) & GEN_MASK) << 1;
        if (!INTS.compareAndSet(state, i, inUse(gen), freed)) {
            throw new IllegalStateException("ticket " + Long.toHexString(ticket) + " released twice or stale");
        }
        return i;
    }

    private int checkedIndex(long ticket) {
        int i = index(ticket);
        if (ticket < 0 || i < 0 || i >= values.length) {
            throw new IllegalArgumentException("not a ticket from this pool: " + ticket);
        }
        return i;
    }

    private static int inUse(int gen) {
        return (gen << 1) | 1;
    }

    private long retag(long h, int index) {
        return (((h >>> indexBits) + 1) << indexBits) | (index & mask);
    }

    private int pop() {
        long h = (long) HEAD.getAcquire(this);
        while (true) {
            int i = (int) (h & mask);
            if (i == mask) {
                if (counters != null) counters.exhausted();
                return -1;
            }
            // Racy by design: if the slot was popped since h was read, a stale next is harmless
            // because the tag makes the swap fail.
            int nx = (int) INTS.getOpaque(next, i);
            long witness = (long) HEAD.compareAndExchange(this, h, retag(h, nx));
            if (witness == h) {
                if (counters != null) counters.acquired(1);
                return i;
            }
            if (counters != null) counters.contended();
            h = witness;
        }
    }

    /**
     * Pop up to {@code max} free slot indices into {@code out} in one swap. Walking below the head
     * is safe for the same reason a single pop is: a free slot's next only changes after the slot
     * leaves the list, and leaving moves the tag.
     */
    int popChain(int[] out, int max) {
        long h = (long) HEAD.getAcquire(this);
        while (true) {
            int i = (int) (h & mask);
            if (i == mask) {
                if (counters != null) counters.exhausted();
                return 0;
            }
            int n = 0;
            while (n < max && i != mask) {
                out[n++] = i;
                i = (int) INTS.getOpaque(next, i);
            }
            long witness = (long) HEAD.compareAndExchange(this, h, retag(h, i));
            if (witness == h) {
                if (counters != null) counters.acquired(n);
                return n;
            }
            if (counters != null) counters.contended();
            h = witness;
        }
    }

    /** Push free slot indices {@code idx[from..from+n)}, linked privately first, in one swap. */
    void pushChain(int[] idx, int from, int n) {
        if (n == 0) {
            return;
        }
        int first = idx[from];
        int last = first;
        for (int k = from + 1; k < from + n; k++) {
            INTS.setOpaque(next, last, idx[k]);
            last = idx[k];
        }
        pushLinked(first, last, n);
    }

    private void pushLinked(int first, int last, int n) {
        long h = (long) HEAD.getOpaque(this);
        while (true) {
            INTS.setOpaque(next, last, (int) (h & mask));
            long witness = (long) HEAD.compareAndExchange(this, h, retag(h, first));
            if (witness == h) {
                if (counters != null) counters.released(n);
                return;
            }
            if (counters != null) counters.contended();
            h = witness;
        }
    }

    // Test hooks for the ABA interleaving.
    long headWord() {
        return (long) HEAD.getAcquire(this);
    }

    int nextOf(int i) {
        return (int) INTS.getOpaque(next, i);
    }

    boolean popFromStale(long staleHead, int staleNext) {
        return HEAD.compareAndSet(this, staleHead, retag(staleHead, staleNext));
    }

    long indexMask() {
        return mask;
    }

    @Override
    public String toString() {
        return "ObjectPool{capacity=" + capacity() + ", tagBits=" + tagBits() + ", exhausted=" + isExhausted() + "}";
    }
}
