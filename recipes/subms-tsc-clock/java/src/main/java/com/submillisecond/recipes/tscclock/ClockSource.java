package com.submillisecond.recipes.tscclock;

/** Where a clock's ticks come from. Maps one to one onto the Rust enum. */
public enum ClockSource {
    /** The x86 time-stamp counter. The stock JDK path never produces it. */
    TSC("tsc"),
    /** Rust's {@code std::time::Instant} fallback. Never produced on the JVM. */
    MONOTONIC("monotonic"),
    /** {@code System.nanoTime}, one tick per nanosecond. What every Java clock reports. */
    NANO_TIME("nano_time");

    private final String name;

    ClockSource(String name) {
        this.name = name;
    }

    /** Stable snake_case name, identical on both ports. */
    public String asStr() {
        return name;
    }
}
