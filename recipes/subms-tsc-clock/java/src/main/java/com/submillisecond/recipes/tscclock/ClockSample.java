package com.submillisecond.recipes.tscclock;

/**
 * One reading of the reference clock bracketed by two counter reads. The
 * counter value at the reference instant lies in {@code [ticksBefore, ticksAfter]}.
 *
 * @param ticksBefore counter read immediately before the reference clock
 * @param referenceNs reference clock in nanoseconds
 * @param ticksAfter counter read immediately after the reference clock
 */
public record ClockSample(long ticksBefore, long referenceNs, long ticksAfter) {

    long mid() {
        return ticksBefore + (ticksAfter - ticksBefore) / 2;
    }

    long halfWidth() {
        return (ticksAfter - ticksBefore + 1) / 2;
    }
}
