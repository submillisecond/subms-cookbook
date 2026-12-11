/**
 * Bounded lock-free object pool over preallocated slots: a Treiber free list of slot indices with
 * a generation tag in the head word against ABA, generation-checked tickets, and exhaustion handed
 * back to the caller.
 *
 * <p>Full writeup, design notes and measured benchmarks:
 * <a href="https://www.submillisecond.com/cookbook/recipes/subms-object-pool">https://www.submillisecond.com/cookbook/recipes/subms-object-pool</a>
 */
package com.submillisecond.recipes.pool;
