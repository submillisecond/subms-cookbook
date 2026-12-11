package com.submillisecond.recipes.tscclock;

/**
 * Which instruction sequence reads the counter. Carried for parity with the
 * Rust port; it has no effect on a {@link ClockSource#NANO_TIME} clock.
 */
public enum ReadMode {
    /** {@code RDTSC} alone. */
    PLAIN("plain"),
    /** {@code LFENCE; RDTSC}, the start-of-region read. */
    LFENCE("lfence"),
    /** {@code RDTSCP; LFENCE}, the end-of-region read. */
    RDTSCP("rdtscp");

    private final String name;

    ReadMode(String name) {
        this.name = name;
    }

    /** Stable snake_case name, identical on both ports. */
    public String asStr() {
        return name;
    }
}
