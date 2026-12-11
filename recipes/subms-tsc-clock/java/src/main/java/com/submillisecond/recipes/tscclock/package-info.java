/**
 * Calibration and error-bound maths for x86 time-stamp counter ticks, with
 * {@code System.nanoTime} as the clock source.
 *
 * <p>The JVM has no instruction-level access to the counter, so
 * {@link com.submillisecond.recipes.tscclock.TscClock} reports
 * {@link com.submillisecond.recipes.tscclock.ClockSource#NANO_TIME} and never
 * claims to read the TSC. {@link com.submillisecond.recipes.tscclock.Calibration}
 * is the full port: it converts ticks a native producer stamped into
 * nanoseconds with the same numbers as the Rust crate.
 *
 * <p>Full writeup, design notes and measured benchmarks:
 * <a href="https://www.submillisecond.com/cookbook/recipes/subms-tsc-clock">https://www.submillisecond.com/cookbook/recipes/subms-tsc-clock</a>
 */
package com.submillisecond.recipes.tscclock;
