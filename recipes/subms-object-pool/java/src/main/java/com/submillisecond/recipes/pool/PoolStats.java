package com.submillisecond.recipes.pool;

/**
 * A point-in-time read of a pool's counters. Each field is read on its own, so under live traffic
 * the fields can disagree by the operations in flight.
 *
 * @param acquired slots taken off the shared free list
 * @param released slots put back on it
 * @param exhausted acquire attempts that found it empty
 * @param contended compare-and-swap attempts on the head that lost to another thread
 * @param outstanding slots off the shared list now, including any parked in a cache
 * @param highWater the most slots ever off the shared list at once
 */
public record PoolStats(
        long acquired, long released, long exhausted, long contended, long outstanding, long highWater) {

    /**
     * Failed swaps per slot moved through the shared list. Near zero on a quiet pool; a value that
     * climbs with thread count is the case for {@link PoolCache}.
     */
    public double contentionRate() {
        long ops = acquired + released;
        return ops == 0 ? 0.0 : (double) contended / ops;
    }
}
